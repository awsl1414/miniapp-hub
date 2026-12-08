use std::sync::Mutex;

use async_trait::async_trait;
use sea_orm::{DatabaseBackend, MockDatabase};

use crate::platform::{applications::AppId, auth::phone_fixture::app_and_actor};

use super::*;

#[derive(Default)]
struct Reviewer(Mutex<Vec<(String, Instant)>>);

#[async_trait]
impl TextSafety for Reviewer {
    async fn check(
        &self,
        _db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        text: &str,
        deadline: Instant,
    ) -> TextVerdict {
        assert_eq!(app.id(), actor.app_id());
        assert!(matches!(scene, TextScene::PostOrTopic));
        self.0.lock().unwrap().push((text.to_owned(), deadline));
        match text {
            "拒绝" => TextVerdict::Rejected,
            "超时" => std::future::pending().await,
            _ => TextVerdict::Pass,
        }
    }
}

#[tokio::test]
async fn topic_review_only_reports_safe_positions_and_uses_one_deadline() {
    let (app, actor) = app_and_actor(
        AppId::new(sea_orm::prelude::Uuid::from_u128(1)).unwrap(),
        "wx-synthetic",
        "synthetic",
        None,
    );
    let (_, foreign) = app_and_actor(
        AppId::new(sea_orm::prelude::Uuid::from_u128(2)).unwrap(),
        "wx-foreign",
        "synthetic",
        None,
    );
    let provider = Arc::new(Reviewer::default());
    let review = TextReview::new(Some(provider.clone()), Duration::from_millis(50));
    let db = MockDatabase::new(DatabaseBackend::Postgres).into_connection();
    for (topics, expected) in [
        (
            vec![(1, "拒绝"), (3, "超时")],
            PostReviewFailure::Rejected(vec![PostLocation::Topic(1)]),
        ),
        (
            vec![(3, "超时")],
            PostReviewFailure::Unavailable(vec![PostLocation::Topic(3)]),
        ),
    ] {
        assert_eq!(
            review
                .post_with_topics(&db, &app, &actor, "标题", "正文", topics.clone())
                .await
                .unwrap(),
            Some(expected)
        );
        let calls = std::mem::take(&mut *provider.0.lock().unwrap());
        assert_eq!(calls.len(), 2 + topics.len());
        assert!(calls.iter().all(|(_, deadline)| *deadline == calls[0].1));
    }
    assert_eq!(
        review
            .post_with_topics(&db, &app, &foreign, "标题", "正文", [(1, "拒绝")])
            .await,
        Err(Error::Unauthorized)
    );
    assert_eq!(
        review
            .post_with_topics(&db, &app, &actor, "标题", "正文", [(5, "拒绝")])
            .await,
        Err(Error::Storage)
    );
    assert!(provider.0.lock().unwrap().is_empty());
}
