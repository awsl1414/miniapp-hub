use sea_orm::{ConnectionTrait, DatabaseConnection};

use super::miniapp_privacy::{Result, WriteSubject, sql};

pub(crate) async fn claim(subject: &WriteSubject, digest: [u8; 32]) -> Result<bool> {
    // 摘要不含主体键；同应用的其他会话也不能再次兑换这枚码。
    let (app, _) = subject.binding_ids();
    Ok(subject
        .db
        .execute_raw(sql(
            "INSERT INTO miniapp_phone_claims (app_id, digest, expires_at)
         VALUES ($1, $2, statement_timestamp() + INTERVAL '6 minutes')
         ON CONFLICT (app_id, digest) DO NOTHING",
            [app.into(), digest.to_vec().into()],
        ))
        .await?
        .rows_affected()
        == 1)
}

pub(crate) async fn purge_expired_claims(db: &DatabaseConnection) -> Result<u64> {
    Ok(db
        .execute_raw(sql(
            "WITH expired AS (
            SELECT app_id, digest FROM miniapp_phone_claims
            WHERE expires_at <= statement_timestamp()
            ORDER BY expires_at, app_id, digest LIMIT 1000 FOR UPDATE SKIP LOCKED
         ) DELETE FROM miniapp_phone_claims AS claim USING expired
            WHERE claim.app_id = expired.app_id AND claim.digest = expired.digest",
            [],
        ))
        .await?
        .rows_affected())
}
