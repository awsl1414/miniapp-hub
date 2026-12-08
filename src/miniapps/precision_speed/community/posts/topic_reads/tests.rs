use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use loco_rs::Result as TestResult;
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait, Value};

use crate::{
    miniapps::precision_speed::community::{
        Community,
        policy::Author,
        receipts::Action,
        topics::{SelectionInput::Name, reads::search},
        workflow::{
            SubmissionInput, Writes,
            topics::{TopicError, TopicSubmission},
        },
    },
    models::miniapp_sessions::Model as Session,
    phone_db_fixture::Scope,
    platform::{
        applications::AppId,
        auth::{
            Authenticated, EnabledApp,
            phone_fixture::{app_and_actor, with_session},
        },
        content_safety::text::{TextSafety, TextScene, TextVerdict},
    },
};

use super::super::submission::Draft;
use super::*;

const NOW: i64 = 1_850_000_000_000;

/// 这些用例不携带附件，成绩域只作为 `Writes` 的必需依赖占位。
fn results() -> Option<Arc<crate::miniapps::precision_speed::results::production::Results>> {
    use crate::miniapps::precision_speed::results::production::{Deployment, Results};
    use crate::miniapps::precision_speed::startup::ResultsSettings;
    Some(Arc::new(Results::new(
        Deployment::new(Uuid::from_u128(7)),
        ResultsSettings::default(),
        // 合成成绩运行时用不到下行来源；这里只是装配期必需的值。
        "node",
    )))
}

struct Review;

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
        if text == "拒绝话题" {
            TextVerdict::Rejected
        } else {
            TextVerdict::Pass
        }
    }
}

async fn exec(db: &impl ConnectionTrait, sql: &str, args: Vec<Value>) -> TestResult<()> {
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        args,
    ))
    .await?;
    Ok(())
}

async fn fixture(
    db: &DatabaseConnection,
    key: &str,
    digest: [u8; 32],
) -> TestResult<(EnabledApp, Authenticated)> {
    let id = Uuid::new_v4();
    exec(
        db,
        "INSERT INTO miniapp_applications VALUES ($1,$2,$2)",
        vec![id.into(), key.into()],
    )
    .await?;
    let app = AppId::new(id).unwrap();
    let (enabled, actor) = app_and_actor(app, "wx-test", "synthetic", None);
    let session = Session::issue(db, app, "synthetic", digest).await.unwrap();
    Ok((enabled, with_session(actor, session.user_id, digest)))
}

fn action(key: &str) -> Action {
    Action::for_test(key)
}

fn draft(key: &str, category: Category) -> Draft {
    Draft::new(key.into(), category, "合成标题", "合成正文").unwrap()
}

fn ids(topics: &[crate::dtos::precision_speed_community::TopicTag]) -> Vec<&str> {
    topics.iter().map(|topic| topic.name.as_str()).collect()
}

#[tokio::test]
async fn b2_read_composed_writes_cursor_with_unlink_and_shared_r7_projection() -> TestResult<()> {
    Scope::run(async |scope| {
        let db = scope.db();
        let (app, actor) = fixture(db, "read-a", [3; 32]).await?;
        let (foreign, foreign_actor) = fixture(db, "read-b", [4; 32]).await?;
        let viewer = Viewer::from(Author {
            app: app.id(),
            user: actor.user_id(),
        });
        let guest = Viewer {
            user: None,
            ..viewer
        };
        let community = Community::new(
            Arc::new(|| NOW as u64),
            Some(Arc::new(Review)),
            Duration::from_secs(1),
        );
        let writes = Writes {
            db,
            community: &community,
            session: actor,
            app: &app,
            results: results(),
        };
        let other = Writes {
            session: foreign_actor,
            app: &foreign,
            results: results(),
            ..writes
        };
        let labels = [Name("首位话题"), Name("聚合话题"), Name("末位话题")];
        let mut posted = Vec::new();
        for (key, category) in [
            ("one", Category::NetworkExperience),
            ("two", Category::BroadbandPlan),
            ("three", Category::NetworkExperience),
        ] {
            let post = writes
                .submit_topics(
                    action(key),
                    TopicSubmission::First(draft(key, category), &labels),
                )
                .await
                .unwrap()
                .data;
            assert_eq!(post.published_at_ms, Some(NOW));
            posted.push(Uuid::parse_str(&post.post_id).unwrap());
        }
        posted.sort_unstable_by(|a, b| b.cmp(a));
        other
            .submit_topics(
                action("foreign"),
                TopicSubmission::First(draft("foreign", Category::NetworkExperience), &labels),
            )
            .await
            .unwrap();
        let legacy = writes
            .submit(
                action("legacy"),
                SubmissionInput::First(draft("legacy", Category::NetworkExperience)),
            )
            .await
            .unwrap()
            .data;
        let legacy_id = Uuid::parse_str(&legacy.post_id).unwrap();
        assert!(matches!(
            writes
                .submit_topics(
                    action("private"),
                    TopicSubmission::First(
                        draft("private", Category::NetworkExperience),
                        &[Name("聚合话题"), Name("拒绝话题")]
                    )
                )
                .await,
            Err(TopicError::Review(_))
        ));
        let private_id = db
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT id FROM precision_speed_community_text_posts WHERE draft_id='private'",
            ))
            .await?
            .unwrap()
            .try_get_by_index::<Uuid>(0)?;
        let topic = search(db, app.id(), "聚合话题", 1)
            .await
            .unwrap()
            .exact_topic_id
            .unwrap();
        let other_topic = search(db, app.id(), "末位话题", 1)
            .await
            .unwrap()
            .exact_topic_id
            .unwrap();
        let page = feed_with_topics(db, viewer, None, NOW, 20, None)
            .await
            .unwrap();
        let r7 = Post::feed(
            db,
            viewer,
            None,
            PageScope::Feed(None).scan(NOW, 20, None).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(page.items.len(), 4);
        for (item, old) in page.items.iter().zip(r7.items) {
            assert_eq!(
                serde_json::to_value(&item.post)?,
                serde_json::to_value(old)?
            );
            assert_eq!(item.post.mine, Some(true));
            if item.post.post_id == legacy_id.to_string() {
                assert!(item.topics.is_empty());
                assert_eq!(item.remaining_topic_count, 0);
            } else {
                assert_eq!(ids(&item.topics), ["首位话题", "聚合话题"]);
                assert_eq!(item.remaining_topic_count, 1);
            }
        }
        let filtered = feed_with_topics(db, guest, Some(Category::BroadbandPlan), NOW, 20, None)
            .await
            .unwrap();
        assert_eq!(filtered.items.len(), 1);
        assert_eq!(filtered.items[0].post.category, Category::BroadbandPlan);
        assert_eq!(filtered.items[0].post.mine, None);
        let detail = detail_with_topics(db, guest, posted[0]).await.unwrap();
        assert_eq!(ids(&detail.topics), ["首位话题", "聚合话题", "末位话题"]);
        assert_eq!(detail.post.mine, None);
        assert_eq!(detail.body, "合成正文");
        assert!(
            detail_with_topics(db, guest, legacy_id)
                .await
                .unwrap()
                .topics
                .is_empty()
        );
        for (reader, id) in [
            (viewer, private_id),
            (
                Viewer {
                    app: foreign.id(),
                    ..guest
                },
                posted[0],
            ),
        ] {
            assert!(matches!(
                detail_with_topics(db, reader, id).await,
                Err(PublicReadError::Post(Error::NotFound))
            ));
        }
        let first = topic_feed(db, viewer, topic, NOW, 1, None).await.unwrap();
        assert_eq!(first.topic.public_post_count, 3);
        assert_eq!(first.page.items[0].post.post_id, posted[0].to_string());
        assert_eq!(first.page.items[0].post.mine, Some(true));
        let token = first.page.next_cursor.as_deref().unwrap();
        let bad = format!("{token}a");
        for (reader, id, now, cursor) in [
            (viewer, other_topic, NOW, token),
            (viewer, topic, NOW + 30 * 60 * 1000, token),
            (viewer, topic, NOW, bad.as_str()),
        ] {
            assert!(matches!(
                topic_feed(db, reader, id, now, 1, Some(cursor)).await,
                Err(PublicReadError::Post(Error::CursorInvalid))
            ));
        }
        // 游标不绑定读者与应用：换读者只是按他自己的可见性续翻，换应用则按该应用的
        // 数据判定话题是否存在，不会读到另一个应用的帖子。
        for reader in [
            guest,
            Viewer {
                user: Some(Uuid::new_v4()),
                ..viewer
            },
        ] {
            let resumed = topic_feed(db, reader, topic, NOW + 1, 1, Some(token))
                .await
                .unwrap();
            assert_eq!(resumed.page.as_of_ms, NOW);
            assert_eq!(resumed.page.items[0].post.post_id, posted[1].to_string());
            assert_eq!(resumed.page.items[0].post.mine, None);
        }
        assert!(matches!(
            topic_feed(
                db,
                Viewer {
                    app: foreign.id(),
                    ..viewer
                },
                topic,
                NOW,
                1,
                Some(token)
            )
            .await,
            Err(PublicReadError::Topics(ReadError::UnknownTopic))
        ));
        assert!(matches!(
            feed_with_topics(db, viewer, None, NOW, 1, Some(token)).await,
            Err(PublicReadError::Post(Error::CursorInvalid))
        ));
        let next = topic_feed(db, viewer, topic, NOW + 1, 1, Some(token))
            .await
            .unwrap();
        assert_eq!(next.page.items[0].post.post_id, posted[1].to_string());
        assert!(
            writes
                .remove_topic_post(action("unlink"), posted[1], 1, false)
                .await
                .unwrap()
                .removed
        );
        let next = topic_feed(db, viewer, topic, NOW + 1, 1, Some(token))
            .await
            .unwrap();
        assert_eq!(next.page.as_of_ms, NOW);
        assert_eq!(next.topic.public_post_count, 2);
        assert_eq!(next.page.items[0].post.post_id, posted[2].to_string());
        assert!(next.page.next_cursor.is_none());
        for (key, id) in [("unlink-first", posted[0]), ("unlink-last", posted[2])] {
            assert!(
                writes
                    .remove_topic_post(action(key), id, 1, false)
                    .await
                    .unwrap()
                    .removed
            );
        }
        let empty = topic_feed(db, guest, topic, NOW + 1, 20, None)
            .await
            .unwrap();
        assert_eq!(empty.topic.public_post_count, 0);
        assert!(empty.page.items.is_empty() && empty.page.next_cursor.is_none());
        assert!(matches!(
            topic_feed(db, guest, Uuid::new_v4(), NOW, 1, None).await,
            Err(PublicReadError::Topics(ReadError::UnknownTopic))
        ));
        assert!(matches!(
            topic_feed(db, guest, topic, NOW, 51, None).await,
            Err(PublicReadError::Topics(ReadError::Limit))
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn b2_read_composed_snapshot_bounded_queries_and_stale_pages() -> TestResult<()> {
    Scope::run(async |scope| {
        let db = scope.db();
        let (app, actor) = fixture(db, "read-snapshot", [5;32]).await?;
        let viewer = Viewer::from(Author { app: app.id(), user: actor.user_id() });
        let community = Community::new(Arc::new(|| NOW as u64), Some(Arc::new(Review)), Duration::from_secs(1));
        let results = results();
        let writes = Writes { db, community: &community, session: actor, app: &app, results };
        let labels = [Name("聚合话题")];
        let post = writes.submit_topics(action("snapshot"), TopicSubmission::First(draft("snapshot", Category::NetworkExperience), &labels)).await.unwrap().data;
        let post_id = Uuid::parse_str(&post.post_id).unwrap();
        let topic = search(db, app.id(), "聚合话题", 1).await.unwrap().exact_topic_id.unwrap();
        let mut measured = scope.reconnect().await?;
        let statements = Arc::new(Mutex::new(Vec::new()));
        measured.set_metric_callback({let statements = statements.clone(); move |info| statements.lock().unwrap().push(info.statement.sql.clone()) });
        for size in [1, 20] {
            if size == 20 {
                for i in 1..size {
                    let key = format!("query-{i}");
                    writes.submit_topics(action(&key), TopicSubmission::First(draft(&key, Category::NetworkExperience), &labels)).await.unwrap();
                }
            }
            for aggregate in [true, false] {
                statements.lock().unwrap().clear();
                let items = if aggregate {
                    topic_feed(&measured, viewer, topic, NOW, size, None).await.unwrap().page.items
                } else {
                    feed_with_topics(&measured, viewer, None, NOW, size, None).await.unwrap().items
                };
                assert_eq!(items.len(), size);
                let actual = statements.lock().unwrap();
                let queries = actual.iter().filter(|sql| sql.starts_with("SELECT")).collect::<Vec<_>>();
                // 列表一次取齐当版配图，额外一条批量查询；不随页大小增长。
                assert_eq!(queries.len(), if aggregate { 7 } else { 5 }, "{actual:?}");
                assert!(!actual.iter().any(|sql| sql.contains("topic_snapshots")));
                println!("{size} 项、聚合={aggregate}：{} 条 SELECT", queries.len());
            }
        }
        let old = detail_with_topics(db, viewer, post_id).await.unwrap();
        let snapshot = ReadSnapshot::begin(&measured, app.id()).await.unwrap();
        let candidates = snapshot.topic_page(topic, NOW, None, 20).await.unwrap();
        let writer = scope.reconnect().await?;
        let peer = Writes { db: &writer, ..writes };
        assert!(peer.remove_topic_post(action("remove-snapshot"), post_id, 1, false).await.unwrap().removed);
        exec(&writer, "UPDATE precision_speed_community_text_profiles SET nickname='变更昵称' WHERE app_id=$1 AND user_id=$2", vec![app.id().as_uuid().into(), actor.user_id().into()]).await?;
        let (head, items, _) = project_topic_page(&snapshot, viewer, candidates).await.unwrap();
        assert_eq!(head.public_post_count, 20);
        let seen = items.iter().find(|item| item.post.post_id == post.post_id).unwrap();
        assert_eq!(seen.post.nickname, old.post.nickname);
        assert_eq!(ids(&seen.topics), ["聚合话题"]);
        snapshot.finish().await.unwrap();
        let page = topic_feed(db, viewer, topic, NOW, 20, None).await.unwrap();
        assert_eq!(page.topic.public_post_count, 19);
        assert_eq!(page.page.items.len(), 19);
        assert!(page.page.items.iter().all(|item| item.post.nickname == "变更昵称" && item.post.post_id != post.post_id));

        let stale = db.begin().await?;
        let oldest_stale = Uuid::from_u128(1);
        exec(&stale, "INSERT INTO precision_speed_community_text_posts
            (app_id,id,user_id,draft_id,draft_digest,category,title,body,revision,state,submitted_at_ms,published_at_ms,reply_count,review_fields)
            SELECT $1,id,$2,id::text,sha256(uuid_send(id)),'networkExperience','标题','私有正文',1,'takenDown',$3,$3,0,'[]' FROM
            (SELECT CASE WHEN i=1 THEN $4 ELSE gen_random_uuid() END AS id FROM generate_series(1,5) i) keys", vec![app.id().as_uuid().into(), actor.user_id().into(), (NOW + 1).into(), oldest_stale.into()]).await?;
        exec(&stale, "INSERT INTO precision_speed_community_topic_links
            SELECT app_id,id,$2,revision,0,published_at_ms FROM precision_speed_community_text_posts
            WHERE app_id=$1 AND state='takenDown' AND published_at_ms=$3", vec![app.id().as_uuid().into(), topic.into(), (NOW + 1).into()]).await?;
        exec(&stale, "UPDATE precision_speed_community_topic_names SET public_post_count=0,last_published_at_ms=NULL WHERE app_id=$1 AND id=$2", vec![app.id().as_uuid().into(), topic.into()]).await?;
        stale.commit().await?;
        let first = topic_feed(db, viewer, topic, NOW + 1, 1, None).await.unwrap();
        assert_eq!(first.topic.public_post_count, 0);
        assert!(first.page.items.is_empty());
        let token = first.page.next_cursor.as_deref().unwrap();
        let scan = PageScope::Topic(topic).scan(NOW + 1, 1, Some(token)).unwrap();
        let Position(ms, id) = scan.after.unwrap();
        assert_eq!((ms, id), (NOW + 1, oldest_stale));
        let next = topic_feed(db, viewer, topic, NOW + 1, 1, Some(token)).await.unwrap();
        assert_eq!(next.page.items.len(), 1);
        assert_eq!(ids(&next.page.items[0].topics), ["聚合话题"]);
        db.execute_unprepared("ALTER TABLE precision_speed_community_text_profiles RENAME TO unavailable_profiles").await?;
        assert!(matches!(topic_feed(db, viewer, topic, NOW + 1, 1, Some(token)).await, Err(PublicReadError::Post(Error::Storage))));
        db.execute_unprepared("DROP TABLE precision_speed_community_topic_links").await?;
        assert!(matches!(topic_feed(db, viewer, topic, NOW + 1, 1, None).await, Err(PublicReadError::Topics(ReadError::Db(_)))));
        assert!(matches!(search(db, app.id(), "&", 1).await, Err(ReadError::Query(_))));
        writer.close().await?;
        measured.close().await?;
        Ok(())
    }).await
}
