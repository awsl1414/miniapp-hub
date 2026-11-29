use std::{error::Error, fmt, path::PathBuf};

use sea_orm::prelude::Uuid;
use sha2::{Digest, Sha256};

use crate::platform::applications::AppId;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ObjectScope {
    app: AppId,
    subject: Uuid,
    upload: Uuid,
}

impl ObjectScope {
    pub(crate) const fn new(app: AppId, subject: Uuid, upload: Uuid) -> Self {
        Self {
            app,
            subject,
            upload,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ObjectKind {
    Staging,
    Full,
    Thumbnail,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ObjectKey {
    scope: ObjectScope,
    generation: Uuid,
    kind: ObjectKind,
}

impl ObjectKey {
    /// 仅用经作用域查询的持久记录重建；它不是写入许可或用户授权。
    pub(crate) const fn from_record(
        scope: ObjectScope,
        generation: Uuid,
        kind: ObjectKind,
    ) -> Self {
        Self {
            scope,
            generation,
            kind,
        }
    }

    pub(crate) const fn generation(self) -> Uuid {
        self.generation
    }

    pub(crate) fn storage_path(self) -> PathBuf {
        let name = match self.kind {
            ObjectKind::Staging => "staging",
            ObjectKind::Full => "full",
            ObjectKind::Thumbnail => "thumbnail",
        };
        PathBuf::from(format!(
            "miniapp-private/v1/{}/{}/{}/{}/{}",
            self.scope.app.as_uuid().simple(),
            self.scope.subject.simple(),
            self.scope.upload.simple(),
            self.generation.simple(),
            name,
        ))
    }

    pub(crate) const fn kind(self) -> ObjectKind {
        self.kind
    }
}

/// 只能在分配新代次时取得写入许可；重试要重新分配。持久记录不能重建许可。
pub(crate) struct WriteOnce(ObjectKey);

impl WriteOnce {
    pub(crate) fn staging(scope: ObjectScope) -> Result<Self, ObjectError> {
        Ok(Self(ObjectKey::from_record(
            scope,
            random_generation()?,
            ObjectKind::Staging,
        )))
    }

    pub(crate) fn derivatives(scope: ObjectScope) -> Result<(Self, Self), ObjectError> {
        let generation = random_generation()?;
        Ok((
            Self(ObjectKey::from_record(scope, generation, ObjectKind::Full)),
            Self(ObjectKey::from_record(
                scope,
                generation,
                ObjectKind::Thumbnail,
            )),
        ))
    }

    pub(crate) const fn key(&self) -> ObjectKey {
        self.0
    }
}

fn random_generation() -> Result<Uuid, ObjectError> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| ObjectError::Unavailable)?;
    Ok(Uuid::from_bytes(random))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ObjectRecord {
    key: ObjectKey,
    byte_len: usize,
    sha256: [u8; 32],
}

impl ObjectRecord {
    pub(crate) const fn from_record(key: ObjectKey, byte_len: usize, sha256: [u8; 32]) -> Self {
        Self {
            key,
            byte_len,
            sha256,
        }
    }

    pub(crate) fn from_bytes(key: ObjectKey, bytes: &[u8]) -> Self {
        Self::from_record(key, bytes.len(), Sha256::digest(bytes).into())
    }

    pub(crate) const fn key(self) -> ObjectKey {
        self.key
    }

    pub(crate) const fn byte_len(self) -> usize {
        self.byte_len
    }

    pub(crate) const fn sha256(self) -> [u8; 32] {
        self.sha256
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectError {
    Missing,
    TooLarge,
    InvalidObject,
    Unavailable,
}

impl fmt::Display for ObjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Missing => "私有对象不存在",
            Self::TooLarge => "私有对象超出字节上限",
            Self::InvalidObject => "私有对象与预期不符",
            Self::Unavailable => "私有对象存储不可用",
        })
    }
}

impl Error for ObjectError {}
