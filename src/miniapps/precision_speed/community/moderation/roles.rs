use sea_orm::{ConnectionTrait, DatabaseTransaction, QueryFilter, QuerySelect, prelude::*};

use crate::models::precision_speed_community_moderation_maintainers::{Column, Entity, Model};

use super::super::policy::{Author, Error, Result};

impl Model {
    pub(crate) async fn can_moderate(db: &impl ConnectionTrait, author: Author) -> Result<bool> {
        Ok(Entity::find_by_id((author.app.as_uuid(), author.user))
            .one(db)
            .await?
            .is_some())
    }

    pub(crate) async fn require_in(tx: &DatabaseTransaction, author: Author) -> Result<()> {
        // 与角色撤销串行；持有共享锁时撤销须等待当前短事务结束。
        Entity::find()
            .filter(Column::AppId.eq(author.app.as_uuid()))
            .filter(Column::UserId.eq(author.user))
            .lock_shared()
            .one(tx)
            .await?
            .map(|_| ())
            .ok_or(Error::Forbidden)
    }
}
