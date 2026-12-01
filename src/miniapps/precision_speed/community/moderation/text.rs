use std::{sync::Arc, time::Duration};

use sea_orm::DatabaseConnection;
use tokio::time::{Instant, timeout_at};

use crate::platform::{
    auth::{Authenticated, EnabledApp},
    content_safety::text::{TextSafety, TextScene, TextVerdict},
};

use super::super::policy::{Field, ReviewFailure};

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
    let (mut rejected, mut unavailable) = (Vec::new(), Vec::new());
    for (field, outcome) in checks {
        match outcome {
            TextVerdict::Pass => (),
            TextVerdict::Rejected => rejected.push(field),
            TextVerdict::Unavailable => unavailable.push(field),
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
