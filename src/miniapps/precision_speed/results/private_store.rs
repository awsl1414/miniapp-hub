use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, FromQueryResult,
    IsolationLevel, QueryResult, Statement, TransactionTrait, prelude::Uuid,
};

use super::{
    consent::{ApprovedNotice, ConsentState, ExplicitConsent, Generation, Grant, ReportingConsent},
    consent_receipt::{
        ConsentAction, ConsentDecision, ConsentInput, ConsentKey, ConsentSlot, OriginalConsent,
        decide_consent_action,
    },
    records::{
        OriginalSave, PrivateRecord, ReportingPolicy, ReportingRegistration, SaveContext,
        SaveDecision, SaveKey,
    },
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

#[derive(FromQueryResult)]
struct SubjectRow {
    id: i64,
    generation: i64,
    revision: Uuid,
    state: i16,
    notice_version: Option<String>,
    granted_at_ms: Option<i64>,
    expires_at_ms: Option<i64>,
    clock_floor_ms: i64,
}

impl SubjectRow {
    fn consent(&self, scope: Scope) -> Result<ReportingConsent> {
        let state = match (
            self.state,
            &self.notice_version,
            self.granted_at_ms,
            self.expires_at_ms,
        ) {
            (0, None, None, None) => ConsentState::NotGranted,
            (1, Some(notice), Some(start), Some(end)) => ConsentState::Granted(Grant {
                notice: token(notice)?,
                granted_at_ms: ms(start)?,
                expires_at_ms: ms(end)?,
            }),
            (2, None, None, None) => ConsentState::Withdrawn,
            _ => return Err(StoreError::Invariant),
        };
        Ok(ReportingConsent {
            scope,
            generation: Generation {
                sequence: u64::try_from(self.generation).map_err(|_| StoreError::Invariant)?,
                revision: token(&self.revision.to_string())?,
            },
            state,
        })
    }
}

pub(crate) struct LockedSubject<'a> {
    pub(crate) tx: &'a DatabaseTransaction,
    pub(crate) id: i64,
    pub(crate) actor: CurrentActor<'a>,
    pub(crate) consent: ReportingConsent,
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
    Consent,
    OriginRound(Uuid),
    OwnerResult(Uuid),
    Delete(Uuid, Uuid),
    Publication(Uuid, publication::Action, Uuid),
    PublicationReceipt(publication::Action, Uuid),
}

// 真实单证接线仍须在外层事务先锁认证、政策与登记权威。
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
        Target::Consent => None,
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
    let consent = row.consent(scope)?;
    // 拒绝仍可持久化已观测时间，但业务部分写必须回滚。
    let operation = tx.begin().await?;
    let result = work(LockedSubject {
        tx: &operation,
        id: row.id,
        actor,
        consent,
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
    let (kind, subject) = match scope.subject {
        Subject::Guest(id) => (1_i16, id),
        Subject::Account(id) => (2_i16, id),
    };
    let app = app.as_uuid();
    let select = || {
        sql!("SELECT id, generation, revision, state,
        notice_version, granted_at_ms, expires_at_ms, clock_floor_ms FROM precision_speed_reporting_subjects
        WHERE deployment_id = $1 AND app_id = $2 AND subject_kind = $3 AND subject_id = $4 FOR UPDATE",
        deployment, app, kind, subject)
    };
    // 同意、原槽与本人记录只在同一主体锁下读写；认领引入多主体锁前须定义全序。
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConsentEffect {
    pub(crate) generation: u64,
    pub(crate) revision: Revision,
    pub(crate) notice: Option<Revision>,
    pub(crate) expires_at_ms: Option<u64>,
    pub(crate) applied_at_ms: u64,
}

#[derive(FromQueryResult)]
pub(crate) struct ActionRow {
    expected_revision: String,
    notice_version: Option<String>,
    target_result_id: Option<Uuid>,
    outcome_revision: Option<Uuid>,
    outcome_generation: Option<i64>,
    outcome_expires_at_ms: Option<i64>,
    applied_at_ms: i64,
    lookup_until_ms: i64,
}

impl ActionRow {
    pub(crate) fn consent_effect(&self) -> Result<ConsentEffect> {
        Ok(ConsentEffect {
            generation: u64::try_from(self.outcome_generation.ok_or(StoreError::Invariant)?)
                .map_err(|_| StoreError::Invariant)?,
            revision: token(
                &self
                    .outcome_revision
                    .ok_or(StoreError::Invariant)?
                    .to_string(),
            )?,
            notice: self.notice_version.as_deref().map(token).transpose()?,
            expires_at_ms: self.outcome_expires_at_ms.map(ms).transpose()?,
            applied_at_ms: ms(self.applied_at_ms)?,
        })
    }
}

fn action_kind(action: ConsentAction) -> i16 {
    match action {
        ConsentAction::Grant => 1,
        ConsentAction::Withdraw => 2,
    }
}

impl LockedSubject<'_> {
    pub(crate) async fn action(&self, action: i16, id: Uuid) -> Result<Option<ActionRow>> {
        self.tx.query_one_raw(sql!("SELECT expected_revision, notice_version, target_result_id,
            outcome_revision, outcome_generation, outcome_expires_at_ms, applied_at_ms, lookup_until_ms
            FROM precision_speed_private_actions WHERE subject_scope_id = $1 AND action = $2 AND action_id = $3",
            self.id, action, id)).await?.map(decode).transpose()
    }

    pub(crate) async fn update_consent(
        self,
        input: ConsentInput<'_>,
        approved: Option<&ApprovedNotice>,
        consent_ttl_ms: u64,
        receipt_ttl_ms: u64,
    ) -> Result<Option<ConsentEffect>> {
        let action = match input.intent {
            ExplicitConsent::Grant(_) => ConsentAction::Grant,
            ExplicitConsent::Withdraw => ConsentAction::Withdraw,
        };
        let key = ConsentKey {
            scope: self.actor.scope(),
            action,
            id: input.id,
        };
        let row = self.action(action_kind(action), key.id).await?;
        let prior_expected = row
            .as_ref()
            .map(|row| token(&row.expected_revision))
            .transpose()?;
        let prior_notice = row
            .as_ref()
            .and_then(|row| row.notice_version.as_deref())
            .map(token)
            .transpose()?;
        let original = match (&row, &prior_expected) {
            (Some(row), Some(expected)) => Some(OriginalConsent {
                key,
                expected,
                intent: prior_notice
                    .as_ref()
                    .map_or(ExplicitConsent::Withdraw, ExplicitConsent::Grant),
                after_generation: row.consent_effect()?.generation,
                applied_at_ms: ms(row.applied_at_ms)?,
                lookup_until_ms: ms(row.lookup_until_ms)?,
                replay_until_ms: ms(row.lookup_until_ms)?,
            }),
            _ => None,
        };
        let slot = original
            .as_ref()
            .map_or(ConsentSlot::Vacant(key), ConsentSlot::Applied);
        match decide_consent_action(&self.actor, &self.consent, input, slot, approved, self.now)? {
            ConsentDecision::Unresolved => Ok(None),
            ConsentDecision::ReturnOriginal => {
                Ok(Some(row.ok_or(StoreError::Invariant)?.consent_effect()?))
            }
            ConsentDecision::Propose {
                next_generation, ..
            } => self
                .finish_consent(
                    key,
                    &self.consent.generation.revision,
                    approved,
                    next_generation,
                    consent_ttl_ms,
                    receipt_ttl_ms,
                )
                .await
                .map(Some),
        }
    }

    async fn finish_consent(
        &self,
        key: ConsentKey,
        expected: &Revision,
        approved: Option<&ApprovedNotice>,
        next: u64,
        consent_ttl_ms: u64,
        receipt_ttl_ms: u64,
    ) -> Result<ConsentEffect> {
        let kind = action_kind(key.action);
        let at = number(self.now.ms())?;
        let lookup = window(self.now, receipt_ttl_ms)?;
        let (notice, start, expires) = match key.action {
            ConsentAction::Grant => {
                let approved = approved.ok_or(StoreError::Invariant)?;
                (
                    Some(approved.revision.as_str()),
                    Some(at),
                    Some(window(self.now, consent_ttl_ms)?.min(number(approved.ends_at_ms)?)),
                )
            }
            ConsentAction::Withdraw => (None, None, None),
        };
        let saved = self.tx.query_one_raw(sql!("UPDATE precision_speed_reporting_subjects SET revision = gen_random_uuid(),
            generation = $2, state = $3, notice_version = $4, granted_at_ms = $5, expires_at_ms = $6 WHERE id = $1 RETURNING revision",
            self.id, number(next)?, kind, notice, start, expires)).await?.ok_or(StoreError::Invariant)?;
        let revision: Uuid = saved.try_get("", "revision")?;
        self.tx.execute_raw(sql!("INSERT INTO precision_speed_private_actions (subject_scope_id, action, action_id,
            expected_revision, notice_version, outcome_revision, outcome_generation, outcome_expires_at_ms, applied_at_ms, lookup_until_ms)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)", self.id, kind, key.id, expected.as_str(), notice, revision, number(next)?, expires, at, lookup)).await?;
        Ok(ConsentEffect {
            generation: next,
            revision: token(&revision.to_string())?,
            notice: notice.map(token).transpose()?,
            expires_at_ms: expires.map(ms).transpose()?,
            applied_at_ms: self.now.ms(),
        })
    }

    pub(crate) async fn consent_receipt(
        &self,
        action: ConsentAction,
        id: Uuid,
    ) -> Result<Option<ConsentEffect>> {
        let now = number(self.now.ms())?;
        self.action(action_kind(action), id)
            .await?
            .filter(|row| (row.applied_at_ms..row.lookup_until_ms).contains(&now))
            .map(|row| row.consent_effect())
            .transpose()
    }
}

#[derive(Debug, PartialEq, Eq)]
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
    Redacted { applied_at_ms: u64 },
    Unresolved,
}

#[derive(Clone, Copy)]
enum RoundKey {
    OriginRound(Uuid),
    OwnerResult(Uuid),
    OriginResult(Uuid),
}

/// 私有行投影；含 owner 列，供登记查询与领域事务共用同一列序。
pub(crate) const ROUND_COLUMNS: &str = "owner_id, result_id, private_revision, consent_generation, consent_revision, summary_digest, \
     summary, method_revision, comparison_key, saved_at_ms, retained_until_ms, replay_until_ms, receipt_until_ms";

macro_rules! round_projection {
    ($prefix:literal $(, $suffix:literal)?) => {
        concat!(
            $prefix,
            "owner_id, result_id, private_revision, consent_generation, consent_revision, summary_digest, \
             summary, method_revision, comparison_key, saved_at_ms, retained_until_ms, replay_until_ms, receipt_until_ms"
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
    pub(crate) consent_generation: i64,
    pub(crate) consent_revision: Uuid,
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
        generation: &'a Generation,
        current_record: Option<&'a PrivateRecord>,
    ) -> Result<OriginalSave<'a>> {
        Ok(OriginalSave {
            key,
            generation,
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

    pub(crate) fn generation(&self) -> Result<Generation> {
        Ok(Generation {
            sequence: u64::try_from(self.consent_generation).map_err(|_| StoreError::Invariant)?,
            revision: token(&self.consent_revision.to_string())?,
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
    pub(crate) fn save_context<'a>(
        &'a self,
        notice: Option<&'a ApprovedNotice>,
    ) -> SaveContext<'a> {
        SaveContext {
            now: self.now,
            actor: &self.actor,
            consent: &self.consent,
            notice,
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
        notice: Option<&ApprovedNotice>,
        new_admission: Option<(&ReportingPolicy, &ReportingRegistration<'_>)>,
        receipt_ttl_ms: u64,
    ) -> Result<StoredSave> {
        let key = SaveKey {
            origin: self.actor.scope(),
            round: input.round,
        };
        let ctx = self.save_context(notice);
        let row = self.round(key.round)?;
        let generation = row.map(RoundRow::generation).transpose()?;
        let record = row.map(|r| r.owner_record(&self)).transpose()?.flatten();
        let original = row
            .zip(generation.as_ref())
            .map(|(row, generation)| row.original(key, generation, record.as_ref()))
            .transpose()?;
        // 主体锁覆盖空槽和首写，查询失败不会进入空槽分支。
        let slot = original
            .as_ref()
            .map_or(SaveSlot::Vacant(key), SaveSlot::Applied);
        match ctx.decide_save(input, slot, new_admission)? {
            SaveDecision::Unresolved => Ok(StoredSave::Unresolved),
            SaveDecision::ReturnOriginal(view) => row.ok_or(StoreError::Invariant)?.receipt(view),
            SaveDecision::Propose(plan) => {
                let revision = Uuid::parse_str(plan.generation.revision.as_str())
                    .map_err(|_| StoreError::Invariant)?;
                let summary =
                    serde_json::to_value(plan.summary).map_err(|_| StoreError::Invariant)?;
                let saved: RoundRow = decode(self.tx.query_one_raw(sql!(round_projection!("INSERT INTO precision_speed_private_rounds
                    (origin_id, owner_id, round_id, consent_generation, consent_revision, summary_digest, summary,
                    method_revision, saved_at_ms, retained_until_ms, replay_until_ms, receipt_until_ms, deployment_id, app_id)
                    VALUES ($1,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) RETURNING "), self.id, plan.key.round,
                    number(plan.generation.sequence)?, revision, plan.digest.bytes().to_vec(), summary, plan.method_revision.as_str(),
                    number(plan.saved_at_ms)?, number(plan.retained_until_ms)?, number(plan.replay_until_ms)?, window(self.now, receipt_ttl_ms)?,
                    plan.key.origin.deployment, plan.key.origin.app.as_uuid()
                )).await?.ok_or(StoreError::Invariant)?)?;
                saved.effect().map(StoredSave::Created)
            }
        }
    }

    pub(crate) async fn save_receipt(
        &self,
        round: Uuid,
        notice: Option<&ApprovedNotice>,
    ) -> Result<StoredSave> {
        let Some(row) = self.round(round)? else {
            return Ok(StoredSave::Unresolved);
        };
        let key = SaveKey {
            origin: self.actor.scope(),
            round,
        };
        let generation = row.generation()?;
        let record = row.owner_record(self)?;
        let original = row.original(key, &generation, record.as_ref())?;
        row.receipt(
            self.save_context(notice)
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
        if let Some(row) = self.action(3, action_id).await? {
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
        self.action(3, action_id)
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

#[path = "private_store/claim.rs"]
mod claim;

#[path = "private_store/public_read.rs"]
pub(crate) mod public_read;
#[path = "private_store/publication.rs"]
pub(crate) mod publication;

#[cfg(test)]
#[path = "private_store/tests.rs"]
mod tests;
