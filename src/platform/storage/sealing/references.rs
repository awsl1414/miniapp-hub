use super::*;
use crate::models::miniapp_private_files::CLOCK_MS;

#[derive(Clone, Copy)]
pub struct SealedFile {
    pub slot: Slot,
    pub generation: Uuid,
}

#[derive(Clone, Copy)]
pub struct FileReference {
    pub file: SealedFile,
    pub id: Uuid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceState {
    Bound,
    Released,
}

/// 调用方必须先完成业务复核：这里只区分「本次精确未绑定代次」与「已绑定的稳定引用」。
pub(crate) enum ReadAccess {
    Evidence { expires_at_ms: i64 },
    Bound(Uuid),
}

pub(crate) const UNBOUND_FULL: &str = "f.sealed = g.id AND NOT f.released AND g.is_pair
    AND g.reference_id IS NULL AND g.reference_released_at IS NULL
    AND NOT g.reap_started AND g.deleted_at IS NULL";

const EXACT: &str = "g.slot_id=$1 AND g.app_id=$2 AND g.user_id=$3 AND g.purpose=$4 AND g.id=$5";

impl SealedFile {
    fn args(self) -> Vec<Value> {
        let mut args = self.slot.args();
        args.push(self.generation.into());
        args
    }
}

impl PrivateFiles {
    pub(in crate::platform::storage) async fn community_unbound_until_in(
        &self,
        txn: &DatabaseTransaction,
        upload: Upload,
        generation: Uuid,
    ) -> Result<i64, FileError> {
        let slot = lock_slot(txn, upload.slot).await?;
        if get::<i64>(&slot, "session_id")? != upload.session_id
            || get::<bool>(&slot, "released")?
            || get::<Option<Uuid>>(&slot, "sealed")? != Some(generation)
        {
            return Err(FileError::Missing);
        }
        lock_generations(txn, upload.slot, generation, None).await?;
        // 锁等待可能跨过会话寿命或未绑定截止；不能使用进入事务时的时钟。
        let now = self.time(txn, Some(upload)).await?;
        let file = SealedFile {
            slot: upload.slot,
            generation,
        };
        let mut args = file.args();
        args.push(now.into());
        let data = row(
            txn,
            &format!(
                "SELECT g.unbound_until FROM miniapp_private_file_generations g
                 JOIN miniapp_private_files f ON f.id=g.slot_id
                 WHERE {EXACT} AND {UNBOUND_FULL} AND g.unbound_until > $6"
            ),
            args,
        )
        .await?
        .ok_or(FileError::Missing)?;
        get(&data, "unbound_until")
    }

    pub(in crate::platform::storage) async fn community_unsealed_until_in(
        &self,
        txn: &DatabaseTransaction,
        upload: Upload,
    ) -> Result<i64, FileError> {
        let slot = lock_slot(txn, upload.slot).await?;
        let now = self.time(txn, Some(upload)).await?;
        let expires = get::<i64>(&slot, "expires_at")?;
        if get::<i64>(&slot, "session_id")? != upload.session_id
            || get::<bool>(&slot, "released")?
            || expires <= now
        {
            return Err(FileError::Missing);
        }
        Ok(expires)
    }

    pub(in crate::platform::storage) async fn cancel_community_unbound_in(
        txn: &DatabaseTransaction,
        upload: Upload,
    ) -> Result<(), FileError> {
        let slot = lock_slot(txn, upload.slot).await?;
        if get::<i64>(&slot, "session_id")? != upload.session_id || get::<bool>(&slot, "released")?
        {
            return Err(FileError::Missing);
        }
        if row(txn, "SELECT 1 FROM miniapp_private_file_generations WHERE slot_id=$1 AND reference_id IS NOT NULL", vec![upload.slot.id.into()]).await?.is_some() {
            return Err(FileError::Missing);
        }
        Self::cancel_unbound_in(txn, upload.slot).await
    }

    pub(crate) async fn cancel_unbound_in(
        txn: &DatabaseTransaction,
        slot: Slot,
    ) -> Result<(), FileError> {
        let Some(found) = row(txn, &format!("UPDATE miniapp_private_files SET released=true, grant_digest=NULL, pending=NULL, staged=NULL, sealed=NULL, lease=NULL, lease_until=NULL WHERE {SLOT_WHERE} RETURNING id"), slot.args()).await? else {
            return Ok(());
        };
        let id: Uuid = get(&found, "id")?;
        // 写入意图的租约仍须保留；有确定字节的代次可立即交给回收器。
        let now = clock(txn, None).await?.ok_or(DB)?;
        change(txn, "UPDATE miniapp_private_file_generations SET reap_at=LEAST(reap_at,$2),
            unbound_until=CASE WHEN unbound_until IS NOT NULL THEN LEAST(unbound_until,$2) END
            WHERE slot_id=$1 AND reference_id IS NULL AND object_a IS NOT NULL AND NOT legacy_unknown AND NOT reap_started AND deleted_at IS NULL", vec![id.into(),now.into()]).await
            .map_err(Into::into)
    }

    #[allow(dead_code, reason = "原会话后台领取仅在隔离装配验证")]
    pub(crate) async fn lock_community_review_evidence_in(
        fence: &crate::platform::auth::OriginalSessionFence<'_>,
        slot_id: Uuid,
        generation: Uuid,
    ) -> Result<([u8; 32], usize, DerivativeFormat, i64), FileError> {
        let (tx, app, subject, session) = fence.parts();
        let slot = Slot {
            app,
            subject,
            id: slot_id,
            purpose: Purpose::Community,
        };
        let locked = lock_slot(tx, slot).await?;
        if get::<i64>(&locked, "session_id")? != session {
            return Err(FileError::Missing);
        }
        lock_generations(tx, slot, generation, None).await?;
        let file = SealedFile { slot, generation };
        let data = row(
            tx,
            &format!(
                "SELECT g.object_a,g.length_a,g.format_a,g.unbound_until
             FROM miniapp_private_file_generations g JOIN miniapp_private_files f ON f.id=g.slot_id
             WHERE {EXACT} AND {UNBOUND_FULL}"
            ),
            file.args(),
        )
        .await?
        .ok_or(FileError::Missing)?;
        let format = match get::<i16>(&data, "format_a")? {
            1 => DerivativeFormat::Jpeg,
            2 => DerivativeFormat::Png,
            _ => return Err(DB),
        };
        let object = object(&data, slot, generation, ObjectKind::Full)?;
        Ok((
            object.sha256(),
            object.byte_len(),
            format,
            get(&data, "unbound_until")?,
        ))
    }

    pub(crate) async fn full_evidence_in(
        txn: &DatabaseTransaction,
        file: SealedFile,
    ) -> Result<(ObjectRecord, DerivativeFormat), FileError> {
        let data = row(
            txn,
            &format!(
                "SELECT g.object_a,g.length_a,g.format_a
            FROM miniapp_private_file_generations g JOIN miniapp_private_files f ON f.id=g.slot_id
            WHERE {EXACT} AND {UNBOUND_FULL} AND g.unbound_until > {CLOCK_MS}"
            ),
            file.args(),
        )
        .await?
        .ok_or(FileError::Missing)?;
        let format = match get::<i16>(&data, "format_a")? {
            1 => DerivativeFormat::Jpeg,
            2 => DerivativeFormat::Png,
            _ => return Err(DB),
        };
        Ok((
            object(&data, file.slot, file.generation, ObjectKind::Full)?,
            format,
        ))
    }

    pub(crate) async fn read_review_full(
        &self,
        file: SealedFile,
        bytes: usize,
        digest: [u8; 32],
    ) -> Result<Vec<u8>, FileError> {
        if file.slot.purpose != Purpose::Avatar {
            return Err(FileError::Missing);
        }
        let key = ObjectKey::from_record(file.slot.scope(), file.generation, ObjectKind::Full);
        bounded_io(
            IO_TIMEOUT,
            self.io.read_exact(
                ObjectRecord::from_record(key, bytes, digest),
                images::MAX_FULL_BYTES,
            ),
        )
        .await
    }

    /// 域须先锁定并重验业务权限；引用 ID 必须在业务重试间保持稳定。
    pub async fn bind_in(
        &self,
        txn: &DatabaseTransaction,
        reference: FileReference,
    ) -> Result<(), FileError> {
        let file = reference.file;
        let slot = lock_slot(txn, file.slot).await?;
        if get::<bool>(&slot, "released")?
            || get::<Option<Uuid>>(&slot, "sealed")? != Some(file.generation)
        {
            return Err(FileError::Missing);
        }
        lock_generations(txn, file.slot, file.generation, None).await?;
        let now = self.time(txn, None).await?;
        let mut args = file.args();
        args.extend([reference.id.into(), now.into()]);
        row(txn, &format!("UPDATE miniapp_private_file_generations g SET reference_id=$6,reap_at=NULL
            WHERE {EXACT} AND g.unbound_until IS NOT NULL AND g.reference_released_at IS NULL
              AND NOT g.reap_started AND g.deleted_at IS NULL
              AND (g.reference_id=$6 OR (g.reference_id IS NULL AND g.unbound_until>$7)) RETURNING id"), args)
            .await?.ok_or(FileError::Missing)?;
        Ok(())
    }

    /// 域删除或替换业务引用与释放必须一起提交；释放回执到期后按域持久记录对账。
    pub async fn release_in(
        &self,
        txn: &DatabaseTransaction,
        reference: FileReference,
    ) -> Result<(), FileError> {
        Self::release_reference(txn, reference, Some(self)).await
    }

    pub(crate) async fn release_reference_in(
        txn: &DatabaseTransaction,
        reference: FileReference,
    ) -> Result<(), FileError> {
        Self::release_reference(txn, reference, None).await
    }

    async fn release_reference(
        txn: &DatabaseTransaction,
        reference: FileReference,
        files: Option<&Self>,
    ) -> Result<(), FileError> {
        let file = reference.file;
        lock_slot(txn, file.slot).await?;
        lock_generations(txn, file.slot, file.generation, None).await?;
        let now = match files {
            Some(files) => files.time(txn, None).await?,
            None => clock(txn, None).await?.ok_or(DB)?,
        };
        let mut args = file.args();
        args.extend([reference.id.into(), now.into()]);
        row(
            txn,
            &format!(
                "UPDATE miniapp_private_file_generations g
            SET reference_released_at=COALESCE(reference_released_at,$7),
                reap_at=CASE WHEN reference_released_at IS NULL THEN $7 ELSE reap_at END
            WHERE {EXACT} AND g.reference_id=$6 RETURNING id"
            ),
            args,
        )
        .await?
        .ok_or(FileError::Missing)?;
        Ok(())
    }

    /// 只供已验证业务范围的调用方对账；不是下载权限或存在性探针。
    pub async fn reference_state(
        &self,
        reference: FileReference,
    ) -> Result<Option<ReferenceState>, FileError> {
        let mut args = reference.file.args();
        args.push(reference.id.into());
        row(
            &self.db,
            &format!(
                "SELECT reference_released_at IS NOT NULL AS released
            FROM miniapp_private_file_generations g WHERE {EXACT} AND g.reference_id=$6"
            ),
            args,
        )
        .await?
        .map(|r| {
            get::<bool>(&r, "released").map(|released| {
                if released {
                    ReferenceState::Released
                } else {
                    ReferenceState::Bound
                }
            })
        })
        .transpose()
    }

    pub(crate) async fn read_variant(
        &self,
        file: SealedFile,
        access: ReadAccess,
        kind: ObjectKind,
    ) -> Result<(Vec<u8>, DerivativeFormat), FileError> {
        let (record, format) = self.variant_record(file, access, kind).await?;
        let bytes = bounded_io(
            IO_TIMEOUT,
            self.io.read_exact(record, images::MAX_FULL_BYTES),
        )
        .await?;
        Ok((bytes, format))
    }

    pub(in crate::platform::storage) async fn variant_record(
        &self,
        file: SealedFile,
        access: ReadAccess,
        kind: ObjectKind,
    ) -> Result<(ObjectRecord, DerivativeFormat), FileError> {
        if kind == ObjectKind::Staging {
            return Err(FileError::Missing);
        }
        let mut args = file.args();
        let rule = match access {
            ReadAccess::Evidence { expires_at_ms } => {
                args.push(expires_at_ms.into());
                format!("g.reference_id IS NULL AND LEAST(g.unbound_until,$6) > {CLOCK_MS}")
            }
            ReadAccess::Bound(id) => {
                args.push(id.into());
                "g.reference_id=$6".into()
            }
        };
        let data = row(&self.db, &format!("SELECT g.object_a,g.length_a,g.format_a,g.object_b,g.length_b,g.format_b
            FROM miniapp_private_files f JOIN miniapp_private_file_generations g ON (g.slot_id,g.id)=(f.id,f.sealed)
            WHERE {EXACT} AND NOT g.reap_started AND g.deleted_at IS NULL
              AND g.unbound_until IS NOT NULL AND g.reference_released_at IS NULL AND {rule}"), args)
            .await?.ok_or(FileError::Missing)?;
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
        Ok((object(&data, file.slot, file.generation, kind)?, format))
    }
}
