use std::{future::Future, pin::Pin, sync::Arc};

use sea_orm::{
    DatabaseConnection, DatabaseTransaction, IsolationLevel, TransactionTrait, prelude::Uuid,
};
use serde::Serialize;

use crate::{
    dtos::precision_speed_community::moderation::{
        Outcome, ReportConfirmation, ReportReason, ReportResult, Resolution,
    },
    dtos::precision_speed_community::{CreatedReply, Removal, Submission},
    platform::auth::Authenticated,
};

use super::{
    Community,
    moderation::{Maintainer, Report},
    policy::{Author, Error, Field, Result, ReviewFailure},
    posts::{
        Post, Reply, nickname,
        removal::{RemovalMode, Target},
        submission::Draft,
    },
    receipts::{Action, Operation, Receipt, Recorded, lock_key},
};

pub(crate) struct Mutation<T> {
    pub(crate) data: T,
    pub(crate) replayed: bool,
}

#[derive(Serialize)]
pub(crate) struct Revision {
    pub(crate) post_id: Uuid,
    pub(crate) expected: i64,
    pub(crate) retry_unchanged: bool,
}

pub(crate) struct Writes<'a> {
    pub(crate) db: &'a DatabaseConnection,
    pub(crate) community: &'a Community,
    pub(crate) session: Authenticated,
}

impl Writes<'_> {
    pub(crate) async fn submit(
        &self,
        action: Action,
        draft: Draft,
        revision: Option<Revision>,
    ) -> Result<Mutation<Submission>> {
        let author = self.author();
        let submitted = self.community.now()?;
        let receipt = action.receipt(author, Operation::Submit, submitted, &(&draft, &revision))?;
        let initial = self
            .transaction(Authorization::Write, |tx| {
                let receipt = &receipt;
                let draft = &draft;
                let revision = &revision;
                Box::pin(async move {
                    match submission_target(
                        &tx,
                        author,
                        receipt,
                        draft,
                        revision.as_ref(),
                        self.community.now()?,
                    )
                    .await?
                    {
                        SubmissionTarget::Replay(post) => Ok(Some(post)),
                        _ => Ok(None),
                    }
                })
            })
            .await?;
        if let Some(post) = initial {
            return submission_result(&post, true);
        }
        let review = {
            let _permit = self
                .community
                .reviews
                .try_acquire()
                .map_err(|_| Error::RateLimited(1))?;
            self.community
                .review
                .post(author, &draft.text.title, &draft.text.body)
                .await
        };
        let (post, replayed) = self
            .transaction(Authorization::Write, |tx| {
                let receipt = &receipt;
                let draft = &draft;
                let revision = &revision;
                let review = &review;
                Box::pin(async move {
                    let decided = self.community.now()?;
                    let row = match submission_target(
                        &tx,
                        author,
                        receipt,
                        draft,
                        revision.as_ref(),
                        decided,
                    )
                    .await?
                    {
                        SubmissionTarget::Replay(post) => return Ok((post, true)),
                        SubmissionTarget::Fresh => {
                            Post::submit_in(&tx, author, draft, submitted, decided, review.as_ref())
                                .await?
                        }
                        SubmissionTarget::Revise(post) => {
                            post.revise_in(&tx, draft, submitted, decided, review.as_ref())
                                .await?
                        }
                    };
                    receipt
                        .remember(&tx, decided, Recorded::Target(row.id))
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
                    let (parent, recorded) = reply_target(&tx, author, receipt, post_id).await?;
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
            self.community.review.reply(author, &body).await
        };

        self.transaction(Authorization::Write, |tx| {
            let receipt = &receipt;
            let review = &review;
            let body = &body;
            Box::pin(async move {
                let (parent, recorded) = reply_target(&tx, author, receipt, post_id).await?;
                if let Some(already) = reply_replay(&tx, author, &parent, recorded).await? {
                    return Ok(Ok(already));
                }
                let now = self.community.now()?;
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

    pub(crate) async fn remove_post(
        &self,
        action: Action,
        id: Uuid,
        revision: i64,
        unpublished_only: bool,
    ) -> Result<Removal> {
        let receipt = action.receipt(
            self.author(),
            Operation::RemovePost,
            self.community.now()?,
            &(id, revision, unpublished_only),
        )?;
        self.remove_author_target(receipt, Target::Post(id), revision, unpublished_only)
            .await
    }

    pub(crate) async fn remove_reply(&self, action: Action, id: Uuid) -> Result<Removal> {
        let receipt = action.receipt(
            self.author(),
            Operation::RemoveReply,
            self.community.now()?,
            &id,
        )?;
        self.remove_author_target(receipt, Target::Reply(id), 1, false)
            .await
    }

    async fn remove_author_target(
        &self,
        receipt: Receipt<'_>,
        target: Target,
        revision: i64,
        unpublished_only: bool,
    ) -> Result<Removal> {
        let author = self.author();
        self.transaction(Authorization::Write, |tx| {
            let receipt = &receipt;
            Box::pin(async move {
                let replay = receipt.lock(&tx).await?;
                let locked = target.lock_in(&tx, author.app).await?;
                locked.require_owner(author)?;
                if replay.is_none() {
                    let now = self.community.now()?;
                    locked
                        .remove_in(&tx, revision, RemovalMode::Author { unpublished_only }, now)
                        .await?;
                    Report::close_author_removal_in(&tx, author, target, revision, now).await?;
                    receipt
                        .remember(&tx, now, Recorded::Target(target.id()))
                        .await?;
                }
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
                        receipt.remember(&tx, now, record).await?;
                        (record, matches!(record, Recorded::ReportDuplicate(_)))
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

    pub(crate) async fn resolve_report(
        &self,
        action: Action,
        id: Uuid,
        expected: i64,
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
                let replay = receipt.lock(&tx).await?;
                let report = Report::find(&*tx, author.app, id, self.community.now()?).await?;
                let locked = report.target()?.lock_in(&tx, author.app).await?;
                let now = self.community.now()?;
                let report = Report::find(&*tx, author.app, id, now).await?;
                if report.closed() {
                    if replay.is_none() {
                        receipt
                            .remember(&tx, now, Recorded::ReportResolved(id))
                            .await?;
                    }
                    return report.resolution();
                }
                if replay.is_some() {
                    return Err(Error::Storage);
                }
                if locked.revision() != expected {
                    return Err(Error::Conflict);
                }
                locked
                    .remove_in(&tx, expected, RemovalMode::Maintainer, now)
                    .await?;
                let resolution = report
                    .finish_in(&tx, author, expected, Outcome::TakenDown, now)
                    .await?;
                receipt
                    .remember(&tx, now, Recorded::ReportResolved(id))
                    .await?;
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
                let scan = self.community.cursors.scan(
                    super::posts::PageScope::Reports(query.state),
                    author.into(),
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
                    .detail(&*tx, author.app)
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
                        .lock_for_write(&tx, author.app, author.user)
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

enum SubmissionTarget {
    Fresh,
    Revise(Post),
    Replay(Post),
}

async fn submission_target(
    tx: &DatabaseTransaction,
    author: Author,
    receipt: &Receipt<'_>,
    draft: &Draft,
    revision: Option<&Revision>,
    now: i64,
) -> Result<SubmissionTarget> {
    // 先锁动作，再锁草稿或父帖。送审前不保留任何一把锁；提交时重验同一状态。
    if let Some(Recorded::Target(id)) = receipt.lock(tx).await? {
        let row = Post::lock(tx, author.app, id).await?;
        row.require_owner(author)?;
        return Ok(SubmissionTarget::Replay(row));
    }
    if let Some(revision) = revision {
        let row = Post::lock(tx, author.app, revision.post_id).await?;
        row.require_owner(author)?;
        row.check_revision(draft, revision.expected, revision.retry_unchanged)?;
        return Ok(SubmissionTarget::Revise(row));
    }
    lock_key(tx, author, "draft", draft.id.as_bytes()).await?;
    let Some(row) = Post::for_draft(tx, author, &draft.id).await? else {
        return Ok(SubmissionTarget::Fresh);
    };
    let row = Post::lock(tx, author.app, row.id).await?;
    if row.deleted() || row.state == "takenDown" {
        return Err(Error::NotFound);
    }
    if !row.same_text(&draft.text) {
        return Err(Error::Conflict);
    }
    receipt.remember(tx, now, Recorded::Target(row.id)).await?;
    Ok(SubmissionTarget::Replay(row))
}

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
) -> Result<(Post, Option<Recorded>)> {
    let recorded = receipt.lock(tx).await?;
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
