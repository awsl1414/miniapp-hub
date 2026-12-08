use std::time::Duration;

use reqwest::{Client, Request, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, timeout_at};

use super::{OutboundFailure, TokenError};
use crate::integrations::wechat::{ClientBuildError, WechatCredentials, http, valid_session_field};

/// 稳定版端点只接受 `force_refresh:false` 的固定 JSON 请求，失败原因不足以
/// 解释的 AppID 由调用方按需回退到普通端点。
const STABLE_ENDPOINT: &str = "https://api.weixin.qq.com/cgi-bin/stable_token";
/// 普通版端点用 GET 查询参数换取同一 `client_credential` 凭证。部分早期或
/// 特殊主体只支持这一路径，stable_token 返回 `40125` 并不等于秘密错误。
const PLAIN_ENDPOINT: &str = "https://api.weixin.qq.com/cgi-bin/token";
const MAX_RESPONSE_BYTES: usize = 8 * 1024;

pub(super) struct StableTokenClient {
    client: Client,
    endpoint: Url,
}

pub(super) struct PlainTokenClient {
    client: Client,
    endpoint: Url,
}

pub(super) struct IssuedToken {
    pub(super) token: String,
    pub(super) ttl: Duration,
}

impl StableTokenClient {
    pub(super) fn new() -> Result<Self, ClientBuildError> {
        Self::build(STABLE_ENDPOINT, true)
    }

    pub(super) fn loopback(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self::build(&format!("http://{addr}/cgi-bin/stable_token"), false).unwrap()
    }

    fn build(endpoint: &str, https_only: bool) -> Result<Self, ClientBuildError> {
        Ok(Self {
            client: http::client(https_only)?,
            endpoint: Url::parse(endpoint).map_err(|_| ClientBuildError)?,
        })
    }

    pub(super) async fn fetch(
        &self,
        credentials: &WechatCredentials,
        deadline: Instant,
    ) -> Result<IssuedToken, TokenError> {
        let body = serde_json::to_vec(&StableRequest {
            grant_type: "client_credential",
            appid: credentials.app_id(),
            secret: credentials.secret(),
            force_refresh: false,
        })
        .map_err(|_| TokenError::Configuration)?;
        let request = self
            .client
            .post(self.endpoint.clone())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .build()
            .map_err(|_| TokenError::Configuration)?;
        fetch_with(&self.client, request, deadline, decode_stable).await
    }

    #[cfg(test)]
    pub(super) fn outbound_fixture(&self) -> (&Client, Url) {
        (&self.client, self.endpoint.clone())
    }
}

impl PlainTokenClient {
    pub(super) fn new() -> Result<Self, ClientBuildError> {
        Self::build(PLAIN_ENDPOINT, true)
    }

    pub(super) fn loopback(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self::build(&format!("http://{addr}/cgi-bin/token"), false).unwrap()
    }

    fn build(endpoint: &str, https_only: bool) -> Result<Self, ClientBuildError> {
        Ok(Self {
            client: http::client(https_only)?,
            endpoint: Url::parse(endpoint).map_err(|_| ClientBuildError)?,
        })
    }

    pub(super) async fn fetch(
        &self,
        credentials: &WechatCredentials,
        deadline: Instant,
    ) -> Result<IssuedToken, TokenError> {
        // secret 只进查询串，不进请求体；固定端点保证不会泄露给任意主机。
        let request = self
            .client
            .get(self.endpoint.clone())
            .query(&[
                ("grant_type", "client_credential"),
                ("appid", credentials.app_id()),
                ("secret", credentials.secret()),
            ])
            .build()
            .map_err(|_| TokenError::Configuration)?;
        fetch_with(&self.client, request, deadline, decode_plain).await
    }

    #[cfg(test)]
    pub(super) fn outbound_fixture(&self) -> (&Client, Url) {
        (&self.client, self.endpoint.clone())
    }
}

async fn fetch_with(
    client: &Client,
    request: Request,
    deadline: Instant,
    decode: fn(&[u8]) -> Result<IssuedToken, TokenError>,
) -> Result<IssuedToken, TokenError> {
    let result = timeout_at(deadline, async {
        let response = send_once(client, request, deadline)
            .await
            .map_err(|failure| {
                if Instant::now() >= deadline || failure == OutboundFailure::UnknownTimeout {
                    TokenError::Timeout
                } else {
                    TokenError::Transport
                }
            })?;
        decode(&read_body(response).await?)
    })
    .await;
    if Instant::now() >= deadline {
        return Err(TokenError::Timeout);
    }
    result.map_err(|_| TokenError::Timeout)?
}

// 调用方必须使用禁止重定向及重试的客户端；响应能否证明拒绝由具体端点判断。
pub(super) async fn send_once(
    client: &Client,
    request: Request,
    deadline: Instant,
) -> Result<Response, OutboundFailure> {
    if Instant::now() >= deadline {
        return Err(OutboundFailure::NotSent);
    }
    let result = timeout_at(deadline, client.execute(request)).await;
    match result {
        Ok(Ok(response)) if Instant::now() < deadline => Ok(response),
        Ok(Err(error)) if error.is_builder() || error.is_connect() => Err(OutboundFailure::NotSent),
        Ok(Err(error)) if !error.is_timeout() && Instant::now() < deadline => {
            Err(OutboundFailure::Unknown)
        }
        _ => Err(OutboundFailure::UnknownTimeout),
    }
}

async fn read_body(response: Response) -> Result<Vec<u8>, TokenError> {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(TokenError::Throttled);
    }
    if status.is_server_error() {
        return Err(TokenError::Busy);
    }
    if !status.is_success() {
        return Err(TokenError::UnexpectedUpstream);
    }
    http::read_bounded(response, MAX_RESPONSE_BYTES)
        .await
        .map_err(|err| match err {
            http::BodyError::Limit => TokenError::Malformed,
            http::BodyError::Read(_) => TokenError::Transport,
        })
}

#[derive(Serialize)]
struct StableRequest<'a> {
    grant_type: &'static str,
    appid: &'a str,
    secret: &'a str,
    force_refresh: bool,
}

#[derive(Deserialize)]
struct WireResponse {
    #[serde(default)]
    errcode: i64,
    access_token: Option<String>,
    expires_in: Option<u64>,
}

fn decode_stable(body: &[u8]) -> Result<IssuedToken, TokenError> {
    decode(body, |errcode| match errcode {
        -1 => Some(TokenError::Busy),
        45011 => Some(TokenError::Throttled),
        45009 => Some(TokenError::DailyQuota),
        40001 | 40002 | 40013 | 40125 | 40164 | 41002 | 41004 | 43002 | 89503 | 89506 | 89507 => {
            Some(TokenError::Configuration)
        }
        _ => None,
    })
}

fn decode_plain(body: &[u8]) -> Result<IssuedToken, TokenError> {
    // 普通端点错误码集合与稳定端点不同（例如 40001 表示 AppSecret 错误），
    // 其余未知码保持上游错误，不推测具体原因。
    decode(body, |errcode| match errcode {
        -1 => Some(TokenError::Busy),
        45011 => Some(TokenError::Throttled),
        45009 => Some(TokenError::DailyQuota),
        40001 | 40002 | 40013 | 40125 | 41002 | 41004 => Some(TokenError::Configuration),
        _ => None,
    })
}

fn decode(
    body: &[u8],
    classify: impl FnOnce(i64) -> Option<TokenError>,
) -> Result<IssuedToken, TokenError> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(TokenError::Malformed);
    }
    let response: WireResponse = serde_json::from_slice(body).map_err(|_| TokenError::Malformed)?;
    match response.errcode {
        0 => {
            let token = response
                .access_token
                .filter(|v| valid_session_field(v))
                .ok_or(TokenError::Malformed)?;
            let ttl = response
                .expires_in
                .filter(|&ttl| ttl > 0)
                .ok_or(TokenError::Malformed)?;
            Ok(IssuedToken {
                token,
                ttl: Duration::from_secs(ttl),
            })
        }
        errcode => Err(classify(errcode).unwrap_or(TokenError::UnexpectedUpstream)),
    }
}
