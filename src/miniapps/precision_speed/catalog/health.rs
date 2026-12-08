//! 精准测速节点健康测量：延迟、下载与上传的受控真实测量。
//!
//! 只对当前目录中具备「当前代端点事实」的成员发起测量，每轮最多 `max_nodes` 个。
//! 名额按「最久未尝试优先」轮换：尝试账本记下每次测量或失败的时间，下一轮让位给
//! 更久没有尝试过的节点，因此同一批已知失败节点不会反复霸占全部名额。单方向时长
//! 和总字节取自端点事实的额度，并用产品上限收窄；测量端不会超发。
//!
//! 测量结论分三档，而不再是「任一阶段失败即删证据」的二元判定：
//!
//! - `healthy`：延迟、下行、上行三段全部通过，写双向完成证据与计量。
//! - `degraded`：TLS 能通但业务段没通过（WS 升级/回显、下行、上行）。保留证据、
//!   降权下发，因为「Hub 这一个出口测不到」不等于「用户也用不了」；实测里
//!   `active=2` 的省网白名单节点就属于这一类，ICMP 通而 51090 拒连。
//! - `dead`：DNS/TCP/TLS 都不通、本地自检不过，或连续 `MAX_FAILED_ROUNDS` 轮仍
//!   只到降档。删掉健康与计量证据，只留一条 `dead` 标记：它永不进候选，但保住
//!   连续失败轮数，否则下一轮删除证据又把计数清零，节点会无限反弹回候选。
//!
//! 失败关闭仍然成立：任一节点失败只影响它自己，不留任何能继续放行的旧证据。
//! 失败原因按阶段分开记录：延迟段的 `latency-tls`/`latency-upgrade`/
//! `latency-accept`/`latency-echo` 让日志能区分节点停摆与本机链路慢，也是排查时
//! 唯一需要看的字段；同一段里只有 `latency-tls` 算硬失败（连 TLS 都没建立）。
//!
//! 节点之间互不依赖（各自测量、各自写自己的行），因此一条计划内的节点并行测量，
//! 并发上限 `PROBE_CONCURRENCY`：单节点最长可耗三个超时，`max_nodes` 提到 16 后
//! 串行一轮会超过 30 分钟的排程周期。
//!
//! 外部请求只在任务显式运行时发生：没有当前目录、没有域名栏或没有端点事实时，
//! 调用方在建立网络客户端之前就返回。

use std::{collections::HashMap, net::SocketAddr, sync::Arc, time::Duration};

use futures_util::stream::{self, StreamExt as _};
use loco_rs::{Error, Result, config::Config};
use reqwest::{Certificate, StatusCode, Url, header};
use rustls::{RootCertStore, pki_types::ServerName};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, Statement};
use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpStream,
    time::{Instant, timeout},
};
use tokio_rustls::TlsConnector;

use super::{
    CATALOG_SOURCE, DOMAIN_SOURCE,
    publication_gate::{
        Budget, Capacity, Completion, ConsumedPayload, DownloadEnd, Health, HealthEvidence,
        HealthTier, MAX_SAFE_INTEGER, MeasurementBinding, UploadReceipt,
        publication_facts::{
            Authority, Member, StoreError, Stream, StreamState, stream_snapshot, with_current,
        },
        publication_snapshot::{
            EndpointFactRecord, HealthRecord, MeteringRecord, clear_node_evidence, write_health,
            write_metering,
        },
    },
};
use crate::{
    platform::applications::{AppId, Binding},
    telemetry::LogDomain,
};

const MAX_HEAD_BYTES: usize = 8 * 1024;
const MAX_WS_FRAME_BYTES: u64 = 4 * 1024;
const MAX_RECEIPT_BYTES: usize = 128;
const WEBSOCKET_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// 健康作业的排程周期，必须与 `config/scheduler.yaml` 里
/// `precision_speed_health_measure` 的 cron 触发间隔一致。
///
/// 有单测直接读该文件核对：排程改了而这里没改时测试失败，杜绝两处口径漂移。
pub(crate) const HEALTH_PERIOD_MS: u64 = 30 * 60 * 1000;

/// 续期余量：证据在下一轮写入前必须仍然有效所需的最小富余。
///
/// 推导：一轮四段作业实测约 40 秒，单段最慢的是健康测量（十几到十六个节点、
/// 4 路并发、单节点最多三个 4 秒超时）。余量要盖住「一轮四段最坏耗时 + 调度抖动」，
/// 并让一次漏跑仍然落在有效期内；取一个周期的三分之一，即 10 分钟。
///
/// 因此不变量是 `ttl_ms > 覆盖轮数 × HEALTH_PERIOD_MS + RENEWAL_MARGIN_MS`；
/// 名额必须盖住目录（见 `plan()` 的 `overflow`），稳态覆盖轮数为 1。
const RENEWAL_MARGIN_MS: u64 = 10 * 60 * 1000;

/// 健康作业参数。默认值面向很低频的目录维护，可由部署在
/// `settings.products.precision_speed.health` 覆盖。
///
/// `ttl_ms` 必须大于一个调度周期加续期余量（见 `RENEWAL_MARGIN_MS`），
/// 在 `validated()` 里校验：少于等于该下限时拒跑并说明原因，不静默沿用。
/// 当前目录只有十几个 HTTPS 池节点，`max_nodes: 16` 让一轮就测完全部，
/// 覆盖周期等于 30 分钟的排程周期，因此 `ttl_ms` 取 60 分钟：上一轮证据到
/// 下一轮写新证据时仍然有效，任意时刻都有全部节点的可用证据。
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    timeout_ms: u64,
    max_nodes: usize,
    ttl_ms: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timeout_ms: 4_000,
            // 配置上界 16：目录可测节点数不超过它时，一轮就能覆盖全部。
            max_nodes: 16,
            ttl_ms: 2 * 30 * 60 * 1000,
        }
    }
}

impl Settings {
    /// 与采集作业共用产品命名空间解析，避免任一作业把另一作业的键判为未知字段。
    ///
    /// 只校验健康自己的子块：采集与桥接不依赖健康证据，不能让这里的配置错误
    /// 把它们一起停摆（`evidence_chain` 会因此连采集都跑不了）。
    pub(crate) fn parse(config: &Config) -> Result<Self> {
        super::settings(config)?.health.validated()
    }

    pub(crate) fn validated(self) -> Result<Self> {
        if !(1_000..=15_000).contains(&self.timeout_ms)
            || !(1..=16).contains(&self.max_nodes)
            || !(60_000..=7_200_000).contains(&self.ttl_ms)
        {
            return Err(Error::string("精准测速健康作业配置超出允许范围"));
        }
        // 名额必须盖住整份目录，稳态覆盖轮数为 1；因此下限是「一个周期 + 余量」。
        // 这里拒跑而不是静默沿用：有效期不大于该下限时，上一轮证据会在下一轮写入前
        // 过期，候选在每个周期都空窗一段，而日志上看不出原因。
        let floor = HEALTH_PERIOD_MS + RENEWAL_MARGIN_MS;
        if self.ttl_ms <= floor {
            return Err(Error::string(&format!(
                "精准测速健康证据有效期 ttl_ms={} 不大于一个作业周期加续期余量：周期 {HEALTH_PERIOD_MS} + 余量 {RENEWAL_MARGIN_MS} = {floor} 毫秒；请把 ttl_ms 提高到 {floor} 以上",
                self.ttl_ms
            )));
        }
        Ok(self)
    }

    fn connect_timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }

    /// 每轮名额。任务层用它把「名额不够」报成拒跑而不是静默跳过。
    pub(crate) fn max_nodes(&self) -> usize {
        self.max_nodes
    }

    pub(crate) fn timeout(&self) -> Duration {
        self.connect_timeout()
    }
}

/// 单个节点的测量目标。socket 与 upload 同主机同端口，这是目录准入时就已校验的形状。
///
/// `download_url` 是节点自己的 `/download`，健康作业用它证明节点下行可用。
/// 它不一定等于客户端本轮的下行地址：下行方式由部署配置决定（直链或节点），
/// 直链模式下客户端量的是配置的地址而不是节点。不要因为这里的下行通过就推断
/// 客户端能跑通下行。
pub(crate) struct Target {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) ws_path: String,
    pub(crate) download_url: Url,
    pub(crate) upload_url: Url,
}

/// 一轮内单个节点的测量计划。`budget` 就是端点事实里的测速预算，
/// 既用于测量，也原样写进计量记录供读侧对上（读侧不再裁剪）。
pub(crate) struct NodePlan {
    pub(crate) binding: MeasurementBinding,
    pub(crate) budget: Budget,
    pub(crate) expires_at_ms: u64,
    /// 上一轮证据里的连续失败轮数；本轮据它决定降档是否到顶。
    pub(crate) failure_streak: u32,
    pub(crate) target: Target,
}

pub(crate) struct Plan {
    pub(crate) app: AppId,
    pub(crate) nodes: Vec<NodePlan>,
    /// 成员本身没有当前代端点事实（或端点形状不可用），本轮无法测量。
    pub(crate) skipped: usize,
    /// 因 `max_nodes` 不足而被挡在本轮之外的节点，按节点 ID 列出。
    ///
    /// 它与 `skipped` 是两个不同的缺口：`skipped` 是「没有当前代端点事实」，
    /// 属上游尚未就绪；`overflow` 是「名额不够」，属配置错误，任务见非空即拒跑。
    pub(crate) excluded: Vec<String>,
}

pub(crate) struct RoundEvidence {
    pub latency_ms: u64,
    pub download: DownloadEnd,
    pub upload: UploadReceipt,
    pub consumed: ConsumedPayload,
}

pub(crate) enum Attempt {
    Measured(RoundEvidence),
    Failed(&'static str),
}

/// 测量失败的稳定原因串，原样写进 `precision_speed_health_failed` 的 `reason` 字段。
type Failure = &'static str;

#[async_trait::async_trait]
pub(crate) trait Prober: Send + Sync {
    async fn measure(&self, target: &Target, budget: Budget, round: &str) -> Attempt;
}

pub(crate) struct Counts {
    pub measured: usize,
    pub failed: usize,
    pub skipped: usize,
}

/// 只读计划：在同一一致性视图里读目录、域名、端点事实与尝试账本，不在回调内发起外呼。
///
/// 名额按「最久未尝试优先」分配：从未尝试的节点排在最前，其后按上次尝试时间
/// 升序，同一时刻按节点 ID 稳定排序。失败节点刚被尝试过，下一轮自动让位给
/// 其它节点；但它仍保留在候选集里，轮完一圈后会再次获得名额，不会因一次失败
/// 被永久排除。`max_nodes` 仍是每轮上限，超出部分计入 `skipped`。
///
/// 返回空计划即没有可测节点；调用方据此决定是否还需要建立网络客户端。
pub(crate) async fn plan(
    db: &DatabaseConnection,
    app: &Binding,
    settings: &Settings,
    now_ms: u64,
) -> std::result::Result<Plan, StoreError> {
    let authority = Authority {
        binding: app,
        catalog_source: CATALOG_SOURCE,
        domain_source: DOMAIN_SOURCE,
    };
    let planned = with_current(
        db,
        &authority,
        now_ms,
        async |txn, facts| -> std::result::Result<Plan, StoreError> {
            let catalog_revision = facts.catalog.revision();
            let domain_revision = facts.domains.revision();
            let catalog_deadline = facts
                .catalog
                .batch
                .expires_at_ms
                .ok_or(StoreError::Inconsistent("catalog_deadline_missing"))?;
            let domain_deadline = facts
                .domains
                .batch
                .expires_at_ms
                .ok_or(StoreError::Inconsistent("domain_deadline_missing"))?;
            let facts_by_node = endpoint_facts(txn, app.id().as_uuid(), &catalog_revision).await?;
            let attempts = health_attempts(txn, app.id().as_uuid()).await?;
            let streaks = health_streaks(txn, app.id().as_uuid()).await?;
            let mut members = facts.members;
            members.sort_by(|left, right| left.id.cmp(&right.id));
            let mut nodes = Vec::new();
            let mut skipped = 0;
            for member in &members {
                match node_plan(
                    member,
                    &facts_by_node,
                    &streaks,
                    &Draft {
                        wechat_app: app.wechat_app_id(),
                        catalog_revision: &catalog_revision,
                        domain_revision: &domain_revision,
                        now_ms,
                        ttl_ms: settings.ttl_ms,
                        catalog_deadline,
                        domain_deadline,
                    },
                ) {
                    Some(node) => nodes.push(node),
                    None => skipped += 1,
                }
            }
            // 没有端点事实的成员不可测，不参与名额分配；只在可测节点之间轮换。
            nodes.sort_by(|left, right| {
                let left_seen = attempts.get(&left.binding.node_id);
                let right_seen = attempts.get(&right.binding.node_id);
                left_seen
                    .copied()
                    .cmp(&right_seen.copied())
                    .then_with(|| left.binding.node_id.cmp(&right.binding.node_id))
            });
            // 名额之外的节点单独报告：它们是配置不够，不是上游没就绪。
            let excluded = nodes
                .iter()
                .skip(settings.max_nodes)
                .map(|node| node.binding.node_id.clone())
                .collect::<Vec<_>>();
            nodes.truncate(settings.max_nodes);
            Ok(Plan {
                app: app.id(),
                nodes,
                skipped,
                excluded,
            })
        },
    )
    .await?;
    Ok(planned.unwrap_or(Plan {
        app: app.id(),
        nodes: Vec::new(),
        skipped: 0,
        excluded: Vec::new(),
    }))
}

struct Draft<'a> {
    wechat_app: &'a str,
    catalog_revision: &'a str,
    domain_revision: &'a str,
    now_ms: u64,
    ttl_ms: u64,
    catalog_deadline: u64,
    domain_deadline: u64,
}

fn node_plan(
    member: &Member,
    facts: &HashMap<String, EndpointFactRecord>,
    streaks: &HashMap<String, u32>,
    draft: &Draft<'_>,
) -> Option<NodePlan> {
    let endpoints = member.endpoints();
    let (socket, _) = endpoints.validated()?;
    let fingerprint = endpoints.fingerprint();
    let fact = facts.get(&member.id)?;
    // 端点事实必须属于同一目录代、同一指纹且未过期，否则不能用它的额度去测量。
    if fact.node_id != member.id
        || fact.endpoint_fingerprint != fingerprint
        || fact.expires_at_ms <= draft.now_ms
        || fact.adapter_id.is_empty()
    {
        return None;
    }
    let budget = fact.payload_limits;
    let deadline = draft
        .now_ms
        .checked_add(draft.ttl_ms)?
        .min(draft.catalog_deadline)
        .min(draft.domain_deadline)
        .min(fact.expires_at_ms);
    if deadline <= draft.now_ms || deadline > MAX_SAFE_INTEGER {
        return None;
    }
    let socket_url = Url::parse(&member.socket_url).ok()?;
    let port = socket.effective_port();
    Some(NodePlan {
        binding: MeasurementBinding {
            app_id: draft.wechat_app.to_owned(),
            node_id: member.id.clone(),
            snapshot_version: draft.catalog_revision.to_owned(),
            catalog_revision: draft.catalog_revision.to_owned(),
            endpoint_revision: fact.endpoint_revision.clone(),
            domain_revision: draft.domain_revision.to_owned(),
            endpoint_fingerprint: fingerprint,
            adapter_id: fact.adapter_id.clone(),
        },
        budget,
        expires_at_ms: deadline,
        failure_streak: streaks.get(&member.id).copied().unwrap_or(0),
        target: Target {
            host: socket.host,
            port,
            ws_path: socket_url.path().to_owned(),
            download_url: Url::parse(&member.download_url).ok()?,
            upload_url: Url::parse(&member.upload_url).ok()?,
        },
    })
}

pub(crate) async fn endpoint_facts(
    txn: &DatabaseTransaction,
    app: sea_orm::prelude::Uuid,
    catalog_revision: &str,
) -> std::result::Result<HashMap<String, EndpointFactRecord>, StoreError> {
    txn.query_all_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT member_key, evidence FROM precision_speed_endpoint_facts
         WHERE app_id = $1 AND catalog_revision = $2",
        [app.into(), catalog_revision.to_owned().into()],
    ))
    .await
    .map_err(StoreError::Database)?
    .into_iter()
    .try_fold(
        HashMap::new(),
        |mut facts, row| -> std::result::Result<_, StoreError> {
            let key: String = row
                .try_get("", "member_key")
                .map_err(StoreError::Database)?;
            let evidence: serde_json::Value =
                row.try_get("", "evidence").map_err(StoreError::Database)?;
            // 单行解码失败只淘汰该节点并留痕：这一行在计划阶段等价于「没有当前代
            // 端点事实」，而整表 Err 会让一轮健康测量直接中止、本轮不写任何新证据。
            // 列读取失败仍上抛，那是表级故障。
            match serde_json::from_value::<EndpointFactRecord>(evidence) {
                Ok(record) => {
                    facts.insert(key, record);
                }
                Err(error) => crate::log_warn!(
                    LogDomain::MINIAPP_PRECISION_SPEED,
                    table = "precision_speed_endpoint_facts",
                    member_key = %key,
                    reason = super::publication_gate::publication_snapshot::decode_failure(&error),
                    "precision_speed_evidence_row_unreadable"
                ),
            }
            Ok(facts)
        },
    )
}

/// 证据台账的只读汇总：回答「缺哪一步」，不判定能不能下发。
///
/// 准入仍由读侧在同一读视图里按端点事实、健康、计量与适配器白名单决定；这里只
/// 数台账里有多少当前代、未过期的证据，供作业层兜底检查与候选 503 诊断复用。
/// 它不另立一套判据：`missing()` 只回答「哪一类先缺」，不回答「这条节点能否下发」。
pub(crate) struct EvidenceState {
    pub(crate) catalog: StreamState,
    pub(crate) domains: StreamState,
    /// 当前目录成员数。
    pub(crate) members: usize,
    /// 当前目录代已登记、未过期的端点事实数。
    pub(crate) endpoint_facts: usize,
    /// 归属当前目录代与双栏代、未过期、不是退场标记的健康证据数。
    pub(crate) health: usize,
    /// 与健康同归属、未过期且额度可用的计量证据数。
    pub(crate) metering: usize,
    /// 台账里最早到期的时间（含目录与双栏批次）。
    pub(crate) earliest_deadline_ms: Option<u64>,
}

/// 证据链上「缺哪一环」的闭集。
///
/// 这些字面量同时是作业跳过日志的 `reason` 与证据链兜底检查记的 `reason`：
/// 告警规则按它们聚合，所以只在这里定义，调用点不写字符串。
pub(crate) mod missing {
    pub(crate) const CATALOG: &str = "catalog";
    pub(crate) const DOMAINS: &str = "domains";
    pub(crate) const ENDPOINT_FACTS: &str = "endpoint_facts";
    pub(crate) const HEALTH: &str = "health";
    pub(crate) const METERING: &str = "metering";

    /// 属于本作业自己要写的那两类证据：上游已就绪，缺它们不算前置未满足。
    pub(crate) const OWN: [&str; 2] = [HEALTH, METERING];
}

impl EvidenceState {
    /// 缺失的第一处证据；证据都在时返回 `None`。
    ///
    /// 顺序就是证据链顺序：目录 → 双栏 → 端点事实 → 健康 → 计量。先报最上游的缺口：
    /// 上游没就绪时下游必然也缺，先修下游没意义。
    pub(crate) fn missing(&self) -> Option<&'static str> {
        if self.catalog != StreamState::Fresh {
            return Some(missing::CATALOG);
        }
        if self.domains != StreamState::Fresh {
            return Some(missing::DOMAINS);
        }
        if self.endpoint_facts == 0 {
            return Some(missing::ENDPOINT_FACTS);
        }
        if self.health == 0 {
            return Some(missing::HEALTH);
        }
        if self.metering == 0 {
            return Some(missing::METERING);
        }
        None
    }

    /// 健康测量作业的前置缺口：上游（目录、双栏、端点事实）缺的第一环。
    ///
    /// 只缺健康或计量说明前置都已就绪——那正是本作业要写的东西，所以返回 `None`。
    /// 判据取自 [`Self::missing`]，不另立一套：否则跳过条件会与读侧准入判据漂移。
    pub(crate) fn measurement_gap(&self) -> Option<&'static str> {
        self.missing().filter(|gap| !missing::OWN.contains(gap))
    }
}

/// 只读汇总一个应用的证据台账。不建外部客户端、不发请求、不写库。
pub(crate) async fn evidence_state(
    db: &DatabaseConnection,
    app: &Binding,
    now_ms: u64,
) -> std::result::Result<EvidenceState, StoreError> {
    let authority = Authority {
        binding: app,
        catalog_source: CATALOG_SOURCE,
        domain_source: DOMAIN_SOURCE,
    };
    // 两条流各自单独读：合并读（`with_current`）在任一缺失时返回空，分不出缺哪一条。
    let catalog = stream_snapshot(db, &authority, Stream::Catalog, now_ms).await?;
    let domains = stream_snapshot(db, &authority, Stream::Domains, now_ms).await?;
    let earliest = |left: Option<u64>, right: Option<u64>| match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (left, right) => left.or(right),
    };
    let mut state = EvidenceState {
        catalog: catalog.state,
        domains: domains.state,
        members: 0,
        endpoint_facts: 0,
        health: 0,
        metering: 0,
        earliest_deadline_ms: earliest(catalog.deadline_ms, domains.deadline_ms),
    };
    if state.catalog != StreamState::Fresh || state.domains != StreamState::Fresh {
        return Ok(state);
    }
    let app_id = app.id().as_uuid();
    let counted = with_current(
        db,
        &authority,
        now_ms,
        async |txn, facts| -> std::result::Result<EvidenceState, StoreError> {
            let revision = facts.catalog.revision();
            let domain_revision = facts.domains.revision();
            let facts_by_node = endpoint_facts(txn, app_id, &revision).await?;
            // 健康与计量按「测量目标」归属，与读侧准入同一个函数
            // （`MeasurementBinding::same_target`）：目录或双栏换了内容，端点没变的
            // 节点仍算有证据。用整代修订号过滤会在这里报 0，从而把「台账齐全、候选
            // 可下发」误报成缺口，也让 `evidence_chain` 白白补跑一整轮。
            let health_rows =
                evidence_rows::<HealthRecord>(txn, "precision_speed_node_health", app_id)
                    .await?
                    .into_iter()
                    .map(|record| (record.binding.node_id.clone(), record))
                    .collect::<HashMap<_, _>>();
            let metering_rows =
                evidence_rows::<MeteringRecord>(txn, "precision_speed_node_metering", app_id)
                    .await?
                    .into_iter()
                    .map(|record| (record.binding.node_id.clone(), record))
                    .collect::<HashMap<_, _>>();
            let mut counted_health = Vec::new();
            let mut counted_metering = Vec::new();
            for member in &facts.members {
                let Some(fact) = facts_by_node.get(&member.id) else {
                    continue;
                };
                let target = MeasurementBinding {
                    app_id: app.wechat_app_id().to_owned(),
                    node_id: member.id.clone(),
                    snapshot_version: revision.clone(),
                    catalog_revision: revision.clone(),
                    endpoint_revision: fact.endpoint_revision.clone(),
                    domain_revision: domain_revision.clone(),
                    endpoint_fingerprint: member.endpoints().fingerprint(),
                    adapter_id: member.adapter_id.clone(),
                };
                if let Some(record) = health_rows.get(&member.id)
                    && record.binding.same_target(&target)
                    && record.expires_at_ms > now_ms
                    && !matches!(record.evidence, HealthEvidence::Dead)
                {
                    counted_health.push(record.expires_at_ms);
                }
                if let Some(record) = metering_rows.get(&member.id)
                    && record.binding.same_target(&target)
                    && record.expires_at_ms > now_ms
                    && record.state == Capacity::Available
                {
                    counted_metering.push(record.expires_at_ms);
                }
            }
            let earliest_fact = facts_by_node
                .values()
                .filter(|fact| fact.expires_at_ms > now_ms)
                .map(|fact| fact.expires_at_ms)
                .min();
            let earliest_health = counted_health.iter().copied().min();
            let earliest_metering = counted_metering.iter().copied().min();
            Ok(EvidenceState {
                catalog: StreamState::Fresh,
                domains: StreamState::Fresh,
                members: facts.members.len(),
                endpoint_facts: facts_by_node
                    .values()
                    .filter(|fact| fact.expires_at_ms > now_ms)
                    .count(),
                health: counted_health.len(),
                metering: counted_metering.len(),
                earliest_deadline_ms: [
                    earliest(catalog.deadline_ms, domains.deadline_ms),
                    earliest_fact,
                    earliest_health,
                    earliest_metering,
                ]
                .into_iter()
                .flatten()
                .min(),
            })
        },
    )
    .await?;
    // 两条流刚都读到新鲜、而合并读视图为空只会是并发推进：保留流状态，计数留 0，
    // 由 `missing()` 指向最上游能表达的那个环节。
    if let Some(counted) = counted {
        state = counted;
    }
    Ok(state)
}

/// 读一张证据表并逐行解码；解码不了的行当作没有证据（诊断不因一条损坏记录失败）。
async fn evidence_rows<T: serde::de::DeserializeOwned>(
    txn: &DatabaseTransaction,
    table: &'static str,
    app: sea_orm::prelude::Uuid,
) -> std::result::Result<Vec<T>, StoreError> {
    Ok(txn
        .query_all_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            format!("SELECT evidence FROM {table} WHERE app_id = $1"),
            [app.into()],
        ))
        .await
        .map_err(StoreError::Database)?
        .into_iter()
        .filter_map(|row| {
            let evidence: serde_json::Value = row.try_get("", "evidence").ok()?;
            serde_json::from_value::<T>(evidence).ok()
        })
        .collect())
}

/// 读取上一轮健康证据里的连续失败轮数。
///
/// 它只是本轮判定降档是否到顶的输入：缺失或无法解码一律当作 0（等于「重新给一轮
/// 机会」），不让一条损坏的调度辅助记录阻断整轮测量；节点本轮结束时会被重写。
pub(crate) async fn health_streaks(
    txn: &DatabaseTransaction,
    app: sea_orm::prelude::Uuid,
) -> std::result::Result<HashMap<String, u32>, StoreError> {
    Ok(txn
        .query_all_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT member_key, evidence FROM precision_speed_node_health WHERE app_id = $1",
            [app.into()],
        ))
        .await
        .map_err(StoreError::Database)?
        .into_iter()
        .filter_map(|row| {
            let key: String = row.try_get("", "member_key").ok()?;
            let evidence: serde_json::Value = row.try_get("", "evidence").ok()?;
            let record: HealthRecord = serde_json::from_value(evidence).ok()?;
            Some((key, record.failure_streak))
        })
        .collect())
}

/// 读取尝试账本：节点键映射到最近一次尝试时间。
///
/// 缺失的记录表示从未尝试，在排序里等同于最早时间。账本只是调度辅助状态，
/// 不参与候选投影，因此损坏或缺失不会影响健康证据的有效性。
pub(crate) async fn health_attempts(
    txn: &DatabaseTransaction,
    app: sea_orm::prelude::Uuid,
) -> std::result::Result<HashMap<String, u64>, StoreError> {
    txn.query_all_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT member_key, attempted_at_ms FROM precision_speed_health_attempts
         WHERE app_id = $1",
        [app.into()],
    ))
    .await
    .map_err(StoreError::Database)?
    .into_iter()
    .map(|row| {
        let key: String = row
            .try_get("", "member_key")
            .map_err(StoreError::Database)?;
        let attempted_at_ms: i64 = row
            .try_get("", "attempted_at_ms")
            .map_err(StoreError::Database)?;
        let attempted_at_ms = u64::try_from(attempted_at_ms)
            .map_err(|_| StoreError::Inconsistent("health_attempt_timestamp_negative"))?;
        Ok((key, attempted_at_ms))
    })
    .collect()
}

/// 写入一次尝试。失败节点也照常记录，下一轮据此让位；不清除历史，
/// 因此节点轮空一圈后会重新排到最前，不会被永久排除。
async fn record_attempt(
    db: &DatabaseConnection,
    app: AppId,
    node_id: &str,
    attempted_at_ms: u64,
    outcome: &str,
) -> std::result::Result<(), StoreError> {
    let attempted_at_ms = i64::try_from(attempted_at_ms)
        .map_err(|_| StoreError::Inconsistent("health_attempt_timestamp_overflow"))?;
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "INSERT INTO precision_speed_health_attempts
         (app_id, member_key, attempted_at_ms, outcome) VALUES ($1,$2,$3,$4)
         ON CONFLICT (app_id, member_key) DO UPDATE
         SET attempted_at_ms = excluded.attempted_at_ms, outcome = excluded.outcome",
        [
            app.as_uuid().into(),
            node_id.to_owned().into(),
            attempted_at_ms.into(),
            outcome.to_owned().into(),
        ],
    ))
    .await
    .map_err(StoreError::Database)?;
    Ok(())
}

/// 每轮最多同时测几个节点。
///
/// 单个节点最长可耗三个超时（TCP+TLS、WS 升级、回显各一份 `timeout_ms`），
/// `max_nodes` 提到 16 后串行一轮会超过 30 分钟的排程周期，所以整轮必须并行。
/// 取 4 而不是全开：每路各占一个独立 TLS 连接，4 路既能在一轮内跑完，又不会让
/// 一个出口同时向 16 个节点发起测量。不做配置项——没有第二个真实场景需要它。
const PROBE_CONCURRENCY: usize = 4;

/// 连续多少轮仍未达到 `healthy` 就把节点判为退场。
///
/// 只对降档计数：`healthy` 归零，硬失败直接退场不必等满三轮。3 轮 × 30 分钟
/// 约 90 分钟，足够区分「一次抖动」与「这个方向一直不可用」。
const MAX_FAILED_ROUNDS: u32 = 3;

/// 一个节点的测量结论，与 `HealthTier` 一一对应。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Verdict {
    Healthy,
    Degraded,
    Dead,
}

/// 执行计划：并行测量并逐节点写证据，每个节点独立成败。
///
/// 每个节点无论成功或失败都写一次尝试时间，供下一轮的轮换排序使用；
/// 重新测量成功时会覆盖同节点的旧尝试记录，因此恢复的节点会排回队尾。
pub(crate) async fn execute(
    db: &DatabaseConnection,
    prober: &dyn Prober,
    plan: &Plan,
    now: &(dyn Fn() -> u64 + Sync),
) -> std::result::Result<Counts, StoreError> {
    // 先把每个节点的一轮测量各自建成一个 future：它们只借用本轮计划，节点之间
    // 没有共享可变状态，`buffer_unordered` 只是给它们套一个有界并发窗口。
    let probes = plan
        .nodes
        .iter()
        .map(|node| measure_node(db, prober, plan.app, node, now))
        .collect::<Vec<_>>();
    let verdicts = stream::iter(probes)
        .buffer_unordered(PROBE_CONCURRENCY)
        .collect::<Vec<std::result::Result<Verdict, StoreError>>>()
        .await;
    let mut counts = Counts {
        measured: 0,
        failed: 0,
        skipped: plan.skipped,
    };
    for verdict in verdicts {
        match verdict? {
            // 降档证据同样可下发，因此与健康一起计入「写入了可发布证据」。
            Verdict::Healthy | Verdict::Degraded => counts.measured += 1,
            Verdict::Dead => counts.failed += 1,
        }
    }
    Ok(counts)
}

/// 单个节点的一轮测量与写库。任何路径都不碰其它节点的证据。
async fn measure_node(
    db: &DatabaseConnection,
    prober: &dyn Prober,
    app: AppId,
    node: &NodePlan,
    now: &(dyn Fn() -> u64 + Sync),
) -> std::result::Result<Verdict, StoreError> {
    let round = round_id();
    let attempted_at_ms = now();
    let verdict = match prober.measure(&node.target, node.budget, &round).await {
        Attempt::Measured(evidence) => {
            let completed_at_ms = now();
            let health = Health {
                binding: node.binding.clone(),
                completed_at_ms,
                expires_at_ms: node.expires_at_ms,
                current_round: round.clone(),
                failure_streak: 0,
                evidence: HealthEvidence::Healthy {
                    completion: Completion {
                        round: round.clone(),
                        download_end: Some(evidence.download),
                        upload_end_receipt: Some(evidence.upload),
                        consumed_payload: evidence.consumed,
                    },
                },
            };
            // 写前用读侧同一套规则自检；不满足就按失败关闭，不留下半份证据。
            if !health.valid_for(
                &node.binding,
                node.budget,
                completed_at_ms,
                node.expires_at_ms,
            ) {
                retire(db, app, node, &health, "evidence-invalid").await?;
                Verdict::Dead
            } else {
                publish(db, app, node, &health).await?;
                crate::log_info!(
                    LogDomain::MINIAPP_PRECISION_SPEED,
                    node = %node.binding.node_id,
                    tier = HealthTier::Healthy.token(),
                    latency_ms = evidence.latency_ms,
                    "precision_speed_health_measured"
                );
                Verdict::Healthy
            }
        }
        Attempt::Failed(reason) => {
            let streak = node.failure_streak.saturating_add(1);
            // 硬失败与「降档到顶」都退场；其余失败保留降档证据并降权下发。
            if is_hard_failure(reason) || streak >= MAX_FAILED_ROUNDS {
                let dead = Health {
                    binding: node.binding.clone(),
                    completed_at_ms: now(),
                    expires_at_ms: node.expires_at_ms,
                    current_round: round.clone(),
                    failure_streak: streak,
                    evidence: HealthEvidence::Dead,
                };
                retire(db, app, node, &dead, reason).await?;
                Verdict::Dead
            } else {
                let degraded = Health {
                    binding: node.binding.clone(),
                    completed_at_ms: now(),
                    expires_at_ms: node.expires_at_ms,
                    current_round: round.clone(),
                    failure_streak: streak,
                    evidence: HealthEvidence::Degraded,
                };
                publish(db, app, node, &degraded).await?;
                crate::log_info!(
                    LogDomain::MINIAPP_PRECISION_SPEED,
                    node = %node.binding.node_id,
                    tier = HealthTier::Degraded.token(),
                    reason,
                    failure_streak = streak,
                    "precision_speed_health_degraded"
                );
                Verdict::Degraded
            }
        }
    };
    // 尝试账本的 `outcome` 只有 `measured` / `failed` 两个取值（表的 CHECK 约束），
    // 它回答的是「这一轮有没有全段通过」：降档也算 failed，档位本身写在健康证据里。
    record_attempt(
        db,
        app,
        &node.binding.node_id,
        attempted_at_ms,
        match verdict {
            Verdict::Healthy => "measured",
            Verdict::Degraded | Verdict::Dead => "failed",
        },
    )
    .await?;
    Ok(verdict)
}

/// 写一份可下发的证据（健康或降档）：健康行 + 计量行。
async fn publish(
    db: &DatabaseConnection,
    app: AppId,
    node: &NodePlan,
    health: &Health,
) -> std::result::Result<(), StoreError> {
    write_health(db, app, &HealthRecord::from(health)).await?;
    write_metering(
        db,
        app,
        &MeteringRecord {
            binding: node.binding.clone(),
            budget: node.budget,
            state: Capacity::Available,
            expires_at_ms: node.expires_at_ms,
        },
    )
    .await?;
    Ok(())
}

/// 退场：删掉该端点代次的旧证据（失败关闭），只留一条 `dead` 标记。
///
/// 标记不是可发布证据（读侧硬过滤），它保住连续失败轮数——否则删证据同时清零
/// 计数，下一轮又会把同一个只到降档的节点放回候选。计量行不补写：额度声明只属于
/// 还能测的节点。
async fn retire(
    db: &DatabaseConnection,
    app: AppId,
    node: &NodePlan,
    health: &Health,
    reason: &'static str,
) -> std::result::Result<(), StoreError> {
    clear_node_evidence(
        db,
        app,
        &node.binding.node_id,
        &node.binding.endpoint_revision,
    )
    .await?;
    write_health(db, app, &HealthRecord::from(health)).await?;
    crate::log_info!(
        LogDomain::MINIAPP_PRECISION_SPEED,
        node = %node.binding.node_id,
        tier = HealthTier::Dead.token(),
        reason,
        failure_streak = health.failure_streak,
        "precision_speed_health_dead"
    );
    Ok(())
}

/// 只有「连节点都碰不到」与本地预算不自洽才算硬失败；其余失败都可能是本机出口
/// 或跨网策略造成的，不能据此断言用户也用不了。
fn is_hard_failure(reason: Failure) -> bool {
    matches!(reason, "latency-tls" | "budget")
}

/// 健康测量的单方向验证载荷。
///
/// 健康作业只验证双向协议可用（并据此写计量状态），不采集速度读数：读数由
/// 客户端按 T5 协议自行测量并上报。因此每次探测只传一个固定的小载荷，不能
/// 把下发给客户端的测速预算（10 GB / 1 GB）当成健康探测的传输量——
/// 那样每轮每个节点都会传上百 MB，慢节点还会因 10 秒到点而误判失败。
const PROBE_BYTES: u64 = 64 * 1024;

/// 两处不可相减方向的字节目标：先给下载留出至少一个字节，再让上传使用剩余额度。
/// 两个方向都不得超过端点事实的预算与验证载荷。
fn payload_targets(budget: Budget) -> Option<(u64, u64)> {
    let total = budget.total_max_bytes;
    let download = budget
        .download_max_bytes
        .min(PROBE_BYTES)
        .min(total.checked_sub(1)?);
    let upload = budget
        .upload_max_bytes
        .min(PROBE_BYTES)
        .min(total - download);
    (download >= 1 && upload >= 1).then_some((download, upload))
}

fn round_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // 同一进程内回落到时间戳仍能保证轮次唯一；服务端不解释该字段。
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        return format!("r{now:x}");
    }
    let mut id = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(id, "{byte:02x}");
    }
    id
}

fn clamp_ms(started: Instant) -> u64 {
    // `Completion` 要求 1..=额度毫秒；亚毫秒轮次向上取整到 1ms，不放大结果。
    u64::try_from(started.elapsed().as_millis())
        .unwrap_or(u64::MAX)
        .max(1)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("精准测速健康测量客户端初始化失败")]
pub(crate) struct ClientError;

/// 生产测量客户端：系统信任库校验 TLS，直连节点，不重定向、不重试、不走代理。
pub(crate) struct TlsProber {
    http: reqwest::Client,
    tls: TlsConnector,
    connect_timeout: Duration,
    /// 受控验证时把固定主机名解析到回环地址，其余握手与校验路径不变。
    address: Option<(String, SocketAddr)>,
}

impl TlsProber {
    pub(crate) fn new(timeout: Duration) -> std::result::Result<Self, ClientError> {
        // 节点证书由系统信任库内的商业 CA 签发，内置 Mozilla 根集不含这些 CA。
        let roots = super::tls_roots::system_roots().map_err(|_| ClientError)?;
        Self::build(timeout, roots, None, None)
    }

    /// 夹具 CA 同时用于 WS 的 rustls 根和 HTTPS 的 reqwest 根。
    #[cfg(test)]
    pub(crate) fn with_fixture_roots(
        timeout: Duration,
        ca_der: &[u8],
        host: &str,
        address: SocketAddr,
    ) -> std::result::Result<Self, ClientError> {
        let mut roots = RootCertStore::empty();
        roots
            .add(rustls::pki_types::CertificateDer::from(ca_der.to_vec()))
            .map_err(|_| ClientError)?;
        let ca = Certificate::from_der(ca_der).map_err(|_| ClientError)?;
        Self::build(timeout, roots, Some(ca), Some((host.to_owned(), address)))
    }

    /// 用一段平台信任库内容构造测量客户端：PEM 格式与系统 CA 包相同，
    /// 用来证明「不在 Mozilla 根集内的 CA 只要进入信任库就能被接受」。
    #[cfg(test)]
    pub(crate) fn with_native_certs(
        timeout: Duration,
        ca_pem: &[u8],
        host: &str,
        address: SocketAddr,
    ) -> std::result::Result<Self, ClientError> {
        let roots = super::tls_roots::root_store_from_pem(ca_pem).map_err(|_| ClientError)?;
        let ca = reqwest::Certificate::from_pem(ca_pem).map_err(|_| ClientError)?;
        Self::build(timeout, roots, Some(ca), Some((host.to_owned(), address)))
    }

    fn build(
        timeout: Duration,
        roots: RootCertStore,
        http_root: Option<Certificate>,
        address: Option<(String, SocketAddr)>,
    ) -> std::result::Result<Self, ClientError> {
        let mut builder = reqwest::Client::builder()
            .tls_backend_rustls()
            .https_only(true)
            .http1_only()
            .pool_max_idle_per_host(0)
            .no_proxy()
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(timeout);
        if let Some(ca) = http_root {
            builder = builder.tls_certs_only([ca]);
        }
        if let Some((host, addr)) = &address {
            builder = builder.resolve(host, *addr);
        }
        let http = builder.build().map_err(|_| ClientError)?;
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|_| ClientError)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self {
            http,
            tls: TlsConnector::from(Arc::new(config)),
            connect_timeout: timeout,
            address,
        })
    }

    /// TCP 连接与 TLS 握手共用一份 `connect_timeout`（`settings.timeout_ms`）。
    /// 这一份额度不占选择预算：握手慢属于路径问题，不说明节点测速不可用。
    async fn dial(
        &self,
        host: &str,
        port: u16,
    ) -> std::result::Result<tokio_rustls::client::TlsStream<TcpStream>, Failure> {
        timeout(self.connect_timeout, async {
            let stream = match &self.address {
                Some((fixture_host, address)) if fixture_host.eq_ignore_ascii_case(host) => {
                    TcpStream::connect(*address).await
                }
                _ => TcpStream::connect((host, port)).await,
            }
            .map_err(|_| "latency-tls")?;
            let _ = stream.set_nodelay(true);
            let name = ServerName::try_from(host.to_owned()).map_err(|_| "latency-tls")?;
            self.tls
                .connect(name, stream)
                .await
                .map_err(|_| "latency-tls")
        })
        .await
        .map_err(|_| "latency-tls")?
    }

    /// 协议只要求 `PING <ts>` 文本回显；回显不是原样字节或 opcode 不是文本都不算成功。
    ///
    /// 四段失败分别归因到 `latency-tls`、`latency-upgrade`、`latency-accept`、
    /// `latency-echo`，运维据此区分节点停摆与本机链路慢。选择预算
    /// `budget.selection_max_ms` 只覆盖 PING 往返；连接、TLS 握手与升级各自受
    /// `connect_timeout` 限制，慢握手不会删掉本可通过的节点的健康证据。
    async fn latency(&self, target: &Target, budget: Budget) -> std::result::Result<u64, Failure> {
        let mut stream = self.dial(&target.host, target.port).await?;
        let key = socket_key().ok_or("latency-upgrade")?;
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}:{}\r\nUser-Agent: miniapp-hub-health-probe\r\n\
             Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: {key}\r\n\r\n",
            target.ws_path, target.host, target.port
        );
        let (status, headers) = timeout(self.connect_timeout, async {
            stream
                .write_all(request.as_bytes())
                .await
                .map_err(|_| "latency-upgrade")?;
            let head = read_head(&mut stream).await.ok_or("latency-upgrade")?;
            parse_head(&head).ok_or("latency-upgrade")
        })
        .await
        .map_err(|_| "latency-upgrade")??;
        if status != 101 {
            return Err("latency-upgrade");
        }
        let accepted = headers.iter().any(|(name, value)| {
            name == "sec-websocket-accept" && value.trim() == expected_accept(&key)
        });
        if !accepted {
            return Err("latency-accept");
        }
        let payload = format!("PING {}\n", now_millis());
        let wait = Duration::from_millis(budget.selection_max_ms);
        timeout(wait, async {
            let started = Instant::now();
            let frame = masked_text_frame(payload.as_bytes()).ok_or("latency-echo")?;
            stream.write_all(&frame).await.map_err(|_| "latency-echo")?;
            let (opcode, echoed) = read_frame(&mut stream).await.ok_or("latency-echo")?;
            if opcode != 1 || echoed != payload.as_bytes() {
                return Err("latency-echo");
            }
            Ok(clamp_ms(started))
        })
        .await
        .map_err(|_| "latency-echo")?
    }

    /// 下行探测量的是节点自己的 `/download`：健康证据独立于客户端，用来证明节点
    /// 下行可用。客户端量到的下行地址由部署配置决定（直链或节点），两者可能不同——
    /// 直链模式下这里通过不等于客户端的下行可用。
    async fn download(
        &self,
        target: &Target,
        budget: Budget,
        round: &str,
        size: u64,
    ) -> Option<DownloadEnd> {
        let url = sized_url(&target.download_url, size)?;
        let wait = Duration::from_millis(budget.download_max_ms);
        timeout(wait, async {
            let started = Instant::now();
            let mut response = self
                .http
                .get(url)
                .header(header::ACCEPT, "*/*")
                .send()
                .await
                .ok()?;
            if response.status() != StatusCode::OK {
                return None;
            }
            // 无 `size` 或非法 `size` 的 8 字节存活标记必然小于本轮目标，直接判失败。
            if response.content_length()? < size {
                return None;
            }
            let mut read: u64 = 0;
            while read < size {
                let chunk = response.chunk().await.ok()??;
                if chunk.is_empty() {
                    return None;
                }
                // 节点常按固定缓冲整块发送，末块会超过本轮目标。只计本轮请求的
                // `size` 字节；把多收到的字节算进消耗会让预算自检判定超发。
                let wanted = usize::try_from(size - read).ok()?;
                read += chunk.len().min(wanted) as u64;
            }
            let elapsed_ms = clamp_ms(started);
            if elapsed_ms > budget.download_max_ms {
                return None;
            }
            Some(DownloadEnd {
                round: round.to_owned(),
                effective_bytes: read,
                elapsed_ms,
            })
        })
        .await
        .ok()
        .flatten()
    }

    async fn upload(
        &self,
        target: &Target,
        budget: Budget,
        round: &str,
        size: u64,
    ) -> Option<UploadReceipt> {
        let url = random_url(&target.upload_url)?;
        let mut body = vec![0u8; usize::try_from(size).ok()?];
        getrandom::fill(&mut body).ok()?;
        let wait = Duration::from_millis(budget.upload_max_ms);
        timeout(wait, async {
            let started = Instant::now();
            let response = self
                .http
                .post(url)
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .body(body)
                .send()
                .await
                .ok()?;
            if response.status() != StatusCode::OK {
                return None;
            }
            let receipt = read_small(response).await?;
            let received = receipt
                .strip_prefix("upload size:")?
                .trim()
                .parse::<u64>()
                .ok()?;
            // 回执必须等于客户端实际发送的正文长度；`-1` 或任何偏差都不构造结束证据。
            if received != size {
                return None;
            }
            let elapsed_ms = clamp_ms(started);
            if elapsed_ms > budget.upload_max_ms {
                return None;
            }
            Some(UploadReceipt {
                ack_round: round.to_owned(),
                server_received_bytes: received,
                elapsed_ms,
            })
        })
        .await
        .ok()
        .flatten()
    }
}

#[async_trait::async_trait]
impl Prober for TlsProber {
    async fn measure(&self, target: &Target, budget: Budget, round: &str) -> Attempt {
        let Some((download_bytes, upload_bytes)) = payload_targets(budget) else {
            return Attempt::Failed("budget");
        };
        let latency_ms = match self.latency(target, budget).await {
            Ok(latency_ms) => latency_ms,
            Err(reason) => return Attempt::Failed(reason),
        };
        let Some(download) = self.download(target, budget, round, download_bytes).await else {
            return Attempt::Failed("download");
        };
        let Some(upload) = self.upload(target, budget, round, upload_bytes).await else {
            return Attempt::Failed("upload");
        };
        Attempt::Measured(RoundEvidence {
            latency_ms,
            download,
            upload,
            consumed: ConsumedPayload {
                download_bytes,
                upload_bytes,
            },
        })
    }
}

fn sized_url(base: &Url, size: u64) -> Option<Url> {
    let mut url = base.clone();
    let random = random_u64()?;
    url.query_pairs_mut()
        .clear()
        .append_pair("size", &size.to_string())
        .append_pair("r", &random.to_string());
    Some(url)
}

fn random_url(base: &Url) -> Option<Url> {
    let mut url = base.clone();
    url.query_pairs_mut()
        .clear()
        .append_pair("r", &random_u64()?.to_string());
    Some(url)
}

fn random_u64() -> Option<u64> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).ok()?;
    Some(u64::from_be_bytes(bytes))
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

fn socket_key() -> Option<String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(STANDARD.encode(bytes))
}

/// 客户端帧必须掩码（RFC 6455）；载荷长度只覆盖很短的延迟帧。
fn masked_text_frame(payload: &[u8]) -> Option<Vec<u8>> {
    let length = u8::try_from(payload.len()).ok().filter(|len| *len < 126)?;
    let mut mask = [0u8; 4];
    getrandom::fill(&mut mask).ok()?;
    let mut frame = Vec::with_capacity(2 + 4 + payload.len());
    frame.push(0x81);
    frame.push(0x80 | length);
    frame.extend_from_slice(&mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4]),
    );
    Some(frame)
}

async fn read_frame(
    stream: &mut tokio_rustls::client::TlsStream<TcpStream>,
) -> Option<(u8, Vec<u8>)> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).await.ok()?;
    let opcode = head[0] & 0x0f;
    let masked = head[1] & 0x80 != 0;
    let mut length = u64::from(head[1] & 0x7f);
    match length {
        126 => {
            let mut extended = [0u8; 2];
            stream.read_exact(&mut extended).await.ok()?;
            length = u64::from(u16::from_be_bytes(extended));
        }
        127 => {
            let mut extended = [0u8; 8];
            stream.read_exact(&mut extended).await.ok()?;
            length = u64::from_be_bytes(extended);
        }
        _ => {}
    }
    if length > MAX_WS_FRAME_BYTES {
        return None;
    }
    let mut mask = [0u8; 4];
    if masked {
        stream.read_exact(&mut mask).await.ok()?;
    }
    let mut payload = vec![0u8; usize::try_from(length).ok()?];
    stream.read_exact(&mut payload).await.ok()?;
    if masked {
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[index % 4];
        }
    }
    Some((opcode, payload))
}

async fn read_head(stream: &mut tokio_rustls::client::TlsStream<TcpStream>) -> Option<Vec<u8>> {
    let mut head = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while head.len() < MAX_HEAD_BYTES {
        if stream.read(&mut byte).await.ok()? == 0 {
            return None;
        }
        head.push(byte[0]);
        if head.ends_with(b"\r\n\r\n") {
            return Some(head);
        }
    }
    None
}

fn parse_head(head: &[u8]) -> Option<(u16, Vec<(String, String)>)> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let status = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let headers = lines
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect();
    Some((status, headers))
}

async fn read_small(response: reqwest::Response) -> Option<String> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RECEIPT_BYTES as u64)
    {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    if bytes.len() > MAX_RECEIPT_BYTES {
        return None;
    }
    String::from_utf8(bytes.to_vec()).ok()
}

pub(super) fn expected_accept(key: &str) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let digest = sha1(format!("{key}{WEBSOCKET_GUID}").as_bytes());
    STANDARD.encode(digest)
}

/// 复用探测实现的 SHA-1：RFC 6455 的接受值只用到这一种摘要。
fn sha1(message: &[u8]) -> [u8; 20] {
    let mut state: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let mut data = message.to_vec();
    let bit_len = (message.len() as u64) * 8;
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());
    for block in data.as_chunks::<64>().0 {
        let mut words = [0u32; 80];
        for (index, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            words[index] = u32::from_be_bytes(*chunk);
        }
        for index in 16..80 {
            words[index] =
                (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                    .rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) =
            (state[0], state[1], state[2], state[3], state[4]);
        for (index, word) in words.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (index, value) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&value.to_be_bytes());
    }
    out
}

#[cfg(test)]
#[path = "health_tests.rs"]
mod tests;
