//! 精准测速节点健康测量：延迟、下载与上传的受控真实测量。
//!
//! 只对当前目录中具备「当前代端点事实」的成员发起测量，每轮最多 `max_nodes` 个。
//! 名额按「最久未尝试优先」轮换：尝试账本记下每次测量或失败的时间，下一轮让位给
//! 更久没有尝试过的节点，因此同一批已知失败节点不会反复霸占全部名额。单方向时长
//! 和总字节取自端点事实的额度，并用产品上限收窄；测量端不会超发。
//! 只有延迟回显成功、下载读满本轮目标字节、上传回执与发送字节一致，且三项
//! 都在额度内时才写健康与计量。任一失败都删除该端点代次的旧证据（失败关闭），
//! 不构造 `Completion`，避免旧健康继续放行已失效节点。失败原因按阶段分开记录：
//! 延迟段的 `latency-tls`/`latency-upgrade`/`latency-accept`/`latency-echo`
//! 让日志能区分节点停摆与本机链路慢，也是排查时唯一需要看的字段。
//!
//! 外部请求只在任务显式运行时发生：没有当前目录、没有域名栏或没有端点事实时，
//! 调用方在建立网络客户端之前就返回。

use std::{collections::HashMap, net::SocketAddr, sync::Arc, time::Duration};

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
        Budget, Capacity, Completion, ConsumedPayload, DownloadEnd, MAX_SAFE_INTEGER,
        MeasurementBinding, UploadReceipt,
        publication_facts::{Authority, Member, StoreError, with_current},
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

/// 健康作业参数。默认值面向很低频的目录维护，可由部署在
/// `settings.products.precision_speed.health` 覆盖。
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
            max_nodes: 6,
            ttl_ms: 30 * 60 * 1000,
        }
    }
}

impl Settings {
    /// 与采集作业共用产品命名空间解析，避免任一作业把另一作业的键判为未知字段。
    pub(crate) fn parse(config: &Config) -> Result<Self> {
        super::settings(config).map(|settings| settings.health)
    }

    pub(crate) fn validated(self) -> Result<Self> {
        if !(1_000..=15_000).contains(&self.timeout_ms)
            || !(1..=16).contains(&self.max_nodes)
            || !(60_000..=1_800_000).contains(&self.ttl_ms)
        {
            return Err(Error::string("精准测速健康作业配置超出允许范围"));
        }
        Ok(self)
    }

    fn connect_timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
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
    pub(crate) target: Target,
}

pub(crate) struct Plan {
    pub(crate) app: AppId,
    pub(crate) nodes: Vec<NodePlan>,
    pub(crate) skipped: usize,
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
                .ok_or(StoreError::Inconsistent)?;
            let domain_deadline = facts
                .domains
                .batch
                .expires_at_ms
                .ok_or(StoreError::Inconsistent)?;
            let facts_by_node = endpoint_facts(txn, app.id().as_uuid(), &catalog_revision).await?;
            let attempts = health_attempts(txn, app.id().as_uuid()).await?;
            let mut members = facts.members;
            members.sort_by(|left, right| left.id.cmp(&right.id));
            let mut nodes = Vec::new();
            let mut skipped = 0;
            for member in &members {
                match node_plan(
                    member,
                    &facts_by_node,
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
            let overflow = nodes.len().saturating_sub(settings.max_nodes);
            nodes.truncate(settings.max_nodes);
            Ok(Plan {
                app: app.id(),
                nodes,
                skipped: skipped + overflow,
            })
        },
    )
    .await?;
    Ok(planned.unwrap_or(Plan {
        app: app.id(),
        nodes: Vec::new(),
        skipped: 0,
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
    .map(|row| {
        let key: String = row
            .try_get("", "member_key")
            .map_err(StoreError::Database)?;
        let evidence: serde_json::Value =
            row.try_get("", "evidence").map_err(StoreError::Database)?;
        let record: EndpointFactRecord =
            serde_json::from_value(evidence).map_err(|_| StoreError::Inconsistent)?;
        Ok((key, record))
    })
    .collect()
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
        let attempted_at_ms =
            u64::try_from(attempted_at_ms).map_err(|_| StoreError::Inconsistent)?;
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
    let attempted_at_ms = i64::try_from(attempted_at_ms).map_err(|_| StoreError::Inconsistent)?;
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

/// 执行计划：逐节点真实测量并写证据。任一测量失败都删除该端点代次的旧证据。
///
/// 每个节点无论成功或失败都写一次尝试时间，供下一轮的轮换排序使用；
/// 重新测量成功时会覆盖同节点的旧尝试记录，因此恢复的节点会排回队尾。
pub(crate) async fn execute(
    db: &DatabaseConnection,
    prober: &dyn Prober,
    plan: &Plan,
    now: &(dyn Fn() -> u64 + Sync),
) -> std::result::Result<Counts, StoreError> {
    let mut counts = Counts {
        measured: 0,
        failed: 0,
        skipped: plan.skipped,
    };
    for node in &plan.nodes {
        let round = round_id();
        let attempted_at_ms = now();
        match prober.measure(&node.target, node.budget, &round).await {
            Attempt::Measured(evidence) => {
                let completed_at_ms = now();
                let completion = Completion {
                    binding: node.binding.clone(),
                    round: round.clone(),
                    completed_at_ms,
                    download_end: Some(evidence.download),
                    upload_end_receipt: Some(evidence.upload),
                    consumed_payload: evidence.consumed,
                };
                // 写前用读侧同一套规则自检；不满足就按失败关闭，不留下半份证据。
                if !completion.is_valid(
                    &node.binding,
                    &round,
                    node.budget,
                    completed_at_ms,
                    node.expires_at_ms,
                ) {
                    clear_node_evidence(
                        db,
                        plan.app,
                        &node.binding.node_id,
                        &node.binding.endpoint_revision,
                    )
                    .await?;
                    record_attempt(
                        db,
                        plan.app,
                        &node.binding.node_id,
                        attempted_at_ms,
                        "failed",
                    )
                    .await?;
                    counts.failed += 1;
                    continue;
                }
                let latency_ms = evidence.latency_ms;
                write_health(
                    db,
                    plan.app,
                    &HealthRecord {
                        binding: node.binding.clone(),
                        expires_at_ms: node.expires_at_ms,
                        current_round: round,
                        completion,
                    },
                )
                .await?;
                write_metering(
                    db,
                    plan.app,
                    &MeteringRecord {
                        binding: node.binding.clone(),
                        budget: node.budget,
                        state: Capacity::Available,
                        expires_at_ms: node.expires_at_ms,
                    },
                )
                .await?;
                record_attempt(
                    db,
                    plan.app,
                    &node.binding.node_id,
                    attempted_at_ms,
                    "measured",
                )
                .await?;
                crate::log_info!(
                    LogDomain::MINIAPP_PRECISION_SPEED,
                    node = %node.binding.node_id,
                    latency_ms,
                    "precision_speed_health_measured"
                );
                counts.measured += 1;
            }
            Attempt::Failed(reason) => {
                clear_node_evidence(
                    db,
                    plan.app,
                    &node.binding.node_id,
                    &node.binding.endpoint_revision,
                )
                .await?;
                record_attempt(
                    db,
                    plan.app,
                    &node.binding.node_id,
                    attempted_at_ms,
                    "failed",
                )
                .await?;
                crate::log_info!(
                    LogDomain::MINIAPP_PRECISION_SPEED,
                    node = %node.binding.node_id,
                    reason,
                    "precision_speed_health_failed"
                );
                counts.failed += 1;
            }
        }
    }
    Ok(counts)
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
