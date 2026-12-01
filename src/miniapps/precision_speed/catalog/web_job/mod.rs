//! speedtest.cn 网页接口采集作业。
//!
//! 每轮按固定参数集取并集去重，只有全部参数集都拿到完整可解的结果，
//! 才把节点目录推进为当前有效目录；超时、非 200、坏响应、解密失败、
//! 重复或冲突身份都只追加批次记录，不覆盖上一份有效目录。
//!
//! 采集和探测都在 HTTP 进程之外：作业由独立调度进程按固定周期调用，
//! HTTP 只读发布结果。真实上下行协议尚未逆向，探测证据只到 TLS、`/hello`、
//! 八字节存活标记和 WSS 101 握手，不构造双向完成证据，发布链因此保持不可用。

use std::{collections::BTreeMap, time::Duration};

use loco_rs::{Error, Result, config::Config};
use sea_orm::DatabaseConnection;
use serde::Deserialize;
use sha2::{Digest, Sha256};

mod cipher;
pub(crate) mod node;
mod probe;
pub(crate) mod source;
pub(crate) mod store;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

/// 目录层的作业配置只保留作业必需的参数；周期由调度配置的 cron 决定，不在这里重复。
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    timeout_ms: u64,
    concurrency: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timeout_ms: 4_000,
            concurrency: 3,
        }
    }
}

impl Settings {
    /// 从产品命名空间 `settings.products.precision_speed.catalog` 读取。
    /// 这里不设产品开关：作业缺失或参数非法要能直接诊断，而不是静默跳过。
    pub(crate) fn parse(config: &Config) -> Result<Self> {
        #[derive(Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct Products {
            precision_speed: PrecisionSpeed,
        }

        #[derive(Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct PrecisionSpeed {
            catalog: Settings,
        }

        #[derive(Deserialize)]
        struct Wrapper {
            #[serde(default)]
            products: Products,
        }

        config
            .settings::<Wrapper>()
            .map_err(|_| Error::string("精准测速目录作业配置格式无效"))?
            .products
            .precision_speed
            .catalog
            .validated()
    }

    fn validated(self) -> Result<Self> {
        if !(1_000..=15_000).contains(&self.timeout_ms) || !(1..=8).contains(&self.concurrency) {
            return Err(Error::string("精准测速目录作业配置超出允许范围"));
        }
        Ok(self)
    }

    fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Classification {
    Complete,
    Incomplete,
    Rejected,
}

impl Classification {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Rejected => "rejected",
        }
    }
}

/// 批次结论。只有完整批次可以推进目录，失败原因同时落库供诊断。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BatchOutcome {
    classification: Classification,
    failure: Option<&'static str>,
}

impl BatchOutcome {
    fn complete() -> Self {
        Self {
            classification: Classification::Complete,
            failure: None,
        }
    }

    /// 传输层没拿到可信结果：不续期、不覆盖。
    fn incomplete(fault: &'static str) -> Self {
        Self {
            classification: Classification::Incomplete,
            failure: Some(fault),
        }
    }

    /// 拿到了结果但内容自相矛盾：同样不覆盖，差别在可继续观察来源变化。
    fn rejected(fault: &'static str) -> Self {
        Self {
            classification: Classification::Rejected,
            failure: Some(fault),
        }
    }

    fn classification(&self) -> Classification {
        self.classification
    }

    fn failure(&self) -> Option<&'static str> {
        self.failure
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Failure {
    #[error("精准测速目录作业无法建立外呼客户端")]
    Client,
    #[error("精准测速目录作业记账未确认")]
    Storage(#[source] sea_orm::DbErr),
}

#[derive(Debug)]
pub(crate) struct Report {
    pub classification: Classification,
    pub fault: Option<&'static str>,
    pub generation: i64,
    pub reported: usize,
    pub accepted: usize,
    pub duplicates: usize,
    pub exclusions: BTreeMap<&'static str, usize>,
    pub probed: usize,
    pub handshake_ok: usize,
}

/// 调度入口：建立真实外呼客户端，跑一轮采集和探测。
pub(crate) async fn run(db: &DatabaseConnection, settings: &Settings) -> Result<Report> {
    let timeout = settings.timeout();
    let fetch = source::HttpFetch::new(timeout).map_err(|_| Error::wrap(Failure::Client))?;
    let prober = probe::TlsProbe::new(timeout).map_err(|_| Error::wrap(Failure::Client))?;
    run_with(db, settings, &fetch, &prober, &wall_clock)
        .await
        .map_err(Error::wrap)
}

fn wall_clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

async fn run_with(
    db: &DatabaseConnection,
    settings: &Settings,
    fetch: &dyn source::Fetch,
    prober: &dyn probe::Probe,
    now: &(dyn Fn() -> u64 + Sync),
) -> std::result::Result<Report, Failure> {
    let mut attempts = Vec::new();
    let mut responses = Vec::new();
    let mut outcome = BatchOutcome::complete();
    for set in source::parameter_sets() {
        match fetch.fetch(&set).await {
            Ok(response) => {
                attempts.push(store::Attempt {
                    parameter_set: set.key,
                    digest: Some(response.digest),
                    outcome: "ok",
                });
                responses.push(response);
            }
            Err(error) => {
                attempts.push(store::Attempt {
                    parameter_set: set.key,
                    digest: None,
                    outcome: error.as_str(),
                });
                // 任一步失败就不能声称拿到完整池；保留首个原因用于诊断。
                if outcome.classification() == Classification::Complete {
                    outcome = BatchOutcome::incomplete(error.as_str());
                }
            }
        }
    }
    let merged = node::merge(responses.iter().map(|response| response.nodes.as_slice()));
    if outcome.classification() == Classification::Complete
        && let Some(conflict) = merged.conflict
    {
        outcome = BatchOutcome::rejected(conflict.as_str());
    }
    let members = merged.members.clone();
    let payload = (outcome.classification() == Classification::Complete).then(|| members.clone());
    let observed_at_ms = now();
    let raw_digest = raw_digest(&attempts);
    let content_digest = content_digest(&members);
    let input = store::BatchInput {
        source: source::SOURCE,
        batch_id: batch_id(observed_at_ms, &content_digest),
        outcome,
        attempts,
        raw_digest,
        content_digest,
        reported: merged.reported,
        accepted: members.len(),
        observed_at_ms: observed_at_ms as i64,
        payload,
    };
    let recorded_at_ms = now() as i64;
    let generation = store::record(db, &input, recorded_at_ms)
        .await
        .map_err(Failure::Storage)?;
    let mut probed = 0;
    let mut handshake_ok = 0;
    if outcome.classification() == Classification::Complete {
        let batch_id = input.batch_id.clone();
        let (probed_count, ok) = probe_all(db, prober, &batch_id, &members, settings, now).await?;
        probed = probed_count;
        handshake_ok = ok;
    }
    Ok(Report {
        classification: outcome.classification(),
        fault: outcome.failure(),
        generation,
        reported: merged.reported,
        accepted: members.len(),
        duplicates: merged.duplicates,
        exclusions: merged.exclusions,
        probed,
        handshake_ok,
    })
}

/// 探测只针对进入目录的节点；并发上限来自目录层作业配置。
async fn probe_all(
    db: &DatabaseConnection,
    prober: &dyn probe::Probe,
    batch_id: &str,
    members: &[node::Member],
    settings: &Settings,
    now: &(dyn Fn() -> u64 + Sync),
) -> std::result::Result<(usize, usize), Failure> {
    let mut ok = 0;
    let mut probed = 0;
    // 按配置的并发上限分批；每批并发探测，落库仍逐条串行。
    for batch in members.chunks(settings.concurrency as usize) {
        let outcomes = futures_util::future::join_all(batch.iter().map(|member| async move {
            // 端点形状在采集阶段已校验；这里仍按可解析性兜底，不猜地址。
            let target = probe::ProbeTarget::from_member(member);
            let outcome = match &target {
                Some(target) => Some(prober.probe(target).await),
                None => None,
            };
            (member, outcome)
        }))
        .await;
        for (member, outcome) in outcomes {
            let Some(outcome) = outcome else {
                continue;
            };
            probed += 1;
            if outcome.state == probe::ProbeState::HandshakeOk {
                ok += 1;
            }
            store::record_probe(
                db,
                &store::ProbeRecord {
                    source: source::SOURCE,
                    batch_id,
                    node_id: &member.id,
                    endpoint_fingerprint: member.fingerprint,
                    state: outcome.state.as_str(),
                    tls_protocol: outcome.tls_protocol,
                    hello_ms: outcome.hello_ms.and_then(|ms| i64::try_from(ms).ok()),
                    marker_bytes: outcome.marker_bytes,
                    probed_at_ms: i64::try_from(now()).unwrap_or(i64::MAX),
                },
            )
            .await
            .map_err(Failure::Storage)?;
        }
    }
    Ok((probed, ok))
}

/// 批次标识把采集时刻和目录内容绑在一起：同一时刻同一内容重放只回原序号。
fn batch_id(observed_at_ms: u64, content_digest: &[u8; 32]) -> String {
    format!("{observed_at_ms}-{}", node::hex(&content_digest[..8]))
}

fn raw_digest(attempts: &[store::Attempt]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for attempt in attempts {
        match attempt.digest {
            Some(digest) => hash.update(digest),
            None => hash.update(attempt.outcome.as_bytes()),
        }
    }
    hash.finalize().into()
}

fn content_digest(members: &[node::Member]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for member in members {
        for field in [
            member.id.as_str(),
            member.host.as_str(),
            member.ping_url.as_str(),
            member.download_url.as_str(),
            member.upload_url.as_str(),
            member.socket_url.as_str(),
            member.endpoint_fingerprint.as_str(),
        ] {
            hash.update((field.len() as u64).to_be_bytes());
            hash.update(field.as_bytes());
        }
    }
    hash.finalize().into()
}
