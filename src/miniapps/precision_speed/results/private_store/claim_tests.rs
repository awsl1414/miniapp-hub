use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};

use crate::platform::auth::phone_fixture::{app_and_actor, with_session};

use migration::MigratorTrait;

use super::super::tests::{
    Fixture, PrivateSchema, WithCohortSchema, WithPublicationSchema, db, lock_order,
};
use super::*;

struct Setup {
    f: Fixture,
    guest: Secret,
    a: Authenticated,
    b: Authenticated,
    saved: SaveEffect,
    grant: ConsentEffect,
    policy: ClaimPolicy,
}

impl Setup {
    async fn new(conn: &DatabaseConnection) -> Self {
        conn.execute_unprepared(
            "CREATE TABLE miniapp_applications (id uuid PRIMARY KEY);
            CREATE TABLE miniapp_sessions (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
            app_id uuid NOT NULL REFERENCES miniapp_applications(id), user_id uuid NOT NULL,
            digest bytea NOT NULL, expires_at timestamptz NOT NULL, revoked_at timestamptz,
            UNIQUE (app_id, digest))",
        )
        .await
        .unwrap();
        let mut f = Fixture::new();
        let scope = f.credential.scope;
        conn.execute_raw(sql!(
            "INSERT INTO miniapp_applications VALUES ($1)",
            scope.app.as_uuid()
        ))
        .await
        .unwrap();
        let guest = issue_guest(
            conn,
            scope.deployment,
            scope.app,
            f.credential.expires_at_ms,
        )
        .await
        .unwrap();
        let row = conn.query_one_raw(sql!("SELECT guest_subject FROM precision_speed_guest_credentials WHERE deployment_id=$1 AND app_id=$2 AND verifier=$3",
            scope.deployment, scope.app.as_uuid(), guest.verifier(GUEST))).await.unwrap().unwrap();
        f.credential.scope.subject = Subject::Guest(row.try_get("", "guest_subject").unwrap());
        let a = Self::session(conn, scope.app, Uuid::new_v4(), [1; 32]).await;
        let b = Self::session(conn, scope.app, Uuid::new_v4(), [2; 32]).await;
        let grant = f.grant(conn, f.start).await;
        let StoredSave::Created(saved) = f
            .run(conn, f.now, Target::OriginRound(f.round), async |s| {
                f.save(s, &grant.revision, f.round, &f.summary).await
            })
            .await
            .unwrap()
        else {
            panic!("未保存夹具成绩")
        };
        let policy = ClaimPolicy {
            ends_at_ms: f.now + 90_000,
            ticket_ttl_ms: 40,
            receipt_ttl_ms: 200,
        };
        Self {
            f,
            guest,
            a,
            b,
            saved,
            grant,
            policy,
        }
    }

    async fn session(
        conn: &DatabaseConnection,
        app: AppId,
        user: Uuid,
        digest: [u8; 32],
    ) -> Authenticated {
        conn.execute_raw(sql!("INSERT INTO miniapp_sessions (app_id,user_id,digest,expires_at)
            VALUES ($1,$2,$3, GREATEST(clock_timestamp() + interval '1 day', '2040-01-01'::timestamptz))", app.as_uuid(), user, digest.to_vec())).await.unwrap();
        let (_, actor) = app_and_actor(app, "wx0000000000000001", "fixture-only", None);
        with_session(actor, user, digest)
    }

    fn authority<'a>(&'a self, account: &'a Authenticated) -> ClaimAuthority<'a> {
        ClaimAuthority {
            deployment: self.f.credential.scope.deployment,
            app: self.f.credential.scope.app,
            account,
            guest: &self.guest,
        }
    }

    async fn preview(&self, conn: &DatabaseConnection, account: &Authenticated) -> Preview {
        let ClaimReply::Preview(preview) = self
            .authority(account)
            .run(
                conn,
                ClaimInput::Preview(self.saved.result_id),
                Some(&self.policy),
                Some(&|| (self.f.now + 1) as i64 * 1000),
            )
            .await
            .unwrap()
        else {
            panic!("未签发预览票")
        };
        assert_eq!(preview.record.revision, self.saved.private_revision);
        assert_eq!(preview.record.summary, self.f.summary);
        preview
    }

    async fn lookup(
        &self,
        conn: &DatabaseConnection,
        account: &Authenticated,
        action: Uuid,
        at: u64,
    ) -> Result<Receipt> {
        let ClaimReply::Receipt(receipt) = self
            .authority(account)
            .run(
                conn,
                ClaimInput::Receipt(action),
                None,
                Some(&|| at as i64 * 1000),
            )
            .await?
        else {
            panic!("不是回执")
        };
        Ok(receipt)
    }
}

#[tokio::test]
async fn postgres_claim_prepared_projection_survives_cohort_ddl() {
    db::Scope::run_with::<WithPublicationSchema, _>(async |scope| {
        let conn = scope.db();
        let migrator = scope.reconnect().await?;
        let pool = conn.get_postgres_connection_pool();
        let mut parked = Vec::new();
        for _ in 0..4 {
            parked.push(pool.acquire().await.expect("隔离连接池应能保留四条连接"));
        }
        let plan = async || -> std::result::Result<(i32, String), DbErr> {
            let row = conn.query_one_raw(sql!("SELECT pg_backend_pid(), name FROM pg_prepared_statements
                WHERE statement LIKE 'UPDATE precision_speed_private_rounds SET owner_id=%RETURNING owner_id,%'")).await?.unwrap();
            Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?))
        };
        let confirm = async || {
            let s = Setup::new(conn).await;
            let p = s.preview(conn, &s.a).await;
            let action = Uuid::new_v4();
            let result = s.authority(&s.a).run(conn, ClaimInput::Confirm {
                result: s.saved.result_id, action, ticket: &p.secret,
            }, Some(&s.policy), Some(&|| (s.f.now + 2) as i64 * 1000)).await.unwrap();
            let ClaimReply::Receipt(Receipt::Applied(applied)) = result else { panic!("未确认认领") };
            assert_ne!(applied.private_revision, s.saved.private_revision);
            assert_eq!(applied.comparison_key, s.saved.comparison_key);
            conn.execute_unprepared("DROP TABLE miniapp_sessions; DROP TABLE miniapp_applications").await.unwrap();
        };
        confirm().await;
        let warmed = plan().await?;
        let migration_pid: i32 = migrator.query_one_raw(sql!("SELECT pg_backend_pid()")).await?.unwrap().try_get_by_index(0)?;
        assert_ne!(warmed.0, migration_pid);
        WithCohortSchema::up(&migrator, None).await?;
        confirm().await;
        assert_eq!(plan().await?, warmed);
        drop(parked);
        migrator.close().await?;
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_two_accounts_only_one_claim_original_effect() {
    db::Scope::run_with::<WithCohortSchema, _>(async |db| {
        for reverse in [false, true] {
            if reverse {
                db.db().execute_unprepared("DROP TABLE miniapp_sessions; DROP TABLE miniapp_applications").await?;
            }
            let s = Setup::new(db.db()).await;
            let (winner, loser) = if reverse { (&s.b,&s.a) } else { (&s.a,&s.b) };
            let second = Uuid::new_v4();
            let StoredSave::Created(other) = s.f.run(db.db(), s.f.now, Target::OriginRound(second), async |locked| s.f.save(locked, &s.grant.revision, second, &s.f.summary).await).await.unwrap() else { panic!("未保存第二轮") };
            let p = s.preview(db.db(), winner).await;
            let q = s.preview(db.db(), loser).await;
            let action = Uuid::new_v4();
            let lost_action = Uuid::new_v4();
            let at = s.f.now+3;
            let clock = || at as i64*1000;
            assert_eq!(s.lookup(db.db(), winner, action, at).await.unwrap(), Receipt::Unresolved);
            let first = db.reconnect().await?;
            let second = db.reconnect().await?;
            let barrier = first.begin().await?;
            let w = s.authority(winner);
            let l = s.authority(loser);
            let confirm = || ClaimInput::Confirm { result: s.saved.result_id, action, ticket: &p.secret };
            let ClaimReply::Receipt(Receipt::Applied(applied)) = w.in_tx(&barrier, confirm(), Some(&s.policy), Some(&clock)).await.unwrap() else { panic!("未确认转移") };
            let contender = l.run(&second, ClaimInput::Confirm { result: s.saved.result_id, action: lost_action, ticket: &q.secret }, Some(&s.policy), Some(&clock));
            let release = async {
                lock_order::wait_for_blocker(db.db(), &barrier, "SELECT id, generation, revision, state").await;
                barrier.commit().await.unwrap();
            };
            let (outcome, ()) = tokio::join!(contender, release);
            assert!(matches!(outcome, Err(StoreError::Denied(Denial::ClaimConflict))));
            let third = db.reconnect().await?;
            assert_eq!(s.lookup(&third, loser, lost_action, at).await.unwrap(), Receipt::Unresolved);
            assert_ne!(applied.private_revision, s.saved.private_revision);
            assert_eq!(applied.retained_until_ms, s.saved.retained_until_ms);
            assert_eq!(applied.comparison_key, s.saved.comparison_key);
            assert!(matches!(w.run(&third, confirm(), None, Some(&clock)).await.unwrap(), ClaimReply::Receipt(Receipt::Applied(ref same)) if same == &applied));
            assert!(matches!(s.lookup(&third, winner, action, at).await.unwrap(), Receipt::Applied(ref same) if same == &applied));
            let rows: i64 = third.query_one_raw(sql!("SELECT count(*) FROM precision_speed_claim_actions a JOIN precision_speed_claim_tickets t ON a.ticket_id=t.id WHERE t.result_id=$1", s.saved.result_id)).await?.unwrap().try_get_by_index(0)?;
            assert_eq!(rows, 1);
            let account = CredentialFacts { scope: w.scope(Subject::Account(winner.user_id())), ..s.f.credential };
            let delete_key = Uuid::new_v4();
            let old_delete = s.f.run(&third, at, Target::Delete(s.saved.result_id, delete_key), async |g| g.delete(delete_key, s.saved.result_id, &s.saved.private_revision, 100).await).await;
            assert!(matches!(old_delete, Err(StoreError::Denied(Denial::NotFound))));
            assert_eq!(s.f.run(&third, at, Target::OriginRound(s.f.round), async |g| g.save_receipt(s.f.round, Some(&s.f.policy.notice)).await).await.unwrap(), StoredSave::Redacted { applied_at_ms: s.f.now });
            assert!(s.f.run(&third, at, Target::OwnerResult(other.result_id), async |g| g.own(other.result_id).await).await.unwrap().is_some());
            assert!(s.f.run(&third, at, Target::OwnerResult(s.saved.result_id), async |g| g.own(s.saved.result_id).await).await.unwrap().is_none());
            let substitute = Setup::session(&third, w.app, winner.user_id(), [3;32]).await;
            assert_eq!(s.lookup(&third, &substitute, action, at).await.unwrap(), Receipt::Unresolved);
            assert!(matches!(s.authority(&substitute).run(&third, confirm(), None, Some(&clock)).await, Err(StoreError::Denied(Denial::Unauthenticated))));
            assert!(matches!(w.run(&third, confirm(), Some(&s.policy), Some(&|| p.expires_at_ms as i64*1000)).await.unwrap(), ClaimReply::Receipt(Receipt::Unresolved)));
            assert!(matches!(s.lookup(&third, winner, action, p.expires_at_ms).await.unwrap(), Receipt::Applied(_)));
            let delete_at = p.expires_at_ms + 1;
            assert_eq!(on_subject(&third, &account, w.deployment, w.app, Target::Delete(s.saved.result_id, delete_key), || delete_at,
                async |owner| owner.delete(delete_key, s.saved.result_id, &applied.private_revision, 100).await).await.unwrap(), Some(delete_at));
            assert_eq!(s.lookup(&third, winner, action, delete_at).await.unwrap(), Receipt::Redacted(at));
            first.close().await?; second.close().await?; third.close().await?;
        }
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_precise_session_expiry_and_private_reads_wait_for_result() {
    db::Scope::run_with::<PrivateSchema, _>(async |db| {
        let s = Setup::new(db.db()).await;
        let current_us: i64 = db.db().query_one_raw(sql!("UPDATE miniapp_sessions SET expires_at = GREATEST(
            date_trunc('milliseconds', clock_timestamp()) + interval '1 minute', to_timestamp($2::double precision/1000)) + interval '731 microseconds'
            WHERE user_id=$1 RETURNING (extract(epoch FROM expires_at)*1000000)::bigint", s.a.user_id(), (s.f.now+20) as i64)).await?.unwrap().try_get_by_index(0)?;
        db.db().execute_raw(sql!("UPDATE precision_speed_guest_credentials SET expires_at_ms=$1 WHERE verifier=$2", current_us/1000 + 1_000, s.guest.verifier(GUEST))).await?;
        let a = s.authority(&s.a);
        assert!(matches!(a.run(db.db(), ClaimInput::Receipt(Uuid::new_v4()), None, None).await.unwrap(), ClaimReply::Receipt(Receipt::Unresolved)));
        assert!(matches!(a.run(db.db(), ClaimInput::Receipt(Uuid::new_v4()), None, Some(&|| current_us-1)).await.unwrap(), ClaimReply::Receipt(Receipt::Unresolved)));
        assert!(matches!(a.run(db.db(), ClaimInput::Receipt(Uuid::new_v4()), None, Some(&|| current_us)).await, Err(StoreError::Denied(Denial::Unauthenticated))));
        let first = db.reconnect().await?;
        let second = db.reconnect().await?;
        let barrier = first.begin().await?;
        barrier.query_one_raw(sql!("SELECT result_id FROM precision_speed_private_rounds WHERE result_id=$1 FOR UPDATE", s.saved.result_id)).await?;
        let expires = s.saved.retained_until_ms;
        let credentials = CredentialFacts { expires_at_ms: expires + 1_000, ..s.f.credential };
        let scope = credentials.scope;
        let clock = AtomicU64::new(expires - 1);
        let read = on_subject(&second, &credentials, scope.deployment, scope.app, Target::OwnerResult(s.saved.result_id), || clock.load(Ordering::Relaxed), async |locked| locked.own(s.saved.result_id).await);
        let release = async {
            lock_order::wait_for_blocker(db.db(), &barrier, round_projection!("SELECT ", " FROM precision_speed_private_rounds WHERE owner_id")).await;
            clock.store(expires, Ordering::Relaxed);
            barrier.commit().await.unwrap();
        };
        let (read, ()) = tokio::join!(read, release);
        assert!(read.unwrap().is_none());
        first.close().await?; second.close().await?;
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_both_credentials_serialize_revocation_and_claim() {
    db::Scope::run_with::<PrivateSchema, _>(async |db| {
        let first = db.reconnect().await?;
        let second = db.reconnect().await?;
        for (i, (guest, claim_first)) in [(false,false), (true,false), (false,true), (true,true)].into_iter().enumerate() {
            if i > 0 { db.db().execute_unprepared("DROP TABLE miniapp_sessions; DROP TABLE miniapp_applications").await?; }
            let s = Setup::new(db.db()).await;
            let authority = s.authority(&s.a);
            let p = s.preview(db.db(), &s.a).await;
            let action = Uuid::new_v4();
            let confirm = || ClaimInput::Confirm { result:s.saved.result_id, action, ticket:&p.secret };
            let clock = || (s.f.now+1) as i64*1000;
            let revoke = || if guest {
                sql!("UPDATE precision_speed_guest_credentials SET revoked=true WHERE verifier=$1", s.guest.verifier(GUEST))
            } else {
                sql!("UPDATE miniapp_sessions SET revoked_at=clock_timestamp() WHERE user_id=$1", s.a.user_id())
            };
            let barrier = first.begin().await?;
            if claim_first {
                assert!(matches!(authority.in_tx(&barrier, confirm(), Some(&s.policy), Some(&clock)).await.unwrap(), ClaimReply::Receipt(Receipt::Applied(_))));
                let waiter = second.execute_raw(revoke());
                let release = async {
                    lock_order::wait_for_blocker(db.db(), &barrier, if guest { "UPDATE precision_speed_guest_credentials" } else { "UPDATE miniapp_sessions" }).await;
                    barrier.commit().await.unwrap();
                };
                let (revoked, ()) = tokio::join!(waiter, release);
                assert_eq!(revoked?.rows_affected(), 1);
                assert!(matches!(s.lookup(db.db(), &s.a, action, s.f.now+1).await, Err(StoreError::Denied(Denial::Unauthenticated))));
                continue;
            }
            barrier.execute_raw(revoke()).await?;
            let waiter = authority.run(&second, confirm(), Some(&s.policy), Some(&clock));
            let release = async {
                lock_order::wait_for_blocker(db.db(), &barrier, if guest { "SELECT id, guest_subject, expires_at_ms" } else { "SELECT (extract(epoch FROM expires_at)" }).await;
                barrier.commit().await.unwrap();
            };
            let (rejected, ()) = tokio::join!(waiter, release);
            assert!(matches!(rejected, Err(StoreError::Denied(Denial::Unauthenticated))));
            let repeats: i64 = db.db().query_one_raw(sql!("SELECT count(*) FROM precision_speed_claim_actions WHERE action_id=$1", action)).await?.unwrap().try_get_by_index(0)?;
            assert_eq!(repeats, 0);
        }
        first.close().await?; second.close().await?;
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_foreign_app_and_deployment_cannot_use_claim_facts() {
    db::Scope::run_with::<PrivateSchema, _>(async |db| {
        let conn = db.db();
        let s = Setup::new(conn).await;
        let origin = s.authority(&s.a);
        let p = s.preview(conn, &s.a).await;
        let at = || (s.f.now + 2) as i64 * 1000;
        let action = Uuid::new_v4();
        assert!(matches!(
            origin
                .run(
                    conn,
                    ClaimInput::Confirm {
                        result: s.saved.result_id,
                        action,
                        ticket: &p.secret
                    },
                    Some(&s.policy),
                    Some(&at)
                )
                .await
                .unwrap(),
            ClaimReply::Receipt(Receipt::Applied(_))
        ));
        let foreign_app = AppId::new(Uuid::new_v4()).unwrap();
        conn.execute_raw(sql!(
            "INSERT INTO miniapp_applications VALUES ($1)",
            foreign_app.as_uuid()
        ))
        .await?;
        let foreign_account = Setup::session(conn, foreign_app, s.a.user_id(), [1; 32]).await;
        for (deployment, app, account) in [
            (origin.deployment, foreign_app, &foreign_account),
            (Uuid::new_v4(), origin.app, &s.a),
        ] {
            let guest = issue_guest(conn, deployment, app, s.f.credential.expires_at_ms)
                .await
                .unwrap();
            let foreign = ClaimAuthority {
                deployment,
                app,
                account,
                guest: &guest,
            };
            let copied_guest = ClaimAuthority {
                guest: &s.guest,
                ..foreign
            };
            assert!(matches!(
                copied_guest
                    .run(
                        conn,
                        ClaimInput::Preview(s.saved.result_id),
                        Some(&s.policy),
                        Some(&at)
                    )
                    .await,
                Err(StoreError::Denied(Denial::Unauthenticated))
            ));
            let unknown_result = Uuid::new_v4();
            for id in [s.saved.result_id, unknown_result] {
                assert!(matches!(
                    foreign
                        .run(conn, ClaimInput::Preview(id), Some(&s.policy), Some(&at))
                        .await,
                    Err(StoreError::Denied(Denial::NotFound))
                ));
                for ticket in [&p.secret, &Secret::issue().unwrap()] {
                    assert!(matches!(
                        foreign
                            .run(
                                conn,
                                ClaimInput::Confirm {
                                    result: id,
                                    action,
                                    ticket
                                },
                                Some(&s.policy),
                                Some(&at)
                            )
                            .await,
                        Err(StoreError::Denied(Denial::Unauthenticated))
                    ));
                }
            }
            for key in [action, Uuid::new_v4()] {
                assert!(matches!(
                    foreign
                        .run(conn, ClaimInput::Receipt(key), None, Some(&at))
                        .await
                        .unwrap(),
                    ClaimReply::Receipt(Receipt::Unresolved)
                ));
            }
        }
        let tickets: i64 = conn
            .query_one_raw(sql!("SELECT count(*) FROM precision_speed_claim_tickets"))
            .await?
            .unwrap()
            .try_get_by_index(0)?;
        let actions: i64 = conn
            .query_one_raw(sql!("SELECT count(*) FROM precision_speed_claim_actions"))
            .await?
            .unwrap()
            .try_get_by_index(0)?;
        assert_eq!((tickets, actions), (1, 1));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_original_action_cannot_be_retargeted_or_rebound() {
    db::Scope::run_with::<PrivateSchema, _>(async |db| {
        let conn = db.db();
        let s = Setup::new(conn).await;
        let round = Uuid::new_v4();
        let StoredSave::Created(other) =
            s.f.run(conn, s.f.now, Target::OriginRound(round), async |g| {
                s.f.save(g, &s.grant.revision, round, &s.f.summary).await
            })
            .await
            .unwrap()
        else {
            panic!("未保存第二轮")
        };
        let authority = s.authority(&s.a);
        let p = s.preview(conn, &s.a).await;
        let spare = s.preview(conn, &s.a).await;
        let at = || (s.f.now + 3) as i64 * 1000;
        let ClaimReply::Preview(other_ticket) = authority
            .run(
                conn,
                ClaimInput::Preview(other.result_id),
                Some(&s.policy),
                Some(&at),
            )
            .await
            .unwrap()
        else {
            panic!("无第二轮票")
        };
        let key = Uuid::new_v4();
        let changed_key = Uuid::new_v4();
        let confirm = async |result, action, ticket: &Secret| {
            authority
                .run(
                    conn,
                    ClaimInput::Confirm {
                        result,
                        action,
                        ticket,
                    },
                    Some(&s.policy),
                    Some(&at),
                )
                .await
        };
        assert!(matches!(
            confirm(other.result_id, key, &p.secret).await,
            Err(StoreError::Denied(Denial::NotFound))
        ));
        assert_eq!(
            s.lookup(conn, &s.a, key, s.f.now + 3).await.unwrap(),
            Receipt::Unresolved
        );
        let ClaimReply::Receipt(Receipt::Applied(applied)) =
            confirm(s.saved.result_id, key, &p.secret).await.unwrap()
        else {
            panic!("原动作未落地")
        };
        assert!(matches!(
            confirm(s.saved.result_id, key, &spare.secret).await,
            Err(StoreError::Denied(Denial::Conflict))
        ));
        assert!(matches!(
            confirm(other.result_id, key, &other_ticket.secret).await,
            Err(StoreError::Denied(Denial::Conflict))
        ));
        assert!(matches!(
            confirm(s.saved.result_id, changed_key, &p.secret).await,
            Err(StoreError::Denied(Denial::ClaimConflict))
        ));
        assert_eq!(
            s.lookup(conn, &s.a, changed_key, s.f.now + 3)
                .await
                .unwrap(),
            Receipt::Unresolved
        );
        let substitute = Setup::session(conn, authority.app, s.a.user_id(), [3; 32]).await;
        let second_session = s.authority(&substitute);
        let ClaimReply::Preview(new_ticket) = second_session
            .run(
                conn,
                ClaimInput::Preview(other.result_id),
                Some(&s.policy),
                Some(&at),
            )
            .await
            .unwrap()
        else {
            panic!("新会话预览失败")
        };
        assert!(matches!(
            second_session
                .run(
                    conn,
                    ClaimInput::Confirm {
                        result: other.result_id,
                        action: key,
                        ticket: &new_ticket.secret
                    },
                    Some(&s.policy),
                    Some(&at)
                )
                .await
                .unwrap(),
            ClaimReply::Receipt(Receipt::Unresolved)
        ));
        let alternate_secret = Secret::issue().unwrap();
        conn.execute_raw(sql!("INSERT INTO precision_speed_guest_credentials (deployment_id,app_id,guest_subject,verifier,expires_at_ms)
            SELECT deployment_id,app_id,guest_subject,$2,expires_at_ms FROM precision_speed_guest_credentials WHERE verifier=$1",
            s.guest.verifier(GUEST), alternate_secret.verifier(GUEST))).await?;
        let same_guest_new_instance = ClaimAuthority { guest: &alternate_secret, ..authority };
        assert!(matches!(same_guest_new_instance.run(conn, ClaimInput::Receipt(key), None, Some(&at)).await.unwrap(), ClaimReply::Receipt(Receipt::Unresolved)));
        assert!(matches!(same_guest_new_instance.run(conn, ClaimInput::Confirm { result:s.saved.result_id, action:key, ticket:&p.secret }, Some(&s.policy), Some(&at)).await, Err(StoreError::Denied(Denial::Unauthenticated))));
        let ClaimReply::Preview(alternate_ticket) = same_guest_new_instance.run(conn, ClaimInput::Preview(other.result_id), Some(&s.policy), Some(&at)).await.unwrap() else { panic!("同游客的独立凭据应可预览仍归自己的第二轮") };
        assert!(matches!(same_guest_new_instance.run(conn, ClaimInput::Confirm { result:other.result_id, action:key, ticket:&alternate_ticket.secret }, Some(&s.policy), Some(&at)).await.unwrap(), ClaimReply::Receipt(Receipt::Unresolved)));
        assert_eq!(
            s.lookup(conn, &s.a, key, s.f.now + 3).await.unwrap(),
            Receipt::Applied(applied)
        );
        assert!(
            s.f.run(
                conn,
                s.f.now + 3,
                Target::OwnerResult(other.result_id),
                async |g| g.own(other.result_id).await
            )
            .await
            .unwrap()
            .is_some()
        );
        let actions: i64 = conn
            .query_one_raw(sql!("SELECT count(*) FROM precision_speed_claim_actions"))
            .await?
            .unwrap()
            .try_get_by_index(0)?;
        assert_eq!(actions, 1);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_guest_delete_commits_before_waiting_claim() {
    db::Scope::run_with::<WithCohortSchema, _>(async |db| {
        let s = Setup::new(db.db()).await;
        let p = s.preview(db.db(), &s.a).await;
        let writer = db.reconnect().await?;
        let claimant = db.reconnect().await?;
        let tx = writer.begin().await?;
        let at = s.f.now+2;
        let delete_key = Uuid::new_v4();
        let deleted = s.f.lock(&tx, at, Target::Delete(s.saved.result_id, delete_key), async |g| g.delete(delete_key, s.saved.result_id, &s.saved.private_revision, 100).await).await.unwrap();
        assert_eq!(deleted, Some(at));
        let claim = s.authority(&s.a);
        let key = Uuid::new_v4();
        let clock = || (at+1) as i64*1000;
        let wait = claim.run(&claimant, ClaimInput::Confirm { result:s.saved.result_id, action:key, ticket:&p.secret }, Some(&s.policy), Some(&clock));
        let release = async {
            lock_order::wait_for_blocker(db.db(), &tx, "SELECT id, generation, revision, state").await;
            tx.commit().await.unwrap();
        };
        let (outcome, ()) = tokio::join!(wait, release);
        assert!(matches!(outcome, Err(StoreError::Denied(Denial::NotFound))));
        assert_eq!(s.lookup(&claimant, &s.a, key, at+1).await.unwrap(), Receipt::Unresolved);
        let row = claimant.query_one_raw(sql!("SELECT origin_id = owner_id AND deleted_at_ms=$2 AND summary IS NULL AS intact FROM precision_speed_private_rounds WHERE result_id=$1", s.saved.result_id, at as i64)).await?.unwrap();
        assert!(row.try_get::<bool>("", "intact")?);
        writer.close().await?; claimant.close().await?;
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_credentials_expire_after_last_lock_not_during_platform_prefilter() {
    db::Scope::run_with::<PrivateSchema, _>(async |db| {
        let s = Setup::new(db.db()).await;
        let now_ms = s.f.now + 12;
        let conn = db.db();
        let account = s.authority(&s.a);
        for guest_first in [true, false] {
            let session_us: i64 = conn.query_one_raw(sql!("UPDATE miniapp_sessions SET expires_at = GREATEST(
                date_trunc('milliseconds',clock_timestamp()) + interval '1 minute', to_timestamp($2::double precision/1000)) + interval '731 microseconds'
                WHERE user_id=$1 RETURNING (extract(epoch FROM expires_at)*1000000)::bigint", s.a.user_id(), now_ms as i64)).await?.unwrap().try_get_by_index(0)?;
            let guest_ms = if guest_first { now_ms as i64 } else { session_us / 1000 + 1000 };
            conn.execute_raw(sql!("UPDATE precision_speed_guest_credentials SET expires_at_ms=$1 WHERE verifier=$2", guest_ms, s.guest.verifier(GUEST))).await?;
            let preview = s.preview(conn, &s.a).await;
            let key = Uuid::new_v4();
            let blocker = db.reconnect().await?;
            let claimant = db.reconnect().await?;
            let tx = blocker.begin().await?;
            tx.query_one_raw(sql!("SELECT id FROM precision_speed_claim_tickets WHERE verifier=$1 FOR UPDATE", preview.secret.verifier(TICKET))).await?;
            let end = if guest_first { guest_ms*1000 } else { session_us };
            let now = AtomicI64::new(end-1);
            let samples = AtomicUsize::new(0);
            let clock = || { samples.fetch_add(1, Ordering::Relaxed); now.load(Ordering::Relaxed) };
            let confirm = || ClaimInput::Confirm { result:s.saved.result_id, action:key, ticket:&preview.secret };
            let waiting = account.run(&claimant, confirm(), Some(&s.policy), Some(&clock));
            let release = async {
                lock_order::wait_for_blocker(conn, &tx, "SELECT * FROM precision_speed_claim_tickets WHERE deployment_id").await;
                assert_eq!(samples.load(Ordering::Relaxed), 0);
                now.store(end,Ordering::Relaxed);
                tx.commit().await.unwrap();
            };
            let (rejected, ()) = tokio::join!(waiting, release);
            assert!(matches!(rejected, Err(StoreError::Denied(Denial::Unauthenticated))));
            assert_eq!(samples.load(Ordering::Relaxed), 1);
            assert_eq!(s.lookup(conn, &s.a, key, s.f.now+1).await.unwrap(), Receipt::Unresolved);
            blocker.close().await?; claimant.close().await?;
        }
        conn.execute_raw(sql!("UPDATE miniapp_sessions SET expires_at=clock_timestamp()-interval '1 second' WHERE user_id=$1", s.a.user_id())).await?;
        let count = AtomicUsize::new(0);
        let clock = || { count.fetch_add(1, Ordering::Relaxed); (s.f.now+2) as i64*1000 };
        assert!(matches!(account.run(conn, ClaimInput::Receipt(Uuid::new_v4()), None, Some(&clock)).await, Err(StoreError::Denied(Denial::Unauthenticated))));
        assert_eq!(count.load(Ordering::Relaxed),0);
        let actions: i64 = conn.query_one_raw(sql!("SELECT count(*) FROM precision_speed_claim_actions")).await?.unwrap().try_get_by_index(0)?;
        assert_eq!(actions,0);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_ticket_lock_expiry_and_withdrawn_guest_identity() {
    db::Scope::run_with::<PrivateSchema, _>(async |db| {
        let s = Setup::new(db.db()).await;
        s.f.run(db.db(), s.f.now, Target::Consent, async |g| {
            s.f.withdraw(g, Uuid::new_v4()).await
        })
        .await
        .unwrap();
        let p = s.preview(db.db(), &s.a).await;
        let first = db.reconnect().await?;
        let second = db.reconnect().await?;
        let barrier = first.begin().await?;
        barrier
            .query_one_raw(sql!(
                "SELECT id FROM precision_speed_claim_tickets WHERE verifier=$1 FOR UPDATE",
                p.secret.verifier(TICKET)
            ))
            .await?;
        let at = AtomicI64::new((p.expires_at_ms as i64 - 1) * 1000);
        let account = s.authority(&s.a);
        let clock = || at.load(Ordering::Relaxed);
        let action = Uuid::new_v4();
        let attempt = account.run(
            &second,
            ClaimInput::Confirm {
                result: s.saved.result_id,
                action,
                ticket: &p.secret,
            },
            Some(&s.policy),
            Some(&clock),
        );
        let release = async {
            lock_order::wait_for_blocker(
                db.db(),
                &barrier,
                "SELECT * FROM precision_speed_claim_tickets WHERE deployment_id",
            )
            .await;
            at.store(p.expires_at_ms as i64 * 1000, Ordering::Relaxed);
            barrier.commit().await.unwrap();
        };
        let (result, ()) = tokio::join!(attempt, release);
        assert!(matches!(
            result.unwrap(),
            ClaimReply::Receipt(Receipt::Unresolved)
        ));
        assert_eq!(
            s.lookup(db.db(), &s.a, action, p.expires_at_ms)
                .await
                .unwrap(),
            Receipt::Unresolved
        );
        let g = s.authority(&s.b);
        let ClaimReply::Preview(q) = g
            .run(
                db.db(),
                ClaimInput::Preview(s.saved.result_id),
                Some(&s.policy),
                Some(&clock),
            )
            .await
            .unwrap()
        else {
            panic!("未能用仍有效的游客身份预览")
        };
        let won = g
            .run(
                db.db(),
                ClaimInput::Confirm {
                    result: s.saved.result_id,
                    action: Uuid::new_v4(),
                    ticket: &q.secret,
                },
                Some(&s.policy),
                Some(&clock),
            )
            .await
            .unwrap();
        assert!(matches!(won, ClaimReply::Receipt(Receipt::Applied(_))));
        db.db()
            .execute_raw(sql!(
                "UPDATE precision_speed_guest_credentials SET revoked=true WHERE verifier=$1",
                s.guest.verifier(GUEST)
            ))
            .await?;
        assert!(matches!(
            s.lookup(db.db(), &s.a, action, p.expires_at_ms).await,
            Err(StoreError::Denied(Denial::Unauthenticated))
        ));
        first.close().await?;
        second.close().await?;
        Ok(())
    })
    .await
    .unwrap();
}
