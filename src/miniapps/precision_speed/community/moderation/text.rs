use std::{sync::Arc, time::Duration};

use async_trait::async_trait;

use super::super::policy::{Author, Field, ReviewFailure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewPart {
    PostTitle,
    PostBody,
    ReplyBody,
}

impl ReviewPart {
    const fn field(self) -> Field {
        match self {
            Self::PostTitle => Field::Title,
            Self::PostBody | Self::ReplyBody => Field::Body,
        }
    }
}

pub enum ReviewOutcome {
    Pass,
    Rejected,
    Unavailable,
}

#[async_trait]
pub trait TextReviewer: Send + Sync {
    async fn check(&self, author: Author, part: ReviewPart, text: &str) -> ReviewOutcome;
}

pub(crate) struct TextReview {
    provider: Arc<dyn TextReviewer>,
    budget: Duration,
}

impl TextReview {
    pub(crate) fn new(provider: Arc<dyn TextReviewer>, budget: Duration) -> Self {
        Self { provider, budget }
    }

    async fn check(&self, author: Author, part: ReviewPart, text: &str) -> (Field, ReviewOutcome) {
        let result =
            tokio::time::timeout(self.budget, self.provider.check(author, part, text)).await;
        (part.field(), result.unwrap_or(ReviewOutcome::Unavailable))
    }

    pub(crate) async fn post(
        &self,
        author: Author,
        title: &str,
        body: &str,
    ) -> Option<ReviewFailure> {
        let (title, body) = tokio::join!(
            self.check(author, ReviewPart::PostTitle, title),
            self.check(author, ReviewPart::PostBody, body),
        );
        failure([title, body])
    }

    pub(crate) async fn reply(&self, author: Author, body: &str) -> Option<ReviewFailure> {
        failure([self.check(author, ReviewPart::ReplyBody, body).await])
    }
}

fn failure(checks: impl IntoIterator<Item = (Field, ReviewOutcome)>) -> Option<ReviewFailure> {
    let (mut rejected, mut unavailable) = (Vec::new(), Vec::new());
    for (field, outcome) in checks {
        match outcome {
            ReviewOutcome::Pass => (),
            ReviewOutcome::Rejected => rejected.push(field),
            ReviewOutcome::Unavailable => unavailable.push(field),
        }
    }
    if !rejected.is_empty() {
        Some(ReviewFailure::Rejected(rejected))
    } else if !unavailable.is_empty() {
        Some(ReviewFailure::Unavailable(unavailable))
    } else {
        None
    }
}
