use std::collections::{HashMap, HashSet};

use sea_orm::{DatabaseConnection, DatabaseTransaction};

use super::{
    Budget, Capacity, Domains, EndpointFacts, Health, MeasurementBinding, Node, Snapshot,
    Unavailable, VERSION, active_deadline,
    publication_facts::{Authority, CurrentFacts, StoreError, with_current},
    token,
};
use crate::platform::applications::{AppId, Binding};

pub(crate) struct CurrentPublication {
    pub(crate) snapshot: Snapshot,
    pub(crate) hub_url: String,
}

pub(crate) struct TrustedSource {
    pub(crate) catalog: String,
    pub(crate) domains: String,
    pub(crate) hub_url: String,
}

#[derive(PartialEq, Eq)]
pub(crate) struct ViewScope {
    pub(crate) app: AppId,
    pub(crate) wechat_app: String,
    pub(crate) catalog_revision: String,
    pub(crate) domain_revision: String,
}

pub(crate) struct CertifiedView {
    pub(crate) scope: ViewScope,
    pub(crate) version: String,
    pub(crate) expires_at_ms: u64,
    pub(crate) nodes: HashMap<String, Eligibility>,
}

/// 节点是否有当前可发布的证据。端点撤销、健康失效或计量不可用都落入 `Unknown`：
/// 投影不为这些原因保留单独分支，也不会因旧证据重新纳入。
pub(crate) enum Eligibility {
    Unknown,
    Certified(Box<CertifiedNode>),
}

pub(crate) struct CertifiedNode {
    pub(crate) endpoint_facts: AppEvidence<EndpointFacts>,
    pub(crate) health: AppEvidence<Health>,
    pub(crate) capacity: AppEvidence<MeteringEvidence>,
}

pub(crate) struct AppEvidence<T> {
    pub(crate) app: AppId,
    pub(crate) record: T,
}

pub(crate) struct MeteringEvidence {
    pub(crate) binding: MeasurementBinding,
    pub(crate) budget: Budget,
    pub(crate) state: Capacity,
    pub(crate) expires_at_ms: u64,
}

#[async_trait::async_trait]
pub(crate) trait EvidenceReader: Send + Sync {
    // 端点撤销与额度必须从入参视图读取；既往读数、占位成功和缓存不能替代当前权威记录。
    async fn read(
        &self,
        txn: &DatabaseTransaction,
        scope: &ViewScope,
        now_ms: u64,
    ) -> Result<Option<CertifiedView>, StoreError>;
}

pub(crate) async fn current(
    db: &DatabaseConnection,
    source: &TrustedSource,
    evidence: &dyn EvidenceReader,
    app: &Binding,
    now_ms: u64,
) -> Result<Option<CurrentPublication>, Unavailable> {
    let authority = Authority {
        binding: app,
        catalog_source: &source.catalog,
        domain_source: &source.domains,
    };
    with_current(db, &authority, now_ms, async |txn, facts| {
        let scope = ViewScope {
            app: app.id(),
            wechat_app: app.wechat_app_id().to_owned(),
            catalog_revision: facts.catalog.revision(),
            domain_revision: facts.domains.revision(),
        };
        if facts.members.is_empty() {
            return Ok(None);
        }
        let domains = Domains::parse(&facts.domain_evidence).ok_or(StoreError::Inconsistent)?;
        let hub =
            super::Endpoint::parse(&source.hub_url, "https").ok_or(StoreError::Inconsistent)?;
        if !domains.allows_request(&hub) {
            return Ok(None);
        }
        let mut ids = HashSet::new();
        if facts.members.iter().any(|member| !ids.insert(&member.id)) {
            return Err(StoreError::Inconsistent);
        }
        let Some(view) = evidence.read(txn, &scope, now_ms).await? else {
            return Ok(None);
        };
        if view.scope != scope {
            return Err(StoreError::Inconsistent);
        }
        Ok(assemble(source, facts, view, now_ms))
    })
    .await
    .map(Option::flatten)
    .map_err(|_| Unavailable)
}

fn assemble(
    source: &TrustedSource,
    facts: CurrentFacts,
    mut view: CertifiedView,
    now_ms: u64,
) -> Option<CurrentPublication> {
    let catalog_deadline = facts.catalog.batch.expires_at_ms?;
    active_deadline(now_ms, [catalog_deadline, view.expires_at_ms])?;
    if !token(&view.version) {
        return None;
    }
    let ranked_nodes = facts
        .members
        .into_iter()
        .filter_map(|member| {
            let Eligibility::Certified(record) = view.nodes.remove(&member.id)? else {
                return None;
            };
            let CertifiedNode {
                endpoint_facts,
                health,
                capacity,
            } = *record;
            if [endpoint_facts.app, health.app, capacity.app]
                .into_iter()
                .any(|app| app != view.scope.app)
            {
                return None;
            }
            let endpoint_facts = endpoint_facts.record;
            let mut health = health.record;
            let capacity = capacity.record;
            let endpoints = member.endpoints();
            let measurement = MeasurementBinding {
                app_id: view.scope.wechat_app.clone(),
                node_id: member.id.clone(),
                snapshot_version: view.version.clone(),
                catalog_revision: view.scope.catalog_revision.clone(),
                endpoint_revision: endpoint_facts.endpoint_revision.clone(),
                domain_revision: view.scope.domain_revision.clone(),
                endpoint_fingerprint: endpoints.fingerprint(),
                adapter_id: member.adapter_id.clone(),
            };
            if capacity.binding != measurement
                || capacity.budget != endpoint_facts.payload_limits
                || capacity.state != Capacity::Available
                || health.completion.completed_at_ms > now_ms
            {
                return None;
            }
            // 计量只是可用性证据，不保留额度；投影截止不得晚于该份证据。
            health.expires_at_ms =
                active_deadline(now_ms, [health.expires_at_ms, capacity.expires_at_ms])?;
            Some(Node {
                id: member.id,
                label: member.label,
                operator: member.operator,
                province: member.province,
                city: member.city,
                adapter_id: member.adapter_id,
                endpoints,
                endpoint_facts: Some(endpoint_facts),
                capacity: capacity.state,
                health: Some(health),
            })
        })
        .collect::<Vec<_>>();
    if ranked_nodes.is_empty() {
        return None;
    }
    Some(CurrentPublication {
        snapshot: Snapshot {
            version: VERSION,
            snapshot_version: view.version,
            app_id: view.scope.wechat_app,
            catalog_revision: view.scope.catalog_revision,
            catalog_expires_at_ms: catalog_deadline,
            publication_expires_at_ms: view.expires_at_ms,
            domains: Some(facts.domain_evidence),
            ranked_nodes,
        },
        hub_url: source.hub_url.clone(),
    })
}
