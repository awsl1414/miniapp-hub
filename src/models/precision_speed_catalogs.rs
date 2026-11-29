use sea_orm::entity::prelude::*;
use sea_orm::{AccessMode, IsolationLevel, QueryOrder, QuerySelect, Set, TransactionTrait};

use crate::miniapps::precision_speed::catalog::{
    ApprovalEvidence, CandidateSnapshot, Catalog, CatalogError, CatalogHead, CatalogNode,
    CatalogSnapshot, EndpointUrls, Observation, ProbeResult, ProbeTarget, Revision, SOURCE,
    SnapshotVersion, Suspension, SyncSnapshot,
};
use crate::miniapps::precision_speed::ip_region::RegionHint;
use crate::platform::applications::AppId;

use super::_entities::precision_speed_catalogs::{ActiveModel, Entity, Model};
use super::_entities::{
    precision_speed_admissions as admissions, precision_speed_snapshots as snapshots,
};

impl ActiveModelBehavior for ActiveModel {}

impl Model {
    async fn get(db: &impl ConnectionTrait, for_write: bool) -> Result<Self, DbErr> {
        let query = Entity::find_by_id(SOURCE);
        let query = if for_write {
            query.lock_exclusive()
        } else {
            query
        };
        query
            .one(db)
            .await?
            .ok_or_else(|| DbErr::RecordNotFound("缺少目录来源".to_owned()))
    }

    async fn pin(db: &impl ConnectionTrait) -> Result<Self, DbErr> {
        Entity::find_by_id(SOURCE)
            .lock_shared()
            .one(db)
            .await?
            .ok_or_else(|| DbErr::RecordNotFound("缺少目录来源".to_owned()))
    }

    fn head(&self) -> CatalogHead {
        CatalogHead {
            revision: Revision(self.revision),
            version: self.snapshot_id.map(SnapshotVersion),
            last_synced_at: self.last_synced_at,
        }
    }

    async fn snapshot(
        &self,
        db: &impl ConnectionTrait,
    ) -> Result<Option<CatalogSnapshot>, CatalogError> {
        if let Some(version) = self.head().version {
            Ok(Some(
                snapshots::Model::get(db, version).await?.into_snapshot()?,
            ))
        } else {
            Ok(None)
        }
    }
}

impl Catalog {
    pub async fn head(db: &DatabaseConnection) -> Result<CatalogHead, CatalogError> {
        Ok(Model::get(db, false).await?.head())
    }

    pub async fn publish(
        db: &DatabaseConnection,
        expected: Revision,
        input: SyncSnapshot,
    ) -> Result<CatalogHead, CatalogError> {
        let nodes =
            serde_json::to_value(&input.nodes).map_err(|_| CatalogError::InvalidSnapshot)?;
        Self::switch(db, expected, Publication::Sync(&input, nodes)).await
    }

    pub async fn rollback(
        db: &DatabaseConnection,
        expected: Revision,
        version: SnapshotVersion,
    ) -> Result<CatalogHead, CatalogError> {
        Self::switch(db, expected, Publication::Rollback(version)).await
    }

    async fn switch(
        db: &DatabaseConnection,
        expected: Revision,
        publication: Publication<'_>,
    ) -> Result<CatalogHead, CatalogError> {
        let txn = db
            .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
            .await?;
        let head = Model::get(&txn, true).await?;
        if head.head().revision != expected {
            txn.rollback().await?;
            return Err(CatalogError::Conflict);
        }
        let (version, synced_at) = match publication {
            Publication::Sync(input, nodes) => (
                snapshots::Model::store(&txn, input, nodes).await?,
                head.last_synced_at.max(Some(input.synced_at)),
            ),
            Publication::Rollback(version) => {
                snapshots::Model::get(&txn, version).await?;
                (version, head.last_synced_at)
            }
        };
        let mut row = ActiveModel::from(head);
        // 回滚可能再次指向同一内容版本，递增的发布序号阻止旧任务误通过比较。
        row.revision = Set(expected.0 + 1);
        row.snapshot_id = Set(Some(version.0));
        row.last_synced_at = Set(synced_at);
        let head = row.update(&txn).await?.head();
        snapshots::Model::prune(&txn, version).await?;
        txn.commit().await?;
        Ok(head)
    }

    pub async fn approve(
        db: &DatabaseConnection,
        app: AppId,
        node_id: &str,
        urls: &EndpointUrls,
        evidence: ApprovalEvidence,
        now: DateTimeWithTimeZone,
    ) -> Result<(), CatalogError> {
        if !evidence.valid_at(now) {
            return Err(CatalogError::InvalidEvidence);
        }
        let txn = db
            .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
            .await?;
        let head = Model::pin(&txn).await?;
        if !head.snapshot(&txn).await?.is_some_and(|snapshot| {
            snapshot
                .nodes
                .get(node_id)
                .is_some_and(|node| node.supports_admission() && node.urls == *urls)
        }) {
            return Err(CatalogError::NotCurrentEndpoint);
        }
        admissions::Model::approve(&txn, app, node_id, urls.fingerprint(), evidence).await?;
        txn.commit().await?;
        Ok(())
    }

    pub async fn suspend(
        db: &DatabaseConnection,
        app: AppId,
        node_id: &str,
        urls: &EndpointUrls,
        reason: Suspension,
    ) -> Result<bool, CatalogError> {
        Ok(admissions::Model::suspend(db, app, node_id, urls.fingerprint(), reason).await?)
    }

    pub async fn read_candidates(
        db: &DatabaseConnection,
        app: AppId,
        now: DateTimeWithTimeZone,
        hint: Option<&RegionHint>,
    ) -> Result<Option<CandidateSnapshot>, CatalogError> {
        let Some((_, snapshot, admissions)) = Self::read_approved(db, app, now).await? else {
            return Ok(None);
        };
        let eligible = admissions.into_iter().filter_map(|row| {
            let node = matching_node(&snapshot, &row)?;
            row.eligible(node, now)
        });
        Ok(CandidateSnapshot::select(snapshot.version, eligible, hint))
    }

    pub async fn probe_targets(
        db: &DatabaseConnection,
        app: AppId,
        now: DateTimeWithTimeZone,
    ) -> Result<Vec<ProbeTarget>, CatalogError> {
        let Some((revision, snapshot, admissions)) = Self::read_approved(db, app, now).await?
        else {
            return Ok(Vec::new());
        };
        let mut targets = Vec::new();
        for row in admissions {
            if let Some(node) = matching_node(&snapshot, &row) {
                let evidence = row.evidence()?;
                targets.push(ProbeTarget {
                    app,
                    revision,
                    approval_revision: row.approval_revision,
                    node_id: row.node_id,
                    urls: node.urls.clone(),
                    max_probes_per_hour: evidence.max_probes_per_hour,
                    last_observed_at: row.last_observed_at,
                });
            }
        }
        Ok(targets)
    }

    pub(crate) async fn reserve_health_probe(
        db: &DatabaseConnection,
        apps: &[AppId],
        endpoint: &reqwest::Url,
        revision: Revision,
    ) -> Result<Vec<ProbeTarget>, CatalogError> {
        use crate::miniapps::precision_speed::catalog::health_budget;

        let txn = db
            .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
            .await?;
        txn.execute_unprepared(
            "SET LOCAL lock_timeout = '500ms'; SET LOCAL statement_timeout = '1s'",
        )
        .await?;
        let Some((now, targets)) = Self::health_approvals(&txn, endpoint, revision, true).await?
        else {
            txn.rollback().await?;
            return Ok(Vec::new());
        };
        let limit = targets
            .iter()
            .map(ProbeTarget::max_probes_per_hour)
            .min()
            .unwrap_or(0);
        if !targets.iter().any(|target| apps.contains(&target.app))
            || !health_budget::reserve(&txn, endpoint, now, limit).await?
        {
            txn.rollback().await?;
            return Ok(Vec::new());
        }
        txn.commit().await?;
        Ok(targets)
    }

    pub(crate) async fn health_approvals_current(
        db: &DatabaseConnection,
        endpoint: &reqwest::Url,
        revision: Revision,
        reserved: &[ProbeTarget],
    ) -> Result<bool, CatalogError> {
        let txn = db
            .begin_with_config(
                Some(IsolationLevel::RepeatableRead),
                Some(AccessMode::ReadOnly),
            )
            .await?;
        let current = Self::health_approvals(&txn, endpoint, revision, false).await?;
        txn.commit().await?;
        Ok(current.is_some_and(|(_, current)| current == reserved))
    }

    async fn health_approvals(
        txn: &sea_orm::DatabaseTransaction,
        endpoint: &reqwest::Url,
        revision: Revision,
        lock: bool,
    ) -> Result<Option<(DateTimeWithTimeZone, Vec<ProbeTarget>)>, CatalogError> {
        use crate::miniapps::precision_speed::catalog::health;
        use sea_orm::{DbBackend, Statement};

        // 批准需要来源行共享锁；领取时取独占锁，防止漏掉并发加入的更严限额。
        let head = Model::get(txn, lock).await?;
        if head.head().revision != revision {
            return Ok(None);
        }
        let Some(snapshot) = head.snapshot(txn).await? else {
            return Ok(None);
        };
        let node_ids: Vec<_> = snapshot
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.supports_admission() && health::endpoint(&node.urls).as_ref() == Some(endpoint)
            })
            .map(|(id, _)| id.clone())
            .collect();
        let query = admissions::Entity::find()
            .filter(admissions::Column::Source.eq(SOURCE))
            .filter(admissions::Column::NodeId.is_in(node_ids))
            .filter(admissions::Column::Status.eq("approved"))
            .order_by_asc(admissions::Column::AppId)
            .order_by_asc(admissions::Column::NodeId);
        let rows = if lock { query.lock_shared() } else { query }
            .all(txn)
            .await?;
        let clock = txn
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT clock_timestamp() AS now",
            ))
            .await?
            .ok_or_else(|| DbErr::RecordNotFound("缺少健康作业时钟".to_owned()))?;
        let now: DateTimeWithTimeZone = clock.try_get("", "now")?;
        if (DateTimeUtc::from(std::time::SystemTime::now()).fixed_offset() - now)
            .num_milliseconds()
            .unsigned_abs()
            > 500
        {
            return Ok(None);
        }
        let mut targets = Vec::new();
        for row in rows {
            let Some(node) = matching_node(&snapshot, &row) else {
                continue;
            };
            if row.valid_until <= now {
                continue;
            }
            let evidence = row.evidence()?;
            if row.valid_until.timestamp_micros() != evidence.valid_until.timestamp_micros()
                || !evidence.valid_at(now + std::time::Duration::from_secs(3))
                || row.last_observed_at.is_some_and(|last| last > now)
            {
                return Ok(None);
            }
            targets.push(ProbeTarget {
                app: AppId::new(row.app_id).map_err(|_| CatalogError::InvalidEvidence)?,
                revision,
                approval_revision: row.approval_revision,
                node_id: row.node_id,
                urls: node.urls.clone(),
                max_probes_per_hour: evidence.max_probes_per_hour,
                last_observed_at: row.last_observed_at,
            });
        }
        Ok(Some((now, targets)))
    }

    async fn read_approved(
        db: &DatabaseConnection,
        app: AppId,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<(Revision, CatalogSnapshot, Vec<admissions::Model>)>, CatalogError> {
        let txn = db
            .begin_with_config(
                Some(IsolationLevel::RepeatableRead),
                Some(AccessMode::ReadOnly),
            )
            .await?;
        let head = Model::get(&txn, false).await?;
        let data = if let Some(snapshot) = head.snapshot(&txn).await? {
            Some((
                head.head().revision,
                snapshot,
                admissions::Model::approved(&txn, app, now).await?,
            ))
        } else {
            None
        };
        txn.commit().await?;
        Ok(data)
    }

    pub async fn record_probe(
        db: &DatabaseConnection,
        target: &ProbeTarget,
        observed_at: DateTimeWithTimeZone,
        now: DateTimeWithTimeZone,
        result: ProbeResult,
    ) -> Result<Observation, CatalogError> {
        if observed_at > now
            || matches!(result, ProbeResult::Success { latency_ms } if latency_ms < 0)
        {
            return Err(CatalogError::InvalidObservation);
        }
        let txn = db
            .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
            .await?;
        // 与发布互斥，避免已移除节点的在途结果在回滚后被重新采用。
        if Model::pin(&txn).await?.head().revision != target.revision {
            txn.rollback().await?;
            return Ok(Observation::Stale);
        }
        let Some(row) = admissions::Model::for_observation(&txn, target, observed_at, now).await?
        else {
            txn.rollback().await?;
            return Ok(Observation::Stale);
        };
        admissions::ActiveModel::from(row)
            .observe(&txn, observed_at, result)
            .await?;
        txn.commit().await?;
        Ok(Observation::Recorded)
    }
}

enum Publication<'a> {
    Sync(&'a SyncSnapshot, Json),
    Rollback(SnapshotVersion),
}

fn matching_node<'a>(
    snapshot: &'a CatalogSnapshot,
    row: &admissions::Model,
) -> Option<&'a CatalogNode> {
    snapshot
        .nodes
        .get(&row.node_id)
        .filter(|node| node.supports_admission() && node.urls.fingerprint() == row.fingerprint)
}
