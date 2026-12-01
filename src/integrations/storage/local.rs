use std::{future::poll_fn, io, path::Path, pin::Pin, sync::Arc};

use axum::body::{Bytes, HttpBody};
use loco_rs::{
    app::AppContext,
    config::StorageConfig,
    storage::{Storage, StorageError},
};
use sha2::{Digest, Sha256};

use crate::platform::storage::{
    images::{MAX_FULL_BYTES, MAX_INPUT_BYTES, MAX_THUMBNAIL_BYTES},
    objects::{ObjectError, ObjectKey, ObjectKind, ObjectRecord, WriteOnce},
};

pub(crate) struct PrivateLocalObjects {
    storage: Arc<Storage>,
    root: std::path::PathBuf,
}

impl PrivateLocalObjects {
    /// 仅在启用 F1 并确认根目录不由静态路由、外部进程或不可信用户写入/提供时装配。
    pub(crate) fn from_context(ctx: &AppContext) -> Result<Self, ObjectError> {
        let root = private_root(&ctx.config.storage)?;
        if !disjoint_from_static(ctx, root) {
            return Err(ObjectError::Unavailable);
        }
        Ok(Self {
            storage: Arc::clone(&ctx.storage),
            root: root.into(),
        })
    }

    /// Loco Local 会截断目标；消费一次性许可，且失败后的重试必须另分配代次并回收旧键。
    pub(crate) async fn write(
        &self,
        permit: WriteOnce,
        bytes: Bytes,
        limit: usize,
    ) -> Result<ObjectRecord, ObjectError> {
        let key = permit.key();
        let limit = byte_limit(key.kind(), limit);
        if bytes.len() > limit {
            return Err(ObjectError::TooLarge);
        }
        if bytes.is_empty() {
            return Err(ObjectError::InvalidObject);
        }
        let record = ObjectRecord::from_bytes(key, &bytes);
        self.storage
            .upload(&key.storage_path(), &bytes)
            .await
            .map_err(|_| ObjectError::Unavailable)?;
        Ok(record)
    }

    /// 调用方先以同一代次查得预期长度和摘要；任何截断、扩展或改写都不能得到部分字节。
    pub(crate) async fn read_exact(
        &self,
        expected: ObjectRecord,
        limit: usize,
    ) -> Result<Vec<u8>, ObjectError> {
        let key = expected.key();
        let limit = byte_limit(key.kind(), limit);
        if expected.byte_len() > limit {
            return Err(ObjectError::TooLarge);
        }
        if expected.byte_len() == 0 {
            return Err(ObjectError::InvalidObject);
        }
        let stream = self
            .storage
            .download_stream(&key.storage_path())
            .await
            .map_err(|err| read_error(&err))?;
        // 使用项目已有的 Body 接口逐帧取数据，避免 Storage::download/BytesStream::collect 无界收集。
        let mut body = stream.into_body();
        let mut bytes = Vec::with_capacity(expected.byte_len());
        let mut hasher = Sha256::new();
        while let Some(frame) = poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
            let chunk = frame
                .map_err(|_| ObjectError::Unavailable)?
                .into_data()
                .map_err(|_| ObjectError::InvalidObject)?;
            if chunk.len() > limit - bytes.len() {
                return Err(ObjectError::TooLarge);
            }
            if chunk.len() > expected.byte_len() - bytes.len() {
                return Err(ObjectError::InvalidObject);
            }
            hasher.update(&chunk);
            bytes.extend_from_slice(&chunk);
        }
        let digest: [u8; 32] = hasher.finalize().into();
        if bytes.len() != expected.byte_len() || digest != expected.sha256() {
            return Err(ObjectError::InvalidObject);
        }
        Ok(bytes)
    }

    pub(crate) async fn prune_empty_parents(&self, key: ObjectKey) -> Result<(), ObjectError> {
        // 只移除已登记路径上的空目录；不枚举目录，也不递归擦除未知对象。
        let path = self.root.join(key.storage_path());
        for dir in path.ancestors().skip(1).take(4) {
            match tokio::fs::remove_dir(dir).await {
                Ok(()) => (),
                Err(err) if err.kind() == io::ErrorKind::NotFound => (),
                Err(err) if err.kind() == io::ErrorKind::DirectoryNotEmpty => break,
                Err(_) => return Err(ObjectError::Unavailable),
            }
        }
        Ok(())
    }

    /// 仅删除持久回收意图指定的代次；调用方必须先令该代次不可再引用。
    pub(crate) async fn delete(&self, key: ObjectKey) -> Result<(), ObjectError> {
        match self.storage.delete(&key.storage_path()).await {
            Ok(()) => Ok(()),
            Err(err) if read_error(&err) == ObjectError::Missing => Ok(()),
            Err(_) => Err(ObjectError::Unavailable),
        }
    }
}

pub(crate) fn private_root(storage: &StorageConfig) -> Result<&Path, ObjectError> {
    match storage {
        StorageConfig::Local(config) => config
            .path
            .as_deref()
            .filter(|root| has_private_root(root))
            .map(Path::new)
            .ok_or(ObjectError::Unavailable),
        _ => Err(ObjectError::Unavailable),
    }
}

fn has_private_root(root: &str) -> bool {
    use std::path::Component;
    let path = Path::new(root);
    path.is_absolute()
        && path.parent().is_some()
        && path.components().all(|part| part != Component::ParentDir)
}

fn disjoint_from_static(ctx: &AppContext, root: &Path) -> bool {
    let Some(assets) = ctx
        .config
        .server
        .middlewares
        .static_assets
        .as_ref()
        .filter(|assets| assets.enable)
    else {
        return true;
    };
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let Ok(public) = assets.folder.path.canonicalize() else {
        return false;
    };
    if root.starts_with(&public) || public.starts_with(&root) {
        return false;
    }
    assets
        .fallback
        .canonicalize()
        .is_ok_and(|file| !file.starts_with(&root))
}

fn read_error(err: &StorageError) -> ObjectError {
    match err {
        StorageError::Io(err) if err.kind() == io::ErrorKind::NotFound => ObjectError::Missing,
        _ => ObjectError::Unavailable,
    }
}

fn byte_limit(kind: ObjectKind, limit: usize) -> usize {
    limit.min(match kind {
        ObjectKind::Staging => MAX_INPUT_BYTES,
        ObjectKind::Full => MAX_FULL_BYTES,
        ObjectKind::Thumbnail => MAX_THUMBNAIL_BYTES,
    })
}

#[cfg(test)]
mod tests;
