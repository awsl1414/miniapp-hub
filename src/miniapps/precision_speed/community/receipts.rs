use sea_orm::{
    ActiveValue::Set, ConnectionTrait, DatabaseTransaction, DbBackend, Statement, prelude::*,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::precision_speed_community_text_receipts as records;

use super::policy::{Author, Error, Field, Issue, MAX_SAFE_INTEGER, Result, decimal};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const ACTION_WINDOW_MS: i64 = 7 * DAY_MS;
const FUTURE_SKEW_MS: i64 = 5 * 60 * 1000;

pub(crate) struct Action {
    key: String,
    started_at_ms: i64,
}

#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Submit,
    Reply,
    RemovePost,
    RemoveReply,
    Report,
    ResolveReport,
    ReserveImages,
    CancelImages,
}

impl Operation {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Submit => "submit",
            Self::Reply => "reply",
            Self::RemovePost => "removePost",
            Self::RemoveReply => "removeReply",
            Self::Report => "report",
            Self::ResolveReport => "resolveReport",
            Self::ReserveImages => "reserveImages",
            Self::CancelImages => "cancelImages",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) enum Recorded {
    Target(Uuid),
    SubmissionVersion {
        post_id: Uuid,
        revision: i64,
    },
    MediaSubmissionVersion {
        post_id: Uuid,
        revision: i64,
    },
    ReplyRejected,
    ReplyUnavailable,
    ReportSubmitted(Uuid),
    ReportDuplicate(Uuid),
    ReportResolved(Uuid),
    ReservedImages {
        session: i64,
        slots: Vec<(String, Uuid)>,
    },
    CancelledImages {
        session: i64,
        slots: Vec<Uuid>,
    },
}

pub(crate) struct Receipt<'a> {
    author: Author,
    action: &'a Action,
    operation: Operation,
    digest: [u8; 32],
}

impl Action {
    pub(crate) fn new(key: &str, started: &str) -> Result<Self> {
        if !(1..=128).contains(&key.len()) || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Issue::invalid(Field::IdempotencyKey));
        }
        let started_at_ms = decimal(started, 0, MAX_SAFE_INTEGER, Field::MutationStartedAtMs)?;
        Ok(Self {
            key: key.to_owned(),
            started_at_ms,
        })
    }

    pub(crate) fn receipt(
        &self,
        author: Author,
        operation: Operation,
        now: i64,
        payload: &impl Serialize,
    ) -> Result<Receipt<'_>> {
        self.validate_window(now)?;
        let bytes =
            serde_json::to_vec(&(self.started_at_ms, payload)).map_err(|_| Error::Storage)?;
        Ok(Receipt {
            author,
            action: self,
            operation,
            digest: Sha256::digest(bytes).into(),
        })
    }

    fn validate_window(&self, now: i64) -> Result<()> {
        if self.started_at_ms <= now - ACTION_WINDOW_MS || self.started_at_ms > now + FUTURE_SKEW_MS
        {
            return Err(Error::Expired);
        }
        Ok(())
    }
}

impl Receipt<'_> {
    pub(crate) async fn lock(&self, tx: &DatabaseTransaction) -> Result<Option<Recorded>> {
        self.lock_record(tx, None::<fn() -> Result<i64>>, None)
            .await
    }

    pub(crate) fn validate_window(&self, now: i64) -> Result<()> {
        self.action.validate_window(now)
    }

    pub(crate) async fn lock_reviewed(
        &self,
        tx: &DatabaseTransaction,
        now: impl FnOnce() -> Result<i64>,
    ) -> Result<Option<Recorded>> {
        self.lock_record(tx, Some(now), None).await
    }

    pub(crate) async fn lock_submission(
        &self,
        tx: &DatabaseTransaction,
        now: impl FnOnce() -> Result<i64>,
        legacy: Option<&Self>,
    ) -> Result<Option<(Recorded, bool)>> {
        self.lock_record_with_origin(tx, Some(now), legacy).await
    }

    async fn lock_record(
        &self,
        tx: &DatabaseTransaction,
        clock: Option<impl FnOnce() -> Result<i64>>,
        legacy: Option<&Self>,
    ) -> Result<Option<Recorded>> {
        self.lock_record_with_origin(tx, clock, legacy)
            .await
            .map(|row| row.map(|(record, _)| record))
    }

    async fn lock_record_with_origin(
        &self,
        tx: &DatabaseTransaction,
        clock: Option<impl FnOnce() -> Result<i64>>,
        legacy: Option<&Self>,
    ) -> Result<Option<(Recorded, bool)>> {
        lock_key(
            tx,
            self.author,
            self.operation.as_str(),
            self.action.key.as_bytes(),
        )
        .await?;
        let row = records::Entity::find()
            .filter(records::Column::AppId.eq(self.author.app.as_uuid()))
            .filter(records::Column::UserId.eq(self.author.user))
            .filter(records::Column::Operation.eq(self.operation.as_str()))
            .filter(records::Column::ActionKey.eq(&self.action.key))
            .one(tx)
            .await?;
        let now = clock.map(|now| now()).transpose()?;
        if let Some(now) = now {
            self.validate_window(now)?;
        }
        match row {
            Some(row) => {
                let old = row.payload_digest != self.digest;
                if old && !legacy.is_some_and(|legacy| row.payload_digest == legacy.digest) {
                    return Err(Error::Conflict);
                }
                if now.is_some_and(|now| row.purge_at_ms <= now) {
                    return Err(Error::Expired);
                }
                serde_json::from_value(row.result)
                    .map(|record| Some((record, old)))
                    .map_err(|_| Error::Storage)
            }
            None => Ok(None),
        }
    }

    pub(crate) async fn remember(
        &self,
        tx: &DatabaseTransaction,
        now: i64,
        result: Recorded,
    ) -> Result<()> {
        use sea_orm::sea_query::OnConflict;
        records::Entity::insert(records::ActiveModel {
            app_id: Set(self.author.app.as_uuid()),
            user_id: Set(self.author.user),
            operation: Set(self.operation.as_str().to_owned()),
            action_key: Set(self.action.key.clone()),
            payload_digest: Set(self.digest.to_vec()),
            result: Set(serde_json::to_value(result).map_err(|_| Error::Storage)?),
            purge_at_ms: Set(now + 30 * DAY_MS),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::columns([
                records::Column::AppId,
                records::Column::UserId,
                records::Column::Operation,
                records::Column::ActionKey,
            ])
            .update_columns([records::Column::Result, records::Column::PurgeAtMs])
            .to_owned(),
        )
        .exec(tx)
        .await?;
        Ok(())
    }
}

pub(crate) async fn lock_key(
    tx: &DatabaseTransaction,
    author: Author,
    domain: &str,
    key: &[u8],
) -> Result<()> {
    let mut hash = Sha256::new();
    hash.update(b"precision-speed.community\0");
    hash.update(author.app.as_uuid().as_bytes());
    hash.update(author.user.as_bytes());
    hash.update(domain.as_bytes());
    hash.update([0]);
    hash.update(key);
    let [a, b, c, d, e, f, g, h, ..] = <[u8; 32]>::from(hash.finalize());
    let lock = i64::from_be_bytes([a, b, c, d, e, f, g, h]);
    tx.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT pg_advisory_xact_lock($1)",
        [lock.into()],
    ))
    .await?;
    Ok(())
}
