use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use tokio::sync::Notify;

use super::super::super::posts::submission::Category;
use super::*;
use crate::miniapps::precision_speed::community::topics::SelectionInput::{Id, Name};
use crate::{
    models::miniapp_sessions::Model as Session,
    phone_db_fixture::Scope,
    platform::{
        applications::AppId,
        auth::phone_fixture::{app_and_actor, with_session},
        content_safety::text::{TextSafety, TextScene, TextVerdict},
    },
};

/// 附件用例才需要成绩域；其余用例只把它当 `Writes` 的必需依赖占位。
fn results()
-> Option<std::sync::Arc<crate::miniapps::precision_speed::results::production::Results>> {
    use crate::miniapps::precision_speed::results::production::{Deployment, Results};
    use crate::miniapps::precision_speed::startup::ResultsSettings;
    Some(std::sync::Arc::new(Results::new(
        Deployment::new(Uuid::from_u128(7)),
        ResultsSettings::default(),
    )))
}

const NOW: u64 = 1_850_000_000_000;

#[derive(Default)]
struct Review {
    available: AtomicBool,
    calls: AtomicUsize,
    saw_wait: Notify,
}

#[async_trait]
impl TextSafety for Review {
    async fn check(
        &self,
        _: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        text: &str,
        _: tokio::time::Instant,
    ) -> TextVerdict {
        assert_eq!(app.id(), actor.app_id());
        assert!(matches!(scene, TextScene::PostOrTopic));
        self.calls.fetch_add(1, Ordering::Relaxed);
        match text {
            "拒绝话题" => TextVerdict::Rejected,
            "等锁名称" => {
                self.saw_wait.notify_one();
                TextVerdict::Pass
            }
            "稍后审核" if !self.available.load(Ordering::Relaxed) => TextVerdict::Unavailable,
            _ => TextVerdict::Pass,
        }
    }
}

async fn fixture(
    db: &DatabaseConnection,
    key: &str,
    digest: [u8; 32],
) -> (EnabledApp, Authenticated) {
    let id = Uuid::new_v4();
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "INSERT INTO miniapp_applications VALUES ($1,$2,$2)",
        [id.into(), key.into()],
    ))
    .await
    .unwrap();
    let app = AppId::new(id).unwrap();
    let (enabled, actor) = app_and_actor(app, "wx-test", "synthetic", None);
    let session = Session::issue(db, app, "synthetic", digest).await.unwrap();
    (enabled, with_session(actor, session.user_id, digest))
}

fn action(key: &str) -> Action {
    Action::new(key, &NOW.to_string()).unwrap()
}
fn draft(key: &str) -> Draft {
    Draft::new(key.into(), Category::NetworkExperience, "标题", "正文").unwrap()
}

async fn id(db: &DatabaseConnection, key: &str) -> Uuid {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT id FROM precision_speed_community_text_posts WHERE draft_id=$1",
        [key.into()],
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get_by_index(0)
    .unwrap()
}

async fn count(db: &DatabaseConnection, query: &str) -> i64 {
    db.query_one_raw(Statement::from_string(DbBackend::Postgres, query))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

#[tokio::test]
async fn b2_workflow_versions_receipts_and_atomic_removal() {
    Scope::run(async |scope| {
        let db = scope.db();
        let (app, actor) = fixture(db, "b2", [3;32]).await;
        let (foreign, _foreign_actor) = fixture(db, "other", [4;32]).await;
        let moderator = Session::issue(db, app.id(), "moderator", [6;32]).await.unwrap();
        let moderator = with_session(actor, moderator.user_id, [6;32]);
        db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres, "INSERT INTO precision_speed_community_moderation_maintainers VALUES ($1,$2)", [app.id().as_uuid().into(), moderator.user_id().into()])).await?;
        let reviewer = Arc::new(Review::default());
        let community = Community::new(Arc::new(|| NOW), Some(reviewer.clone()), Duration::from_secs(1));
        let writes = Writes { db, community: &community, app: &app, session: actor, results: results() };
        let legacy = Draft::new("legacy".into(), Category::NetworkExperience, "标题", "稍后审核").unwrap();
        assert!(matches!(writes.submit(action("legacy"), SubmissionInput::First(legacy.clone())).await, Err(Error::Review(ReviewFailure::Unavailable(_)))));
        let calls_before_replay = reviewer.calls.load(Ordering::Relaxed);
        assert!(matches!(writes.submit_topics(action("legacy"), TopicSubmission::First(draft("legacy"), &[])).await, Err(TopicError::Domain(Error::Conflict))));
        assert!(matches!(writes.submit_topics(action("legacy"), TopicSubmission::FirstOmitted(legacy.clone())).await,
            Err(TopicError::Review(PostReviewFailure::Unavailable(fields))) if fields == [PostLocation::Body]));
        assert_eq!(reviewer.calls.load(Ordering::Relaxed), calls_before_replay);
        let legacy_id = id(db, "legacy").await;
        assert!(matches!(writes.submit_topics(action("legacy-retry"), TopicSubmission::Retry { post_id: legacy_id, expected: 1 }).await, Err(TopicError::Domain(Error::Conflict))));
        let revision = |topics| TopicSubmission::Revise {
            post_id: legacy_id, expected: 1,
            text: Some(super::super::super::posts::submission::TextPatch::new(None, None, Some("已修订正文")).unwrap()),
            topics,
        };
        assert!(matches!(writes.submit_topics(action("legacy-edit"), revision(None)).await, Err(TopicError::Domain(Error::Conflict))));
        assert_eq!(writes.submit_topics(action("legacy-edit"), revision(Some(&[]))).await.unwrap().data.revision, 2);
        assert!(matches!(writes.submit_topics(action("legacy-edit"), revision(None)).await, Err(TopicError::Domain(Error::Conflict))));
        let denied = [Name("测速分享"), Name("测速分享"), Name("拒绝话题")];
        assert!(matches!(writes.submit_topics(action("first"), TopicSubmission::First(draft("first"), &denied)).await, Err(TopicError::Review(PostReviewFailure::Rejected(fields))) if fields == [PostLocation::Topic(2)]));
        let rejected = id(db, "first").await;
        let called = reviewer.calls.load(Ordering::Relaxed);
        assert!(matches!(writes.submit_topics(action("first"), TopicSubmission::First(draft("first"), &denied)).await, Err(TopicError::Review(PostReviewFailure::Rejected(_)))));
        assert_eq!(reviewer.calls.load(Ordering::Relaxed), called);
        assert!(matches!(writes.submit_topics(action("first"), TopicSubmission::First(draft("first"), &[Name("测速分享"), Name("拒绝话题")])).await, Err(TopicError::Domain(Error::Conflict))));
        assert_eq!(count(db, "SELECT count(*) FROM precision_speed_community_topic_links").await, 0);
        let revise = |topics| TopicSubmission::Revise { post_id: rejected, expected: 1, text: None, topics };
        assert!(matches!(writes.submit_topics(action("fake"), revise(Some(&[Name("拒绝话题"), Name("测速分享")]))).await, Err(TopicError::Domain(Error::Conflict))));
        let result = writes.submit_topics(action("real"), revise(Some(&[Name("测速分享")]))).await.unwrap();
        assert_eq!(result.data.revision, 2);
        assert!(writes.submit_topics(action("real"), revise(Some(&[Name("测速分享")]))).await.unwrap().replayed);
        assert!(matches!(writes.submit_topics(action("first"), TopicSubmission::First(draft("first"), &denied)).await, Err(TopicError::Domain(Error::SubmissionSuperseded))));
        let unavailable = [Name("稍后审核")];
        assert!(matches!(writes.submit_topics(action("temp"), TopicSubmission::First(draft("temp"), &unavailable)).await, Err(TopicError::Review(PostReviewFailure::Unavailable(fields))) if fields == [PostLocation::Topic(0)]));
        let temp = id(db, "temp").await;
        let started = reviewer.calls.load(Ordering::Relaxed);
        db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres, "INSERT INTO precision_speed_community_topic_names VALUES ($1,$2,'稍后审核','稍后审核',0,NULL)", [app.id().as_uuid().into(), Uuid::new_v4().into()])).await?;
        reviewer.available.store(true, Ordering::Relaxed);
        let retry = || TopicSubmission::Retry { post_id: temp, expected: 1 };
        assert_eq!(writes.submit_topics(action("retry"), retry()).await.unwrap().data.revision, 2);
        assert_eq!(reviewer.calls.load(Ordering::Relaxed) - started, 3);
        drop(writes.submit_topics(action("uncertain"), TopicSubmission::First(draft("uncertain"), &[Name("确认丢失")])).await.unwrap());
        assert!(writes.submit_topics(action("uncertain"), TopicSubmission::First(draft("uncertain"), &[Name("确认丢失")])).await.unwrap().replayed);
        assert_eq!(count(db, "SELECT public_post_count FROM precision_speed_community_topic_names WHERE normalized_name='确认丢失'").await, 1);
        let left = [Name("Café")];
        let right = [Name("CAFE\u{301}")];
        let (a, b) = tokio::join!(
            writes.submit_topics(action("parallel-a"), TopicSubmission::First(draft("parallel-a"), &left)),
            writes.submit_topics(action("parallel-b"), TopicSubmission::First(draft("parallel-b"), &right)),
        );
        assert!(a.is_ok() && b.is_ok());
        assert_eq!(count(db, "SELECT public_post_count FROM precision_speed_community_topic_names WHERE normalized_name='café'").await, 2);
        assert_eq!(count(db, "SELECT count(*) FROM precision_speed_community_topic_names WHERE normalized_name='café'").await, 1);
        let public = writes.submit_topics(action("public"), TopicSubmission::First(draft("public"), &[Name("测速分享")])).await.unwrap();
        let public_id = Uuid::parse_str(&public.data.post_id).unwrap();
        let foreign_topic = Uuid::new_v4();
        db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres, "INSERT INTO precision_speed_community_topic_names VALUES ($1,$2,'异域话题','异域话题',0,NULL)", [foreign.id().as_uuid().into(), foreign_topic.into()])).await?;
        let foreign_topic = foreign_topic.to_string();
        assert!(matches!(writes.submit_topics(action("foreign"), TopicSubmission::First(draft("foreign"), &[Name("异域话题"), Id(&foreign_topic)])).await, Err(TopicError::Selection(1))));
        assert_eq!(count(db, "SELECT public_post_count FROM precision_speed_community_topic_names WHERE normalized_name='测速分享'").await, 2);
        db.execute_unprepared("ALTER TABLE precision_speed_community_text_receipts ADD CHECK (action_key <> 'break');").await?;
        assert!(matches!(writes.submit_topics(action("break"), TopicSubmission::First(draft("break"), &[Name("测速分享")])).await, Err(TopicError::Domain(Error::Storage))));
        assert_eq!(count(db, "SELECT count(*) FROM precision_speed_community_text_posts WHERE draft_id='break'").await, 0);
        assert!(matches!(writes.remove_topic_post(action("break"), public_id, 1, false).await, Err(Error::Storage)));
        assert_eq!(count(db, "SELECT public_post_count FROM precision_speed_community_topic_names WHERE normalized_name='测速分享'").await, 2);
        assert!(writes.remove_topic_post(action("remove"), public_id, 1, false).await.unwrap().removed);
        assert!(writes.remove_topic_post(action("remove"), public_id, 1, false).await.unwrap().removed);
        assert_eq!(count(db, "SELECT public_post_count FROM precision_speed_community_topic_names WHERE normalized_name='测速分享'").await, 1);
        let operator = Writes { session: moderator, results: results(), ..writes };
        let report = operator.report(action("report"), super::super::Target::Post(rejected), ReportReason::Spam).await.unwrap();
        let report_id = Uuid::parse_str(&report.data.report_id).unwrap();
        assert!(matches!(operator.resolve_topic_report(action("break"), report_id, 2).await, Err(Error::Storage)));
        assert_eq!(count(db, "SELECT count(*) FROM precision_speed_community_text_posts WHERE draft_id='first' AND state='published'").await, 1);
        assert_eq!(count(db, "SELECT public_post_count FROM precision_speed_community_topic_names WHERE normalized_name='测速分享'").await, 1);
        let resolved = operator.resolve_topic_report(action("resolve"), report_id, 2).await.unwrap();
        assert_eq!(count(db, "SELECT public_post_count FROM precision_speed_community_topic_names WHERE normalized_name='测速分享'").await, 0);
        assert!(writes.remove_topic_post(action("after"), rejected, 3, false).await.unwrap().removed);
        let replayed = operator.resolve_topic_report(action("resolve"), report_id, 2).await.unwrap();
        assert_eq!(serde_json::to_value(replayed).unwrap(), serde_json::to_value(resolved).unwrap());
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn b2_workflow_refuses_publication_after_directory_lock_crosses_action_window() {
    Scope::run(async |scope| {
        let db = scope.db();
        let (app, actor) = fixture(db, "lock", [8; 32]).await;
        let reviewer = Arc::new(Review::default());
        let clock = Arc::new(AtomicU64::new(NOW));
        let community = Community::new({let clock = clock.clone(); Arc::new(move || clock.load(Ordering::Relaxed))}, Some(reviewer.clone()), Duration::from_secs(1));
        let writes = Writes { db, community: &community, app: &app, session: actor, results: results() };
        let peer = scope.reconnect().await?;
        let observer = scope.reconnect().await?;
        let blocked = peer.begin().await?;
        let blocker = blocked.query_one_raw(Statement::from_string(DbBackend::Postgres, "SELECT pg_backend_pid()")).await?.unwrap().try_get_by_index::<i32>(0).unwrap();
        blocked.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres, "INSERT INTO precision_speed_community_topic_names VALUES ($1,$2,'等锁名称','等锁名称',0,NULL)", [app.id().as_uuid().into(), Uuid::new_v4().into()])).await?;
        let choices = [Name("等锁名称")];
        let submit = writes.submit_topics(action("late"), TopicSubmission::First(draft("late"), &choices));
        let release = async {
            reviewer.saw_wait.notified().await;
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let waiting = observer.query_one_raw(Statement::from_sql_and_values(DbBackend::Postgres, "SELECT count(*) FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid)) AND query LIKE 'INSERT INTO precision_speed_community_topic_names%'", [blocker.into()])).await.unwrap().unwrap().try_get_by_index::<i64>(0).unwrap();
                    if waiting != 0 { break; }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }).await.unwrap();
            clock.store(NOW + 7 * 24 * 60 * 60 * 1000, Ordering::Relaxed);
            blocked.commit().await.unwrap();
        };
        let (result, ()) = tokio::join!(submit, release);
        assert!(matches!(result, Err(TopicError::Domain(Error::Expired))));
        assert_eq!(count(db, "SELECT count(*) FROM precision_speed_community_text_posts").await, 0);
        assert_eq!(count(db, "SELECT count(*) FROM precision_speed_community_text_receipts").await, 0);
        assert_eq!(count(db, "SELECT public_post_count FROM precision_speed_community_topic_names").await, 0);
        assert_eq!(count(db, "SELECT count(*) FROM precision_speed_community_topic_snapshots").await, 0);
        peer.close().await?;
        observer.close().await?;
        Ok(())
    }).await.unwrap();
}
