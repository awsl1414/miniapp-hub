use loco_rs::Result;
use sea_orm::{ConnectionTrait, prelude::Uuid};

use miniapp_hub::platform;

#[path = "common/db.rs"]
mod db;
#[path = "fixtures/precision_speed/topic_query_fixture.rs"]
mod fixture;
#[path = "fixtures/precision_speed/topic_storage_models.rs"]
mod models;
#[path = "../src/miniapps/precision_speed/community/topics/mod.rs"]
#[allow(dead_code, unused_imports)]
mod topics;

use db::Scope;
use fixture::{QueryMigrator, app, bulk_posts, bulk_topics, link, plans, post, topic};
use topics::reads::{Position, PublicPostKey, ReadError, ReadSnapshot, search};

#[tokio::test]
async fn lexical_search_literal_order_budget_and_application_scope() -> Result<()> {
    Scope::run_with::<QueryMigrator, _>(async |scope| {
        let db = scope.db();
        let (a, _) = app(db, "query-search-a").await?;
        let (b, _) = app(db, "query-search-b").await?;
        let exact = topic(db, a, "É-t", 1, 8).await?;
        for (name, count, time) in [
            ("é-t字", 1, 10),
            ("é-ta", 1, 20),
            ("字é-t", 1, 30),
            ("aé-t", 1, 40),
            ("é-t隐藏", 0, 50),
            ("éxt", 1, 60),
            ("za", 1, 70),
            ("za字", 1, 90),
        ] {
            topic(db, a, name, count, time).await?;
        }
        let foreign = topic(db, b, "é-t", 5, 900).await?;
        let result = search(db, a, "　# E\u{301}-T　", 20).await.unwrap();
        assert_eq!(result.exact_topic_id, Some(exact));
        assert_eq!(
            result
                .items
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            ["É-t", "é-ta", "é-t字", "aé-t", "字é-t"]
        );
        assert_eq!(
            search(db, b, "É-T", 20).await.unwrap().exact_topic_id,
            Some(foreign)
        );
        assert_eq!(
            search(db, a, " # ", 2)
                .await
                .unwrap()
                .items
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            ["za字", "za"]
        );
        for input in ["%", "_", "a\\b", "' OR 1=1 --"] {
            assert!(matches!(
                search(db, a, input, 20).await,
                Err(ReadError::Query(_))
            ));
        }
        // 搜索与分页共用 1–50 上限；51 才是越界。
        assert!(matches!(search(db, a, "", 51).await, Err(ReadError::Limit)));
        assert!(matches!(search(db, a, "", 0).await, Err(ReadError::Limit)));
        assert!(search(db, a, "空", 20).await.unwrap().items.is_empty());

        let (c, _) = app(db, "query-budget").await?;
        bulk_topics(db, c, "a", 399).await?;
        topic(db, c, "字中", 1, 0).await?;
        assert!(search(db, c, "无", 20).await.unwrap().items.is_empty());
        assert_eq!(search(db, c, "中", 20).await.unwrap().items.len(), 1);
        topic(db, c, "字末", 1, 0).await?;
        assert!(matches!(
            search(db, c, "无", 20).await,
            Err(ReadError::SearchBudget)
        ));
        assert!(matches!(
            search(db, c, "中", 20).await,
            Err(ReadError::SearchBudget)
        ));
        assert_eq!(search(db, c, "中", 1).await.unwrap().items[0].name, "字中");
        assert_eq!(search(db, c, "a", 20).await.unwrap().items.len(), 20);
        let (d, _) = app(db, "query-budget-split").await?;
        bulk_topics(db, d, "a", 200).await?;
        bulk_topics(db, d, "z", 200).await?;
        assert!(search(db, d, "m", 20).await.unwrap().items.is_empty());
        let exact = topic(db, d, "中台", 1, 0).await?;
        topic(db, d, "zz", 1, 0).await?;
        assert!(matches!(
            search(db, d, "m", 20).await,
            Err(ReadError::SearchBudget)
        ));
        assert_eq!(
            search(db, d, "中台", 1).await.unwrap().exact_topic_id,
            Some(exact)
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn page_counts_candidates_and_only_exposes_current_public_posts() -> Result<()> {
    Scope::run_with::<QueryMigrator, _>(async |scope| {
        let db = scope.db();
        let a = app(db, "query-feed-a").await?;
        let b = app(db, "query-feed-b").await?;
        let grouped = topic(db, a.0, "聚合", 3, 10).await?;
        let empty = topic(db, a.0, "零帖", 0, 0).await?;
        let extra1 = topic(db, a.0, "先显示", 1, 10).await?;
        let extra2 = topic(db, a.0, "末显示", 1, 10).await?;
        let foreign_topic = topic(db, b.0, "聚合", 1, 10).await?;
        let foreign_post = post(db, b, 91, 10, "published", "experience").await?;
        link(db, b.0, foreign_post, foreign_topic, 0).await?;
        let p1 = post(db, a, 1, 10, "published", "broadbandPlan").await?;
        let p2 = post(db, a, 2, 10, "published", "networkExperience").await?;
        let old = post(db, a, 3, 10, "published", "experience").await?;
        let future = post(db, a, 4, 12, "published", "experience").await?;
        link(db, a.0, future, grouped, 0).await?;
        link(db, a.0, p1, grouped, 0).await?;
        link(db, a.0, p2, grouped, 2).await?;
        link(db, a.0, p2, extra2, 4).await?;
        link(db, a.0, p2, extra1, 0).await?;
        let stale_label = topic(db, a.0, "陈旧标签", 1, 11).await?;
        link(
            db,
            a.0,
            PublicPostKey {
                published_at_ms: 11,
                ..p2
            },
            stale_label,
            3,
        )
        .await?;
        let changed = post(db, a, 15, 10, "published", "experience").await?;
        link(
            db,
            a.0,
            PublicPostKey {
                published_at_ms: 11,
                ..changed
            },
            grouped,
            0,
        )
        .await?;
        let mut hidden = Vec::new();
        for id in 11..15 {
            let key = post(db, a, id, 11, "takenDown", "experience").await?;
            link(db, a.0, key, grouped, 0).await?;
            hidden.push(key);
        }
        let snapshot = ReadSnapshot::begin(db, a.0).await.unwrap();
        let page = snapshot.topic_page(grouped, 11, None, 1).await.unwrap();
        assert_eq!(page.topic.topic_id, grouped);
        assert!(page.posts.is_empty());
        assert_eq!(
            page.next,
            Some(Position {
                published_at_ms: 11,
                post_id: Uuid::from_u128(11)
            })
        );
        assert!(matches!(
            snapshot.topic_page(grouped, 10, page.next, 1).await,
            Err(ReadError::Position)
        ));
        assert!(matches!(
            snapshot.topic_page(grouped, 11, None, 51).await,
            Err(ReadError::Limit)
        ));
        let second = snapshot
            .topic_page(grouped, 11, page.next, 1)
            .await
            .unwrap();
        assert_eq!(second.posts[0].0, p2);
        let labels = second.posts.into_iter().next().unwrap().1;
        assert_eq!(labels.summary().0.len(), 2);
        assert_eq!(labels.summary().1, 1);
        assert_eq!(
            labels
                .into_detail()
                .iter()
                .map(|t| t.topic_id)
                .collect::<Vec<_>>(),
            [extra1, grouped, extra2]
        );
        let third = snapshot
            .topic_page(grouped, 11, second.next, 1)
            .await
            .unwrap();
        assert_eq!(third.posts[0].0, p1);
        assert!(third.next.is_none());
        let zero = snapshot.topic_page(empty, 11, None, 20).await.unwrap();
        assert_eq!(zero.topic.public_post_count, 0);
        assert!(zero.posts.is_empty() && zero.next.is_none());
        for id in [foreign_topic, Uuid::new_v4()] {
            assert!(matches!(
                snapshot.topic_page(id, 11, None, 20).await,
                Err(ReadError::UnknownTopic)
            ));
        }
        let mut keys = vec![
            foreign_post,
            old,
            p1,
            p2,
            PublicPostKey { revision: 2, ..p2 },
            PublicPostKey {
                published_at_ms: 11,
                ..changed
            },
        ];
        keys.extend(hidden);
        let mut labels = snapshot.public_topics(&keys).await.unwrap();
        assert_eq!(labels.len(), 3);
        assert!(labels.remove(&old).unwrap().into_detail().is_empty());
        assert_eq!(labels.remove(&p2).unwrap().into_detail().len(), 3);
        snapshot.finish().await.unwrap();
        Ok(())
    })
    .await
}

#[tokio::test]
async fn snapshot_survives_concurrent_unpublish_but_new_reads_see_it() -> Result<()> {
    Scope::run_with::<QueryMigrator, _>(async |scope| {
        let db = scope.db();
        let actor = app(db, "query-snapshot").await?;
        let id = topic(db, actor.0, "话题", 1, 10).await?;
        let key = post(db, actor, 1, 10, "published", "experience").await?;
        link(db, actor.0, key, id, 0).await?;
        let snapshot = ReadSnapshot::begin(db, actor.0).await.unwrap();
        let row = snapshot.connection().query_one_raw(sea_orm::Statement::from_string(
            sea_orm::DbBackend::Postgres, "SELECT current_setting('transaction_isolation'), current_setting('transaction_read_only')",
        )).await?.unwrap();
        assert_eq!(row.try_get_by_index::<String>(0)?, "repeatable read");
        assert_eq!(row.try_get_by_index::<String>(1)?, "on");
        let before = snapshot.topic_page(id, 10, None, 20).await.unwrap();
        assert_eq!(before.topic.public_post_count, 1);
        assert_eq!(before.posts[0].0, key);
        let writer = scope.reconnect().await?;
        let tx = sea_orm::TransactionTrait::begin(&writer).await?;
        tx.execute_unprepared("
            DELETE FROM precision_speed_community_topic_links;
            UPDATE precision_speed_community_text_posts SET state='takenDown';
            UPDATE precision_speed_community_topic_names SET public_post_count=0,last_published_at_ms=NULL;").await?;
        tx.commit().await?;
        writer.close().await?;
        let same = snapshot.topic_page(id, 10, None, 20).await.unwrap();
        assert_eq!(same.topic.public_post_count, 1);
        assert_eq!(same.posts[0].0, key);
        assert_eq!(same.posts.into_iter().next().unwrap().1.into_detail()[0].topic_id, id);
        assert_eq!(snapshot.public_topics(&[key]).await.unwrap().len(), 1);
        snapshot.finish().await.unwrap();
        let fresh = ReadSnapshot::begin(db, actor.0).await.unwrap();
        assert!(fresh.public_topics(&[key]).await.unwrap().is_empty());
        let page = fresh.topic_page(id, 10, None, 20).await.unwrap();
        assert_eq!(page.topic.public_post_count, 0);
        assert!(page.posts.is_empty());
        fresh.finish().await.unwrap();
        db.execute_unprepared("DROP TABLE precision_speed_community_topic_links; DROP TABLE precision_speed_community_topic_names;").await?;
        assert!(matches!(search(db, actor.0, "", 20).await, Err(ReadError::Db(_))));
        let broken = ReadSnapshot::begin(db, actor.0).await.unwrap();
        assert!(matches!(broken.topic_page(id, 10, None, 20).await, Err(ReadError::Db(_))));
        Ok(())
    }).await
}

#[tokio::test]
async fn indexed_plans_stop_at_candidate_limits() -> Result<()> {
    Scope::run_with::<QueryMigrator, _>(async |scope| {
        let db = scope.db();
        let a = app(db, "query-plans-a").await?;
        let b = app(db, "query-plans-b").await?;
        let feed = topic(db, a.0, "za", 5001, 5000).await?;
        topic(db, a.0, "za字", 1, 10).await?;
        bulk_topics(db, a.0, "a", 5000).await?;
        bulk_topics(db, a.0, "zz", 5000).await?;
        bulk_topics(db, b.0, "za", 5000).await?;
        bulk_posts(db, a, feed, 5000).await?;
        let key = post(db, a, 1, 4, "published", "experience").await?;
        link(db, a.0, key, feed, 0).await?;
        db.execute_unprepared(
            "ANALYZE precision_speed_community_topic_names;
            ANALYZE precision_speed_community_topic_links;
            ANALYZE precision_speed_community_text_posts;",
        )
        .await?;
        plans(db, a.0, feed, key).await
    })
    .await
}
