use std::collections::{HashMap, HashSet};

use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, Statement};

use super::{
    Budget, Capacity, Domains, EndpointFacts, Health, HealthEvidence, HealthTier, MAX_SAFE_INTEGER,
    MeasurementBinding, Node, Snapshot, Unavailable, VERSION, active_deadline,
    publication_facts::{Authority, CurrentFacts, StoreError, with_current},
    token,
};
use crate::miniapps::precision_speed::ip_region::RegionHint;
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
    region: Option<&RegionHint>,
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
        Ok(assemble(source, facts, view, region, now_ms))
    })
    .await
    .map(Option::flatten)
    .map_err(|_| Unavailable)
}

fn assemble(
    source: &TrustedSource,
    facts: CurrentFacts,
    mut view: CertifiedView,
    region: Option<&RegionHint>,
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
            // 退场标记只是保留连续失败轮数的账本，永远不会成为候选。
            if health.tier() == HealthTier::Dead {
                return None;
            }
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
                || health.completed_at_ms > now_ms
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
                lat: member.lat,
                lon: member.lon,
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
            region: region.cloned(),
            ranked_nodes,
        },
        hub_url: source.hub_url.clone(),
    })
}

/// 端点技术事实是采集/适配层确认的当前端点形状，只能在目录同一代内使用。
/// 指纹由当前目录成员即时计算；事实表里存的是入册时的同一指纹，读回时
/// 与当前成员不一致即说明目录已切版或记录被改写，该节点不再具备当前证据。
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EndpointFactRecord {
    pub node_id: String,
    pub endpoint_revision: String,
    pub adapter_id: String,
    pub endpoint_fingerprint: [u8; 32],
    pub socket_port: u16,
    pub payload_limits: Budget,
    pub expires_at_ms: u64,
}

/// 健康记录。`binding` 必须与投影时的当前绑定完全相等，旧代证据不得继承。
/// `failureStreak` 是连续未达 healthy 的轮数：降档证据靠它升级为退场，
/// 健康作业也靠它把上一轮的计数接着算下去。
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HealthRecord {
    pub binding: MeasurementBinding,
    pub completed_at_ms: u64,
    pub expires_at_ms: u64,
    pub current_round: String,
    #[serde(default)]
    pub failure_streak: u32,
    pub evidence: HealthEvidence,
}

impl HealthRecord {
    pub(crate) fn into_health(self) -> Health {
        Health {
            binding: self.binding,
            completed_at_ms: self.completed_at_ms,
            expires_at_ms: self.expires_at_ms,
            current_round: self.current_round,
            failure_streak: self.failure_streak,
            evidence: self.evidence,
        }
    }
}

impl From<&Health> for HealthRecord {
    fn from(health: &Health) -> Self {
        Self {
            binding: health.binding.clone(),
            completed_at_ms: health.completed_at_ms,
            expires_at_ms: health.expires_at_ms,
            current_round: health.current_round.clone(),
            failure_streak: health.failure_streak,
            evidence: health.evidence.clone(),
        }
    }
}

/// 计量记录只回答「当前绑定是否还有额度」，不保留授权或批准证据。
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeteringRecord {
    pub binding: MeasurementBinding,
    pub budget: Budget,
    pub state: Capacity,
    pub expires_at_ms: u64,
}

const EVIDENCE_FAILURE: &str = "精准测速发布证据不可用";

fn evidence_sql(text: &str, values: impl IntoIterator<Item = sea_orm::Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, values)
}

/// 读侧不做行级降级：读表失败或证据结构损坏都映射为 `Inconsistent`，
/// 由上层统一转成候选不可用，而不是退回空栏。
fn evidence_failure() -> StoreError {
    StoreError::Inconsistent
}

fn decode_evidence<T: serde::de::DeserializeOwned>(
    value: serde_json::Value,
) -> Result<T, StoreError> {
    serde_json::from_value(value).map_err(|_| evidence_failure())
}

/// 写入端点事实。同一节点重复写入以最后一次为准；目录切版后读侧按代次过滤。
pub(crate) async fn write_endpoint_fact(
    db: &DatabaseConnection,
    app: AppId,
    catalog_revision: &str,
    record: &EndpointFactRecord,
) -> Result<(), StoreError> {
    let payload = serde_json::to_value(record).map_err(StoreError::Encoding)?;
    db.execute_raw(evidence_sql(
        "INSERT INTO precision_speed_endpoint_facts
         (app_id, member_key, catalog_revision, evidence) VALUES ($1,$2,$3,$4)
         ON CONFLICT (app_id, member_key) DO UPDATE
         SET catalog_revision = excluded.catalog_revision, evidence = excluded.evidence",
        [
            app.as_uuid().into(),
            record.node_id.clone().into(),
            catalog_revision.to_owned().into(),
            payload.into(),
        ],
    ))
    .await
    .map_err(StoreError::Database)?;
    Ok(())
}

pub(crate) async fn write_health(
    db: &DatabaseConnection,
    app: AppId,
    record: &HealthRecord,
) -> Result<(), StoreError> {
    let payload = serde_json::to_value(record).map_err(StoreError::Encoding)?;
    db.execute_raw(evidence_sql(
        "INSERT INTO precision_speed_node_health (app_id, member_key, evidence)
         VALUES ($1,$2,$3)
         ON CONFLICT (app_id, member_key) DO UPDATE SET evidence = excluded.evidence",
        [
            app.as_uuid().into(),
            record.binding.node_id.clone().into(),
            payload.into(),
        ],
    ))
    .await
    .map_err(StoreError::Database)?;
    Ok(())
}

pub(crate) async fn write_metering(
    db: &DatabaseConnection,
    app: AppId,
    record: &MeteringRecord,
) -> Result<(), StoreError> {
    let payload = serde_json::to_value(record).map_err(StoreError::Encoding)?;
    db.execute_raw(evidence_sql(
        "INSERT INTO precision_speed_node_metering (app_id, member_key, evidence)
         VALUES ($1,$2,$3)
         ON CONFLICT (app_id, member_key) DO UPDATE SET evidence = excluded.evidence",
        [
            app.as_uuid().into(),
            record.binding.node_id.clone().into(),
            payload.into(),
        ],
    ))
    .await
    .map_err(StoreError::Database)?;
    Ok(())
}

/// 删除节点当前代的健康与计量证据。
///
/// 测量失败时调用：只有证据属于同一端点代次才删除，切版后到达的迟到失败
/// 不会清掉新代次刚写入的证据。删不存在的行同样成功，重跑无副作用。
pub(crate) async fn clear_node_evidence(
    db: &DatabaseConnection,
    app: AppId,
    node_id: &str,
    endpoint_revision: &str,
) -> Result<(), StoreError> {
    for table in [
        "precision_speed_node_health",
        "precision_speed_node_metering",
    ] {
        db.execute_raw(evidence_sql(
            &format!(
                "DELETE FROM {table}
                 WHERE app_id = $1 AND member_key = $2
                   AND evidence->'binding'->>'endpoint_revision' = $3"
            ),
            [
                app.as_uuid().into(),
                node_id.to_owned().into(),
                endpoint_revision.to_owned().into(),
            ],
        ))
        .await
        .map_err(StoreError::Database)?;
    }
    Ok(())
}

/// 生产证据读口：在 `current` 打开的同一只读事务里读端点事实、健康与计量。
///
/// 目录成员在同事务内重读，为每个节点重算端点指纹。事实表里的指纹与当前
/// 目录不一致时，该节点视为没有当前证据，而不是沿用旧测量结果。
pub(crate) struct DatabaseEvidence;

#[async_trait::async_trait]
impl EvidenceReader for DatabaseEvidence {
    async fn read(
        &self,
        txn: &DatabaseTransaction,
        scope: &ViewScope,
        now_ms: u64,
    ) -> Result<Option<CertifiedView>, StoreError> {
        let app = scope.app.as_uuid();
        let Some(head) = txn
            .query_one_raw(evidence_sql(
                "SELECT payload FROM precision_speed_fact_heads
                 WHERE app_id = $1 AND stream = 'catalog'",
                [app.into()],
            ))
            .await
            .map_err(StoreError::Database)?
        else {
            return Ok(None);
        };
        let members: Vec<super::publication_facts::Member> = decode_evidence(
            head.try_get::<Option<serde_json::Value>>("", "payload")
                .map_err(StoreError::Database)?
                .ok_or_else(evidence_failure)?,
        )?;
        let fingerprints = members
            .into_iter()
            .map(|member| {
                let fingerprint = member.endpoints().fingerprint();
                (member.id, fingerprint)
            })
            .collect::<HashMap<_, _>>();
        let facts = txn
            .query_all_raw(evidence_sql(
                "SELECT member_key, evidence FROM precision_speed_endpoint_facts
                 WHERE app_id = $1 AND catalog_revision = $2",
                [app.into(), scope.catalog_revision.clone().into()],
            ))
            .await
            .map_err(StoreError::Database)?;
        if facts.is_empty() {
            return Ok(None);
        }
        let health = read_records::<HealthRecord>(
            txn,
            "SELECT member_key, evidence FROM precision_speed_node_health WHERE app_id = $1",
            app,
        )
        .await?;
        let metering = read_records::<MeteringRecord>(
            txn,
            "SELECT member_key, evidence FROM precision_speed_node_metering WHERE app_id = $1",
            app,
        )
        .await?;
        let mut nodes = HashMap::new();
        for row in facts {
            let key: String = row
                .try_get("", "member_key")
                .map_err(StoreError::Database)?;
            let fact: EndpointFactRecord =
                decode_evidence(row.try_get("", "evidence").map_err(StoreError::Database)?)?;
            let Some(expected) = fingerprints.get(&fact.node_id) else {
                continue;
            };
            if fact.node_id != key
                || fact.endpoint_fingerprint != *expected
                || fact.expires_at_ms <= now_ms
            {
                continue;
            }
            let (Some(health), Some(metering)) = (health.get(&key), metering.get(&key)) else {
                continue;
            };
            if health.binding.app_id != scope.wechat_app
                || metering.binding.app_id != scope.wechat_app
                || health.expires_at_ms <= now_ms
                || metering.expires_at_ms <= now_ms
            {
                continue;
            }
            nodes.insert(
                key,
                Eligibility::Certified(Box::new(CertifiedNode {
                    endpoint_facts: AppEvidence {
                        app: scope.app,
                        record: EndpointFacts {
                            app_id: scope.wechat_app.clone(),
                            node_id: fact.node_id,
                            endpoint_revision: fact.endpoint_revision,
                            adapter_id: fact.adapter_id,
                            endpoint_fingerprint: fact.endpoint_fingerprint,
                            socket_port: fact.socket_port,
                            expires_at_ms: fact.expires_at_ms,
                            payload_limits: fact.payload_limits,
                        },
                    },
                    health: AppEvidence {
                        app: scope.app,
                        record: health.clone().into_health(),
                    },
                    capacity: AppEvidence {
                        app: scope.app,
                        record: MeteringEvidence {
                            binding: metering.binding.clone(),
                            budget: metering.budget,
                            state: metering.state,
                            expires_at_ms: metering.expires_at_ms,
                        },
                    },
                })),
            );
        }
        if nodes.is_empty() {
            return Ok(None);
        }
        Ok(Some(CertifiedView {
            scope: ViewScope {
                app: scope.app,
                wechat_app: scope.wechat_app.clone(),
                catalog_revision: scope.catalog_revision.clone(),
                domain_revision: scope.domain_revision.clone(),
            },
            // 目录修订是不透明发布代；证据必须与它同代，切版后旧记录立即失效。
            version: scope.catalog_revision.clone(),
            // 证据截止由 `assemble` 按健康、计量与目录取最早，这里不提前收窄。
            expires_at_ms: MAX_SAFE_INTEGER,
            nodes,
        }))
    }
}

async fn read_records<T: serde::de::DeserializeOwned>(
    txn: &DatabaseTransaction,
    query: &str,
    app: sea_orm::prelude::Uuid,
) -> Result<HashMap<String, T>, StoreError> {
    txn.query_all_raw(evidence_sql(query, [app.into()]))
        .await
        .map_err(StoreError::Database)?
        .into_iter()
        .map(|row| {
            let key: String = row
                .try_get("", "member_key")
                .map_err(StoreError::Database)?;
            let record: T =
                decode_evidence(row.try_get("", "evidence").map_err(StoreError::Database)?)?;
            Ok((key, record))
        })
        .collect()
}
