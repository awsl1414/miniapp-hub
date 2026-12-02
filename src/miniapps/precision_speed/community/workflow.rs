pub(crate) mod topics;

#[path = "media/reservation.rs"]
pub(crate) mod reservation;

#[path = "media/grants.rs"]
pub(crate) mod grants;

/// 稳定引用标识的推导只在绑定与读图两侧共用一处，不各自拼装。
#[path = "media/reference.rs"]
pub(super) mod reference;

#[allow(dead_code, reason = "待审受理只随专属迁移在隔离装配验证")]
#[path = "media/admission.rs"]
pub(crate) mod admission;

#[allow(dead_code, reason = "原会话整组领取不注册生产装配")]
#[path = "media/claim.rs"]
pub(crate) mod claim;

#[path = "media/convergence.rs"]
pub(crate) mod convergence;

#[path = "media/driver.rs"]
pub(crate) mod driver;

#[allow(dead_code, reason = "最低 S1 事实只随收敛事务写入")]
#[path = "media/publication_fact.rs"]
pub(crate) mod publication_fact;

use std::{future::Future, pin::Pin, sync::Arc};

use sea_orm::{
    DatabaseConnection, DatabaseTransaction, IsolationLevel, TransactionTrait, prelude::Uuid,
};
use serde::Serialize;

use super::{
    Community,
    moderation::{Maintainer, Report},
    policy::{Author, Error, Field, MAX_SAFE_INTEGER, Result, ReviewFailure},
    posts::{
        Post, Reply,
        attachment::{self, Change, Write},
        nickname,
        removal::{PostCleanup, RemovalMode, Target},
        submission::{Draft, RevisionMode},
    },
    receipts::{Action, Operation, Receipt, Recorded, lock_key},
};
use crate::{
    dtos::precision_speed_community::moderation::{
        Outcome, ReportConfirmation, ReportReason, ReportResult, Resolution,
    },
    dtos::precision_speed_community::{CreatedReply, Removal, Submission},
    miniapps::precision_speed::results::production::Results,
    platform::auth::{Authenticated, EnabledApp},
};

pub(crate) struct Mutation<T> {
    pub(crate) data: T,
    pub(crate) replayed: bool,
}

#[derive(Serialize)]
pub(crate) struct Revision {
    pub(crate) post_id: Uuid,
    pub(crate) expected: i64,
    pub(crate) mode: RevisionMode,
}

#[derive(Serialize)]
pub(crate) enum SubmissionInput {
    #[cfg(test)]
    First(Draft),
    Revision(Revision),
}

fn no_post_cleanup<'a>(
    _: &'a DatabaseTransaction,
    _: &'a Post,
) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> {
    Box::pin(async { Ok(()) })
}

pub(crate) struct Writes<'a> {
    pub(crate) db: &'a DatabaseConnection,
    pub(crate) community: &'a Community,
    pub(crate) app: &'a EnabledApp,
    pub(crate) session: Authenticated,
    /// 附件事实只经成绩域的狭接口取，社区不读成绩表。
    ///
    /// `None` 表示本部署没有装配成绩域（没有 `results_deployment_env`）：纯文字与配图
    /// 提交照旧可用，带附件的提交如实报服务不可用，而不是静默丢掉字段。
    pub(crate) results: Option<Arc<Results>>,
}

impl Writes<'_> {
    /// 本版要写进版本行的附件动作；省略与清空不读会话，也不碰成绩域。
    async fn attachment(
        &self,
        tx: &DatabaseTransaction,
        author: Author,
        change: &Change,
    ) -> Result<Write> {
        attachment::resolve(tx, self.results.as_deref(), author, &self.session, change).await
    }
}

impl Writes<'_> {
    #[cfg(test)]
    pub(crate) async fn submit(
        &self,
        action: Action,
        input: SubmissionInput,
    ) -> Result<Mutation<Submission>> {
        let author = self.author();
        let submitted = self.community.now()?;
        // 首提保持既有摘要；重提以路径、前置修订、模式和规范化编辑字段为准。
        let receipt = match &input {
            SubmissionInput::First(draft) => action.receipt(
                author,
                Operation::Submit,
                submitted,
                &(draft, Option::<()>::None),
            )?,
            SubmissionInput::Revision(_) => {
                action.receipt(author, Operation::Submit, submitted, &input)?
            }
        };
        let initial = self
            .transaction(Authorization::Write, |tx| {
                let receipt = &receipt;
                let input = &input;
                Box::pin(async move {
                    let target =
                        submission_target(&tx, author, receipt, input, self.community).await?;
                    receipt.validate_window(self.community.now()?)?;
                    Ok(target)
                })
            })
            .await?;
        let draft = match initial {
            SubmissionTarget::Replay(post) => return submission_result(&post, true),
            SubmissionTarget::Fresh(draft) | SubmissionTarget::Revise(_, draft) => draft,
        };
        let review = {
            let _permit = self
                .community
                .reviews
                .try_acquire()
                .map_err(|_| Error::RateLimited(1))?;
            self.community
                .review
                .post(
                    self.db,
                    self.app,
                    &self.session,
                    &draft.text.title,
                    &draft.text.body,
                )
                .await
        };
        let (post, replayed) = self
            .transaction(Authorization::Write, |tx| {
                let receipt = &receipt;
                let draft = &draft;
                let input = &input;
                let review = &review;
                Box::pin(async move {
                    let target =
                        submission_target(&tx, author, receipt, input, self.community).await?;
                    let decided = self.community.now()?;
                    receipt.validate_window(decided)?;
                    let row = match target {
                        SubmissionTarget::Replay(post) => return Ok((post, true)),
                        SubmissionTarget::Fresh(current) if &current == draft => {
                            Post::submit_in(&tx, author, draft, submitted, decided, review.as_ref())
                                .await?
                        }
                        SubmissionTarget::Revise(post, current) if &current == draft => {
                            post.revise_in(&tx, draft, submitted, decided, review.as_ref())
                                .await?
                        }
                        _ => return Err(Error::Conflict),
                    };
                    receipt
                        .remember(
                            &tx,
                            decided,
                            Recorded::SubmissionVersion {
                                post_id: row.id,
                                revision: row.revision,
                            },
                        )
                        .await?;
                    Ok((row, false))
                })
            })
            .await?;
        submission_result(&post, replayed)
    }

    pub(crate) async fn reply(
        &self,
        action: Action,
        post_id: Uuid,
        body: String,
    ) -> Result<Mutation<CreatedReply>> {
        let author = self.author();
        let receipt = action.receipt(
            author,
            Operation::Reply,
            self.community.now()?,
            &(post_id, &body),
        )?;
        if let Some(already) = self
            .transaction(Authorization::Write, |tx| {
                let receipt = &receipt;
                Box::pin(async move {
                    let (parent, recorded) =
                        reply_target(&tx, author, receipt, post_id, self.community).await?;
                    receipt.validate_window(self.community.now()?)?;
                    reply_replay(&tx, author, &parent, recorded).await
                })
            })
            .await?
        {
            return Ok(already);
        }
        let review = {
            let _permit = self
                .community
                .reviews
                .try_acquire()
                .map_err(|_| Error::RateLimited(1))?;
            self.community
                .review
                .reply(self.db, self.app, &self.session, &body)
                .await
        };

        self.transaction(Authorization::Write, |tx| {
            let receipt = &receipt;
            let review = &review;
            let body = &body;
            Box::pin(async move {
                let (parent, recorded) =
                    reply_target(&tx, author, receipt, post_id, self.community).await?;
                let now = self.community.now()?;
                receipt.validate_window(now)?;
                if let Some(already) = reply_replay(&tx, author, &parent, recorded).await? {
                    return Ok(Ok(already));
                }
                if let Some(failure) = review.as_ref() {
                    let record = match failure {
                        ReviewFailure::Rejected(_) => Recorded::ReplyRejected,
                        ReviewFailure::Unavailable(_) => Recorded::ReplyUnavailable,
                    };
                    receipt.remember(&tx, now, record).await?;
                    return Ok(Err(Error::Review(failure.clone())));
                }
                let (row, name, reply_count) =
                    Reply::create_in(&tx, parent, author, body, now).await?;
                let id = row.id;
                let reply = row.project(author.into(), name)?;
                receipt.remember(&tx, now, Recorded::Target(id)).await?;
                Ok(Ok(Mutation {
                    data: CreatedReply { reply, reply_count },
                    replayed: false,
                }))
            })
        })
        .await?
    }

    async fn remove_post_with(
        &self,
        action: Action,
        id: Uuid,
        revision: i64,
        unpublished_only: bool,
        cleanup: PostCleanup,
    ) -> Result<Removal> {
        let receipt = action.receipt(
            self.author(),
            Operation::RemovePost,
            self.community.now()?,
            &(id, revision, unpublished_only),
        )?;
        self.remove_author_target(
            receipt,
            Target::Post(id),
            revision,
            unpublished_only,
            cleanup,
        )
        .await
    }

    pub(crate) async fn remove_reply(&self, action: Action, id: Uuid) -> Result<Removal> {
        let receipt = action.receipt(
            self.author(),
            Operation::RemoveReply,
            self.community.now()?,
            &id,
        )?;
        self.remove_author_target(receipt, Target::Reply(id), 1, false, no_post_cleanup)
            .await
    }

    async fn remove_author_target(
        &self,
        receipt: Receipt<'_>,
        target: Target,
        revision: i64,
        unpublished_only: bool,
        cleanup: PostCleanup,
    ) -> Result<Removal> {
        let author = self.author();
        self.transaction(Authorization::Write, |tx| {
            let receipt = &receipt;
            Box::pin(async move {
                let replay = receipt.lock_reviewed(&tx, || self.community.now()).await?;
                let locked = target.lock_in(&tx, author.app).await?;
                locked.require_owner(author)?;
                if let Some(record) = replay {
                    if !matches!(record, Recorded::Target(id) if id == target.id()) {
                        return Err(Error::Storage);
                    }
                } else {
                    let now = self.community.now()?;
                    locked
                        .remove_in(
                            &tx,
                            revision,
                            RemovalMode::Author { unpublished_only },
                            now,
                            cleanup,
                        )
                        .await?;
                    Report::close_author_removal_in(&tx, author, target, revision, now).await?;
                    receipt
                        .remember(&tx, now, Recorded::Target(target.id()))
                        .await?;
                }
                receipt.validate_window(self.community.now()?)?;
                Ok(Removal { removed: true })
            })
        })
        .await
    }

    pub(crate) async fn report(
        &self,
        action: Action,
        target: Target,
        reason: ReportReason,
    ) -> Result<Mutation<ReportConfirmation>> {
        let author = self.author();
        let receipt = action.receipt(
            author,
            Operation::Report,
            self.community.now()?,
            &(target, reason),
        )?;
        self.transaction(Authorization::Write, |tx| {
            let receipt = &receipt;
            Box::pin(async move {
                let (record, replayed) = match receipt.lock(&tx).await? {
                    Some(record) => (record, true),
                    None => {
                        let locked = target.lock_in(&tx, author.app).await?;
                        let now = self.community.now()?;
                        let record = match Report::duplicate_in(&tx, author, target).await? {
                            Some(id) => Recorded::ReportDuplicate(id),
                            None => Recorded::ReportSubmitted(
                                Report::create_in(&tx, author, target, &locked, reason, now)
                                    .await?,
                            ),
                        };
                        receipt.remember(&tx, now, record.clone()).await?;
                        let duplicate = matches!(record, Recorded::ReportDuplicate(_));
                        (record, duplicate)
                    }
                };
                let (result, id) = match record {
                    Recorded::ReportSubmitted(id) => (ReportResult::Submitted, id),
                    Recorded::ReportDuplicate(id) => (ReportResult::Duplicate, id),
                    _ => return Err(Error::Storage),
                };
                Ok(Mutation {
                    data: ReportConfirmation {
                        result,
                        report_id: id.to_string(),
                    },
                    replayed,
                })
            })
        })
        .await
    }

    async fn resolve_report_with(
        &self,
        action: Action,
        id: Uuid,
        expected: i64,
        cleanup: PostCleanup,
    ) -> Result<Resolution> {
        let author = self.author();
        let receipt = action.receipt(
            author,
            Operation::ResolveReport,
            self.community.now()?,
            &(id, expected),
        )?;
        self.transaction(Authorization::Write, |tx| {
            let receipt = &receipt;
            Box::pin(async move {
                Maintainer::require_in(&tx, author).await?;
                let replay = receipt.lock_reviewed(&tx, || self.community.now()).await?;
                let report = Report::find(&*tx, author.app, id, self.community.now()?).await?;
                let locked = report.target()?.lock_in(&tx, author.app).await?;
                let now = self.community.now()?;
                receipt.validate_window(now)?;
                let report = Report::find(&*tx, author.app, id, now).await?;
                if let Some(record) = replay {
                    if !matches!(record, Recorded::ReportResolved(report_id) if report_id == id) {
                        return Err(Error::Storage);
                    }
                    return report.resolution();
                }
                if report.closed() {
                    receipt
                        .remember(&tx, now, Recorded::ReportResolved(id))
                        .await?;
                    return report.resolution();
                }
                if locked.revision() != expected {
                    return Err(Error::Conflict);
                }
                locked
                    .remove_in(&tx, expected, RemovalMode::Maintainer, now, cleanup)
                    .await?;
                let resolution = report
                    .finish_in(&tx, author, expected, Outcome::TakenDown, now)
                    .await?;
                receipt
                    .remember(&tx, now, Recorded::ReportResolved(id))
                    .await?;
                receipt.validate_window(self.community.now()?)?;
                Ok(resolution)
            })
        })
        .await
    }

    pub(crate) async fn reports(
        &self,
        query: crate::dtos::precision_speed_community::moderation::ReportQuery,
    ) -> Result<
        crate::dtos::precision_speed_community::Page<
            crate::dtos::precision_speed_community::moderation::ReportItem,
        >,
    > {
        let author = self.author();
        self.transaction(Authorization::Read, |tx| {
            let query = &query;
            Box::pin(async move {
                Maintainer::require_in(&tx, author).await?;
                let now = self.community.now()?;
                let scan = super::posts::PageScope::Reports(query.state).scan(
                    now,
                    query.limit()?,
                    query.cursor.as_deref(),
                )?;
                Report::page(&*tx, author.app, scan, query.state, now).await
            })
        })
        .await
    }

    pub(crate) async fn report_detail(
        &self,
        id: Uuid,
    ) -> Result<crate::dtos::precision_speed_community::moderation::ReportDetail> {
        let author = self.author();
        self.transaction(Authorization::Read, |tx| {
            Box::pin(async move {
                Maintainer::require_in(&tx, author).await?;
                Report::find(&*tx, author.app, id, self.community.now()?)
                    .await?
                    .detail(&*tx)
                    .await
            })
        })
        .await
    }

    fn author(&self) -> Author {
        Author {
            app: self.session.app_id(),
            user: self.session.user_id(),
        }
    }

    async fn transaction<'work, T>(
        &self,
        authorization: Authorization,
        work: impl Fn(
            Arc<DatabaseTransaction>,
        ) -> Pin<Box<dyn Future<Output = Result<T>> + Send + 'work>>
        + Send
        + Sync,
    ) -> Result<T> {
        for _ in 0..3 {
            let tx = self
                .db
                .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
                .await?;
            let author = self.author();
            let authorized = match authorization {
                Authorization::Write => {
                    self.session
                        .lock_for_write(&tx, self.app.id(), author.user)
                        .await
                }
                Authorization::Read => self.session.revalidate(&tx).await,
            };
            authorized.map_err(|err| match err {
                crate::platform::auth::AuthError::Unauthorized => Error::Unauthorized,
                _ => Error::Storage,
            })?;
            let tx = Arc::new(tx);
            let result = work(tx.clone()).await;
            let tx = Arc::try_unwrap(tx).map_err(|_| Error::Storage)?;
            match result {
                Ok(value) => match tx.commit().await.map_err(Error::from) {
                    Ok(()) => return Ok(value),
                    Err(Error::RetryTransaction) => (),
                    Err(error) => return Err(error),
                },
                Err(error) => {
                    tx.rollback().await?;
                    if error != Error::RetryTransaction {
                        return Err(error);
                    }
                }
            }
        }
        Err(Error::Storage)
    }
}

enum Authorization {
    Read,
    Write,
}

#[cfg(test)]
enum SubmissionTarget {
    Fresh(Draft),
    Revise(Post, Draft),
    Replay(Post),
}

#[cfg(test)]
async fn submission_target(
    tx: &DatabaseTransaction,
    author: Author,
    receipt: &Receipt<'_>,
    input: &SubmissionInput,
    community: &Community,
) -> Result<SubmissionTarget> {
    // 先锁动作，再锁草稿或父帖。送审前不保留任何一把锁；提交时重验同一状态。
    if let Some(recorded) = receipt.lock_reviewed(tx, || community.now()).await? {
        return replay_submission(tx, author, input, recorded)
            .await
            .map(SubmissionTarget::Replay);
    }
    let draft = match input {
        SubmissionInput::Revision(revision) => {
            let row = Post::lock(tx, author.app, revision.post_id).await?;
            row.require_owner(author)?;
            let draft = row.prepare_revision(revision.expected, &revision.mode)?;
            return Ok(SubmissionTarget::Revise(row, draft));
        }
        SubmissionInput::First(draft) => draft,
    };
    require_unused_draft(tx, author, draft).await?;
    Ok(SubmissionTarget::Fresh(draft.clone()))
}

async fn require_unused_draft(
    tx: &DatabaseTransaction,
    author: Author,
    draft: &Draft,
) -> Result<()> {
    lock_key(tx, author, "draft", draft.id.as_bytes()).await?;
    let Some(row) = Post::for_draft(tx, author, &draft.id).await? else {
        return Ok(());
    };
    let row = Post::lock(tx, author.app, row.id).await?;
    if row.deleted() || row.state == "takenDown" {
        return Err(Error::NotFound);
    }
    Err(Error::Conflict)
}

enum SubmissionBinding<'a> {
    Draft(&'a str),
    Revision(Uuid, i64),
}

#[cfg(test)]
async fn replay_submission(
    tx: &DatabaseTransaction,
    author: Author,
    input: &SubmissionInput,
    recorded: Recorded,
) -> Result<Post> {
    let binding = match input {
        SubmissionInput::First(draft) => SubmissionBinding::Draft(&draft.id),
        SubmissionInput::Revision(revision) => {
            SubmissionBinding::Revision(revision.post_id, revision.expected)
        }
    };
    replay_bound_submission(tx, author, binding, recorded, false).await
}

async fn replay_bound_submission(
    tx: &DatabaseTransaction,
    author: Author,
    binding: SubmissionBinding<'_>,
    recorded: Recorded,
    allow_media_pending: bool,
) -> Result<Post> {
    let (post_id, version) = match recorded {
        Recorded::Target(id) => (id, None),
        Recorded::MediaSubmissionVersion { post_id, revision }
            if allow_media_pending && (1..=MAX_SAFE_INTEGER).contains(&revision) =>
        {
            (post_id, Some(revision))
        }
        Recorded::SubmissionVersion { post_id, revision }
            if (1..=MAX_SAFE_INTEGER).contains(&revision) =>
        {
            (post_id, Some(revision))
        }
        _ => return Err(Error::Storage),
    };
    let row = Post::lock(tx, author.app, post_id).await?;
    row.require_owner(author)?;
    if row.deleted() || row.state == "takenDown" {
        return Err(Error::NotFound);
    }
    match binding {
        SubmissionBinding::Draft(draft_id)
            if row.draft_id != draft_id || version.is_some_and(|v| v != 1) =>
        {
            return Err(Error::Storage);
        }
        SubmissionBinding::Revision(post_id, expected)
            if post_id != row.id || version.is_some_and(|v| expected.checked_add(1) != Some(v)) =>
        {
            return Err(Error::Storage);
        }
        _ => (),
    }
    if !allow_media_pending || row.state != "media_pending_v1" {
        row.confirmation()?;
    }
    match version {
        None => Err(Error::ActionUnattributed),
        Some(version) if version == row.revision => Ok(row),
        Some(version) if version < row.revision => Err(Error::SubmissionSuperseded),
        Some(_) => Err(Error::Storage),
    }
}

#[cfg(test)]
fn submission_result(post: &Post, replayed: bool) -> Result<Mutation<Submission>> {
    let data = post.confirmation()?;
    if matches!(
        data.state,
        crate::dtos::precision_speed_community::PostState::TakenDown
    ) {
        return Err(Error::NotFound);
    }
    if let Some(failure) = post.failure()? {
        return Err(Error::Review(failure));
    }
    Ok(Mutation { data, replayed })
}

async fn reply_target(
    tx: &DatabaseTransaction,
    author: Author,
    receipt: &Receipt<'_>,
    post_id: Uuid,
    community: &Community,
) -> Result<(Post, Option<Recorded>)> {
    let recorded = receipt.lock_reviewed(tx, || community.now()).await?;
    let parent = Post::lock(tx, author.app, post_id).await?;
    parent.require_public()?;
    Ok((parent, recorded))
}

async fn reply_replay(
    tx: &DatabaseTransaction,
    author: Author,
    parent: &Post,
    recorded: Option<Recorded>,
) -> Result<Option<Mutation<CreatedReply>>> {
    match recorded {
        None | Some(Recorded::ReplyUnavailable) => Ok(None),
        Some(Recorded::ReplyRejected) => {
            Err(Error::Review(ReviewFailure::Rejected(vec![Field::Body])))
        }
        Some(Recorded::Target(id)) => {
            let row = Reply::find(tx, author.app, id).await?;
            row.require_owner(author)?;
            if row.post_id != parent.id || row.public_time().is_none() {
                return Err(Error::NotFound);
            }
            let name = nickname(tx, author).await?.ok_or(Error::Storage)?;
            Ok(Some(Mutation {
                data: CreatedReply {
                    reply: row.project(author.into(), name)?,
                    reply_count: parent.reply_count,
                },
                replayed: true,
            }))
        }
        Some(_) => Err(Error::Storage),
    }
}
