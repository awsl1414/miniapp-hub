use super::*;

const MAX_BATCH: u32 = 32;
pub(super) const RECHECK_MS: i64 = 86_400_000;
const RECEIPT_MS: i64 = 7 * RECHECK_MS;

#[derive(Default)]
pub(crate) struct ReapSummary {
    pub removed: u32,
    pub failed: u32,
    pub needs_recheck: u32,
}

pub(super) struct ReapWork {
    scope: ObjectScope,
    id: Uuid,
    token: Uuid,
    pair: bool,
    uncertain: bool,
}

impl PrivateFiles {
    pub(crate) async fn reap(&self, limit: u32) -> Result<ReapSummary, FileError> {
        let mut report = ReapSummary::default();
        let limit = limit.min(MAX_BATCH);
        for _ in 0..limit {
            let Some(work) = self.claim_reap().await? else {
                break;
            };
            let result = tokio::time::timeout(IO_TIMEOUT, self.delete_generation(&work)).await;
            let success = matches!(result, Ok(Ok(())));
            let uncertain = work.uncertain;
            if self.finish_reap(work, success).await? && success {
                report.removed += 1;
                report.needs_recheck += u32::from(uncertain);
            } else {
                report.failed += 1;
            }
        }
        self.prune_receipts(limit).await?;
        Ok(report)
    }

    pub(super) async fn claim_reap(&self) -> Result<Option<ReapWork>, FileError> {
        let txn = self.db.begin().await?;
        let now = self.time(&txn, None).await?;
        let Some(candidate) = row(
            &txn,
            "SELECT id FROM miniapp_private_file_generations WHERE reap_at <= $1
            AND (reap_until IS NULL OR reap_until <= $1) AND NOT legacy_unknown
            AND (reference_id IS NULL OR reference_released_at IS NOT NULL)
            ORDER BY reap_at,id LIMIT 1 FOR UPDATE SKIP LOCKED",
            vec![now.into()],
        )
        .await?
        else {
            return Ok(None);
        };
        let token = Uuid::new_v4();
        let id: Uuid = get(&candidate, "id")?;
        let now = self.time(&txn, None).await?;
        let work = row(&txn, "UPDATE miniapp_private_file_generations SET reap_started=true,reap_token=$2,reap_until=$3
            WHERE id=$1 AND reap_at <= $4 AND (reap_until IS NULL OR reap_until <= $4)
            RETURNING app_id,user_id,slot_id,is_pair,object_a IS NULL AS uncertain",
            vec![id.into(), token.into(), now.saturating_add(LEASE_MS).into(), now.into()]).await?;
        txn.commit().await?;
        work.map(|r| {
            let app = AppId::new(get(&r, "app_id")?).map_err(|_| DB)?;
            Ok(ReapWork {
                scope: ObjectScope::new(app, get(&r, "user_id")?, get(&r, "slot_id")?),
                id,
                pair: get(&r, "is_pair")?,
                uncertain: get(&r, "uncertain")?,
                token,
            })
        })
        .transpose()
    }

    pub(super) async fn delete_generation(&self, work: &ReapWork) -> Result<(), ObjectError> {
        let kinds: &[ObjectKind] = if work.pair {
            &[ObjectKind::Full, ObjectKind::Thumbnail]
        } else {
            &[ObjectKind::Staging]
        };
        for &kind in kinds {
            self.io
                .delete(ObjectKey::from_record(work.scope, work.id, kind))
                .await?;
        }
        self.io
            .prune_empty_parents(ObjectKey::from_record(work.scope, work.id, kinds[0]))
            .await
    }

    pub(super) async fn finish_reap(
        &self,
        work: ReapWork,
        success: bool,
    ) -> Result<bool, FileError> {
        let txn = self.db.begin().await?;
        let args = vec![work.id.into(), work.token.into()];
        if row(&txn, "SELECT id FROM miniapp_private_file_generations WHERE id=$1 AND reap_token=$2 FOR UPDATE", args.clone()).await?.is_none() {
            return Ok(false);
        }
        let now = self.time(&txn, None).await?;
        // 不确定的写可在租约外落盘，因此一次删除或未找到不能终结该代次。
        let result = row(
            &txn,
            "UPDATE miniapp_private_file_generations SET reap_token=NULL,reap_until=NULL,
             deleted_at=CASE WHEN $3 AND object_a IS NOT NULL THEN $4 ELSE deleted_at END,
             reap_at=CASE WHEN NOT $3 THEN $5 WHEN object_a IS NULL THEN $6 ELSE NULL END
             WHERE id=$1 AND reap_token=$2 AND reap_until>$4 RETURNING id",
            args.into_iter()
                .chain([
                    success.into(),
                    now.into(),
                    now.saturating_add(GRACE_MS).into(),
                    now.saturating_add(RECHECK_MS).into(),
                ])
                .collect(),
        )
        .await?;
        txn.commit().await?;
        Ok(result.is_some())
    }

    async fn prune_receipts(&self, limit: u32) -> Result<(), FileError> {
        if limit == 0 {
            return Ok(());
        }
        let txn = self.db.begin().await?;
        let now = self.time(&txn, None).await?;
        let cap = i64::from(limit);
        change(
            &txn,
            "WITH expired AS (SELECT id FROM miniapp_private_files WHERE grant_digest IS NOT NULL
              AND expires_at <= $1 ORDER BY expires_at,id LIMIT $2 FOR UPDATE SKIP LOCKED)
            UPDATE miniapp_private_files f SET grant_digest=NULL FROM expired e WHERE f.id=e.id",
            vec![now.into(), cap.into()],
        )
        .await?;
        txn.commit().await?;
        for _ in 0..limit {
            let txn = self.db.begin().await?;
            let Some(r) = row(
                &txn,
                "SELECT f.id AS slot,g.id FROM miniapp_private_file_generations g
                JOIN miniapp_private_files f ON f.id=g.slot_id WHERE g.deleted_at <= $1
                ORDER BY g.deleted_at,g.id LIMIT 1 FOR UPDATE OF f SKIP LOCKED",
                vec![now.saturating_sub(RECEIPT_MS).into()],
            )
            .await?
            else {
                break;
            };
            let slot: Uuid = get(&r, "slot")?;
            let id: Uuid = get(&r, "id")?;
            change(
                &txn,
                "UPDATE miniapp_private_files SET
                staged=NULLIF(staged,$2),pending=NULLIF(pending,$2),sealed=NULLIF(sealed,$2),
                lease_until=CASE WHEN lease=$2 THEN NULL ELSE lease_until END,lease=NULLIF(lease,$2)
                WHERE id=$1",
                vec![slot.into(), id.into()],
            )
            .await?;
            change(
                &txn,
                "DELETE FROM miniapp_private_file_generations WHERE slot_id=$1 AND id=$2",
                vec![slot.into(), id.into()],
            )
            .await?;
            txn.commit().await?;
        }
        let txn = self.db.begin().await?;
        use sea_orm::{ConnectionTrait, DbBackend, Statement};
        let slots = txn.query_all_raw(Statement::from_sql_and_values(DbBackend::Postgres,
            "SELECT id FROM miniapp_private_files f WHERE expires_at <= $1 AND grant_digest IS NULL
              AND NOT EXISTS (SELECT 1 FROM miniapp_private_file_generations WHERE slot_id=f.id)
            ORDER BY expires_at,id LIMIT $2 FOR UPDATE SKIP LOCKED", [now.into(),cap.into()])).await?;
        for slot in slots {
            // 新语句的快照才能看见等待期间已提交的代次。
            change(&txn,"DELETE FROM miniapp_private_files f WHERE id=$1
                  AND NOT EXISTS (SELECT 1 FROM miniapp_private_file_generations WHERE slot_id=f.id)",
                vec![get::<Uuid>(&slot,"id")?.into()]).await?;
        }
        txn.commit().await?;
        Ok(())
    }
}
