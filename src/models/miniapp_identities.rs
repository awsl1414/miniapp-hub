use sea_orm::entity::prelude::*;
use sea_orm::{DatabaseTransaction, DbBackend, Statement};

pub use super::_entities::miniapp_identities::{ActiveModel, Entity, Model};
use crate::platform::applications::AppId;

impl ActiveModelBehavior for ActiveModel {}

impl Model {
    pub(crate) async fn open_id_for_session(
        db: &impl ConnectionTrait,
        app_id: AppId,
        user_id: Uuid,
        digest: [u8; 32],
    ) -> Result<Option<String>, DbErr> {
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "SELECT identity.open_id FROM miniapp_sessions AS session
             JOIN miniapp_identities AS identity
               ON identity.app_id = session.app_id AND identity.id = session.user_id
             WHERE session.app_id = $1 AND session.user_id = $2 AND session.digest = $3
               AND session.revoked_at IS NULL AND session.expires_at > statement_timestamp()",
                [
                    app_id.as_uuid().into(),
                    user_id.into(),
                    digest.to_vec().into(),
                ],
            ))
            .await?;
        row.map(|row| row.try_get("", "open_id")).transpose()
    }

    pub(super) async fn ensure_user(
        db: &DatabaseTransaction,
        app_id: AppId,
        open_id: &str,
    ) -> Result<Uuid, DbErr> {
        let values = [app_id.as_uuid().into(), open_id.into()];
        let inserted = db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "INSERT INTO miniapp_identities (app_id, open_id) VALUES ($1, $2)
                 ON CONFLICT (app_id, open_id) DO NOTHING RETURNING id",
                values.clone(),
            ))
            .await?;
        if let Some(row) = inserted {
            return row.try_get("", "id");
        }

        // 冲突行可能在 INSERT 开始后才提交；READ COMMITTED 下用下一条语句取得新快照。
        db.query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT id FROM miniapp_identities WHERE app_id = $1 AND open_id = $2",
            values,
        ))
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("未找到已登记的小程序身份".into()))?
        .try_get("", "id")
    }
}
