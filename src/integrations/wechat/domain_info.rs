//! 微信小程序服务器域名配置只读接口 `getDomainInfo`。
//!
//! 官方文档（`POST /wxa/getwxadevinfo`，请求体 `{"action":"getserverdomain"}`）
//! 返回 `requestdomain`、`wsrequestdomain` 等栏目；候选对账只使用前两栏。
//! 只有结构完整且明确成功（`errcode = 0`）的响应才可用于发布事实：
//! 未知字段、缺栏、非对象或超限都按畸形处理，调用方据此保留既有证据。

use std::fmt;

use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, timeout_at};

use super::{ClientBuildError, http};

const ENDPOINT: &str = "https://api.weixin.qq.com/wxa/getwxadevinfo";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// 与候选对账相关的两栏原文。其余栏目仍由 `WireResponse` 严格解析，
/// 但不进入发布事实，也不做任何推断或补全。
#[derive(Debug, Eq, PartialEq)]
pub struct DomainInfo {
    pub requestdomain: Vec<String>,
    pub wsrequestdomain: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainInfoError {
    /// 端点明确拒绝所用凭证，调用方应反馈给稳定凭证缓存。
    RejectedToken,
    Throttled,
    Busy,
    Timeout,
    Transport,
    Malformed,
    UnexpectedUpstream,
}

impl fmt::Display for DomainInfoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RejectedToken => "微信拒绝域名查询凭证",
            Self::Throttled => "微信域名查询受限",
            Self::Busy => "微信域名查询服务暂不可用",
            Self::Timeout => "微信域名查询超时",
            Self::Transport => "微信域名查询传输失败",
            Self::Malformed => "微信域名查询响应不符合协议",
            Self::UnexpectedUpstream => "微信域名查询返回未知错误",
        })
    }
}

impl std::error::Error for DomainInfoError {}

pub struct WechatDomainInfo {
    client: Client,
    endpoint: Url,
}

impl WechatDomainInfo {
    pub fn new() -> Result<Self, ClientBuildError> {
        Self::build(ENDPOINT, true)
    }

    /// 仅测试装配使用：只接受回环地址，生产端点不可注入。
    #[allow(dead_code, reason = "回环端点只在测试装配里构造")]
    pub(crate) fn loopback(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self::build(&format!("http://{addr}/wxa/getwxadevinfo"), false).unwrap()
    }

    fn build(endpoint: &str, https_only: bool) -> Result<Self, ClientBuildError> {
        let client = http::client(https_only)?;
        Ok(Self {
            client,
            endpoint: Url::parse(endpoint).map_err(|_| ClientBuildError)?,
        })
    }

    pub async fn fetch(
        &self,
        token: &str,
        deadline: Instant,
    ) -> Result<DomainInfo, DomainInfoError> {
        if Instant::now() >= deadline {
            return Err(DomainInfoError::Timeout);
        }
        let body = serde_json::to_vec(&WireRequest {
            action: "getserverdomain",
        })
        .map_err(|_| DomainInfoError::Malformed)?;
        let request = self
            .client
            .post(self.endpoint.clone())
            .query(&[("access_token", token)])
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .build()
            .map_err(|_| DomainInfoError::Malformed)?;
        let result = timeout_at(deadline, async {
            let response = self
                .client
                .execute(request)
                .await
                .map_err(|_| DomainInfoError::Transport)?;
            let status = response.status();
            if status == StatusCode::TOO_MANY_REQUESTS {
                return Err(DomainInfoError::Throttled);
            }
            if status.is_server_error() {
                return Err(DomainInfoError::Busy);
            }
            if !status.is_success() {
                return Err(DomainInfoError::UnexpectedUpstream);
            }
            let body = http::read_bounded(response, MAX_RESPONSE_BYTES)
                .await
                .map_err(|err| match err {
                    http::BodyError::Limit => DomainInfoError::Malformed,
                    http::BodyError::Read(_) => DomainInfoError::Transport,
                })?;
            decode(&body)
        })
        .await;
        if Instant::now() >= deadline {
            return Err(DomainInfoError::Timeout);
        }
        result.map_err(|_| DomainInfoError::Timeout)?
    }
}

#[derive(Serialize)]
struct WireRequest<'a> {
    action: &'a str,
}

// 已知但与候选无关的栏目也按数组类型严格解析：类型变化说明上游协议变了，
// 不能静默忽略。下划线前缀表示这些值不参与业务，仅用于协议校验。
// 栏目在错误响应里可能整体缺席，所以先用 `Option` 接收，成功时再要求必须存在。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireResponse {
    #[serde(rename = "errcode")]
    _errcode: i64,
    #[serde(default, rename = "errmsg")]
    _errmsg: String,
    #[serde(default)]
    requestdomain: Option<Vec<String>>,
    #[serde(default)]
    wsrequestdomain: Option<Vec<String>>,
    #[serde(default, rename = "uploaddomain")]
    _uploaddomain: Option<Vec<String>>,
    #[serde(default, rename = "downloaddomain")]
    _downloaddomain: Option<Vec<String>>,
    #[serde(default, rename = "udpdomain")]
    _udpdomain: Option<Vec<String>>,
    #[serde(default, rename = "bizdomain")]
    _bizdomain: Option<Vec<String>>,
}

fn decode(body: &[u8]) -> Result<DomainInfo, DomainInfoError> {
    // Serde 的结构体派生不接受数组，但显式检查让错误归类不依赖派生实现细节。
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(DomainInfoError::Malformed);
    }
    // 先只取错误码：错误响应可能带文档未列的字段，严格结构只用于成功响应。
    // 否则凭证被拒会被误判成畸形，失去反馈给凭证缓存的机会。
    #[derive(Deserialize)]
    struct Envelope {
        errcode: i64,
    }
    let envelope: Envelope =
        serde_json::from_slice(body).map_err(|_| DomainInfoError::Malformed)?;
    match envelope.errcode {
        0 => {}
        40001 | 40014 | 42001 => return Err(DomainInfoError::RejectedToken),
        -1 => return Err(DomainInfoError::Busy),
        45009 | 45011 => return Err(DomainInfoError::Throttled),
        _ => return Err(DomainInfoError::UnexpectedUpstream),
    }
    let response: WireResponse =
        serde_json::from_slice(body).map_err(|_| DomainInfoError::Malformed)?;
    Ok(DomainInfo {
        requestdomain: response.requestdomain.ok_or(DomainInfoError::Malformed)?,
        wsrequestdomain: response.wsrequestdomain.ok_or(DomainInfoError::Malformed)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_requires_both_columns_and_rejects_unknown_fields() {
        let ok = br#"{"errcode":0,"errmsg":"ok","requestdomain":["https://a.example"],"wsrequestdomain":["wss://b.example"],"uploaddomain":[],"downloaddomain":[],"udpdomain":[],"bizdomain":[]}"#;
        assert_eq!(
            decode(ok).unwrap(),
            DomainInfo {
                requestdomain: vec!["https://a.example".into()],
                wsrequestdomain: vec!["wss://b.example".into()],
            }
        );
        for malformed in [
            &br#"{"errcode":0,"requestdomain":["https://a.example"]}"#[..],
            &br#"{"errcode":0,"wsrequestdomain":["wss://b.example"]}"#[..],
            &br#"{"errcode":0,"requestdomain":["https://a.example"],"wsrequestdomain":["wss://b.example"],"future":[]}"#[..],
            &br#"{"errcode":0,"requestdomain":"https://a.example","wsrequestdomain":[]}"#[..],
            &br#"["errcode",0]"#[..],
        ] {
            assert_eq!(decode(malformed), Err(DomainInfoError::Malformed));
        }
        assert_eq!(
            decode(br#"{"errcode":40001,"errmsg":"invalid credential"}"#),
            Err(DomainInfoError::RejectedToken)
        );
        // 错误响应可能带文档未列的字段或省略栏目；仍按错误码归类。
        assert_eq!(
            decode(br#"{"errcode":40001,"hint":"refresh token"}"#),
            Err(DomainInfoError::RejectedToken)
        );
        assert_eq!(
            decode(br#"{"errcode":45011,"errmsg":"api freq out of limit"}"#),
            Err(DomainInfoError::Throttled)
        );
        assert_eq!(
            decode(br#"{"errcode":-1,"errmsg":"system error"}"#),
            Err(DomainInfoError::Busy)
        );
    }
}
