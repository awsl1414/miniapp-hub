//! 网页接口节点的字段解析、身份校验与端点指纹。

use std::collections::BTreeMap;

use serde_json::Value;
use sha2::{Digest, Sha256};

const MAX_TEXT: usize = 80;
const MAX_URL: usize = 2048;

/// 采集层认可的节点。字段与网页接口一一对应，端点保留原文。
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct Member {
    pub id: String,
    pub host: String,
    pub province: Option<String>,
    pub city: Option<String>,
    pub operator: Option<String>,
    /// 节点自报坐标。网页接口给的是字符串（`"38.020000"`），部分节点缺失。
    ///
    /// 不用接口同一行里的 `distance`：那是服务端相对**它看到的请求来源**算的距离，
    /// 对具体用户无意义。读侧用这里的坐标自己算到用户省份的距离。
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub ver: Option<String>,
    pub ping_url: String,
    pub download_url: String,
    pub upload_url: String,
    pub socket_url: String,
    /// 端点指纹同时按十六进制落库；字节形式只用于同轮探测，读回时为零值。
    pub endpoint_fingerprint: String,
    #[serde(skip)]
    pub fingerprint: [u8; 32],
}

/// 节点不能进入目录的原因。节点仍在批次的报告计数里，只不进目录。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Exclusion {
    PlaintextTransport,
    UnsupportedVersion,
    MissingEndpoint,
    NonDnsHost,
    EndpointMismatch,
}

impl Exclusion {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::PlaintextTransport => "plaintext-transport",
            Self::UnsupportedVersion => "unsupported-version",
            Self::MissingEndpoint => "missing-endpoint",
            Self::NonDnsHost => "non-dns-host",
            Self::EndpointMismatch => "endpoint-mismatch",
        }
    }
}

/// 批次内部的节点级冲突。出现任一冲突时整批不可信，不能推进目录。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Conflict {
    InvalidNode,
    ConflictingIdentity,
}

impl Conflict {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::InvalidNode => "invalid-node",
            Self::ConflictingIdentity => "conflicting-identity",
        }
    }
}

#[derive(Default)]
pub(crate) struct Merged {
    pub members: Vec<Member>,
    pub reported: usize,
    pub duplicates: usize,
    pub exclusions: BTreeMap<&'static str, usize>,
    pub conflict: Option<Conflict>,
}

#[derive(Debug)]
struct Node {
    id: String,
    host: Option<String>,
    province: Option<String>,
    city: Option<String>,
    operator: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    ver: Option<String>,
    ping: Option<String>,
    download: Option<String>,
    upload: Option<String>,
    socket: Option<String>,
}

impl Node {
    fn parse(raw: &Value) -> Option<Self> {
        let object = raw.as_object()?;
        let id = object.get("id")?.as_str()?.to_owned();
        if id.is_empty() || id.len() > MAX_TEXT || !id.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        let (lat, lon) = coordinates(object);
        Some(Self {
            id,
            host: text(object, "host"),
            province: text(object, "province"),
            city: text(object, "city"),
            operator: text(object, "operator"),
            lat,
            lon,
            ver: text(object, "ver"),
            ping: text(object, "pingUrl"),
            download: text(object, "downloadUrl"),
            upload: text(object, "uploadUrl"),
            socket: text(object, "websocketUrl"),
        })
    }

    fn fingerprint(&self) -> Option<[u8; 32]> {
        let mut hash = Sha256::new();
        for url in [
            self.ping.as_deref()?,
            self.download.as_deref()?,
            self.upload.as_deref()?,
            self.socket.as_deref()?,
        ] {
            hash.update((url.len() as u64).to_be_bytes());
            hash.update(url.as_bytes());
        }
        Some(hash.finalize().into())
    }

    fn exclusion(&self, https_flag: Option<&Value>) -> Option<Exclusion> {
        // 接口用字符串标记 HTTPS 节点；明文池不能进入目录，也不做协议降级。
        if https_flag.and_then(Value::as_str) != Some("1") {
            return Some(Exclusion::PlaintextTransport);
        }
        let (ping, download, upload, socket) = (
            self.ping.as_deref(),
            self.download.as_deref(),
            self.upload.as_deref(),
            self.socket.as_deref(),
        );
        let (Some(ping), Some(download), Some(upload), Some(socket)) =
            (ping, download, upload, socket)
        else {
            return Some(Exclusion::MissingEndpoint);
        };
        if ![
            valid_url(ping, "https"),
            valid_url(download, "https"),
            valid_url(upload, "https"),
            valid_url(socket, "wss"),
        ]
        .into_iter()
        .all(|ok| ok)
        {
            return Some(Exclusion::PlaintextTransport);
        }
        let Some((host, port)) = self.host.as_deref().and_then(host_and_port) else {
            return Some(Exclusion::NonDnsHost);
        };
        if ![ping, download, upload, socket]
            .into_iter()
            .all(|url| same_authority(url, &host, port))
        {
            return Some(Exclusion::EndpointMismatch);
        }
        if self.ver.as_deref() != Some("2") {
            return Some(Exclusion::UnsupportedVersion);
        }
        None
    }
}

fn text(object: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    let value = object.get(key)?.as_str()?;
    (!value.is_empty() && value.len() <= MAX_TEXT).then(|| value.to_owned())
}

/// 坐标成对使用：任一缺失、越界或不是数字就整对丢弃。
///
/// 拿半个坐标算距离会得到看似合理的错值（例如纬度丢了、经度仍在），
/// 比没有距离更糟；坐标只是排序的加分项，丢弃不影响准入。
fn coordinates(object: &serde_json::Map<String, Value>) -> (Option<f64>, Option<f64>) {
    match (
        coordinate(object, "lat", 90.0),
        coordinate(object, "lon", 180.0),
    ) {
        (Some(lat), Some(lon)) => (Some(lat), Some(lon)),
        _ => (None, None),
    }
}

/// 坐标：接口现在给字符串，数字同样接受。只接受有限值且在合法范围内，
/// 其他情况一律当作“没有坐标”。
fn coordinate(object: &serde_json::Map<String, Value>, key: &str, bound: f64) -> Option<f64> {
    let value = match object.get(key)? {
        Value::String(raw) => raw.trim().parse::<f64>().ok()?,
        Value::Number(raw) => raw.as_f64()?,
        _ => return None,
    };
    (value.is_finite() && (-bound..=bound).contains(&value)).then_some(value)
}

fn valid_url(raw: &str, scheme: &str) -> bool {
    if raw.len() > MAX_URL || !raw.bytes().all(|b| b.is_ascii_graphic()) {
        return false;
    }
    let Some(rest) = raw.strip_prefix(scheme) else {
        return false;
    };
    rest.starts_with("://")
        && url::Url::parse(raw).is_ok_and(|url| url.scheme() == scheme && url.host().is_some())
}

/// 主机必须是可写进微信配置的 DNS 名，不能是 IP；
/// IP 字面量看着像多标签 DNS 名，必须显式排除。
fn host_and_port(raw: &str) -> Option<(String, u16)> {
    let (host, port) = raw.split_once(':')?;
    if !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port: u16 = port.parse().ok()?;
    if port == 0 || !dns_name(host) {
        return None;
    }
    Some((host.to_ascii_lowercase(), port))
}

fn dns_name(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && !host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn same_authority(raw: &str, host: &str, port: u16) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    url.host_str()
        .is_some_and(|actual| actual.eq_ignore_ascii_case(host))
        && url.port_or_known_default() == Some(port)
}

/// 按稳定节点 ID 合并参数集并集，再按端点指纹去重。
///
/// 同一 ID 出现不同端点说明来源身份已不可合并，整批按冲突处理；
/// 不同 ID 指向同一端点只保留 ID 最小的一条，避免重复占用探测名额。
pub(crate) fn merge<'a>(responses: impl IntoIterator<Item = &'a [Value]>) -> Merged {
    let mut merged = Merged::default();
    let mut identities: BTreeMap<String, [u8; 32]> = BTreeMap::new();
    let mut eligible: Vec<(Member, [u8; 32])> = Vec::new();
    for response in responses {
        for raw in response {
            merged.reported += 1;
            let Some(node) = Node::parse(raw) else {
                merged.conflict = merged.conflict.or(Some(Conflict::InvalidNode));
                continue;
            };
            let Some(fingerprint) = node.fingerprint() else {
                // 字段不全只能说明该节点不可用，不构成来源冲突。
                *merged
                    .exclusions
                    .entry(Exclusion::MissingEndpoint.as_str())
                    .or_default() += 1;
                continue;
            };
            match identities.get(&node.id) {
                Some(known) if *known != fingerprint => {
                    merged.conflict = merged.conflict.or(Some(Conflict::ConflictingIdentity));
                    continue;
                }
                Some(_) => {
                    merged.duplicates += 1;
                    continue;
                }
                None => {
                    identities.insert(node.id.clone(), fingerprint);
                }
            }
            if let Some(exclusion) = node.exclusion(raw.get("https")) {
                *merged.exclusions.entry(exclusion.as_str()).or_default() += 1;
                continue;
            }
            eligible.push((node.into_member(fingerprint), fingerprint));
        }
    }
    let mut by_endpoint: BTreeMap<[u8; 32], Member> = BTreeMap::new();
    for (member, fingerprint) in eligible {
        if by_endpoint
            .get(&fingerprint)
            .is_some_and(|previous| previous.id < member.id)
        {
            merged.duplicates += 1;
            continue;
        }
        if by_endpoint.insert(fingerprint, member).is_some() {
            merged.duplicates += 1;
        }
    }
    merged.members = by_endpoint.into_values().collect();
    merged
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

impl Node {
    fn into_member(self, fingerprint: [u8; 32]) -> Member {
        Member {
            id: self.id,
            host: self.host.unwrap_or_default(),
            province: self.province,
            city: self.city,
            operator: self.operator,
            lat: self.lat,
            lon: self.lon,
            ver: self.ver,
            ping_url: self.ping.unwrap_or_default(),
            download_url: self.download.unwrap_or_default(),
            upload_url: self.upload.unwrap_or_default(),
            socket_url: self.socket.unwrap_or_default(),
            endpoint_fingerprint: hex(&fingerprint),
            fingerprint,
        }
    }
}
