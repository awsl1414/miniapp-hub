use std::{sync::Arc, time::Duration};

use axum::body::Bytes;
use sea_orm::{
    DatabaseConnection, DatabaseTransaction, DbErr, QueryResult, TransactionTrait, Value,
    prelude::Uuid,
};

use crate::{
    integrations::storage::local::PrivateLocalObjects,
    models::miniapp_private_files::{change, row},
    platform::{applications::AppId, auth::SessionReference},
};

use super::{
    images::{self, DerivativeFormat, ImageDerivative, SanitizeError},
    objects::{ObjectError, ObjectKey, ObjectKind, ObjectRecord, ObjectScope, WriteOnce},
};

mod reap;

pub(super) const SLOT_MS: i64 = 300_000;
const LEASE_MS: i64 = 90_000;
const GRACE_MS: i64 = 120_000;
const IO_TIMEOUT: Duration = Duration::from_secs(20);
const DB: FileError = FileError::Unavailable;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i16)]
pub enum Purpose {
    Community = 1,
    Avatar = 2,
    Feedback = 3,
}

#[derive(Clone, Copy)]
pub struct Slot {
    pub app: AppId,
    pub subject: Uuid,
    pub id: Uuid,
    pub purpose: Purpose,
}

impl Slot {
    fn scope(self) -> ObjectScope {
        ObjectScope::new(self.app, self.subject, self.id)
    }
    fn args(self) -> Vec<Value> {
        vec![
            self.id.into(),
            self.app.as_uuid().into(),
            self.subject.into(),
            (self.purpose as i16).into(),
        ]
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Upload {
    pub slot: Slot,
    // 内部会话行 ID 由上游认证取得；上传表单不能直接提供此值。
    pub session_id: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileError {
    Missing,
    Conflict,
    InvalidLimit,
    Range,
    Unavailable,
    Object(ObjectError),
    Image(SanitizeError),
}
impl From<DbErr> for FileError {
    fn from(_: DbErr) -> Self {
        DB
    }
}
impl From<ObjectError> for FileError {
    fn from(err: ObjectError) -> Self {
        Self::Object(err)
    }
}

pub struct PrivateFiles {
    pub(super) admission: super::Admission,
    db: DatabaseConnection,
    io: PrivateLocalObjects,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
    decodes: Arc<tokio::sync::Semaphore>,
}

pub(crate) struct Variant {
    pub record: ObjectRecord,
    pub format: DerivativeFormat,
}

struct StageWork {
    write: WriteOnce,
    limit: usize,
}
struct SealWork {
    staged: ObjectRecord,
    full: WriteOnce,
    thumb: WriteOnce,
    limit: usize,
}

const SLOT_WHERE: &str = "id=$1 AND app_id=$2 AND user_id=$3 AND purpose=$4";

impl PrivateFiles {
    pub(crate) fn new(
        db: DatabaseConnection,
        io: PrivateLocalObjects,
        now: Arc<dyn Fn() -> i64 + Send + Sync>,
    ) -> Self {
        Self {
            db,
            admission: super::Admission::default(),
            io,
            now,
            decodes: Arc::new(tokio::sync::Semaphore::new(2)),
        }
    }

    pub(crate) async fn reserve(
        &self,
        upload: Upload,
        max_bytes: i32,
        expires_at: i64,
        grant_digest: [u8; 32],
    ) -> Result<(), FileError> {
        let now = (self.now)();
        if !(1..=images::MAX_INPUT_BYTES as i32).contains(&max_bytes)
            || upload.session_id <= 0
            || now <= 0
            || expires_at <= now
            || expires_at > now.saturating_add(SLOT_MS)
        {
            return Err(FileError::InvalidLimit);
        }
        let txn = self.db.begin().await?;
        lock_live_session(&txn, upload).await?;
        let mut args = upload.slot.args();
        args.extend([
            upload.session_id.into(),
            max_bytes.into(),
            expires_at.into(),
            grant_digest.to_vec().into(),
        ]);
        change(&txn, "INSERT INTO miniapp_private_files(id,app_id,user_id,purpose,session_id,max_bytes,expires_at,grant_digest) VALUES($1,$2,$3,$4,$5,$6,$7,$8)", args).await?;
        Ok(txn.commit().await?)
    }

    pub(super) async fn authorize_form(
        &self,
        app: AppId,
        id: Uuid,
        digest: [u8; 32],
    ) -> Result<(Upload, usize), FileError> {
        let txn = self.db.begin().await?;
        let args = vec![id.into(), app.as_uuid().into(), digest.to_vec().into()];
        let found = row(&txn, "SELECT user_id,purpose,session_id FROM miniapp_private_files WHERE id=$1 AND app_id=$2 AND grant_digest=$3", args.clone()).await?.ok_or(FileError::Missing)?;
        let purpose = match get::<i16>(&found, "purpose")? {
            1 => Purpose::Community,
            2 => Purpose::Avatar,
            3 => Purpose::Feedback,
            _ => return Err(DB),
        };
        let upload = Upload {
            slot: Slot {
                app,
                id,
                subject: get(&found, "user_id")?,
                purpose,
            },
            session_id: get(&found, "session_id")?,
        };
        lock_live_session(&txn, upload).await?;
        // 候选查询不锁槽位；取得会话锁后必须重新校验凭据和槽位归属。
        let found = row(&txn, "SELECT * FROM miniapp_private_files WHERE id=$1 AND app_id=$2 AND grant_digest=$3 AND user_id=$4 AND purpose=$5 FOR SHARE", args.into_iter().chain([upload.slot.subject.into(), (purpose as i16).into()]).collect()).await?.ok_or(FileError::Missing)?;
        validate_upload(&found, upload, (self.now)())?;
        let limit = limit(&found)?;
        txn.commit().await?;
        Ok((upload, limit))
    }

    pub(crate) async fn stage(&self, upload: Upload, bytes: Bytes) -> Result<Uuid, FileError> {
        let work = self.claim_stage(upload, bytes.len()).await?;
        let record = bounded_io(IO_TIMEOUT, self.io.write(work.write, bytes, work.limit)).await?;
        self.finish_stage(upload, record).await
    }

    async fn claim_stage(&self, upload: Upload, len: usize) -> Result<StageWork, FileError> {
        let txn = self.db.begin().await?;
        lock_live_session(&txn, upload).await?;
        let slot = lock_slot(&txn, upload.slot).await?;
        let now = (self.now)();
        validate_upload(&slot, upload, now)?;
        if get::<Option<i64>>(&slot, "lease_until")?.is_some_and(|until| until > now) {
            return Err(FileError::Conflict);
        }
        let limit = limit(&slot)?;
        if len > limit {
            return Err(ObjectError::TooLarge.into());
        }
        if len == 0 {
            return Err(ObjectError::InvalidObject.into());
        }
        let write = WriteOnce::staging(upload.slot.scope())?;
        let id = write.key().generation();
        insert_intent(
            &txn,
            upload.slot,
            id,
            false,
            now.saturating_add(LEASE_MS + GRACE_MS),
        )
        .await?;
        let mut args = upload.slot.args();
        args.push(id.into());
        change(&txn, &format!("UPDATE miniapp_private_files SET pending=$5,lease=NULL,lease_until=NULL WHERE {SLOT_WHERE}"), args).await?;
        txn.commit().await?;
        Ok(StageWork { write, limit })
    }

    async fn finish_stage(&self, upload: Upload, record: ObjectRecord) -> Result<Uuid, FileError> {
        let txn = self.db.begin().await?;
        lock_live_session(&txn, upload).await?;
        let slot = lock_slot(&txn, upload.slot).await?;
        let now = (self.now)();
        validate_upload(&slot, upload, now)?;
        let id = record.key().generation();
        if record.key() != ObjectKey::from_record(upload.slot.scope(), id, ObjectKind::Staging)
            || get::<Option<Uuid>>(&slot, "pending")? != Some(id)
        {
            return Err(FileError::Conflict);
        }
        let expires = get::<i64>(&slot, "expires_at")?;
        let prior = get::<Option<Uuid>>(&slot, "staged")?;
        let result = row(&txn, "UPDATE miniapp_private_file_generations SET object_a=$2,length_a=$3,reap_at=$4
            WHERE id=$1 AND NOT is_pair AND object_a IS NULL AND NOT reap_started AND deleted_at IS NULL AND reap_at>$5 RETURNING id",
            vec![id.into(),record.sha256().to_vec().into(),i32_len(record)?.into(),expires.saturating_add(GRACE_MS).into(),now.into()]).await?;
        if result.is_none() {
            return Err(FileError::Conflict);
        }
        if let Some(prior) = prior {
            retire(&txn, prior, now).await?;
        }
        let mut args = upload.slot.args();
        args.push(id.into());
        change(
            &txn,
            &format!("UPDATE miniapp_private_files SET staged=$5,pending=NULL WHERE {SLOT_WHERE}"),
            args,
        )
        .await?;
        txn.commit().await?;
        Ok(id)
    }

    pub(crate) async fn seal(&self, upload: Upload, staged: Uuid) -> Result<Uuid, FileError> {
        let permit = Arc::clone(&self.decodes)
            .try_acquire_owned()
            .map_err(|_| DB)?;
        let work = self.claim_seal(upload, staged).await?;
        let snapshot =
            tokio::time::timeout(IO_TIMEOUT, self.io.read_exact(work.staged, work.limit))
                .await
                .map_err(|_| DB)??;
        let images = tokio::time::timeout(
            IO_TIMEOUT,
            tokio::task::spawn_blocking(move || {
                // 等待超时不能取消阻塞解码，实际执行结束前不得返还并发额度。
                let _permit = permit;
                images::sanitize(&snapshot)
            }),
        )
        .await
        .map_err(|_| DB)?
        .map_err(|_| DB)?
        .map_err(FileError::Image)?;
        let full = self.store_variant(work.full, images.full).await?;
        let thumb = self.store_variant(work.thumb, images.thumbnail).await?;
        self.finish_seal(upload, staged, full, thumb).await
    }

    async fn store_variant(
        &self,
        permit: WriteOnce,
        image: ImageDerivative,
    ) -> Result<Variant, FileError> {
        let format = image.format();
        let record = tokio::time::timeout(
            IO_TIMEOUT,
            self.io
                .write(permit, image.into_bytes().into(), images::MAX_FULL_BYTES),
        )
        .await
        .map_err(|_| DB)??;
        Ok(Variant { record, format })
    }

    async fn claim_seal(&self, upload: Upload, staged: Uuid) -> Result<SealWork, FileError> {
        let txn = self.db.begin().await?;
        lock_live_session(&txn, upload).await?;
        let slot = lock_slot(&txn, upload.slot).await?;
        let now = (self.now)();
        validate_upload(&slot, upload, now)?;
        if get::<Option<Uuid>>(&slot, "staged")? != Some(staged) {
            return Err(FileError::Missing);
        }
        if get::<Option<i64>>(&slot, "lease_until")?.is_some_and(|until| until > now) {
            return Err(FileError::Conflict);
        }
        let generation = row(&txn,"SELECT object_a,length_a FROM miniapp_private_file_generations WHERE id=$1 AND NOT is_pair AND deleted_at IS NULL AND NOT reap_started AND reap_at>$2",vec![staged.into(),now.into()]).await?.ok_or(FileError::Missing)?;
        let staged = object(&generation, upload.slot, staged, ObjectKind::Staging)?;
        let (full, thumb) = WriteOnce::derivatives(upload.slot.scope())?;
        let lease = full.key().generation();
        let until = now.saturating_add(LEASE_MS);
        insert_intent(
            &txn,
            upload.slot,
            lease,
            true,
            until.saturating_add(GRACE_MS),
        )
        .await?;
        let mut args = upload.slot.args();
        args.extend([lease.into(), until.into()]);
        change(&txn,&format!("UPDATE miniapp_private_files SET lease=$5,lease_until=$6,pending=NULL WHERE {SLOT_WHERE}"),args).await?;
        let limit = limit(&slot)?;
        txn.commit().await?;
        Ok(SealWork {
            staged,
            full,
            thumb,
            limit,
        })
    }

    async fn finish_seal(
        &self,
        upload: Upload,
        staged: Uuid,
        full: Variant,
        thumb: Variant,
    ) -> Result<Uuid, FileError> {
        let txn = self.db.begin().await?;
        lock_live_session(&txn, upload).await?;
        let slot = lock_slot(&txn, upload.slot).await?;
        let now = (self.now)();
        validate_upload(&slot, upload, now)?;
        let id = full.record.key().generation();
        if get::<Option<Uuid>>(&slot, "lease")? != Some(id)
            || get::<Option<i64>>(&slot, "lease_until")?.is_none_or(|end| end <= now)
            || get::<Option<Uuid>>(&slot, "staged")? != Some(staged)
            || full.record.key()
                != ObjectKey::from_record(upload.slot.scope(), id, ObjectKind::Full)
            || thumb.record.key()
                != ObjectKey::from_record(upload.slot.scope(), id, ObjectKind::Thumbnail)
        {
            return Err(FileError::Conflict);
        }
        let published = row(&txn,"UPDATE miniapp_private_file_generations SET object_a=$2,length_a=$3,format_a=$4,object_b=$5,length_b=$6,format_b=$7,reap_at=NULL
            WHERE id=$1 AND is_pair AND object_a IS NULL AND NOT reap_started AND deleted_at IS NULL AND reap_at>$8 RETURNING id",
            vec![id.into(),full.record.sha256().to_vec().into(),i32_len(full.record)?.into(),format_value(full.format).into(),thumb.record.sha256().to_vec().into(),i32_len(thumb.record)?.into(),format_value(thumb.format).into(),now.into()]).await?;
        if published.is_none() {
            return Err(FileError::Conflict);
        }
        retire(&txn, staged, now).await?;
        let mut args = upload.slot.args();
        args.push(id.into());
        change(&txn,&format!("UPDATE miniapp_private_files SET sealed=$5,staged=NULL,pending=NULL,lease=NULL,lease_until=NULL WHERE {SLOT_WHERE}"),args).await?;
        txn.commit().await?;
        Ok(id)
    }

    pub(super) async fn current_staged(&self, upload: Upload) -> Result<Uuid, FileError> {
        let txn = self.db.begin().await?;
        lock_live_session(&txn, upload).await?;
        let slot = lock_slot(&txn, upload.slot).await?;
        validate_upload(&slot, upload, (self.now)())?;
        let id = get::<Option<Uuid>>(&slot, "staged")?.ok_or(FileError::Missing)?;
        txn.commit().await?;
        Ok(id)
    }

    /// 提交应答不明时由已授权调用者查询当前胜者，不能据失败应答删除对象。
    pub async fn current_sealed(&self, slot: Slot) -> Result<Option<Uuid>, FileError> {
        let found = row(
            &self.db,
            &format!(
                "SELECT sealed FROM miniapp_private_files WHERE {SLOT_WHERE} AND NOT released"
            ),
            slot.args(),
        )
        .await?;
        found
            .map(|r| get::<Option<Uuid>>(&r, "sealed"))
            .transpose()
            .map(Option::flatten)
    }

    /// 仅在领域逐次授权后调用；读取不能从原件或其他代次补救。
    pub(super) async fn read_variant(
        &self,
        slot: Slot,
        generation: Uuid,
        kind: ObjectKind,
    ) -> Result<(Vec<u8>, DerivativeFormat), FileError> {
        let (record, format) = self.variant_record(slot, generation, kind).await?;
        let bytes = bounded_io(
            IO_TIMEOUT,
            self.io.read_exact(record, images::MAX_FULL_BYTES),
        )
        .await?;
        Ok((bytes, format))
    }

    pub(super) async fn variant_record(
        &self,
        slot: Slot,
        generation: Uuid,
        kind: ObjectKind,
    ) -> Result<(ObjectRecord, DerivativeFormat), FileError> {
        if kind == ObjectKind::Staging {
            return Err(FileError::Missing);
        }
        let mut args = slot.args();
        args.push(generation.into());
        let data=row(&self.db,"SELECT g.object_a,g.length_a,g.format_a,g.object_b,g.length_b,g.format_b
            FROM miniapp_private_files f JOIN miniapp_private_file_generations g ON (g.slot_id,g.id)=(f.id,f.sealed)
            WHERE f.id=$1 AND f.app_id=$2 AND f.user_id=$3 AND f.purpose=$4 AND f.sealed=$5 AND NOT f.released AND g.reap_at IS NULL",args).await?.ok_or(FileError::Missing)?;
        let format = match get::<i16>(
            &data,
            if kind == ObjectKind::Full {
                "format_a"
            } else {
                "format_b"
            },
        )? {
            1 => DerivativeFormat::Jpeg,
            2 => DerivativeFormat::Png,
            _ => return Err(DB),
        };
        Ok((object(&data, slot, generation, kind)?, format))
    }

    pub async fn release(&self, slot: Slot) -> Result<(), FileError> {
        let txn = self.db.begin().await?;
        let existing = lock_slot(&txn, slot).await?;
        if !get::<bool>(&existing, "released")? {
            let now = (self.now)();
            for name in ["staged", "sealed"] {
                if let Some(id) = get::<Option<Uuid>>(&existing, name)? {
                    retire(&txn, id, now).await?;
                }
            }
            change(&txn,&format!("UPDATE miniapp_private_files SET released=true,pending=NULL,staged=NULL,sealed=NULL,lease=NULL,lease_until=NULL WHERE {SLOT_WHERE}"),slot.args()).await?;
        }
        txn.commit().await?;
        Ok(())
    }
}

async fn lock_live_session(txn: &DatabaseTransaction, upload: Upload) -> Result<(), FileError> {
    let Slot { app, subject, .. } = upload.slot;
    SessionReference::from_file_binding(upload.session_id)
        .lock_for_write(txn, app, subject)
        .await
        .map_err(super::auth_error)
}

async fn lock_slot(
    db: &impl sea_orm::ConnectionTrait,
    slot: Slot,
) -> Result<QueryResult, FileError> {
    row(
        db,
        &format!("SELECT * FROM miniapp_private_files WHERE {SLOT_WHERE} FOR UPDATE"),
        slot.args(),
    )
    .await?
    .ok_or(FileError::Missing)
}
fn validate_upload(row: &QueryResult, upload: Upload, now: i64) -> Result<(), FileError> {
    if get::<bool>(row, "released")?
        || get::<i64>(row, "session_id")? != upload.session_id
        || get::<i64>(row, "expires_at")? <= now
    {
        return Err(FileError::Missing);
    }
    if get::<Option<Uuid>>(row, "sealed")?.is_some() {
        return Err(FileError::Conflict);
    }
    Ok(())
}
async fn insert_intent(
    db: &impl sea_orm::ConnectionTrait,
    slot: Slot,
    id: Uuid,
    pair: bool,
    reap_at: i64,
) -> Result<(), FileError> {
    let mut args = slot.args();
    args.extend([id.into(), pair.into(), reap_at.into()]);
    change(db,"INSERT INTO miniapp_private_file_generations(slot_id,app_id,user_id,purpose,id,is_pair,reap_at) VALUES($1,$2,$3,$4,$5,$6,$7)",args).await?;
    Ok(())
}
async fn retire(db: &impl sea_orm::ConnectionTrait, id: Uuid, now: i64) -> Result<(), FileError> {
    change(
        db,
        "UPDATE miniapp_private_file_generations SET reap_at=LEAST(reap_at,$2) WHERE id=$1 AND deleted_at IS NULL",
        vec![id.into(), now.into()],
    )
    .await?;
    Ok(())
}
fn object(
    row: &QueryResult,
    slot: Slot,
    id: Uuid,
    kind: ObjectKind,
) -> Result<ObjectRecord, FileError> {
    let (sha, len) = if kind == ObjectKind::Thumbnail {
        ("object_b", "length_b")
    } else {
        ("object_a", "length_a")
    };
    let sha: Vec<u8> = get(row, sha)?;
    Ok(ObjectRecord::from_record(
        ObjectKey::from_record(slot.scope(), id, kind),
        usize::try_from(get::<i32>(row, len)?).map_err(|_| DB)?,
        sha.try_into().map_err(|_| DB)?,
    ))
}
async fn bounded_io<T>(
    budget: Duration,
    io: impl Future<Output = Result<T, ObjectError>>,
) -> Result<T, FileError> {
    Ok(tokio::time::timeout(budget, io).await.map_err(|_| DB)??)
}

fn get<T: sea_orm::TryGetable>(row: &QueryResult, name: &str) -> Result<T, FileError> {
    row.try_get("", name).map_err(|_| DB)
}
fn limit(row: &QueryResult) -> Result<usize, FileError> {
    usize::try_from(get::<i32>(row, "max_bytes")?).map_err(|_| DB)
}
fn i32_len(record: ObjectRecord) -> Result<i32, FileError> {
    i32::try_from(record.byte_len()).map_err(|_| DB)
}
fn format_value(format: DerivativeFormat) -> i16 {
    match format {
        DerivativeFormat::Jpeg => 1,
        DerivativeFormat::Png => 2,
    }
}

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_private_files_f1/persistence/tests.rs"]
mod tests;
