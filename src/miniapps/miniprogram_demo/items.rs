//! 示例小程序的条目规则与表读写。
//!
//! 这里只放这个测试靶子自己的约束：标题裁剪与长度、缺失资源的判定。状态码由
//! `crate::controllers::miniapps::miniprogram_demo` 映射，其他小程序不共用这些规则。

use sea_orm::{ActiveValue::Set, ConnectionTrait, QueryFilter, QueryOrder, prelude::*};

use crate::{
    models::demo_b_items::{ActiveModel, Column, Entity, Model},
    platform::applications::AppId,
};

/// 标题上限（字符数），与迁移里的 `char_length(title) <= 80` 一致。
pub(crate) const MAX_TITLE_CHARS: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemError {
    NotFound,
    InvalidInput,
    Storage,
}

pub(crate) type Result<T> = std::result::Result<T, ItemError>;

/// 裁剪后的标题；空白与超长在这里一次判定，控制器只负责映射状态码。
pub(crate) fn normalized_title(value: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_TITLE_CHARS {
        return Err(ItemError::InvalidInput);
    }
    Ok(trimmed.to_owned())
}

/// 按应用列出全部条目。顺序固定按 id，客户端不必自己排序。
pub(crate) async fn list(db: &impl ConnectionTrait, app: AppId) -> Result<Vec<Model>> {
    Entity::find()
        .filter(Column::AppId.eq(app.as_uuid()))
        .order_by_asc(Column::Id)
        .all(db)
        .await
        .map_err(|_| ItemError::Storage)
}

/// 读取本应用的单个条目；别的应用的 id 与服务端不存在同形。
pub(crate) async fn find(db: &impl ConnectionTrait, app: AppId, id: Uuid) -> Result<Model> {
    Entity::find_by_id(id)
        .filter(Column::AppId.eq(app.as_uuid()))
        .one(db)
        .await
        .map_err(|_| ItemError::Storage)?
        .ok_or(ItemError::NotFound)
}

pub(crate) async fn create(
    db: &impl ConnectionTrait,
    app: AppId,
    title: &str,
    done: bool,
) -> Result<Model> {
    ActiveModel {
        id: Set(Uuid::new_v4()),
        app_id: Set(app.as_uuid()),
        title: Set(title.to_owned()),
        done: Set(done),
    }
    .insert(db)
    .await
    .map_err(|_| ItemError::Storage)
}

/// 只写请求给出的字段。两个字段都没给时由控制器先判 422，这里不再重复判断。
pub(crate) async fn update(
    db: &impl ConnectionTrait,
    app: AppId,
    id: Uuid,
    title: Option<&str>,
    done: Option<bool>,
) -> Result<Model> {
    let mut update = Entity::update_many()
        .filter(Column::AppId.eq(app.as_uuid()))
        .filter(Column::Id.eq(id));
    if let Some(title) = title {
        update = update.col_expr(Column::Title, Expr::value(title));
    }
    if let Some(done) = done {
        update = update.col_expr(Column::Done, Expr::value(done));
    }
    // 应用范围写进 WHERE：只凭 id 更新会让别的应用改到本应用的条目。
    if update
        .exec(db)
        .await
        .map_err(|_| ItemError::Storage)?
        .rows_affected
        == 0
    {
        return Err(ItemError::NotFound);
    }
    find(db, app, id).await
}

pub(crate) async fn delete(db: &impl ConnectionTrait, app: AppId, id: Uuid) -> Result<()> {
    let deleted = Entity::delete_many()
        .filter(Column::AppId.eq(app.as_uuid()))
        .filter(Column::Id.eq(id))
        .exec(db)
        .await
        .map_err(|_| ItemError::Storage)?
        .rows_affected;
    if deleted == 0 {
        return Err(ItemError::NotFound);
    }
    Ok(())
}
