use std::time::Duration;

use reqwest::{Client, Request, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, timeout_at};

use super::{OutboundFailure, TokenError};
use crate::integrations::wechat::{ClientBuildError, WechatCredentials, valid_session_field};

const ENDPOINT: &str = "https://api.weixin.qq.com/cgi-bin/stable_token";
const MAX_RESPONSE_BYTES: usize = 8 * 1024;

pub(super) struct StableTokenClient {
    client: Client,
    endpoint: Url,
}

pub(super) struct StableToken {
    pub(super) token: String,
    pub(super) ttl: Duration,
}

impl StableTokenClient {
    pub(super) fn new() -> Result<Self, ClientBuildError> {
        Self::build(ENDPOINT, true)
    }

    #[cfg(test)]
    pub(super) fn loopback(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self::build(&format!("http://{addr}/cgi-bin/stable_token"), false).unwrap()
    }

    fn build(endpoint: &str, https_only: bool) -> Result<Self, ClientBuildError> {
        let client = Client::builder()
            .tls_backend_rustls()
            .https_only(https_only)
            .http1_only()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| ClientBuildError)?;
        Ok(Self {
            client,
            endpoint: Url::parse(endpoint).map_err(|_| ClientBuildError)?,
        })
    }

    pub(super) async fn fetch(
        &self,
        credentials: &WechatCredentials,
        deadline: Instant,
    ) -> Result<StableToken, TokenError> {
        let body = serde_json::to_vec(&WireRequest {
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

        let result = timeout_at(deadline, async {
            let response = send_once(&self.client, request, deadline)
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

    #[cfg(test)]
    pub(super) fn outbound_fixture(&self) -> (&Client, Url) {
        (&self.client, self.endpoint.clone())
    }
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

async fn read_body(mut response: Response) -> Result<Vec<u8>, TokenError> {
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
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(TokenError::Malformed);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| TokenError::Transport)? {
        if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
            return Err(TokenError::Malformed);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[derive(Serialize)]
struct WireRequest<'a> {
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

fn decode(body: &[u8]) -> Result<StableToken, TokenError> {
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
            Ok(StableToken {
                token,
                ttl: Duration::from_secs(ttl),
            })
        }
        -1 => Err(TokenError::Busy),
        45011 => Err(TokenError::Throttled),
        45009 => Err(TokenError::DailyQuota),
        40001 | 40002 | 40013 | 40125 | 40164 | 41002 | 41004 | 43002 | 89503 | 89506 | 89507 => {
            Err(TokenError::Configuration)
        }
        _ => Err(TokenError::UnexpectedUpstream),
    }
}
