use sea_orm::{ConnectionTrait, DatabaseTransaction, QueryFilter, QuerySelect, prelude::*};

use crate::models::precision_speed_community_moderation_maintainers::{Column, Entity, Model};

use super::super::policy::{Author, Error, Result};

impl Model {
    /// 只读路径的维护者判定，与 [`Model::require_in`] 读同一张角色表。
    ///
    /// 读路径不参与角色撤销的串行化，因此不加锁；需要拒绝非维护者的写路径仍用
    /// `require_in`，否则撤销与写入之间会出现竞态窗口。
    pub(crate) async fn holds(db: &impl ConnectionTrait, author: Author) -> Result<bool> {
        Ok(Entity::find()
            .filter(Column::AppId.eq(author.app.as_uuid()))
            .filter(Column::UserId.eq(author.user))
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
