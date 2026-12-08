use std::{sync::Arc, time::Duration};

use futures_util::future::join_all;
use sea_orm::DatabaseConnection;
use tokio::time::{Instant, timeout_at};

use crate::{
    platform::{
        auth::{Authenticated, EnabledApp},
        content_safety::text::{TextSafety, TextScene, TextVerdict},
    },
    telemetry::LogDomain,
};

use serde::{Deserialize, Serialize};

use super::super::policy::{Error, Field, LocatedIssue, Reason, Result, ReviewFailure};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PostLocation {
    Title,
    Body,
    Topic(usize),
    /// 配图审核在有序清单里的零基位置；只有带图待审版会用到。
    Image(usize),
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum PostReviewFailure {
    Rejected(Vec<PostLocation>),
    Unavailable(Vec<PostLocation>),
}

impl PostReviewFailure {
    pub(crate) fn issues(&self) -> Vec<LocatedIssue> {
        let (fields, reason) = match self {
            Self::Rejected(fields) => (fields, Reason::Rejected),
            Self::Unavailable(fields) => (fields, Reason::Unavailable),
        };
        fields
            .iter()
            .map(|location| {
                let (field, index) = match location {
                    PostLocation::Title => (Field::Title, None),
                    PostLocation::Body => (Field::Body, None),
                    PostLocation::Topic(index) => (Field::Topics, Some(*index)),
                    PostLocation::Image(index) => (Field::ImageIds, Some(*index)),
                };
                LocatedIssue {
                    field,
                    reason,
                    index,
                }
            })
            .collect()
    }
}

pub(crate) struct TextReview {
    provider: Option<Arc<dyn TextSafety>>,
    budget: Duration,
}

impl TextReview {
    pub(crate) fn new(provider: Option<Arc<dyn TextSafety>>, budget: Duration) -> Self {
        Self { provider, budget }
    }

    async fn check(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        text: &str,
        deadline: Instant,
    ) -> TextVerdict {
        let Some(provider) = &self.provider else {
            return TextVerdict::Unavailable;
        };
        timeout_at(
            deadline,
            provider.check(db, app, actor, scene, text, deadline),
        )
        .await
        .unwrap_or(TextVerdict::Unavailable)
    }

    #[cfg(test)]
    pub(crate) async fn post(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        title: &str,
        body: &str,
    ) -> Option<ReviewFailure> {
        let deadline = Instant::now() + self.budget;
        let (title, body) = tokio::join!(
            self.check(db, app, actor, TextScene::PostOrTopic, title, deadline),
            self.check(db, app, actor, TextScene::PostOrTopic, body, deadline),
        );
        failure([(Field::Title, title), (Field::Body, body)])
    }

    pub(crate) async fn post_with_topics<'a>(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        title: &'a str,
        body: &'a str,
        topics: impl IntoIterator<Item = (usize, &'a str)>,
    ) -> Result<Option<PostReviewFailure>> {
        if app.id() != actor.app_id() {
            return Err(Error::Unauthorized);
        }
        let deadline = Instant::now() + self.budget;
        let topics = topics.into_iter().take(6).collect::<Vec<_>>();
        if topics.len() > 5
            || topics.iter().any(|(index, _)| *index >= 5)
            || topics.windows(2).any(|pair| pair[0].0 >= pair[1].0)
        {
            return Err(Error::Storage);
        }
        let fields = [(PostLocation::Title, title), (PostLocation::Body, body)]
            .into_iter()
            .chain(
                topics
                    .into_iter()
                    .map(|(position, name)| (PostLocation::Topic(position), name)),
            );
        let checks = join_all(fields.map(|(location, value)| async move {
            (
                location,
                self.check(db, app, actor, TextScene::PostOrTopic, value, deadline)
                    .await,
            )
        }))
        .await;
        Ok(match classify(checks) {
            (rejected, _) if !rejected.is_empty() => Some(PostReviewFailure::Rejected(rejected)),
            (_, unavailable) if !unavailable.is_empty() => {
                Some(PostReviewFailure::Unavailable(unavailable))
            }
            _ => None,
        })
    }

    pub(crate) async fn reply(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        body: &str,
    ) -> Option<ReviewFailure> {
        let deadline = Instant::now() + self.budget;
        failure([(
            Field::Body,
            self.check(db, app, actor, TextScene::Reply, body, deadline)
                .await,
        )])
    }
}

fn failure(checks: impl IntoIterator<Item = (Field, TextVerdict)>) -> Option<ReviewFailure> {
    let (rejected, unavailable) = classify(checks);
    if !rejected.is_empty() {
        Some(ReviewFailure::Rejected(rejected))
    } else if !unavailable.is_empty() {
        Some(ReviewFailure::Unavailable(unavailable))
    } else {
        None
    }
}

#[cfg(test)]
#[path = "../../../../../tests/fixtures/precision_speed/community/text/topic_review.rs"]
mod topic_review_tests;

/// 审核结论落事件。
///
/// 拒绝是业务结论（发帖被拦），不可用是外部依赖故障（审核服务不可达），
/// 两者起诉方向完全不同，级别必须分开；字段位置可记，正文原句不可记。
fn log_verdict<T: std::fmt::Debug>(rejected: &[T], unavailable: &[T]) {
    if !rejected.is_empty() {
        crate::log_info!(
            LogDomain::MINIAPP_PRECISION_SPEED,
            locations = ?rejected,
            "text_review_rejected"
        );
    }
    if !unavailable.is_empty() {
        crate::log_warn!(
            LogDomain::MINIAPP_PRECISION_SPEED,
            locations = ?unavailable,
            reason = "review_unavailable",
            "text_review_failed_closed"
        );
    }
}

fn classify<T: std::fmt::Debug>(
    checks: impl IntoIterator<Item = (T, TextVerdict)>,
) -> (Vec<T>, Vec<T>) {
    let (mut rejected, mut unavailable) = (Vec::new(), Vec::new());
    for (location, outcome) in checks {
        match outcome {
            TextVerdict::Pass => (),
            TextVerdict::Rejected => rejected.push(location),
            TextVerdict::Unavailable => unavailable.push(location),
        }
    }
    log_verdict(&rejected, &unavailable);
    (rejected, unavailable)
}
