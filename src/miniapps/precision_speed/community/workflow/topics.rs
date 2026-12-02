use super::{
    admission::{Accepted, Images},
    *,
};
use crate::miniapps::precision_speed::community::{
    moderation::text::{PostLocation, PostReviewFailure},
    posts::submission::{PostText, VersionReview, next_revision},
    topics::{
        SelectionInput,
        storage::{self, PostVersion, PreparedSelections, RequestedChoice},
        validate_selections,
    },
};

#[derive(Debug)]
pub(crate) enum TopicError {
    Domain(Error),
    Selection(usize),
    Review(PostReviewFailure),
}

impl From<Error> for TopicError {
    fn from(error: Error) -> Self {
        Self::Domain(error)
    }
}

type TopicResult<T> = std::result::Result<T, TopicError>;

pub(crate) enum TopicSubmission<'a> {
    FirstOmitted(Draft),
    First(Draft, &'a [SelectionInput<'a>]),
    Retry {
        post_id: Uuid,
        expected: i64,
    },
    Revise {
        post_id: Uuid,
        expected: i64,
        text: Option<super::super::posts::submission::TextPatch>,
        topics: Option<&'a [SelectionInput<'a>]>,
    },
}

fn domain(error: storage::Error) -> Error {
    match error {
        storage::Error::Db(error) => error.into(),
        _ => Error::Storage,
    }
}

fn cleanup_topics<'a>(
    tx: &'a DatabaseTransaction,
    post: &'a Post,
) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> {
    Box::pin(async move {
        let app =
            crate::platform::applications::AppId::new(post.app_id).map_err(|_| Error::Storage)?;
        // 待审整组由媒体生命周期撤权：撤精确 M1 尝试、按稳定引用释放 F1、解链接并清快照。
        // 普通文字的清理只在没有配图候选的版本上执行，不越过这条边界。
        if post.state == "media_pending_v1" {
            return super::convergence::retire_in(
                tx,
                Author {
                    app,
                    user: post.user_id,
                },
                post,
            )
            .await;
        }
        let version = PostVersion {
            app,
            post_id: post.id,
            revision: post.revision,
        };
        storage::unlink_in(tx, version).await.map_err(domain)?;
        storage::clear_snapshot_in(tx, version)
            .await
            .map_err(domain)
    })
}

fn review_result(post: Post, replayed: bool) -> TopicResult<Mutation<Submission>> {
    let data = post.confirmation()?;
    if let Some(failure) = post.post_review()? {
        return Err(TopicError::Review(failure));
    }
    Ok(Mutation { data, replayed })
}

fn topic_outcome(post: Post, replayed: bool, media: bool) -> TopicResult<Accepted> {
    if media && post.state == "media_pending_v1" {
        return Ok(Accepted::Pending(Mutation {
            data: post.confirmation()?,
            replayed,
        }));
    }
    review_result(post, replayed).map(Accepted::Text)
}

fn stored_review(failure: Option<&PostReviewFailure>) -> Result<VersionReview> {
    let (state, fields) = match failure {
        None => ("published", &[][..]),
        Some(PostReviewFailure::Rejected(fields)) => ("rejected", fields.as_slice()),
        Some(PostReviewFailure::Unavailable(fields)) => ("reviewUnavailable", fields.as_slice()),
    };
    Ok(VersionReview {
        state,
        fields: serde_json::to_value(fields).map_err(|_| Error::Storage)?,
    })
}

#[derive(PartialEq, Eq)]
struct RevisionSource {
    before: Draft,
    fields: Vec<PostLocation>,
    rejected: bool,
    prior: Option<PreparedSelections>,
}

async fn revision_source(
    tx: &DatabaseTransaction,
    author: Author,
    post: &Post,
    expected: i64,
) -> Result<RevisionSource> {
    post.require_owner(author)?;
    if post.deleted() || post.state == "takenDown" {
        return Err(Error::NotFound);
    }
    if post.revision != expected {
        return Err(Error::Conflict);
    }
    let (rejected, fields) = match post.post_review()?.ok_or(Error::Conflict)? {
        PostReviewFailure::Rejected(fields) => (true, fields),
        PostReviewFailure::Unavailable(fields) => (false, fields),
    };
    let prior = match storage::load_unapproved_snapshot(
        tx,
        PostVersion {
            app: author.app,
            post_id: post.id,
            revision: expected,
        },
    )
    .await
    {
        Ok(prior) => Some(prior),
        Err(storage::Error::MissingSnapshot)
            if !fields
                .iter()
                .any(|field| matches!(field, PostLocation::Topic(_))) =>
        {
            None
        }
        Err(error) => return Err(domain(error)),
    };
    if fields.iter().any(|field| matches!(field, PostLocation::Topic(index) if !prior.as_ref().is_some_and(|prior| prior.new_names_for_review().any(|(position, _)| position == *index)))) {
        return Err(Error::Storage);
    }
    Ok(RevisionSource {
        before: Draft {
            id: post.draft_id.clone(),
            text: PostText {
                category: post.category()?,
                title: post.title.clone(),
                body: post.body.clone(),
            },
        },
        rejected,
        fields,
        prior,
    })
}

enum Target {
    Replay(Post),
    Fresh,
    Revise(Post, RevisionSource),
}

async fn target(
    tx: &DatabaseTransaction,
    author: Author,
    receipt: &Receipt<'_>,
    legacy: Option<&Receipt<'_>>,
    input: &TopicSubmission<'_>,
    community: &Community,
    images: Option<Images<'_>>,
) -> Result<Target> {
    let recorded = receipt
        .lock_submission(tx, || community.now(), legacy)
        .await?;
    if let Some((recorded, legacy)) = recorded {
        let binding = match input {
            TopicSubmission::First(draft, _) | TopicSubmission::FirstOmitted(draft) => {
                SubmissionBinding::Draft(&draft.id)
            }
            TopicSubmission::Retry { post_id, expected }
            | TopicSubmission::Revise {
                post_id, expected, ..
            } => SubmissionBinding::Revision(*post_id, *expected),
        };
        if matches!(recorded, Recorded::MediaSubmissionVersion { .. }) != images.is_some() {
            return Err(Error::Storage);
        }
        let row = replay_bound_submission(tx, author, binding, recorded, images.is_some()).await?;
        if let Some(images) = images {
            images.check_replay(tx, &row).await?;
        }
        // 旧回执只确认已记录的动作，不推断话题选择或补写快照。
        if legacy {
            return Ok(Target::Replay(row));
        }
        if images.is_some() && row.state == "media_pending_v1" {
            storage::load_current_approved_snapshot(
                tx,
                PostVersion {
                    app: author.app,
                    post_id: row.id,
                    revision: row.revision,
                },
            )
            .await
            .map_err(domain)?;
        } else if row.public_time().is_some() {
            storage::load_approved_snapshot(
                tx,
                PostVersion {
                    app: author.app,
                    post_id: row.id,
                    revision: row.revision,
                },
            )
            .await
            .map_err(domain)?;
        } else if revision_source(tx, author, &row, row.revision)
            .await?
            .prior
            .is_none()
        {
            return Err(Error::Storage);
        }
        return Ok(Target::Replay(row));
    }
    match input {
        TopicSubmission::First(draft, _) | TopicSubmission::FirstOmitted(draft) => {
            require_unused_draft(tx, author, draft).await?;
            Ok(Target::Fresh)
        }
        TopicSubmission::Retry { post_id, expected }
        | TopicSubmission::Revise {
            post_id, expected, ..
        } => {
            if images.is_some() {
                let located = Post::find(tx, author.app, *post_id).await?;
                located.require_owner(author)?;
                lock_key(tx, author, "draft", located.draft_id.as_bytes()).await?;
            }
            let row = Post::lock(tx, author.app, *post_id).await?;
            let source = revision_source(tx, author, &row, *expected).await?;
            Ok(Target::Revise(row, source))
        }
    }
}

fn prepare_draft(
    input: &TopicSubmission<'_>,
    before: Option<&RevisionSource>,
    explicit: bool,
    prepared: &PreparedSelections,
) -> TopicResult<Draft> {
    let draft = match (input, before) {
        (TopicSubmission::First(draft, _) | TopicSubmission::FirstOmitted(draft), None) => {
            draft.clone()
        }
        // 配图驳回不能用文字修补：重提或修订只要带上新的有序清单就重新送审，
        // 「是否改对」由图片审核重新判定，不在文字层代替。
        (TopicSubmission::Retry { .. }, Some(source))
            if !source.rejected
                || source
                    .fields
                    .iter()
                    .all(|field| matches!(field, PostLocation::Image(_))) =>
        {
            source.before.clone()
        }
        (TopicSubmission::Revise { text, .. }, Some(source)) => {
            let mut draft = source.before.clone();
            if let Some(text) = text {
                draft.text.category = text.category.unwrap_or(draft.text.category);
                if let Some(title) = &text.title {
                    draft.text.title.clone_from(title);
                }
                if let Some(body) = &text.body {
                    draft.text.body.clone_from(body);
                }
            }
            if !source.rejected && draft == source.before && !explicit {
                return Err(Error::Conflict.into());
            }
            if source.rejected {
                for field in &source.fields {
                    let fixed = match field {
                        PostLocation::Title => draft.text.title != source.before.text.title,
                        PostLocation::Body => draft.text.body != source.before.text.body,
                        PostLocation::Topic(index) => source
                            .prior
                            .as_ref()
                            .ok_or(Error::Storage)?
                            .fixes_rejected_name(*index, prepared)
                            .map_err(domain)?,
                        PostLocation::Image(_) => true,
                    };
                    if !fixed {
                        return Err(Error::Conflict.into());
                    }
                }
            } else if source.prior.is_none()
                && !source.fields.iter().any(|field| match field {
                    PostLocation::Title => draft.text.title != source.before.text.title,
                    PostLocation::Body => draft.text.body != source.before.text.body,
                    PostLocation::Topic(_) | PostLocation::Image(_) => false,
                })
            {
                return Err(Error::Conflict.into());
            }
            draft
        }
        _ => return Err(Error::Conflict.into()),
    };
    Ok(draft)
}

impl Writes<'_> {
    /// 纯文字提交的测试入口：与带图受理走同一条 `submit_with_images`，只是不带媒体。
    #[cfg(test)]
    pub(crate) async fn submit_topics(
        &self,
        action: Action,
        input: TopicSubmission<'_>,
    ) -> TopicResult<Mutation<Submission>> {
        match self
            .submit_with_images(action, input, None, &Change::Clear)
            .await?
        {
            Accepted::Text(result) => Ok(result),
            Accepted::Pending(_) => Err(Error::Storage.into()),
        }
    }

    pub(crate) async fn submit_with_images(
        &self,
        action: Action,
        input: TopicSubmission<'_>,
        images: Option<Images<'_>>,
        attachment: &Change,
    ) -> TopicResult<Accepted> {
        if let Some(images) = images {
            images.validate()?;
            if images.ids.is_empty() && !matches!(input, TopicSubmission::Revise { .. }) {
                return Err(Error::Conflict.into());
            }
        }
        let author = self.author();
        let submitted = self.community.now()?;
        let generic =
            |error: super::super::topics::SelectionError| TopicError::Selection(error.index);
        let explicit = match &input {
            TopicSubmission::FirstOmitted(_) => Some(Vec::new()),
            TopicSubmission::First(_, topics) => {
                Some(validate_selections(topics).map_err(generic)?)
            }
            TopicSubmission::Revise { topics, .. } => topics
                .map(validate_selections)
                .transpose()
                .map_err(generic)?,
            TopicSubmission::Retry { .. } => None,
        };
        let intent = match &input {
            TopicSubmission::FirstOmitted(_) => None,
            _ => explicit
                .as_ref()
                .map(|items| items.iter().map(RequestedChoice::from).collect::<Vec<_>>()),
        };
        // 附件引用也进动作指纹：换一条成绩重发同一个幂等键不是同一次动作。
        let attachment_key = attachment.fingerprint();
        let receipt = if let (
            Some(images),
            TopicSubmission::First(draft, _) | TopicSubmission::FirstOmitted(draft),
        ) = (images, &input)
        {
            action.receipt(
                author,
                Operation::Submit,
                submitted,
                &(
                    "mediaV1",
                    "first",
                    draft,
                    &intent,
                    images.ids,
                    &attachment_key,
                ),
            )
        } else if let Some(images) = images {
            match &input {
                TopicSubmission::Retry { post_id, expected } => action.receipt(
                    author,
                    Operation::Submit,
                    submitted,
                    &(
                        "mediaV1",
                        "retryUnchanged",
                        post_id,
                        expected,
                        images.ids,
                        &attachment_key,
                    ),
                ),
                TopicSubmission::Revise {
                    post_id,
                    expected,
                    text,
                    ..
                } => action.receipt(
                    author,
                    Operation::Submit,
                    submitted,
                    &(
                        "mediaV1",
                        "revise",
                        post_id,
                        expected,
                        text,
                        &intent,
                        images.ids,
                        &attachment_key,
                    ),
                ),
                _ => return Err(Error::Conflict.into()),
            }
        } else {
            match &input {
                TopicSubmission::First(draft, _) | TopicSubmission::FirstOmitted(draft) => action
                    .receipt(
                        author,
                        Operation::Submit,
                        submitted,
                        &("topicsV1", "first", draft, &intent, &attachment_key),
                    ),
                TopicSubmission::Retry { post_id, expected } => action.receipt(
                    author,
                    Operation::Submit,
                    submitted,
                    &(
                        "topicsV1",
                        "retryUnchanged",
                        post_id,
                        expected,
                        &attachment_key,
                    ),
                ),
                TopicSubmission::Revise {
                    post_id,
                    expected,
                    text,
                    ..
                } => action.receipt(
                    author,
                    Operation::Submit,
                    submitted,
                    &(
                        "topicsV1",
                        "revise",
                        post_id,
                        expected,
                        text,
                        &intent,
                        &attachment_key,
                    ),
                ),
            }
        }?;
        let legacy = if images.is_some() {
            None
        } else {
            match &input {
                TopicSubmission::FirstOmitted(draft) => Some(action.receipt(
                    author,
                    Operation::Submit,
                    submitted,
                    &(draft, Option::<()>::None),
                )?),
                TopicSubmission::Retry { post_id, expected } => Some(action.receipt(
                    author,
                    Operation::Submit,
                    submitted,
                    &SubmissionInput::Revision(Revision {
                        post_id: *post_id,
                        expected: *expected,
                        mode: RevisionMode::RetryUnchanged,
                    }),
                )?),
                TopicSubmission::Revise {
                    post_id,
                    expected,
                    text: Some(text),
                    topics: None,
                } => Some(action.receipt(
                    author,
                    Operation::Submit,
                    submitted,
                    &SubmissionInput::Revision(Revision {
                        post_id: *post_id,
                        expected: *expected,
                        mode: RevisionMode::Revise(text.clone()),
                    }),
                )?),
                _ => None,
            }
        };
        let initial = self
            .transaction(Authorization::Write, |tx| {
                let (receipt, input, legacy) = (&receipt, &input, legacy.as_ref());
                Box::pin(async move {
                    let found =
                        target(&tx, author, receipt, legacy, input, self.community, images).await?;
                    // 附件在审核前就校验一次：附件不合格不应该先花掉一次审核。
                    // 与写入那次各自复核，因此两处之间成绩变了仍会被拦下。
                    if let Target::Fresh | Target::Revise(..) = &found {
                        self.attachment(&tx, author, attachment).await?;
                    }
                    receipt.validate_window(self.community.now()?)?;
                    Ok(found)
                })
            })
            .await?;
        let (version, before) = match initial {
            Target::Replay(row) => return topic_outcome(row, true, images.is_some()),
            Target::Fresh => (
                PostVersion {
                    app: author.app,
                    post_id: Uuid::new_v4(),
                    revision: 1,
                },
                None,
            ),
            Target::Revise(row, before) => (
                PostVersion {
                    app: author.app,
                    post_id: row.id,
                    revision: next_revision(row.revision)?,
                },
                Some(before),
            ),
        };
        let prepared = match explicit {
            Some(ref choices) => storage::prepare_selections(self.db, version, choices)
                .await
                .map_err(|error| match error {
                    storage::Error::UnknownTopic(index) => TopicError::Selection(index),
                    error => domain(error).into(),
                })?,
            None => before
                .as_ref()
                .and_then(|source| source.prior.as_ref())
                .ok_or(Error::Conflict)?
                .for_revision(version)
                .map_err(domain)?,
        };
        let draft = prepare_draft(
            &input,
            before.as_ref(),
            explicit.is_some() || images.is_some() || attachment.requested(),
            &prepared,
        )?;
        let review = {
            let _permit = self
                .community
                .reviews
                .try_acquire()
                .map_err(|_| Error::RateLimited(1))?;
            self.community
                .review
                .post_with_topics(
                    self.db,
                    self.app,
                    &self.session,
                    &draft.text.title,
                    &draft.text.body,
                    prepared.new_names_for_review(),
                )
                .await?
        };
        let (row, replayed) = self
            .transaction(Authorization::Write, |tx| {
                let (receipt, input, before, draft, review, prepared, legacy) = (
                    &receipt,
                    &input,
                    &before,
                    &draft,
                    &review,
                    &prepared,
                    legacy.as_ref(),
                );
                Box::pin(async move {
                    let current =
                        target(&tx, author, receipt, legacy, input, self.community, images).await?;
                    let has_images = images.is_some_and(|images| !images.ids.is_empty());
                    let approved_media = has_images && review.is_none();
                    let version_review = if approved_media {
                        VersionReview {
                            state: "media_pending_v1",
                            fields: serde_json::json!([]),
                        }
                    } else {
                        stored_review(review.as_ref())?
                    };
                    let mut reused = Vec::new();
                    let decided = self.community.now()?;
                    receipt.validate_window(decided)?;
                    let row = match current {
                        Target::Replay(row) => return Ok((row, true)),
                        Target::Fresh if before.is_none() => {
                            let attachment = self.attachment(&tx, author, attachment).await?;
                            Post::insert_version_in(
                                &tx,
                                author,
                                draft,
                                version.post_id,
                                (submitted, decided),
                                version_review,
                                attachment,
                            )
                            .await?
                        }
                        Target::Revise(row, source) if before.as_ref() == Some(&source) => {
                            if let Some(images) = images {
                                reused = admission::source_images(&tx, &row).await?;
                                if matches!(input, TopicSubmission::Retry { .. })
                                    && reused != images.ids
                                {
                                    return Err(Error::Conflict);
                                }
                                if matches!(input, TopicSubmission::Revise { topics: None, .. })
                                    && *draft == source.before
                                    && reused == images.ids
                                {
                                    return Err(Error::Conflict);
                                }
                                admission::retire_failed_in(&tx, &row).await?;
                            }
                            cleanup_topics(&tx, &row).await?;
                            // 省略 `scoreReport` 的修订不动这三列，因此旧快照原样留在版本行上。
                            let attachment = self.attachment(&tx, author, attachment).await?;
                            row.revise_version_in(
                                &tx,
                                draft,
                                (submitted, decided),
                                version_review,
                                attachment,
                            )
                            .await?
                        }
                        _ => return Err(Error::Conflict),
                    };
                    let deadline = if let Some(images) = images.filter(|_| has_images) {
                        Some(
                            images
                                .freeze(&tx, &self.session, &row, approved_media, &reused)
                                .await?,
                        )
                    } else {
                        None
                    };
                    if review.is_none() {
                        storage::freeze_approved_in(&tx, prepared)
                            .await
                            .map_err(domain)?;
                        if !approved_media {
                            storage::link_published_in(&tx, version, decided)
                                .await
                                .map_err(domain)?;
                        }
                    } else {
                        storage::save_unapproved_in(&tx, prepared)
                            .await
                            .map_err(domain)?;
                    }
                    receipt
                        .remember(
                            &tx,
                            decided,
                            if images.is_some() {
                                Recorded::MediaSubmissionVersion {
                                    post_id: row.id,
                                    revision: row.revision,
                                }
                            } else {
                                Recorded::SubmissionVersion {
                                    post_id: row.id,
                                    revision: row.revision,
                                }
                            },
                        )
                        .await?;
                    self.session
                        .lock_for_write(&tx, self.app.id(), author.user)
                        .await
                        .map_err(|error| match error {
                            crate::platform::auth::AuthError::Unauthorized => Error::Unauthorized,
                            _ => Error::Storage,
                        })?;
                    receipt.validate_window(self.community.now()?)?;
                    if let Some(deadline) = deadline
                        && deadline <= reservation::now(&tx).await?
                    {
                        return Err(Error::Conflict);
                    }
                    Ok((row, false))
                })
            })
            .await?;
        topic_outcome(row, replayed, images.is_some())
    }

    pub(crate) async fn remove_topic_post(
        &self,
        action: Action,
        id: Uuid,
        expected: i64,
        unpublished_only: bool,
    ) -> Result<Removal> {
        self.remove_post_with(action, id, expected, unpublished_only, cleanup_topics)
            .await
    }

    pub(crate) async fn resolve_topic_report(
        &self,
        action: Action,
        id: Uuid,
        expected: i64,
    ) -> Result<Resolution> {
        self.resolve_report_with(action, id, expected, cleanup_topics)
            .await
    }
}

#[cfg(test)]
#[path = "../../../../../tests/fixtures/precision_speed/community/text/topic_workflow.rs"]
mod tests;
