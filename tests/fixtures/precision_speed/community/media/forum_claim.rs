use super::*;
use crate::platform::storage::{PrivateFiles, Purpose, SealedFile, Slot};
use sea_orm::Value;

async fn ids(db: &DatabaseConnection, post: Uuid) -> Vec<(Uuid, Uuid, Uuid)> {
    db.query_all_raw(sql(
        "SELECT i.attempt_id,i.slot_id,i.generation FROM precision_speed_community_media_private_images i
         JOIN precision_speed_community_media_admissions a USING (work_id) WHERE a.post_id=$1 ORDER BY i.position",
        [post.into()],
    )).await.unwrap().iter().map(|r| (r.try_get("", "attempt_id").unwrap(),r.try_get("", "slot_id").unwrap(),r.try_get("", "generation").unwrap())).collect()
}

async fn update(
    db: &impl ConnectionTrait,
    statement: &str,
    values: impl IntoIterator<Item = Value>,
) {
    db.execute_raw(sql(statement, values)).await.unwrap();
}

async fn scalar<T: sea_orm::TryGetable>(
    db: &impl ConnectionTrait,
    statement: &str,
    values: impl IntoIterator<Item = Value>,
) -> T {
    db.query_one_raw(sql(statement, values))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

async fn is_staged(db: &DatabaseConnection, attempt: Uuid) -> bool {
    scalar(db,"SELECT phase='staged' AND ticket_digest IS NULL AND forum_claim_until_ms IS NULL FROM miniapp_media_review_attempts WHERE attempt_id=$1",[attempt.into()]).await
}

fn key(post: Uuid, revision: i64, attempt: Uuid) -> ClaimKey {
    ClaimKey {
        post,
        revision,
        attempt,
    }
}

pub(in super::super) async fn successful_and_refused(
    db: &DatabaseConnection,
    observer: &DatabaseConnection,
    app: &EnabledApp,
    files: &PrivateFiles,
    post: Uuid,
    expected: &[Uuid],
    branch: &str,
) {
    let items = ids(observer, post).await;
    assert_eq!(items.iter().map(|x| x.1).collect::<Vec<_>>(), expected);
    let target = key(post, 1, items[0].0);
    assert!(matches!(
        claim(db, app, key(post, 2, items[0].0)).await,
        Err(ClaimError::Rejected)
    ));
    assert!(matches!(
        claim(db, app, key(post, 1, Uuid::new_v4())).await,
        Err(ClaimError::Rejected)
    ));
    if items.len() == 1 {
        let (one, two) = tokio::join!(claim(db, app, target), claim(db, app, target));
        let claimed = match (one, two) {
            (Ok(c), Err(ClaimError::Rejected)) | (Err(ClaimError::Rejected), Ok(c)) => c,
            _ => panic!("单图目标只能领取一次"),
        };
        assert_eq!(claimed.key().attempt, target.attempt);
        assert_eq!(claimed.binding().slot, items[0].1);
        let ticket: Vec<u8> = scalar(
            observer,
            "SELECT ticket_digest FROM miniapp_media_review_attempts WHERE attempt_id=$1",
            [target.attempt.into()],
        )
        .await;
        assert!(
            crate::models::miniapp_media_reviews::find_fetch(db, ticket.try_into().unwrap())
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            crate::models::miniapp_media_reviews::open_id(db, *claimed.binding())
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            files
                .read_review_full(
                    SealedFile {
                        slot: Slot {
                            app: app.id(),
                            subject: claimed.binding().subject,
                            id: items[0].1,
                            purpose: Purpose::Community
                        },
                        generation: items[0].2
                    },
                    0,
                    claimed.binding().digest
                )
                .await
                .is_err()
        );
        return;
    }

    let sibling = key(post, 1, items[items.len() - 1].0);
    let hold = observer.begin().await.unwrap();
    let held = hold
        .query_all_raw(sql(
            "SELECT 1 FROM miniapp_media_review_attempts WHERE attempt_id=$1 FOR UPDATE",
            [sibling.attempt.into()],
        ))
        .await
        .unwrap();
    assert_eq!(held.len(), 1);
    let busy = claim(db, app, target).await;
    assert!(
        matches!(busy, Err(ClaimError::Busy)),
        "{}",
        match busy {
            Ok(_) => "ok".to_owned(),
            Err(e) => format!("{e:?}"),
        }
    );
    assert!(is_staged(observer, target.attempt).await);
    hold.rollback().await.unwrap();

    let digest: Vec<u8> = scalar(
        observer,
        "SELECT image_digest FROM miniapp_media_review_attempts WHERE attempt_id=$1",
        [sibling.attempt.into()],
    )
    .await;
    update(observer,"UPDATE miniapp_media_review_attempts SET image_digest=decode(repeat('00',32),'hex') WHERE attempt_id=$1",[sibling.attempt.into()]).await;
    assert!(matches!(
        claim(db, app, target).await,
        Err(ClaimError::Rejected)
    ));
    update(
        observer,
        "UPDATE miniapp_media_review_attempts SET image_digest=$2 WHERE attempt_id=$1",
        [sibling.attempt.into(), digest.into()],
    )
    .await;
    let original: i64 = scalar(
        observer,
        "SELECT session_id FROM miniapp_media_review_attempts WHERE attempt_id=$1",
        [target.attempt.into()],
    )
    .await;
    let other: i64 = scalar(
        observer,
        "SELECT id FROM miniapp_sessions WHERE id<>$1",
        [original.into()],
    )
    .await;
    update(
        observer,
        "UPDATE miniapp_media_review_attempts SET session_id=$2 WHERE attempt_id=$1",
        [sibling.attempt.into(), other.into()],
    )
    .await;
    assert!(matches!(
        claim(db, app, target).await,
        Err(ClaimError::Rejected)
    ));
    update(
        observer,
        "UPDATE miniapp_media_review_attempts SET session_id=$2 WHERE attempt_id=$1",
        [sibling.attempt.into(), original.into()],
    )
    .await;

    let sample = items[2.min(items.len() - 1)];
    low_layer_refuses(db, observer, sample.0, sample.1, sample.2, app).await;

    if branch == "nine" {
        let (one, two) = tokio::join!(claim(db, app, target), claim(db, app, sibling));
        let one = one.unwrap();
        let two = two.unwrap();
        assert_eq!(one.original_session(), original);
        assert_eq!(two.binding().attempt, sibling.attempt);
        assert!(two.until_ms() <= scalar::<i64>(observer,"SELECT deadline_ms FROM precision_speed_community_media_admissions WHERE post_id=$1",[post.into()]).await);
        // 兄弟已合法推进后，其它位仍可由同一原会话领取。
        assert_eq!(
            claim(db, app, key(post, 1, items[1].0))
                .await
                .unwrap()
                .original_session(),
            original
        );
    } else {
        rollback_and_unknown(db, observer, app, target).await;
        expires_after_wait(db, observer, app, target, items[1].2).await;
        let token = claim(db, app, target).await.unwrap();
        assert_eq!(token.original_session(), original);
        update(
            observer,
            "UPDATE miniapp_sessions SET revoked_at=clock_timestamp() WHERE id=$1",
            [original.into()],
        )
        .await;
        // 撤销原会话后，同人另一活会话也不能替原会话领取。
        let live: bool = scalar(observer,"SELECT EXISTS(SELECT 1 FROM miniapp_sessions WHERE id<>$1 AND user_id=(SELECT user_id FROM miniapp_sessions WHERE id=$1) AND revoked_at IS NULL AND expires_at>clock_timestamp())",[original.into()]).await;
        assert!(live);
        assert!(matches!(
            claim(db, app, sibling).await,
            Err(ClaimError::Rejected)
        ));
        assert!(is_staged(observer, sibling.attempt).await);
    }
}

async fn low_layer_refuses(
    db: &DatabaseConnection,
    observer: &DatabaseConnection,
    attempt: Uuid,
    slot: Uuid,
    generation: Uuid,
    app: &EnabledApp,
) {
    use crate::models::miniapp_media_reviews as store;
    // 低层入口与通用领取都不得让 Community 尝试获得发送或收件能力。
    use crate::platform::content_safety::media::{ImageBinding, claim_once};
    let b = ImageBinding {
        app: app.id(),
        subject: scalar(
            observer,
            "SELECT subject_id FROM miniapp_media_review_attempts WHERE attempt_id=$1",
            [attempt.into()],
        )
        .await,
        attempt,
        version: scalar(
            observer,
            "SELECT business_version FROM miniapp_media_review_attempts WHERE attempt_id=$1",
            [attempt.into()],
        )
        .await,
        slot,
        purpose: Purpose::Community,
        generation,
        digest: [0; 32],
    };
    assert!(!matches!(
        claim_once(
            db,
            b,
            &crate::integrations::wechat::media_safety::ReviewOrigin::from_system_config(
                "https://m1-fixture.example.invalid"
            )
            .unwrap()
        )
        .await,
        Ok(Some(_))
    ));
    assert!(store::claim(db, b, [7; 32]).await.unwrap().is_none());
    // 没有发送意图时，A2 收件与关闭都只落 Stale：收件不能替 Community 制造发送资格或新事实。
    assert!(matches!(
        store::accept(db, b, "synthetic-community-trace").await,
        Ok(crate::platform::content_safety::media::RecordedSubmission::Stale)
    ));
    assert!(matches!(
        store::close(db, b, "unknown").await,
        Ok(crate::platform::content_safety::media::RecordedSubmission::Stale)
    ));
    assert!(is_staged(observer, attempt).await);
    assert!(store::claim(db, b, [9; 32]).await.unwrap().is_none());
    assert_eq!(
        scalar::<i64>(
            observer,
            "SELECT count(*) FROM miniapp_media_review_receipts",
            []
        )
        .await,
        0
    );
}

async fn rollback_and_unknown(
    db: &DatabaseConnection,
    observer: &DatabaseConnection,
    app: &EnabledApp,
    target: ClaimKey,
) {
    observer.execute_unprepared("CREATE FUNCTION fail_forum_claim() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.forum_claim_until_ms IS NOT NULL THEN RAISE EXCEPTION 'deferred claim failure'; END IF; RETURN NEW; END $$; CREATE CONSTRAINT TRIGGER fail_forum_claim AFTER UPDATE ON miniapp_media_review_attempts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION fail_forum_claim()").await.unwrap();
    assert!(matches!(
        claim(db, app, target).await,
        Err(ClaimError::CommitUnconfirmed)
    ));
    assert!(is_staged(observer, target.attempt).await);
    observer.execute_unprepared("DROP TRIGGER fail_forum_claim ON miniapp_media_review_attempts; DROP FUNCTION fail_forum_claim()").await.unwrap();
    let origin = Origin::load(db, app.id(), target.post, target.revision, false)
        .await
        .unwrap();
    let tx = db.begin().await.unwrap();
    let pending = record_in(&tx, app, target, &origin).await.unwrap();
    tx.rollback().await.unwrap();
    assert!(matches!(
        confirm(
            pending,
            Err(sea_orm::DbErr::Custom("合成未获提交确认".into()))
        ),
        Err(ClaimError::CommitUnconfirmed)
    ));
    assert!(is_staged(observer, target.attempt).await);
}

async fn expires_after_wait(
    db: &DatabaseConnection,
    observer: &DatabaseConnection,
    app: &EnabledApp,
    target: ClaimKey,
    generation: Uuid,
) {
    let f1_until: i64 = scalar(
        observer,
        "SELECT unbound_until FROM miniapp_private_file_generations WHERE id=$1",
        [generation.into()],
    )
    .await;
    let hold = observer.begin().await.unwrap();
    let pid: i32 = scalar(&hold, "SELECT pg_backend_pid()", []).await;
    update(
        &hold,
        "SELECT 1 FROM miniapp_private_file_generations WHERE id=$1 FOR UPDATE",
        [generation.into()],
    )
    .await;
    let release = async {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if scalar::<bool>(observer,"SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid)) AND query LIKE 'SELECT id FROM miniapp_private_file_generations%')",[pid.into()]).await { break; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        update(&hold,"WITH sample AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS ms) UPDATE miniapp_private_file_generations SET unbound_until=sample.ms,reap_at=sample.ms FROM sample WHERE id=$1",[generation.into()]).await;
        hold.commit().await.unwrap();
    };
    let (outcome, ()) = tokio::join!(claim(db, app, target), release);
    assert!(matches!(outcome, Err(ClaimError::Rejected)));
    assert!(is_staged(observer, target.attempt).await);
    update(
        observer,
        "UPDATE miniapp_private_file_generations SET unbound_until=$2,reap_at=$2 WHERE id=$1",
        [generation.into(), f1_until.into()],
    )
    .await;
}
