use std::collections::BTreeMap;

use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, IsolationLevel, TransactionTrait,
};
use serde::Serialize;

use super::{
    Authority, Batch, ConfirmedInput, CurrentFacts, DOMAINS, DomainColumns, Publication,
    StoreError, WriteClock, finish, read_current, require_fresh, signed, sql, stage,
    validated_input, with_current,
};
use crate::platform::applications::Binding;

use super::super::{Domains, Endpoint, Permit, active_deadline};

const IMPACT_LIMIT: u16 = 1000;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
enum Column {
    #[serde(rename = "requestdomain")]
    Request,
    #[serde(rename = "wsrequestdomain")]
    Socket,
}

impl Column {
    fn decode(value: &str) -> Result<Self, StoreError> {
        match value {
            "requestdomain" => Ok(Self::Request),
            "wsrequestdomain" => Ok(Self::Socket),
            _ => Err(StoreError::Inconsistent),
        }
    }
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct Key {
    column: Column,
    host: String,
    port: u16,
}

impl Key {
    fn request(endpoint: Endpoint) -> Self {
        Self {
            column: Column::Request,
            host: endpoint.host,
            port: endpoint.explicit_port.unwrap_or(0),
        }
    }

    fn socket(endpoint: Endpoint) -> Self {
        Self {
            column: Column::Socket,
            port: endpoint.effective_port(),
            host: endpoint.host,
        }
    }

    fn present(&self, domains: &Domains) -> bool {
        match self.column {
            Column::Request => domains
                .requests
                .contains(&(self.host.clone(), (self.port != 0).then_some(self.port))),
            Column::Socket => domains.sockets.contains(&self.host),
        }
    }
}

#[derive(Serialize)]
struct Coverage {
    #[serde(rename = "column_name")]
    column: Column,
    host: String,
    port: u16,
    present: bool,
    impact: u16,
}

fn coverage(
    binding: &Binding,
    facts: &CurrentFacts,
    permits: Vec<Permit>,
    now_ms: u64,
) -> Result<Vec<Coverage>, StoreError> {
    let domains = Domains::parse(&facts.domain_evidence).ok_or(StoreError::Inconsistent)?;
    let mut permits_by_node = BTreeMap::new();
    for permit in permits {
        if permits_by_node
            .insert(permit.node_id.clone(), permit)
            .is_some()
        {
            return Err(StoreError::InvalidInput);
        }
    }
    let mut counts = BTreeMap::<Key, u16>::new();
    for member in &facts.members {
        let Some(permit) = permits_by_node.remove(&member.id) else {
            continue;
        };
        let endpoints = member.endpoints();
        let (socket, request) = endpoints.validated().ok_or(StoreError::Inconsistent)?;
        if permit.app_id != binding.wechat_app_id()
            || permit.adapter_id != member.adapter_id
            || permit.revision.is_empty()
            || permit.endpoint_fingerprint != endpoints.fingerprint()
            || permit.socket_port != socket.effective_port()
            || active_deadline(now_ms, [permit.expires_at_ms]).is_none()
        {
            return Err(StoreError::InvalidInput);
        }
        for key in std::iter::once(Key::socket(socket)).chain(request.map(Key::request)) {
            let count = counts.entry(key).or_default();
            *count = (*count + 1).min(IMPACT_LIMIT);
        }
    }
    if !permits_by_node.is_empty() {
        return Err(StoreError::InvalidInput);
    }
    Ok(counts
        .into_iter()
        .map(|(key, impact)| Coverage {
            present: key.present(&domains),
            column: key.column,
            host: key.host,
            port: key.port,
            impact,
        })
        .collect())
}

pub(crate) struct ExpectedHeads {
    pub catalog: i64,
    pub domains: Option<i64>,
}

/// 组合层在同一事务读当前许可，不以微信已配齐为许可前提，否则无法观察缺失。
/// 无法确认许可范围应返回错误；已确认没有当前许可则返回空列表，不关闭历史事件。
/// 回调不得外呼或另起事务；许可的并发撤销须由组合层在该事务中协调。
/// 时钟须在每次调用时取可信毫秒，许可或事件写入可能在双头锁之后继续等待。
pub(crate) async fn publish_confirmed_domains(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
    expected: ExpectedHeads,
    batch: &Batch,
    columns: &DomainColumns,
    now: impl Fn() -> Result<u64, StoreError>,
    permits: impl AsyncFnOnce(&DatabaseTransaction, &CurrentFacts) -> Result<Vec<Permit>, StoreError>,
) -> Result<Publication, StoreError> {
    let (_, payload) = validated_input(authority, batch, ConfirmedInput::Domains(columns))?;
    let mut clock = WriteClock::new(now);
    let txn = db
        .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
        .await?;
    let outcome = stage_confirmed_domains(
        &txn, authority, expected, batch, payload, &mut clock, permits,
    )
    .await;
    finish(txn, outcome).await
}

async fn stage_confirmed_domains(
    txn: &DatabaseTransaction,
    authority: &Authority<'_>,
    expected: ExpectedHeads,
    batch: &Batch,
    payload: Option<serde_json::Value>,
    clock: &mut WriteClock<impl Fn() -> Result<u64, StoreError>>,
    permits: impl AsyncFnOnce(&DatabaseTransaction, &CurrentFacts) -> Result<Vec<Permit>, StoreError>,
) -> Result<Publication, StoreError> {
    if expected.catalog <= 0 || payload.is_none() {
        return Err(StoreError::InvalidInput);
    }
    let app = authority.binding.id().as_uuid();
    // 固定先锁目录再锁域名头；目录切版必须等到本次缺失事实和域名头一同提交。
    let catalog = txn.query_one_raw(sql(
        "SELECT generation FROM precision_speed_fact_heads WHERE app_id = $1 AND stream = 'catalog' FOR SHARE",
        [app.into()],
    )).await?;
    let generation = catalog
        .map(|row| row.try_get::<Option<i64>>("", "generation"))
        .transpose()?
        .flatten();
    if generation != Some(expected.catalog) {
        return Ok(Publication::Superseded);
    }
    let outcome = stage(
        txn,
        authority,
        DOMAINS,
        expected.domains,
        batch,
        payload,
        clock,
    )
    .await?;
    if outcome != Publication::Applied {
        return Ok(outcome);
    }
    let Some(facts) = read_current(txn, authority, clock.now()?).await? else {
        return Ok(Publication::Superseded);
    };
    let catalog_deadline = facts.catalog.batch.expires_at_ms;
    let domain_deadline = facts.domains.batch.expires_at_ms;
    let permits = permits(txn, &facts).await?;
    let now_ms = clock.now()?;
    require_fresh(now_ms, catalog_deadline)?;
    require_fresh(now_ms, domain_deadline)?;
    let permit_deadline = permits.iter().map(|permit| permit.expires_at_ms).min();
    let observations = coverage(authority.binding, &facts, permits, now_ms)?;
    if !observations.is_empty() {
        txn.execute_raw(sql(
            include_str!("domain_missing_reconcile.sql"),
            [
                app.into(),
                authority.binding.wechat_app_id().into(),
                authority.domain_source.into(),
                expected.catalog.into(),
                batch.generation.into(),
                signed(now_ms)?.into(),
                serde_json::to_value(observations)?.into(),
            ],
        ))
        .await?;
    }
    let final_now = clock.now()?;
    for deadline in [catalog_deadline, domain_deadline, permit_deadline] {
        require_fresh(final_now, deadline)?;
    }
    Ok(outcome)
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct MissingEvent {
    pub id: i64,
    pub column: &'static str,
    pub host: String,
    pub port: Option<u16>,
    pub impact: u16,
}

/// 历史未关闭不等于当前仍有可证实的影响；每页与当前事实头使用同一读视图。
/// 影响只代表本批确认的许可投影，不是实时许可或通知认领。空页也不能作为补齐证据。
pub(crate) async fn current_missing(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
    now_ms: u64,
    after_id: i64,
    limit: u16,
) -> Result<Option<Vec<MissingEvent>>, StoreError> {
    if after_id < 0 || !(1..=IMPACT_LIMIT).contains(&limit) {
        return Err(StoreError::InvalidInput);
    }
    with_current(db, authority, now_ms, async |txn, facts| {
        read_events(txn, authority, &facts, after_id, limit).await
    })
    .await
}

async fn read_events(
    txn: &DatabaseTransaction,
    authority: &Authority<'_>,
    facts: &CurrentFacts,
    after_id: i64,
    limit: u16,
) -> Result<Vec<MissingEvent>, StoreError> {
    txn.query_all_raw(sql(
        "SELECT id, column_name, host, port, impact FROM precision_speed_domain_missing
         WHERE app_id = $1 AND wechat_app_id = $2 AND authority = $3
           AND last_catalog_generation = $4 AND last_domain_generation = $5
           AND restored_domain_generation IS NULL AND id > $6 ORDER BY id LIMIT $7",
        [
            authority.binding.id().as_uuid().into(),
            authority.binding.wechat_app_id().into(),
            authority.domain_source.into(),
            facts.catalog.batch.generation.into(),
            facts.domains.batch.generation.into(),
            after_id.into(),
            i64::from(limit).into(),
        ],
    ))
    .await?
    .into_iter()
    .map(|row| {
        let port =
            u16::try_from(row.try_get::<i32>("", "port")?).map_err(|_| StoreError::Inconsistent)?;
        Ok(MissingEvent {
            id: row.try_get("", "id")?,
            column: match Column::decode(&row.try_get::<String>("", "column_name")?)? {
                Column::Request => "requestdomain",
                Column::Socket => "wsrequestdomain",
            },
            host: row.try_get("", "host")?,
            port: (port != 0).then_some(port),
            impact: u16::try_from(row.try_get::<i32>("", "impact")?)
                .map_err(|_| StoreError::Inconsistent)?,
        })
    })
    .collect()
}
