use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::miniapps::precision_speed::results::{
    private_store::tests::{
        Fixture, PrivateSchema, WithCohortSchema, WithPublicationSchema, db, lock_order,
    },
    public_projection::{PublicSnapshot, ordered_items},
};
use migration::MigratorTrait;

struct Setup {
    f: Fixture,
    saved: SaveEffect,
    session: Uuid,
}

impl Setup {
    async fn new(db: &DatabaseConnection) -> Self {
        let mut f = Fixture::new();
        f.credential.scope.subject = Subject::Account(Uuid::new_v4());
        f.credential.expires_at_ms = f.summary.completed_at_ms() + PUBLIC_WINDOW_MS + 100;
        f.policy.retention_ms = PUBLIC_WINDOW_MS + 100;
        let StoredSave::Created(saved) = f
            .run(db, f.now, Target::OriginRound(f.round), async |s| {
                f.save(s, f.round, &f.summary).await
            })
            .await
            .unwrap()
        else {
            panic!("未保存成绩")
        };
        Self {
            f,
            saved,
            session: Uuid::new_v4(),
        }
    }

    fn registration(&self) -> Registration {
        let (node, method) = self.f.summary.node_method();
        let Scope {
            deployment, app, ..
        } = self.f.credential.scope;
        Registration {
            deployment,
            app,
            node: node.to_owned(),
            method: method.to_owned(),
            method_revision: self.f.method.clone(),
            revision: self.f.method.clone(),
            node_label: "合成节点".to_owned(),
        }
    }

    fn authority<'a>(&'a self, registration: &'a Registration) -> Authority<'a> {
        let Scope {
            deployment, app, ..
        } = self.f.credential.scope;
        Authority {
            deployment,
            app,
            credential: &self.f.credential,
            session: self.session,
            session_expires_us: (self.f.credential.expires_at_ms as i64) * 1000,
            new_publications: true,
            registration: Ok(Some(registration)),
            revision_key: [42; 32],
            receipt_until_ms: self.f.credential.expires_at_ms - 1,
        }
    }

    async fn visible(
        &self,
        db: &DatabaseConnection,
        at: u64,
    ) -> Result<Vec<(u64, u64, u64, Uuid)>> {
        let tx = db
            .begin_with_config(
                Some(IsolationLevel::RepeatableRead),
                Some(AccessMode::ReadOnly),
            )
            .await?;
        let Scope {
            deployment, app, ..
        } = self.f.credential.scope;
        let as_of = TransactionTime::new(at, 0)?;
        let current = read_current(&tx, deployment, app, self.saved.result_id, as_of).await?;
        let facts = current
            .iter()
            .map(|fact| {
                let (node, method) = self.f.summary.node_method();
                assert_eq!(
                    fact.registration_scope(),
                    (deployment, app, node, method, self.f.method.as_str())
                );
                assert!(matches!(
                    fact.fact(Err(Denial::Unavailable)),
                    Err(StoreError::Denied(Denial::Unavailable))
                ));
                fact.fact(Ok(true))
            })
            .collect::<Result<Vec<_>>>()?;
        let keys = ordered_items(
            app,
            Ok(PublicSnapshot {
                app,
                as_of,
                publications: &facts,
            }),
        )
        .unwrap()
        .iter()
        .map(|item| item.order_key())
        .collect();
        tx.commit().await?;
        Ok(keys)
    }
}

async fn preview(s: &Setup, a: &Authority<'_>, db: &DatabaseConnection, at: u64) -> Preview {
    a.preview(db, s.saved.result_id, Some(&|| at as i64 * 1000))
        .await
        .unwrap()
}

#[tokio::test]
async fn postgres_public_store_lifecycle_and_original_effect() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let db = scope.db();
        let s = Setup::new(db).await;
        let mut reg = s.registration();
        let a = s.authority(&reg);
        let t = s.f.now;
        let id = s.saved.result_id;
        let p = preview(&s, &a, db, t).await;
        assert!(p.material.is_some());
        assert_eq!(p.fixed_expires_at_ms, s.f.summary.completed_at_ms() + PUBLIC_WINDOW_MS);
        assert_eq!(preview(&s, &a, db, t + 1).await.effect, p.effect);
        let counts = db.query_one_raw(sql!("SELECT (SELECT count(*) FROM precision_speed_public_results) AS rows,
            (SELECT count(*) FROM precision_speed_public_actions) AS actions, clock_floor_ms FROM precision_speed_reporting_subjects")).await?.unwrap();
        assert_eq!((counts.try_get::<i64>("", "rows")?, counts.try_get::<i64>("", "actions")?, counts.try_get::<i64>("", "clock_floor_ms")?), (0, 0, t as i64));
        let operate = async |a: &Authority<'_>, at, action, key, version: &str| {
            a.run(db, Request::Confirm { action, id, key, expected: version, allow_first: true }, Some(&|| at as i64 * 1000)).await
        };
        let lookup = async |a: &Authority<'_>, at, action, key| {
            a.run(db, Request::Receipt { action, key }, Some(&|| at as i64 * 1000)).await
        };
        let key = Uuid::new_v4();
        assert_eq!(lookup(&a, t + 1, Action::Publish, key).await.unwrap(), Receipt::Unresolved);
        assert_eq!(s.f.run(db, t + 1, Target::Publication(id, Action::Publish, key), async |l| {
            a.apply(l, Action::Publish, id, key, &p.effect.revision, false).await
        }).await.unwrap(), Receipt::Unresolved);
        operate(&a, t + 1, Action::Withdraw, Uuid::new_v4(), &p.effect.revision).await.unwrap();
        assert_eq!(preview(&s, &a, db, t + 1).await.effect, p.effect);
        for outside in [Scope { deployment: Uuid::new_v4(), ..s.f.credential.scope }, Scope { app: AppId::new(Uuid::new_v4()).unwrap(), ..s.f.credential.scope }, Scope { subject: Subject::Account(Uuid::new_v4()), ..s.f.credential.scope }] {
            let credential = CredentialFacts { scope: outside, ..s.f.credential };
            let wrong = Authority { deployment: outside.deployment, app: outside.app, credential: &credential, ..a };
            assert!(matches!(wrong.preview(db, id, Some(&|| (t + 1) as i64 * 1000)).await, Err(StoreError::Denied(Denial::NotFound))));
            assert!(matches!(operate(&wrong, t + 1, Action::Publish, key, &p.effect.revision).await, Err(StoreError::Denied(Denial::NotFound))));
            assert_eq!(lookup(&wrong, t + 1, Action::Publish, key).await.unwrap(), Receipt::Unresolved);
        }
        let guest = CredentialFacts { scope: Scope { subject: Subject::Guest(Uuid::new_v4()), ..s.f.credential.scope }, ..s.f.credential };
        let wrong = Authority { credential: &guest, ..a };
        assert!(matches!(operate(&wrong, t + 1, Action::Publish, key, &p.effect.revision).await, Err(StoreError::Denied(Denial::Unauthenticated))));
        let absent = Authority { registration: Ok(None), ..a };
        assert!(matches!(operate(&absent, t + 1, Action::Publish, key, &p.effect.revision).await, Err(StoreError::Denied(Denial::Ineligible))));
        let unavailable = Authority { registration: Err(Denial::Unavailable), ..a };
        assert!(matches!(operate(&unavailable, t + 1, Action::Publish, key, &p.effect.revision).await, Err(StoreError::Denied(Denial::Unavailable))));
        db.execute_raw(sql!("UPDATE precision_speed_private_rounds SET private_revision=gen_random_uuid() WHERE result_id=$1", id)).await?;
        assert!(matches!(operate(&a, t + 1, Action::Publish, key, &p.effect.revision).await, Err(StoreError::Denied(Denial::RevisionConflict))));
        let replacement = preview(&s, &a, db, t + 1).await;
        assert_ne!(replacement.effect.revision, p.effect.revision);
        db.execute_raw(sql!("UPDATE precision_speed_private_rounds SET private_revision=$2 WHERE result_id=$1", id, Uuid::parse_str(s.saved.private_revision.as_str()).unwrap())).await?;
        let first = operate(&a, t + 2, Action::Publish, key, &p.effect.revision).await.unwrap();
        let first_sample = s.visible(db, t + 2).await.unwrap();
        assert_eq!(first_sample.len(), 1);
        assert_ne!(first_sample[0].3, id);
        let current = preview(&s, &a, db, t + 3).await;
        operate(&a, t + 3, Action::Publish, Uuid::new_v4(), &current.effect.revision).await.unwrap();
        assert_eq!(s.visible(db, t + 3).await.unwrap(), first_sample);
        let paused = Authority { new_publications: false, registration: Err(Denial::Unavailable), ..a };
        assert_eq!(operate(&paused, t + 3, Action::Publish, key, &p.effect.revision).await.unwrap(), first);
        let other_session = Authority { session: Uuid::new_v4(), ..a };
        assert_eq!(lookup(&other_session, t + 3, Action::Publish, key).await.unwrap(), Receipt::Unresolved);
        assert_eq!(operate(&other_session, t + 3, Action::Publish, key, &current.effect.revision).await.unwrap(), Receipt::Unresolved);
        assert!(matches!(operate(&a, t + 3, Action::Publish, key, &current.effect.revision).await, Err(StoreError::Denied(Denial::Conflict))));
        let reader = scope.reconnect().await?;
        let old_view = reader.begin_with_config(Some(IsolationLevel::RepeatableRead), Some(AccessMode::ReadOnly)).await?;
        let scope_key = s.f.credential.scope;
        let as_of = TransactionTime::new(t + 4, 0).unwrap();
        assert!(read_current(&old_view, scope_key.deployment, scope_key.app, id, as_of).await.unwrap().is_some());
        operate(&paused, t + 4, Action::Withdraw, Uuid::new_v4(), &current.effect.revision).await.unwrap();
        assert!(read_current(&old_view, scope_key.deployment, scope_key.app, id, as_of).await.unwrap().is_some());
        old_view.commit().await?;
        assert!(s.visible(&reader, t + 4).await.unwrap().is_empty());
        reader.close().await?;
        assert!(matches!(operate(&a, t + 4, Action::Publish, Uuid::new_v4(), &p.effect.revision).await, Err(StoreError::Denied(Denial::RevisionConflict))));
        assert_eq!(lookup(&a, t + 4, Action::Publish, key).await.unwrap(), first);
        let fresh = preview(&s, &a, db, t + 4).await;
        reg.node_label = "替换标签".to_owned();
        let a = s.authority(&reg);
        assert!(matches!(operate(&a, t + 5, Action::Publish, Uuid::new_v4(), &fresh.effect.revision).await, Err(StoreError::Denied(Denial::RevisionConflict))));
        let fresh = preview(&s, &a, db, t + 5).await;
        let again = operate(&a, t + 5, Action::Publish, Uuid::new_v4(), &fresh.effect.revision).await.unwrap();
        let Receipt::Applied { effect: Some(effect), .. } = again else { panic!("未再发") };
        assert_eq!(effect.expires_at_ms, Some(s.f.summary.completed_at_ms() + PUBLIC_WINDOW_MS));
        let second_sample = s.visible(db, t + 5).await.unwrap();
        assert_ne!(second_sample[0].3, first_sample[0].3);
        assert!(matches!(operate(&a, t + 5, Action::Withdraw, Uuid::new_v4(), &current.effect.revision).await, Err(StoreError::Denied(Denial::RevisionConflict))));
        assert_eq!(lookup(&a, t + 5, Action::Publish, key).await.unwrap(), first);
        let owned = s.f.run(db, t + 5, Target::OwnerResult(id), async |l| l.own(id).await).await.unwrap().unwrap();
        assert_eq!(owned.revision, s.saved.private_revision);
        let deadline = effect.expires_at_ms.unwrap();
        assert_eq!(s.visible(db, deadline - 1).await.unwrap(), second_sample);
        assert!(s.visible(db, deadline).await.unwrap().is_empty());
        let private_end = deadline - 1;
        db.execute_raw(sql!("UPDATE precision_speed_private_rounds SET retained_until_ms=$2 WHERE result_id=$1", id, private_end as i64)).await?;
        assert_eq!(s.visible(db, private_end - 1).await.unwrap(), second_sample);
        assert!(s.visible(db, private_end).await.unwrap().is_empty());
        assert_eq!(lookup(&a, deadline, Action::Publish, key).await.unwrap(), Receipt::Applied { at: t+2, effect: None });
        assert_eq!(lookup(&a, a.receipt_until_ms, Action::Publish, key).await.unwrap(), Receipt::Unresolved);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_publication_prepared_projections_survive_cohort_ddl() {
    db::Scope::run_with::<WithPublicationSchema, _>(async |scope| {
        let reader = scope.db();
        let writer = scope.reconnect().await?;
        let pool = reader.get_postgres_connection_pool();
        let mut parked = Vec::new();
        for _ in 0..4 {
            parked.push(pool.acquire().await.expect("隔离连接池应能保留四条连接"));
        }
        let pid = async |db: &DatabaseConnection| -> Result<i32> {
            Ok(db.query_one_raw(sql!("SELECT pg_backend_pid()")).await?.ok_or(StoreError::Invariant)?.try_get_by_index(0)?)
        };
        let original_pid = pid(reader).await.unwrap();
        assert_ne!(original_pid, pid(&writer).await.unwrap());
        let exercise = async |after_ddl: bool| {
            let s = Setup::new(reader).await;
            let at = s.f.now;
            let id = s.saved.result_id;
            let reg = s.registration();
            let a = s.authority(&reg);
            let operate = async |action, at, expected: &str| {
                a.run(reader, Request::Confirm { action, id, key: Uuid::new_v4(), expected, allow_first: true },
                    Some(&|| at as i64 * 1000)).await.unwrap()
            };
            let vacant = preview(&s, &a, reader, at).await;
            operate(Action::Publish, at + 1, &vacant.effect.revision).await;
            assert_eq!(s.visible(reader, at + 1).await.unwrap().len(), 1);
            let published = preview(&s, &a, reader, at + 2).await;
            operate(Action::Withdraw, at + 2, &published.effect.revision).await;
            assert!(s.visible(reader, at + 2).await.unwrap().is_empty());
            let retired = preview(&s, &a, reader, at + 3).await;
            operate(Action::Publish, at + 3, &retired.effect.revision).await;
            let sc = s.f.credential.scope;
            if after_ddl {
                let row = reader.query_one_raw(sql!("SELECT sample_node,sample_method FROM precision_speed_public_results
                    WHERE deployment_id=$1 AND app_id=$2 AND result_id=$3", sc.deployment, sc.app.as_uuid(), id)).await.unwrap().unwrap();
                let (node, method) = s.f.summary.node_method();
                assert_eq!(row.try_get::<String>("", "sample_node").unwrap(), node);
                assert_eq!(row.try_get::<String>("", "sample_method").unwrap(), method);
            }
            let delete = Uuid::new_v4();
            assert_eq!(s.f.run(reader, at + 4, Target::Delete(id, delete), async |l| l.delete(delete, id, &s.saved.private_revision, 100).await).await.unwrap(), Some(at + 4));
            assert!(s.visible(reader, at + 4).await.unwrap().is_empty());
            if after_ddl {
                let row = reader.query_one_raw(sql!("SELECT p.sample_node IS NULL AND p.sample_method IS NULL AND p.material IS NULL AND p.publication_id IS NULL
                    AND r.sample_node IS NULL AND r.sample_method IS NULL AND r.summary IS NULL AND r.deleted_at_ms IS NOT NULL AS cleared
                    FROM precision_speed_public_results p JOIN precision_speed_private_rounds r USING (deployment_id,app_id,result_id)
                    WHERE p.deployment_id=$1 AND p.app_id=$2 AND p.result_id=$3", sc.deployment, sc.app.as_uuid(), id)).await.unwrap().unwrap();
                assert!(row.try_get::<bool>("", "cleared").unwrap());
            }
        };
        let prepared = async || -> std::result::Result<Vec<String>, DbErr> {
            reader.query_all_raw(sql!("SELECT name FROM pg_prepared_statements WHERE statement LIKE '%precision_speed_%'
                AND (statement LIKE '%SELECT owner_id, result_id, private_revision,%'
                OR statement LIKE '%RETURNING owner_id, result_id, private_revision,%'
                OR statement LIKE '%SELECT generation, publication_id, source_revision,%'
                OR statement LIKE '%RETURNING generation, publication_id, source_revision,%'
                OR statement LIKE '%SELECT p.generation, p.publication_id, p.source_revision,%')
                AND statement NOT LIKE '%pg_prepared_statements%' ORDER BY name")).await?.iter()
                .map(|row| row.try_get_by_index(0)).collect()
        };
        exercise(false).await;
        let warmed = prepared().await?;
        assert_eq!(warmed.len(), 9);
        WithCohortSchema::up(&writer, None).await?;
        assert_eq!(pid(reader).await.unwrap(), original_pid);
        exercise(true).await;
        assert_eq!(pid(reader).await.unwrap(), original_pid);
        assert_eq!(prepared().await?, warmed);
        drop(parked);
        writer.close().await?;
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_publish_and_private_delete_serialize_in_both_orders() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        for publish_first in [true, false] {
            let s = Setup::new(scope.db()).await;
            let reg = s.registration();
            let a = s.authority(&reg);
            let id = s.saved.result_id;
            let t = s.f.now;
            let version = preview(&s, &a, scope.db(), t).await.effect.revision;
            let pk = Uuid::new_v4();
            let dk = Uuid::new_v4();
            let pt = Target::Publication(id, Action::Publish, pk);
            let dt = Target::Delete(id, dk);
            let writer = scope.reconnect().await?;
            let contender = scope.reconnect().await?;
            let reader = scope.reconnect().await?;
            let barrier = writer.begin().await?;
            let calls = AtomicU64::new(0);
            let at = || {
                calls.fetch_add(1, Ordering::Relaxed);
                t + 2
            };
            let sc = s.f.credential.scope;
            let release = async |barrier: DatabaseTransaction| {
                lock_order::wait_for_blocker(
                    scope.db(),
                    &barrier,
                    "SELECT id, clock_floor_ms FROM precision_speed_reporting_subjects",
                )
                .await;
                assert_eq!(calls.load(Ordering::Relaxed), 0);
                barrier.commit().await.unwrap();
            };
            let receipt = if publish_first {
                assert!(matches!(
                    s.f.lock(&barrier, t + 1, pt, async |l| a
                        .mutate(l, Action::Publish, id, pk, &version)
                        .await)
                        .await
                        .unwrap(),
                    Receipt::Applied { .. }
                ));
                let pending = on_subject(
                    &contender,
                    &s.f.credential,
                    sc.deployment,
                    sc.app,
                    dt,
                    at,
                    async |l| l.delete(dk, id, &s.saved.private_revision, 100).await,
                );
                let (result, ()) = tokio::join!(pending, release(barrier));
                assert_eq!(result.unwrap(), Some(t + 2));
                Receipt::Applied {
                    at: t + 1,
                    effect: None,
                }
            } else {
                assert_eq!(
                    s.f.lock(&barrier, t + 1, dt, async |l| l
                        .delete(dk, id, &s.saved.private_revision, 100)
                        .await)
                        .await
                        .unwrap(),
                    Some(t + 1)
                );
                let pending = on_subject(
                    &contender,
                    &s.f.credential,
                    sc.deployment,
                    sc.app,
                    pt,
                    at,
                    async |l| a.mutate(l, Action::Publish, id, pk, &version).await,
                );
                let (result, ()) = tokio::join!(pending, release(barrier));
                assert!(matches!(result, Err(StoreError::Denied(Denial::NotFound))));
                Receipt::Unresolved
            };
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            assert_eq!(
                s.f.run(
                    &reader,
                    t + 2,
                    Target::PublicationReceipt(Action::Publish, pk),
                    async |l| a.lookup(l, Action::Publish, pk).await
                )
                .await
                .unwrap(),
                receipt
            );
            assert!(s.visible(&reader, t + 2).await.unwrap().is_empty());
            writer.close().await?;
            contender.close().await?;
            reader.close().await?;
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_confirm_and_withdraw_serialize_without_rewriting_original_receipts() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let writer = scope.reconnect().await?;
        let contender = scope.reconnect().await?;
        let reader = scope.db();
        for first in [Action::Publish, Action::Withdraw] {
            let s = Setup::new(reader).await;
            let reg = s.registration();
            let a = s.authority(&reg);
            let id = s.saved.result_id;
            let t = s.f.now;
            let read_receipt = async |action, key| {
                a.run(
                    reader,
                    Request::Receipt { action, key },
                    Some(&|| (t + 4) as i64 * 1000),
                )
                .await
                .unwrap()
            };
            let initial = if first == Action::Withdraw {
                let key = Uuid::new_v4();
                let revision = preview(&s, &a, reader, t).await.effect.revision;
                let receipt = a
                    .run(
                        reader,
                        Request::Confirm {
                            action: Action::Publish,
                            id,
                            key,
                            expected: &revision,
                            allow_first: true,
                        },
                        Some(&|| (t + 1) as i64 * 1000),
                    )
                    .await
                    .unwrap();
                Some((key, receipt))
            } else {
                None
            };
            let second = if first == Action::Publish {
                Action::Withdraw
            } else {
                Action::Publish
            };
            let revision = preview(&s, &a, reader, t + 1).await.effect.revision;
            let winner = Uuid::new_v4();
            let loser = Uuid::new_v4();
            let barrier = writer.begin().await?;
            let won =
                s.f.lock(
                    &barrier,
                    t + 2,
                    Target::Publication(id, first, winner),
                    async |locked| a.mutate(locked, first, id, winner, &revision).await,
                )
                .await
                .unwrap();
            let calls = AtomicU64::new(0);
            let clock = || {
                calls.fetch_add(1, Ordering::Relaxed);
                (t + 3) as i64 * 1000
            };
            let wait = a.run(
                &contender,
                Request::Confirm {
                    action: second,
                    id,
                    key: loser,
                    expected: &revision,
                    allow_first: true,
                },
                Some(&clock),
            );
            let release = async {
                lock_order::wait_for_blocker(
                    reader,
                    &barrier,
                    "SELECT id, clock_floor_ms FROM precision_speed_reporting_subjects",
                )
                .await;
                assert_eq!(calls.load(Ordering::Relaxed), 0);
                barrier.commit().await.unwrap();
            };
            let (lost, ()) = tokio::join!(wait, release);
            assert!(matches!(
                lost,
                Err(StoreError::Denied(Denial::RevisionConflict))
            ));
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            assert_eq!(
                s.visible(reader, t + 4).await.unwrap().len(),
                usize::from(first == Action::Publish)
            );
            assert!(matches!(
                won,
                Receipt::Applied {
                    effect: Some(_),
                    ..
                }
            ));
            assert_eq!(read_receipt(first, winner).await, won);
            assert_eq!(read_receipt(second, loser).await, Receipt::Unresolved);
            if let Some((key, receipt)) = initial {
                assert_eq!(read_receipt(Action::Publish, key).await, receipt);
            }
        }
        writer.close().await?;
        contender.close().await?;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_public_clock_is_sampled_after_last_lock_at_deadline() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let s = Setup::new(scope.db()).await;
        let registration = s.registration();
        let a = s.authority(&registration);
        let id = s.saved.result_id;
        let t = s.f.now;
        let fixed = s.f.summary.completed_at_ms() + PUBLIC_WINDOW_MS;
        let expired_session = Authority {
            session_expires_us: t as i64 * 1000 + 1,
            ..a
        };
        assert!(
            expired_session
                .preview(scope.db(), id, Some(&|| t as i64 * 1000))
                .await
                .is_ok()
        );
        assert!(matches!(
            expired_session
                .preview(scope.db(), id, Some(&|| t as i64 * 1000 + 1))
                .await,
            Err(StoreError::Denied(Denial::Unauthenticated))
        ));
        let first = preview(&s, &a, scope.db(), t).await;
        let apply = async |action, at, version: &str| {
            a.run(
                scope.db(),
                Request::Confirm {
                    action,
                    id,
                    key: Uuid::new_v4(),
                    expected: version,
                    allow_first: true,
                },
                Some(&|| at as i64 * 1000),
            )
            .await
            .unwrap()
        };
        apply(Action::Publish, t + 1, &first.effect.revision).await;
        let published = preview(&s, &a, scope.db(), t + 1).await;
        apply(Action::Withdraw, t + 2, &published.effect.revision).await;
        let version = preview(&s, &a, scope.db(), fixed - 1).await.effect.revision;
        let prior = scope.reconnect().await?;
        let following = scope.reconnect().await?;
        let barrier = prior.begin().await?;
        assert!(
            current(&barrier, s.f.credential.scope, id, true)
                .await
                .unwrap()
                .is_some()
        );
        let calls = AtomicU64::new(0);
        let now = AtomicU64::new(fixed - 1);
        let clock = || {
            calls.fetch_add(1, Ordering::Relaxed);
            now.load(Ordering::Relaxed) as i64 * 1000
        };
        let key = Uuid::new_v4();
        let pending = a.run(
            &following,
            Request::Confirm {
                action: Action::Publish,
                id,
                key,
                expected: &version,
                allow_first: true,
            },
            Some(&clock),
        );
        let release = async {
            lock_order::wait_for_blocker(
                scope.db(),
                &barrier,
                publication_projection!("SELECT ", " FROM precision_speed_public_results"),
            )
            .await;
            assert_eq!(calls.load(Ordering::Relaxed), 0);
            now.store(fixed, Ordering::Relaxed);
            barrier.commit().await.unwrap();
        };
        let (result, ()) = tokio::join!(pending, release);
        assert!(matches!(
            result,
            Err(StoreError::Denied(Denial::Ineligible))
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            a.run(
                &following,
                Request::Receipt {
                    action: Action::Publish,
                    key
                },
                Some(&clock)
            )
            .await
            .unwrap(),
            Receipt::Unresolved
        );
        assert!(s.visible(&following, fixed).await.unwrap().is_empty());
        prior.close().await?;
        following.close().await?;
        Ok(())
    })
    .await
    .unwrap();
}

/// 兼容 PostgreSQL 18 的 RESTRICT(23001) 与旧版的 FOREIGN KEY(23503)：都表示外键仍被引用。
/// CHECK 约束被违反：按 SQLSTATE 判定，不按错误文案。
///
/// PostgreSQL 的错误消息随 `lc_messages` 本地化（中文实例报「违反检查约束」），
/// 用 `contains("check constraint")` 判会在非英文 locale 上恒假——测试红的是实例
/// 配置，不是约束是否存在。23514 是 `check_violation`，与 locale 无关。
fn is_check_violation(error: &sea_orm::DbErr) -> bool {
    use std::ops::Deref;
    if let sea_orm::DbErr::Exec(sea_orm::RuntimeErr::SqlxError(error))
    | sea_orm::DbErr::Query(sea_orm::RuntimeErr::SqlxError(error)) = error
        && let sea_orm::sqlx::Error::Database(database) = error.deref()
    {
        return database.code().as_deref() == Some("23514");
    }
    false
}

fn delete_is_restricted(error: &sea_orm::DbErr) -> bool {
    use std::ops::Deref;
    if let sea_orm::DbErr::Exec(sea_orm::RuntimeErr::SqlxError(error))
    | sea_orm::DbErr::Query(sea_orm::RuntimeErr::SqlxError(error)) = error
        && let sea_orm::sqlx::Error::Database(database) = error.deref()
    {
        return matches!(database.code().as_deref(), Some("23001" | "23503"));
    }
    false
}

#[tokio::test]
async fn postgres_public_migration_reversible_and_rejects_dirty_rows() {
    db::Scope::run_with::<PrivateSchema, _>(async |scope| {
        let db = scope.db();
        let s = Setup::new(db).await;
        WithPublicationSchema::up(db, None).await?;
        let count = db.query_one_raw(sql!("SELECT count(*) FROM precision_speed_public_results")).await?.unwrap().try_get_by_index::<i64>(0)?;
        assert_eq!(count, 0);
        let id = s.saved.result_id;
        let Scope { deployment, app, .. } = s.f.credential.scope;
        for (d, a) in [(Uuid::new_v4(), app.as_uuid()), (deployment, Uuid::new_v4())] {
            let result = db.execute_raw(sql!("INSERT INTO precision_speed_public_results
                (deployment_id, app_id, result_id, generation) VALUES ($1,$2,$3,$4)", d, a, id, Uuid::new_v4())).await;
            assert!(matches!(result.unwrap_err().sql_err(), Some(sea_orm::SqlErr::ForeignKeyConstraintViolation(_))));
        }
        let insert = sql!("INSERT INTO precision_speed_public_results (deployment_id, app_id, result_id, generation) VALUES ($1,$2,$3,$4)", deployment, app.as_uuid(), id, Uuid::new_v4());
        db.execute_raw(insert.clone()).await?;
        assert!(matches!(db.execute_raw(insert).await.unwrap_err().sql_err(), Some(sea_orm::SqlErr::UniqueConstraintViolation(_))));
        let err = db.execute_raw(sql!("UPDATE precision_speed_public_results SET publication_id=$1 WHERE result_id=$2", Uuid::new_v4(), id)).await.unwrap_err();
        assert!(is_check_violation(&err), "更新应被 CHECK 约束拒绝：{err:?}");
        let err = db.execute_raw(sql!("DELETE FROM precision_speed_private_rounds WHERE result_id=$1", id)).await.unwrap_err();
        // ON DELETE RESTRICT 在 PostgreSQL 18 报 restrict_violation(23001)，旧版报
        // foreign_key_violation(23503)；两者都表示同一约束：公开行仍引用私有轮次。
        // 同时锁定约束名，避免放宽为「任意删除错误」。
        assert!(delete_is_restricted(&err), "删除应被外键拒绝：{err:?}");
        let (sea_orm::DbErr::Exec(sea_orm::RuntimeErr::SqlxError(driver))
        | sea_orm::DbErr::Query(sea_orm::RuntimeErr::SqlxError(driver))) = &err
        else {
            panic!("{err:?}");
        };
        let sea_orm::sqlx::Error::Database(error) = driver.as_ref() else {
            panic!("{driver:?}");
        };
        assert_eq!(
            error.constraint(),
            Some("precision_speed_public_result_deployment_id_app_id_result__fkey")
        );
        WithPublicationSchema::down(db, Some(1)).await?;
        assert!(db.query_one_raw(sql!("SELECT to_regclass('precision_speed_public_results') IS NULL")).await?.unwrap().try_get_by_index::<bool>(0)?);
        WithPublicationSchema::up(db, None).await?;
        assert!(s.visible(db, s.f.now).await.unwrap().is_empty());
        Ok(())
    }).await.unwrap();
}
