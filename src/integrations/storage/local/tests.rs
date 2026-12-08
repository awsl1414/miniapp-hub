use std::{fs, path::PathBuf};

use loco_rs::{
    config::{Config, LocalStorageConfig},
    environment::Environment,
    storage::create_storage_provider,
};
use sea_orm::{DatabaseConnection, prelude::Uuid};
use tempfile::TempDir;

use crate::platform::{applications::AppId, storage::objects::ObjectScope};

use super::*;

fn context(storage: StorageConfig) -> AppContext {
    let mut cfg = Config::new(&Environment::Test).unwrap();
    cfg.storage = storage;
    let driver = create_storage_provider(&cfg).unwrap();
    AppContext::builder(Environment::Test, DatabaseConnection::default(), cfg)
        .storage(Arc::new(driver))
        .build()
}

fn scope(app: u128, subject: u128) -> ObjectScope {
    ObjectScope::new(
        AppId::new(Uuid::from_u128(app)).unwrap(),
        Uuid::from_u128(subject),
        Uuid::from_u128(7),
    )
}

struct Fixture {
    _sandbox: TempDir,
    root: PathBuf,
    static_root: PathBuf,
    io: PrivateLocalObjects,
}

impl Fixture {
    fn new() -> Self {
        let sandbox = tempfile::tempdir().unwrap();
        let static_root = sandbox.path().join("static");
        fs::create_dir(&static_root).unwrap();
        let root = sandbox.path().join("private");
        let ctx = context(StorageConfig::Local(LocalStorageConfig {
            path: Some(root.to_str().unwrap().to_owned()),
        }));
        Self {
            _sandbox: sandbox,
            root,
            static_root,
            io: PrivateLocalObjects::from_context(&ctx).unwrap(),
        }
    }

    fn physical(&self, key: ObjectKey) -> PathBuf {
        self.root.join(key.storage_path())
    }
}

#[test]
fn null_and_implicit_local_root_never_enable_adapter() {
    for config in [
        StorageConfig::Null,
        StorageConfig::Local(LocalStorageConfig { path: None }),
    ] {
        assert!(matches!(
            PrivateLocalObjects::from_context(&context(config)),
            Err(ObjectError::Unavailable)
        ));
    }
    for unsafe_root in [
        ".",
        "private",
        "/",
        "/tmp/../data",
        "https://example.invalid/objects",
    ] {
        assert!(!has_private_root(unsafe_root));
    }
}

#[tokio::test]
async fn concurrent_writes_are_isolated_by_app_subject_and_generation() {
    let f = Fixture::new();
    let a = scope(1, 9);
    let b = scope(2, 9);
    let old = WriteOnce::staging(a).unwrap();
    let new = WriteOnce::staging(a).unwrap();
    assert_ne!(old.key().generation(), new.key().generation());
    let same_generation_other_app =
        ObjectKey::from_record(b, old.key().generation(), ObjectKind::Staging);
    let same_generation_other_user =
        ObjectKey::from_record(scope(1, 10), old.key().generation(), ObjectKind::Staging);
    let (old, new, foreign) = tokio::join!(
        f.io.write(old, Bytes::from_static(b"old"), 3),
        f.io.write(new, Bytes::from_static(b"new"), 3),
        f.io.write(
            WriteOnce::staging(b).unwrap(),
            Bytes::from_static(b"bbb"),
            3
        ),
    );
    for (result, expected) in [(old, b"old"), (new, b"new"), (foreign, b"bbb")] {
        let record = result.unwrap();
        assert_eq!(f.io.read_exact(record, 3).await.unwrap(), expected);
        let restored = ObjectRecord::from_record(
            ObjectKey::from_record(
                if expected == b"bbb" { b } else { a },
                record.key().generation(),
                ObjectKind::Staging,
            ),
            record.byte_len(),
            record.sha256(),
        );
        assert_eq!(f.io.read_exact(restored, 3).await.unwrap(), expected);
    }
    for key in [same_generation_other_app, same_generation_other_user] {
        assert_eq!(
            f.io.read_exact(ObjectRecord::from_bytes(key, b"old"), 3)
                .await,
            Err(ObjectError::Missing)
        );
    }
}

#[tokio::test]
async fn derivatives_have_a_new_generation_and_are_outside_the_public_root() {
    let f = Fixture::new();
    let scope = scope(1, 9);
    let staging = WriteOnce::staging(scope).unwrap();
    let (full, thumb) = WriteOnce::derivatives(scope).unwrap();
    let cleanup = [full.key(), thumb.key()];
    assert_ne!(staging.key().generation(), full.key().generation());
    assert_eq!(full.key().generation(), thumb.key().generation());
    assert_ne!(full.key().storage_path(), thumb.key().storage_path());
    let full =
        f.io.write(full, Bytes::from_static(b"full"), 8)
            .await
            .unwrap();
    let thumb =
        f.io.write(thumb, Bytes::from_static(b"thumb"), 8)
            .await
            .unwrap();
    assert_eq!(f.io.read_exact(full, 8).await.unwrap(), b"full");
    assert_eq!(f.io.read_exact(thumb, 8).await.unwrap(), b"thumb");
    for key in cleanup {
        let path = key.storage_path();
        assert!(!path.is_absolute());
        assert!(
            path.components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        );
        assert!(!f.static_root.join(path).exists());
    }
    assert_eq!(f.static_root.read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn snapshots_a_staged_image_and_stores_only_the_generated_derivatives() {
    let f = Fixture::new();
    let owner = scope(1, 9);
    let jpeg = Bytes::from_static(include_bytes!(
        "../../../../tests/fixtures/miniapp_private_files_f1/images/progressive.jpg"
    ));
    let staged =
        f.io.write(WriteOnce::staging(owner).unwrap(), jpeg, 1024)
            .await
            .unwrap();
    let snapshot = f.io.read_exact(staged, 1024).await.unwrap();
    let images = crate::platform::storage::images::sanitize(&snapshot).unwrap();
    let (full, thumbnail) = WriteOnce::derivatives(owner).unwrap();
    for (permit, image) in [(full, images.full), (thumbnail, images.thumbnail)] {
        let expected = image.into_bytes();
        let record =
            f.io.write(permit, Bytes::copy_from_slice(&expected), usize::MAX)
                .await
                .unwrap();
        assert_ne!(record.key().generation(), staged.key().generation());
        assert_eq!(f.io.read_exact(record, usize::MAX).await.unwrap(), expected);
    }
    assert_eq!(f.io.read_exact(staged, 1024).await.unwrap(), snapshot);
}

#[tokio::test]
async fn write_limits_leave_no_partial_object() {
    let f = Fixture::new();
    let scope = scope(1, 9);
    let (_, thumb) = WriteOnce::derivatives(scope).unwrap();
    for (permit, bytes, limit, expected) in [
        (
            WriteOnce::staging(scope).unwrap(),
            Bytes::from_static(b"too large"),
            3,
            ObjectError::TooLarge,
        ),
        (
            WriteOnce::staging(scope).unwrap(),
            Bytes::new(),
            3,
            ObjectError::InvalidObject,
        ),
        (
            thumb,
            Bytes::from(vec![0; MAX_THUMBNAIL_BYTES + 1]),
            usize::MAX,
            ObjectError::TooLarge,
        ),
    ] {
        let key = permit.key();
        assert_eq!(f.io.write(permit, bytes, limit).await.err(), Some(expected));
        assert!(!f.physical(key).exists());
    }
}

#[tokio::test]
async fn streaming_read_rejects_oversize_truncation_and_same_length_mutation() {
    let f = Fixture::new();
    let permit = WriteOnce::staging(scope(1, 9)).unwrap();
    let data = vec![42; 64 * 1024];
    let record =
        f.io.write(permit, Bytes::copy_from_slice(&data), data.len())
            .await
            .unwrap();
    assert_eq!(f.io.read_exact(record, data.len()).await.unwrap(), data);
    assert_eq!(
        f.io.read_exact(record, data.len() - 1).await,
        Err(ObjectError::TooLarge)
    );
    let path = f.physical(record.key());
    fs::write(&path, vec![42; data.len() + 1]).unwrap();
    assert_eq!(
        f.io.read_exact(record, data.len()).await,
        Err(ObjectError::TooLarge)
    );
    assert_eq!(
        f.io.read_exact(record, data.len() + 1).await,
        Err(ObjectError::InvalidObject)
    );
    fs::write(&path, &data[..data.len() - 1]).unwrap();
    assert_eq!(
        f.io.read_exact(record, data.len()).await,
        Err(ObjectError::InvalidObject)
    );
    fs::write(&path, vec![43; data.len()]).unwrap();
    assert_eq!(
        f.io.read_exact(record, data.len()).await,
        Err(ObjectError::InvalidObject)
    );
}

#[tokio::test]
async fn missing_is_distinct_from_io_failure_and_deletion_is_idempotent() {
    let f = Fixture::new();
    let permit = WriteOnce::staging(scope(1, 9)).unwrap();
    let record =
        f.io.write(permit, Bytes::from_static(b"abc"), 3)
            .await
            .unwrap();
    let key = record.key();
    f.io.delete(key).await.unwrap();
    f.io.delete(key).await.unwrap();
    assert_eq!(f.io.read_exact(record, 3).await, Err(ObjectError::Missing));
    fs::create_dir(f.physical(key)).unwrap();
    assert_eq!(
        f.io.read_exact(record, 3).await,
        Err(ObjectError::Unavailable)
    );
    assert_eq!(f.io.delete(key).await, Err(ObjectError::Unavailable));
    let blocked = WriteOnce::staging(scope(2, 9)).unwrap();
    let target = f.physical(blocked.key());
    fs::create_dir_all(&target).unwrap();
    assert_eq!(
        f.io.write(blocked, Bytes::from_static(b"abc"), 3)
            .await
            .err(),
        Some(ObjectError::Unavailable)
    );
    assert!(target.is_dir());
}
