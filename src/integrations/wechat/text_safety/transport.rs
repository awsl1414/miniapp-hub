use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use super::{ClientBuildError, Failure};
use crate::platform::content_safety::text::TextScene;

const ENDPOINT: &str = "https://api.weixin.qq.com/wxa/msg_sec_check";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

pub(super) struct TextClient {
    client: Client,
    endpoint: Url,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reply {
    Pass,
    Rejected,
    InvalidToken,
}

impl TextClient {
    pub(super) fn new() -> Result<Self, ClientBuildError> {
        Self::build(ENDPOINT, true)
    }

    #[cfg(test)]
    pub(super) fn loopback(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self::build(&format!("http://{addr}/wxa/msg_sec_check"), false).unwrap()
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

    pub(super) async fn check(
        &self,
        token: &str,
        open_id: &str,
        scene: TextScene,
        canonical_text: &str,
        deadline: Instant,
    ) -> Result<Reply, Failure> {
        let body = serde_json::to_vec(&WireRequest {
            version: 2,
            scene: match scene {
                TextScene::Profile => 1,
                TextScene::Reply => 2,
                TextScene::PostOrTopic => 3,
            },
            openid: open_id,
            content: canonical_text,
        })
        .map_err(|_| Failure::Input)?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Failure::Timeout);
        }
        let mut response = self
            .client
            .post(self.endpoint.clone())
            .query(&[("access_token", token)])
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .timeout(remaining)
            .send()
            .await
            .map_err(transport_failure)?;

        if response.status() != StatusCode::OK {
            return Err(Failure::Upstream);
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(Failure::Protocol);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport_failure)? {
            if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
                return Err(Failure::Protocol);
            }
            body.extend_from_slice(&chunk);
        }
        let result = decode(&body);
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        result
    }
}

fn transport_failure(error: reqwest::Error) -> Failure {
    if error.is_timeout() {
        Failure::Timeout
    } else {
        Failure::Transport
    }
}

#[derive(Serialize)]
struct WireRequest<'a> {
    version: u8,
    scene: u8,
    openid: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct WireResponse {
    errcode: i64,
    result: Option<WireResult>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireResult {
    Object { suggest: String },
}

fn decode(body: &[u8]) -> Result<Reply, Failure> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(Failure::Protocol);
    }
    let response: WireResponse = serde_json::from_slice(body).map_err(|_| Failure::Protocol)?;
    match (response.errcode, response.result) {
        (0, Some(WireResult::Object { suggest })) => match suggest.as_str() {
            "pass" => Ok(Reply::Pass),
            "risky" | "review" => Ok(Reply::Rejected),
            _ => Err(Failure::Protocol),
        },
        (0, _) | (_, Some(_)) => Err(Failure::Protocol),
        (40001 | 40014 | 42001, None) => Ok(Reply::InvalidToken),
        (61010, None) => Err(Failure::RecentVisit),
        _ => Err(Failure::Upstream),
    }
}
