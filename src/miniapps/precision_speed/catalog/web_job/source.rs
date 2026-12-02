//! 网页接口的参数集与 HTTP 采集。

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue};
use sha2::{Digest, Sha256};
use url::Url;

use super::cipher;

/// 来源键同时用于批次账本和探测账本，换来源必须换键。
pub(crate) const SOURCE: &str = "speedtest.cn/nodes-api";

const ENDPOINT: &str = "https://nodes-api.speedtest.cn/";
const REFERER: &str = "https://www.speedtest.cn/";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// 接口只下发固定候选池，`page >= 2` 恒为空，因此不实现翻页。
///
/// 实测 `https` 与 `domainType` 联合生效：只带 `https=1` 或缺少 `domainType=2`
/// 时仍返回明文池（`https="0"`、IP 字面量、`http/ws` 端点），两者同时给出才
/// 返回 HTTPS 池（`https="1"`、DNS 主机、`https/wss` 端点）。两个参数集都落在
/// HTTPS 池，并集去重后覆盖当前全部 15 条。
///
/// 明文池参数（`{}`、只带 `limitNodePage`、`https=0`）不能与这里并存：同一
/// 节点 ID 在明文池与 HTTPS 池中的端点不同，并集会把整批判为冲突身份。
const PARAMETER_SETS: [(&str, &str); 2] = [
    ("domainType=2&https=1", r#"{"domainType":2,"https":1}"#),
    (
        "domainType=2&https=1&limitNodePage=1",
        r#"{"domainType":2,"https":1,"limitNodePage":1}"#,
    ),
];

pub(crate) struct ParameterSet {
    pub key: &'static str,
    pub params: &'static str,
}

pub(crate) fn parameter_sets() -> impl Iterator<Item = ParameterSet> {
    PARAMETER_SETS
        .into_iter()
        .map(|(key, params)| ParameterSet { key, params })
}

/// 单个参数集的采集结果。`digest` 覆盖原始响应字节，失败也留痕。
pub(crate) struct Response {
    pub digest: [u8; 32],
    pub nodes: Vec<serde_json::Value>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum FetchFailure {
    #[error("网页接口请求超时")]
    Timeout,
    #[error("网页接口不可达")]
    Transport,
    #[error("网页接口返回非 200")]
    Status,
    #[error("网页接口响应超过上限")]
    Oversized,
    #[error("网页接口响应无法解密")]
    Undecryptable,
    #[error("网页接口响应格式无效")]
    Malformed,
}

impl FetchFailure {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Transport => "transport",
            Self::Status => "status",
            Self::Oversized => "oversized",
            Self::Undecryptable => "undecryptable",
            Self::Malformed => "malformed",
        }
    }
}

/// 采集传输口。测试用合成实现覆盖超时、坏响应和明文池。
#[async_trait::async_trait]
pub(crate) trait Fetch: Send + Sync {
    async fn fetch(&self, set: &ParameterSet) -> Result<Response, FetchFailure>;
}

pub(crate) struct HttpFetch {
    client: reqwest::Client,
    endpoint: Url,
}

impl HttpFetch {
    pub(crate) fn new(timeout: Duration) -> Result<Self, FetchFailure> {
        let client = reqwest::Client::builder()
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
            .connect_timeout(timeout)
            .timeout(timeout)
            .build()
            .map_err(|_| FetchFailure::Transport)?;
        Ok(Self {
            client,
            endpoint: Url::parse(ENDPOINT).map_err(|_| FetchFailure::Transport)?,
        })
    }

    fn request_url(&self, params: &str) -> Result<Url, FetchFailure> {
        let encrypted =
            cipher::encrypt(params.as_bytes()).map_err(|_| FetchFailure::Undecryptable)?;
        let mut url = self.endpoint.clone();
        url.query_pairs_mut().append_pair("data", &encrypted);
        Ok(url)
    }

    fn headers() -> Result<HeaderMap, FetchFailure> {
        let mut headers = HeaderMap::new();
        headers.insert("ENCRYPT", HeaderValue::from_static("true"));
        headers.insert("Referer", HeaderValue::from_static(REFERER));
        Ok(headers)
    }
}

#[async_trait::async_trait]
impl Fetch for HttpFetch {
    async fn fetch(&self, set: &ParameterSet) -> Result<Response, FetchFailure> {
        let url = self.request_url(set.params)?;
        let mut response = self
            .client
            .get(url)
            .headers(Self::headers()?)
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    FetchFailure::Timeout
                } else {
                    FetchFailure::Transport
                }
            })?;
        if !response.status().is_success() {
            return Err(FetchFailure::Status);
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(FetchFailure::Oversized);
        }
        let mut raw = Vec::new();
        loop {
            let chunk = response
                .chunk()
                .await
                .map_err(|error| {
                    if error.is_timeout() {
                        FetchFailure::Timeout
                    } else {
                        FetchFailure::Transport
                    }
                })?
                .unwrap_or_default();
            if chunk.is_empty() {
                break;
            }
            if chunk.len() > MAX_RESPONSE_BYTES - raw.len() {
                return Err(FetchFailure::Oversized);
            }
            raw.extend_from_slice(&chunk);
        }
        let digest: [u8; 32] = Sha256::digest(&raw).into();
        let nodes = decode(&raw)?;
        Ok(Response { digest, nodes })
    }
}

/// 外层 `{"data": "<base64 密文>"}`，解密后 `{"data": [...], "meta": {...}}`。
/// 空数组是完整可信的空批；没有 `data` 数组只能判为格式无效。
pub(super) fn decode(raw: &[u8]) -> Result<Vec<serde_json::Value>, FetchFailure> {
    let outer: serde_json::Value =
        serde_json::from_slice(raw).map_err(|_| FetchFailure::Malformed)?;
    let encrypted = outer.get("data").and_then(|value| value.as_str());
    let plaintext = cipher::decrypt(encrypted.ok_or(FetchFailure::Malformed)?)
        .map_err(|_| FetchFailure::Undecryptable)?;
    let payload: serde_json::Value =
        serde_json::from_slice(&plaintext).map_err(|_| FetchFailure::Malformed)?;
    let nodes = payload
        .get("data")
        .and_then(|value| value.as_array())
        .ok_or(FetchFailure::Malformed)?;
    Ok(nodes.clone())
}
