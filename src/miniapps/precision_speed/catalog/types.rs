use std::{collections::BTreeMap, fmt};

use reqwest::Url;
use sea_orm::{DbErr, prelude::DateTimeWithTimeZone as Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::platform::applications::AppId;

pub const SOURCE: &str = "speedtest-cn/CN.csv";
pub const HEALTH_TTL_SECS: u64 = 30 * 60;

fn hex_digest(bytes: [u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    bytes
        .into_iter()
        .flat_map(|b| {
            [
                HEX[(b >> 4) as usize] as char,
                HEX[(b & 15) as usize] as char,
            ]
        })
        .collect()
}

#[derive(Debug)]
pub enum CatalogError {
    InvalidSnapshot,
    DuplicateNode,
    DigestMismatch,
    InvalidEvidence,
    InvalidObservation,
    Conflict,
    UnknownVersion,
    NotCurrentEndpoint,
    Storage(DbErr),
}

impl From<DbErr> for CatalogError {
    fn from(error: DbErr) -> Self {
        Self::Storage(error)
    }
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSnapshot => "目录快照无效",
            Self::DuplicateNode => "目录快照含重复节点 ID",
            Self::DigestMismatch => "相同内容散列对应不同节点目录",
            Self::InvalidEvidence => "准入证据不完整或已过期",
            Self::InvalidObservation => "健康结果时间或耗时无效",
            Self::Conflict => "目录发布版本冲突",
            Self::UnknownVersion => "目录版本不存在",
            Self::NotCurrentEndpoint => "端点不属于当前目录或不符合协议",
            Self::Storage(_) => "目录存储失败",
        })
    }
}

impl std::error::Error for CatalogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Revision(pub(crate) i64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotVersion(pub(crate) i64);

impl fmt::Display for SnapshotVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::str::FromStr for SnapshotVersion {
    type Err = CatalogError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value
            .parse::<i64>()
            .ok()
            .filter(|&v| v > 0)
            .map(Self)
            .ok_or(CatalogError::UnknownVersion)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CatalogHead {
    pub revision: Revision,
    pub version: Option<SnapshotVersion>,
    pub last_synced_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotInfo {
    pub version: SnapshotVersion,
    pub source_ref: String,
    pub content_sha256: String,
    pub synced_at: Timestamp,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EndpointUrls {
    pub ping_url: String,
    pub download_url: String,
    pub upload_url: String,
}

impl EndpointUrls {
    pub fn fingerprint(&self) -> String {
        let mut hash = Sha256::new();
        for url in [&self.ping_url, &self.download_url, &self.upload_url] {
            hash.update((url.len() as u64).to_be_bytes());
            hash.update(url);
        }
        hex_digest(hash.finalize().into())
    }

    pub fn supports_protocol(&self) -> bool {
        let urls = [&self.ping_url, &self.download_url, &self.upload_url];
        let mut origin = None;
        for (raw, path) in urls.into_iter().zip(["/hello", "/download", "/upload"]) {
            let Some(authority) = raw
                .strip_prefix("https://")
                .and_then(|s| s.strip_suffix(path))
            else {
                return false;
            };
            if authority.is_empty()
                || !authority
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
                || authority.ends_with(':')
            {
                return false;
            }
            let Ok(url) = Url::parse(raw) else {
                return false;
            };
            if !url.domain().is_some_and(is_dns_name) || url.path() != path || url.port() == Some(0)
            {
                return false;
            }
            let current = url.origin();
            if origin.as_ref().is_some_and(|first| first != &current) {
                return false;
            }
            origin = Some(current);
        }
        true
    }
}

fn is_dns_name(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CatalogNode {
    pub country_code: String,
    pub province: Option<String>,
    pub city: Option<String>,
    pub operator: Option<String>,
    pub urls: EndpointUrls,
}

impl CatalogNode {
    pub(crate) fn supports_admission(&self) -> bool {
        self.country_code == "CN"
            && self.urls.supports_protocol()
            && [&self.province, &self.city]
                .into_iter()
                .flatten()
                .all(|name| {
                    !["香港", "澳门", "台湾"]
                        .iter()
                        .any(|prefix| name.trim_start().starts_with(prefix))
                })
    }
}

#[derive(Debug)]
pub struct SyncSnapshot {
    pub(crate) content_sha256: String,
    pub(crate) source_ref: String,
    pub(crate) synced_at: Timestamp,
    pub(crate) nodes: BTreeMap<String, CatalogNode>,
}

impl SyncSnapshot {
    pub fn new(
        source_ref: String,
        source_bytes: &[u8],
        synced_at: Timestamp,
        nodes: impl IntoIterator<Item = (String, CatalogNode)>,
    ) -> Result<Self, CatalogError> {
        if source_ref.trim().is_empty() || source_ref.contains('\0') || source_bytes.is_empty() {
            return Err(CatalogError::InvalidSnapshot);
        }
        let mut indexed = BTreeMap::new();
        for (id, node) in nodes {
            if id.trim().is_empty() || id.trim() != id || id.contains('\0') {
                return Err(CatalogError::InvalidSnapshot);
            }
            if indexed.insert(id, node).is_some() {
                return Err(CatalogError::DuplicateNode);
            }
        }
        if indexed.is_empty() {
            return Err(CatalogError::InvalidSnapshot);
        }
        Ok(Self {
            content_sha256: hex_digest(Sha256::digest(source_bytes).into()),
            source_ref,
            synced_at,
            nodes: indexed,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogSnapshot {
    pub info: SnapshotInfo,
    pub nodes: BTreeMap<String, CatalogNode>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ApprovalEvidence {
    pub mainland_exit_ref: String,
    pub free_operator_permission_ref: String,
    pub max_probes_per_hour: u32,
    pub wechat_registration_ref: String,
    pub device_acceptance_ref: String,
    pub valid_until: Timestamp,
}

impl ApprovalEvidence {
    pub(crate) fn valid_at(&self, now: Timestamp) -> bool {
        self.valid_until > now
            && self.max_probes_per_hour > 0
            && [
                &self.mainland_exit_ref,
                &self.free_operator_permission_ref,
                &self.wechat_registration_ref,
                &self.device_acceptance_ref,
            ]
            .into_iter()
            .all(|v| !v.trim().is_empty() && !v.contains('\0'))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Suspension {
    Disabled,
    Revoked,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProbeTarget {
    pub(crate) app: AppId,
    pub(crate) revision: Revision,
    pub(crate) approval_revision: i64,
    pub(crate) node_id: String,
    pub(crate) urls: EndpointUrls,
    pub(crate) max_probes_per_hour: u32,
    pub(crate) last_observed_at: Option<Timestamp>,
}

impl ProbeTarget {
    pub fn node_id(&self) -> &str {
        &self.node_id
    }
    pub fn urls(&self) -> &EndpointUrls {
        &self.urls
    }
    pub const fn max_probes_per_hour(&self) -> u32 {
        self.max_probes_per_hour
    }
    pub const fn last_observed_at(&self) -> Option<Timestamp> {
        self.last_observed_at
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProbeResult {
    Success { latency_ms: i32 },
    Failure,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Observation {
    Recorded,
    Stale,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EligibleNode {
    pub node_id: String,
    pub node: CatalogNode,
    pub last_success_at: Timestamp,
    pub latency_ms: i32,
    pub successful_probes: i16,
    pub total_probes: i16,
}

impl EligibleNode {
    pub fn candidate_id(&self) -> String {
        format!("{SOURCE}:{}", self.node_id)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateSnapshot {
    pub snapshot: CatalogSnapshot,
    pub eligible: Vec<EligibleNode>,
}
