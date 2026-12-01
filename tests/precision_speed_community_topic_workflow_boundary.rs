mod common;
#[path = "fixtures/precision_speed/topic_storage_migrations.rs"]
mod migrations;
#[path = "fixtures/precision_speed/topic_storage_models.rs"]
mod models;
#[path = "../src/miniapps/precision_speed/community/topics/mod.rs"]
#[allow(dead_code, unused_imports)]
mod topics;

use common::db::Scope;
use migration::{Migrator, MigratorTrait};
use miniapp_hub::platform::{self, applications::AppId};
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait, Value, prelude::Uuid};
use topics::{
    SelectionInput::Name,
    storage::{
        Error, PostVersion, freeze_approved_in, load_approved_snapshot, load_unapproved_snapshot,
        prepare_selections, save_unapproved_in,
    },
    validate_selections,
};

fn sql(query: &str, args: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, query, args)
}

async fn seed_post(db: &impl ConnectionTrait, failed: bool) -> PostVersion {
    let app = Uuid::new_v4();
    let user = Uuid::new_v4();
    let post = Uuid::new_v4();
    let name = app.simple().to_string();
    db.execute_raw(sql(
        "INSERT INTO miniapp_applications VALUES ($1,$2,$2)",
        [app.into(), name.into()],
    ))
    .await
    .unwrap();
    db.execute_raw(sql(
        "INSERT INTO miniapp_identities (app_id,id,open_id) VALUES ($1,$2,'synthetic')",
        [app.into(), user.into()],
    ))
    .await
    .unwrap();
    db.execute_raw(sql(
        "INSERT INTO precision_speed_community_text_profiles VALUES ($1,$2,'测试昵称')",
        [app.into(), user.into()],
    ))
    .await
    .unwrap();
    db.execute_raw(sql(
        "INSERT INTO precision_speed_community_text_posts
            (app_id,id,user_id,draft_id,draft_digest,category,title,body,revision,state,
             submitted_at_ms,published_at_ms,reply_count,review_fields)
         VALUES ($1,$2,$3,'synthetic',sha256(uuid_send($2)), 'networkExperience','标题','正文',1,
                 $4,10,$5,0,$6)",
        [
            app.into(),
            post.into(),
            user.into(),
            (if failed {
                "reviewUnavailable"
            } else {
                "published"
            })
            .into(),
            (!failed).then_some(10_i64).into(),
            (if failed {
                serde_json::json!(["body"])
            } else {
                serde_json::json!([])
            })
            .into(),
        ],
    ))
    .await
    .unwrap();
    PostVersion {
        app: AppId::new(app).unwrap(),
        post_id: post,
        revision: 1,
    }
}

#[tokio::test]
async fn actual_r7_upgrade_preserves_legacy_without_approved_topic_evidence() {
    Scope::run_with::<migrations::BeforeTopics, _>(async |scope| {
        let db = scope.db();
        let published = seed_post(db, false).await;
        let failed = seed_post(db, true).await;
        let names = migrations::ThroughSubmissions::migrations();
        let tail = names
            .iter()
            .rev()
            .take(5)
            .map(|migration| migration.name())
            .collect::<Vec<_>>();
        assert_eq!(
            tail,
            [
                "m20261201_023912_precision_speed_community_topic_submissions",
                "m20261201_020856_precision_speed_publication_facts",
                "m20261201_020019_precision_speed_community_topics",
                "m20261130_112725_precision_speed_community_text_no_pending",
                "m20261130_120425_miniapp_trusted_job_clean",
            ]
        );
        assert_eq!(
            Migrator::get_applied_migrations(db).await?.len() + 3,
            names.len()
        );
        migrations::ThroughTopics::up(db, Some(1)).await?;
        let approved = seed_post(db, false).await;
        db.execute_raw(sql(
            "INSERT INTO precision_speed_community_topic_snapshots VALUES ($1,$2,1,'[]')",
            [approved.app.as_uuid().into(), approved.post_id.into()],
        ))
        .await?;
        migrations::ThroughSubmissions::up(db, Some(2)).await?;
        assert!(
            load_approved_snapshot(db, approved)
                .await
                .unwrap()
                .is_empty()
        );
        let applied = migrations::ThroughSubmissions::get_applied_migrations(db).await?;
        assert_eq!(applied.len(), names.len());
        assert_eq!(applied.last().unwrap().name(), tail[0]);
        for post in [published, failed] {
            assert!(matches!(
                load_approved_snapshot(db, post).await,
                Err(Error::MissingSnapshot)
            ));
            assert!(matches!(
                load_unapproved_snapshot(db, post).await,
                Err(Error::MissingSnapshot)
            ));
        }
        let states = db
            .query_all_raw(sql(
                "SELECT state,revision FROM precision_speed_community_text_posts ORDER BY state",
                [],
            ))
            .await?;
        assert_eq!(
            states
                .iter()
                .map(|row| (
                    row.try_get_by_index::<String>(0).unwrap(),
                    row.try_get_by_index::<i64>(1).unwrap(),
                ))
                .collect::<Vec<_>>(),
            [
                ("published".into(), 1),
                ("published".into(), 1),
                ("reviewUnavailable".into(), 1)
            ]
        );
        let err = db
            .execute_raw(sql(
                "UPDATE precision_speed_community_text_posts SET state='pending' WHERE id=$1",
                [failed.post_id.into()],
            ))
            .await
            .unwrap_err();
        let sea_orm::DbErr::Exec(sea_orm::RuntimeErr::SqlxError(err)) = err else {
            panic!("{err:?}");
        };
        assert_eq!(
            err.as_database_error().unwrap().constraint(),
            Some("ps_community_text_posts_no_pending")
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn unapproved_input_is_durable_without_becoming_approval() {
    Scope::run_with::<migrations::ThroughSubmissions, _>(async |scope| {
        let db = scope.db();
        let post = seed_post(db, true).await;
        let first =
            validate_selections(&[Name("Cafe\u{301}"), Name("CAFÉ"), Name("宽带")]).unwrap();
        let other = validate_selections(&[Name("Café"), Name("café"), Name("宽带")]).unwrap();
        assert_ne!(first, other);
        let prepared = prepare_selections(db, post, &first).await.unwrap();
        let other = prepare_selections(db, post, &other).await.unwrap();
        assert!(prepared != other);
        assert_eq!(prepared.new_names_for_review().collect::<Vec<_>>(), [(0, "Café"), (2, "宽带")]);
        let tx = db.begin().await?;
        db_lock(&tx, post).await?;
        save_unapproved_in(&tx, &prepared).await.unwrap();
        tx.commit().await?;
        assert!(matches!(load_approved_snapshot(db, post).await, Err(Error::UnapprovedSnapshot)));
        let incompatible = migrations::ThroughSubmissions::down(db, Some(1)).await.unwrap_err();
        assert_constraint(incompatible, "ps_topic_snapshot_legacy_only");
        let ledger = migrations::ThroughSubmissions::get_applied_migrations(db).await?;
        assert_eq!(ledger.last().unwrap().name(), "m20261201_023912_precision_speed_community_topic_submissions");
        assert!(load_unapproved_snapshot(db, post).await.unwrap() == prepared);
        for submitted in [None, Some(serde_json::json!({})), Some(serde_json::json!([0, 1, 2, 3, 4, 5]))] {
            let error = db.execute_raw(sql(
                "UPDATE precision_speed_community_topic_snapshots
                 SET submitted_choices_v1=$2 WHERE post_id=$1",
                [post.post_id.into(), submitted.into()],
            )).await.unwrap_err();
            assert_constraint(error, "ps_topic_snapshot_evidence");
        }
        db.execute_raw(sql(
            "INSERT INTO precision_speed_community_topic_names
             (app_id,id,normalized_name,display_name,public_post_count)
             VALUES ($1,$2,'café','CAFÉ',0)",
            [post.app.as_uuid().into(), Uuid::new_v4().into()],
        ))
        .await?;
        let same_input = validate_selections(&[Name("Café"), Name("CAFÉ"), Name("宽带")]).unwrap();
        let next = PostVersion { revision: 2, ..post };
        let prepared_again = prepare_selections(db, next, &same_input).await.unwrap();
        assert_eq!(
            prepared_again.new_names_for_review().collect::<Vec<_>>(),
            [(2, "宽带")]
        );
        let original = load_unapproved_snapshot(db, post).await.unwrap();
        assert!(original == prepared);
        assert_eq!(original.new_names_for_review().collect::<Vec<_>>(), [(0, "Café"), (2, "宽带")]);
        assert!(!original.fixes_rejected_name(0, &prepared_again).unwrap());
        let replay = original.for_revision(next).unwrap();
        assert_eq!(replay.new_names_for_review().collect::<Vec<_>>(), [(0, "Café"), (2, "宽带")]);
        let clear = prepare_selections(db, next, &[]).await.unwrap();
        assert!(original.fixes_rejected_name(0, &clear).unwrap());
        let foreign = seed_post(db, true).await;
        let wrong_app = PostVersion { app: foreign.app, ..next };
        assert!(matches!(original.for_revision(wrong_app), Err(Error::InvalidSnapshot)));
        let foreign_clear = prepare_selections(db, wrong_app, &[]).await.unwrap();
        assert!(matches!(original.fixes_rejected_name(0, &foreign_clear), Err(Error::InvalidSnapshot)));

        let bad = db.begin().await?;
        bad.execute_raw(sql("UPDATE precision_speed_community_topic_snapshots SET submitted_choices_v1='[{}]' WHERE post_id=$1", [post.post_id.into()])).await?;
        assert!(matches!(load_unapproved_snapshot(&bad, post).await, Err(Error::InvalidSnapshot)));
        assert!(matches!(load_approved_snapshot(&bad, post).await, Err(Error::InvalidSnapshot)));
        bad.rollback().await?;
        let empty_post = seed_post(db, false).await;
        let tx = db.begin().await?;
        db_lock(&tx, empty_post).await?;
        freeze_approved_in(&tx, &prepare_selections(db, empty_post, &[]).await.unwrap()).await.unwrap();
        tx.commit().await?;
        assert!(load_approved_snapshot(db, empty_post).await.unwrap().is_empty());
        assert!(matches!(load_unapproved_snapshot(db, empty_post).await, Err(Error::InvalidSnapshot)));
        let bad = db.begin().await?;
        bad.execute_raw(sql(
            "UPDATE precision_speed_community_topic_snapshots
             SET reviewed_choices='[{\"position\":0,\"key\":\"other\",\"display\":\"Other\",\"source\":\"NewName\"}]'
             WHERE post_id=$1",
            [empty_post.post_id.into()],
        )).await?;
        assert!(matches!(load_approved_snapshot(&bad, empty_post).await, Err(Error::InvalidSnapshot)));
        bad.rollback().await?;
        assert!(load_approved_snapshot(db, empty_post).await.unwrap().is_empty());
        Ok(())
    })
    .await
    .unwrap();
}

fn assert_constraint(error: sea_orm::DbErr, name: &str) {
    let sea_orm::DbErr::Exec(sea_orm::RuntimeErr::SqlxError(error)) = error else {
        panic!("{error:?}");
    };
    let error = error.as_database_error().unwrap();
    assert_eq!(error.code().as_deref(), Some("23514"));
    assert_eq!(error.constraint(), Some(name));
}

async fn db_lock(
    db: &sea_orm::DatabaseTransaction,
    post: PostVersion,
) -> Result<(), sea_orm::DbErr> {
    assert!(db.query_one_raw(sql(
        "SELECT id FROM precision_speed_community_text_posts WHERE app_id=$1 AND id=$2 AND revision=$3 FOR UPDATE",
        [post.app.as_uuid().into(), post.post_id.into(), post.revision.into()],
    )).await?.is_some());
    Ok(())
}
