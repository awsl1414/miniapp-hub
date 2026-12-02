use loco_rs::model::{ModelError, ModelResult};
use sea_orm::entity::prelude::*;
use sea_orm::{DatabaseTransaction, DbBackend, IsolationLevel, Statement, TransactionTrait};

pub use super::_entities::miniapp_sessions::{ActiveModel, Entity, Model};
use super::miniapp_identities;
use crate::platform::applications::AppId;

impl ActiveModelBehavior for ActiveModel {}

pub type UserId = Uuid;

pub struct IssuedSession {
    pub user_id: UserId,
    pub expires_at: DateTimeWithTimeZone,
}

impl Model {
    pub async fn issue(
        db: &DatabaseConnection,
        app_id: AppId,
        open_id: &str,
        digest: [u8; 32],
    ) -> ModelResult<IssuedSession> {
        let txn = db
            .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
            .await
            .map_err(storage_error)?;
        let user_id = miniapp_identities::Model::ensure_user(&txn, app_id, open_id)
            .await
            .map_err(storage_error)?;
        let statement = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO miniapp_sessions (app_id, user_id, digest, issued_at, expires_at)
             VALUES ($1, $2, $3, statement_timestamp(), statement_timestamp() + INTERVAL '168 hours')
             RETURNING expires_at",
            [app_id.as_uuid().into(), user_id.into(), digest.to_vec().into()],
        );
        let row = match txn.query_one_raw(statement).await {
            Ok(Some(row)) => row,
            Ok(None) | Err(_) => {
                txn.rollback().await.map_err(storage_error)?;
                return Err(ModelError::msg("无法写入小程序会话"));
            }
        };
        let expires_at = row.try_get("", "expires_at").map_err(storage_error)?;
        txn.commit().await.map_err(storage_error)?;
        Ok(IssuedSession {
            user_id,
            expires_at,
        })
    }

    pub async fn find_active(
        db: &impl ConnectionTrait,
        app_id: AppId,
        digest: [u8; 32],
    ) -> ModelResult<Option<UserId>> {
        let statement = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT user_id FROM miniapp_sessions
             WHERE app_id = $1 AND digest = $2 AND revoked_at IS NULL
               AND expires_at > statement_timestamp()",
            [app_id.as_uuid().into(), digest.to_vec().into()],
        );
        db.query_one_raw(statement)
            .await
            .map_err(storage_error)?
            .map(|row| row.try_get("", "user_id").map_err(storage_error))
            .transpose()
    }

    pub(crate) async fn active_reference(
        db: &impl ConnectionTrait,
        app: AppId,
        user: UserId,
        digest: [u8; 32],
    ) -> ModelResult<Option<i64>> {
        let statement = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT id FROM miniapp_sessions WHERE app_id=$1 AND user_id=$2 AND digest=$3
             AND revoked_at IS NULL AND expires_at>clock_timestamp()",
            [app.as_uuid().into(), user.into(), digest.to_vec().into()],
        );
        db.query_one_raw(statement)
            .await
            .map_err(storage_error)?
            .map(|row| row.try_get("", "id"))
            .transpose()
            .map_err(storage_error)
    }

    /// 读路径只确认这一行仍是同一应用/主体的有效会话：不取锁，也不延长有效期。
    pub(crate) async fn has_active_reference(
        db: &impl ConnectionTrait,
        app: AppId,
        user: UserId,
        id: i64,
    ) -> ModelResult<bool> {
        let statement = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT 1 FROM miniapp_sessions WHERE app_id=$1 AND user_id=$2 AND id=$3
             AND revoked_at IS NULL AND expires_at>clock_timestamp()",
            [app.as_uuid().into(), user.into(), id.into()],
        );
        Ok(db
            .query_one_raw(statement)
            .await
            .map_err(storage_error)?
            .is_some())
    }

    pub(crate) async fn lock_active_reference(
        txn: &DatabaseTransaction,
        app: AppId,
        user: UserId,
        id: i64,
    ) -> ModelResult<bool> {
        // 外层在取锁后才检查时钟，避免锁等待跨过到期时刻。
        let statement = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "WITH locked AS MATERIALIZED (
                 SELECT expires_at FROM miniapp_sessions WHERE app_id=$1 AND user_id=$2 AND id=$3
                 AND revoked_at IS NULL FOR SHARE
             ) SELECT 1 FROM locked WHERE expires_at>clock_timestamp()",
            [app.as_uuid().into(), user.into(), id.into()],
        );
        Ok(txn
            .query_one_raw(statement)
            .await
            .map_err(storage_error)?
            .is_some())
    }

    pub async fn revoke_active(
        db: &impl ConnectionTrait,
        app_id: AppId,
        digest: [u8; 32],
    ) -> ModelResult<bool> {
        let statement = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE miniapp_sessions SET revoked_at = statement_timestamp()
             WHERE app_id = $1 AND digest = $2 AND revoked_at IS NULL
               AND expires_at > statement_timestamp()",
            [app_id.as_uuid().into(), digest.to_vec().into()],
        );
        let result = db.execute_raw(statement).await.map_err(storage_error)?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn purge_inactive(db: &DatabaseConnection, limit: u32) -> ModelResult<u64> {
        if limit == 0 {
            return Ok(0);
        }
        // 先选已撤销行，剩余额度才用于未撤销的到期行；两组互斥并可分别走部分索引。
        let statement = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "WITH revoked AS MATERIALIZED (
                SELECT id FROM miniapp_sessions WHERE revoked_at IS NOT NULL
                ORDER BY revoked_at, id LIMIT $1 FOR UPDATE SKIP LOCKED
             ), expired AS (
                SELECT id FROM miniapp_sessions
                WHERE revoked_at IS NULL AND expires_at <= statement_timestamp()
                ORDER BY expires_at, id
                LIMIT ($1 - (SELECT count(*) FROM revoked)) FOR UPDATE SKIP LOCKED
             ), inactive AS (
                SELECT id FROM revoked UNION ALL SELECT id FROM expired
             )
             DELETE FROM miniapp_sessions AS session USING inactive
             WHERE session.id = inactive.id",
            [i64::from(limit).into()],
        );
        let result = db.execute_raw(statement).await.map_err(storage_error)?;
        Ok(result.rows_affected())
    }
}

fn storage_error(_: DbErr) -> ModelError {
    // PostgreSQL 的约束错误可能包含 OpenID、用户 ID 或令牌摘要。
    ModelError::msg("无法访问小程序会话存储")
}
