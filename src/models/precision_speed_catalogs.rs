use sea_orm::entity::prelude::*;
use sea_orm::{AccessMode, IsolationLevel, QuerySelect, Set, TransactionTrait};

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
