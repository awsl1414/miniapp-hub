use sea_orm::ConnectionTrait;

use super::{claim::ClaimError, reservation::sql, *};
use crate::platform::applications::AppId;

/// 最低 S1 事实的固定语义；同一语义下 `(应用, 帖子, 版本)` 只能有一条。
const SEMANTICS: &str = "community.post.images.published.v1";

/// 已提交的图片公开事实：只证明该应用、该配图帖版本、该已核作者在最终门一刻已公开。
///
/// 业务发生时间向下取整到秒，供 S1 以 24 小时保守上界增量读取；它不是 COMMIT 时间，
/// 也不证明帖子此刻仍公开、不授权发送，也不代替案件保留或擦除。
#[derive(PartialEq, Eq, Debug)]
pub(crate) struct CommittedImagePublication {
    pub(crate) app: AppId,
    pub(crate) post: Uuid,
    pub(crate) revision: i64,
    pub(crate) author: Uuid,
    pub(crate) occurred_at_ms: i64,
}

impl CommittedImagePublication {
    /// 只读主库上已提交的精确事实；须同时给出已核作者，缺一不得命中。
    pub(crate) async fn read(
        db: &impl ConnectionTrait,
        author: Author,
        post: Uuid,
        revision: i64,
    ) -> std::result::Result<Option<Self>, ClaimError> {
        let row = db
            .query_one_raw(sql(
                "SELECT occurred_at_ms FROM precision_speed_community_image_publication_facts
                 WHERE (app_id,semantics,post_id,revision,author_id)=($1,$2,$3,$4,$5)",
                [
                    author.app.as_uuid().into(),
                    SEMANTICS.into(),
                    post.into(),
                    revision.into(),
                    author.user.into(),
                ],
            ))
            .await
            .map_err(|_| ClaimError::Storage)?;
        row.map(|row| {
            Ok(Self {
                app: author.app,
                post,
                revision,
                author: author.user,
                occurred_at_ms: row
                    .try_get("", "occurred_at_ms")
                    .map_err(|_| ClaimError::Storage)?,
            })
        })
        .transpose()
    }

    /// 按业务发生时间顺序读已提交事实；调用方以 24 小时保守窗口自行收敛增量。
    pub(crate) async fn read_since(
        db: &impl ConnectionTrait,
        app: AppId,
        since_ms: i64,
        limit: u32,
    ) -> std::result::Result<Vec<Self>, ClaimError> {
        db.query_all_raw(sql(
            "SELECT post_id,revision,author_id,occurred_at_ms
             FROM precision_speed_community_image_publication_facts
             WHERE (app_id,semantics)=($1,$2) AND occurred_at_ms >= $3
             ORDER BY occurred_at_ms, post_id LIMIT $4",
            [
                app.as_uuid().into(),
                SEMANTICS.into(),
                since_ms.into(),
                i64::from(limit.min(256)).into(),
            ],
        ))
        .await
        .map_err(|_| ClaimError::Storage)?
        .into_iter()
        .map(|row| {
            Ok(Self {
                app,
                post: row
                    .try_get("", "post_id")
                    .map_err(|_| ClaimError::Storage)?,
                revision: row
                    .try_get("", "revision")
                    .map_err(|_| ClaimError::Storage)?,
                author: row
                    .try_get("", "author_id")
                    .map_err(|_| ClaimError::Storage)?,
                occurred_at_ms: row
                    .try_get("", "occurred_at_ms")
                    .map_err(|_| ClaimError::Storage)?,
            })
        })
        .collect()
    }
}

/// 与公开、绑定、M1 标记同一主库提交；发布之后才到的冲突不能改写已交付事实。
pub(super) async fn finish(
    tx: &DatabaseTransaction,
    author: Author,
    post: Uuid,
    revision: i64,
    at_ms: i64,
) -> std::result::Result<CommittedImagePublication, ClaimError> {
    let occurred_at_ms = at_ms.div_euclid(1000) * 1000;
    tx.execute_raw(sql(
        "INSERT INTO precision_speed_community_image_publication_facts
            (app_id,semantics,post_id,revision,author_id,occurred_at_ms)
         VALUES ($1,$2,$3,$4,$5,$6)",
        [
            author.app.as_uuid().into(),
            SEMANTICS.into(),
            post.into(),
            revision.into(),
            author.user.into(),
            occurred_at_ms.into(),
        ],
    ))
    .await
    .map_err(|_| ClaimError::Storage)?;
    Ok(CommittedImagePublication {
        app: author.app,
        post,
        revision,
        author: author.user,
        occurred_at_ms,
    })
}
