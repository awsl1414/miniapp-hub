use std::{
    future::Future,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use migration::{MigrationTrait, Migrator, MigratorTrait};
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};

use super::*;
use crate::{
    integrations::wechat::media_safety::{TraceId, Uncertainty},
    platform::applications::{Binding, ensure_bindings},
};

#[allow(clippy::duplicate_mod, reason = "内联测试复用专库护栏，不增加应用入口")]
#[path = "../../common/db.rs"]
mod db_guard;

/// 媒体审核之后的迁移（含只向前的社区媒体四笔）拒绝回退，回退只到媒体审核这一笔为止。
struct ThroughMediaReviews;

impl MigratorTrait for ThroughMediaReviews {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = Migrator::migrations();
        let last = migrations
            .iter()
            .position(|migration| migration.name().ends_with("_miniapp_media_reviews"))
            .expect("媒体审核迁移必须登记在标准账本里");
        migrations.truncate(last + 1);
        migrations
    }
}

const TRACE: &str = "Case-Sensitive-fixture-Trace-7_9";

fn app(n: u128) -> AppId {
    AppId::new(Uuid::from_u128(n)).unwrap()
}
fn clock() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}
fn binding(n: u128) -> ImageBinding {
    ImageBinding {
        app: app(n),
        subject: Uuid::from_u128(n + 100),
        attempt: Uuid::new_v4(),
        version: Uuid::new_v4(),
        slot: Uuid::new_v4(),
        purpose: Purpose::Avatar,
        generation: Uuid::new_v4(),
        digest: [42; 32],
    }
}

async fn isolated<F: Future<Output = ()> + Send + 'static>(
    test: impl FnOnce(DatabaseConnection) -> F + Send + 'static,
) {
    isolated_with::<Migrator, F>(test).await;
}

/// 回退媒体审核的用例从止于该笔的账本起步：其后的迁移含只向前的社区媒体四笔，不能回退。
async fn isolated_with<M: MigratorTrait, F: Future<Output = ()> + Send + 'static>(
    test: impl FnOnce(DatabaseConnection) -> F + Send + 'static,
) {
    db_guard::Scope::run_with::<M, _>(async |scope| {
            let db = scope.db().clone();
            let apps = [1, 2].map(|n| {
                Binding::new(
                    app(n),
                    format!("media-fixture-{n}"),
                    format!("wxFixtureM1App{n}"),
                )
                .unwrap()
            });
            ensure_bindings(&db, &apps).await.unwrap();
            for n in [1, 2] {
                db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
                "INSERT INTO miniapp_identities (id, app_id, open_id) VALUES ($1,$2,'synthetic')",
                [binding(n).subject.into(),app(n).as_uuid().into()])).await.unwrap();
                db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
                "INSERT INTO miniapp_sessions (id, app_id, user_id, digest, issued_at, expires_at)
                 OVERRIDING SYSTEM VALUE VALUES ($1,$2,$3,$4,clock_timestamp(),clock_timestamp()+interval '1 day')",
                [(n as i64).into(), app(n).as_uuid().into(), binding(n).subject.into(), vec![1_u8;32].into()])).await.unwrap();
            }
            test(db).await;
            Ok(())
        }).await.unwrap();
}

async fn read_text(db: &impl ConnectionTrait, sql: &str) -> String {
    db.query_one_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "value")
        .unwrap()
}

async fn stage(db: &DatabaseConnection, b: ImageBinding) {
    let txn = db.begin().await.unwrap();
    evidence(&txn, b, ImageFormat::Jpeg, 100).await;
    assert!(
        stage_in(
            &txn,
            b,
            ImageFormat::Jpeg,
            100,
            MediaScene::Profile,
            session(b)
        )
        .await
        .unwrap()
    );
    txn.commit().await.unwrap();
}

fn session(b: ImageBinding) -> i64 {
    b.app.as_uuid().as_u128() as i64
}

async fn evidence(txn: &DatabaseTransaction, b: ImageBinding, format: ImageFormat, bytes: i32) {
    let args = [
        b.slot.into(),
        b.app.as_uuid().into(),
        b.subject.into(),
        (b.purpose as i16).into(),
        session(b).into(),
    ];
    txn.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
        "INSERT INTO miniapp_private_files (id,app_id,user_id,purpose,session_id,grant_digest,max_bytes,expires_at)
         VALUES ($1,$2,$3,$4,$5,decode(repeat('ab',32),'hex'),1024,1)", args.clone())).await.unwrap();
    let format = match format {
        ImageFormat::Jpeg => 1_i16,
        ImageFormat::Png => 2,
    };
    txn.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
        "INSERT INTO miniapp_private_file_generations (slot_id,app_id,user_id,purpose,id,is_pair,object_a,length_a,format_a,object_b,length_b,format_b,unbound_until,reap_at)
         SELECT $1,$2,$3,$4,$5,true,$6,$7,$8,$6,1,$8,t,t FROM
         (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint+3600000 AS t) q",
         args.into_iter().take(4).chain([b.generation.into(), b.digest.to_vec().into(), bytes.into(), format.into()]))).await.unwrap();
    txn.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "UPDATE miniapp_private_files SET sealed=$2 WHERE id=$1",
        [b.slot.into(), b.generation.into()],
    ))
    .await
    .unwrap();
}

fn origin() -> ReviewOrigin {
    ReviewOrigin::from_system_config("https://m1-fixture.example.invalid").unwrap()
}

async fn claim(db: &DatabaseConnection, b: ImageBinding) -> SendPermit {
    claim_once(db, b, &origin()).await.unwrap().unwrap()
}

async fn start(db: &DatabaseConnection, b: ImageBinding) {
    stage(db, b).await;
    let _ = claim(db, b).await.into_request();
}

fn accepted(trace: &str) -> Submission {
    Submission::Accepted(TraceId::fixture(trace))
}

async fn accept(db: &DatabaseConnection, b: ImageBinding, trace: &str) {
    assert_eq!(
        record_submission(db, b, accepted(trace)).await,
        Ok(RecordedSubmission::Accepted)
    );
}

async fn push(
    db: &DatabaseConnection,
    n: u128,
    trace: &str,
    verdict: MediaVerdict,
) -> CallbackStore {
    receive_result(db, app(n), trace, verdict, clock()).await
}

async fn publish_in_rollback(db: &DatabaseConnection, b: ImageBinding) -> bool {
    let txn = db.begin().await.unwrap();
    let approved = confirm_publish_in(&txn, b).await.unwrap();
    txn.rollback().await.unwrap();
    approved
}

#[tokio::test]
async fn migration_round_trip_and_rolled_back_domain_version_leave_no_claim() {
    isolated_with::<ThroughMediaReviews, _>(|db| async move {
        let steps = ThroughMediaReviews::migrations()
            .iter()
            .rev()
            .position(|migration| migration.name().ends_with("_miniapp_media_reviews"))
            .unwrap()
            + 1;
        ThroughMediaReviews::down(&db, Some(steps.try_into().unwrap()))
            .await
            .unwrap();
        assert_eq!(
            read_text(
                &db,
                "SELECT (to_regclass('miniapp_media_review_attempts') IS NULL)::text AS value"
            )
            .await,
            "true"
        );
        Migrator::up(&db, None).await.unwrap();
        let old = binding(1);
        let rolled_back = db.begin().await.unwrap();
        assert!(
            stage_in(
                &rolled_back,
                old,
                ImageFormat::Png,
                99,
                MediaScene::Profile,
                session(old)
            )
            .await
            .unwrap()
        );
        rolled_back.rollback().await.unwrap();
        assert!(claim_once(&db, old, &origin()).await.unwrap().is_none());
        stage(&db, old).await;
        let next = binding(1);
        let replace = db.begin().await.unwrap();
        evidence(&replace, next, ImageFormat::Png, 100).await;
        assert!(
            stage_in(
                &replace,
                next,
                ImageFormat::Png,
                100,
                MediaScene::Profile,
                session(next)
            )
            .await
            .unwrap()
        );
        assert!(revoke_in(&replace, old).await.unwrap());
        replace.commit().await.unwrap();
        assert!(claim_once(&db, old, &origin()).await.unwrap().is_none());
        let (_, scene, url) = claim(&db, next).await.into_request().unwrap();
        assert!(matches!(scene, MediaScene::Profile));
        let image = authorize_review_fetch(&db, url.fixture_path_segment(), Some(next))
            .await
            .unwrap()
            .unwrap();
        assert!(image.format == ImageFormat::Png && image.bytes == 100);
    })
    .await;
}

#[tokio::test]
async fn community_staged_has_no_generic_claim_or_transport_permit() {
    isolated(|db| async move {
        let community = ImageBinding { purpose: Purpose::Community, ..binding(1) };
        let avatar = binding(1);
        let tx = db.begin().await.unwrap();
        evidence(&tx, community, ImageFormat::Jpeg, 100).await;
        assert!(stage_in(&tx, community, ImageFormat::Jpeg, 100, MediaScene::Forum, session(community)).await.unwrap());
        tx.commit().await.unwrap();
        stage(&db, avatar).await;
        assert!(store::pending(&db, community.app).await.unwrap() == vec![avatar]);
        assert_eq!(store::claim(&db, community, [23; 32]).await, Ok(None));
        assert!(claim_once(&db, community, &origin()).await.unwrap().is_none());
        for scene in [MediaScene::Forum, MediaScene::Comment, MediaScene::Profile] {
            let ticket = ReviewTicket::issue(community.app).unwrap();
            let rejected = SendPermit { binding: community, scene, url: origin().url_for_ticket(ticket) };
            assert!(rejected.into_request().is_none());
        }
        assert_eq!(read_text(&db, "SELECT count(*)::text AS value FROM miniapp_media_review_attempts WHERE purpose=1 AND scene=3 AND phase='staged' AND intent_at IS NULL AND ticket_digest IS NULL").await, "1");
        assert!(claim(&db, avatar).await.into_request().is_some());
    }).await;
}

#[tokio::test]
async fn early_equivalence_exact_app_and_scope() {
    isolated(|db| async move {
        let (a, b) = (binding(1), binding(2));
        start(&db, a).await;
        start(&db, b).await;
        assert_eq!(
            push(&db, 1, TRACE, MediaVerdict::Pass).await,
            CallbackStore::Durable(ReceiptOutcome::New)
        );
        assert_eq!(
            push(&db, 1, TRACE, MediaVerdict::Pass).await,
            CallbackStore::Durable(ReceiptOutcome::Equivalent)
        );
        assert!(!publish_in_rollback(&db, a).await);
        accept(&db, b, TRACE).await;
        assert!(!publish_in_rollback(&db, b).await);
        accept(&db, a, TRACE).await;
        assert!(publish_in_rollback(&db, a).await);
        assert!(
            !publish_in_rollback(
                &db,
                ImageBinding {
                    version: Uuid::new_v4(),
                    ..a
                }
            )
            .await
        );
        assert!(
            !publish_in_rollback(
                &db,
                ImageBinding {
                    generation: Uuid::new_v4(),
                    ..a
                }
            )
            .await
        );
        assert!(
            !publish_in_rollback(
                &db,
                ImageBinding {
                    digest: [0; 32],
                    ..a
                }
            )
            .await
        );
        let lower = TRACE.to_ascii_lowercase();
        assert_eq!(
            push(&db, 2, &lower, MediaVerdict::Pass).await,
            CallbackStore::Durable(ReceiptOutcome::New)
        );
        assert!(!publish_in_rollback(&db, b).await);
        assert_eq!(
            push(&db, 2, TRACE, MediaVerdict::Review).await,
            CallbackStore::Durable(ReceiptOutcome::New)
        );
        assert!(!publish_in_rollback(&db, b).await);
    })
    .await;
}

#[tokio::test]
async fn ticket_is_repeatable_but_scope_revocation_and_deadline_are_enforced() {
    isolated(|db| async move {
        let a = binding(1);
        let invalid_tx = db.begin().await.unwrap();
        let foreign = ImageBinding { app: app(2), ..a };
        assert_eq!(stage_in(&invalid_tx,foreign,ImageFormat::Png,1,MediaScene::Profile,session(foreign)).await,Err(StateError::Storage));
        invalid_tx.rollback().await.unwrap();
        let invalid_tx = db.begin().await.unwrap();
        assert_eq!(stage_in(&invalid_tx,a,ImageFormat::Png,10_000_001,MediaScene::Profile,session(a)).await,Err(StateError::InvalidBinding));
        invalid_tx.rollback().await.unwrap();
        stage(&db,a).await;
        let (scope,_,url) = claim(&db,a).await.into_request().unwrap();
        assert!(scope == a);
        let ticket = url.fixture_path_segment();
        for _ in 0..2 {
            let image = authorize_review_fetch(&db,ticket,None).await.unwrap().unwrap();
            assert!(image.binding == a && image.format == ImageFormat::Jpeg && image.bytes == 100);
        }
        for wrong in [foreign, ImageBinding { version: Uuid::new_v4(), ..a }, ImageBinding { subject: Uuid::new_v4(), ..a }] {
            assert!(authorize_review_fetch(&db,ticket,Some(wrong)).await.unwrap().is_none());
        }
        for invalid in ["", "bad-segment", "AAAAAAAAAAAAAAAAAAAAAA"] {
            assert!(authorize_review_fetch(&db,invalid,None).await.unwrap().is_none());
        }
        let txn = db.begin().await.unwrap();
        assert!(revoke_in(&txn,a).await.unwrap());
        assert_eq!(revoke_in(&txn,a).await,Ok(false));
        txn.commit().await.unwrap();
        assert!(authorize_review_fetch(&db,ticket,None).await.unwrap().is_none());
        assert_eq!(record_submission(&db,a,accepted(TRACE)).await,Ok(RecordedSubmission::Unknown));
        assert_eq!(push(&db,1,TRACE,MediaVerdict::Pass).await,CallbackStore::Durable(ReceiptOutcome::New));
        assert!(!publish_in_rollback(&db,a).await);

        let b = binding(2);
        stage(&db,b).await;
        let (_,_,url) = claim(&db,b).await.into_request().unwrap();
        assert_eq!(read_text(&db,"SELECT (ticket_until - intent_at)::text AS value FROM miniapp_media_review_attempts LIMIT 1").await,"00:40:00");
        age_attempt(&db,b,36).await;
        assert!(authorize_review_fetch(&db,url.fixture_path_segment(),None).await.unwrap().is_none());
    }).await;
}

async fn age_attempt(db: &DatabaseConnection, b: ImageBinding, minutes: i32) {
    db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
        "UPDATE miniapp_media_review_attempts SET intent_at = statement_timestamp() - make_interval(mins=>$3),
             deadline_at = statement_timestamp() - make_interval(mins=>$3) + interval '35 minutes',
             ticket_until = statement_timestamp() - make_interval(mins=>$3) + interval '40 minutes'
         WHERE app_id=$1 AND attempt_id=$2", [b.app.as_uuid().into(),b.attempt.into(),minutes.into()])).await.unwrap();
}

#[tokio::test]
async fn late_revoked_and_pre_intent_results_do_not_promote() {
    isolated(|db| async move {
        let a = binding(1);
        assert_eq!(push(&db,1,TRACE,MediaVerdict::Pass).await,CallbackStore::Durable(ReceiptOutcome::New));
        start(&db,a).await;
        accept(&db,a,TRACE).await;
        assert!(!publish_in_rollback(&db,a).await);
        assert_eq!(push(&db,1,TRACE,MediaVerdict::Pass).await,CallbackStore::Durable(ReceiptOutcome::Equivalent));
        assert!(!publish_in_rollback(&db,a).await);
        let b = binding(2);
        start(&db,b).await;
        accept(&db,b,TRACE).await;
        age_attempt(&db,b,36).await;
        assert_eq!(push(&db,2,TRACE,MediaVerdict::Pass).await,CallbackStore::Durable(ReceiptOutcome::New));
        assert!(!publish_in_rollback(&db,b).await);
        let c = binding(2);
        start(&db,c).await;
        accept(&db,c,"revoked-trace").await;
        let txn = db.begin().await.unwrap();
        assert!(revoke_in(&txn,c).await.unwrap());
        txn.commit().await.unwrap();
        assert_eq!(push(&db,2,"revoked-trace",MediaVerdict::Pass).await,CallbackStore::Durable(ReceiptOutcome::New));
        assert!(!publish_in_rollback(&db,c).await);
        assert_eq!(read_text(&db,"SELECT count(*)::text AS value FROM miniapp_media_review_attempts WHERE verdict IS NOT NULL").await,"0");
    }).await;
}

#[tokio::test]
async fn early_and_pre_publish_conflicts_are_sticky_and_late_conflict_only_audits() {
    isolated(|db| async move {
        for (trace, early, published) in [("early",true,false),("before",false,false),("after",false,true)] {
            let a = binding(1);
            start(&db,a).await;
            if !early { accept(&db,a,trace).await; }
            assert_eq!(push(&db,1,trace,MediaVerdict::Pass).await,CallbackStore::Durable(ReceiptOutcome::New));
            if published {
                let txn = db.begin().await.unwrap();
                assert!(confirm_publish_in(&txn,a).await.unwrap());
                txn.commit().await.unwrap();
                age_attempt(&db,a,36).await;
            }
            assert_eq!(push(&db,1,trace,MediaVerdict::Risky).await,CallbackStore::Durable(ReceiptOutcome::Conflict));
            if early { accept(&db,a,trace).await; }
            assert_eq!(push(&db,1,trace,MediaVerdict::Pass).await,CallbackStore::Durable(ReceiptOutcome::Conflict));
            assert!(!publish_in_rollback(&db,a).await);
        }
        assert_eq!(read_text(&db,"SELECT count(*)::text AS value FROM miniapp_media_review_attempts WHERE verdict='pass' AND conflict_at IS NOT NULL AND published_at IS NOT NULL").await,"1");
        assert_eq!(read_text(&db,"SELECT count(*)::text AS value FROM miniapp_media_review_attempts WHERE verdict='pass' AND conflict_at IS NOT NULL AND published_at IS NULL").await,"2");
    }).await;
}

#[tokio::test]
async fn concurrent_claim_and_unknown_response_cannot_send_twice() {
    isolated(|db| async move {
        let a = binding(1);
        stage(&db, a).await;
        let origin = origin();
        let (left, right) = tokio::join!(claim_once(&db, a, &origin), claim_once(&db, a, &origin));
        let claims = [left.unwrap(), right.unwrap()];
        assert_eq!(claims.iter().flatten().count(), 1);
        let winner = claims.into_iter().flatten().next().unwrap();
        let (scope, _, _) = winner.into_request().unwrap();
        assert!(scope == a);
        assert!(claim_once(&db, a, &origin).await.unwrap().is_none());
        assert_eq!(
            record_submission(&db, a, Submission::Unknown(Uncertainty::Transport)).await,
            Ok(RecordedSubmission::Unknown)
        );
        assert_eq!(
            record_submission(&db, a, accepted(TRACE)).await,
            Ok(RecordedSubmission::Stale)
        );
        assert!(claim_once(&db, a, &origin).await.unwrap().is_none());
        let txn = db.begin().await.unwrap();
        assert!(
            !stage_in(
                &txn,
                ImageBinding {
                    attempt: Uuid::new_v4(),
                    ..a
                },
                ImageFormat::Jpeg,
                1,
                MediaScene::Profile,
                session(a),
            )
            .await
            .unwrap()
        );
        txn.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn trace_collision_fences_original_attempt_and_never_rearms_second() {
    isolated(|db| async move {
        let (a, b) = (binding(1), binding(1));
        start(&db, a).await;
        start(&db, b).await;
        accept(&db, a, TRACE).await;
        assert_eq!(
            push(&db, 1, TRACE, MediaVerdict::Pass).await,
            CallbackStore::Durable(ReceiptOutcome::New)
        );
        assert!(publish_in_rollback(&db, a).await);
        assert_eq!(
            record_submission(&db, a, accepted(TRACE)).await,
            Ok(RecordedSubmission::Stale)
        );
        assert_eq!(
            record_submission(&db, b, accepted(TRACE)).await,
            Ok(RecordedSubmission::Unknown)
        );
        assert!(!publish_in_rollback(&db, a).await);
        assert!(!publish_in_rollback(&db, b).await);
        assert!(claim_once(&db, b, &origin()).await.unwrap().is_none());
    })
    .await;
}

async fn fail_commit(db: &DatabaseConnection, table: &str) {
    db.execute_unprepared(&format!(
        "CREATE OR REPLACE FUNCTION reject_test_commit() RETURNS trigger
        LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'synthetic commit rejection'; END $$;
        CREATE CONSTRAINT TRIGGER reject_test_commit AFTER UPDATE OR INSERT ON {table}
        DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION reject_test_commit()"
    ))
    .await
    .unwrap();
}

async fn restore_commit(db: &DatabaseConnection, table: &str) {
    db.execute_unprepared(&format!("DROP TRIGGER reject_test_commit ON {table}"))
        .await
        .unwrap();
}

#[tokio::test]
async fn commit_faults_do_not_emit_permit_or_durable_receipt_or_resend() {
    isolated(|db| async move {
        const ATTEMPTS: &str = "miniapp_media_review_attempts";
        const RECEIPTS: &str = "miniapp_media_review_receipts";
        let a = binding(1);
        stage(&db, a).await;
        fail_commit(&db, ATTEMPTS).await;
        assert!(matches!(
            claim_once(&db, a, &origin()).await,
            Err(StateError::Storage)
        ));
        restore_commit(&db, ATTEMPTS).await;
        assert_eq!(
            read_text(
                &db,
                "SELECT phase AS value FROM miniapp_media_review_attempts"
            )
            .await,
            "staged"
        );
        let _one_simulated_send = claim(&db, a).await.into_request();
        fail_commit(&db, ATTEMPTS).await;
        assert_eq!(
            record_submission(&db, a, accepted(TRACE)).await,
            Err(StateError::Storage)
        );
        restore_commit(&db, ATTEMPTS).await;
        assert_eq!(
            read_text(
                &db,
                "SELECT phase AS value FROM miniapp_media_review_attempts"
            )
            .await,
            "sending"
        );
        assert!(claim_once(&db, a, &origin()).await.unwrap().is_none());
        fail_commit(&db, RECEIPTS).await;
        assert_eq!(
            push(&db, 1, TRACE, MediaVerdict::Pass).await,
            CallbackStore::Unavailable
        );
        assert_eq!(
            read_text(
                &db,
                "SELECT count(*)::text AS value FROM miniapp_media_review_receipts"
            )
            .await,
            "0"
        );
        restore_commit(&db, RECEIPTS).await;
        assert_eq!(
            push(&db, 1, TRACE, MediaVerdict::Pass).await,
            CallbackStore::Durable(ReceiptOutcome::New)
        );
        assert!(!publish_in_rollback(&db, a).await);
    })
    .await;
}

#[tokio::test]
async fn publish_transaction_rolls_back_and_serializes_conflicts() {
    isolated(|db| async move {
        let a = binding(1);
        start(&db, a).await;
        let (confirmed, pushed) = tokio::join!(
            record_submission(&db, a, accepted(TRACE)),
            push(&db, 1, TRACE, MediaVerdict::Pass)
        );
        assert_eq!(confirmed, Ok(RecordedSubmission::Accepted));
        assert_eq!(pushed, CallbackStore::Durable(ReceiptOutcome::New));
        assert!(publish_in_rollback(&db, a).await);
        db.execute_unprepared("CREATE TABLE synthetic_domain (visible boolean NOT NULL); INSERT INTO synthetic_domain VALUES (false)").await.unwrap();
        let tx = db.begin().await.unwrap();
        assert!(confirm_publish_in(&tx, a).await.unwrap());
        tx.execute_unprepared("UPDATE synthetic_domain SET visible = true").await.unwrap();
        let mut conflicting = Box::pin(push(&db, 1, TRACE, MediaVerdict::Review));
        assert!(
            tokio::time::timeout(Duration::from_millis(60), &mut conflicting)
                .await
                .is_err()
        );
        tx.rollback().await.unwrap();
        assert_eq!(
            conflicting.await,
            CallbackStore::Durable(ReceiptOutcome::Conflict)
        );
        assert_eq!(read_text(&db, "SELECT visible::text AS value FROM synthetic_domain").await, "false");
        let later_domain_tx = db.begin().await.unwrap();
        assert!(!confirm_publish_in(&later_domain_tx, a).await.unwrap());
        later_domain_tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn expiry_batches_are_bounded_and_do_not_remove_attempt_audit() {
    isolated(|db| async move {
        let a = binding(1);
        start(&db,a).await;
        accept(&db,a,TRACE).await;
        push(&db,1,TRACE,MediaVerdict::Pass).await;
        push(&db,1,TRACE,MediaVerdict::Risky).await;
        for n in 0..35 { push(&db,1,&format!("orphan-{n}"),MediaVerdict::Pass).await; }
        db.execute_unprepared("UPDATE miniapp_media_review_receipts SET received_at=clock_timestamp()-interval '49 hours', expires_at=clock_timestamp()-interval '1 hour'").await.unwrap();
        assert_eq!(reap_receipts(&db,100).await,Ok(32));
        assert_eq!(reap_receipts(&db,100).await,Ok(4));
        assert_eq!(reap_receipts(&db,100).await,Ok(0));
        assert!(!publish_in_rollback(&db,a).await);
        assert_eq!(read_text(&db,"SELECT count(*)::text AS value FROM miniapp_media_review_attempts WHERE conflict_at IS NOT NULL").await,"1");
        assert_eq!(push(&db,1,TRACE,MediaVerdict::Risky).await,CallbackStore::Durable(ReceiptOutcome::Conflict));
        assert_eq!(receive_result(&db,app(1),TRACE,MediaVerdict::Pass,clock()-49*3600).await,CallbackStore::Unavailable);
    }).await;
}
