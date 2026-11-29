use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DbBackend, FromQueryResult, IsolationLevel,
    Statement, TransactionTrait,
};

use crate::{
    integrations::wechat::customer_service_events::CustomerText,
    platform::{
        applications::AppId,
        customer_service::inbox::{InboxError, ReceiveOutcome},
    },
};

pub(crate) async fn store(
    db: &DatabaseConnection,
    text: &CustomerText,
    source: i64,
    now: i64,
    admit_until: i64,
    source_expiry: i64,
    rejected: bool,
) -> Result<ReceiveOutcome, InboxError> {
    let (app, message_id) = text.inbox_key();
    let id = message_id.to_string();
    let expiry = if rejected { admit_until } else { source_expiry };
    let eligible_for_insert = now < admit_until;
    let sender = text.sender().open_id_for_storage();
    let body = text.content_for_storage();
    let txn = db
        .begin_with_config(
            Some(IsolationLevel::ReadCommitted),
            Some(AccessMode::ReadWrite),
        )
        .await
        .map_err(|_| InboxError::Storage)?;
    let app = app.as_uuid();
    let inserted = if eligible_for_insert {
        txn.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
            "INSERT INTO miniapp_customer_service_inboxes
                (app_id, message_id, created_seconds, received_seconds, expires_seconds, sender, content)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (app_id, message_id) DO NOTHING",
            [app.into(), id.as_str().into(), (!rejected).then_some(source).into(), now.into(), expiry.into(),
             (!rejected).then_some(sender).into(), (!rejected).then_some(body).into()],
        )).await.map_err(|_| InboxError::Storage)?.rows_affected() == 1
    } else {
        false
    };
    let outcome = if inserted {
        if rejected {
            ReceiveOutcome::RejectedTime
        } else {
            ReceiveOutcome::Stored
        }
    } else {
        // 独立语句在 READ COMMITTED 下能看到并发胜出的记录；锁住它直到冲突审计提交。
        let row = txn.query_one_raw(Statement::from_sql_and_values(DbBackend::Postgres,
            "SELECT id, created_seconds IS NULL AS rejected,
                    expires_seconds <= $3 AS expired, received_seconds > $3 AS clock_back,
                    COALESCE(created_seconds = $4 AND sender = $5 AND content = $6, false) AS equivalent
             FROM miniapp_customer_service_inboxes WHERE app_id = $1 AND message_id = $2 FOR UPDATE",
            [app.into(), id.as_str().into(), now.into(), source.into(), sender.into(), body.into()],
        )).await.map_err(|_| InboxError::Storage)?;
        if let Some(row) = row {
            let row = SeenRow::from_query_result(&row, "").map_err(|_| InboxError::Storage)?;
            if row.clock_back {
                return Err(InboxError::InvalidClock);
            }
            if row.expired {
                ReceiveOutcome::Expired
            } else if row.rejected || (row.equivalent && rejected) {
                ReceiveOutcome::RejectedTime
            } else if row.equivalent {
                ReceiveOutcome::Equivalent
            } else {
                txn.execute_raw(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    "UPDATE miniapp_customer_service_inboxes SET conflict_seconds = $3
                     WHERE app_id = $1 AND id = $2 AND conflict_seconds IS NULL",
                    [app.into(), row.id.into(), now.into()],
                ))
                .await
                .map_err(|_| InboxError::Storage)?;
                ReceiveOutcome::Conflict
            }
        } else if !eligible_for_insert {
            if rejected {
                ReceiveOutcome::RejectedTime
            } else {
                ReceiveOutcome::Expired
            }
        } else {
            // 清理可能在 INSERT 竞争和加锁之间删除了旧行；让接线重试而不是虚报成功。
            return Err(InboxError::Storage);
        }
    };
    txn.commit().await.map_err(|_| InboxError::Storage)?;
    Ok(outcome)
}

#[derive(FromQueryResult)]
struct SeenRow {
    id: i64,
    rejected: bool,
    expired: bool,
    clock_back: bool,
    equivalent: bool,
}

#[derive(FromQueryResult)]
pub(crate) struct ReadRow {
    pub id: i64,
    pub message_id: String,
    pub created_seconds: i64,
    pub received_seconds: i64,
    pub expires_seconds: i64,
    pub content: String,
}

pub(crate) async fn read_unexpired(
    db: &DatabaseConnection,
    app: AppId,
    local_id: i64,
    now: i64,
) -> Result<Option<ReadRow>, InboxError> {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT id, message_id, created_seconds, received_seconds, expires_seconds, content
         FROM miniapp_customer_service_inboxes
         WHERE app_id = $1 AND id = $2 AND received_seconds <= $3 AND expires_seconds > $3
           AND created_seconds IS NOT NULL",
        [app.as_uuid().into(), local_id.into(), now.into()],
    ))
    .await
    .map_err(|_| InboxError::Storage)?
    .map(|row| ReadRow::from_query_result(&row, "").map_err(|_| InboxError::Storage))
    .transpose()
}

pub(crate) async fn clean_expired(
    db: &DatabaseConnection,
    app: AppId,
    now: i64,
    batch: u32,
) -> Result<u64, InboxError> {
    Ok(db
        .execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "WITH batch AS (
             SELECT id FROM miniapp_customer_service_inboxes
             WHERE app_id = $1 AND expires_seconds <= $2 ORDER BY expires_seconds, id
             LIMIT $3 FOR UPDATE SKIP LOCKED
         ) DELETE FROM miniapp_customer_service_inboxes AS inbox
         USING batch WHERE inbox.id = batch.id",
            [app.as_uuid().into(), now.into(), i64::from(batch).into()],
        ))
        .await
        .map_err(|_| InboxError::Storage)?
        .rows_affected())
}
