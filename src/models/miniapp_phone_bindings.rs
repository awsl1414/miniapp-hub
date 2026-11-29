use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, prelude::Uuid};

use super::miniapp_privacy::{PrivacyError, Result, Subject, WriteSubject, sql};

pub(crate) struct SealedPhone {
    pub purpose: String,
    pub notice_version: String,
    pub grant_event: i64,
    pub key_version: i32,
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
    pub verified_at_ms: i64,
}

pub(crate) async fn set_attempt(subject: &WriteSubject, attempt: Uuid) -> Result<()> {
    subject.db.execute_raw(subject.statement(
        "INSERT INTO miniapp_phone_attempts (app_id,user_id,attempt_id,expires_at)
         VALUES ($1,$2,$3,statement_timestamp() + INTERVAL '10 seconds')
         ON CONFLICT (app_id,user_id) DO UPDATE SET attempt_id = EXCLUDED.attempt_id, expires_at = EXCLUDED.expires_at",
        [attempt.into()],
    )).await?;
    Ok(())
}

pub(crate) async fn active_attempt(subject: &Subject, attempt: Uuid) -> Result<bool> {
    Ok(subject
        .db
        .query_one_raw(subject.statement(
            "SELECT 1 FROM miniapp_phone_attempts WHERE app_id = $1 AND user_id = $2
         AND attempt_id = $3 AND expires_at > statement_timestamp()",
            [attempt.into()],
        ))
        .await?
        .is_some())
}

pub(crate) async fn take_attempt(subject: &WriteSubject, attempt: Uuid) -> Result<bool> {
    Ok(subject
        .db
        .execute_raw(subject.statement(
            "DELETE FROM miniapp_phone_attempts WHERE app_id = $1 AND user_id = $2
         AND attempt_id = $3 AND expires_at > statement_timestamp()",
            [attempt.into()],
        ))
        .await?
        .rows_affected()
        == 1)
}

pub(crate) async fn remove(subject: &WriteSubject) -> Result<()> {
    subject
        .db
        .execute_raw(subject.statement(
            "DELETE FROM miniapp_phone_attempts WHERE app_id = $1 AND user_id = $2",
            [],
        ))
        .await?;
    subject
        .db
        .execute_raw(subject.statement(
            "DELETE FROM miniapp_phone_bindings WHERE app_id = $1 AND user_id = $2",
            [],
        ))
        .await?;
    Ok(())
}

pub(crate) async fn replace(subject: &WriteSubject, sealed: SealedPhone) -> Result<()> {
    subject.db.execute_raw(subject.statement(
        "INSERT INTO miniapp_phone_bindings (app_id,user_id,purpose,notice_version,grant_event,key_version,nonce,ciphertext,verified_at_ms)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
         ON CONFLICT (app_id,user_id) DO UPDATE SET
           purpose=EXCLUDED.purpose,notice_version=EXCLUDED.notice_version,grant_event=EXCLUDED.grant_event,
           key_version=EXCLUDED.key_version,nonce=EXCLUDED.nonce,ciphertext=EXCLUDED.ciphertext,verified_at_ms=EXCLUDED.verified_at_ms",
        [sealed.purpose.into(),sealed.notice_version.into(),sealed.grant_event.into(),sealed.key_version.into(),
         sealed.nonce.into(),sealed.ciphertext.into(),sealed.verified_at_ms.into()],
    )).await?;
    Ok(())
}

pub(crate) async fn read(subject: &Subject) -> Result<Option<SealedPhone>> {
    subject.db.query_one_raw(subject.statement(
        "SELECT purpose,notice_version,grant_event,key_version,nonce,ciphertext,verified_at_ms FROM miniapp_phone_bindings
         WHERE app_id = $1 AND user_id = $2", [],
    )).await?.map(|row| Ok(SealedPhone {
        purpose: row.try_get("", "purpose")?,
        notice_version: row.try_get("", "notice_version")?,
        grant_event: row.try_get("", "grant_event")?,
        key_version: row.try_get("", "key_version")?,
        nonce: row.try_get("", "nonce")?,
        ciphertext: row.try_get("", "ciphertext")?,
        verified_at_ms: row.try_get("", "verified_at_ms")?,
    })).transpose()
}

pub(crate) async fn register_key_version(
    db: &DatabaseTransaction,
    app: Uuid,
    version: i32,
    tag: [u8; 32],
) -> Result<()> {
    let matches = db.query_one_raw(sql(
        "WITH added AS (
            INSERT INTO miniapp_phone_key_versions (app_id, key_version, key_tag) VALUES ($1, $2, $3)
            ON CONFLICT (app_id, key_version) DO NOTHING RETURNING 1
        ) SELECT 1 FROM added UNION ALL SELECT 1 FROM miniapp_phone_key_versions
          WHERE app_id=$1 AND key_version=$2 AND key_tag=$3",
        [app.into(), version.into(), tag.to_vec().into()],
    )).await?.is_some();
    if !matches {
        return Err(PrivacyError::Conflict);
    }
    Ok(())
}

pub(crate) async fn stored_key_versions(db: &DatabaseTransaction, app: Uuid) -> Result<Vec<i32>> {
    db.query_all_raw(sql(
        "SELECT DISTINCT key_version FROM miniapp_phone_bindings WHERE app_id = $1",
        [app.into()],
    ))
    .await?
    .into_iter()
    .map(|row| row.try_get("", "key_version").map_err(Into::into))
    .collect()
}

pub(crate) async fn is_current(subject: &Subject, version: &str, tag: [u8; 32]) -> Result<bool> {
    Ok(subject.db.query_one_raw(sql(
        "SELECT 1 FROM miniapp_phone_policies WHERE app_id = $1 AND notice_version = $2 AND claim_key_tag = $3",
        [subject.binding_ids().0.into(), version.into(), tag.to_vec().into()],
    )).await?.is_some())
}

pub(crate) async fn publish_policy(
    db: &DatabaseTransaction,
    app: Uuid,
    policy: Option<(&str, [u8; 32])>,
) -> Result<()> {
    db.query_one_raw(sql(
        "SELECT id FROM miniapp_applications WHERE id = $1 FOR NO KEY UPDATE",
        [app.into()],
    ))
    .await?;
    let previous = db
        .query_one_raw(sql(
            "SELECT notice_version, claim_key_tag FROM miniapp_phone_policies WHERE app_id = $1",
            [app.into()],
        ))
        .await?;
    let old_version = previous
        .as_ref()
        .map(|row| row.try_get::<Option<String>>("", "notice_version"))
        .transpose()?
        .flatten();
    if let Some((version, tag)) = policy {
        let previous_tag = previous
            .as_ref()
            .map(|row| row.try_get::<Vec<u8>>("", "claim_key_tag"))
            .transpose()?;
        if previous_tag.as_deref().is_some_and(|old| old != tag)
            && (old_version.is_some()
                || db
                    .query_one_raw(sql(
                        "SELECT 1 FROM miniapp_phone_claims WHERE app_id = $1 LIMIT 1",
                        [app.into()],
                    ))
                    .await?
                    .is_some())
        {
            return Err(PrivacyError::Conflict);
        }
        db.execute_raw(sql(
            "INSERT INTO miniapp_phone_policies (app_id, notice_version, claim_key_tag) VALUES ($1,$2,$3)
             ON CONFLICT (app_id) DO UPDATE SET notice_version = EXCLUDED.notice_version, claim_key_tag = EXCLUDED.claim_key_tag",
            [app.into(), version.into(), tag.to_vec().into()],
        )).await?;
    } else if old_version.is_some() {
        db.execute_raw(sql(
            "UPDATE miniapp_phone_policies SET notice_version = NULL WHERE app_id = $1",
            [app.into()],
        ))
        .await?;
    }
    if old_version.is_some() && old_version.as_deref() != policy.map(|(version, _)| version) {
        db.execute_raw(sql(
            "DELETE FROM miniapp_phone_attempts WHERE app_id = $1",
            [app.into()],
        ))
        .await?;
        db.execute_raw(sql(
            "DELETE FROM miniapp_phone_bindings WHERE app_id = $1",
            [app.into()],
        ))
        .await?;
    }
    Ok(())
}

pub(crate) async fn purge_expired_attempts(db: &DatabaseConnection) -> Result<u64> {
    Ok(db.execute_raw(sql(
        "WITH expired AS (
            SELECT app_id,user_id FROM miniapp_phone_attempts WHERE expires_at <= statement_timestamp()
            ORDER BY expires_at,app_id,user_id LIMIT 1000 FOR UPDATE SKIP LOCKED
         ) DELETE FROM miniapp_phone_attempts AS attempt USING expired
            WHERE attempt.app_id = expired.app_id AND attempt.user_id = expired.user_id",
        [],
    )).await?.rows_affected())
}
