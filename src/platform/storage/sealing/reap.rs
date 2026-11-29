use super::*;

const MAX_BATCH: u32 = 32;
pub(super) const RECHECK_MS: i64 = 86_400_000;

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
        for _ in 0..limit.min(MAX_BATCH) {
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
        Ok(report)
    }

    pub(super) async fn claim_reap(&self) -> Result<Option<ReapWork>, FileError> {
        let now = (self.now)();
        let token = Uuid::new_v4();
        row(&self.db, "WITH candidate AS (
            SELECT id FROM miniapp_private_file_generations WHERE reap_at <= $1
              AND (reap_until IS NULL OR reap_until <= $1)
            ORDER BY reap_at,id LIMIT 1 FOR UPDATE SKIP LOCKED
          ) UPDATE miniapp_private_file_generations g SET reap_started=true,reap_token=$2,reap_until=$3
            FROM candidate c WHERE g.id=c.id
            RETURNING g.id,g.app_id,g.user_id,g.slot_id,g.is_pair,g.object_a IS NULL AS uncertain",
            vec![now.into(),token.into(),now.saturating_add(LEASE_MS).into()]).await?.map(|r| {
            let app=AppId::new(get(&r,"app_id")?).map_err(|_|DB)?;
            Ok(ReapWork { scope:ObjectScope::new(app,get(&r,"user_id")?,get(&r,"slot_id")?),id:get(&r,"id")?,pair:get(&r,"is_pair")?,uncertain:get(&r,"uncertain")?,token })
        }).transpose()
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
        Ok(())
    }

    pub(super) async fn finish_reap(
        &self,
        work: ReapWork,
        success: bool,
    ) -> Result<bool, FileError> {
        let now = (self.now)();
        // 未确认的写入可能在超时后落盘。保留其回收记录并复查，不能把一次未找到当作最终擦除。
        let result = row(
            &self.db,
            "UPDATE miniapp_private_file_generations SET reap_token=NULL,reap_until=NULL,
             deleted_at=CASE WHEN $3 AND object_a IS NOT NULL THEN $4 ELSE deleted_at END,
             reap_at=CASE WHEN NOT $3 THEN $5 WHEN object_a IS NULL THEN $6 ELSE NULL END
             WHERE id=$1 AND reap_token=$2 AND reap_until>$4 RETURNING id",
            vec![
                work.id.into(),
                work.token.into(),
                success.into(),
                now.into(),
                now.saturating_add(GRACE_MS).into(),
                now.saturating_add(RECHECK_MS).into(),
            ],
        )
        .await?;
        Ok(result.is_some())
    }
}
