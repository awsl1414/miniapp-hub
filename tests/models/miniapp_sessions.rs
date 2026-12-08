use miniapp_hub::models::{
    _entities::{miniapp_identities, miniapp_sessions},
    miniapp_sessions::Model as Session,
};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, QueryFilter, SqlErr, TransactionTrait, entity::prelude::*,
};

use super::two_apps;

#[tokio::test]
async fn concurrent_first_logins_return_one_identity_and_distinct_sessions() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
        let (app, _) = two_apps(&db).await;
        let (first, second) = tokio::join!(
            Session::issue(&db, app, "new-open-id", [1; 32]),
            Session::issue(&db, app, "new-open-id", [2; 32]),
        );
        let first = first.unwrap();
        let second = second.unwrap();
        assert_eq!(first.user_id, second.user_id);
        assert_eq!(
            miniapp_identities::Entity::find().count(&db).await.unwrap(),
            1
        );
        let sessions = miniapp_sessions::Entity::find().all(&db).await.unwrap();
        assert_eq!(sessions.len(), 2);
        for row in &sessions {
            assert_eq!((row.expires_at - row.issued_at).num_seconds(), 168 * 3600);
            let issued = if row.digest == [1; 32] {
                &first
            } else {
                &second
            };
            assert_eq!(row.expires_at, issued.expires_at);
        }
        for digest in [[1; 32], [2; 32]] {
            assert_eq!(
                Session::find_active(&db, app, digest).await.unwrap(),
                Some(first.user_id)
            );
        }
        assert_eq!(
            miniapp_sessions::Entity::find()
                .all(&db)
                .await
                .unwrap()
                .len(),
            2
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_rejects_cross_app_user_and_invalid_digest_lengths() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
        let (a, b) = two_apps(&db).await;
        let issued = Session::issue(&db, a, "open-id", [1; 32]).await.unwrap();
        let row = miniapp_sessions::Entity::find()
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        let make = |app_id, digest| miniapp_sessions::ActiveModel {
            app_id: Set(app_id),
            user_id: Set(issued.user_id),
            digest: Set(digest),
            issued_at: Set(row.issued_at),
            expires_at: Set(row.expires_at),
            ..Default::default()
        };
        let cross_app = make(b.as_uuid(), vec![2; 32])
            .insert(&db)
            .await
            .unwrap_err();
        assert!(matches!(
            cross_app.sql_err(),
            Some(SqlErr::ForeignKeyConstraintViolation(_))
        ));
        for size in [0, 31, 33] {
            let bad_digest = make(a.as_uuid(), vec![2; size])
                .insert(&db)
                .await
                .unwrap_err();
            assert!(
                bad_digest
                    .to_string()
                    .contains("miniapp_sessions_digest_check")
            );
        }
        assert_eq!(
            miniapp_sessions::Entity::find().count(&db).await.unwrap(),
            1
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn digest_conflict_rolls_back_new_identity_and_preserves_existing_session() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
        let (app, _) = two_apps(&db).await;
        let original = Session::issue(&db, app, "existing", [1; 32]).await.unwrap();
        let err = Session::issue(&db, app, "must-rollback", [1; 32])
            .await
            .err()
            .unwrap();
        assert!(!format!("{err:?}").contains("must-rollback"));
        assert_eq!(
            miniapp_identities::Entity::find().count(&db).await.unwrap(),
            1
        );
        assert_eq!(
            miniapp_sessions::Entity::find().count(&db).await.unwrap(),
            1
        );
        assert_eq!(
            Session::find_active(&db, app, [1; 32]).await.unwrap(),
            Some(original.user_id)
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn finds_and_revokes_only_the_submitted_active_session_in_its_own_app() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
        let (a, b) = two_apps(&db).await;
        let a_user = Session::issue(&db, a, "shared", [1; 32])
            .await
            .unwrap()
            .user_id;
        let a_other = Session::issue(&db, a, "shared", [2; 32])
            .await
            .unwrap()
            .user_id;
        let b_user = Session::issue(&db, b, "shared", [3; 32])
            .await
            .unwrap()
            .user_id;
        assert_eq!(a_user, a_other);
        assert_ne!(a_user, b_user);
        for (app, digest) in [(a, [3; 32]), (b, [1; 32]), (a, [9; 32])] {
            assert!(
                Session::find_active(&db, app, digest)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(!Session::revoke_active(&db, app, digest).await.unwrap());
        }
        assert_eq!(
            Session::find_active(&db, a, [1; 32]).await.unwrap(),
            Some(a_user)
        );
        let (left, right) = tokio::join!(
            Session::revoke_active(&db, a, [1; 32]),
            Session::revoke_active(&db, a, [1; 32]),
        );
        assert_ne!(left.unwrap(), right.unwrap());
        assert!(
            Session::find_active(&db, a, [1; 32])
                .await
                .unwrap()
                .is_none()
        );
        assert!(!Session::revoke_active(&db, a, [1; 32]).await.unwrap());
        assert_eq!(
            Session::find_active(&db, a, [2; 32]).await.unwrap(),
            Some(a_user)
        );
        assert_eq!(
            Session::find_active(&db, b, [3; 32]).await.unwrap(),
            Some(b_user)
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn rejects_exact_expiry_but_accepts_one_microsecond_before_expiry() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
        let (app, _) = two_apps(&db).await;
        let txn = db.begin().await.unwrap();
        // 视图用查询本身的语句时钟合成边界，避免依赖两次 SQL 命令的时间差。
        txn.execute_unprepared(
            "ALTER TABLE miniapp_sessions RENAME TO persisted_sessions;
         CREATE TABLE session_boundary (app_id uuid, digest bytea, user_id uuid,
             revoked_at timestamptz, expiry_offset interval);
         CREATE VIEW miniapp_sessions AS
             SELECT app_id, digest, user_id, revoked_at,
                    statement_timestamp() + expiry_offset AS expires_at
             FROM session_boundary;
         INSERT INTO session_boundary VALUES
             ('00000000-0000-0000-0000-000000000001', decode(repeat('01', 32), 'hex'),
              gen_random_uuid(), NULL, '0 microseconds'),
             ('00000000-0000-0000-0000-000000000001', decode(repeat('02', 32), 'hex'),
              gen_random_uuid(), NULL, '1 microsecond');",
        )
        .await
        .unwrap();
        assert!(
            Session::find_active(&txn, app, [1; 32])
                .await
                .unwrap()
                .is_none()
        );
        assert!(!Session::revoke_active(&txn, app, [1; 32]).await.unwrap());
        assert!(
            Session::find_active(&txn, app, [2; 32])
                .await
                .unwrap()
                .is_some()
        );
        assert!(Session::revoke_active(&txn, app, [2; 32]).await.unwrap());
        txn.rollback().await.unwrap();
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn purges_only_inactive_sessions_and_never_exceeds_each_batch_limit() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
    let (app, _) = two_apps(&db).await;
    let mut users = Vec::new();
    for (digest, open_id) in [
        (1, "active"),
        (2, "revoked"),
        (3, "expired"),
        (4, "both"),
        (5, "expired-2"),
    ] {
        users.push(
            Session::issue(&db, app, open_id, [digest; 32])
                .await
                .unwrap()
                .user_id,
        );
    }
    for digest in [2, 4] {
        assert!(
            Session::revoke_active(&db, app, [digest; 32])
                .await
                .unwrap()
        );
    }
    db.execute_unprepared(
        "UPDATE miniapp_sessions SET expires_at = statement_timestamp() - INTERVAL '1 hour'
         WHERE digest IN (decode(repeat('03', 32), 'hex'), decode(repeat('04', 32), 'hex'), decode(repeat('05', 32), 'hex'))"
    ).await.unwrap();
    for digest in [2, 3, 4, 5] {
        assert!(
            Session::find_active(&db, app, [digest; 32])
                .await
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(Session::purge_inactive(&db, 0).await.unwrap(), 0);
    assert_eq!(Session::purge_inactive(&db, 1).await.unwrap(), 1);
    assert_eq!(Session::purge_inactive(&db, 2).await.unwrap(), 2);
    assert_eq!(Session::purge_inactive(&db, 2).await.unwrap(), 1);
    assert_eq!(Session::purge_inactive(&db, 2).await.unwrap(), 0);
    assert_eq!(
        miniapp_sessions::Entity::find().count(&db).await.unwrap(),
        1
    );
    assert_eq!(
        miniapp_identities::Entity::find().count(&db).await.unwrap(),
        5
    );
    assert_eq!(
        Session::find_active(&db, app, [1; 32]).await.unwrap(),
        Some(users[0])
    );
    for user in users {
        assert!(
            miniapp_identities::Entity::find()
                .filter(miniapp_identities::Column::Id.eq(user))
                .one(&db)
                .await
                .unwrap()
                .is_some()
        );
    }
        Ok(())
    }).await.unwrap();
}
