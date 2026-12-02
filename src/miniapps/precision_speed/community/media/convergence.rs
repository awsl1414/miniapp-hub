use sea_orm::{ActiveModelTrait, ActiveValue::Set, ConnectionTrait};
use sha2::{Digest, Sha256};

use super::{
    admission,
    claim::{ClaimError, Origin, group_seal, members},
    publication_fact::{self, CommittedImagePublication},
    reservation::sql,
    *,
};
use crate::{
    miniapps::precision_speed::community::{
        moderation::text::PostLocation,
        policy::MAX_IMAGES,
        topics::storage::{self, PostVersion},
    },
    models::precision_speed_community_text_posts as posts,
    platform::{
        applications::AppId,
        auth::{AuthError, OriginalSessionFence},
        content_safety::media::{
            ImageBinding, ImageFormat, ReviewImage, StateError, confirm_publish_in,
            forum::{LockError, LockedGroup},
        },
        storage::{FileError, FileReference, PrivateFiles, Purpose, SealedFile, Slot},
    },
};

#[cfg(test)]
#[path = "../../../../../tests/fixtures/precision_speed/community/media/convergence.rs"]
pub(super) mod tests;

/// 末图收敛：全组已持久确认后，在一个短事务内公开当版、绑定 F1、标记 M1、链接 B2 并写最低 S1 事实。
///
/// 全组同时锁住且全部 `accepted/pass` 才进入；B2 原精确批准快照（含有效 `[]`）、M1 全组确认、
/// F1 同一封存代次都在锁内复核。所有可等待锁（含 B2 目录）之后再用库钟复核全组最早截止，
/// 任何一步失败整笔回滚，不留下半套公开。
pub(in crate::miniapps::precision_speed::community) async fn converge(
    db: &DatabaseConnection,
    files: &PrivateFiles,
    app: &EnabledApp,
    post: Uuid,
    revision: i64,
) -> std::result::Result<CommittedImagePublication, ClaimError> {
    if post.is_nil() || !(1..=MAX_SAFE_INTEGER).contains(&revision) {
        return Err(ClaimError::Rejected);
    }
    // 无锁快照只用于确定取锁键；锁内必须重读并等值比较。
    let origin = Origin::load(db, app.id(), post, revision, false)
        .await
        .map_err(domain_error)?;
    let tx = db
        .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
        .await
        .map_err(|_| ClaimError::Storage)?;
    if tx.execute_unprepared("SET LOCAL lock_timeout='2s'; SET LOCAL statement_timeout='3s'; SET LOCAL transaction_timeout='5s'").await.is_err() {
        tx.rollback().await.map_err(|_| ClaimError::Storage)?;
        return Err(ClaimError::Storage);
    }
    match converge_in(&tx, files, app, post, revision, &origin).await {
        Ok(fact) => match tx.commit().await {
            Ok(()) => Ok(fact),
            Err(_) => Err(ClaimError::CommitUnconfirmed),
        },
        Err(error) => {
            tx.rollback().await.map_err(|_| ClaimError::Storage)?;
            Err(error)
        }
    }
}

async fn converge_in(
    tx: &DatabaseTransaction,
    files: &PrivateFiles,
    app: &EnabledApp,
    post_id: Uuid,
    revision: i64,
    origin: &Origin,
) -> std::result::Result<CommittedImagePublication, ClaimError> {
    let author = Author {
        app: app.id(),
        user: origin.user_id,
    };
    let fence = OriginalSessionFence::lock(tx, app, author.user, origin.session_id)
        .await
        .map_err(|error| match error {
            AuthError::Unauthorized => ClaimError::Rejected,
            _ => ClaimError::Storage,
        })?;
    lock_key(tx, author, "draft", origin.draft_id.as_bytes())
        .await
        .map_err(domain_error)?;
    let post = Post::lock(tx, author.app, post_id)
        .await
        .map_err(domain_error)?;
    post.require_owner(author).map_err(domain_error)?;
    if post.revision != revision
        || post.draft_id != origin.draft_id
        || post.state != "media_pending_v1"
        || Origin::load(tx, author.app, post_id, revision, true)
            .await
            .map_err(domain_error)?
            != *origin
    {
        return Err(ClaimError::Rejected);
    }
    // 快照的写入与删除都在父帖锁内进行，因此这里的短事务读取就是当版精确批准结果。
    storage::load_current_approved_snapshot(
        tx,
        PostVersion {
            app: author.app,
            post_id,
            revision,
        },
    )
    .await
    .map_err(|_| ClaimError::Storage)?;
    let group_members = members(tx, author.app, origin)
        .await
        .map_err(domain_error)?;
    let publication = LockedGroup::lock_to_publish(&fence, origin.work_id, &group_members)
        .await
        .map_err(lock_error)?;
    if origin.forum_group_seal
        != group_seal(
            &post,
            origin.session_id,
            origin.work_id,
            origin.deadline_ms,
            publication.images().iter(),
        )
    {
        return Err(ClaimError::Rejected);
    }
    let mut until = origin.deadline_ms.min(publication.until_ms());
    let mut ordered: Vec<&ReviewImage> = publication.images().iter().collect();
    ordered.sort_unstable_by_key(|image| image.binding.slot);
    for image in &ordered {
        let b = image.binding;
        let (digest, bytes, format, expiry) =
            PrivateFiles::lock_community_review_evidence_in(&fence, b.slot, b.generation)
                .await
                .map_err(|error| match error {
                    FileError::Missing => ClaimError::Rejected,
                    _ => ClaimError::Storage,
                })?;
        if (digest, i32::try_from(bytes).ok(), ImageFormat::from(format))
            != (b.digest, Some(image.bytes), image.format)
        {
            return Err(ClaimError::Rejected);
        }
        until = until.min(expiry);
    }
    // 域、原会话、M1 与 F1 的锁都已就位；先取最终业务毫秒，再写 B2 链接。
    // 帖子与链接保留毫秒精度（不得早于提交时间），只有 S1 事实向下取整到秒。
    let at = publication.gate(until).await.map_err(media_error)?;
    storage::link_published_in(
        tx,
        PostVersion {
            app: author.app,
            post_id,
            revision,
        },
        at,
    )
    .await
    .map_err(|_| ClaimError::Storage)?;
    // 最后一个可等待锁（B2 目录 upsert）之后用库钟复核全组最早截止与原会话。
    let gate = publication.gate(until).await.map_err(media_error)?;
    if gate.div_euclid(1000) != at.div_euclid(1000) {
        // 业务毫秒已与最终门不同秒：整笔退由调用方重试。
        return Err(ClaimError::Busy);
    }
    // 同事务提交：F1 绑定原槽稳定引用 → 公开当版 → M1 标记 → 最低 S1 事实。
    for image in &ordered {
        let b = image.binding;
        files
            .bind_in(tx, reference(origin.work_id, b))
            .await
            .map_err(|_| ClaimError::Storage)?;
    }
    publish_in(tx, post, at).await.map_err(domain_error)?;
    for image in &ordered {
        if !confirm_publish_in(tx, image.binding)
            .await
            .map_err(media_error)?
        {
            return Err(ClaimError::Rejected);
        }
    }
    publication_fact::finish(tx, author, post_id, revision, at).await
}

/// 整版失败：任一图被明确拒绝或结果不可读、未在期限内通过时，整版落到同一终态。
///
/// 不部分公开、不剥图降级成文字帖：受理时写入的候选与槽位原样保留（作者仍能读到该版
/// 自己的有序清单并按 R7 重提），只撤同组精确 M1 尝试并把当版写进 `rejected` /
/// `reviewUnavailable`，`details.issues[]` 由 `review_fields` 的图位置回显。
pub(in crate::miniapps::precision_speed::community) async fn fail(
    db: &DatabaseConnection,
    app: &EnabledApp,
    post_id: Uuid,
    revision: i64,
    rejected: bool,
    positions: &[usize],
) -> std::result::Result<(), ClaimError> {
    if post_id.is_nil()
        || !(1..=MAX_SAFE_INTEGER).contains(&revision)
        || positions.is_empty()
        || positions.len() > MAX_IMAGES
        || positions.iter().any(|position| *position >= MAX_IMAGES)
    {
        return Err(ClaimError::Rejected);
    }
    let origin = Origin::load(db, app.id(), post_id, revision, false)
        .await
        .map_err(domain_error)?;
    let tx = db
        .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
        .await
        .map_err(|_| ClaimError::Storage)?;
    if tx
        .execute_unprepared(
            "SET LOCAL lock_timeout='2s'; SET LOCAL statement_timeout='3s'; SET LOCAL transaction_timeout='5s'",
        )
        .await
        .is_err()
    {
        tx.rollback().await.map_err(|_| ClaimError::Storage)?;
        return Err(ClaimError::Storage);
    }
    match fail_in(&tx, app, post_id, revision, &origin, rejected, positions).await {
        Ok(()) => match tx.commit().await {
            Ok(()) => Ok(()),
            Err(_) => Err(ClaimError::CommitUnconfirmed),
        },
        Err(error) => {
            tx.rollback().await.map_err(|_| ClaimError::Storage)?;
            Err(error)
        }
    }
}

async fn fail_in(
    tx: &DatabaseTransaction,
    app: &EnabledApp,
    post_id: Uuid,
    revision: i64,
    origin: &Origin,
    rejected: bool,
    positions: &[usize],
) -> std::result::Result<(), ClaimError> {
    let author = Author {
        app: app.id(),
        user: origin.user_id,
    };
    // 与收敛同一取锁顺序：原会话、草稿键、当版行，最后复核受理出处。
    let _fence = OriginalSessionFence::lock(tx, app, author.user, origin.session_id)
        .await
        .map_err(|error| match error {
            AuthError::Unauthorized => ClaimError::Rejected,
            _ => ClaimError::Storage,
        })?;
    lock_key(tx, author, "draft", origin.draft_id.as_bytes())
        .await
        .map_err(domain_error)?;
    let post = Post::lock(tx, author.app, post_id)
        .await
        .map_err(domain_error)?;
    post.require_owner(author).map_err(domain_error)?;
    if post.revision != revision
        || post.draft_id != origin.draft_id
        || post.state != "media_pending_v1"
        || Origin::load(tx, author.app, post_id, revision, true)
            .await
            .map_err(domain_error)?
            != *origin
    {
        return Err(ClaimError::Rejected);
    }
    revoke_group_in(tx, author, origin)
        .await
        .map_err(domain_error)?;
    let fields: Vec<PostLocation> = positions
        .iter()
        .map(|index| PostLocation::Image(*index))
        .collect();
    let mut row: posts::ActiveModel = post.into();
    row.state = Set(if rejected {
        "rejected".into()
    } else {
        "reviewUnavailable".into()
    });
    row.review_fields = Set(serde_json::to_value(fields).map_err(|_| ClaimError::Storage)?);
    row.update(tx).await.map_err(|_| ClaimError::Storage)?;
    Ok(())
}

/// 撤同组精确 M1 尝试：同应用/主体/工作版与固定用途场景，不触碰其他帖子或头像。
async fn revoke_group_in(tx: &DatabaseTransaction, author: Author, origin: &Origin) -> Result<()> {
    tx.execute_raw(sql(
        "UPDATE miniapp_media_review_attempts SET revoked_at=clock_timestamp()
         WHERE (app_id,subject_id,business_version)=($1,$2,$3)
           AND purpose=1 AND scene=3 AND revoked_at IS NULL",
        [
            author.app.as_uuid().into(),
            author.user.into(),
            origin.work_id.into(),
        ],
    ))
    .await?;
    Ok(())
}

/// 公开当版：只把仍处于内部待审状态、且已锁住的同一行推进到公开。
async fn publish_in(tx: &DatabaseTransaction, post: Post, at: i64) -> Result<()> {
    if post.state != "media_pending_v1" || post.published_at_ms.is_some() {
        return Err(Error::Conflict);
    }
    let mut row: posts::ActiveModel = post.into();
    row.state = Set("published".into());
    row.published_at_ms = Set(Some(at));
    row.update(tx).await?;
    Ok(())
}

/// 变版、删除或下架:同一事务内先精确撤旧候选与图权，再按原版撤挂并清快照。
///
/// 调用方必须已锁住父帖并负责推进版本或状态；案件证据的保留与释放不在本窗。
pub(in crate::miniapps::precision_speed::community) async fn retire_in(
    tx: &DatabaseTransaction,
    author: Author,
    post: &Post,
) -> Result<()> {
    post.require_owner(author)?;
    let version = PostVersion {
        app: author.app,
        post_id: post.id,
        revision: post.revision,
    };
    let origin = match Origin::load(tx, author.app, post.id, post.revision, true).await {
        Ok(origin) => origin,
        Err(Error::NotFound) => return Ok(()),
        Err(error) => return Err(error),
    };
    if origin.user_id != author.user || post.state != "media_pending_v1" {
        return Err(Error::Conflict);
    }
    revoke_group_in(tx, author, &origin).await?;
    for (slot, generation) in slots(tx, author.app, &origin).await? {
        // 未绑定代次没有引用可释放；已绑定的按原稳定引用释放后交给回收。
        let _ = PrivateFiles::release_reference_in(
            tx,
            reference(
                origin.work_id,
                ImageBinding {
                    app: author.app,
                    subject: author.user,
                    attempt: Uuid::nil(),
                    version: origin.work_id,
                    slot,
                    purpose: Purpose::Community,
                    generation,
                    digest: [0; 32],
                },
            ),
        )
        .await;
    }
    storage::unlink_in(tx, version).await.map_err(topic_error)?;
    storage::clear_snapshot_in(tx, version)
        .await
        .map_err(topic_error)?;
    admission::retire_failed_in(tx, post).await
}

async fn slots(tx: &DatabaseTransaction, app: AppId, origin: &Origin) -> Result<Vec<(Uuid, Uuid)>> {
    let rows = tx
        .query_all_raw(sql(
            "SELECT slot_id,generation FROM precision_speed_community_media_private_images
             WHERE (work_id,app_id,user_id,draft_id,session_id,last_position)=($1,$2,$3,$4,$5,$6)
             ORDER BY position",
            [
                origin.work_id.into(),
                app.as_uuid().into(),
                origin.user_id.into(),
                origin.draft_id.as_str().into(),
                origin.session_id.into(),
                origin.last_position.into(),
            ],
        ))
        .await?;
    rows.into_iter()
        .map(|row| Ok((row.try_get("", "slot_id")?, row.try_get("", "generation")?)))
        .collect()
}

/// 原槽稳定引用：同一工作版/槽/代次总是同一引用，重放不会另造绑定。
fn reference(work: Uuid, binding: ImageBinding) -> FileReference {
    let mut hash = Sha256::new();
    hash.update(b"precision-speed.community.forum-reference.v1\0");
    for id in [work, binding.slot, binding.generation] {
        hash.update(id.as_bytes());
    }
    let digest = hash.finalize();
    let mut id = [0_u8; 16];
    id.copy_from_slice(&digest[..16]);
    FileReference {
        file: SealedFile {
            slot: Slot {
                app: binding.app,
                subject: binding.subject,
                id: binding.slot,
                purpose: binding.purpose,
            },
            generation: binding.generation,
        },
        id: Uuid::from_bytes(id),
    }
}

fn topic_error(error: storage::Error) -> Error {
    match error {
        storage::Error::LinkVersionMismatch
        | storage::Error::InvalidSnapshot
        | storage::Error::MissingSnapshot
        | storage::Error::UnapprovedSnapshot => Error::Conflict,
        _ => Error::Storage,
    }
}

fn lock_error(error: LockError) -> ClaimError {
    match error {
        LockError::Busy => ClaimError::Busy,
        LockError::Invalid => ClaimError::Rejected,
        LockError::Storage => ClaimError::Storage,
    }
}

fn media_error(error: StateError) -> ClaimError {
    match error {
        StateError::InvalidBinding => ClaimError::Rejected,
        StateError::Storage | StateError::Entropy => ClaimError::Storage,
    }
}

fn domain_error(error: Error) -> ClaimError {
    match error {
        Error::Conflict | Error::NotFound | Error::Unauthorized => ClaimError::Rejected,
        _ => ClaimError::Storage,
    }
}
