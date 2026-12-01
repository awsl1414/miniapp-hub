use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, Statement, prelude::Uuid};

pub use super::_entities::precision_speed_community_topic_names::{Column, Entity, Model};

impl Model {
    pub(crate) async fn link_name_in(
        tx: &DatabaseTransaction,
        app: Uuid,
        key: &str,
        display: &str,
        existing_id: Option<Uuid>,
        published_at_ms: i64,
    ) -> Result<Uuid, DbErr> {
        let stmt = if let Some(id) = existing_id {
            Statement::from_sql_and_values(
                DbBackend::Postgres,
                "UPDATE precision_speed_community_topic_names
                 SET public_post_count = public_post_count + 1,
                     last_published_at_ms = GREATEST(last_published_at_ms, $4)
                 WHERE app_id = $1 AND id = $2 AND normalized_name = $3
                 RETURNING id",
                [app.into(), id.into(), key.into(), published_at_ms.into()],
            )
        } else {
            Statement::from_sql_and_values(
                DbBackend::Postgres,
                "INSERT INTO precision_speed_community_topic_names AS n
                     (app_id, id, normalized_name, display_name, public_post_count, last_published_at_ms)
                 VALUES ($1, $2, $3, $4, 1, $5)
                 ON CONFLICT ON CONSTRAINT ps_topic_unique_name DO UPDATE
                 SET public_post_count = n.public_post_count + 1,
                     last_published_at_ms = GREATEST(n.last_published_at_ms, EXCLUDED.last_published_at_ms)
                 RETURNING id",
                [app.into(), Uuid::new_v4().into(), key.into(), display.into(), published_at_ms.into()],
            )
        };
        tx.query_one_raw(stmt)
            .await?
            .ok_or(DbErr::RecordNotUpdated)?
            .try_get_by_index(0)
    }

    pub(crate) async fn unlink_name_in(&self, tx: &DatabaseTransaction) -> Result<(), DbErr> {
        let changed = tx
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "UPDATE precision_speed_community_topic_names
                 SET public_post_count = public_post_count - 1,
                     last_published_at_ms = (
                         SELECT published_at_ms FROM precision_speed_community_topic_links
                         WHERE app_id = $1 AND topic_id = $2
                         ORDER BY published_at_ms DESC, post_id DESC LIMIT 1
                     )
                 WHERE app_id = $1 AND id = $2",
                [self.app_id.into(), self.id.into()],
            ))
            .await?;
        if changed.rows_affected() != 1 {
            return Err(DbErr::RecordNotUpdated);
        }
        Ok(())
    }
}
