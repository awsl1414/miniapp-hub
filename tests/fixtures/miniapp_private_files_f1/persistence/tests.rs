use std::{
    path::PathBuf,
    sync::atomic::{AtomicI64, Ordering},
};

use loco_rs::{
    app::AppContext,
    config::{Config, LocalStorageConfig, StorageConfig},
    environment::Environment,
    storage::create_storage_provider,
};
use migration::MigratorTrait;
use sea_orm::ConnectionTrait;

#[allow(
    clippy::duplicate_mod,
    reason = "内联测试与集成测试共用护栏，不把测试数据库入口加入应用模块"
)]
#[path = "../../../common/db.rs"]
mod db_guard;

use super::reap::ReapSummary;
use super::*;

#[allow(
    clippy::duplicate_mod,
    reason = "内联模型测试与 HTTP 测试共用 PostgreSQL 锁观测"
)]
#[path = "../../../common/lock_order.rs"]
mod lock_order;

const JPEG: &[u8] = include_bytes!("../images/progressive.jpg");

#[tokio::test]
async fn stage_claim_waits_for_session_without_locking_slot_and_rechecks_expiry() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let files = f.files(f.db.clone());
        f.reserve(&files).await;
        let control = scope.reconnect().await.unwrap();
        let blocker = control.begin().await.unwrap();
        blocker
            .execute_unprepared("SELECT id FROM miniapp_sessions FOR UPDATE")
            .await
            .unwrap();
        let claim = files.claim_stage(f.upload, JPEG.len(), None);
        let order = async {
            lock_order::wait_for_blocker(&control, &blocker, "WITH locked AS MATERIALIZED").await;
            let probe = control.begin().await.unwrap();
            probe
                .execute_unprepared("SELECT id FROM miniapp_private_files FOR UPDATE NOWAIT")
                .await
                .unwrap();
            probe.rollback().await.unwrap();
            f.advance(SLOT_MS);
            blocker.rollback().await.unwrap();
        };
        let (result, ()) = tokio::join!(claim, order);
        assert!(matches!(result, Err(FileError::Missing)));
        assert!(
            row(
                &f.db,
                "SELECT id FROM miniapp_private_file_generations",
                vec![]
            )
            .await
            .unwrap()
            .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn revoked_session_fences_outstanding_stage_and_seal() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let files = f.files(f.db.clone());
        f.reserve(&files).await;
        let staged = files
            .stage(f.upload, Bytes::from_static(JPEG))
            .await
            .unwrap();
        let pending = stage_work(files.claim_stage(f.upload, JPEG.len(), None).await.unwrap());
        let candidate = files.claim_seal(f.upload, staged).await.unwrap();
        change(
            &f.db,
            "UPDATE miniapp_sessions SET revoked_at=clock_timestamp() WHERE id=$1",
            vec![f.upload.session_id.into()],
        )
        .await
        .unwrap();
        let record = files
            .io
            .write(pending.write, Bytes::from_static(JPEG), pending.limit)
            .await
            .unwrap();
        assert_eq!(
            files.finish_stage(f.upload, record).await,
            Err(FileError::Missing)
        );
        let (full, thumb) = materialize(&files, candidate).await;
        assert_eq!(
            files.finish_seal(f.upload, staged, full, thumb).await,
            Err(FileError::Missing)
        );
        assert!(matches!(
            files.completion(f.upload).await,
            Err(FileError::Missing)
        ));
        f.advance(SLOT_MS + LEASE_MS + GRACE_MS);
        assert_eq!(files.reap(8).await.unwrap().removed, 3);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn forward_migration_and_composite_scope_constraints() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let reference = migration::Migrator::migrations()
            .into_iter()
            .find(|m| m.name() == "m20261129_154444_private_file_references")
            .unwrap();
        let manager = migration::SchemaManager::new(&f.db);
        assert!(reference.down(&manager).await.is_err());
        let files = f.files(f.db.clone());
        f.reserve(&files).await;
        let mut foreign = f.upload;
        foreign.slot.id = Uuid::new_v4();
        foreign.slot.subject = Uuid::new_v4();
        assert_eq!(
            files.reserve(foreign, 1024, [42; 32]).await,
            Err(FileError::Missing)
        );
        let mut second = f.upload;
        second.slot.id = Uuid::new_v4();
        files.reserve(second, 1024, [42; 32]).await.unwrap();
        let generation = files
            .stage(f.upload, Bytes::from_static(JPEG))
            .await
            .unwrap();
        assert!(
            change(
                &f.db,
                "UPDATE miniapp_private_files SET staged=$2 WHERE id=$1",
                vec![second.slot.id.into(), generation.into()]
            )
            .await
            .is_err()
        );
        assert!(
            insert_intent(
                &f.db,
                Slot {
                    purpose: Purpose::Feedback,
                    ..f.upload.slot
                },
                Uuid::new_v4(),
                false,
                f.now.load(Ordering::SeqCst)
            )
            .await
            .is_err()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn timed_out_write_intent_survives_connection_drop() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let one = f.another().await;
        f.reserve(&one).await;
        let work = stage_work(one.claim_stage(f.upload, JPEG.len(), None).await.unwrap());
        let key = work.write.key();
        let stalled = std::future::pending::<Result<(), ObjectError>>();
        assert_eq!(
            bounded_io(Duration::ZERO, stalled).await,
            Err(FileError::Unavailable)
        );
        drop(one);
        let two = f.another().await;
        assert!(matches!(
            two.claim_seal(f.upload, key.generation()).await,
            Err(FileError::Missing)
        ));
        f.advance(LEASE_MS + GRACE_MS);
        assert_eq!(two.reap(1).await.unwrap().removed, 1);
        let record = two
            .io
            .write(work.write, Bytes::from_static(JPEG), work.limit)
            .await
            .unwrap();
        assert_eq!(
            two.finish_stage(f.upload, record).await,
            Err(FileError::Conflict)
        );
        f.advance(reap::RECHECK_MS);
        assert_eq!(two.reap(1).await.unwrap().removed, 1);
        assert!(!f.path(key).exists());
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn concurrent_sealers_and_reapers_cannot_steal_the_winner() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let one = f.files(f.db.clone());
        let two = f.another().await;
        f.reserve(&one).await;
        let staged = one.stage(f.upload, Bytes::from_static(JPEG)).await.unwrap();
        let (a, b) = tokio::join!(one.seal(f.upload, staged), two.seal(f.upload, staged));
        let winner = match (a, b) {
            (Ok(id), Err(FileError::Conflict)) | (Err(FileError::Conflict), Ok(id)) => id,
            results => panic!("并发封存并非唯一胜出: {results:?}"),
        };
        f.bind(winner).await;
        let (a, b) = tokio::join!(one.reap(8), two.reap(8));
        assert_eq!(a.unwrap().removed + b.unwrap().removed, 1);
        assert!(
            two.read_variant(
                SealedFile {
                    slot: f.upload.slot,
                    generation: winner
                },
                references::ReadAccess::Bound(winner),
                ObjectKind::Full
            )
            .await
            .is_ok()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn truncated_object_never_seals_and_reap_resumes_after_lost_ack() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let one = f.files(f.db.clone());
        f.reserve(&one).await;
        let staged = one.stage(f.upload, Bytes::from_static(JPEG)).await.unwrap();
        let key = ObjectKey::from_record(f.upload.slot.scope(), staged, ObjectKind::Staging);
        std::fs::write(f.path(key), &JPEG[..10]).unwrap();
        assert_eq!(
            one.seal(f.upload, staged).await,
            Err(ObjectError::InvalidObject.into())
        );
        f.advance(SLOT_MS + GRACE_MS);
        let work = one.claim_reap().await.unwrap().unwrap();
        one.delete_generation(&work).await.unwrap();
        drop(one);
        let two = f.another().await;
        assert_eq!(two.reap(2).await.unwrap().removed, 1);
        assert!(two.claim_reap().await.unwrap().is_none());
        f.advance(LEASE_MS);
        assert_eq!(two.reap(1).await.unwrap().removed, 1);
        assert!(!two.finish_reap(work, true).await.unwrap());
        assert!(!f.path(key).exists());
        Ok(())
    })
    .await
    .unwrap();
}

struct Fixture<'a> {
    scope: &'a db_guard::Scope,
    db: DatabaseConnection,
    now: Arc<AtomicI64>,
    root: tempfile::TempDir,
    upload: Upload,
}

impl<'a> Fixture<'a> {
    async fn new(scope: &'a db_guard::Scope) -> Self {
        let db = scope.db().clone();
        let app = AppId::new(Uuid::new_v4()).unwrap();
        change(
            &db,
            "INSERT INTO miniapp_applications(id,key,wechat_app_id) VALUES($1,'f1','synthetic')",
            vec![app.as_uuid().into()],
        )
        .await
        .unwrap();
        crate::models::miniapp_sessions::Model::issue(&db, app, "f1-synthetic", [42; 32])
            .await
            .unwrap();
        let r = row(&db, "SELECT id,user_id FROM miniapp_sessions", vec![])
            .await
            .unwrap()
            .unwrap();
        let upload = Upload {
            slot: Slot {
                app,
                subject: get(&r, "user_id").unwrap(),
                id: Uuid::new_v4(),
                purpose: Purpose::Community,
            },
            session_id: get(&r, "id").unwrap(),
        };
        Self {
            scope,
            db,
            upload,
            now: Arc::new(AtomicI64::new(1_000_000)),
            root: tempfile::tempdir().unwrap(),
        }
    }

    fn files(&self, db: DatabaseConnection) -> PrivateFiles {
        let mut config = Config::new(&Environment::Test).unwrap();
        config.storage = StorageConfig::Local(LocalStorageConfig {
            path: Some(self.root.path().to_str().unwrap().into()),
        });
        let storage = create_storage_provider(&config).unwrap();
        let ctx = AppContext::builder(Environment::Test, db.clone(), config)
            .storage(Arc::new(storage))
            .build();
        let now = self.now.clone();
        let mut files = PrivateFiles::new(db, PrivateLocalObjects::from_context(&ctx).unwrap());
        files.test_clock = Some(Arc::new(move || now.load(Ordering::SeqCst)));
        files
    }

    async fn another(&self) -> PrivateFiles {
        self.files(
            self.scope
                .reconnect()
                .await
                .unwrap_or_else(|_| panic!("重新连接测试 schema")),
        )
    }

    fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
    async fn reserve(&self, files: &PrivateFiles) {
        files.reserve(self.upload, 1024, [42; 32]).await.unwrap();
    }
    fn reference(&self, generation: Uuid) -> FileReference {
        FileReference {
            file: SealedFile {
                slot: self.upload.slot,
                generation,
            },
            id: generation,
        }
    }
    async fn bind(&self, generation: Uuid) {
        let txn = self.db.begin().await.unwrap();
        self.files(self.db.clone())
            .bind_in(&txn, self.reference(generation))
            .await
            .unwrap();
        txn.commit().await.unwrap();
    }
    fn path(&self, key: ObjectKey) -> PathBuf {
        self.root.path().join(key.storage_path())
    }
}

fn stage_work(claim: StageClaim) -> StageWork {
    match claim {
        StageClaim::Write(work) => work,
        StageClaim::Existing(_) => panic!("需要新的写意图"),
    }
}

#[path = "community.rs"]
mod community;
#[path = "lifecycle.rs"]
mod lifecycle;
#[path = "races.rs"]
mod races;

async fn materialize(files: &PrivateFiles, work: SealWork) -> (Variant, Variant) {
    let bytes = files.io.read_exact(work.staged, work.limit).await.unwrap();
    let images = images::sanitize(&bytes).unwrap();
    (
        files.store_variant(work.full, images.full).await.unwrap(),
        files
            .store_variant(work.thumb, images.thumbnail)
            .await
            .unwrap(),
    )
}

#[tokio::test]
async fn scoped_stage_seal_release() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let files = f.files(f.db.clone());
        f.reserve(&files).await;
        let mut wrong = f.upload;
        wrong.session_id += 1;
        assert_eq!(
            files.stage(wrong, Bytes::from_static(JPEG)).await,
            Err(FileError::Missing)
        );
        assert_eq!(
            files.stage(f.upload, Bytes::from(vec![0; 1025])).await,
            Err(ObjectError::TooLarge.into())
        );
        let staged = files
            .stage(f.upload, Bytes::from_static(JPEG))
            .await
            .unwrap();
        let winner = files.seal(f.upload, staged).await.unwrap();
        f.bind(winner).await;
        assert!(matches!(f.another().await.completion(f.upload).await, Ok(Completion::Sealed(id)) if id == winner));
        assert_eq!(files.seal(f.upload, staged).await, Err(FileError::Conflict));
        assert!(
            files
                .read_variant(SealedFile {slot:f.upload.slot, generation:winner}, references::ReadAccess::Bound(winner), ObjectKind::Full)
                .await
                .is_ok()
        );
        assert!(
            files
                .read_variant(SealedFile {slot:f.upload.slot, generation:winner}, references::ReadAccess::Bound(winner), ObjectKind::Thumbnail)
                .await
                .is_ok()
        );
        assert_eq!(
            files
                .read_variant(SealedFile {slot:f.upload.slot, generation:staged}, references::ReadAccess::Bound(staged), ObjectKind::Staging)
                .await,
            Err(FileError::Missing)
        );
        let wrong_scope = Slot {
            purpose: Purpose::Avatar,
            ..f.upload.slot
        };
        assert_eq!(
            files
                .read_variant(SealedFile {slot:wrong_scope, generation:winner}, references::ReadAccess::Bound(winner), ObjectKind::Full)
                .await,
            Err(FileError::Missing)
        );
        let txn = f.db.begin().await.unwrap();
        files.release_in(&txn, f.reference(winner)).await.unwrap();
        txn.commit().await.unwrap();
        assert_eq!(
            files
                .read_variant(SealedFile {slot:f.upload.slot, generation:winner}, references::ReadAccess::Bound(winner), ObjectKind::Full)
                .await,
            Err(FileError::Missing)
        );
        assert_eq!(files.reap(10).await.unwrap().removed, 2);
        assert!(
            !f.path(ObjectKey::from_record(
                f.upload.slot.scope(),
                winner,
                ObjectKind::Full
            ))
            .exists()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn expired_lease_is_fenced_after_reconnection_and_late_write_is_rechecked() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let old = f.files(f.db.clone());
        f.reserve(&old).await;
        let staged = old.stage(f.upload, Bytes::from_static(JPEG)).await.unwrap();
        let work = old.claim_seal(f.upload, staged).await.unwrap();
        let loser = work.full.key();
        let current = f.another().await;
        assert!(matches!(
            current.claim_seal(f.upload, staged).await,
            Err(FileError::Conflict)
        ));
        f.advance(LEASE_MS);
        let winner = current.seal(f.upload, staged).await.unwrap();
        f.bind(winner).await;
        f.advance(GRACE_MS);
        assert_eq!(current.reap(10).await.unwrap().removed, 2);
        let late = old
            .store_variant(work.full, images::sanitize(JPEG).unwrap().full)
            .await
            .unwrap();
        let thumb = old
            .store_variant(work.thumb, images::sanitize(JPEG).unwrap().thumbnail)
            .await
            .unwrap();
        assert_eq!(
            old.finish_seal(f.upload, staged, late, thumb).await,
            Err(FileError::Conflict)
        );
        assert!(f.path(loser).exists());
        f.advance(reap::RECHECK_MS);
        assert!(current.reap(10).await.unwrap().removed >= 1);
        assert!(!f.path(loser).exists());
        assert!(
            current
                .read_variant(
                    SealedFile {
                        slot: f.upload.slot,
                        generation: winner
                    },
                    references::ReadAccess::Bound(winner),
                    ObjectKind::Full
                )
                .await
                .is_ok()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn staging_replacement_expiry_and_failed_delete_retry() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let files = f.files(f.db.clone());
        f.reserve(&files).await;
        let a = stage_work(files.claim_stage(f.upload, JPEG.len(), None).await.unwrap());
        let b = stage_work(files.claim_stage(f.upload, JPEG.len(), None).await.unwrap());
        let a = files
            .io
            .write(a.write, Bytes::from_static(JPEG), a.limit)
            .await
            .unwrap();
        let b = files
            .io
            .write(b.write, Bytes::from_static(JPEG), b.limit)
            .await
            .unwrap();
        assert_eq!(
            files.finish_stage(f.upload, a).await,
            Err(FileError::Conflict)
        );
        let staged = files.finish_stage(f.upload, b).await.unwrap();
        std::fs::remove_file(f.path(a.key())).unwrap();
        std::fs::create_dir(f.path(a.key())).unwrap();
        f.advance(SLOT_MS);
        assert!(matches!(
            files.claim_seal(f.upload, staged).await,
            Err(FileError::Missing)
        ));
        let ReapSummary {
            failed, removed, ..
        } = files.reap(10).await.unwrap();
        assert_eq!((failed, removed), (1, 0));
        std::fs::remove_dir(f.path(a.key())).unwrap();
        f.advance(GRACE_MS);
        assert_eq!(f.another().await.reap(10).await.unwrap().removed, 2);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn commit_failure_rolls_back_pair_and_cleanup_is_durable() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
    let files = f.files(f.db.clone());
    f.reserve(&files).await;
    let staged = files
        .stage(f.upload, Bytes::from_static(JPEG))
        .await
        .unwrap();
    let work = files.claim_seal(f.upload, staged).await.unwrap();
    let key = work.full.key();
    let (full, thumb) = materialize(&files, work).await;
    f.db.execute_unprepared("CREATE FUNCTION fail_f1_commit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'synthetic rollback'; END $$;
      CREATE CONSTRAINT TRIGGER fail_f1_commit AFTER UPDATE ON miniapp_private_files DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.sealed IS NOT NULL) EXECUTE FUNCTION fail_f1_commit();").await.unwrap();
    assert_eq!(
        files.finish_seal(f.upload, staged, full, thumb).await,
        Err(FileError::Unavailable)
    );
    let other = f.another().await;
    assert_eq!(
        other
            .read_variant(SealedFile {slot:f.upload.slot, generation:key.generation()}, references::ReadAccess::Bound(key.generation()), ObjectKind::Full)
            .await,
        Err(FileError::Missing)
    );
    f.db.execute_unprepared("DROP TRIGGER fail_f1_commit ON miniapp_private_files")
        .await
        .unwrap();
    f.advance(LEASE_MS);
    let winner = other.seal(f.upload, staged).await.unwrap();
        f.bind(winner).await;
    f.advance(GRACE_MS);
    assert_eq!(other.reap(10).await.unwrap().removed, 2);
    assert!(!f.path(key).exists());
    assert!(
        other
            .read_variant(SealedFile {slot:f.upload.slot, generation:winner}, references::ReadAccess::Bound(winner), ObjectKind::Full)
            .await
            .is_ok()
    );
        Ok(())
    }).await.unwrap();
}
