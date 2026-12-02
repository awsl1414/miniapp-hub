use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, FromQueryResult,
    IsolationLevel, QueryResult, Statement, TransactionTrait, prelude::Uuid,
};

use super::{
    preference::{PreferenceAction, PreferenceDecision, ReportingPreference, default_preference},
    records::{OriginalSave, PrivateRecord, ReportingPolicy, SaveContext, SaveDecision, SaveKey},
    scope::{CredentialFacts, CurrentActor, Denial, Revision, Scope, Subject, TransactionTime},
    summary::{MAX_SAFE, Summary, SummaryDigest},
};

pub(crate) use super::records::{ReceiptView, SaveInput, SaveSlot};

#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    #[error("成绩私存操作未获准：{0:?}")]
    Denied(Denial),
    #[error("成绩私存状态不一致")]
    Invariant,
    #[error("成绩私存事务失败")]
    Db(#[from] DbErr),
}

impl From<Denial> for StoreError {
    fn from(value: Denial) -> Self {
        Self::Denied(value)
    }
}

pub(crate) type Result<T> = std::result::Result<T, StoreError>;

macro_rules! sql {
    ($text:expr $(, $value:expr)* $(,)?) => {
        Statement::from_sql_and_values(DbBackend::Postgres, $text, [$($value.into()),*])
    };
}

fn decode<T: FromQueryResult>(row: QueryResult) -> Result<T> {
    Ok(T::from_query_result(&row, "")?)
}

fn ms(value: i64) -> Result<u64> {
    u64::try_from(value)
        .ok()
        .filter(|v| *v <= MAX_SAFE)
        .ok_or(StoreError::Invariant)
}

fn number(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| StoreError::Invariant)
}

fn token(value: &str) -> Result<Revision> {
    Revision::parse(value).ok_or(StoreError::Invariant)
}

fn window(now: TransactionTime, duration: u64) -> Result<i64> {
    now.ms()
        .checked_add(duration)
        .filter(|end| duration > 0 && *end <= MAX_SAFE)
        .map_or(Err(Denial::Unavailable.into()), number)
}

fn subject_parts(scope: Scope) -> (i16, Uuid) {
    match scope.subject {
        Subject::Guest(id) => (1, id),
        Subject::Account(id) => (2, id),
    }
}

#[derive(FromQueryResult)]
struct SubjectRow {
    id: i64,
    clock_floor_ms: i64,
}

pub(crate) struct LockedSubject<'a> {
    pub(crate) tx: &'a DatabaseTransaction,
    pub(crate) id: i64,
    pub(crate) actor: CurrentActor<'a>,
    /// 用户级上报开关；缺行按默认开启处理。
    pub(crate) reporting: ReportingPreference,
    pub(crate) now: TransactionTime,
    target: Target,
    pub(crate) round: Option<RoundRow>,
    pub(crate) publication: Option<publication::PublicationRow>,
}

pub(crate) async fn on_subject<T>(
    db: &DatabaseConnection,
    credential: &CredentialFacts,
    deployment: Uuid,
    app: crate::platform::applications::AppId,
    target: Target,
    clock: impl FnOnce() -> u64,
    work: impl AsyncFnOnce(LockedSubject<'_>) -> Result<T>,
) -> Result<T> {
    let tx = db
        .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
        .await?;
    let result = on_subject_tx(&tx, credential, deployment, app, target, clock, work).await;
    // 持久化已观察的下界，即使业务拒绝也不能因时钟回拨重开窗口。任何存储错误整笔回滚。
    match result {
        Ok(_) | Err(StoreError::Denied(_)) => tx.commit().await?,
        Err(_) => tx.rollback().await?,
    }
    result
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Preference,
    OriginRound(Uuid),
    OwnerResult(Uuid),
    Delete(Uuid, Uuid),
    Publication(Uuid, publication::Action, Uuid),
    PublicationReceipt(publication::Action, Uuid),
}

// 真实单证接线仍须在外层事务先锁认证与政策权威。
async fn on_subject_tx<T>(
    tx: &DatabaseTransaction,
    credential: &CredentialFacts,
    deployment: Uuid,
    app: crate::platform::applications::AppId,
    target: Target,
    clock: impl FnOnce() -> u64,
    work: impl AsyncFnOnce(LockedSubject<'_>) -> Result<T>,
) -> Result<T> {
    on_subject_tx_clock(
        tx,
        credential,
        deployment,
        app,
        target,
        async |_| Ok(clock()),
        work,
    )
    .await
}

async fn on_subject_tx_clock<T>(
    tx: &DatabaseTransaction,
    credential: &CredentialFacts,
    deployment: Uuid,
    app: crate::platform::applications::AppId,
    target: Target,
    clock: impl AsyncFnOnce(&DatabaseTransaction) -> Result<u64>,
    work: impl AsyncFnOnce(LockedSubject<'_>) -> Result<T>,
) -> Result<T> {
    let scope = credential.scope;
    if scope.deployment != deployment || scope.app != app || credential.revoked {
        return Err(Denial::Unauthenticated.into());
    }
    let setup = tx.begin().await?;
    let row = lock_subject(&setup, scope).await?;
    let round = match target {
        Target::OriginRound(id) => lock_round(&setup, row.id, RoundKey::OriginRound(id)).await?,
        Target::OwnerResult(id) | Target::Delete(id, _) | Target::Publication(id, _, _) => {
            lock_round(&setup, row.id, RoundKey::OwnerResult(id)).await?
        }
        Target::PublicationReceipt(action, key) => {
            match publication::original(&setup, row.id, action, key, false).await? {
                Some(original) => {
                    lock_round(&setup, row.id, RoundKey::OwnerResult(original.result_id)).await?
                }
                None => None,
            }
        }
        Target::Preference => None,
    };
    let target_publication = match target {
        Target::Delete(id, action) => {
            setup.query_one_raw(sql!("SELECT action_id FROM precision_speed_private_actions WHERE subject_scope_id=$1 AND action=3 AND action_id=$2 FOR UPDATE", row.id, action)).await?;
            Some(id)
        }
        Target::Publication(id, action, key) => {
            publication::original(&setup, row.id, action, key, true).await?;
            Some(id)
        }
        Target::PublicationReceipt(action, key) => {
            publication::original(&setup, row.id, action, key, true).await?;
            None
        }
        _ => None,
    };
    let publication = match target_publication.filter(|_| round.is_some()) {
        Some(id) => publication::current(&setup, scope, id, true).await?,
        None => None,
    };
    let reporting = lock_preference(&setup, scope).await?;
    let verified = async {
        let now = TransactionTime::new(clock(&setup).await?, ms(row.clock_floor_ms)?)?;
        let actor = CurrentActor::verify(credential, deployment, app, now)?;
        Ok::<_, StoreError>((now, actor))
    }
    .await;
    let (now, actor) = match verified {
        Ok(value) => value,
        Err(error) => {
            setup.rollback().await?;
            return Err(error);
        }
    };
    setup.commit().await?;
    advance_floor(tx, row.id, now).await?;
    // 拒绝仍可持久化已观测时间，但业务部分写必须回滚。
    let operation = tx.begin().await?;
    let result = work(LockedSubject {
        tx: &operation,
        id: row.id,
        actor,
        reporting,
        now,
        target,
        round,
        publication,
    })
    .await;
    if result.is_ok() {
        operation.commit().await?;
    } else {
        operation.rollback().await?;
    }
    result
}

async fn locked_time_us(
    tx: &DatabaseTransaction,
    fixture: Option<&(dyn Fn() -> i64 + Send + Sync)>,
) -> Result<i64> {
    match fixture {
        Some(clock) => Ok(clock()),
        None => Ok(tx
            .query_one_raw(sql!(
                "SELECT floor(extract(epoch FROM clock_timestamp())*1000000)::bigint AS now_us"
            ))
            .await?
            .ok_or(StoreError::Invariant)?
            .try_get("", "now_us")?),
    }
}

async fn advance_floor(tx: &DatabaseTransaction, id: i64, now: TransactionTime) -> Result<()> {
    tx.execute_raw(sql!("UPDATE precision_speed_reporting_subjects SET clock_floor_ms = $2 WHERE id = $1 AND clock_floor_ms < $2", id, number(now.ms())?)).await?;
    Ok(())
}

async fn lock_subject(tx: &DatabaseTransaction, scope: Scope) -> Result<SubjectRow> {
    let deployment = scope.deployment;
    let app = scope.app;
    let (kind, subject) = subject_parts(scope);
    let app = app.as_uuid();
    let select = || {
        sql!("SELECT id, clock_floor_ms FROM precision_speed_reporting_subjects
        WHERE deployment_id = $1 AND app_id = $2 AND subject_kind = $3 AND subject_id = $4 FOR UPDATE",
        deployment, app, kind, subject)
    };
    // 原槽与本人记录只在同一主体锁下读写；认领引入多主体锁前须定义全序。
    if let Some(row) = tx.query_one_raw(select()).await? {
        decode(row)
    } else {
        tx.execute_raw(sql!(
            "INSERT INTO precision_speed_reporting_subjects
        (deployment_id, app_id, subject_kind, subject_id) VALUES ($1, $2, $3, $4)
        ON CONFLICT (deployment_id, app_id, subject_kind, subject_id) DO NOTHING",
            deployment,
            app,
            kind,
            subject
        ))
        .await?;
        decode(
            tx.query_one_raw(select())
                .await?
                .ok_or(StoreError::Invariant)?,
        )
    }
}

#[derive(FromQueryResult)]
struct PreferenceRow {
    enabled: bool,
    last_action_key: Option<Uuid>,
    last_action_enabled: Option<bool>,
}

/// 在主体锁内读取上报开关；缺行按默认开启处理，不因缺行拒绝上报。
async fn lock_preference(tx: &DatabaseTransaction, scope: Scope) -> Result<ReportingPreference> {
    let (kind, subject) = subject_parts(scope);
    let row = tx
        .query_one_raw(sql!(
            "SELECT enabled, last_action_key, last_action_enabled
            FROM precision_speed_result_reporting_prefs
            WHERE deployment_id=$1 AND app_id=$2 AND subject_kind=$3 AND subject_id=$4 FOR UPDATE",
            scope.deployment,
            scope.app.as_uuid(),
            kind,
            subject
        ))
        .await?
        .map(decode::<PreferenceRow>)
        .transpose()?;
    let Some(row) = row else {
        return Ok(default_preference(scope));
    };
    let last_action = match (row.last_action_key, row.last_action_enabled) {
        (Some(key), Some(enabled)) => Some(PreferenceAction { key, enabled }),
        (None, None) => None,
        _ => return Err(StoreError::Invariant),
    };
    Ok(ReportingPreference {
        scope,
        enabled: row.enabled,
        last_action,
    })
}

#[derive(FromQueryResult)]
pub(crate) struct ActionRow {
    expected_revision: String,
    target_result_id: Option<Uuid>,
    applied_at_ms: i64,
    lookup_until_ms: i64,
}

fn action_kind() -> i16 {
    3
}

impl LockedSubject<'_> {
    pub(crate) async fn action(&self, action: i16, id: Uuid) -> Result<Option<ActionRow>> {
        self.tx.query_one_raw(sql!("SELECT expected_revision, target_result_id,
            applied_at_ms, lookup_until_ms
            FROM precision_speed_private_actions WHERE subject_scope_id = $1 AND action = $2 AND action_id = $3",
            self.id, action, id)).await?.map(decode).transpose()
    }

    pub(crate) async fn set_reporting(
        self,
        action_key: Uuid,
        enabled: bool,
    ) -> Result<(bool, bool)> {
        let decision = self
            .reporting
            .decide_change(&self.actor, action_key, enabled, self.now)?;
        match decision {
            PreferenceDecision::ReturnOriginal { enabled } => Ok((enabled, true)),
            PreferenceDecision::Propose { enabled } => {
                let (kind, subject) = subject_parts(self.actor.scope());
                // 三个值分开绑定：同一位置参数复用到不同列会按首个列类型推断。
                self.tx.execute_raw(sql!("INSERT INTO precision_speed_result_reporting_prefs
                    (deployment_id, app_id, subject_kind, subject_id, enabled, last_action_key,
                     last_action_enabled, updated_at_ms)
                    VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
                    ON CONFLICT (deployment_id, app_id, subject_kind, subject_id) DO UPDATE
                    SET enabled=EXCLUDED.enabled, last_action_key=EXCLUDED.last_action_key,
                        last_action_enabled=EXCLUDED.last_action_enabled, updated_at_ms=EXCLUDED.updated_at_ms",
                    self.actor.scope().deployment, self.actor.scope().app.as_uuid(), kind, subject,
                    enabled, action_key, enabled, number(self.now.ms())?)).await?;
                Ok((enabled, false))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SaveEffect {
    pub(crate) result_id: Uuid,
    pub(crate) private_revision: Revision,
    pub(crate) retained_until_ms: u64,
    pub(crate) comparison_key: Uuid,
    pub(crate) applied_at_ms: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StoredSave {
    Created(SaveEffect),
    Original(SaveEffect),
    Redacted {
        applied_at_ms: u64,
    },
    /// 上报开关关闭：未写入，也不产生原动作。
    Disabled,
    Unresolved,
}

#[derive(Clone, Copy)]
enum RoundKey {
    OriginRound(Uuid),
    OwnerResult(Uuid),
    OriginResult(Uuid),
}

macro_rules! round_projection {
    ($prefix:literal $(, $suffix:literal)?) => {
        concat!(
            $prefix,
            "owner_id, result_id, private_revision, summary_digest, summary, method_revision, \
             comparison_key, saved_at_ms, retained_until_ms, replay_until_ms, receipt_until_ms"
            $(, $suffix)?
        )
    };
}

async fn lock_round(
    tx: &DatabaseTransaction,
    subject: i64,
    key: RoundKey,
) -> Result<Option<RoundRow>> {
    let (predicate, id) = match key {
        RoundKey::OriginRound(id) => ("origin_id = $1 AND round_id = $2", id),
        RoundKey::OwnerResult(id) => ("owner_id = $1 AND result_id = $2", id),
        RoundKey::OriginResult(id) => ("origin_id = $1 AND result_id = $2", id),
    };
    let statement = Statement::from_sql_and_values(
        DbBackend::Postgres,
        format!(
            round_projection!(
                "SELECT ",
                " FROM precision_speed_private_rounds WHERE {} FOR UPDATE"
            ),
            predicate
        ),
        [subject.into(), id.into()],
    );
    tx.query_one_raw(statement).await?.map(decode).transpose()
}

// 生产适配按 owner 过滤读行，行本身不带 owner 列；测试夹具用 `with_owner` 回填。
#[derive(FromQueryResult)]
pub(crate) struct RoundRow {
    pub(crate) owner_id: i64,
    pub(crate) result_id: Uuid,
    pub(crate) private_revision: Uuid,
    pub(crate) summary_digest: Vec<u8>,
    pub(crate) summary: Option<serde_json::Value>,
    pub(crate) method_revision: Option<String>,
    pub(crate) comparison_key: Option<Uuid>,
    pub(crate) saved_at_ms: i64,
    pub(crate) retained_until_ms: i64,
    pub(crate) replay_until_ms: i64,
    pub(crate) receipt_until_ms: i64,
}

impl RoundRow {
    /// 生产查询已按部署/应用/本人筛选，回填 owner 后交给领域层复核版本与期限。
    pub(crate) fn with_owner(mut self, owner_id: i64) -> Self {
        self.owner_id = owner_id;
        self
    }

    pub(crate) fn owner_record(
        &self,
        subject: &LockedSubject<'_>,
    ) -> Result<Option<PrivateRecord>> {
        self.scoped_record(subject.id, subject.actor.scope(), subject.now)
    }

    pub(crate) fn scoped_record(
        &self,
        owner: i64,
        scope: Scope,
        now: TransactionTime,
    ) -> Result<Option<PrivateRecord>> {
        if self.owner_id != owner || now.ms() >= ms(self.retained_until_ms)? {
            return Ok(None);
        }
        let Some(summary) = self.summary.as_ref() else {
            return Ok(None);
        };
        Ok(Some(PrivateRecord {
            owner: scope,
            result_id: self.result_id,
            revision: token(&self.private_revision.to_string())?,
            summary: serde_json::from_value(summary.clone()).map_err(|_| StoreError::Invariant)?,
            method_revision: token(
                self.method_revision
                    .as_deref()
                    .ok_or(StoreError::Invariant)?,
            )?,
            retained_until_ms: ms(self.retained_until_ms)?,
            deleted: false,
        }))
    }

    pub(crate) fn effect(&self) -> Result<SaveEffect> {
        Ok(SaveEffect {
            result_id: self.result_id,
            private_revision: token(&self.private_revision.to_string())?,
            retained_until_ms: ms(self.retained_until_ms)?,
            comparison_key: self.comparison_key.ok_or(StoreError::Invariant)?,
            applied_at_ms: ms(self.saved_at_ms)?,
        })
    }

    pub(crate) fn original<'a>(
        &self,
        key: SaveKey,
        current_record: Option<&'a PrivateRecord>,
    ) -> Result<OriginalSave<'a>> {
        Ok(OriginalSave {
            key,
            current_record,
            result_id: self.result_id,
            digest: SummaryDigest::from_bytes(
                self.summary_digest
                    .as_slice()
                    .try_into()
                    .map_err(|_| StoreError::Invariant)?,
            ),
            applied_at_ms: ms(self.saved_at_ms)?,
            receipt_until_ms: ms(self.receipt_until_ms)?,
            replay_until_ms: ms(self.replay_until_ms)?,
        })
    }

    pub(crate) fn receipt(&self, view: ReceiptView) -> Result<StoredSave> {
        match view {
            ReceiptView::OriginalEffect => self.effect().map(StoredSave::Original),
            ReceiptView::Redacted => Ok(StoredSave::Redacted {
                applied_at_ms: ms(self.saved_at_ms)?,
            }),
            ReceiptView::Unresolved => Ok(StoredSave::Unresolved),
        }
    }
}

impl LockedSubject<'_> {
    pub(crate) fn save_context<'a>(&'a self, policy: &'a ReportingPolicy) -> SaveContext<'a> {
        SaveContext {
            now: self.now,
            actor: &self.actor,
            reporting_enabled: self.reporting.enabled,
            policy,
        }
    }

    pub(crate) fn round(&self, round: Uuid) -> Result<Option<&RoundRow>> {
        self.prelocked(Target::OriginRound(round))
    }

    pub(crate) fn prelocked(&self, target: Target) -> Result<Option<&RoundRow>> {
        if self.target != target {
            return Err(StoreError::Invariant);
        }
        Ok(self.round.as_ref())
    }

    pub(crate) async fn save(
        self,
        input: &SaveInput<'_>,
        policy: &ReportingPolicy,
        receipt_ttl_ms: u64,
    ) -> Result<StoredSave> {
        let key = SaveKey {
            origin: self.actor.scope(),
            round: input.round,
        };
        let ctx = self.save_context(policy);
        let row = self.round(key.round)?;
        let record = row.map(|r| r.owner_record(&self)).transpose()?.flatten();
        let original = row
            .map(|row| row.original(key, record.as_ref()))
            .transpose()?;
        // 主体锁覆盖空槽和首写，查询失败不会进入空槽分支。
        let slot = original
            .as_ref()
            .map_or(SaveSlot::Vacant(key), SaveSlot::Applied);
        match ctx.decide_save(input, slot)? {
            SaveDecision::Disabled => Ok(StoredSave::Disabled),
            SaveDecision::Unresolved => Ok(StoredSave::Unresolved),
            SaveDecision::ReturnOriginal(view) => row.ok_or(StoreError::Invariant)?.receipt(view),
            SaveDecision::Propose(plan) => {
                let summary =
                    serde_json::to_value(plan.summary).map_err(|_| StoreError::Invariant)?;
                let saved: RoundRow = decode(self.tx.query_one_raw(sql!(round_projection!("INSERT INTO precision_speed_private_rounds
                    (origin_id, owner_id, round_id, summary_digest, summary, method_revision,
                    saved_at_ms, retained_until_ms, replay_until_ms, receipt_until_ms, deployment_id, app_id)
                    VALUES ($1,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) RETURNING "), self.id, plan.key.round,
                    plan.digest.bytes().to_vec(), summary, plan.method_revision.as_str(),
                    number(plan.saved_at_ms)?, number(plan.retained_until_ms)?, number(plan.replay_until_ms)?, window(self.now, receipt_ttl_ms)?,
                    plan.key.origin.deployment, plan.key.origin.app.as_uuid()
                )).await?.ok_or(StoreError::Invariant)?)?;
                saved.effect().map(StoredSave::Created)
            }
        }
    }

    pub(crate) async fn save_receipt(&self, round: Uuid) -> Result<StoredSave> {
        let Some(row) = self.round(round)? else {
            return Ok(StoredSave::Unresolved);
        };
        let key = SaveKey {
            origin: self.actor.scope(),
            round,
        };
        let record = row.owner_record(self)?;
        let original = row.original(key, record.as_ref())?;
        row.receipt(
            SaveContext {
                now: self.now,
                actor: &self.actor,
                reporting_enabled: self.reporting.enabled,
                policy: &NO_POLICY,
            }
            .receipt(key, SaveSlot::Applied(&original)),
        )
    }

    pub(crate) async fn own(&self, result_id: Uuid) -> Result<Option<PrivateRecord>> {
        let row = self.prelocked(Target::OwnerResult(result_id))?;
        Ok(row.map(|r| r.owner_record(self)).transpose()?.flatten())
    }

    pub(crate) async fn delete(
        self,
        action_id: Uuid,
        result_id: Uuid,
        expected: &Revision,
        receipt_ttl_ms: u64,
    ) -> Result<Option<u64>> {
        let round = self.prelocked(Target::Delete(result_id, action_id))?;
        if let Some(row) = self.action(action_kind(), action_id).await? {
            let now = number(self.now.ms())?;
            if !(row.applied_at_ms..row.lookup_until_ms).contains(&now) {
                return Ok(None);
            }
            if row.target_result_id != Some(result_id) || row.expected_revision != expected.as_str()
            {
                return Err(Denial::Conflict.into());
            }
            return ms(row.applied_at_ms).map(Some);
        }
        let record = round
            .map(|r| r.owner_record(&self))
            .transpose()?
            .flatten()
            .ok_or(Denial::NotFound)?;
        if &record.revision != expected {
            return Err(Denial::RevisionConflict.into());
        }
        let at = number(self.now.ms())?;
        let lookup = window(self.now, receipt_ttl_ms)?;
        if self
            .publication
            .as_ref()
            .is_some_and(publication::PublicationRow::active)
        {
            publication::retire(self.tx, self.actor.scope(), result_id, Uuid::new_v4()).await?;
        }
        let changed = self
            .tx
            .execute_raw(sql!(
                "UPDATE precision_speed_private_rounds SET deleted_at_ms = $3, summary = NULL,
            method_revision = NULL, comparison_key = NULL, private_revision = gen_random_uuid()
            WHERE owner_id = $1 AND result_id = $2",
                self.id,
                result_id,
                at
            ))
            .await?;
        if changed.rows_affected() != 1 {
            return Err(StoreError::Invariant);
        }
        self.tx.execute_raw(sql!("INSERT INTO precision_speed_private_actions (subject_scope_id, action, action_id,
            expected_revision, target_result_id, applied_at_ms, lookup_until_ms) VALUES ($1,3,$2,$3,$4,$5,$6)",
            self.id, action_id, expected.as_str(), result_id, at, lookup)).await?;
        Ok(Some(self.now.ms()))
    }

    pub(crate) async fn delete_receipt(&self, action_id: Uuid) -> Result<Option<(Uuid, u64)>> {
        let now = number(self.now.ms())?;
        self.action(action_kind(), action_id)
            .await?
            .filter(|row| (row.applied_at_ms..row.lookup_until_ms).contains(&now))
            .map(|row| {
                Ok((
                    row.target_result_id.ok_or(StoreError::Invariant)?,
                    ms(row.applied_at_ms)?,
                ))
            })
            .transpose()
    }
}

/// 回执读取只需要回执窗与主体，不重新判定新政策；
/// 该哨兵只用于让 `SaveContext` 构造完整，不会被 `receipt` 读取。
static NO_POLICY: ReportingPolicy = ReportingPolicy {
    retention_ms: 1,
    max_future_skew_ms: 0,
    max_submit_age_ms: 1,
    max_readings: [MAX_SAFE; 3],
};

pub(crate) fn policy_from_config(
    settings: &crate::miniapps::precision_speed::startup::ResultsSettings,
) -> ReportingPolicy {
    ReportingPolicy {
        retention_ms: settings.retention_ms,
        max_future_skew_ms: settings.max_future_skew_ms,
        max_submit_age_ms: settings.max_submit_age_ms,
        max_readings: settings.max_readings(),
    }
}

#[path = "private_store/claim.rs"]
mod claim;

#[path = "private_store/public_read.rs"]
pub(crate) mod public_read;
#[path = "private_store/publication.rs"]
pub(crate) mod publication;

#[cfg(test)]
#[path = "private_store/tests.rs"]
mod tests;
