use std::sync::atomic::{AtomicU64, Ordering};

use migration::{MigrationTrait, MigratorTrait};

use crate::platform::applications::AppId;

use super::*;
use crate::miniapps::precision_speed::results::scope::canonical_v4;

#[path = "../../../../../tests/common/db.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "复用独享 PostgreSQL 护栏，不注册生产迁移"
)]
pub(super) mod db;
#[path = "../../../../../tests/common/lock_order.rs"]
#[allow(clippy::duplicate_mod, reason = "与平台用例共用真实锁等待探针")]
pub(super) mod lock_order;

// 直接挂载生产迁移包装，保留正式账本名，但不占用共享的迁移登记。
macro_rules! mount_migration {
    ($name:ident) => {
        #[allow(elided_lifetimes_in_paths, clippy::wildcard_imports)]
        mod $name {
            mod sea_orm_migration {
                pub(super) use migration::MigrationName;
                pub(super) mod prelude {
                    pub(in super::super) use migration::*;
                }
                pub(super) mod util {
                    pub(in super::super) fn get_file_stem(path: &str) -> &str {
                        std::path::Path::new(path)
                            .file_stem()
                            .and_then(std::ffi::OsStr::to_str)
                            .expect("迁移包装应有文件名")
                    }
                }
            }
            include!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migration/src/",
                stringify!($name),
                ".rs"
            ));
        }
    };
}

mount_migration!(m20261201_014642_create_precision_speed_private_results);
mount_migration!(m20261201_021151_scope_precision_speed_private_claims);
mount_migration!(m20261201_024618_store_precision_speed_public_results);
mount_migration!(m20261201_110000_scope_precision_speed_public_cohorts);
mount_migration!(m20261202_030000_precision_speed_result_reporting_prefs);

pub(super) struct PrivateSchema;
pub(super) struct WithPublicationSchema;
pub(super) struct WithCohortSchema;

impl MigratorTrait for PrivateSchema {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261201_014642_create_precision_speed_private_results::Migration),
            Box::new(m20261201_021151_scope_precision_speed_private_claims::Migration),
            Box::new(m20261202_030000_precision_speed_result_reporting_prefs::Migration),
        ]
    }
}

impl MigratorTrait for WithPublicationSchema {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = PrivateSchema::migrations();
        migrations.push(Box::new(
            m20261201_024618_store_precision_speed_public_results::Migration,
        ));
        migrations
    }
}

impl MigratorTrait for WithCohortSchema {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = WithPublicationSchema::migrations();
        migrations.push(Box::new(
            m20261201_110000_scope_precision_speed_public_cohorts::Migration,
        ));
        migrations
    }
}

#[tokio::test]
async fn postgres_private_migration_round_trip() {
    db::Scope::run_with::<PrivateSchema, _>(async |scope| {
        PrivateSchema::down(scope.db(), Some(3)).await?;
        let present: bool = scope
            .db()
            .query_one_raw(sql!(
                "SELECT to_regclass('precision_speed_reporting_subjects') IS NOT NULL
            OR to_regclass('precision_speed_private_rounds') IS NOT NULL
            OR to_regclass('precision_speed_private_actions') IS NOT NULL"
            ))
            .await?
            .unwrap()
            .try_get_by_index(0)?;
        assert!(!present);
        PrivateSchema::up(scope.db(), None).await?;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_forward_scope_migration_accepts_clean_and_rejects_cross_scope_links() {
    db::Scope::run_with::<PrivateSchema, _>(async |scope| {
        let conn = scope.db();
        let f = Fixture::new();
        let StoredSave::Created(saved) = f
            .run(conn, f.now, Target::OriginRound(f.round), async |s| {
                f.save(s, f.round, &f.summary).await
            })
            .await
            .unwrap()
        else {
            panic!("无基线成绩")
        };
        let ids = conn
            .query_one_raw(sql!(
                "SELECT origin_id FROM precision_speed_private_rounds WHERE result_id=$1",
                saved.result_id
            ))
            .await?
            .unwrap();
        let origin: i64 = ids.try_get("", "origin_id")?;
        let native = f.credential.scope;
        let tx = conn.begin().await?;
        let other_app = lock_subject(
            &tx,
            Scope {
                app: AppId::new(Uuid::new_v4()).unwrap(),
                subject: Subject::Account(Uuid::new_v4()),
                ..native
            },
        )
        .await
        .unwrap()
        .id;
        let other_deploy = lock_subject(
            &tx,
            Scope {
                deployment: Uuid::new_v4(),
                subject: Subject::Guest(Uuid::new_v4()),
                ..native
            },
        )
        .await
        .unwrap()
        .id;
        tx.commit().await?;
        for (column, wrong) in [("owner_id", other_app), ("origin_id", other_deploy)] {
            let set_wrong = Statement::from_sql_and_values(
                DbBackend::Postgres,
                format!("UPDATE precision_speed_private_rounds SET {column}=$1 WHERE result_id=$2"),
                [wrong.into(), saved.result_id.into()],
            );
            let err = conn.execute_raw(set_wrong.clone()).await.unwrap_err();
            assert!(matches!(
                err.sql_err(),
                Some(sea_orm::SqlErr::ForeignKeyConstraintViolation(_))
            ));
            PrivateSchema::down(conn, Some(2)).await?;
            assert_eq!(conn.execute_raw(set_wrong).await?.rows_affected(), 1);
            assert!(PrivateSchema::up(conn, None).await.is_err());
            let restore = Statement::from_sql_and_values(
                DbBackend::Postgres,
                format!("UPDATE precision_speed_private_rounds SET {column}=$1 WHERE result_id=$2"),
                [origin.into(), saved.result_id.into()],
            );
            conn.execute_raw(restore).await?;
            PrivateSchema::up(conn, None).await?;
            assert!(
                f.run(
                    conn,
                    f.now,
                    Target::OwnerResult(saved.result_id),
                    async |s| s.own(saved.result_id).await
                )
                .await
                .unwrap()
                .is_some()
            );
        }
        Ok(())
    })
    .await
    .unwrap();
}

const TTL: u64 = 100_000;

pub(super) struct Fixture {
    pub(super) credential: CredentialFacts,
    pub(super) start: u64,
    pub(super) now: u64,
    pub(super) policy: ReportingPolicy,
    pub(super) method: Revision,
    pub(super) summary: Summary,
    pub(super) round: Uuid,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../fixture.json")).unwrap();
        let now = data["clockMs"].as_u64().unwrap();
        let app = AppId::new(data["apps"]["a"]["id"].as_str().unwrap().parse().unwrap()).unwrap();
        let scope = Scope {
            deployment: Uuid::new_v4(),
            app,
            subject: Subject::Guest(Uuid::new_v4()),
        };
        let score = &data["score"];
        let fixture_policy = &score["fixturePolicy"];
        let get = |k: &str| fixture_policy[k].as_u64().unwrap();
        Self {
            credential: CredentialFacts {
                scope,
                expires_at_ms: now + TTL * 2,
                revoked: false,
            },
            start: get("grantedAtMs"),
            now,
            policy: ReportingPolicy {
                retention_ms: get("retentionMs"),
                max_future_skew_ms: get("maxFutureSkewMs"),
                max_submit_age_ms: get("maxSubmitAgeMs"),
                max_readings: [1_000_000_000, 1_000_000_000, 6000],
            },
            // 方法口径版本取摘要的 methodId；登记表移除后不再有独立方法版本。
            method: token(score["summary"]["methodId"].as_str().unwrap()).unwrap(),
            summary: serde_json::from_value(score["summary"].clone()).unwrap(),
            round: canonical_v4(score["roundId"].as_str().unwrap()).unwrap(),
        }
    }

    pub(super) async fn run<T>(
        &self,
        db: &DatabaseConnection,
        at: u64,
        target: Target,
        work: impl AsyncFnOnce(LockedSubject<'_>) -> Result<T>,
    ) -> Result<T> {
        let scope = self.credential.scope;
        on_subject(
            db,
            &self.credential,
            scope.deployment,
            scope.app,
            target,
            || at,
            work,
        )
        .await
    }

    pub(super) async fn lock<T>(
        &self,
        tx: &DatabaseTransaction,
        at: u64,
        target: Target,
        work: impl AsyncFnOnce(LockedSubject<'_>) -> Result<T>,
    ) -> Result<T> {
        let scope = self.credential.scope;
        on_subject_tx(
            tx,
            &self.credential,
            scope.deployment,
            scope.app,
            target,
            || at,
            work,
        )
        .await
    }

    pub(super) async fn save(
        &self,
        locked: LockedSubject<'_>,
        round: Uuid,
        summary: &Summary,
    ) -> Result<StoredSave> {
        locked
            .save(&SaveInput { round, summary }, &self.policy, TTL)
            .await
    }
}

#[tokio::test]
async fn postgres_default_reporting_saves_without_consent_and_toggle_fences_new_rounds() {
    db::Scope::run_with::<WithCohortSchema, _>(async |db| {
        let a = Fixture::new();
        let mut b = Fixture::new();
        b.credential.scope.deployment = a.credential.scope.deployment;
        b.credential.scope.subject = Subject::Account(Uuid::new_v4());
        let conn = db.db();
        // 默认开启：没有同意代次也能私有保存。
        let StoredSave::Created(saved) = a
            .run(conn, a.now, Target::OriginRound(a.round), async |s| {
                a.save(s, a.round, &a.summary).await
            })
            .await
            .unwrap()
        else {
            panic!("未持久化原轮")
        };
        // 另一主体既看不到该轮，也不能用同一 round 键重放。
        assert!(
            b.run(
                conn,
                b.now,
                Target::OwnerResult(saved.result_id),
                async |s| s.own(saved.result_id).await
            )
            .await
            .unwrap()
            .is_none()
        );
        assert!(matches!(
            b.run(conn, b.now, Target::OriginRound(a.round), async |s| b
                .save(s, a.round, &a.summary)
                .await)
                .await
                .unwrap(),
            StoredSave::Created(_)
        ));
        assert_eq!(
            a.run(conn, a.now + 1, Target::OriginRound(a.round), async |s| a
                .save(s, a.round, &a.summary)
                .await)
                .await
                .unwrap(),
            StoredSave::Original(SaveEffect { ..saved.clone() })
        );
        let mut different = serde_json::to_value(&a.summary).unwrap();
        different["latencyMs"] = serde_json::json!(29);
        let different: Summary = serde_json::from_value(different).unwrap();
        let conflict = a
            .run(conn, a.now + 1, Target::OriginRound(a.round), async |s| {
                a.save(s, a.round, &different).await
            })
            .await;
        assert!(matches!(
            conflict,
            Err(StoreError::Denied(Denial::Conflict))
        ));
        assert!(matches!(
            a.run(conn, a.now + 1, Target::OriginRound(a.round), async |s| s
                .save_receipt(a.round)
                .await)
                .await
                .unwrap(),
            StoredSave::Original(_)
        ));

        // 关闭上报后：新轮次不写入，已存数据仍可读、可删。
        let key = Uuid::new_v4();
        let (enabled, original) = a
            .run(conn, a.now + 2, Target::Preference, async |s| {
                s.set_reporting(key, false).await
            })
            .await
            .unwrap();
        assert!(!enabled);
        assert!(!original);
        let next_round = Uuid::new_v4();
        assert_eq!(
            a.run(
                conn,
                a.now + 2,
                Target::OriginRound(next_round),
                async |s| { a.save(s, next_round, &a.summary).await }
            )
            .await
            .unwrap(),
            StoredSave::Disabled
        );
        assert!(
            a.run(
                conn,
                a.now + 2,
                Target::OriginRound(next_round),
                async |s| { Ok(s.round(next_round).unwrap().is_none()) }
            )
            .await
            .unwrap()
        );
        assert!(
            a.run(
                conn,
                a.now + 2,
                Target::OwnerResult(saved.result_id),
                async |s| s.own(saved.result_id).await
            )
            .await
            .unwrap()
            .is_some()
        );
        let action = Uuid::new_v4();
        let delete = async |s: LockedSubject<'_>| {
            s.delete(action, saved.result_id, &saved.private_revision, TTL)
                .await
        };
        assert_eq!(
            a.run(
                conn,
                a.now + 3,
                Target::Delete(saved.result_id, action),
                delete
            )
            .await
            .unwrap(),
            Some(a.now + 3)
        );
        assert_eq!(
            a.run(
                conn,
                a.now + 4,
                Target::OriginRound(Uuid::nil()),
                async |s| s.delete_receipt(action).await
            )
            .await
            .unwrap(),
            Some((saved.result_id, a.now + 3))
        );
        assert!(
            a.run(
                conn,
                a.now + 4,
                Target::OwnerResult(saved.result_id),
                async |s| s.own(saved.result_id).await
            )
            .await
            .unwrap()
            .is_none()
        );
        // 同动作键幂等；不同意图冲突。
        assert_eq!(
            a.run(conn, a.now + 5, Target::Preference, async |s| {
                s.set_reporting(key, false).await
            })
            .await
            .unwrap(),
            (false, true)
        );
        assert!(matches!(
            a.run(conn, a.now + 5, Target::Preference, async |s| {
                s.set_reporting(key, true).await
            })
            .await,
            Err(StoreError::Denied(Denial::Conflict))
        ));
        // 重新开启后新轮次恢复写入。
        let reopen = Uuid::new_v4();
        assert_eq!(
            a.run(conn, a.now + 5, Target::Preference, async |s| {
                s.set_reporting(reopen, true).await
            })
            .await
            .unwrap(),
            (true, false)
        );
        assert!(matches!(
            a.run(
                conn,
                a.now + 5,
                Target::OriginRound(next_round),
                async |s| { a.save(s, next_round, &a.summary).await }
            )
            .await
            .unwrap(),
            StoredSave::Created(_)
        ));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_save_and_toggle_serialize_in_both_orders() {
    db::Scope::run_with::<PrivateSchema, _>(async |db| {
        let writer = db.reconnect().await?;
        let waiting = db.reconnect().await?;
        for save_first in [true, false] {
            let f = Fixture::new();
            // 预先建好主体行，让竞争发生在行锁而不是并发插入的占位等待。
            f.run(&writer, f.now, Target::Preference, async |_| Ok(()))
                .await
                .unwrap();
            let tx = writer.begin().await.unwrap();
            let action = Uuid::new_v4();
            let saved = if save_first {
                let StoredSave::Created(effect) = f
                    .lock(&tx, f.now, Target::OriginRound(f.round), async |s| {
                        f.save(s, f.round, &f.summary).await
                    })
                    .await
                    .unwrap()
                else {
                    panic!("先行保存没有效果")
                };
                Some(effect)
            } else {
                f.lock(&tx, f.now, Target::Preference, async |s| {
                    s.set_reporting(action, false).await.map(|_| ())
                })
                .await
                .unwrap();
                None
            };
            let scope = f.credential.scope;
            let waiter = on_subject(
                &waiting,
                &f.credential,
                scope.deployment,
                scope.app,
                if save_first {
                    Target::Preference
                } else {
                    Target::OriginRound(f.round)
                },
                || f.now + 1,
                async |s| {
                    if save_first {
                        s.set_reporting(action, false).await.map(|_| ())
                    } else {
                        f.save(s, f.round, &f.summary).await.map(|_| ())
                    }
                },
            );
            let release = async {
                lock_order::wait_for_blocker(
                    db.db(),
                    &tx,
                    "SELECT id, clock_floor_ms FROM precision_speed_reporting_subjects",
                )
                .await;
                tx.commit().await.unwrap();
            };
            let (result, ()) = tokio::join!(waiter, release);
            if let Some(saved) = saved {
                assert!(result.is_ok());
                assert!(
                    f.run(
                        &writer,
                        f.now + 1,
                        Target::OwnerResult(saved.result_id),
                        async |s| s.own(saved.result_id).await
                    )
                    .await
                    .unwrap()
                    .is_some()
                );
            } else {
                assert!(result.is_ok());
                // 先关闭上报的写者先提交；随后保存读到关闭状态，不落库。
                assert!(
                    f.run(
                        &writer,
                        f.now + 1,
                        Target::OriginRound(f.round),
                        async |s| s.round(f.round).map(|row| row.is_none())
                    )
                    .await
                    .unwrap()
                );
            }
        }
        writer.close().await.unwrap();
        waiting.close().await.unwrap();
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_clock_is_read_after_wait_and_observed_expiry_does_not_revive() {
    db::Scope::run_with::<PrivateSchema, _>(async |db| {
        let mut f = Fixture::new();
        f.policy.retention_ms = 10;
        let writer = db.reconnect().await?;
        let waiting = db.reconnect().await?;
        f.run(&writer, f.now, Target::Preference, async |_| Ok(()))
            .await
            .unwrap();
        let tx = writer.begin().await.unwrap();
        let StoredSave::Created(saved) = f
            .lock(&tx, f.now, Target::OriginRound(f.round), async |s| {
                f.save(s, f.round, &f.summary).await
            })
            .await
            .unwrap()
        else {
            panic!("首写未生效")
        };
        let clock = AtomicU64::new(saved.retained_until_ms - 1);
        let scope = f.credential.scope;
        let reader = on_subject(
            &waiting,
            &f.credential,
            scope.deployment,
            scope.app,
            Target::OwnerResult(saved.result_id),
            || clock.load(Ordering::Relaxed),
            async |s| s.own(saved.result_id).await,
        );
        let release = async {
            lock_order::wait_for_blocker(
                db.db(),
                &tx,
                "SELECT id, clock_floor_ms FROM precision_speed_reporting_subjects",
            )
            .await;
            clock.store(saved.retained_until_ms, Ordering::Relaxed);
            tx.commit().await.unwrap();
        };
        let (read, ()) = tokio::join!(reader, release);
        assert!(read.unwrap().is_none());
        assert!(matches!(
            f.run(
                &writer,
                saved.retained_until_ms - 1,
                Target::OwnerResult(saved.result_id),
                async |s| s.own(saved.result_id).await
            )
            .await,
            Err(StoreError::Denied(Denial::Unavailable))
        ));
        assert_eq!(
            f.run(
                &writer,
                saved.retained_until_ms,
                Target::OriginRound(f.round),
                async |s| s.save_receipt(f.round).await
            )
            .await
            .unwrap(),
            StoredSave::Redacted {
                applied_at_ms: f.now
            }
        );
        writer.close().await.unwrap();
        waiting.close().await.unwrap();
        Ok(())
    })
    .await
    .unwrap();
}
