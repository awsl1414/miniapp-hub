//! 成绩/榜单的生产适配：把已授权的领域事务接到登记、会话与 HTTP 调用方。
//!
//! 只有上报、上榜、比较三项登记与数值政策齐备时才允许新增写入；缺证据时对外表现为
//! 不可用。读取、已确认的原回执、撤回与删除仍按原授权进行。

pub(crate) mod registry;

use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DbBackend, IsolationLevel, Statement,
    TransactionTrait, prelude::Uuid,
};
use serde::{Deserialize, Serialize};

use super::{
    private_store::{
        RoundRow, SaveInput, StoreError, StoredSave, Target, on_subject,
        publication::{
            Action as PublicationAction, Authority as PublicationAuthority, CurrentFact,
            Receipt as PublicationReceipt, Registration as PublicationRegistration,
            Request as PublicationRequest, State as PublicationState, deadline, live_record,
            read_current,
        },
    },
    public_projection::{Comparison, PUBLIC_WINDOW_MS, PublicItem, ReadError},
    records::ReportingPolicy,
    scope::{CredentialFacts, CurrentActor, Denial, Revision, Scope, Subject, TransactionTime},
    summary::Summary,
};
use crate::platform::applications::AppId;

/// 一次请求内不变的部署范围；由产品装配提供，不从请求声明推断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deployment(Uuid);

impl Deployment {
    #[must_use]
    pub const fn new(id: Uuid) -> Self {
        Self(id)
    }

    #[must_use]
    pub const fn id(self) -> Uuid {
        self.0
    }
}

/// 对调用方暴露的失败；控制器把它翻译成 HTTP 状态和错误码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Unauthenticated,
    ConsentRequired,
    StaleConsent,
    NoticeChanged,
    NotFound,
    Ineligible,
    IdempotencyConflict,
    RevisionConflict,
    ClaimConflict,
    InvalidInput,
    Unavailable,
}

type Result<T> = std::result::Result<T, Failure>;

impl From<StoreError> for Failure {
    fn from(value: StoreError) -> Self {
        match value {
            StoreError::Denied(denial) => denial.into(),
            StoreError::Invariant | StoreError::Db(_) => Self::Unavailable,
        }
    }
}

impl From<Denial> for Failure {
    fn from(value: Denial) -> Self {
        match value {
            Denial::NotFound => Self::NotFound,
            Denial::Unauthenticated => Self::Unauthenticated,
            Denial::ConsentRequired => Self::ConsentRequired,
            Denial::StaleConsent => Self::StaleConsent,
            Denial::NoticeChanged => Self::NoticeChanged,
            Denial::Ineligible => Self::Ineligible,
            Denial::Conflict => Self::IdempotencyConflict,
            Denial::ClaimConflict => Self::ClaimConflict,
            Denial::RevisionConflict => Self::RevisionConflict,
            Denial::Unavailable => Self::Unavailable,
        }
    }
}

impl From<ReadError> for Failure {
    fn from(value: ReadError) -> Self {
        match value {
            ReadError::InvalidComparison => Self::InvalidInput,
            ReadError::Unavailable => Self::Unavailable,
        }
    }
}

/// 同一次请求已经解析过的凭证，跨多个领域事务复用。
pub struct Credential {
    facts: CredentialFacts,
    /// 当前请求精确命中的会话行 id；公开写入用它复核会话围栏，不另选同账号的其他会话。
    session_id: Option<i64>,
}

impl Credential {
    #[must_use]
    pub fn new(scope: Scope, expires_at_ms: u64, revoked: bool) -> Self {
        Self {
            facts: CredentialFacts {
                scope,
                expires_at_ms,
                revoked,
            },
            session_id: None,
        }
    }

    /// 绑定调用方实际使用的会话行 id（来自原 Bearer 摘要的会话引用）。
    #[must_use]
    pub fn with_session(mut self, session_row: i64) -> Self {
        self.session_id = Some(session_row);
        self
    }

    #[must_use]
    pub fn scope(&self) -> Scope {
        self.facts.scope
    }

    fn facts(&self) -> &CredentialFacts {
        &self.facts
    }

    /// 账号主体 id；游客凭证返回 `None`。
    #[must_use]
    pub fn account(&self) -> Option<Uuid> {
        match self.facts.scope.subject {
            Subject::Account(id) => Some(id),
            Subject::Guest(_) => None,
        }
    }
}

/// 私存摘要投影。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SummaryView {
    pub node_id: String,
    pub method_id: String,
    pub completed_at_ms: u64,
    pub download_bps: u64,
    pub upload_bps: u64,
    pub latency_ms: u64,
}

impl SummaryView {
    fn of(summary: &Summary) -> Self {
        let (node_id, method_id) = summary.node_method();
        let [download_bps, upload_bps, latency_ms] = summary.readings();
        Self {
            node_id: node_id.to_owned(),
            method_id: method_id.to_owned(),
            completed_at_ms: summary.completed_at_ms(),
            download_bps,
            upload_bps,
            latency_ms,
        }
    }
}

/// 私存的公开槽视图。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicationView {
    pub state: &'static str,
    #[schema(value_type = Option<String>, format = "uuid")]
    pub publication_id: Option<Uuid>,
    pub publication_revision: Option<String>,
    pub expires_at_ms: Option<u64>,
}

/// 私存结果视图；`roundId` 只用于原动作键。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PrivateResult {
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
    #[schema(value_type = String, format = "uuid")]
    pub round_id: Uuid,
    pub revision: String,
    pub summary: SummaryView,
    pub saved_at_ms: u64,
    pub retained_until_ms: u64,
    pub publication: PublicationView,
    pub comparison_key: String,
}

/// 列表页；`nextCursor` 由控制器编码为不透明令牌。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OwnResultsPage {
    pub items: Vec<PrivateResult>,
    #[schema(value_type = Option<String>)]
    pub next_cursor: Option<OwnPageCursor>,
    pub as_of_ms: u64,
}

/// 下一页的游标边界。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnPageCursor {
    pub completed_at_ms: u64,
    pub result_id: Uuid,
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveReceipt {
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
    pub revision: String,
    pub retained_until_ms: u64,
    pub comparison_key: String,
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Deleted {
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
}

/// 公开预览：不可发布时 `publicItem` 为空，`expiresAtMs` 仍是固定截止。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicationPreviewView {
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
    pub publication_revision: String,
    pub state: &'static str,
    pub public_item: Option<PublicItemView>,
    pub eligible: bool,
    pub expires_at_ms: u64,
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicationChange {
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
    pub publication_revision: String,
    pub state: &'static str,
    pub expires_at_ms: u64,
}

#[derive(Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicItemView {
    #[schema(value_type = String, format = "uuid")]
    pub publication_id: Uuid,
    pub node_id: String,
    pub node_label: String,
    pub method_id: String,
    pub completed_at_ms: u64,
    pub download_bps: u64,
    pub upload_bps: u64,
    pub latency_ms: u64,
    pub published_at_ms: u64,
    pub expires_at_ms: u64,
    pub source: String,
}

impl PublicItemView {
    fn of(item: &PublicItem<'_>) -> Self {
        Self {
            publication_id: item.publication_id,
            node_id: item.node_id.to_owned(),
            node_label: item.node_label.to_owned(),
            method_id: item.method_id.to_owned(),
            completed_at_ms: item.completed_at_ms,
            download_bps: item.download_bps,
            upload_bps: item.upload_bps,
            latency_ms: item.latency_ms,
            published_at_ms: item.published_at_ms,
            expires_at_ms: item.expires_at_ms,
            source: "userShare".to_owned(),
        }
    }

    /// 已确认公开事实的最小视图；预览与发布回执共用。
    fn of_fact(fact: &CurrentFact) -> Self {
        let summary = fact.summary();
        let [download_bps, upload_bps, latency_ms] = summary.readings();
        Self {
            publication_id: fact.publication_id(),
            node_id: summary.node_method().0.to_owned(),
            node_label: fact.node_label().to_owned(),
            method_id: summary.node_method().1.to_owned(),
            completed_at_ms: summary.completed_at_ms(),
            download_bps,
            upload_bps,
            latency_ms,
            published_at_ms: fact.published_at_ms(),
            expires_at_ms: summary.completed_at_ms().saturating_add(PUBLIC_WINDOW_MS),
            source: "userShare".to_owned(),
        }
    }
}

/// 认领预览。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClaimPreviewView {
    pub claim_token: String,
    pub expires_at_ms: u64,
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
    pub revision: String,
    pub summary: SummaryView,
    pub retained_until_ms: u64,
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClaimAppliedView {
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
    pub revision: String,
    pub retained_until_ms: u64,
    pub comparison_key: String,
}

/// 匿名榜单页。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardPage {
    pub items: Vec<PublicItemView>,
    #[schema(value_type = Option<String>)]
    pub next_cursor: Option<LeaderboardCursor>,
    pub as_of_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardCursor {
    pub completed_at_ms: u64,
    pub published_at_ms: u64,
    pub publication_id: Uuid,
}

/// 匿名比较；不足 20 条时两个百分位都为 `null`。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonView {
    pub as_of_ms: u64,
    pub sample_count: u64,
    pub download_percentile: Option<u64>,
    pub upload_percentile: Option<u64>,
}

impl ComparisonView {
    #[must_use]
    pub fn of(value: &Comparison) -> Self {
        Self {
            as_of_ms: value.as_of_ms,
            sample_count: value.sample_count,
            download_percentile: value.download_percentile,
            upload_percentile: value.upload_percentile,
        }
    }
}

/// 原动作回执：`applied` 仅包含授权可见的原效果；脱敏降为 `result: null`。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(tag = "outcome", rename_all = "lowercase")]
pub enum Receipt<T> {
    Applied {
        action: &'static str,
        key: String,
        #[serde(rename = "appliedAtMs")]
        applied_at_ms: u64,
        #[schema(value_type = Object)]
        result: Option<T>,
    },
    Unresolved {
        action: &'static str,
        key: String,
    },
}

/// 装配期确定的部署标识与游标签名键；秘密缺失时整体不装配。
pub struct DeploymentKeys {
    deployment: Deployment,
    cursor_key: [u8; 32],
}

impl DeploymentKeys {
    #[must_use]
    pub const fn new(deployment: Uuid, cursor_key: [u8; 32]) -> Self {
        Self {
            deployment: Deployment::new(deployment),
            cursor_key,
        }
    }

    pub(crate) fn install(self, ctx: &loco_rs::app::AppContext) -> loco_rs::Result<()> {
        ctx.shared_store.insert(std::sync::Arc::new(Results::new(
            self.deployment,
            self.cursor_key,
        )));
        Ok(())
    }
}

/// 生产网关；所有写方法都显式要求已解析凭证。
pub struct Results {
    deployment: Deployment,
    cursor_key: [u8; 32],
}

impl Results {
    #[must_use]
    pub const fn new(deployment: Deployment, cursor_key: [u8; 32]) -> Self {
        Self {
            deployment,
            cursor_key,
        }
    }

    #[must_use]
    pub const fn deployment(&self) -> Deployment {
        self.deployment
    }

    pub(crate) fn in_context(ctx: &loco_rs::app::AppContext) -> Option<std::sync::Arc<Self>> {
        ctx.shared_store.get::<std::sync::Arc<Self>>()
    }

    /// 游标签名键按应用隔离；不同应用不能互相重放旧位置。
    pub(crate) fn cursor_key(&self, app: AppId) -> [u8; 32] {
        use hmac::{Hmac, KeyInit, Mac};
        use sha2::Sha256;
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.cursor_key).expect("游标键长度固定");
        mac.update(b"precision-speed/results-cursor/v1\0");
        mac.update(app.as_uuid().as_bytes());
        mac.finalize().into_bytes().into()
    }
}

impl std::fmt::Debug for Results {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Results")
            .field("deployment", &self.deployment)
            .finish()
    }
}

/// 读取库内可信时间；只用于只读列表/预览窗口，业务写入在事务内另取权威时点。
pub(crate) async fn now_ms(db: &impl ConnectionTrait) -> Result<u64> {
    let row = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now",
        ))
        .await
        .map_err(|_| Failure::Unavailable)?
        .ok_or(Failure::Unavailable)?;
    let now: i64 = row.try_get("", "now").map_err(|_| Failure::Unavailable)?;
    u64::try_from(now).map_err(|_| Failure::Unavailable)
}

/// 公开事实读取；只读快照，读取后提交。
pub(crate) async fn current_fact(
    db: &DatabaseConnection,
    deployment: Uuid,
    app: AppId,
    result_id: Uuid,
    as_of: TransactionTime,
) -> Result<Option<CurrentFact>> {
    let tx = db
        .begin_with_config(
            Some(IsolationLevel::RepeatableRead),
            Some(AccessMode::ReadOnly),
        )
        .await
        .map_err(|_| Failure::Unavailable)?;
    let fact = read_current(&tx, deployment, app, result_id, as_of)
        .await
        .map_err(Failure::from)?;
    tx.commit().await.map_err(|_| Failure::Unavailable)?;
    Ok(fact)
}

/// 成绩内部主体行 id；调用方用部署/应用/主体三元组定位，不由行 id 反推身份。
pub(crate) async fn subject_id(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    subject: Subject,
) -> Result<Option<i64>> {
    let (kind, id) = match subject {
        Subject::Guest(id) => (1_i16, id),
        Subject::Account(id) => (2_i16, id),
    };
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT id FROM precision_speed_reporting_subjects
             WHERE deployment_id=$1 AND app_id=$2 AND subject_kind=$3 AND subject_id=$4",
            [
                deployment.into(),
                app.as_uuid().into(),
                kind.into(),
                id.into(),
            ],
        ))
        .await
        .map_err(|_| Failure::Unavailable)?;
    row.map(|row| row.try_get("", "id").map_err(|_| Failure::Unavailable))
        .transpose()
}

/// 保存、删除与发布等写路径的共享事务时钟；只在事务内读取，且同一次请求复用。
async fn transaction_time(db: &impl ConnectionTrait) -> Result<u64> {
    now_ms(db).await
}

impl Results {
    /// 保存一轮合格成绩；`round` 是幂等键。
    pub async fn save(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        round: Uuid,
        summary: &Summary,
        consent_revision: &str,
    ) -> Result<Receipt<SaveReceipt>> {
        let admission = registry::admission(db, self.deployment.id(), app).await?;
        let revision = Revision::parse(consent_revision).ok_or(Failure::InvalidInput)?;
        let deployment = self.deployment.id();
        let now = transaction_time(db).await?;
        let stored = on_subject(
            db,
            credential.facts(),
            deployment,
            app,
            Target::OriginRound(round),
            || now,
            async |locked| {
                let (node, method) = summary.node_method();
                let mut storage = None;
                let registration = registry::reporting_registration(
                    locked.tx,
                    deployment,
                    app,
                    node,
                    method,
                    locked.now.ms(),
                    &mut storage,
                )
                .await?
                .ok_or(Denial::Unavailable)?;
                let policy = reporting_policy(&admission.reporting);
                let input = SaveInput {
                    round,
                    consent_revision: &revision,
                    summary,
                };
                locked
                    .save(
                        &input,
                        Some(&admission.reporting.notice),
                        Some((&policy, &registration)),
                        admission.reporting.receipt_ttl_ms,
                    )
                    .await
            },
        )
        .await
        .map_err(Failure::from)?;
        match stored {
            StoredSave::Created(effect) => Ok(Receipt::Applied {
                action: "save",
                key: round.to_string(),
                applied_at_ms: effect.applied_at_ms,
                result: Some(save_receipt(effect)),
            }),
            StoredSave::Original(effect) => Ok(Receipt::Applied {
                action: "save",
                key: round.to_string(),
                applied_at_ms: effect.applied_at_ms,
                result: Some(save_receipt(effect)),
            }),
            StoredSave::Redacted { applied_at_ms } => Ok(Receipt::Applied {
                action: "save",
                key: round.to_string(),
                applied_at_ms,
                result: None,
            }),
            StoredSave::Unresolved => Ok(Receipt::Unresolved {
                action: "save",
                key: round.to_string(),
            }),
        }
    }

    /// 私存原动作回执；只按原键查，不推断未写。
    pub async fn save_receipt(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        round: Uuid,
    ) -> Result<Receipt<SaveReceipt>> {
        let admission = registry::admission(db, self.deployment.id(), app).await?;
        let deployment = self.deployment.id();
        let now = transaction_time(db).await?;
        let stored = on_subject(
            db,
            credential.facts(),
            deployment,
            app,
            Target::OriginRound(round),
            || now,
            async |locked| {
                locked
                    .save_receipt(round, Some(&admission.reporting.notice))
                    .await
            },
        )
        .await
        .map_err(Failure::from)?;
        match stored {
            StoredSave::Created(effect) | StoredSave::Original(effect) => Ok(Receipt::Applied {
                action: "save",
                key: round.to_string(),
                applied_at_ms: effect.applied_at_ms,
                result: Some(save_receipt(effect)),
            }),
            StoredSave::Redacted { applied_at_ms } => Ok(Receipt::Applied {
                action: "save",
                key: round.to_string(),
                applied_at_ms,
                result: None,
            }),
            StoredSave::Unresolved => Ok(Receipt::Unresolved {
                action: "save",
                key: round.to_string(),
            }),
        }
    }

    /// 本人私存列表页。
    pub async fn list(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        limit: usize,
        cursor: Option<OwnPageCursor>,
    ) -> Result<OwnResultsPage> {
        let deployment = self.deployment.id();
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let actor =
            CurrentActor::verify(credential.facts(), deployment, app, at).map_err(Failure::from)?;
        let owner = subject_id(db, deployment, app, actor.scope().subject)
            .await?
            .ok_or(Failure::NotFound)?;
        let take = limit.checked_add(1).ok_or(Failure::Unavailable)?;
        let rows = registry::own_page(
            db,
            deployment,
            app,
            owner,
            cursor.map(|cursor| registry::ListBoundary {
                completed_at_ms: cursor.completed_at_ms,
                result_id: cursor.result_id,
            }),
            take,
            now,
        )
        .await?;
        let mut items = Vec::with_capacity(limit);
        let mut next = None;
        for (index, row) in rows.into_iter().enumerate() {
            if index == limit {
                next = items.last().map(|item: &PrivateResult| OwnPageCursor {
                    completed_at_ms: item.summary.completed_at_ms,
                    result_id: item.result_id,
                });
                break;
            }
            items.push(self.project(db, &actor, row, app).await?);
        }
        Ok(OwnResultsPage {
            items,
            next_cursor: next,
            as_of_ms: now,
        })
    }

    /// 单条私存详情。
    pub async fn get(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        result_id: Uuid,
    ) -> Result<PrivateResult> {
        let deployment = self.deployment.id();
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let actor =
            CurrentActor::verify(credential.facts(), deployment, app, at).map_err(Failure::from)?;
        let owner = subject_id(db, deployment, app, actor.scope().subject)
            .await?
            .ok_or(Failure::NotFound)?;
        let row = registry::own_result(db, deployment, app, owner, result_id)
            .await?
            .ok_or(Failure::NotFound)?;
        self.project(db, &actor, row, app).await
    }

    /// 删除本人私存；需要版本前置和动作键。
    pub async fn delete(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        result_id: Uuid,
        expected_revision: &str,
        action_key: Uuid,
    ) -> Result<Receipt<Deleted>> {
        let admission = registry::admission(db, self.deployment.id(), app).await?;
        let revision = Revision::parse(expected_revision).ok_or(Failure::InvalidInput)?;
        let deployment = self.deployment.id();
        let now = transaction_time(db).await?;
        let deleted = on_subject(
            db,
            credential.facts(),
            deployment,
            app,
            Target::Delete(result_id, action_key),
            || now,
            async |locked| {
                locked
                    .delete(
                        action_key,
                        result_id,
                        &revision,
                        admission.reporting.receipt_ttl_ms,
                    )
                    .await
            },
        )
        .await
        .map_err(Failure::from)?;
        match deleted {
            Some(applied_at_ms) => Ok(Receipt::Applied {
                action: "delete",
                key: action_key.to_string(),
                applied_at_ms,
                result: Some(Deleted { result_id }),
            }),
            None => Ok(Receipt::Unresolved {
                action: "delete",
                key: action_key.to_string(),
            }),
        }
    }

    /// 删除原动作回执。
    pub async fn delete_receipt(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        action_key: Uuid,
    ) -> Result<Receipt<Deleted>> {
        let deployment = self.deployment.id();
        let now = transaction_time(db).await?;
        let found = on_subject(
            db,
            credential.facts(),
            deployment,
            app,
            Target::Delete(Uuid::nil(), action_key),
            || now,
            async |locked| locked.delete_receipt(action_key).await,
        )
        .await
        .map_err(Failure::from)?;
        match found {
            Some((result_id, applied_at_ms)) => Ok(Receipt::Applied {
                action: "delete",
                key: action_key.to_string(),
                applied_at_ms,
                result: Some(Deleted { result_id }),
            }),
            None => Ok(Receipt::Unresolved {
                action: "delete",
                key: action_key.to_string(),
            }),
        }
    }

    /// 公共预览；不发布。
    pub async fn publication_preview(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        result_id: Uuid,
    ) -> Result<PublicationPreviewView> {
        let admission = registry::admission(db, self.deployment.id(), app).await?;
        let deployment = self.deployment.id();
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let registration_row =
            registry::leaderboard_registration(db, self.deployment.id(), app, at.ms()).await?;
        let registration = publication_registration(registration_row.as_ref());
        let authority = self
            .publication_authority(
                db,
                credential,
                app,
                &admission.leaderboard,
                at,
                registration.as_ref(),
            )
            .await?;
        let preview = authority
            .preview(
                db,
                result_id,
                Some(&|| i64::try_from(now).unwrap_or(i64::MAX)),
            )
            .await
            .map_err(Failure::from)?;
        let state = state_name(&preview.effect.state);
        let deadline_ms = preview.fixed_expires_at_ms;
        let public_item = if preview.material.is_some() {
            current_fact(db, deployment, app, result_id, at)
                .await?
                .as_ref()
                .map(PublicItemView::of_fact)
        } else {
            None
        };
        Ok(PublicationPreviewView {
            result_id,
            publication_revision: preview.effect.revision,
            state,
            eligible: public_item.is_some(),
            public_item,
            expires_at_ms: deadline_ms,
        })
    }

    /// 确认发布；需要预览中的同一版。
    pub async fn publish(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        result_id: Uuid,
        expected_publication_revision: &str,
        action_key: Uuid,
    ) -> Result<Receipt<PublicationChange>> {
        self.publication_change(
            db,
            credential,
            app,
            result_id,
            expected_publication_revision,
            action_key,
            PublicationAction::Publish,
        )
        .await
    }

    /// 撤回公开；已撤回/未公开按当前版幂等无副作用。
    pub async fn withdraw(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        result_id: Uuid,
        expected_publication_revision: &str,
        action_key: Uuid,
    ) -> Result<Receipt<PublicationChange>> {
        self.publication_change(
            db,
            credential,
            app,
            result_id,
            expected_publication_revision,
            action_key,
            PublicationAction::Withdraw,
        )
        .await
    }

    #[allow(clippy::too_many_arguments, reason = "参数与 HTTP 合同字段一一对应")]
    async fn publication_change(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        result_id: Uuid,
        expected_revision: &str,
        action_key: Uuid,
        action: PublicationAction,
    ) -> Result<Receipt<PublicationChange>> {
        let admission = registry::admission(db, self.deployment.id(), app).await?;
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let registration_row =
            registry::leaderboard_registration(db, self.deployment.id(), app, at.ms()).await?;
        let registration = publication_registration(registration_row.as_ref());
        let authority = self
            .publication_authority(
                db,
                credential,
                app,
                &admission.leaderboard,
                at,
                registration.as_ref(),
            )
            .await?;
        let receipt = authority
            .run(
                db,
                PublicationRequest::Confirm {
                    action,
                    id: result_id,
                    key: action_key,
                    expected: expected_revision,
                    allow_first: true,
                },
                Some(&|| i64::try_from(now).unwrap_or(i64::MAX)),
            )
            .await
            .map_err(Failure::from)?;
        publication_receipt(action, action_key, receipt)
    }

    /// 发布/撤榜原动作回执。
    pub async fn publication_receipt(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        action: PublicationAction,
        action_key: Uuid,
    ) -> Result<Receipt<PublicationChange>> {
        let admission = registry::admission(db, self.deployment.id(), app).await?;
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let registration_row =
            registry::leaderboard_registration(db, self.deployment.id(), app, at.ms()).await?;
        let registration = publication_registration(registration_row.as_ref());
        let authority = self
            .publication_authority(
                db,
                credential,
                app,
                &admission.leaderboard,
                at,
                registration.as_ref(),
            )
            .await?;
        let receipt = authority
            .run(
                db,
                PublicationRequest::Receipt {
                    action,
                    key: action_key,
                },
                Some(&|| i64::try_from(now).unwrap_or(i64::MAX)),
            )
            .await
            .map_err(Failure::from)?;
        publication_receipt(action, action_key, receipt)
    }

    /// 认领预览：需要原游客秘密与当前账号双证。
    ///
    /// 游客秘密的服务端 verifier 解析尚未接入，因此保持不可用，不伪造绑定。
    pub async fn claim_preview(
        &self,
        _db: &DatabaseConnection,
        _credential: &Credential,
        _app: AppId,
        _guest_token: &str,
        _result_id: Uuid,
    ) -> Result<ClaimPreviewView> {
        Err(Failure::Unavailable)
    }

    /// 认领确认：短票绑定应用、游客、原版本、精确会话与账号。
    #[allow(clippy::too_many_arguments, reason = "参数与 HTTP 合同字段一一对应")]
    pub async fn claim(
        &self,
        _db: &DatabaseConnection,
        _credential: &Credential,
        _app: AppId,
        _guest_token: &str,
        _result_id: Uuid,
        _claim_token: &str,
        _action_key: Uuid,
    ) -> Result<Receipt<ClaimAppliedView>> {
        Err(Failure::Unavailable)
    }

    /// 登记行由调用方在同一作用域持有；authority 只借用其中的登记字段。
    async fn publication_authority<'r>(
        &self,
        db: &DatabaseConnection,
        credential: &'r Credential,
        app: AppId,
        policy: &'r registry::ApprovedPolicy,
        _at: TransactionTime,
        registration: Option<&'r PublicationRegistration<'r>>,
    ) -> Result<PublicationAuthority<'r>> {
        let deployment = self.deployment.id();
        let account = credential.account().ok_or(Failure::Unauthenticated)?;
        // 公开写入必须绑定调用方实际使用的会话，不能退回同账号的其他会话。
        let session_id = credential.session_id.ok_or(Failure::Unauthenticated)?;
        let session = publication_session(db, app, account, session_id)
            .await?
            .ok_or(Failure::Unauthenticated)?;
        Ok(PublicationAuthority {
            deployment,
            app,
            credential: credential.facts(),
            session: Uuid::from_u128(session.id as u128),
            session_expires_us: session.expires_us,
            new_publications: true,
            registration: Ok(registration),
            revision_key: &policy.revision_key,
            receipt_until_ms: policy.ends_at_ms.min(credential.facts().expires_at_ms),
        })
    }

    /// 本人列表游标：签名域区分本人与匿名投影；查询本身仍按当前主体过滤，
    /// 换账号重放同一游标只能看到自己的行。
    pub(crate) fn encode_own_cursor(&self, key: &[u8; 32], cursor: OwnPageCursor) -> String {
        encode_cursor(key, b"own", &cursor)
    }

    pub(crate) fn decode_own_cursor(&self, key: &[u8; 32], token: &str) -> Result<OwnPageCursor> {
        decode_cursor(key, b"own", token)
    }

    pub(crate) fn encode_leaderboard_cursor(
        &self,
        key: &[u8; 32],
        cursor: LeaderboardCursor,
    ) -> String {
        encode_cursor(key, b"public", &cursor)
    }

    pub(crate) fn decode_leaderboard_cursor(
        &self,
        key: &[u8; 32],
        token: &str,
    ) -> Result<LeaderboardCursor> {
        decode_cursor(key, b"public", token)
    }

    /// 匿名榜单读取；同一只读快照同时校验公开投影与节点登记资格。
    pub(crate) async fn leaderboard(
        &self,
        db: &DatabaseConnection,
        app: AppId,
        limit: usize,
        cursor: Option<LeaderboardCursor>,
    ) -> Result<LeaderboardPage> {
        let deployment = self.deployment.id();
        let authority = registry::ReadAuthority::new(db.clone(), deployment, app);
        let boundary = cursor.map(|cursor| super::private_store::public_read::Boundary {
            domain: authority.domain(),
            key: (
                cursor.completed_at_ms,
                cursor.published_at_ms,
                cursor.publication_id,
            ),
        });
        let page = super::private_store::public_read::leaderboard(
            db,
            &authority,
            authority.domain(),
            boundary,
            limit,
        )
        .await
        .map_err(Failure::from)?;
        let items = page
            .items
            .into_iter()
            .map(|value| serde_json::from_value(value).map_err(|_| Failure::Unavailable))
            .collect::<Result<Vec<_>>>()?;
        let next = page.next.map(|boundary| LeaderboardCursor {
            completed_at_ms: boundary.key.0,
            published_at_ms: boundary.key.1,
            publication_id: boundary.key.2,
        });
        Ok(LeaderboardPage {
            items,
            next_cursor: next,
            as_of_ms: page.as_of_ms,
        })
    }

    /// 匿名比较；无写入，不缓存。`comparison_key` 只用于排除本轮。
    pub(crate) async fn comparison(
        &self,
        db: &DatabaseConnection,
        app: AppId,
        summary: &Summary,
        comparison_key: Option<&str>,
    ) -> Result<Comparison> {
        let deployment = self.deployment.id();
        let authority = registry::ReadAuthority::new(db.clone(), deployment, app);
        let round = match comparison_key {
            Some(key) => super::private_store::public_read::Round::Key(key),
            None => super::private_store::public_read::Round::KnownLocal,
        };
        super::private_store::public_read::anonymous_comparison(
            db,
            &authority,
            authority.domain(),
            summary,
            round,
        )
        .await
        .map_err(Failure::from)
    }

    async fn project(
        &self,
        db: &DatabaseConnection,
        actor: &CurrentActor<'_>,
        row: RoundRow,
        app: AppId,
    ) -> Result<PrivateResult> {
        let deployment = self.deployment.id();
        let scope = actor.scope();
        let result_id = row.result_id;
        let now = actor.now();
        let record = live_record(&row, row.owner_id, scope, now)
            .map_err(Failure::from)?
            .ok_or(Failure::NotFound)?;
        let publication = match registry::publication_slot(db, deployment, app, result_id).await? {
            Some(slot) => publication_view(&record, &slot, now),
            None => PublicationView {
                state: "notPublished",
                publication_id: None,
                publication_revision: None,
                expires_at_ms: None,
            },
        };
        let round_id = registry::round_id(db, deployment, app, result_id)
            .await?
            .ok_or(Failure::Unavailable)?;
        Ok(PrivateResult {
            result_id,
            round_id,
            revision: record.revision.as_str().to_owned(),
            summary: SummaryView::of(&record.summary),
            saved_at_ms: u64::try_from(row.saved_at_ms).map_err(|_| Failure::Unavailable)?,
            retained_until_ms: record.retained_until_ms,
            publication,
            comparison_key: row.comparison_key.ok_or(Failure::Unavailable)?.to_string(),
        })
    }
}

/// 已确认发布的本人预览视图；只有可撤回的公开版返回 ID 与截止。
fn publication_view(
    record: &super::records::PrivateRecord,
    slot: &registry::PublicationSlot,
    now: TransactionTime,
) -> PublicationView {
    let Some(publication_id) = slot.publication_id else {
        return PublicationView {
            state: "withdrawn",
            publication_id: None,
            publication_revision: None,
            expires_at_ms: None,
        };
    };
    let deadline = deadline(record).unwrap_or(u64::MAX);
    if now.ms() >= deadline {
        return PublicationView {
            state: "expired",
            publication_id: Some(publication_id),
            publication_revision: Some(slot.revision(&publication_id)),
            expires_at_ms: Some(deadline),
        };
    }
    PublicationView {
        state: "published",
        publication_id: Some(publication_id),
        publication_revision: Some(slot.revision(&publication_id)),
        expires_at_ms: Some(deadline),
    }
}

fn save_receipt(effect: super::private_store::SaveEffect) -> SaveReceipt {
    SaveReceipt {
        result_id: effect.result_id,
        revision: effect.private_revision.as_str().to_owned(),
        retained_until_ms: effect.retained_until_ms,
        comparison_key: effect.comparison_key.to_string(),
    }
}

fn publication_receipt(
    action: PublicationAction,
    key: Uuid,
    receipt: PublicationReceipt,
) -> Result<Receipt<PublicationChange>> {
    let name = match action {
        PublicationAction::Publish => "publish",
        PublicationAction::Withdraw => "unpublish",
    };
    match receipt {
        PublicationReceipt::Applied { at, effect } => Ok(Receipt::Applied {
            action: name,
            key: key.to_string(),
            applied_at_ms: at,
            result: effect.map(|effect| PublicationChange {
                result_id: effect.result_id,
                publication_revision: effect.revision,
                state: state_name(&effect.state),
                expires_at_ms: effect.expires_at_ms.unwrap_or_default(),
            }),
        }),
        PublicationReceipt::Unresolved => Ok(Receipt::Unresolved {
            action: name,
            key: key.to_string(),
        }),
    }
}

fn state_name(state: &PublicationState) -> &'static str {
    match state {
        PublicationState::NotPublished => "notPublished",
        PublicationState::Published => "published",
        PublicationState::Withdrawn => "withdrawn",
        PublicationState::Expired => "expired",
    }
}

fn reporting_policy(policy: &registry::ApprovedPolicy) -> ReportingPolicy {
    ReportingPolicy {
        notice: policy.notice.clone(),
        retention_ms: policy.retention_ms,
        max_future_skew_ms: policy.max_future_skew_ms,
        max_submit_age_ms: policy.max_submit_age_ms,
    }
}

/// 把登记行映射成领域层的注册事实；返回值由调用方持有并与 authority 同寿命。
fn publication_registration<'a>(
    row: Option<&'a registry::RegistrationRow>,
) -> Option<PublicationRegistration<'a>> {
    row.map(|registration| PublicationRegistration {
        deployment: registration.deployment,
        app: registration.app,
        node: registration.node.clone(),
        method: registration.method.clone(),
        method_revision: &registration.revision,
        revision: &registration.revision,
        node_label: registration.node_label.clone(),
        ends_at_ms: registration.ends_at_ms,
        maxima: registration.maxima,
    })
}

/// 与登记表连接的会话事实；发布事务最后仍由领域层复核会话期限。
struct PublicationSession {
    id: i64,
    expires_us: i64,
}

/// 精确会话行的到期时刻；`id` 是原会话引用，不是调用方可自报的值。
async fn publication_session(
    db: &impl ConnectionTrait,
    app: AppId,
    user: Uuid,
    id: i64,
) -> Result<Option<PublicationSession>> {
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT (extract(epoch FROM expires_at)*1000000)::bigint AS expires_us
             FROM miniapp_sessions
             WHERE id=$1 AND app_id=$2 AND user_id=$3 AND revoked_at IS NULL
               AND expires_at > clock_timestamp()",
            [id.into(), app.as_uuid().into(), user.into()],
        ))
        .await
        .map_err(|_| Failure::Unavailable)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(PublicationSession {
        id,
        expires_us: row
            .try_get("", "expires_us")
            .map_err(|_| Failure::Unavailable)?,
    }))
}

/// 游标：HMAC 覆盖用途域、序列化负载与作用域键；篡改或跨作用域一律 422。
fn encode_cursor<T: serde::Serialize>(key: &[u8; 32], domain: &[u8], value: &T) -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;
    let payload = serde_json::to_vec(value).expect("游标负载可序列化");
    let payload = B64.encode(payload);
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("游标键长度固定");
    mac.update(domain);
    mac.update(&[0]);
    mac.update(payload.as_bytes());
    let signature = B64.encode(mac.finalize().into_bytes());
    format!("{payload}.{signature}")
}

fn decode_cursor<T: serde::de::DeserializeOwned>(
    key: &[u8; 32],
    domain: &[u8],
    token: &str,
) -> Result<T> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;
    if token.len() > 512 {
        return Err(Failure::InvalidInput);
    }
    let (payload, signature) = token.split_once('.').ok_or(Failure::InvalidInput)?;
    let signature = B64.decode(signature).map_err(|_| Failure::InvalidInput)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("游标键长度固定");
    mac.update(domain);
    mac.update(&[0]);
    mac.update(payload.as_bytes());
    mac.verify_slice(&signature)
        .map_err(|_| Failure::InvalidInput)?;
    let bytes = B64.decode(payload).map_err(|_| Failure::InvalidInput)?;
    serde_json::from_slice(&bytes).map_err(|_| Failure::InvalidInput)
}
