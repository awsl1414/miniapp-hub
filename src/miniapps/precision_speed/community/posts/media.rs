use std::collections::HashMap;

use sea_orm::{ConnectionTrait, DbBackend, Statement, Value, prelude::Uuid};

use super::super::policy::{Error, MAX_IMAGES, Result};
use super::Post;
use crate::platform::applications::AppId;

/// 一版的配图投影：当前版本的有序槽 ID。顺序就是客户端提交的顺序，读侧不重排。
///
/// 只按 `(应用, 帖子, 版本)` 取候选。帖子行原地升版，所以「当前公开版」「本人待审/失败版」
/// 都读同一个 `revision`；换版或删除时旧候选已被受理生命周期撤走，自然查不到。
/// 已释放引用（`reference_released_at`）的代次退出版投影：作者可以释放单张已绑定的图，
/// 而不改动那份不可变的有序清单（它是审核组证据）。
pub(crate) async fn version_images(db: &impl ConnectionTrait, post: &Post) -> Result<Vec<Uuid>> {
    let rows = db
        .query_all_raw(statement(
            "SELECT i.slot_id
             FROM precision_speed_community_media_admissions a
             JOIN precision_speed_community_media_private_images i USING (work_id)
             JOIN miniapp_private_file_generations g ON g.id = i.generation
             WHERE (a.app_id,a.post_id,a.revision)=($1,$2,$3) AND a.approved AND i.approved
               AND g.reference_released_at IS NULL
             ORDER BY i.position",
            [post.app_id.into(), post.id.into(), post.revision.into()],
        ))
        .await
        .map_err(|_| Error::Storage)?;
    let mut slots = Vec::with_capacity(rows.len());
    for row in rows {
        slots.push(row.try_get("", "slot_id").map_err(|_| Error::Storage)?);
    }
    ordered(slots)
}

/// 批量取多帖当版的配图，供列表类读投影一次取齐；未命中即该帖没有配图。
pub(crate) async fn versions_images<'a>(
    db: &impl ConnectionTrait,
    app: AppId,
    posts: impl Iterator<Item = &'a Post>,
) -> Result<HashMap<Uuid, Vec<Uuid>>> {
    let (ids, revisions): (Vec<Uuid>, Vec<i64>) = posts
        .filter(|post| post.public_time().is_some())
        .map(|post| (post.id, post.revision))
        .unzip();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = db
        .query_all_raw(statement(
            "SELECT k.post_id, i.slot_id
             FROM unnest($2::uuid[], $3::bigint[]) AS k(post_id, revision)
             JOIN precision_speed_community_media_admissions a
               ON (a.app_id,a.post_id,a.revision)=($1,k.post_id,k.revision)
             JOIN precision_speed_community_media_private_images i USING (work_id)
             JOIN miniapp_private_file_generations g ON g.id = i.generation
             WHERE a.approved AND i.approved AND g.reference_released_at IS NULL
             ORDER BY k.post_id, i.position",
            [app.as_uuid().into(), ids.into(), revisions.into()],
        ))
        .await
        .map_err(|_| Error::Storage)?;
    let mut grouped: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for row in rows {
        let post: Uuid = row.try_get("", "post_id").map_err(|_| Error::Storage)?;
        let slot: Uuid = row.try_get("", "slot_id").map_err(|_| Error::Storage)?;
        grouped.entry(post).or_default().push(slot);
    }
    grouped
        .into_iter()
        .map(|(post, slots)| Ok((post, ordered(slots)?)))
        .collect()
}

fn statement(text: &str, args: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, args)
}

/// 一版最多 9 张且互不为 nil；否则库存与受理记录不一致，宁可报错也不投影半套清单。
fn ordered(slots: Vec<Uuid>) -> Result<Vec<Uuid>> {
    (slots.len() <= MAX_IMAGES && !slots.iter().any(Uuid::is_nil))
        .then_some(slots)
        .ok_or(Error::Storage)
}
