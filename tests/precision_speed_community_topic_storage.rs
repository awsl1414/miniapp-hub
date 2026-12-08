mod common;
#[path = "common/lock_order.rs"]
mod lock_order;
#[path = "fixtures/precision_speed/topic_storage_migrations.rs"]
mod migrations;

use common::db::Scope;
use migration::MigratorTrait;
use migrations::{BeforeTopics, ThroughSubmissions};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, QueryResult,
    Statement, TransactionTrait, Value, prelude::Uuid,
};

use miniapp_hub::platform;
use platform::applications::AppId;

#[path = "fixtures/precision_speed/topic_storage_models.rs"]
mod models;
#[path = "../src/miniapps/precision_speed/community/topics/mod.rs"]
#[allow(dead_code, unused_imports)]
mod topics;

use topics::{SelectionInput as Input, storage::*, validate_selections};

fn sql(statement: &str, params: Vec<Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, statement, params)
}

async fn exec(db: &impl ConnectionTrait, statement: &str, params: Vec<Value>) -> Result<(), DbErr> {
    db.execute_raw(sql(statement, params)).await.map(|_| ())
}

async fn row(db: &impl ConnectionTrait, statement: &str, params: Vec<Value>) -> QueryResult {
    db.query_one_raw(sql(statement, params))
        .await
        .unwrap()
        .unwrap()
}

async fn seed_app(db: &DatabaseConnection, name: &str) -> (AppId, Uuid) {
    let app = Uuid::new_v4();
    let user = Uuid::new_v4();
    exec(
        db,
        "INSERT INTO miniapp_applications VALUES ($1,$2,$2)",
        vec![app.into(), name.into()],
    )
    .await
    .unwrap();
    exec(
        db,
        "INSERT INTO miniapp_identities (app_id,id,open_id) VALUES ($1,$2,'synthetic')",
        vec![app.into(), user.into()],
    )
    .await
    .unwrap();
    exec(
        db,
        "INSERT INTO precision_speed_community_text_profiles VALUES ($1,$2,'测试昵称')",
        vec![app.into(), user.into()],
    )
    .await
    .unwrap();
    (AppId::new(app).unwrap(), user)
}

async fn seed_post(
    db: &DatabaseConnection,
    actor: (AppId, Uuid),
    published: bool,
    time: i64,
) -> PostVersion {
    let post_id = Uuid::new_v4();
    exec(db, "INSERT INTO precision_speed_community_text_posts
        (app_id,id,user_id,draft_id,draft_digest,category,title,body,revision,state,submitted_at_ms,published_at_ms,reply_count,review_fields)
        VALUES ($1,$2,$3,$4,sha256(uuid_send($2)), 'experience','标题','正文',1,$5,$6,$7,0,'[]')",
        vec![actor.0.as_uuid().into(), post_id.into(), actor.1.into(), post_id.to_string().into(),
            (if published { "published" } else { "reviewUnavailable" }).into(), time.into(), published.then_some(time).into()],
    ).await.unwrap();
    PostVersion {
        app: actor.0,
        post_id,
        revision: 1,
    }
}

async fn lock_post(tx: &DatabaseTransaction, version: PostVersion) {
    row(tx, "SELECT id FROM precision_speed_community_text_posts WHERE app_id=$1 AND id=$2 AND revision=$3 FOR UPDATE",
        vec![version.app.as_uuid().into(), version.post_id.into(), version.revision.into()]).await;
}

async fn prepare(
    db: &DatabaseConnection,
    version: PostVersion,
    input: &[Input<'_>],
) -> PreparedSelections {
    prepare_selections(db, version, &validate_selections(input).unwrap())
        .await
        .unwrap()
}

async fn publish(tx: &DatabaseTransaction, version: PostVersion, time: i64) -> Result<(), Error> {
    lock_post(tx, version).await;
    exec(tx, "UPDATE precision_speed_community_text_posts SET state='published', published_at_ms=$3 WHERE app_id=$1 AND id=$2",
        vec![version.app.as_uuid().into(), version.post_id.into(), time.into()]).await?;
    link_published_in(tx, version, time).await
}

async fn effects(db: &DatabaseConnection) -> (i64, i64, i64) {
    let r = row(
        db,
        "SELECT (SELECT count(*) FROM precision_speed_community_topic_snapshots),
        (SELECT count(*) FROM precision_speed_community_topic_links),
        (SELECT count(*) FROM precision_speed_community_topic_names)",
        vec![],
    )
    .await;
    (
        r.try_get_by_index(0).unwrap(),
        r.try_get_by_index(1).unwrap(),
        r.try_get_by_index(2).unwrap(),
    )
}

async fn topic(db: &DatabaseConnection, app: AppId, key: &str) -> (Uuid, String, i64, Option<i64>) {
    let r = row(
        db,
        "SELECT id, display_name, public_post_count, last_published_at_ms
        FROM precision_speed_community_topic_names WHERE app_id=$1 AND normalized_name=$2",
        vec![app.as_uuid().into(), key.into()],
    )
    .await;
    (
        r.try_get_by_index(0).unwrap(),
        r.try_get_by_index(1).unwrap(),
        r.try_get_by_index(2).unwrap(),
        r.try_get_by_index(3).unwrap(),
    )
}

#[tokio::test]
async fn isolated_empty_database_constraints_and_transactions() {
    Scope::run_with::<ThroughSubmissions, _>(exercise_storage)
        .await
        .unwrap();
}

async fn exercise_storage(scope: &Scope) -> loco_rs::Result<()> {
    let db = scope.db().clone();
    let a = seed_app(&db, "storage-a").await;
    let b = seed_app(&db, "storage-b").await;
    let p1 = seed_post(&db, a, false, 10).await;
    let p2 = seed_post(&db, a, false, 20).await;
    let foreign = seed_post(&db, b, false, 10).await;
    let empty = seed_post(&db, a, false, 10).await;
    assert!(matches!(
        load_approved_snapshot(&db, empty).await,
        Err(Error::MissingSnapshot)
    ));
    let tx = db.begin().await.unwrap();
    lock_post(&tx, empty).await;
    assert!(matches!(
        link_published_in(&tx, empty, 10).await,
        Err(Error::MissingSnapshot)
    ));
    tx.rollback().await.unwrap();
    let tx = db.begin().await.unwrap();
    lock_post(&tx, empty).await;
    freeze_approved_in(&tx, &prepare(&db, empty, &[]).await)
        .await
        .unwrap();
    assert_eq!(effects(&db).await, (0, 0, 0));
    tx.commit().await.unwrap();
    assert!(load_approved_snapshot(&db, empty).await.unwrap().is_empty());
    let tx = db.begin().await.unwrap();
    publish(&tx, empty, 10).await.unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        load_approved_snapshot(
            &db,
            PostVersion {
                revision: 2,
                ..empty
            }
        )
        .await,
        Err(Error::MissingSnapshot)
    ));
    assert_eq!(effects(&db).await, (1, 0, 0));
    let change_revision = "UPDATE precision_speed_community_text_posts SET revision=2 WHERE id=$1";
    assert_db_code(
        exec(&db, change_revision, vec![empty.post_id.into()])
            .await
            .unwrap_err(),
        "23503",
    );
    let tx = db.begin().await.unwrap();
    lock_post(&tx, empty).await;
    clear_snapshot_in(&tx, empty).await.unwrap();
    exec(&tx, change_revision, vec![empty.post_id.into()])
        .await
        .unwrap();
    assert!(matches!(
        load_approved_snapshot(
            &tx,
            PostVersion {
                revision: 2,
                ..empty
            }
        )
        .await,
        Err(Error::MissingSnapshot)
    ));
    tx.rollback().await.unwrap();
    assert!(load_approved_snapshot(&db, empty).await.unwrap().is_empty());

    let first = prepare(
        &db,
        p1,
        &[
            Input::Name("Zulu"),
            Input::Name("ZULU"),
            Input::Name("Alpha"),
        ],
    )
    .await;
    let second = prepare(&db, p2, &[Input::Name("ALPHA"), Input::Name("ZULU")]).await;
    assert_eq!(
        first.new_names_for_review().collect::<Vec<_>>(),
        [(0, "Zulu"), (2, "Alpha")]
    );
    for (version, prepared) in [(p1, first), (p2, second)] {
        let tx = db.begin().await.unwrap();
        lock_post(&tx, version).await;
        freeze_approved_in(&tx, &prepared).await.unwrap();
        tx.commit().await.unwrap();
    }
    assert_eq!(effects(&db).await, (3, 0, 0));
    let second_frozen = load_approved_snapshot(&db, p2).await.unwrap();
    assert_eq!(second_frozen[0].display, "ALPHA");
    let rolled_back = db.begin().await.unwrap();
    publish(&rolled_back, p1, 10).await.unwrap();
    assert_eq!(effects(&db).await, (3, 0, 0));
    rolled_back.rollback().await.unwrap();
    assert_eq!(effects(&db).await, (3, 0, 0));
    let t1 = db.begin().await.unwrap();
    publish(&t1, p1, 10).await.unwrap();
    assert_eq!(effects(&db).await, (3, 0, 0));
    let peer = scope.reconnect().await?;
    let observer = scope.reconnect().await?;
    let t2 = peer.begin().await.unwrap();
    let waiter = row(&t2, "SELECT pg_backend_pid()", vec![])
        .await
        .try_get_by_index::<i32>(0)
        .unwrap();
    let confirm_contention = async {
        let blocked = lock_order::wait_for_blocker(
            &observer,
            &t1,
            "INSERT INTO precision_speed_community_topic_names",
        )
        .await;
        assert_eq!(blocked, waiter);
        t1.commit().await.unwrap();
    };
    let (competing, ()) = tokio::join!(publish(&t2, p2, 20), confirm_contention);
    competing.unwrap();
    t2.commit().await.unwrap();
    peer.close().await?;
    observer.close().await?;
    assert_eq!(effects(&db).await, (3, 4, 2));
    assert_eq!(
        load_approved_snapshot(&db, p2).await.unwrap(),
        second_frozen
    );
    let (alpha, name, count, recent) = topic(&db, a.0, "alpha").await;
    assert_eq!((name.as_str(), count, recent), ("Alpha", 2, Some(20)));
    let retry = db.begin().await.unwrap();
    let Err(Error::Db(error)) = publish(&retry, p1, 10).await else {
        panic!("重复链接必须失败");
    };
    assert_db_code(error, "23505");
    retry.rollback().await.unwrap();
    assert_eq!(
        topic(&db, a.0, "alpha").await,
        (alpha, "Alpha".into(), 2, Some(20))
    );
    let positions = row(&db, "SELECT array_agg(position ORDER BY position) FROM precision_speed_community_topic_links WHERE post_id=$1", vec![p1.post_id.into()]).await;
    assert_eq!(positions.try_get_by_index::<Vec<i32>>(0).unwrap(), [0, 2]);

    let shared_id = alpha.to_string();
    assert!(matches!(
        prepare_selections(
            &db,
            foreign,
            &validate_selections(&[Input::Name("alpha"), Input::Id(&shared_id)]).unwrap()
        )
        .await,
        Err(Error::UnknownTopic(1))
    ));
    let same = seed_post(&db, a, false, 10).await;
    let by_id = prepare(&db, same, &[Input::Name("ALPHA"), Input::Id(&shared_id)]).await;
    assert_eq!(by_id.new_names_for_review().count(), 0);
    let tx = db.begin().await.unwrap();
    lock_post(&tx, same).await;
    freeze_approved_in(&tx, &by_id).await.unwrap();
    assert_eq!(load_approved_snapshot(&tx, same).await.unwrap().len(), 1);
    exec(&tx, "UPDATE precision_speed_community_topic_snapshots SET reviewed_choices = '[{}]' WHERE post_id = $1", vec![same.post_id.into()]).await.unwrap();
    assert!(matches!(
        load_approved_snapshot(&tx, same).await,
        Err(Error::InvalidSnapshot)
    ));
    tx.rollback().await.unwrap();
    assert!(matches!(
        load_approved_snapshot(&db, same).await,
        Err(Error::MissingSnapshot)
    ));

    for (app, post, revision, pos, expected) in [
        (b.0, foreign.post_id, 1_i64, 1, "23503"),
        (a.0, foreign.post_id, 1, 1, "23503"),
        (a.0, empty.post_id, 2, 1, "23503"),
        (a.0, empty.post_id, 1, 5, "23514"),
    ] {
        let err = exec(
            &db,
            "INSERT INTO precision_speed_community_topic_links VALUES ($1,$2,$3,$4,$5,10)",
            vec![
                app.as_uuid().into(),
                post.into(),
                alpha.into(),
                revision.into(),
                pos.into(),
            ],
        )
        .await
        .unwrap_err();
        assert_db_code(err, expected);
    }
    let tx = db.begin().await.unwrap();
    lock_post(&tx, p2).await;
    unlink_in(&tx, p2).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        topic(&db, a.0, "alpha").await,
        (alpha, "Alpha".into(), 2, Some(20))
    );
    for (version, expected) in [(p2, (1, Some(10))), (p1, (0, None))] {
        let tx = db.begin().await.unwrap();
        lock_post(&tx, version).await;
        unlink_in(&tx, version).await.unwrap();
        clear_snapshot_in(&tx, version).await.unwrap();
        exec(
            &tx,
            "UPDATE precision_speed_community_text_posts SET state='deleted' WHERE id=$1",
            vec![version.post_id.into()],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            topic(&db, a.0, "alpha").await,
            (alpha, "Alpha".into(), expected.0, expected.1)
        );
    }
    let err = exec(
        &db,
        "UPDATE precision_speed_community_topic_names SET public_post_count=-1 WHERE id=$1",
        vec![alpha.into()],
    )
    .await
    .unwrap_err();
    assert_db_code(err, "23514");
    assert_eq!(effects(&db).await, (1, 0, 2));
    Ok(())
}

fn assert_db_code(err: DbErr, expected: &str) {
    let (DbErr::Exec(sea_orm::RuntimeErr::SqlxError(driver))
    | DbErr::Query(sea_orm::RuntimeErr::SqlxError(driver))) = err
    else {
        panic!("{err:?}");
    };
    let sea_orm::sqlx::Error::Database(err) = driver.as_ref() else {
        panic!("{driver:?}");
    };
    assert_eq!(err.code().as_deref(), Some(expected));
}

#[tokio::test]
async fn forward_preserves_old_posts_without_inventing_evidence() {
    Scope::run_with::<BeforeTopics, _>(exercise_forward)
        .await
        .unwrap();
}

async fn exercise_forward(scope: &Scope) -> loco_rs::Result<()> {
    let db = scope.db();
    let applied = BeforeTopics::get_applied_migrations(db).await?;
    assert_eq!(
        applied.last().unwrap().name(),
        "m20261130_112725_precision_speed_community_text_no_pending"
    );
    let app = seed_app(db, "storage-forward").await;
    let old = seed_post(db, app, true, 10).await;
    ThroughSubmissions::up(db, Some(3)).await?;
    assert_eq!(effects(db).await, (0, 0, 0));
    assert!(matches!(
        load_approved_snapshot(db, old).await,
        Err(Error::MissingSnapshot)
    ));
    assert_eq!(
        row(
            db,
            "SELECT state FROM precision_speed_community_text_posts WHERE id=$1",
            vec![old.post_id.into()]
        )
        .await
        .try_get_by_index::<String>(0)
        .unwrap(),
        "published"
    );
    let tx = db.begin().await.unwrap();
    lock_post(&tx, old).await;
    unlink_in(&tx, old).await.unwrap();
    tx.commit().await.unwrap();
    ThroughSubmissions::down(db, Some(3)).await?;
    assert_eq!(
        row(
            db,
            "SELECT count(*) FROM precision_speed_community_text_posts",
            vec![]
        )
        .await
        .try_get_by_index::<i64>(0)
        .unwrap(),
        1
    );
    Ok(())
}
