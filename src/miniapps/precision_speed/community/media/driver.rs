//! 社区配图待审版的推进扫描。
//!
//! M1 回调只落收件，不推进帖子状态；本模块按当版精确尝试的持久结果决定「收敛公开」
//! 还是「整版失败」。它自己不加锁，也不缓存审核结论：每条判定都读主库当前行，再由
//! [`converge`] / [`fail`] 在各自的短事务里重读复核。

use sea_orm::{ConnectionTrait, DbBackend, FromQueryResult, Statement, Value, prelude::Uuid};

use super::super::policy::MAX_IMAGES;
use super::{claim::ClaimError, convergence, reservation::sql, *};
use crate::platform::{auth::EnabledApp, storage::PrivateFiles};

/// 一轮扫描的结果，供任务回显；不参与任何判定。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) converged: usize,
    pub(crate) failed: usize,
    pub(crate) waiting: usize,
    pub(crate) skipped: usize,
}

/// 一组图片尝试的当前结论：只要有一条确定拒绝，整版就是拒绝；否则只要有不可读结论就整版失败。
enum Group {
    Ready,
    Rejected(Vec<usize>),
    Unavailable(Vec<usize>),
    Waiting,
}

#[derive(FromQueryResult)]
struct Pending {
    post_id: Uuid,
    revision: i64,
    work_id: Uuid,
    deadline_ms: i64,
}

#[derive(FromQueryResult)]
struct Attempt {
    position: i16,
    phase: String,
    verdict: Option<String>,
    invalid: bool,
    conflicted: bool,
    claimed: bool,
}

impl Attempt {
    /// 只有仍持有领取上界、未被撤销/冲突且判定通过的尝试才可公开。
    fn publishable(&self) -> bool {
        self.phase == "accepted"
            && self.verdict.as_deref() == Some("pass")
            && self.claimed
            && !self.invalid
            && !self.conflicted
    }

    fn rejected(&self) -> bool {
        matches!(self.verdict.as_deref(), Some("risky" | "review")) || self.phase == "rejected"
    }

    fn unavailable(&self) -> bool {
        matches!(self.verdict.as_deref(), Some("unclear"))
            || matches!(self.phase.as_str(), "unknown" | "not_sent")
            || self.conflicted
    }
}

/// 推进一批已受理、仍在待审的配图版；`limit` 限制单轮扫描量。
///
/// 存储类失败直接向上返回（任务按未完成处理），业务状态变化（换版、删除、下架）只计跳过。
pub(crate) async fn advance(
    db: &DatabaseConnection,
    files: &PrivateFiles,
    app: &EnabledApp,
    limit: u32,
) -> std::result::Result<Outcome, ClaimError> {
    let mut outcome = Outcome::default();
    let candidates = db
        .query_all_raw(sql(
            "SELECT a.post_id,a.revision,a.work_id,a.deadline_ms
             FROM precision_speed_community_media_admissions a
             JOIN precision_speed_community_text_posts p
               ON (p.app_id,p.id,p.revision)=(a.app_id,a.post_id,a.revision)
             WHERE a.app_id=$1 AND a.approved AND a.forum_group_seal IS NOT NULL
               AND p.state='media_pending_v1'
             ORDER BY a.deadline_ms,a.post_id
             LIMIT $2",
            [
                app.id().as_uuid().into(),
                i64::from(limit.clamp(1, 64)).into(),
            ],
        ))
        .await
        .map_err(|_| ClaimError::Storage)?;
    let candidates = candidates
        .into_iter()
        .map(|row| {
            Ok(Pending {
                post_id: row
                    .try_get("", "post_id")
                    .map_err(|_| ClaimError::Storage)?,
                revision: row
                    .try_get("", "revision")
                    .map_err(|_| ClaimError::Storage)?,
                work_id: row
                    .try_get("", "work_id")
                    .map_err(|_| ClaimError::Storage)?,
                deadline_ms: row
                    .try_get("", "deadline_ms")
                    .map_err(|_| ClaimError::Storage)?,
            })
        })
        .collect::<std::result::Result<Vec<_>, ClaimError>>()?;
    if candidates.is_empty() {
        return Ok(outcome);
    }
    let now = now_ms(db).await?;
    for pending in candidates {
        let attempts = attempts(db, pending.work_id).await?;
        match classify(&attempts, pending.deadline_ms, now) {
            Group::Ready => {
                match convergence::converge(db, files, app, pending.post_id, pending.revision).await
                {
                    Ok(_) => outcome.converged += 1,
                    Err(ClaimError::Rejected | ClaimError::Busy) => outcome.skipped += 1,
                    Err(error) => return Err(error),
                }
            }
            Group::Rejected(positions) => {
                fail(db, app, &pending, true, &positions, &mut outcome).await?
            }
            Group::Unavailable(positions) => {
                fail(db, app, &pending, false, &positions, &mut outcome).await?
            }
            Group::Waiting => outcome.waiting += 1,
        }
    }
    Ok(outcome)
}

async fn fail(
    db: &DatabaseConnection,
    app: &EnabledApp,
    pending: &Pending,
    rejected: bool,
    positions: &[usize],
    outcome: &mut Outcome,
) -> std::result::Result<(), ClaimError> {
    match convergence::fail(
        db,
        app,
        pending.post_id,
        pending.revision,
        rejected,
        positions,
    )
    .await
    {
        Ok(()) => outcome.failed += 1,
        Err(ClaimError::Rejected | ClaimError::Busy) => outcome.skipped += 1,
        Err(error) => return Err(error),
    }
    Ok(())
}

/// 判定顺序：确定拒绝优先于不可读，两者都优先于「还没结论」。
fn classify(attempts: &[Attempt], deadline_ms: i64, now: i64) -> Group {
    if attempts.is_empty() || attempts.len() > MAX_IMAGES {
        return Group::Waiting;
    }
    let rejected: Vec<usize> = attempts
        .iter()
        .filter(|attempt| attempt.rejected())
        .map(|attempt| usize::try_from(attempt.position).unwrap_or(usize::MAX))
        .collect();
    if !rejected.is_empty() {
        return Group::Rejected(rejected);
    }
    let mut unavailable: Vec<usize> = attempts
        .iter()
        .filter(|attempt| attempt.unavailable())
        .map(|attempt| usize::try_from(attempt.position).unwrap_or(usize::MAX))
        .collect();
    if unavailable.is_empty() && deadline_ms <= now {
        // 整版业务截止已过而仍无结论：整版不可读，指向所有尚无通过结论的图。
        unavailable = attempts
            .iter()
            .filter(|attempt| !attempt.publishable())
            .map(|attempt| usize::try_from(attempt.position).unwrap_or(usize::MAX))
            .collect();
    }
    if !unavailable.is_empty() {
        unavailable.sort_unstable();
        return Group::Unavailable(unavailable);
    }
    if attempts.iter().all(Attempt::publishable) && (attempts.len() - 1) as i16 == last(attempts) {
        return Group::Ready;
    }
    Group::Waiting
}

fn last(attempts: &[Attempt]) -> i16 {
    attempts.last().map_or(-1, |attempt| attempt.position)
}

async fn attempts(
    db: &impl ConnectionTrait,
    work: Uuid,
) -> std::result::Result<Vec<Attempt>, ClaimError> {
    db.query_all_raw(statement(
        "SELECT i.position,a.phase,a.verdict,
                a.revoked_at IS NOT NULL AS invalid,
                a.conflict_at IS NOT NULL AS conflicted,
                a.forum_claim_until_ms IS NOT NULL AS claimed
         FROM precision_speed_community_media_private_images i
         JOIN miniapp_media_review_attempts a
           ON (a.app_id,a.attempt_id)=(i.app_id,i.attempt_id)
         WHERE i.work_id=$1
         ORDER BY i.position",
        [work.into()],
    ))
    .await
    .map_err(|_| ClaimError::Storage)?
    .into_iter()
    .map(|row| {
        Ok(Attempt {
            position: row
                .try_get("", "position")
                .map_err(|_| ClaimError::Storage)?,
            phase: row.try_get("", "phase").map_err(|_| ClaimError::Storage)?,
            verdict: row
                .try_get("", "verdict")
                .map_err(|_| ClaimError::Storage)?,
            invalid: row
                .try_get("", "invalid")
                .map_err(|_| ClaimError::Storage)?,
            conflicted: row
                .try_get("", "conflicted")
                .map_err(|_| ClaimError::Storage)?,
            claimed: row
                .try_get("", "claimed")
                .map_err(|_| ClaimError::Storage)?,
        })
    })
    .collect()
}

async fn now_ms(db: &impl ConnectionTrait) -> std::result::Result<i64, ClaimError> {
    db.query_one_raw(statement(
        "SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint AS ms",
        [],
    ))
    .await
    .map_err(|_| ClaimError::Storage)?
    .ok_or(ClaimError::Storage)?
    .try_get("", "ms")
    .map_err(|_| ClaimError::Storage)
}

fn statement(text: &str, args: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, args)
}
