use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use loco_rs::{Error, Result, app::AppContext};
use sea_orm::prelude::Uuid;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::sync::{Semaphore, SemaphorePermit};

use crate::{
    integrations::storage::local::PrivateLocalObjects,
    platform::{
        applications::AppId,
        auth::{AuthError, Authenticated, Sessions},
    },
};
use objects::ObjectKind;
use sealing::Upload;

pub mod images;
pub(crate) mod objects;
mod sealing;

pub use objects::ObjectError;
pub use sealing::{FileError, PrivateFiles, Purpose, Slot};

#[derive(Default, Deserialize)]
struct Settings {
    #[serde(default)]
    private_files: StorageSettings,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct StorageSettings {
    #[serde(default)]
    enabled: bool,
}

pub struct UploadForm {
    pub upload_url: String,
    pub upload_grant: String,
    pub slot: Slot,
}

pub(crate) struct FormAdmission<'a> {
    _scoped: Permit<'a, (AppId, Uuid)>,
    upload: Upload,
    pub limit: usize,
}

impl PrivateFiles {
    pub(crate) fn initialize(ctx: &AppContext) -> Result<()> {
        if !ctx
            .config
            .settings::<Settings>()
            .map_err(|_| Error::string("私有文件设置格式无效"))?
            .private_files
            .enabled
        {
            return Ok(());
        }
        let io = PrivateLocalObjects::from_context(ctx)
            .map_err(|_| Error::string("私有文件需要独占绝对 Local 根目录"))?;
        ctx.shared_store
            .insert(Arc::new(Self::new(ctx.db.clone(), io, Arc::new(unix_ms))));
        Ok(())
    }

    pub fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    /// 域先验证用途与同意；此入口只签发该用途的写入能力。
    pub async fn issue(
        &self,
        ctx: &AppContext,
        app_key: &str,
        actor: &Authenticated,
        purpose: Purpose,
        max_bytes: i32,
    ) -> Result<UploadForm, FileError> {
        let sessions = Sessions::get(ctx).ok_or(FileError::Missing)?;
        if !sessions
            .resolve(app_key)
            .is_some_and(|app| app.id() == actor.app_id())
        {
            return Err(FileError::Missing);
        }
        let session = actor.session_reference(&ctx.db).await.map_err(auth_error)?;
        let slot = Slot {
            app: actor.app_id(),
            subject: actor.user_id(),
            id: Uuid::new_v4(),
            purpose,
        };
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|_| FileError::Unavailable)?;
        let upload_grant = URL_SAFE_NO_PAD.encode(secret);
        self.reserve(
            Upload {
                slot,
                session_id: session.row_id(),
            },
            max_bytes,
            unix_ms().saturating_add(sealing::SLOT_MS),
            digest(upload_grant.as_bytes()),
        )
        .await?;
        Ok(UploadForm {
            upload_url: format!("/api/v1/apps/{app_key}/private-file-uploads/{}", slot.id),
            upload_grant,
            slot,
        })
    }

    /// 完成入口须先执行领域权限校验；上传表单凭据不能调用封存。
    pub async fn complete(
        &self,
        ctx: &AppContext,
        actor: &Authenticated,
        slot: Slot,
    ) -> Result<Uuid, FileError> {
        if actor.app_id() != slot.app || actor.user_id() != slot.subject {
            return Err(FileError::Missing);
        }
        let session = actor.session_reference(&ctx.db).await.map_err(auth_error)?;
        let upload = Upload {
            slot,
            session_id: session.row_id(),
        };
        self.seal(upload, self.current_staged(upload).await?)
            .await
            .map_err(|error| match error {
                FileError::Object(_) => FileError::Unavailable,
                other => other,
            })
    }

    pub(crate) fn admit_request(
        &self,
        app: AppId,
    ) -> Result<(SemaphorePermit<'_>, Permit<'_, AppId>), FileError> {
        let process = self
            .admission
            .process
            .try_acquire()
            .map_err(|_| FileError::Unavailable)?;
        let app = self.admission.apps.acquire(app, 4)?;
        Ok((process, app))
    }

    pub(crate) async fn admit_form(
        &self,
        app: AppId,
        id: Uuid,
        grant: &[u8],
    ) -> Result<FormAdmission<'_>, FileError> {
        if grant.len() != 43
            || !grant
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(FileError::Missing);
        }
        let (upload, limit) = self.authorize_form(app, id, digest(grant)).await?;
        let scoped = self
            .admission
            .subjects
            .acquire((app, upload.slot.subject), 1)?;
        Ok(FormAdmission {
            _scoped: scoped,
            upload,
            limit,
        })
    }

    pub(crate) async fn stage_form(
        &self,
        form: FormAdmission<'_>,
        bytes: Bytes,
    ) -> Result<(), FileError> {
        self.stage(form.upload, bytes)
            .await
            .map(|_| ())
            .map_err(storage_error)
    }

    /// 每次调用提供域复验回调；域查业务引用并匹配本次访问者、用途及精确代次。
    pub async fn authorized_image<F>(
        &self,
        slot: Slot,
        generation: Uuid,
        thumbnail: bool,
        headers: &HeaderMap,
        verify: impl FnOnce(Slot, Uuid) -> F,
    ) -> Result<Response, FileError>
    where
        F: Future<Output = Result<(), FileError>>,
    {
        verify(slot, generation).await?;
        let kind = if thumbnail {
            ObjectKind::Thumbnail
        } else {
            ObjectKind::Full
        };
        if headers.contains_key(header::RANGE) {
            self.variant_record(slot, generation, kind).await?;
            return Err(FileError::Range);
        }
        let (data, format) = self
            .read_variant(slot, generation, kind)
            .await
            .map_err(|error| match error {
                FileError::Object(_) => FileError::Unavailable,
                other => other,
            })?;
        Ok((
            [
                (header::CONTENT_TYPE, format.content_type()),
                (header::CACHE_CONTROL, "private, no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            data,
        )
            .into_response())
    }
}

fn storage_error(err: FileError) -> FileError {
    match err {
        FileError::Object(ObjectError::TooLarge) => FileError::InvalidLimit,
        FileError::Object(_) => FileError::Unavailable,
        other => other,
    }
}

fn auth_error(err: AuthError) -> FileError {
    match err {
        AuthError::Unauthorized => FileError::Missing,
        _ => FileError::Unavailable,
    }
}

impl FileError {
    pub fn status(self) -> StatusCode {
        match self {
            Self::Missing => StatusCode::NOT_FOUND,
            Self::Conflict => StatusCode::CONFLICT,
            Self::InvalidLimit | Self::Object(ObjectError::TooLarge) => {
                StatusCode::PAYLOAD_TOO_LARGE
            }
            Self::Image(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Range => StatusCode::RANGE_NOT_SATISFIABLE,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX)
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

struct Admission {
    process: Semaphore,
    apps: Quota<AppId>,
    subjects: Quota<(AppId, Uuid)>,
}
impl Default for Admission {
    fn default() -> Self {
        Self {
            process: Semaphore::new(8),
            apps: Quota(Mutex::default()),
            subjects: Quota(Mutex::default()),
        }
    }
}
struct Quota<K>(Mutex<HashMap<K, usize>>);
impl<K: Copy + Eq + std::hash::Hash> Quota<K> {
    fn acquire(&self, key: K, cap: usize) -> Result<Permit<'_, K>, FileError> {
        let mut active = self.0.lock().map_err(|_| FileError::Unavailable)?;
        let n = active.entry(key).or_default();
        if *n >= cap {
            return Err(FileError::Unavailable);
        }
        *n += 1;
        Ok(Permit { quota: self, key })
    }
}
pub(crate) struct Permit<'a, K: Copy + Eq + std::hash::Hash> {
    quota: &'a Quota<K>,
    key: K,
}
impl<K: Copy + Eq + std::hash::Hash> Drop for Permit<'_, K> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.quota.0.lock()
            && let Some(n) = active.get_mut(&self.key)
        {
            *n -= 1;
            if *n == 0 {
                active.remove(&self.key);
            }
        }
    }
}
