use sea_orm::{ConnectionTrait, FromQueryResult};
use sha2::{Digest, Sha256};

use super::super::policy::MAX_IMAGES;
use super::{reservation::sql, *};
use crate::{
    miniapps::precision_speed::community::topics::storage::{self, PostVersion},
    platform::{
        applications::AppId,
        auth::{AuthError, OriginalSessionFence},
        content_safety::media::{
            ReviewImage, ReviewVariant, StateError,
            forum::{LockError, LockedGroup, Member, RecordedIntent},
            read_claimed_variant,
        },
        storage::PrivateFiles,
    },
};

#[derive(Clone, Copy)]
pub(crate) struct ClaimKey {
    pub post: Uuid,
    pub revision: i64,
    pub attempt: Uuid,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ClaimError {
    Rejected,
    Busy,
    Storage,
    CommitUnconfirmed,
}

#[must_use]
pub(crate) struct ClaimedForumImage {
    pending: PendingClaim,
}

struct PendingClaim {
    key: ClaimKey,
    original_session: i64,
    intent: RecordedIntent,
}

impl ClaimedForumImage {
    pub(crate) fn key(&self) -> ClaimKey {
        self.pending.key
    }

    pub(crate) fn original_session(&self) -> i64 {
        self.pending.original_session
    }

    pub(crate) fn binding(&self) -> &crate::platform::content_safety::media::ImageBinding {
        self.pending.intent.binding()
    }

    pub(crate) fn until_ms(&self) -> i64 {
        self.pending.intent.until_ms()
    }

    /// 取本图净化变体字节。只在本窗已领取的内部能力内复用平台受信口：
    /// 读取前复核原会话、当版、精确槽/代次与净化摘要，读取后再次复验，不跨 I/O 持锁。
    pub(crate) async fn read_variant(
        &self,
        db: &DatabaseConnection,
        files: &PrivateFiles,
        thumbnail: bool,
    ) -> ReviewVariant {
        read_claimed_variant(
            db,
            files,
            *self.binding(),
            self.original_session(),
            thumbnail,
        )
        .await
    }
}

#[cfg(test)]
#[path = "../../../../../tests/fixtures/precision_speed/community/media/forum_claim.rs"]
pub(super) mod tests;

/// 受理事务冻结的原会话、当版与整组出处；领取和末图收敛只从它取锁键。
#[derive(FromQueryResult, PartialEq, Eq)]
pub(super) struct Origin {
    pub(super) user_id: Uuid,
    pub(super) draft_id: String,
    pub(super) session_id: i64,
    pub(super) work_id: Uuid,
    pub(super) deadline_ms: i64,
    pub(super) last_position: i16,
    pub(super) forum_group_seal: Vec<u8>,
}

impl Origin {
    pub(super) async fn load(
        db: &impl ConnectionTrait,
        app: AppId,
        post: Uuid,
        revision: i64,
        lock: bool,
    ) -> Result<Self> {
        let lock = if lock { "FOR SHARE" } else { "" };
        Self::find_by_statement(sql(format!(
            "SELECT user_id,draft_id,session_id,work_id,deadline_ms,last_position,forum_group_seal
             FROM precision_speed_community_media_admissions
             WHERE (app_id,post_id,revision)=($1,$2,$3) AND approved AND forum_group_seal IS NOT NULL {lock}"
        ), [app.as_uuid().into(),post.into(),revision.into()]))
            .one(db).await?.ok_or(Error::NotFound)
    }
}

#[derive(FromQueryResult)]
struct Item {
    position: i16,
    attempt_id: Uuid,
    slot_id: Uuid,
    generation: Uuid,
    expires_at_ms: i64,
}

pub(super) async fn members(
    tx: &DatabaseTransaction,
    app: AppId,
    origin: &Origin,
) -> Result<Vec<Member>> {
    let rows = Item::find_by_statement(sql(
        "SELECT i.position,i.attempt_id,i.slot_id,i.generation,r.expires_at_ms
         FROM precision_speed_community_media_private_images i
         JOIN precision_speed_community_media_reservations r ON
             (r.id,r.app_id,r.user_id,r.draft_id,r.session_id,r.generation) =
             (i.slot_id,i.app_id,i.user_id,i.draft_id,i.session_id,i.generation)
         WHERE (i.work_id,i.app_id,i.user_id,i.draft_id,i.session_id,i.last_position)=($1,$2,$3,$4,$5,$6)
             AND i.approved AND r.occupied AND NOT r.closed
         ORDER BY i.position FOR SHARE OF i,r",
        [origin.work_id.into(),app.as_uuid().into(),origin.user_id.into(),origin.draft_id.as_str().into(),origin.session_id.into(),origin.last_position.into()],
    )).all(tx).await?;
    if !(1..=MAX_IMAGES).contains(&rows.len()) || rows.len() as i16 != origin.last_position + 1 {
        return Err(Error::Conflict);
    }
    rows.into_iter()
        .enumerate()
        .map(|(position, i)| {
            if i.position != position as i16 || i.expires_at_ms <= 0 {
                return Err(Error::Conflict);
            }
            Ok(Member {
                attempt: i.attempt_id,
                slot: i.slot_id,
                generation: i.generation,
            })
        })
        .collect()
}

pub(super) fn group_seal<'a>(
    post: &Post,
    session: i64,
    work: Uuid,
    deadline: i64,
    images: impl ExactSizeIterator<Item = &'a ReviewImage>,
) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"precision-speed.community.forum-group.v1\0");
    for id in [post.app_id, post.id, post.user_id, work] {
        h.update(id.as_bytes());
    }
    for number in [post.revision, session, deadline] {
        h.update(number.to_be_bytes());
    }
    h.update((images.len() as u8).to_be_bytes());
    for image in images {
        let b = image.binding;
        for id in [b.attempt, b.slot, b.generation] {
            h.update(id.as_bytes());
        }
        h.update(b.digest);
        h.update(image.bytes.to_be_bytes());
        h.update(image.format.as_str().as_bytes());
    }
    h.finalize().into()
}

pub(crate) async fn claim(
    db: &DatabaseConnection,
    app: &EnabledApp,
    key: ClaimKey,
) -> std::result::Result<ClaimedForumImage, ClaimError> {
    if key.post.is_nil() || key.attempt.is_nil() || !(1..=MAX_SAFE_INTEGER).contains(&key.revision)
    {
        return Err(ClaimError::Rejected);
    }
    // 无锁快照只决定取锁键；过版或换会话不能继承它的权限。
    let origin = Origin::load(db, app.id(), key.post, key.revision, false)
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
    let pending = match record_in(&tx, app, key, &origin).await {
        Ok(pending) => pending,
        Err(err) => {
            tx.rollback().await.map_err(|_| ClaimError::Storage)?;
            return Err(err);
        }
    };
    confirm(pending, tx.commit().await)
}

fn confirm(
    pending: PendingClaim,
    commit: std::result::Result<(), sea_orm::DbErr>,
) -> std::result::Result<ClaimedForumImage, ClaimError> {
    commit.map_err(|_| ClaimError::CommitUnconfirmed)?;
    Ok(ClaimedForumImage { pending })
}

async fn record_in(
    tx: &DatabaseTransaction,
    app: &EnabledApp,
    key: ClaimKey,
    origin: &Origin,
) -> std::result::Result<PendingClaim, ClaimError> {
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
    let post = Post::lock(tx, author.app, key.post)
        .await
        .map_err(domain_error)?;
    post.require_owner(author).map_err(domain_error)?;
    if post.revision != key.revision
        || post.draft_id != origin.draft_id
        || post.state != "media_pending_v1"
        || Origin::load(tx, author.app, key.post, key.revision, true)
            .await
            .map_err(domain_error)?
            != *origin
    {
        return Err(ClaimError::Rejected);
    }
    storage::load_current_approved_snapshot(
        tx,
        PostVersion {
            app: author.app,
            post_id: key.post,
            revision: key.revision,
        },
    )
    .await
    .map_err(|_| ClaimError::Storage)?;
    let members = members(tx, author.app, origin)
        .await
        .map_err(domain_error)?;
    let group = LockedGroup::lock(&fence, origin.work_id, &members)
        .await
        .map_err(|error| match error {
            LockError::Busy => ClaimError::Busy,
            LockError::Invalid => ClaimError::Rejected,
            LockError::Storage => ClaimError::Storage,
        })?;
    let intent = group
        .record_intent(key.attempt, |group| {
            (origin.forum_group_seal
                == group_seal(
                    &post,
                    origin.session_id,
                    origin.work_id,
                    origin.deadline_ms,
                    group.images(),
                ))
            .then_some(origin.deadline_ms)
        })
        .await
        .map_err(media_error)?;
    Ok(PendingClaim {
        key,
        original_session: origin.session_id,
        intent,
    })
}

fn domain_error(error: Error) -> ClaimError {
    match error {
        Error::Conflict | Error::NotFound | Error::Unauthorized => ClaimError::Rejected,
        _ => ClaimError::Storage,
    }
}

fn media_error(error: StateError) -> ClaimError {
    match error {
        StateError::InvalidBinding => ClaimError::Rejected,
        StateError::Storage | StateError::Entropy => ClaimError::Storage,
    }
}
