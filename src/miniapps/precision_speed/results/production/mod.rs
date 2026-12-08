//! 成绩/榜单的生产适配：把领域事务接到会话、部署配置与 HTTP 调用方。
//!
//! 上榜与匿名比较是产品直接功能（D-10），不设部署开关：发布、榜单读取与匿名比较
//! 始终可用，对外文案也不得使用「功能未启用」这类表述。
//! 唯一的部署受理范围来自 `reporting_enabled`：它决定是否接收用户成绩上报，
//! 属履行服务所必需。

pub(crate) mod registry;

use std::{collections::HashMap, num::NonZeroU32, sync::Mutex};

use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DbBackend, IsolationLevel, Statement,
    TransactionTrait, prelude::Uuid,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{
    private_store::{
        RoundRow, SaveInput, StoreError, StoredSave, Target,
        claim::{
            ClaimAuthority, ClaimInput, ClaimPolicy, ClaimReply, Receipt as ClaimReceipt, Secret,
            issue_guest,
        },
        on_subject, policy_from_config,
        publication::{
            Action as PublicationAction, Authority as PublicationAuthority, CurrentFact,
            Receipt as PublicationReceipt, Registration as PublicationRegistration,
            Request as PublicationRequest, State as PublicationState, deadline, live_record,
            read_current,
        },
    },
    public_projection::{Comparison, PUBLIC_WINDOW_MS, PublicItem, ReadError},
    scope::{CredentialFacts, CurrentActor, Denial, Revision, Scope, Subject, TransactionTime},
    summary::{MAX_SAFE, Summary},
};
use crate::{
    miniapps::precision_speed::{
        community::posts::{Cursor, CursorError},
        quota::QuotaWindow,
        startup::ResultsSettings,
    },
    platform::{applications::AppId, auth::Authenticated},
};

/// 认证层需要的游客身份事实（主体 + 到期）：只转发，不另建类型。
pub(crate) use super::private_store::claim::Guest;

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

/// 保存结果：部署侧关停自动上报时不写入，并显式返回 `Disabled` 而非伪造成功。
pub enum SaveOutcome {
    /// 已按原动作保存或返回原效果。
    Applied(Receipt<SaveReceipt>),
    /// 部署配置关闭自动上报：本轮未写入，不产生原动作，但仍给出 `Receipt` 判别联合。
    Disabled(Receipt<SaveReceipt>),
}

/// 上报意图。`auto` 是测速结束后的自动上报，`explicit` 是用户在客户端主动选择上传。
///
/// 只有 `auto` 受部署开关 `reporting_enabled` 约束：用户显式选择的记录必定上传，
/// 部署方无权拦截，否则用户会以为已保存而实际丢失。两种意图都不放宽资格判定。
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SaveIntent {
    #[default]
    Auto,
    Explicit,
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
    pub result_revision: String,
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
    pub result_revision: String,
    pub retained_until_ms: u64,
    pub comparison_key: String,
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Deleted {
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
}

/// 公开预览：`eligible` 是这次能否公开，`publicItem` 是当前已公开项（未公开时为空），
/// `expiresAtMs` 仍是固定截止。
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

/// 游客凭证签发结果；秘密原文只在这里交付一次，服务端只留摘要。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestCredentialView {
    pub guest_token: String,
    pub expires_at_ms: u64,
}

/// 认领预览。
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClaimPreviewView {
    pub claim_token: String,
    pub expires_at_ms: u64,
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
    pub result_revision: String,
    pub summary: SummaryView,
    pub retained_until_ms: u64,
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClaimAppliedView {
    #[schema(value_type = String, format = "uuid")]
    pub result_id: Uuid,
    pub result_revision: String,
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

/// 榜单游标：负载就是上一页最后一行的榜单键，缺任一项都无法续翻。
/// 键位曾随排序口径变过，旧形状令牌因此直接判为无效（`cursor_invalid`），不做兼容。
/// 旧令牌若用 `serde(default)` 补齐，调用方拿旧位置去比新键只会静静漏行。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardCursor {
    pub download_bps: u64,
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
    /// 部署未接收本轮上报：没有写入任何行，因此只有动作与键。
    Disabled {
        action: &'static str,
        key: String,
    },
}

/// 社区附件狭接口的请求：调用方只给出自己的应用、当前登录主体、原会话行与请求里的引用。
pub struct AttachmentRequest<'a> {
    pub app: AppId,
    pub user: Uuid,
    /// 当前请求精确命中的会话行；不是调用方可自报的值。
    pub session_row: i64,
    pub result_id: Uuid,
    /// 成绩的 `resultRevision`，不透明，不解析为数字。
    pub expected_revision: &'a str,
}

/// 附件读数：只有公开快照需要的三个数，不含节点、方法、成绩 ID 或原报告。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachmentReadings {
    pub download_bps: u64,
    pub upload_bps: u64,
    pub latency_ms: u64,
}

/// 狭接口的回答。跨应用、非本人、已删除与已过期同为 [`Attachment::NotAllowed`]：
/// 调用方无法据此区分「不存在」与「不是你的」，因此对外一律不暴露存在性。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attachment {
    Readings(AttachmentReadings),
    NotAllowed,
    RevisionMismatch,
}

/// 装配期确定的部署标识与成绩配置；秘密或配置缺失时整体不装配。
pub struct DeploymentKeys {
    deployment: Deployment,
    settings: ResultsSettings,
    /// 本部署的下行来源令牌；随每条被接受的成绩落库，供事后核对读数来源。
    download_source: &'static str,
}

impl DeploymentKeys {
    #[must_use]
    pub const fn new(
        deployment: Uuid,
        settings: ResultsSettings,
        download_source: &'static str,
    ) -> Self {
        Self {
            deployment: Deployment::new(deployment),
            settings,
            download_source,
        }
    }

    pub(crate) fn install(self, ctx: &loco_rs::app::AppContext) -> loco_rs::Result<()> {
        ctx.shared_store.insert(std::sync::Arc::new(Results::new(
            self.deployment,
            self.settings,
            self.download_source,
        )));
        Ok(())
    }
}

/// 生产网关；所有写方法都显式要求已解析凭证。
pub struct Results {
    deployment: Deployment,
    settings: ResultsSettings,
    download_source: &'static str,
    /// 匿名签发的应用级配额。
    ///
    /// 签发不需要任何凭据，且每次请求都写一行库，不设上限时放大成本几乎为零；
    /// 这是资源耗尽防护，不是业务限制。键只来自已解析的应用绑定，因此表长有界。
    issue_quota: Mutex<HashMap<AppId, QuotaWindow>>,
}

/// 匿名签发的应用级配额（每分钟）。
///
/// 真实客户端 24 小时才需要一次（`guest_ttl_ms`），页面重载后重签也远低于每秒一次；
/// 取 60 只为把无人值守的写入放大压到与公开自查同一量级，不承担业务上的频率判断。
const ISSUE_PER_MINUTE: NonZeroU32 = match NonZeroU32::new(60) {
    Some(limit) => limit,
    None => panic!("签发配额必须是正数"),
};

impl Results {
    #[must_use]
    pub fn new(
        deployment: Deployment,
        settings: ResultsSettings,
        download_source: &'static str,
    ) -> Self {
        Self {
            deployment,
            settings,
            download_source,
            issue_quota: Mutex::default(),
        }
    }

    #[must_use]
    pub const fn deployment(&self) -> Deployment {
        self.deployment
    }

    /// 部署配置；HTTP 层据此决定上报政策与上榜/比较开关。
    #[must_use]
    pub const fn settings(&self) -> &ResultsSettings {
        &self.settings
    }

    pub(crate) fn in_context(ctx: &loco_rs::app::AppContext) -> Option<std::sync::Arc<Self>> {
        ctx.shared_store.get::<std::sync::Arc<Self>>()
    }

    /// 取用一次匿名签发配额。
    ///
    /// 超限返回距配额窗重置的整秒数，调用方据此回 `429` + `Retry-After`；
    /// 配额必须在落库前取，否则限流挡不住它本来要防的那次写入。
    pub(crate) fn admit_issue(&self, app: AppId) -> std::result::Result<(), u64> {
        self.issue_quota
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(app)
            .or_default()
            .take(tokio::time::Instant::now(), ISSUE_PER_MINUTE)
    }

    /// 签发游客身份凭证：绑定本部署与本应用，有效期取 `results.guest_ttl_ms`。
    pub async fn issue_guest(
        &self,
        db: &DatabaseConnection,
        app: AppId,
    ) -> Result<GuestCredentialView> {
        let now = now_ms(db).await?;
        // 到期时刻也必须是可安全传输的整数毫秒，跟游客凭证列的 CHECK 同一上界。
        let expires_at_ms = now
            .checked_add(self.settings.guest_ttl_ms)
            .filter(|end| *end <= MAX_SAFE)
            .ok_or(Failure::Unavailable)?;
        let secret = issue_guest(db, self.deployment.id(), app, expires_at_ms)
            .await
            .map_err(Failure::from)?;
        Ok(GuestCredentialView {
            guest_token: secret.to_token(),
            expires_at_ms,
        })
    }

    /// 解析 `Authorization: PrecisionGuest <opaque>`；未知、已撤销或已过期一律未认证。
    pub async fn resolve_guest(
        &self,
        db: &DatabaseConnection,
        app: AppId,
        token: &str,
    ) -> Result<Guest> {
        let secret = Secret::parse(token).ok_or(Failure::Unauthenticated)?;
        super::private_store::claim::resolve_guest(db, self.deployment.id(), app, &secret)
            .await
            .map_err(Failure::from)?
            .ok_or(Failure::Unauthenticated)
    }

    /// 认领政策：短票与回执期限来自部署配置，没有额外的部署级认领截止。
    ///
    /// 真正的边界是游客凭证、精确会话行与成绩保留期；存储层签发短票时已取三者最早到期，
    /// 所以这里不再叠第二层开关。
    fn claim_policy(&self) -> ClaimPolicy {
        ClaimPolicy {
            ends_at_ms: MAX_SAFE,
            ticket_ttl_ms: self.settings.claim_ticket_ttl_ms,
            receipt_ttl_ms: self.settings.receipt_ttl_ms,
        }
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

/// 公开写路径的时钟闭包按微秒取值；`now_ms` 只到毫秒，必须显式换算。
///
/// 直接把毫秒当微秒传下去会被 `session_time` 再除以 1000，落到 1970 年，
/// 随后被主体时钟下界判成不可用——对外表现为原本可用的预览/公开/撤回返回 503。
fn micros(ms_value: u64) -> impl Fn() -> i64 {
    move || i64::try_from(ms_value).map_or(i64::MAX, |value| value.saturating_mul(1_000))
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
    ///
    /// 部署配置关闭自动上报时在开启事务前返回 `Disabled`：不写任何行，也不占原动作键。
    /// 只有 `intent = auto` 会被拦；`explicit` 是用户显式选择，必定写入。
    /// 关停是部署侧动作，客户端无权逐人改写，因此已保存轮次的自动重放同样只得到
    /// `Disabled`——回执仍是同一个 `Receipt` 判别联合，语义是「本站不接收自动上报」。
    pub async fn save(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        round: Uuid,
        summary: &Summary,
        intent: SaveIntent,
    ) -> Result<SaveOutcome> {
        // 两个条件都要满足才拦：关停只约束自动上报，用户显式选择必定写入。
        if intent == SaveIntent::Auto && !self.settings.reporting_enabled {
            return Ok(SaveOutcome::Disabled(Receipt::Disabled {
                action: "save",
                key: round.to_string(),
            }));
        }
        let policy = policy_from_config(&self.settings, self.download_source);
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
                let input = SaveInput { round, summary };
                locked
                    .save(&input, &policy, self.settings.receipt_ttl_ms)
                    .await
            },
        )
        .await
        .map_err(Failure::from)?;
        match stored {
            StoredSave::Created(effect) => Ok(SaveOutcome::Applied(Receipt::Applied {
                action: "save",
                key: round.to_string(),
                applied_at_ms: effect.applied_at_ms,
                result: Some(save_receipt(effect)),
            })),
            StoredSave::Original(effect) => Ok(SaveOutcome::Applied(Receipt::Applied {
                action: "save",
                key: round.to_string(),
                applied_at_ms: effect.applied_at_ms,
                result: Some(save_receipt(effect)),
            })),
            StoredSave::Redacted { applied_at_ms } => Ok(SaveOutcome::Applied(Receipt::Applied {
                action: "save",
                key: round.to_string(),
                applied_at_ms,
                result: None,
            })),
            StoredSave::Unresolved => Ok(SaveOutcome::Applied(Receipt::Unresolved {
                action: "save",
                key: round.to_string(),
            })),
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
        let deployment = self.deployment.id();
        let now = transaction_time(db).await?;
        let stored = on_subject(
            db,
            credential.facts(),
            deployment,
            app,
            Target::OriginRound(round),
            || now,
            async |locked| locked.save_receipt(round).await,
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

    /// 附件事实：同应用、当前登录本人、未删除未过期的私存记录才给读数。
    ///
    /// 只读，不写成绩域任何行。会话行与当前时钟都在本域复核，调用方不能自报：
    /// 迁到别的应用、换成别人的记录、已删除或已过保留期的行都不会给出事实。
    pub async fn attachment(
        &self,
        db: &impl ConnectionTrait,
        request: AttachmentRequest<'_>,
    ) -> Result<Attachment> {
        let deployment = self.deployment.id();
        let expected = Revision::parse(request.expected_revision).ok_or(Failure::InvalidInput)?;
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let Some(session) =
            publication_session(db, request.app, request.user, request.session_row).await?
        else {
            return Err(Failure::Unauthenticated);
        };
        let expires_at_ms = u64::try_from(session.expires_us)
            .map(|micros| micros / 1_000)
            .map_err(|_| Failure::Unavailable)?;
        let credential = Credential::new(
            Scope {
                deployment,
                app: request.app,
                subject: Subject::Account(request.user),
            },
            expires_at_ms,
            false,
        );
        let actor = CurrentActor::verify(credential.facts(), deployment, request.app, at)
            .map_err(Failure::from)?;
        let scope = actor.scope();
        let Some(owner) = subject_id(db, deployment, request.app, scope.subject).await? else {
            return Ok(Attachment::NotAllowed);
        };
        let Some(row) =
            registry::own_result(db, deployment, request.app, owner, request.result_id).await?
        else {
            return Ok(Attachment::NotAllowed);
        };
        let confirmed = row.scoped_record(owner, scope, at).map_err(Failure::from)?;
        match super::records::attachment(
            &actor,
            at,
            request.result_id,
            &expected,
            confirmed.as_ref(),
        ) {
            Ok(fact) => {
                let [download_bps, upload_bps, latency_ms] = fact.summary.readings();
                Ok(Attachment::Readings(AttachmentReadings {
                    download_bps,
                    upload_bps,
                    latency_ms,
                }))
            }
            // 版本不符只可能出现在有权本人的行上：其余情形已在上面折成 NotAllowed。
            Err(Denial::RevisionConflict) => Ok(Attachment::RevisionMismatch),
            Err(Denial::NotFound) => Ok(Attachment::NotAllowed),
            Err(error) => Err(Failure::from(error)),
        }
    }

    /// 删除本人私存；需要版本前置和动作键。上报开关不影响删除。
    pub async fn delete(
        &self,
        db: &DatabaseConnection,
        credential: &Credential,
        app: AppId,
        result_id: Uuid,
        expected_revision: &str,
        action_key: Uuid,
    ) -> Result<Receipt<Deleted>> {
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
                        self.settings.receipt_ttl_ms,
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
        let deployment = self.deployment.id();
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let registration = self
            .publication_registration(db, app, credential, result_id)
            .await?;
        let authority = self
            .publication_authority(db, credential, app, at, registration.as_ref())
            .await?;
        let preview = authority
            .preview(db, result_id, Some(&micros(now)))
            .await
            .map_err(Failure::from)?;
        let state = state_name(&preview.effect.state);
        let deadline_ms = preview.fixed_expires_at_ms;
        // `publicItem` 是当前已公开项，未公开时为空；`eligible` 是这次能否公开，
        // 只能取自本次预览算出的待公开材料。用当前公开项推 `eligible` 会让首次上榜
        // 永远不合格（公开投影还没写，自然没有公开项）。
        let eligible = preview.material.is_some();
        let public_item = current_fact(db, deployment, app, result_id, at)
            .await?
            .as_ref()
            .map(PublicItemView::of_fact);
        Ok(PublicationPreviewView {
            result_id,
            publication_revision: preview.effect.revision,
            state,
            eligible,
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
    ///
    /// 撤回不受任何部署开关影响，本人始终能撤回自己的公开：否则记录会一直挂在
    /// 公开投影上，用户没有其他退出路径。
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
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let registration = self
            .publication_registration(db, app, credential, result_id)
            .await?;
        let authority = self
            .publication_authority(db, credential, app, at, registration.as_ref())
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
                Some(&micros(now)),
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
        let now = now_ms(db).await?;
        let at = TransactionTime::new(now, 0).map_err(Failure::from)?;
        let registration = self
            .publication_registration(db, app, credential, Uuid::nil())
            .await?;
        let authority = self
            .publication_authority(db, credential, app, at, registration.as_ref())
            .await?;
        let receipt = authority
            .run(
                db,
                PublicationRequest::Receipt {
                    action,
                    key: action_key,
                },
                Some(&micros(now)),
            )
            .await
            .map_err(Failure::from)?;
        publication_receipt(action, action_key, receipt)
    }

    /// 认领预览：需要原游客秘密与当前账号双证。
    ///
    /// 短票绑定应用、游客主体、原结果版本、精确会话行和目标账号，取这几项与成绩保留期
    /// 的最早到期；不批量、不自动确认。
    pub async fn claim_preview(
        &self,
        db: &DatabaseConnection,
        account: &Authenticated,
        app: AppId,
        guest_token: &str,
        result_id: Uuid,
    ) -> Result<ClaimPreviewView> {
        let guest = Secret::parse(guest_token).ok_or(Failure::Unauthenticated)?;
        let policy = self.claim_policy();
        let authority = ClaimAuthority {
            deployment: self.deployment.id(),
            app,
            account,
            guest: &guest,
        };
        let reply = authority
            .run(db, ClaimInput::Preview(result_id), Some(&policy), None)
            .await
            .map_err(Failure::from)?;
        // `Preview` 输入只会得到预览；其余分支属于输入与回复错配。
        let ClaimReply::Preview(preview) = reply else {
            return Err(Failure::Unavailable);
        };
        Ok(ClaimPreviewView {
            claim_token: preview.secret.to_token(),
            expires_at_ms: preview.expires_at_ms,
            result_id: preview.record.result_id,
            result_revision: preview.record.revision.as_str().to_owned(),
            summary: SummaryView::of(&preview.record.summary),
            retained_until_ms: preview.record.retained_until_ms,
        })
    }

    /// 认领确认：短票绑定应用、游客、原版本、精确会话与账号。
    ///
    /// 失败与失效的分工（因为「已提交」与「未提交」都不可伪造）：
    /// - 同账号换了一条会话、或游客秘密不属于任何在世凭证：`401`，不补签、不改绑。
    /// - 结果已属别的账号、或版本已变：`409 claim_conflict`；相同动作键换短票：`409 idempotency_conflict`。
    /// - 短票自身过期：回 `outcome:"unresolved"`（`200`）而不是冲突——过期只说明无法核实，
    ///   不能断言未提交；同理不能拿另一张短票兑换已生效的原动作。
    #[allow(clippy::too_many_arguments, reason = "参数与 HTTP 合同字段一一对应")]
    pub async fn claim(
        &self,
        db: &DatabaseConnection,
        account: &Authenticated,
        app: AppId,
        guest_token: &str,
        result_id: Uuid,
        claim_token: &str,
        action_key: Uuid,
    ) -> Result<Receipt<ClaimAppliedView>> {
        let guest = Secret::parse(guest_token).ok_or(Failure::Unauthenticated)?;
        let ticket = Secret::parse(claim_token).ok_or(Failure::InvalidInput)?;
        let policy = self.claim_policy();
        let authority = ClaimAuthority {
            deployment: self.deployment.id(),
            app,
            account,
            guest: &guest,
        };
        let reply = authority
            .run(
                db,
                ClaimInput::Confirm {
                    result: result_id,
                    action: action_key,
                    ticket: &ticket,
                },
                Some(&policy),
                None,
            )
            .await
            .map_err(Failure::from)?;
        let ClaimReply::Receipt(receipt) = reply else {
            return Err(Failure::Unavailable);
        };
        Ok(claim_receipt(action_key, receipt))
    }

    /// 认领原动作回执；查不到或超出回执窗时如实返回 `unresolved`。
    pub async fn claim_action_receipt(
        &self,
        db: &DatabaseConnection,
        account: &Authenticated,
        app: AppId,
        guest_token: &str,
        action_key: Uuid,
    ) -> Result<Receipt<ClaimAppliedView>> {
        let guest = Secret::parse(guest_token).ok_or(Failure::Unauthenticated)?;
        let authority = ClaimAuthority {
            deployment: self.deployment.id(),
            app,
            account,
            guest: &guest,
        };
        let reply = authority
            .run(db, ClaimInput::Receipt(action_key), None, None)
            .await
            .map_err(Failure::from)?;
        let ClaimReply::Receipt(receipt) = reply else {
            return Err(Failure::Unavailable);
        };
        Ok(claim_receipt(action_key, receipt))
    }

    /// 登记行由调用方在同一作用域持有；authority 只借用其中的登记字段。
    async fn publication_authority<'r>(
        &self,
        db: &DatabaseConnection,
        credential: &'r Credential,
        app: AppId,
        _at: TransactionTime,
        registration: Option<&'r PublicationRegistration>,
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
            revision_key: registry::revision_key(deployment, app),
            receipt_until_ms: credential.facts().expires_at_ms,
        })
    }

    /// 从本人当前私存行构造公开登记事实；节点标签取自当前目录事实。
    /// 没有私存行或节点标签缺失时返回 `None`，公开写入保持不合格。
    async fn publication_registration(
        &self,
        db: &DatabaseConnection,
        app: AppId,
        credential: &Credential,
        result_id: Uuid,
    ) -> Result<Option<PublicationRegistration>> {
        let deployment = self.deployment.id();
        let Some(account) = credential.account() else {
            return Ok(None);
        };
        let scope = Scope {
            deployment,
            app,
            subject: Subject::Account(account),
        };
        let Some(owner) = subject_id(db, deployment, app, scope.subject).await? else {
            return Ok(None);
        };
        let Some(row) = registry::own_result(db, deployment, app, owner, result_id).await? else {
            return Ok(None);
        };
        let Some(method_revision) = row.method_revision.clone() else {
            return Ok(None);
        };
        let (node, method) = row
            .summary
            .as_ref()
            .and_then(|summary| serde_json::from_value::<Summary>(summary.clone()).ok())
            .map_or_else(
                || (String::new(), String::new()),
                |summary| {
                    let (node, method) = summary.node_method();
                    (node.to_owned(), method.to_owned())
                },
            );
        if node.is_empty() {
            return Ok(None);
        }
        let Some(label) = registry::node_label(db, app, &node).await? else {
            return Ok(None);
        };
        let method_revision = Revision::parse(&method_revision).ok_or(Failure::Unavailable)?;
        Ok(Some(PublicationRegistration {
            deployment,
            app,
            node,
            method,
            method_revision,
            revision: registry::publication_revision(app),
            node_label: label,
        }))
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
        let authority = registry::ReadAuthority::new(db.clone(), deployment, app, None);
        let boundary = cursor.map(|cursor| super::private_store::public_read::Boundary {
            domain: authority.domain(),
            key: (
                cursor.download_bps,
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
            download_bps: boundary.key.0,
            completed_at_ms: boundary.key.1,
            published_at_ms: boundary.key.2,
            publication_id: boundary.key.3,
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
        let authority = registry::ReadAuthority::new(
            db.clone(),
            deployment,
            app,
            Some(self.settings.max_readings()),
        );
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
            result_revision: record.revision.as_str().to_owned(),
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
        result_revision: effect.private_revision.as_str().to_owned(),
        retained_until_ms: effect.retained_until_ms,
        comparison_key: effect.comparison_key.to_string(),
    }
}

/// 认领回执：`Redacted` 仍保留动作时效，但不回放已脱敏的载荷。
fn claim_receipt(key: Uuid, receipt: ClaimReceipt) -> Receipt<ClaimAppliedView> {
    match receipt {
        ClaimReceipt::Applied(effect) => Receipt::Applied {
            action: "claim",
            key: key.to_string(),
            applied_at_ms: effect.applied_at_ms,
            result: Some(ClaimAppliedView {
                result_id: effect.result_id,
                result_revision: effect.private_revision.as_str().to_owned(),
                retained_until_ms: effect.retained_until_ms,
                comparison_key: effect.comparison_key.to_string(),
            }),
        },
        ClaimReceipt::Redacted(applied_at_ms) => Receipt::Applied {
            action: "claim",
            key: key.to_string(),
            applied_at_ms,
            result: None,
        },
        ClaimReceipt::Unresolved => Receipt::Unresolved {
            action: "claim",
            key: key.to_string(),
        },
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

/// 成绩列表作用域：本人私存与匿名榜单的游标不能互换。
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum CursorScope {
    Own,
    Leaderboard,
}

/// 本人列表游标：查询本身按当前主体过滤，换账号重放同一游标只能看到自己的行。
pub(crate) fn encode_own_cursor(cursor: OwnPageCursor) -> Result<String> {
    encode_cursor(CursorScope::Own, cursor)
}

pub(crate) fn decode_own_cursor(token: &str) -> Result<OwnPageCursor> {
    decode_cursor(CursorScope::Own, token)
}

pub(crate) fn encode_leaderboard_cursor(cursor: LeaderboardCursor) -> Result<String> {
    encode_cursor(CursorScope::Leaderboard, cursor)
}

pub(crate) fn decode_leaderboard_cursor(token: &str) -> Result<LeaderboardCursor> {
    decode_cursor(CursorScope::Leaderboard, token)
}

/// 游标：与社区共用同一套不签名令牌，只用作用域区分本人列表与匿名榜单。
fn encode_cursor<P: Serialize>(scope: CursorScope, after: P) -> Result<String> {
    Cursor { scope, after }.encode().map_err(Failure::from)
}

fn decode_cursor<P: DeserializeOwned>(scope: CursorScope, token: &str) -> Result<P> {
    Cursor::<CursorScope, P>::decode(token, &scope)
        .map(|cursor| cursor.after)
        .map_err(Failure::from)
}

impl From<CursorError> for Failure {
    fn from(value: CursorError) -> Self {
        match value {
            CursorError::Invalid => Self::InvalidInput,
            CursorError::Unencodable => Self::Unavailable,
        }
    }
}
