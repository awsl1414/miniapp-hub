use sea_orm::entity::prelude::*;
use sea_orm::{DbBackend, QuerySelect, Set, Statement};

use crate::miniapps::precision_speed::catalog::{
    ApprovalEvidence, CatalogError, CatalogNode, EligibleNode, HEALTH_TTL_SECS, ProbeResult,
    ProbeTarget, SOURCE, Suspension,
};
use crate::platform::applications::AppId;

use super::_entities::precision_speed_admissions::{ActiveModel, Column, Entity, Model};

impl ActiveModelBehavior for ActiveModel {}

const APPROVED: &str = "approved";
const PROBE_WINDOW_SIZE: i16 = 12;

impl Model {
    pub(super) async fn approved(
        db: &impl ConnectionTrait,
        app: AppId,
        now: DateTimeWithTimeZone,
    ) -> Result<Vec<Self>, DbErr> {
        Entity::find()
            .filter(Column::AppId.eq(app.as_uuid()))
            .filter(Column::Source.eq(SOURCE))
            .filter(Column::Status.eq(APPROVED))
            .filter(Column::ValidUntil.gt(now))
            .all(db)
            .await
    }

    pub(super) fn evidence(&self) -> Result<ApprovalEvidence, CatalogError> {
        serde_json::from_value(self.evidence.clone())
            .map_err(|_| DbErr::Json("准入证据无法解析".to_owned()).into())
    }

    pub(super) fn eligible(
        self,
        node: &CatalogNode,
        now: DateTimeWithTimeZone,
    ) -> Option<EligibleNode> {
        let success = self.last_success_at?;
        (self.healthy && fresh(success, now)).then_some(EligibleNode {
            node_id: self.node_id,
            node: node.clone(),
            last_success_at: success,
            latency_ms: self.latency_ms?,
            successful_probes: self.probe_window.count_ones() as i16,
            total_probes: self.total_probes,
        })
    }

    pub(super) async fn approve(
        db: &impl ConnectionTrait,
        app: AppId,
        node_id: &str,
        fingerprint: String,
        evidence: ApprovalEvidence,
    ) -> Result<(), CatalogError> {
        let json = serde_json::to_value(&evidence).map_err(|_| CatalogError::InvalidEvidence)?;
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO precision_speed_admissions
                (app_id, source, node_id, fingerprint, approval_revision, status, evidence, valid_until)
             VALUES ($1, $2, $3, $4, 1, 'approved', $5, $6)
             ON CONFLICT (app_id, source, node_id, fingerprint) DO UPDATE SET
                 approval_revision = precision_speed_admissions.approval_revision + 1,
                 status = 'approved', evidence = excluded.evidence, valid_until = excluded.valid_until,
                 last_observed_at = NULL, last_success_at = NULL, latency_ms = NULL,
                 consecutive_successes = 0, consecutive_failures = 0,
                 probe_window = 0, total_probes = 0, healthy = false
             WHERE (precision_speed_admissions.status, precision_speed_admissions.evidence)
                 IS DISTINCT FROM (excluded.status, excluded.evidence)",
            [app.as_uuid().into(), SOURCE.into(), node_id.into(), fingerprint.into(), json.into(), evidence.valid_until.into()],
        )).await?;
        Ok(())
    }

    pub(super) async fn suspend(
        db: &impl ConnectionTrait,
        app: AppId,
        node_id: &str,
        fingerprint: String,
        reason: Suspension,
    ) -> Result<bool, DbErr> {
        let status = match reason {
            Suspension::Disabled => "disabled",
            Suspension::Revoked => "revoked",
        };
        Ok(Entity::update_many()
            .set(ActiveModel {
                status: Set(status.to_owned()),
                ..Default::default()
            })
            .filter(Column::AppId.eq(app.as_uuid()))
            .filter(Column::Source.eq(SOURCE))
            .filter(Column::NodeId.eq(node_id))
            .filter(Column::Fingerprint.eq(fingerprint))
            .exec(db)
            .await?
            .rows_affected
            == 1)
    }

    pub(super) async fn for_observation(
        db: &impl ConnectionTrait,
        target: &ProbeTarget,
        observed_at: DateTimeWithTimeZone,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Self>, DbErr> {
        let row = Entity::find_by_id((
            target.app.as_uuid(),
            SOURCE.to_owned(),
            target.node_id.clone(),
            target.urls.fingerprint(),
        ))
        .filter(Column::ApprovalRevision.eq(target.approval_revision))
        .filter(Column::Status.eq(APPROVED))
        .filter(Column::ValidUntil.gt(now))
        .lock_exclusive()
        .one(db)
        .await?;
        Ok(row.filter(|row| {
            row.last_observed_at
                .is_none_or(|last| observed_at.timestamp_micros() > last.timestamp_micros())
        }))
    }
}

impl ActiveModel {
    pub(super) async fn observe(
        mut self,
        db: &impl ConnectionTrait,
        at: DateTimeWithTimeZone,
        result: ProbeResult,
    ) -> Result<(), DbErr> {
        let first_success_allowed =
            self.last_success_at.as_ref().is_none() && *self.consecutive_failures.as_ref() < 3;
        let was_fresh = self
            .last_success_at
            .as_ref()
            .is_some_and(|last| fresh(last, at));
        self.last_observed_at = Set(Some(at));
        // 固定窗口使历史成功不至于掩盖近期失败，也无需保留逐次日志。
        let successful = i32::from(matches!(result, ProbeResult::Success { .. }));
        let mask = (1 << PROBE_WINDOW_SIZE) - 1;
        self.probe_window = Set(((self.probe_window.as_ref() << 1) | successful) & mask);
        self.total_probes = Set((self.total_probes.as_ref() + 1).min(PROBE_WINDOW_SIZE));
        match result {
            ProbeResult::Success { latency_ms } => {
                let successes = if was_fresh {
                    (self.consecutive_successes.as_ref() + 1).min(2)
                } else {
                    1
                };
                self.healthy = Set((*self.healthy.as_ref() && was_fresh)
                    || first_success_allowed
                    || successes == 2);
                self.consecutive_successes = Set(successes);
                self.consecutive_failures = Set(0);
                self.last_success_at = Set(Some(at));
                self.latency_ms = Set(Some(latency_ms));
            }
            ProbeResult::Failure => {
                let failures = (self.consecutive_failures.as_ref() + 1).min(3);
                self.consecutive_failures = Set(failures);
                self.consecutive_successes = Set(0);
                self.healthy = Set(*self.healthy.as_ref() && was_fresh && failures < 3);
            }
        }
        self.update(db).await?;
        Ok(())
    }
}

fn fresh(success: DateTimeWithTimeZone, now: DateTimeWithTimeZone) -> bool {
    now.signed_duration_since(success)
        .to_std()
        .is_ok_and(|age| age <= std::time::Duration::from_secs(HEALTH_TTL_SECS))
}
