use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use hmac::{Hmac, KeyInit, Mac};
use sea_orm::AccessMode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::*;
use crate::{
    miniapps::precision_speed::results::public_projection::{
        ConfirmedPublication, PUBLIC_WINDOW_MS, PublicationFact, PublicationState,
    },
    platform::applications::AppId,
};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i16)]
pub(crate) enum Action {
    Publish = 1,
    Withdraw = 2,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum State {
    NotPublished,
    Published,
    Withdrawn,
    Expired,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Effect {
    pub(crate) result_id: Uuid,
    pub(crate) revision: String,
    pub(crate) state: State,
    pub(crate) expires_at_ms: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Receipt {
    Applied { at: u64, effect: Option<Effect> },
    Unresolved,
}

pub(crate) struct Preview {
    pub(crate) effect: Effect,
    pub(crate) material: Option<Material>,
    pub(crate) fixed_expires_at_ms: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Material {
    pub(crate) summary: Summary,
    pub(crate) node_label: String,
    pub(crate) registration: String,
}

pub(crate) struct Registration<'a> {
    pub(crate) deployment: Uuid,
    pub(crate) app: AppId,
    pub(crate) node: String,
    pub(crate) method: String,
    pub(crate) method_revision: &'a Revision,
    pub(crate) revision: &'a Revision,
    pub(crate) node_label: String,
    pub(crate) ends_at_ms: u64,
    pub(crate) maxima: [u64; 3],
}

// 合成夹具在调用期间提供不可变事实；生产权威必须在取得主体锁前锁定应用、政策、登记和精确会话。
pub(crate) struct Authority<'a> {
    pub(crate) deployment: Uuid,
    pub(crate) app: AppId,
    pub(crate) credential: &'a CredentialFacts,
    pub(crate) session: Uuid,
    pub(crate) session_expires_us: i64,
    pub(crate) new_publications: bool,
    pub(crate) registration: std::result::Result<Option<&'a Registration<'a>>, Denial>,
    pub(crate) revision_key: &'a [u8; 32],
    pub(crate) receipt_until_ms: u64,
}

pub(crate) enum Request<'a> {
    Confirm {
        action: Action,
        id: Uuid,
        key: Uuid,
        expected: &'a str,
        allow_first: bool,
    },
    Receipt {
        action: Action,
        key: Uuid,
    },
}

impl Authority<'_> {
    pub(crate) async fn run(
        &self,
        db: &DatabaseConnection,
        request: Request<'_>,
        clock: Option<&(dyn Fn() -> i64 + Send + Sync)>,
    ) -> Result<Receipt> {
        self.scope()?;
        let tx = db
            .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
            .await?;
        let result = self.in_tx(&tx, request, clock).await;
        match result {
            Ok(_) | Err(StoreError::Denied(_)) => tx.commit().await?,
            Err(_) => tx.rollback().await?,
        }
        result
    }

    async fn in_tx(
        &self,
        tx: &DatabaseTransaction,
        request: Request<'_>,
        clock: Option<&(dyn Fn() -> i64 + Send + Sync)>,
    ) -> Result<Receipt> {
        self.scope()?;
        let target = match request {
            Request::Confirm {
                action, id, key, ..
            } => Target::Publication(id, action, key),
            Request::Receipt { action, key } => Target::PublicationReceipt(action, key),
        };
        on_subject_tx_clock(
            tx,
            self.credential,
            self.deployment,
            self.app,
            target,
            async |tx| self.session_time(locked_time_us(tx, clock).await?),
            async |locked| match request {
                Request::Confirm {
                    action,
                    id,
                    key,
                    expected,
                    allow_first,
                } => {
                    self.apply(locked, action, id, key, expected, allow_first)
                        .await
                }
                Request::Receipt { action, key } => self.lookup(locked, action, key).await,
            },
        )
        .await
    }

    fn session_time(&self, now_us: i64) -> Result<u64> {
        if now_us >= self.session_expires_us {
            return Err(Denial::Unauthenticated.into());
        }
        ms(now_us.div_euclid(1000))
    }

    fn scope(&self) -> Result<Scope> {
        let scope = self.credential.scope;
        if scope.deployment != self.deployment
            || scope.app != self.app
            || self.credential.revoked
            || !matches!(scope.subject, Subject::Account(_))
        {
            return Err(Denial::Unauthenticated.into());
        }
        Ok(scope)
    }

    fn material(&self, record: &PrivateRecord, now: TransactionTime) -> Result<Option<Material>> {
        if !self.new_publications {
            return Ok(None);
        }
        let Some(reg) = self.registration? else {
            return Ok(None);
        };
        if reg.deployment != self.deployment
            || reg.app != self.app
            || reg.node_label.trim().is_empty()
            || reg.ends_at_ms > MAX_SAFE
            || reg.maxima.iter().any(|&max| max > MAX_SAFE)
        {
            return Err(Denial::Unavailable.into());
        }
        if record.summary.node_method() != (reg.node.as_str(), reg.method.as_str())
            || &record.method_revision != reg.method_revision
            || now.ms() >= reg.ends_at_ms
            || now.ms() >= deadline(record)?
            || record.summary.completed_at_ms() > now.ms()
            || record
                .summary
                .readings()
                .into_iter()
                .zip(reg.maxima)
                .any(|(value, max)| value > max)
        {
            return Ok(None);
        }
        Ok(Some(Material {
            summary: record.summary.clone(),
            node_label: reg.node_label.clone(),
            registration: reg.revision.as_str().to_owned(),
        }))
    }

    pub(crate) async fn preview(
        &self,
        db: &DatabaseConnection,
        id: Uuid,
        clock: Option<&(dyn Fn() -> i64 + Send + Sync)>,
    ) -> Result<Preview> {
        let scope = self.scope()?;
        let tx = db
            .begin_with_config(
                Some(IsolationLevel::RepeatableRead),
                Some(AccessMode::ReadOnly),
            )
            .await?;
        let row = tx
            .query_one_raw(sql!(
                "SELECT id, clock_floor_ms,
            floor(extract(epoch FROM clock_timestamp())*1000000)::bigint AS now_us
            FROM (SELECT 1) AS anchor LEFT JOIN precision_speed_reporting_subjects s
            ON s.deployment_id=$1 AND s.app_id=$2 AND s.subject_kind=2 AND s.subject_id=$3",
                scope.deployment,
                scope.app.as_uuid(),
                account(scope)?
            ))
            .await?
            .ok_or(StoreError::Invariant)?;
        let now_us = clock.map_or_else(|| row.try_get("", "now_us"), |clock| Ok(clock()))?;
        let now = TransactionTime::new(
            self.session_time(now_us)?,
            ms(row
                .try_get::<Option<i64>>("", "clock_floor_ms")?
                .unwrap_or(0))?,
        )?;
        CurrentActor::verify(self.credential, self.deployment, self.app, now)?;
        let owner = row
            .try_get::<Option<i64>>("", "id")?
            .ok_or(Denial::NotFound)?;
        let round: RoundRow = decode(
            tx.query_one_raw(sql!(
                round_projection!(
                    "SELECT ",
                    " FROM precision_speed_private_rounds
            WHERE owner_id=$1 AND result_id=$2 AND deployment_id=$3 AND app_id=$4"
                ),
                owner,
                id,
                scope.deployment,
                scope.app.as_uuid()
            ))
            .await?
            .ok_or(Denial::NotFound)?,
        )?;
        let record = live_record(&round, owner, scope, now)?.ok_or(Denial::NotFound)?;
        let publication = current(&tx, scope, id, false).await?;
        let preview = self.project(&record, publication.as_ref(), now)?;
        tx.commit().await?;
        Ok(preview)
    }

    fn project(
        &self,
        record: &PrivateRecord,
        row: Option<&PublicationRow>,
        now: TransactionTime,
    ) -> Result<Preview> {
        let mut material = self.material(record, now)?;
        if let Some(current) = row.filter(|row| row.active()) {
            let saved = current.material()?.ok_or(StoreError::Invariant)?;
            if current
                .source_revision
                .map(|revision| revision.to_string())
                .as_deref()
                != Some(record.revision.as_str())
                || saved.summary != record.summary
                || current.completed_at_ms != Some(number(saved.summary.completed_at_ms())?)
                || ms(current.published_at_ms.ok_or(StoreError::Invariant)?)? > now.ms()
            {
                return Err(StoreError::Invariant);
            }
            // 新登记不能替换已经确认的公开内容；本人须先撤回才能另行确认。
            if material.as_ref() != Some(&saved) {
                material = None;
            }
        }
        let effect = self.effect(record, row, now, material.as_ref())?;
        Ok(Preview {
            effect,
            material,
            fixed_expires_at_ms: deadline(record)?,
        })
    }

    fn effect(
        &self,
        record: &PrivateRecord,
        row: Option<&PublicationRow>,
        now: TransactionTime,
        material: Option<&Material>,
    ) -> Result<Effect> {
        let end = deadline(record)?;
        let state = match row {
            None => State::NotPublished,
            Some(row) if !row.active() => State::Withdrawn,
            Some(_) if now.ms() >= end => State::Expired,
            Some(_) => State::Published,
        };
        Ok(Effect {
            result_id: record.result_id,
            revision: self.revision(record, row, material)?,
            state,
            expires_at_ms: (state != State::NotPublished).then_some(end),
        })
    }

    fn revision(
        &self,
        record: &PrivateRecord,
        row: Option<&PublicationRow>,
        material: Option<&Material>,
    ) -> Result<String> {
        let scope = record.owner;
        let base = serde_json::to_vec(&(
            scope.deployment,
            scope.app.as_uuid(),
            account(scope)?,
            record.result_id,
            record.revision.as_str(),
            record.summary.digest().bytes(),
            record.method_revision.as_str(),
            record.retained_until_ms,
            deadline(record)?,
            row.map(|r| (r.generation, r.publication_id)),
        ))
        .map_err(|_| StoreError::Invariant)?;
        let base = mac(self.revision_key, b"concurrency", &base)?;
        let registration = material
            .map(|_| {
                self.registration
                    .ok()
                    .flatten()
                    .ok_or(StoreError::Invariant)
            })
            .transpose()?;
        let full = serde_json::to_vec(&(
            base,
            material,
            registration.map(|r| (r.ends_at_ms, r.maxima)),
        ))
        .map_err(|_| StoreError::Invariant)?;
        let full = mac(self.revision_key, b"materials", &full)?;
        Ok(format!(
            "p1.{}.{}",
            BASE64.encode(base),
            BASE64.encode(full)
        ))
    }

    async fn mutate(
        &self,
        locked: LockedSubject<'_>,
        action: Action,
        id: Uuid,
        key: Uuid,
        expected: &str,
    ) -> Result<Receipt> {
        self.apply(locked, action, id, key, expected, true).await
    }

    async fn apply(
        &self,
        locked: LockedSubject<'_>,
        action: Action,
        id: Uuid,
        key: Uuid,
        expected: &str,
        allow_first: bool,
    ) -> Result<Receipt> {
        let scope = self.scope()?;
        if scope != locked.actor.scope() {
            return Err(Denial::Unauthenticated.into());
        }
        let round = locked.prelocked(Target::Publication(id, action, key))?;
        let prior = original(locked.tx, locked.id, action, key, false).await?;
        let now = locked.now;
        let intent = intent_digest(id, expected);
        let record = round
            .map(|r| live_record(r, locked.id, scope, now))
            .transpose()?
            .flatten();
        if let Some(prior) = prior {
            return prior.receipt(self, now, record.as_ref(), Some(&intent));
        }
        if !allow_first {
            return Ok(Receipt::Unresolved);
        }
        let record = record.ok_or(Denial::NotFound)?;
        let row = locked.publication.as_ref();
        let base = self.revision(&record, row, None)?;
        if !same_revision(base_revision(expected), base_revision(&base)) {
            return Err(Denial::RevisionConflict.into());
        }
        let at = number(now.ms())?;
        let end = number(self.receipt_until_ms.min(self.credential.expires_at_ms))?;
        if end <= at || end > number(MAX_SAFE)? {
            return Err(Denial::Unavailable.into());
        }
        let effect = match action {
            Action::Publish => {
                let Preview {
                    effect, material, ..
                } = self.project(&record, row, now)?;
                let material = material.ok_or(Denial::Ineligible)?;
                if !same_revision(Some(expected), Some(&effect.revision)) {
                    return Err(Denial::RevisionConflict.into());
                }
                if row.is_some_and(PublicationRow::active) {
                    effect
                } else {
                    let saved = publish(
                        locked.tx,
                        scope,
                        round.ok_or(StoreError::Invariant)?,
                        &material,
                        now,
                    )
                    .await?;
                    self.effect(&record, Some(&saved), now, Some(&material))?
                }
            }
            Action::Withdraw if row.is_some_and(PublicationRow::active) => {
                let saved = retire(locked.tx, scope, id, Uuid::new_v4()).await?;
                self.effect(&record, Some(&saved), now, None)?
            }
            Action::Withdraw => self.effect(&record, row, now, None)?,
        };
        let payload = serde_json::to_value(&effect).map_err(|_| StoreError::Invariant)?;
        if locked.tx.execute_raw(sql!("INSERT INTO precision_speed_public_actions
            (subject_id, action, action_id, result_id, intent, session_id, applied_at_ms, lookup_until_ms, effect)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)", locked.id, action as i16, key, id, intent.to_vec(), self.session, at, end, payload)).await?.rows_affected() != 1 {
            return Err(StoreError::Invariant);
        }
        Ok(Receipt::Applied {
            at: now.ms(),
            effect: Some(effect),
        })
    }

    async fn lookup(
        &self,
        locked: LockedSubject<'_>,
        action: Action,
        key: Uuid,
    ) -> Result<Receipt> {
        let scope = self.scope()?;
        if scope != locked.actor.scope() {
            return Err(Denial::Unauthenticated.into());
        }
        let round = locked.prelocked(Target::PublicationReceipt(action, key))?;
        let Some(prior) = original(locked.tx, locked.id, action, key, false).await? else {
            return Ok(Receipt::Unresolved);
        };
        let record = round
            .map(|r| live_record(r, locked.id, scope, locked.now))
            .transpose()?
            .flatten();
        prior.receipt(self, locked.now, record.as_ref(), None)
    }
}

pub(crate) fn deadline(record: &PrivateRecord) -> Result<u64> {
    let end = record.summary.completed_at_ms() + PUBLIC_WINDOW_MS;
    (end <= MAX_SAFE)
        .then_some(end)
        .ok_or(StoreError::Invariant)
}

fn account(scope: Scope) -> Result<Uuid> {
    match scope.subject {
        Subject::Account(id) => Ok(id),
        Subject::Guest(_) => Err(Denial::Unauthenticated.into()),
    }
}

pub(crate) fn live_record(
    round: &RoundRow,
    owner: i64,
    scope: Scope,
    now: TransactionTime,
) -> Result<Option<PrivateRecord>> {
    let record = round.scoped_record(owner, scope, now)?;
    if let Some(record) = &record
        && record.summary.digest().bytes().as_slice() != round.summary_digest
    {
        return Err(StoreError::Invariant);
    }
    Ok(record)
}

fn mac(key: &[u8; 32], domain: &[u8], bytes: &[u8]) -> Result<[u8; 32]> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(|_| StoreError::Invariant)?;
    mac.update(b"precision-speed/publication/v1\0");
    mac.update(domain);
    mac.update(&[0]);
    mac.update(bytes);
    Ok(mac.finalize().into_bytes().into())
}

fn base_revision(revision: &str) -> Option<&str> {
    let (base, material) = revision.strip_prefix("p1.")?.split_once('.')?;
    (base.len() == 43 && material.len() == 43 && super::super::summary::valid_token(revision))
        .then_some(base)
}

fn same_revision(left: Option<&str>, right: Option<&str>) -> bool {
    use hmac::digest::CtOutput;
    let (Some(left), Some(right)) = (left, right) else {
        return false;
    };
    // 用固定长度散列比较不透明令牌，避免比较泄露已认证前缀。
    CtOutput::<Hmac<Sha256>>::new(Sha256::digest(left)) == CtOutput::new(Sha256::digest(right))
}

fn intent_digest(id: Uuid, revision: &str) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"precision-speed/publication-intent/v1\0");
    hash.update(id.as_bytes());
    hash.update(revision.as_bytes());
    hash.finalize().into()
}

#[derive(FromQueryResult)]
pub(crate) struct OriginalRow {
    pub(crate) result_id: Uuid,
    pub(crate) session_id: Uuid,
    pub(crate) intent: Vec<u8>,
    pub(crate) applied_at_ms: i64,
    pub(crate) lookup_until_ms: i64,
    pub(crate) effect: serde_json::Value,
}

impl OriginalRow {
    fn receipt(
        &self,
        authority: &Authority<'_>,
        now: TransactionTime,
        record: Option<&PrivateRecord>,
        intent: Option<&[u8; 32]>,
    ) -> Result<Receipt> {
        let at = ms(self.applied_at_ms)?;
        if self.session_id != authority.session
            || !(at..ms(self.lookup_until_ms)?).contains(&now.ms())
        {
            return Ok(Receipt::Unresolved);
        }
        if intent.is_some_and(|digest| digest.as_slice() != self.intent) {
            return Err(Denial::Conflict.into());
        }
        let effect: Effect =
            serde_json::from_value(self.effect.clone()).map_err(|_| StoreError::Invariant)?;
        if effect.result_id != self.result_id {
            return Err(StoreError::Invariant);
        }
        let visible = record.is_some_and(|record| record.result_id == self.result_id)
            && effect.expires_at_ms.is_none_or(|end| now.ms() < end);
        Ok(Receipt::Applied {
            at,
            effect: visible.then_some(effect),
        })
    }
}

pub(crate) async fn original(
    tx: &DatabaseTransaction,
    subject: i64,
    action: Action,
    key: Uuid,
    lock: bool,
) -> Result<Option<OriginalRow>> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let query = Statement::from_sql_and_values(
        DbBackend::Postgres,
        format!(
            "SELECT * FROM precision_speed_public_actions WHERE subject_id=$1 AND action=$2 AND action_id=$3{suffix}"
        ),
        [subject.into(), (action as i16).into(), key.into()],
    );
    tx.query_one_raw(query).await?.map(decode).transpose()
}

#[derive(FromQueryResult)]
pub(crate) struct PublicationRow {
    pub(crate) generation: Uuid,
    pub(crate) publication_id: Option<Uuid>,
    pub(crate) source_revision: Option<Uuid>,
    pub(crate) material: Option<serde_json::Value>,
    pub(crate) completed_at_ms: Option<i64>,
    pub(crate) published_at_ms: Option<i64>,
}

impl PublicationRow {
    pub(crate) fn active(&self) -> bool {
        self.publication_id.is_some()
    }

    pub(crate) fn material(&self) -> Result<Option<Material>> {
        self.material
            .as_ref()
            .map(|json| serde_json::from_value(json.clone()).map_err(|_| StoreError::Invariant))
            .transpose()
    }
}

macro_rules! publication_projection {
    ($prefix:literal $(, $suffix:literal)?) => {
        concat!(
            $prefix,
            "generation, publication_id, source_revision, material, completed_at_ms, published_at_ms"
            $(, $suffix)?
        )
    };
}

pub(crate) async fn current(
    tx: &DatabaseTransaction,
    scope: Scope,
    id: Uuid,
    lock: bool,
) -> Result<Option<PublicationRow>> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let query = Statement::from_sql_and_values(
        DbBackend::Postgres,
        format!(
            publication_projection!(
                "SELECT ",
                " FROM precision_speed_public_results WHERE deployment_id=$1 AND app_id=$2 AND result_id=$3{}"
            ),
            suffix
        ),
        [
            scope.deployment.into(),
            scope.app.as_uuid().into(),
            id.into(),
        ],
    );
    tx.query_one_raw(query).await?.map(decode).transpose()
}

async fn publish(
    tx: &DatabaseTransaction,
    scope: Scope,
    round: &RoundRow,
    material: &Material,
    now: TransactionTime,
) -> Result<PublicationRow> {
    let data = serde_json::to_value(material).map_err(|_| StoreError::Invariant)?;
    decode(tx.query_one_raw(sql!(publication_projection!("INSERT INTO precision_speed_public_results
        (deployment_id, app_id, result_id, generation, publication_id, source_revision, material, completed_at_ms, published_at_ms)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
        ON CONFLICT (deployment_id, app_id, result_id) DO UPDATE SET generation=excluded.generation,
        publication_id=excluded.publication_id, source_revision=excluded.source_revision, material=excluded.material,
        completed_at_ms=excluded.completed_at_ms, published_at_ms=excluded.published_at_ms
        WHERE precision_speed_public_results.publication_id IS NULL RETURNING "),
        scope.deployment, scope.app.as_uuid(), round.result_id, Uuid::new_v4(), Uuid::new_v4(), round.private_revision,
        data, number(material.summary.completed_at_ms())?, number(now.ms())?)).await?.ok_or(StoreError::Invariant)?)
}

pub(crate) async fn retire(
    tx: &DatabaseTransaction,
    scope: Scope,
    id: Uuid,
    generation: Uuid,
) -> Result<PublicationRow> {
    decode(tx.query_one_raw(sql!(publication_projection!("UPDATE precision_speed_public_results SET generation=$4, publication_id=NULL,
        source_revision=NULL, material=NULL, completed_at_ms=NULL, published_at_ms=NULL
        WHERE deployment_id=$1 AND app_id=$2 AND result_id=$3 AND publication_id IS NOT NULL RETURNING "),
        scope.deployment, scope.app.as_uuid(), id, generation)).await?.ok_or(StoreError::Invariant)?)
}

pub(crate) struct CurrentFact {
    deployment: Uuid,
    app: AppId,
    id: Uuid,
    material: Material,
    published_at_ms: u64,
    retained_until_ms: u64,
}

impl CurrentFact {
    /// 资格已知时才构造公开投影；`qualified` 为最终资格结论，不能从缺行推出 false。
    pub(crate) fn qualified(&self, qualified: bool) -> Result<PublicationFact<'_>> {
        self.fact(Ok(qualified))
    }

    pub(crate) fn publication_id(&self) -> Uuid {
        self.id
    }

    pub(crate) fn summary(&self) -> &Summary {
        &self.material.summary
    }

    pub(crate) fn node_label(&self) -> &str {
        &self.material.node_label
    }

    pub(crate) fn published_at_ms(&self) -> u64 {
        self.published_at_ms
    }

    pub(crate) fn registration_scope(&self) -> (Uuid, AppId, &str, &str, &str) {
        let (node, method) = self.material.summary.node_method();
        (
            self.deployment,
            self.app,
            node,
            method,
            &self.material.registration,
        )
    }

    pub(crate) fn fact(
        &self,
        qualified: std::result::Result<bool, Denial>,
    ) -> Result<PublicationFact<'_>> {
        Ok(PublicationFact {
            app: self.app,
            publication_id: self.id,
            state: if qualified? {
                PublicationState::Confirmed(ConfirmedPublication {
                    summary: &self.material.summary,
                    node_label: &self.material.node_label,
                    published_at_ms: self.published_at_ms,
                    retained_until_ms: self.retained_until_ms,
                })
            } else {
                PublicationState::QualificationEnded
            },
        })
    }
}

// 调用者在同一可信只读快照核上榜登记，不能把未知资格转换为 false，也不能借此证明比较键。
pub(crate) async fn read_current(
    tx: &DatabaseTransaction,
    deployment: Uuid,
    app: AppId,
    result: Uuid,
    as_of: TransactionTime,
) -> Result<Option<CurrentFact>> {
    let Some(row) = tx.query_one_raw(sql!("SELECT p.generation, p.publication_id, p.source_revision, p.material,
        p.completed_at_ms, p.published_at_ms, r.private_revision, r.summary_digest,
        r.deleted_at_ms, r.retained_until_ms FROM precision_speed_public_results p
        LEFT JOIN precision_speed_private_rounds r USING (deployment_id, app_id, result_id)
        WHERE p.deployment_id=$1 AND p.app_id=$2 AND p.result_id=$3 AND p.publication_id IS NOT NULL",
        deployment, app.as_uuid(), result)).await? else { return Ok(None); };
    decode_current(row, deployment, app, as_of)
}

pub(crate) fn decode_current(
    row: QueryResult,
    deployment: Uuid,
    app: AppId,
    as_of: TransactionTime,
) -> Result<Option<CurrentFact>> {
    let private_revision: Uuid = row.try_get("", "private_revision")?;
    let digest: Vec<u8> = row.try_get("", "summary_digest")?;
    let deleted: Option<i64> = row.try_get("", "deleted_at_ms")?;
    let retained_until_ms = ms(row.try_get("", "retained_until_ms")?)?;
    let publication: PublicationRow = decode(row)?;
    if deleted.is_some() {
        return Err(StoreError::Invariant);
    }
    let id = publication.publication_id.ok_or(StoreError::Invariant)?;
    let material = publication.material()?.ok_or(StoreError::Invariant)?;
    let completed = material.summary.completed_at_ms();
    let published_at_ms = ms(publication.published_at_ms.ok_or(StoreError::Invariant)?)?;
    if publication.source_revision != Some(private_revision)
        || digest.as_slice() != material.summary.digest().bytes()
        || publication.completed_at_ms != Some(number(completed)?)
        || !super::super::summary::valid_token(&material.registration)
        || material.node_label.trim().is_empty()
        || !(completed..completed + PUBLIC_WINDOW_MS).contains(&published_at_ms)
        || published_at_ms > as_of.ms()
    {
        return Err(StoreError::Invariant);
    }
    if as_of.ms() >= retained_until_ms.min(completed + PUBLIC_WINDOW_MS) {
        return Ok(None);
    }
    Ok(Some(CurrentFact {
        deployment,
        app,
        id,
        material,
        published_at_ms,
        retained_until_ms,
    }))
}

#[cfg(test)]
#[path = "publication_tests.rs"]
mod tests;
