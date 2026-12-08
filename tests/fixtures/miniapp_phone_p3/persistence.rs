use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait, Value};

use super::*;

mod persistence_wire;
use crate::{
    integrations::wechat::phone::verified_fixture, platform::auth::phone_fixture::app_and_actor,
};

/// 夹具里的窗口只需长到不会在本地检查途中过期；网络预算由运行时配置给出。
const WINDOW: Duration = Duration::from_secs(5);

const PURPOSE: &str = "phone";
const VERSION: &str = "v1";
const PHONE: &str = "+12025550107";
async fn isolated(test: impl AsyncFnOnce(DatabaseConnection)) {
    crate::phone_db_fixture::Scope::run(async |scope| {
        test(scope.db().clone()).await;
        Ok(())
    })
    .await
    .unwrap();
}

async fn run(db: &DatabaseConnection, sql: &str, params: impl IntoIterator<Item = Value>) {
    assert!(
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            sql,
            params
        ))
        .await
        .is_ok(),
        "P3 测试 SQL 失败: {sql}"
    );
}

async fn row(
    db: &DatabaseConnection,
    sql: &str,
    params: impl IntoIterator<Item = Value>,
) -> sea_orm::QueryResult {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        params,
    ))
    .await
    .unwrap_or_else(|_| panic!("P3 测试查询失败: {sql}"))
    .unwrap()
}

async fn count(db: &DatabaseConnection, table: &str) -> i64 {
    row(db, &format!("SELECT count(*) AS n FROM {table}"), [])
        .await
        .try_get("", "n")
        .unwrap()
}

async fn publish(db: &DatabaseConnection, actor: &Authenticated, version: &str) {
    use crate::models::miniapp_privacy::Purpose;
    let txn = db.begin().await.unwrap();
    let purposes = [PURPOSE].map(|id| Purpose {
        id: id.into(),
        description: "合成用途".into(),
        data_types: vec!["phone".into()],
    });
    PrivacyNotice::publish(&txn, actor.app_id(), version, &purposes)
        .await
        .unwrap();
    bindings::publish_policy(
        &txn,
        actor.app_id().as_uuid(),
        Some((
            version,
            keys().claim_tag(actor.app_id().as_uuid().as_bytes()),
        )),
    )
    .await
    .unwrap();
    txn.commit().await.unwrap();
}

async fn consent(db: &DatabaseConnection, actor: &Authenticated, version: &str, purpose: &str) {
    let subject = Subject::for_write(db, actor).await.unwrap();
    subject.set_consent(version, purpose, true).await.unwrap();
    subject.commit().await.unwrap();
}

async fn actor(db: &DatabaseConnection, app: u128, user: u128, session: u8) -> Authenticated {
    let app_id = AppId::new(Uuid::from_u128(app)).unwrap();
    let user = Uuid::from_u128(user);
    let (_, actor) = app_and_actor(app_id, "fixture-p3", "fixture-p3-secret", None);
    let actor = crate::platform::auth::phone_fixture::with_session(actor, user, [session; 32]);
    run(db,"INSERT INTO miniapp_applications (id,key,wechat_app_id) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",[app_id.as_uuid().into(),format!("fixture-{app}").into(),format!("p3-app-{app}").into()]).await;
    run(db,"INSERT INTO miniapp_identities (id,app_id,open_id) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING", [user.into(),app_id.as_uuid().into(),format!("p3-synthetic-open-{user}").into()]).await;
    run(db,"INSERT INTO miniapp_sessions (app_id,user_id,digest,issued_at,expires_at) VALUES ($1,$2,$3,statement_timestamp(),statement_timestamp() + interval '10 minutes')",[app_id.as_uuid().into(), user.into(), vec![session;32].into()]).await;
    if PrivacyNotice::current(db, app_id).await.unwrap().is_none() {
        publish(db, &actor, VERSION).await;
    }
    consent(db, &actor, VERSION, PURPOSE).await;
    actor
}

fn keys() -> PhoneKeys {
    PhoneKeys::new(1, &[(1, [1; 32])], &[9; 32]).unwrap()
}

async fn begin_for(
    db: &DatabaseConnection,
    actor: &Authenticated,
    keys: &PhoneKeys,
    code: &str,
) -> Result<PendingPhone> {
    begin(
        db,
        actor,
        keys,
        PURPOSE,
        VERSION,
        DedicatedPhoneCode::parse(code.into()).unwrap(),
        WINDOW,
    )
    .await
}

fn success(pending: PendingPhone) -> PhoneReply {
    PhoneReply {
        attempt: pending.attempt,
        result: Ok(verified_fixture(PHONE)),
    }
}

async fn own(
    db: &DatabaseConnection,
    actor: &Authenticated,
    keys: &PhoneKeys,
) -> Result<Option<OwnPhoneCopy>> {
    let subject = Subject::for_write(db, actor).await?;
    let copy = own_copy_in_transaction(&subject, keys, PURPOSE).await?;
    subject.commit().await?;
    Ok(copy)
}

#[tokio::test]
async fn p3_persistence_app_scope_duplicate_concurrency_and_expiry() {
    isolated(|db| async move {
        let a = actor(&db,1,101,1).await;
        let other = actor(&db,1,102,2).await;
        let b = actor(&db,2,201,3).await;
        let keys = keys();
        let code = "synthetic-shared-code";
        assert!(matches!(begin(&db,&a,&keys,"other",VERSION,DedicatedPhoneCode::parse(code.into()).unwrap(),WINDOW).await,Err(PrivacyError::InvalidInput)));
        assert!(matches!(begin(&db,&a,&keys,PURPOSE,"old",DedicatedPhoneCode::parse(code.into()).unwrap(),WINDOW).await,Err(PrivacyError::NotFound)));
        assert_eq!(count(&db,"miniapp_phone_claims").await,0);
        let (x,y,z) = tokio::join!(begin_for(&db,&a,&keys,code), begin_for(&db,&a,&keys,code), begin_for(&db,&other,&keys,code));
        let outcomes = [x,y,z];
        assert_eq!(outcomes.iter().filter(|r|r.is_ok()).count(),1);
        assert_eq!(outcomes.iter().filter(|r|matches!(r,Err(PrivacyError::Rejected))).count(),2);
        assert!(begin_for(&db,&b,&keys,code).await.is_ok());
        let rotation = PhoneKeys::new(2,&[(1,[1;32]),(2,[2;32])],&[9;32]).unwrap();
        assert!(matches!(begin_for(&db,&a,&rotation,code).await,Err(PrivacyError::Rejected)));
        assert_eq!(purge_expired(&db).await.unwrap(),(0,0));
        assert_eq!(count(&db,"miniapp_phone_claims").await,2);
        assert_eq!(count(&db,"miniapp_phone_attempts").await,2);
        run(&db,"UPDATE miniapp_phone_claims SET expires_at = statement_timestamp() WHERE app_id = $1",[a.app_id().as_uuid().into()]).await;
        run(&db,"UPDATE miniapp_phone_attempts SET expires_at = statement_timestamp() WHERE app_id = $1",[a.app_id().as_uuid().into()]).await;
        assert_eq!(purge_expired(&db).await.unwrap(),(1,1));
        assert_eq!(count(&db,"miniapp_phone_claims").await,1);
        assert_eq!(count(&db,"miniapp_phone_attempts").await,1);
        assert_eq!(count(&db,"miniapp_phone_bindings").await,0);
    }).await;
}

#[tokio::test]
async fn p3_persistence_ciphertext_copy_mask_key_rotation_and_context() {
    isolated(|db| async move {
        let a = actor(&db,1,101,1).await;
        let a_peer = actor(&db,1,102,2).await;
        let b = actor(&db,2,201,3).await;
        let keys = keys();
        assert!(PhoneKeys::new(1,&[(1,[9;32])],&[9;32]).is_err());
        let first = success(begin_for(&db,&a,&keys,"synthetic-code-A").await.unwrap()).finish(&db,&a,&keys).await.unwrap();
        assert_eq!(first.masked_phone,"****0107");
        assert_eq!(first.verified_at_ms,1_800_000_000_000);
        assert!(own(&db,&a_peer,&keys).await.unwrap().is_none());
        assert!(own(&db,&b,&keys).await.unwrap().is_none());
        let unknown = begin_for(&db,&a,&keys,"synthetic-unknown-preserve").await.unwrap();
        let unknown = PhoneReply { attempt: unknown.attempt, result: Err(PrivacyError::Unavailable) };
        assert!(matches!(unknown.finish(&db,&a,&keys).await, Err(PrivacyError::Unavailable)));
        assert!(mask("+1234") == "****");
        let copy = own(&db,&a,&keys).await.unwrap().unwrap();
        assert!(copy.number == PHONE && copy.purpose == PURPOSE && copy.verified_at_ms == first.verified_at_ms);
        let stored = row(&db,"SELECT nonce,ciphertext,row_to_json(binding)::text AS payload FROM miniapp_phone_bindings binding",[]).await;
        let nonce:Vec<u8> = stored.try_get("","nonce").unwrap();
        let ciphertext:Vec<u8> = stored.try_get("","ciphertext").unwrap();
        assert!(!ciphertext.windows(PHONE.len()).any(|w|w==PHONE.as_bytes()));
        let payload:String = stored.try_get("","payload").unwrap();
        let claim = row(&db,"SELECT row_to_json(claim)::text AS payload FROM miniapp_phone_claims claim",[]).await.try_get::<String>("","payload").unwrap();
        assert!(!payload.contains(PHONE) && !claim.contains("synthetic-code-A"));
        let ring = PhoneKeys::new(2,&[(1,[1;32]),(2,[2;32])],&[9;32]).unwrap();
        let missing = PhoneKeys::new(2,&[(2,[2;32])],&[9;32]).unwrap();
        assert!(own(&db,&a,&ring).await.unwrap().is_some());
        assert!(matches!(own(&db,&a,&missing).await,Err(PrivacyError::Unavailable)));
        success(begin_for(&db,&a,&ring,"synthetic-code-B").await.unwrap()).finish(&db,&a,&ring).await.unwrap();
        let second:Vec<u8> = row(&db,"SELECT nonce FROM miniapp_phone_bindings",[]).await.try_get("","nonce").unwrap();
        assert!(nonce != second);
        assert!(own(&db,&a,&missing).await.unwrap().is_some());
        for peer in [&a_peer,&b] {
            run(&db,"INSERT INTO miniapp_phone_bindings (app_id,user_id,purpose,notice_version,grant_event,key_version,nonce,ciphertext,verified_at_ms)
                SELECT $1,$2,binding.purpose,binding.notice_version,consent.event_id,key_version,nonce,ciphertext,verified_at_ms
                FROM miniapp_phone_bindings binding JOIN miniapp_privacy_consents consent ON consent.app_id=$1 AND consent.user_id=$2 AND consent.purpose=binding.purpose
                WHERE binding.app_id=$3 AND binding.user_id=$4", [peer.app_id().as_uuid().into(),peer.user_id().into(),a.app_id().as_uuid().into(),a.user_id().into()]).await;
            assert!(matches!(own(&db,peer,&ring).await,Err(PrivacyError::Unavailable)));
        }
        run(&db,"UPDATE miniapp_phone_bindings SET ciphertext=set_byte(ciphertext,0,get_byte(ciphertext,0) # 1) WHERE app_id=$1 AND user_id=$2",[a.app_id().as_uuid().into(),a.user_id().into()]).await;
        assert!(matches!(own(&db,&a,&ring).await,Err(PrivacyError::Unavailable)));
    }).await;
}

#[tokio::test]
async fn p3_persistence_late_replies_cannot_restore_unlink_revoke_or_erase() {
    isolated(|db| async move {
        let a = actor(&db, 1, 101, 1).await;
        let keys = keys();
        for (index, mode) in ["unlink", "revoke", "erase"].into_iter().enumerate() {
            success(
                begin_for(&db, &a, &keys, &format!("synthetic-original-{index}"))
                    .await
                    .unwrap(),
            )
            .finish(&db, &a, &keys)
            .await
            .unwrap();
            let late = success(
                begin_for(&db, &a, &keys, &format!("synthetic-late-{index}"))
                    .await
                    .unwrap(),
            );
            let subject = Subject::for_write(&db, &a).await.unwrap();
            invalidate_in_transaction(&subject).await.unwrap();
            match mode {
                "unlink" => (),
                "revoke" => subject.set_consent(VERSION, PURPOSE, false).await.unwrap(),
                "erase" => subject.erase().await.unwrap(),
                _ => unreachable!(),
            }
            subject.commit().await.unwrap();
            assert!(own(&db, &a, &keys).await.unwrap().is_none());
            consent(&db, &a, VERSION, PURPOSE).await;
            run(
                &db,
                "UPDATE miniapp_privacy_erase_fences SET expires_at=statement_timestamp()",
                [],
            )
            .await;
            assert!(matches!(
                late.finish(&db, &a, &keys).await,
                Err(PrivacyError::Conflict)
            ));
            assert!(matches!(
                begin_for(&db, &a, &keys, &format!("synthetic-late-{index}")).await,
                Err(PrivacyError::Rejected)
            ));
            assert_eq!(count(&db, "miniapp_phone_bindings").await, 0);
        }
    })
    .await;
}

#[tokio::test]
async fn p3_persistence_commit_lock_serializes_session_revocation() {
    isolated(|db| async move {
        let a = actor(&db, 1, 101, 1).await;
        let subject = Subject::for_write(&db, &a).await.unwrap();
        let peer = db.clone();
        let mut revoke = tokio::spawn(async move {
            run(
                &peer,
                "UPDATE miniapp_sessions SET revoked_at=statement_timestamp() WHERE digest=$1",
                [vec![1_u8; 32].into()],
            )
            .await;
        });
        assert!(
            tokio::time::timeout(Duration::from_millis(70), &mut revoke)
                .await
                .is_err()
        );
        subject.commit().await.unwrap();
        revoke.await.unwrap();
        assert!(matches!(
            Subject::for_write(&db, &a).await,
            Err(PrivacyError::Unauthorized)
        ));
    })
    .await;
}

#[tokio::test]
async fn p3_persistence_unknown_version_session_expiry_and_supersession() {
    isolated(|db| async move {
        let a = actor(&db, 1, 101, 1).await;
        let spare_session = actor(&db, 1, 101, 2).await;
        let other = actor(&db, 1, 102, 3).await;
        let keys = keys();
        let pending = begin_for(&db, &a, &keys, "synthetic-unknown")
            .await
            .unwrap();
        let unknown = PhoneReply {
            attempt: pending.attempt,
            result: Err(PrivacyError::Unavailable),
        };
        assert!(matches!(
            unknown.finish(&db, &a, &keys).await,
            Err(PrivacyError::Unavailable)
        ));
        assert!(matches!(
            begin_for(&db, &a, &keys, "synthetic-unknown").await,
            Err(PrivacyError::Rejected)
        ));
        let superseded = success(begin_for(&db, &a, &keys, "synthetic-older").await.unwrap());
        let cross_actor = success(begin_for(&db, &a, &keys, "synthetic-newer").await.unwrap());
        assert!(matches!(
            superseded.finish(&db, &a, &keys).await,
            Err(PrivacyError::Conflict)
        ));
        assert!(matches!(
            cross_actor.finish(&db, &other, &keys).await,
            Err(PrivacyError::Unauthorized)
        ));
        let expired = success(
            begin_for(&db, &a, &keys, "synthetic-expired")
                .await
                .unwrap(),
        );
        run(
            &db,
            "UPDATE miniapp_phone_attempts SET expires_at=statement_timestamp()",
            [],
        )
        .await;
        assert!(matches!(
            expired.finish(&db, &a, &keys).await,
            Err(PrivacyError::Conflict)
        ));
        let mut timed_out = success(
            begin_for(&db, &a, &keys, "synthetic-monotonic-timeout")
                .await
                .unwrap(),
        );
        timed_out.attempt.deadline = Instant::now();
        assert!(matches!(
            timed_out.finish(&db, &a, &keys).await,
            Err(PrivacyError::Unavailable)
        ));
        let session = success(
            begin_for(&db, &a, &keys, "synthetic-revoked-session")
                .await
                .unwrap(),
        );
        run(
            &db,
            "UPDATE miniapp_sessions SET revoked_at=statement_timestamp() WHERE digest=$1",
            [vec![1_u8; 32].into()],
        )
        .await;
        assert!(matches!(
            session.finish(&db, &spare_session, &keys).await,
            Err(PrivacyError::Unauthorized)
        ));
        let notice = success(
            begin_for(&db, &spare_session, &keys, "synthetic-old-notice")
                .await
                .unwrap(),
        );
        publish(&db, &a, "v2").await;
        consent(&db, &spare_session, "v2", PURPOSE).await;
        assert!(matches!(
            notice.finish(&db, &spare_session, &keys).await,
            Err(PrivacyError::Conflict)
        ));
        assert_eq!(count(&db, "miniapp_phone_bindings").await, 0);
    })
    .await;
}

#[tokio::test]
async fn p3_persistence_failed_claim_commit_cannot_open_send_gate() {
    isolated(async |db| {
        let a = actor(&db, 1, 101, 1).await;
        let keys = keys();
        run(&db, "CREATE FUNCTION reject_phone_claim_commit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION '合成提交失败'; END $$", []).await;
        run(&db, "CREATE CONSTRAINT TRIGGER reject_phone_claim_commit AFTER INSERT ON miniapp_phone_claims DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION reject_phone_claim_commit()", []).await;
        assert!(matches!(begin_for(&db, &a, &keys, "synthetic-uncommitted").await, Err(PrivacyError::Unavailable)));
        assert_eq!(count(&db, "miniapp_phone_claims").await, 0);
        assert_eq!(count(&db, "miniapp_phone_attempts").await, 0);
    }).await;
}

#[tokio::test]
async fn p3_persistence_durable_claim_with_unconfirmed_ack_is_not_resent() {
    isolated(async |db| {
        let a = actor(&db, 1, 101, 1).await;
        let peer = actor(&db, 1, 102, 2).await;
        let keys = keys();
        let code = "synthetic-claim-lost-ack";
        let result = claim_attempt(
            &db,
            &a,
            &keys,
            (PURPOSE, VERSION),
            DedicatedPhoneCode::parse(code.into()).unwrap(),
            Instant::now() + WINDOW,
            async |subject| {
                subject.commit().await.unwrap();
                Err(PrivacyError::Storage)
            },
        )
        .await;
        assert!(matches!(result, Err(PrivacyError::Unavailable)));
        assert_eq!(count(&db, "miniapp_phone_claims").await, 1);
        assert_eq!(count(&db, "miniapp_phone_attempts").await, 1);
        assert!(matches!(
            begin_for(&db, &peer, &keys, code).await,
            Err(PrivacyError::Rejected)
        ));
        assert_eq!(count(&db, "miniapp_phone_bindings").await, 0);
    })
    .await;
}

#[tokio::test]
async fn p3_persistence_application_stop_invalidates_data_and_fences_key_changes() {
    isolated(async |db| {
        let a = actor(&db, 1, 101, 1).await;
        let keys = keys();
        success(begin_for(&db, &a, &keys, "synthetic-old").await.unwrap())
            .finish(&db, &a, &keys)
            .await
            .unwrap();
        let pending = success(begin_for(&db, &a, &keys, "synthetic-late").await.unwrap());
        let app = a.app_id().as_uuid();
        let txn = db.begin().await.unwrap();
        bindings::publish_policy(&txn, app, None).await.unwrap();
        txn.commit().await.unwrap();
        assert_eq!(count(&db, "miniapp_phone_bindings").await, 0);
        assert_eq!(count(&db, "miniapp_phone_attempts").await, 0);
        assert_eq!(count(&db, "miniapp_phone_claims").await, 2);
        assert!(matches!(
            begin_for(&db, &a, &keys, "synthetic-off").await,
            Err(PrivacyError::NotFound)
        ));
        let replacement = PhoneKeys::new(2, &[(2, [2; 32])], &[8; 32]).unwrap();
        let txn = db.begin().await.unwrap();
        assert!(matches!(
            bindings::publish_policy(
                &txn,
                app,
                Some((VERSION, replacement.claim_tag(app.as_bytes())))
            )
            .await,
            Err(PrivacyError::Conflict)
        ));
        txn.rollback().await.unwrap();
        let txn = db.begin().await.unwrap();
        bindings::publish_policy(&txn, app, Some((VERSION, keys.claim_tag(app.as_bytes()))))
            .await
            .unwrap();
        txn.commit().await.unwrap();
        assert!(matches!(
            pending.finish(&db, &a, &keys).await,
            Err(PrivacyError::Conflict)
        ));
        assert!(own(&db, &a, &keys).await.unwrap().is_none());
    })
    .await;
}
