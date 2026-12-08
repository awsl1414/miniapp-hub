use loco_rs::model::{ModelError, ModelResult};
use sea_orm::entity::prelude::*;
use sea_orm::{DatabaseTransaction, DbBackend, Statement, TransactionTrait};

pub use super::_entities::miniapp_applications::{ActiveModel, Entity, Model};
use crate::platform::applications::{Binding, validate_bindings};

impl ActiveModelBehavior for ActiveModel {}

pub async fn ensure_bindings(db: &DatabaseConnection, bindings: &[Binding]) -> ModelResult<()> {
    if bindings.is_empty() {
        return Ok(());
    }
    let txn = db.begin().await.map_err(storage_error)?;
    if let Err(err) = ensure_bindings_in(&txn, bindings).await {
        txn.rollback().await.map_err(storage_error)?;
        return Err(err);
    }
    txn.commit().await.map_err(storage_error)
}

pub(crate) async fn ensure_bindings_in(
    txn: &DatabaseTransaction,
    bindings: &[Binding],
) -> ModelResult<()> {
    validate_bindings(bindings).map_err(ModelError::wrap)?;
    if bindings.is_empty() {
        return Ok(());
    }
    // 登记只在启动时运行；锁住写入可避免不同副本的候选批次按不同唯一键相互等待。
    // 此锁与会话签发检查应用外键所需的行锁兼容。
    txn.execute_unprepared("LOCK TABLE miniapp_applications IN SHARE ROW EXCLUSIVE MODE")
        .await
        .map_err(storage_error)?;
    for binding in bindings {
        if !Model::ensure_binding(txn, binding).await? {
            return Err(ModelError::msg("应用登记与数据库中的绑定冲突"));
        }
    }
    Ok(())
}

impl Model {
    async fn ensure_binding(db: &impl ConnectionTrait, binding: &Binding) -> ModelResult<bool> {
        let statement = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "WITH inserted AS (
                INSERT INTO miniapp_applications (id, key, wechat_app_id)
                VALUES ($1, $2, $3)
                ON CONFLICT DO NOTHING
                RETURNING 1
            )
            SELECT 1 FROM inserted
            UNION ALL
            SELECT 1 FROM miniapp_applications
            WHERE id = $1 AND key = $2 AND wechat_app_id = $3",
            [
                binding.id().as_uuid().into(),
                binding.key().into(),
                binding.wechat_app_id().into(),
            ],
        );
        Ok(db
            .query_one_raw(statement)
            .await
            .map_err(storage_error)?
            .is_some())
    }
}

fn storage_error(_: DbErr) -> ModelError {
    ModelError::msg("无法核对小程序应用登记")
}
