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
use sea_orm::{ConnectOptions, ConnectionTrait, Database};

use super::reap::ReapSummary;
use super::*;

const JPEG: &[u8] = include_bytes!("../images/progressive.jpg");

#[tokio::test]
async fn revoked_session_fences_outstanding_stage_and_seal() {
    let f = Fixture::new().await;
    let files = f.files(f.db.clone());
    f.reserve(&files).await;
    let staged = files
        .stage(f.upload, Bytes::from_static(JPEG))
        .await
        .unwrap();
    let pending = files.claim_stage(f.upload, JPEG.len()).await.unwrap();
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
    assert_eq!(files.current_sealed(f.upload.slot).await, Ok(None));
    f.advance(SLOT_MS + LEASE_MS + GRACE_MS);
    assert_eq!(files.reap(8).await.unwrap().removed, 3);
    f.finish().await;
}

#[tokio::test]
async fn migration_round_trip_and_composite_scope_constraints() {
    let f = Fixture::new().await;
    migration::Migrator::down(&f.db, Some(1)).await.unwrap();
    migration::Migrator::up(&f.db, Some(1)).await.unwrap();
    let files = f.files(f.db.clone());
    f.reserve(&files).await;
    let mut foreign = f.upload;
    foreign.slot.id = Uuid::new_v4();
    foreign.slot.subject = Uuid::new_v4();
    assert_eq!(
        files
            .reserve(foreign, 1024, (files.now)() + SLOT_MS, [42; 32])
            .await,
        Err(FileError::Missing)
    );
    let mut second = f.upload;
    second.slot.id = Uuid::new_v4();
    files
        .reserve(second, 1024, (files.now)() + SLOT_MS, [42; 32])
        .await
        .unwrap();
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
            (files.now)()
        )
        .await
        .is_err()
    );
    f.finish().await;
}

#[tokio::test]
async fn timed_out_write_intent_survives_connection_drop() {
    let f = Fixture::new().await;
    let one = f.another().await;
    f.reserve(&one).await;
    let work = one.claim_stage(f.upload, JPEG.len()).await.unwrap();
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
    f.finish().await;
}

#[tokio::test]
async fn concurrent_sealers_and_reapers_cannot_steal_the_winner() {
    let f = Fixture::new().await;
    let one = f.files(f.db.clone());
    let two = f.another().await;
    f.reserve(&one).await;
    let staged = one.stage(f.upload, Bytes::from_static(JPEG)).await.unwrap();
    let (a, b) = tokio::join!(one.seal(f.upload, staged), two.seal(f.upload, staged));
    let winner = match (a, b) {
        (Ok(id), Err(FileError::Conflict)) | (Err(FileError::Conflict), Ok(id)) => id,
        results => panic!("并发封存并非唯一胜出: {results:?}"),
    };
    let (a, b) = tokio::join!(one.reap(8), two.reap(8));
    assert_eq!(a.unwrap().removed + b.unwrap().removed, 1);
    assert!(
        two.read_variant(f.upload.slot, winner, ObjectKind::Full)
            .await
            .is_ok()
    );
    f.finish().await;
}

#[tokio::test]
async fn truncated_object_never_seals_and_reap_resumes_after_lost_ack() {
    let f = Fixture::new().await;
    let one = f.files(f.db.clone());
    f.reserve(&one).await;
    let staged = one.stage(f.upload, Bytes::from_static(JPEG)).await.unwrap();
    let key = ObjectKey::from_record(f.upload.slot.scope(), staged, ObjectKind::Staging);
    std::fs::write(f.path(key), &JPEG[..10]).unwrap();
    assert_eq!(
        one.seal(f.upload, staged).await,
        Err(ObjectError::InvalidObject.into())
    );
    one.release(f.upload.slot).await.unwrap();
    let work = one.claim_reap().await.unwrap().unwrap();
    one.delete_generation(&work).await.unwrap();
    drop(one);
    let two = f.another().await;
    assert_eq!(two.reap(1).await.unwrap().removed, 0);
    f.advance(LEASE_MS);
    assert_eq!(two.reap(1).await.unwrap().removed, 1);
    assert!(!two.finish_reap(work, true).await.unwrap());
    assert!(!f.path(key).exists());
    f.finish().await;
}

struct Fixture {
    admin: DatabaseConnection,
    options: ConnectOptions,
    schema: String,
    db: DatabaseConnection,
    now: Arc<AtomicI64>,
    root: tempfile::TempDir,
    upload: Upload,
}

impl Fixture {
    async fn new() -> Self {
        let uri = std::env::var("TEST_DATABASE_URL").expect("需要 F1 测试数据库");
        let url = reqwest::Url::parse(&uri).unwrap_or_else(|_| panic!("F1 测试数据库配置无效"));
        assert!(
            matches!(url.scheme(), "postgres" | "postgresql")
                && matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
                && matches!(
                    url.path(),
                    "/miniapp_hub_private_f1_implementation_test" | "/miniapp_hub_test"
                )
                && url.query().is_none()
                && url.fragment().is_none(),
            "只允许独享回环 F1 或 CI 测试库"
        );
        let mut options = ConnectOptions::new(uri);
        options
            .max_connections(4)
            .min_connections(0)
            .sqlx_logging(false);
        let admin = Database::connect(options.clone())
            .await
            .unwrap_or_else(|_| panic!("F1 专库连接失败"));
        let current = row(&admin, "SELECT current_database() AS name", vec![])
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            get::<String>(&current, "name").unwrap(),
            url.path().trim_start_matches('/')
        );
        let schema = format!("f1_{}", Uuid::new_v4().simple());
        admin
            .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
            .await
            .expect("创建测试 schema");
        options.set_schema_search_path(&schema);
        let db = Database::connect(options.clone())
            .await
            .unwrap_or_else(|_| panic!("F1 schema 连接失败"));
        let rooted = db
            .query_one_raw(sea_orm::Statement::from_string(
                sea_orm::DbBackend::Postgres,
                "SELECT current_schema() AS name",
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rooted.try_get::<String>("", "name").unwrap(), schema);
        migration::Migrator::up(&db, None)
            .await
            .expect("F1 schema 迁移失败");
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
            admin,
            options,
            schema,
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
        PrivateFiles::new(
            db,
            PrivateLocalObjects::from_context(&ctx).unwrap(),
            Arc::new(move || now.load(Ordering::SeqCst)),
        )
    }

    async fn another(&self) -> PrivateFiles {
        self.files(
            Database::connect(self.options.clone())
                .await
                .unwrap_or_else(|_| panic!("重新连接测试 schema")),
        )
    }

    fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
    async fn reserve(&self, files: &PrivateFiles) {
        files
            .reserve(self.upload, 1024, (files.now)() + SLOT_MS, [42; 32])
            .await
            .unwrap();
    }
    fn path(&self, key: ObjectKey) -> PathBuf {
        self.root.path().join(key.storage_path())
    }
    async fn finish(self) {
        self.admin
            .execute_unprepared(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .await
            .unwrap();
    }
}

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
    let f = Fixture::new().await;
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
    assert_eq!(
        f.another().await.current_sealed(f.upload.slot).await,
        Ok(Some(winner))
    );
    assert_eq!(files.seal(f.upload, staged).await, Err(FileError::Conflict));
    assert!(
        files
            .read_variant(f.upload.slot, winner, ObjectKind::Full)
            .await
            .is_ok()
    );
    assert!(
        files
            .read_variant(f.upload.slot, winner, ObjectKind::Thumbnail)
            .await
            .is_ok()
    );
    assert_eq!(
        files
            .read_variant(f.upload.slot, staged, ObjectKind::Staging)
            .await,
        Err(FileError::Missing)
    );
    let wrong_scope = Slot {
        purpose: Purpose::Avatar,
        ..f.upload.slot
    };
    assert_eq!(
        files
            .read_variant(wrong_scope, winner, ObjectKind::Full)
            .await,
        Err(FileError::Missing)
    );
    files.release(f.upload.slot).await.unwrap();
    assert_eq!(
        files
            .read_variant(f.upload.slot, winner, ObjectKind::Full)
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
    f.finish().await;
}

#[tokio::test]
async fn expired_lease_is_fenced_after_reconnection_and_late_write_is_rechecked() {
    let f = Fixture::new().await;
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
            .read_variant(f.upload.slot, winner, ObjectKind::Full)
            .await
            .is_ok()
    );
    f.finish().await;
}

#[tokio::test]
async fn staging_replacement_expiry_and_failed_delete_retry() {
    let f = Fixture::new().await;
    let files = f.files(f.db.clone());
    f.reserve(&files).await;
    let a = files.claim_stage(f.upload, JPEG.len()).await.unwrap();
    let b = files.claim_stage(f.upload, JPEG.len()).await.unwrap();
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
    f.finish().await;
}

#[tokio::test]
async fn commit_failure_rolls_back_pair_and_cleanup_is_durable() {
    let f = Fixture::new().await;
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
            .read_variant(f.upload.slot, key.generation(), ObjectKind::Full)
            .await,
        Err(FileError::Missing)
    );
    f.db.execute_unprepared("DROP TRIGGER fail_f1_commit ON miniapp_private_files")
        .await
        .unwrap();
    f.advance(LEASE_MS);
    let winner = other.seal(f.upload, staged).await.unwrap();
    f.advance(GRACE_MS);
    assert_eq!(other.reap(10).await.unwrap().removed, 2);
    assert!(!f.path(key).exists());
    assert!(
        other
            .read_variant(f.upload.slot, winner, ObjectKind::Full)
            .await
            .is_ok()
    );
    f.finish().await;
}
