use sea_orm::ConnectionTrait;

use std::collections::HashSet;

use super::super::policy::{Field, LocatedIssue, MAX_IMAGES, Reason};
use super::{
    reservation::{DraftLock, FileEnv, now, sql},
    *,
};
use crate::platform::content_safety::media::stage_forum_in;

#[derive(Clone, Copy)]
pub(crate) struct Images<'a> {
    pub env: &'a FileEnv<'a>,
    pub ids: &'a [Uuid],
}

/// 有序清单的批内形状：0–9 个互不相同且非 nil 的槽 ID，超量按首个越界位置报 `length`。
///
/// HTTP 解析与受理共用这一处判据：解析时无需私有文件端口就能回 `422`，受理时再对
/// 非 HTTP 调用方兜底。归属与就绪状态另由 [`Images::freeze`] 按零基位置校验。
pub(crate) fn validate_ids(ids: &[Uuid]) -> Result<()> {
    // 超量只报首个越界位置：再逐个检查越界元素只会把同一个上限错误说很多遍。
    if ids.len() > MAX_IMAGES {
        return Err(Error::Issues(vec![LocatedIssue::at(
            Field::ImageIds,
            MAX_IMAGES,
            Reason::Length,
        )]));
    }
    let mut issues = Vec::new();
    let mut seen = HashSet::new();
    for (index, id) in ids.iter().enumerate() {
        if id.is_nil() || !seen.insert(*id) {
            issues.push(LocatedIssue::at(Field::ImageIds, index, Reason::Invalid));
        }
    }
    if !issues.is_empty() {
        return Err(Error::Issues(issues));
    }
    Ok(())
}

impl Images<'_> {
    pub(super) fn validate(self) -> Result<()> {
        validate_ids(self.ids)
    }

    pub(super) async fn freeze(
        self,
        tx: &DatabaseTransaction,
        actor: &Authenticated,
        post: &Post,
        approved: bool,
        reused: &[Uuid],
    ) -> Result<i64> {
        let author = Author {
            app: actor.app_id(),
            user: actor.user_id(),
        };
        post.require_owner(author)?;
        let session = actor
            .session_reference(tx)
            .await
            .map_err(|_| Error::Unauthorized)?
            .row_id();
        let fence = self.env.fence(tx, actor).await?;
        let draft = DraftLock::first_submission(tx, author, &post.draft_id, session);
        let mut order: Vec<_> = self.ids.iter().copied().enumerate().collect();
        order.sort_unstable_by_key(|&(_, id)| id);
        let mut reservations = Vec::with_capacity(order.len());
        for (position, id) in order {
            // 未知、异主、跨草稿与尚未封存的槽对客户端一律是「这张图填得不对」：
            // 不区分「不存在」与「不是你的」，也不泄漏该 imageId 是否曾存在。
            let invalid = || {
                Error::Issues(vec![LocatedIssue::at(
                    Field::ImageIds,
                    position,
                    Reason::Invalid,
                )])
            };
            let r = draft.by_id(id).await?.ok_or_else(invalid)?;
            let same_source = r.occupied && reused.contains(&id);
            let new_slot = !r.occupied
                && r.source_revision
                    == post
                        .revision
                        .checked_sub(1)
                        .filter(|revision| *revision > 0);
            if r.session_id != session || r.closed || !(same_source || new_slot) {
                return Err(invalid());
            }
            reservations.push((position, r));
        }
        let mut deadline = i64::MAX;
        let mut evidence = Vec::with_capacity(reservations.len());
        for (position, r) in reservations {
            let generation = r.generation.ok_or_else(|| {
                Error::Issues(vec![LocatedIssue::at(
                    Field::ImageIds,
                    position,
                    Reason::Invalid,
                )])
            })?;
            let (file, f1_until) = fence
                .review_evidence(self.env.files, r.id, generation)
                .await
                .map_err(reservation::file_error)?;
            // 已封存代次只受 F1 精确未绑定截止约束：上传窗管的是「写字节」，对已封存的槽
            // 不再生效，取两者的较早值会把整版预算错误地压到上传窗上。
            deadline = deadline.min(f1_until);
            evidence.push((position, file));
        }
        if deadline <= now(tx).await? {
            return Err(Error::Conflict);
        }
        let work = Uuid::new_v4();
        let count = (evidence.len() - 1) as i16;
        tx.execute_raw(sql("INSERT INTO precision_speed_community_media_admissions (app_id,post_id,revision,user_id,draft_id,session_id,work_id,deadline_ms,last_position,approved) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)", [post.app_id.into(),post.id.into(),post.revision.into(),post.user_id.into(),post.draft_id.as_str().into(),session.into(),work.into(),deadline.into(),count.into(),approved.into()])).await?;
        let mut staged = Vec::with_capacity(evidence.len());
        evidence.sort_unstable_by_key(|(position, _)| *position);
        for (position, file) in evidence {
            let attempt = approved.then(Uuid::new_v4);
            if let Some(id) = attempt {
                staged.push(
                    stage_forum_in(tx, file, session, work, id)
                        .await
                        .map_err(|_| Error::Storage)?,
                );
            }
            tx.execute_raw(sql("INSERT INTO precision_speed_community_media_private_images (work_id,app_id,user_id,draft_id,session_id,last_position,position,slot_id,generation,attempt_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)", [work.into(),post.app_id.into(),post.user_id.into(),post.draft_id.as_str().into(),session.into(),count.into(),(position as i16).into(),file.slot.id.into(),file.generation.into(),attempt.into()])).await?;
            tx.execute_raw(sql(
                "UPDATE precision_speed_community_media_reservations SET occupied=true WHERE id=$1",
                [file.slot.id.into()],
            ))
            .await?;
        }
        if approved {
            let seal = super::claim::group_seal(post, session, work, deadline, staged.iter());
            let changed = tx.execute_raw(sql(
                "UPDATE precision_speed_community_media_admissions SET forum_group_seal=$2 WHERE work_id=$1 AND forum_group_seal IS NULL",
                [work.into(), seal.to_vec().into()],
            )).await?;
            if changed.rows_affected() != 1 {
                return Err(Error::Storage);
            }
        }
        Ok(deadline)
    }

    pub(super) async fn check_replay(self, tx: &DatabaseTransaction, post: &Post) -> Result<()> {
        (source_images(tx, post).await? == self.ids)
            .then_some(())
            .ok_or(Error::Storage)
    }
}

pub(super) async fn source_images(tx: &DatabaseTransaction, post: &Post) -> Result<Vec<Uuid>> {
    let rows = tx.query_all_raw(sql("SELECT i.slot_id FROM precision_speed_community_media_admissions a JOIN precision_speed_community_media_private_images i USING (work_id) WHERE (a.app_id,a.post_id,a.revision,a.user_id,a.draft_id)=($1,$2,$3,$4,$5) ORDER BY i.position", [post.app_id.into(),post.id.into(),post.revision.into(),post.user_id.into(),post.draft_id.as_str().into()])).await?;
    rows.into_iter()
        .map(|row| Ok(row.try_get("", "slot_id")?))
        .collect()
}

pub(super) async fn retire_failed_in(tx: &DatabaseTransaction, post: &Post) -> Result<()> {
    let values = [post.app_id.into(), post.id.into(), post.revision.into()];
    tx.execute_raw(sql("DELETE FROM precision_speed_community_media_private_images WHERE work_id = (SELECT work_id FROM precision_speed_community_media_admissions WHERE (app_id,post_id,revision)=($1,$2,$3))", values.clone())).await?;
    tx.execute_raw(sql("DELETE FROM precision_speed_community_media_admissions WHERE (app_id,post_id,revision)=($1,$2,$3)", values)).await?;
    Ok(())
}

pub(crate) enum Accepted {
    Text(Mutation<Submission>),
    /// 带图受理已提交、正待审：回包与文字版同一个 `Submission` 形状，只有状态不同。
    Pending(Mutation<Submission>),
}
