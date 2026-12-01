use super::*;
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
        let row = replay_bound_submission(tx, author, binding, recorded).await?;
        // 旧回执只确认已记录的动作，不推断话题选择或补写快照。
        if legacy {
            return Ok(Target::Replay(row));
        }
        if row.public_time().is_some() {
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
        (TopicSubmission::Retry { .. }, Some(source)) if !source.rejected => source.before.clone(),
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
                    };
                    if !fixed {
                        return Err(Error::Conflict.into());
                    }
                }
            } else if source.prior.is_none()
                && !source.fields.iter().any(|field| match field {
                    PostLocation::Title => draft.text.title != source.before.text.title,
                    PostLocation::Body => draft.text.body != source.before.text.body,
                    PostLocation::Topic(_) => false,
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
    pub(crate) async fn submit_topics(
        &self,
        action: Action,
        input: TopicSubmission<'_>,
    ) -> TopicResult<Mutation<Submission>> {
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
        let receipt = match &input {
            TopicSubmission::First(draft, _) | TopicSubmission::FirstOmitted(draft) => action
                .receipt(
                    author,
                    Operation::Submit,
                    submitted,
                    &("topicsV1", "first", draft, &intent),
                ),
            TopicSubmission::Retry { post_id, expected } => action.receipt(
                author,
                Operation::Submit,
                submitted,
                &("topicsV1", "retryUnchanged", post_id, expected),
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
                &("topicsV1", "revise", post_id, expected, text, &intent),
            ),
        }?;
        let legacy = match &input {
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
        };
        let initial = self
            .transaction(Authorization::Write, |tx| {
                let (receipt, input, legacy) = (&receipt, &input, legacy.as_ref());
                Box::pin(async move {
                    let found = target(&tx, author, receipt, legacy, input, self.community).await?;
                    receipt.validate_window(self.community.now()?)?;
                    Ok(found)
                })
            })
            .await?;
        let (version, before) = match initial {
            Target::Replay(row) => return review_result(row, true),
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
        let draft = prepare_draft(&input, before.as_ref(), explicit.is_some(), &prepared)?;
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
                        target(&tx, author, receipt, legacy, input, self.community).await?;
                    let decided = self.community.now()?;
                    receipt.validate_window(decided)?;
                    let row = match current {
                        Target::Replay(row) => return Ok((row, true)),
                        Target::Fresh if before.is_none() => {
                            Post::insert_version_in(
                                &tx,
                                author,
                                draft,
                                version.post_id,
                                (submitted, decided),
                                stored_review(review.as_ref())?,
                            )
                            .await?
                        }
                        Target::Revise(row, source) if before.as_ref() == Some(&source) => {
                            cleanup_topics(&tx, &row).await?;
                            row.revise_version_in(
                                &tx,
                                draft,
                                (submitted, decided),
                                stored_review(review.as_ref())?,
                            )
                            .await?
                        }
                        _ => return Err(Error::Conflict),
                    };
                    if review.is_none() {
                        storage::freeze_approved_in(&tx, prepared)
                            .await
                            .map_err(domain)?;
                        storage::link_published_in(&tx, version, decided)
                            .await
                            .map_err(domain)?;
                    } else {
                        storage::save_unapproved_in(&tx, prepared)
                            .await
                            .map_err(domain)?;
                    }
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
                    self.session
                        .lock_for_write(&tx, self.app.id(), author.user)
                        .await
                        .map_err(|error| match error {
                            crate::platform::auth::AuthError::Unauthorized => Error::Unauthorized,
                            _ => Error::Storage,
                        })?;
                    receipt.validate_window(self.community.now()?)?;
                    Ok((row, false))
                })
            })
            .await?;
        review_result(row, replayed)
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
