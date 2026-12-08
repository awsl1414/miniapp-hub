use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use super::{
    ClientBuildError, MediaScene, NotSent, Rejection, ReviewUrl, Submission, TraceId, Uncertainty,
    WECHAT_VERSION,
};

const ENDPOINT: &str = "https://api.weixin.qq.com/wxa/media_check_async";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

pub(super) struct MediaClient {
    client: Client,
    endpoint: Url,
}

impl MediaClient {
    pub(super) fn new() -> Result<Self, ClientBuildError> {
        Self::build(ENDPOINT, true)
    }

    #[cfg(test)]
    pub(super) fn loopback(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self::build(&format!("http://{addr}/wxa/media_check_async"), false).unwrap()
    }

    fn build(endpoint: &str, https_only: bool) -> Result<Self, ClientBuildError> {
        let client = super::super::http::client(https_only)?;
        let endpoint = Url::parse(endpoint).map_err(|_| ClientBuildError)?;
        Ok(Self { client, endpoint })
    }

    pub(super) async fn submit_with_feedback(
        &self,
        token: &str,
        open_id: &str,
        scene: MediaScene,
        url: &ReviewUrl,
        deadline: Instant,
        reject_original: impl FnOnce(),
    ) -> Submission {
        let Ok(body) = serde_json::to_vec(&WireRequest {
            openid: open_id,
            scene: scene as u8,
            version: WECHAT_VERSION,
            media_type: 2,
            media_url: url.for_wechat_request(),
        }) else {
            return Submission::NotSent(NotSent::Encoding);
        };
        let budget = deadline.saturating_duration_since(Instant::now());
        if budget.is_zero() {
            return Submission::NotSent(NotSent::Deadline);
        }
        let reply = self.post_once(token, body, budget).await;
        if Instant::now() >= deadline {
            return Submission::Unknown(Uncertainty::Deadline);
        }
        match reply {
            Ok(Submission::Rejected(Rejection::Credential)) => {
                reject_original();
                Submission::Rejected(Rejection::Credential)
            }
            Ok(result) => result,
            Err(reason) => Submission::Unknown(reason),
        }
    }

    async fn post_once(
        &self,
        token: &str,
        body: Vec<u8>,
        budget: std::time::Duration,
    ) -> Result<Submission, Uncertainty> {
        let response = self
            .client
            .post(self.endpoint.clone())
            .query(&[("access_token", token)])
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .timeout(budget)
            .send()
            .await
            .map_err(transport_failure)?;
        if response.status() != StatusCode::OK {
            return Err(Uncertainty::HttpStatus);
        }
        use super::super::http::{BodyError, read_bounded};
        let bytes = read_bounded(response, MAX_RESPONSE_BYTES)
            .await
            .map_err(|err| match err {
                BodyError::Limit => Uncertainty::ResponseLimit,
                BodyError::Read(error) => transport_failure(error),
            })?;
        decode(&bytes)
    }
}

fn transport_failure(error: reqwest::Error) -> Uncertainty {
    if error.is_timeout() {
        Uncertainty::Deadline
    } else {
        Uncertainty::Transport
    }
}

#[derive(Serialize)]
struct WireRequest<'a> {
    openid: &'a str,
    scene: u8,
    version: u8,
    media_type: u8,
    media_url: &'a str,
}

#[derive(Deserialize)]
struct WireReply {
    errcode: i64,
    #[serde(default, rename = "errmsg", deserialize_with = "present")]
    _diagnostic: Option<String>,
    #[serde(default, deserialize_with = "present")]
    trace_id: Option<String>,
    #[serde(default, rename = "result", deserialize_with = "present")]
    unexpected_result: Option<serde::de::IgnoredAny>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

fn decode(bytes: &[u8]) -> Result<Submission, Uncertainty> {
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(Uncertainty::Protocol);
    }
    let reply: WireReply = serde_json::from_slice(bytes).map_err(|_| Uncertainty::Protocol)?;
    if reply.unexpected_result.is_some() {
        return Err(Uncertainty::Protocol);
    }
    match (reply.errcode, reply.trace_id) {
        (0, Some(trace)) => TraceId::parse(trace)
            .map(Submission::Accepted)
            .ok_or(Uncertainty::Protocol),
        (0, None) | (_, Some(_)) => Err(Uncertainty::Protocol),
        (40001 | 40014 | 42001, None) => Ok(Submission::Rejected(Rejection::Credential)),
        (40003 | 43104, None) => Ok(Submission::Rejected(Rejection::Identity)),
        (61010, None) => Ok(Submission::Rejected(Rejection::RecentVisit)),
        (44991 | 45009 | 87020, None) => Ok(Submission::Rejected(Rejection::Quota)),
        (40004, None) => Ok(Submission::Rejected(Rejection::MediaType)),
        _ => Err(Uncertainty::Upstream),
    }
}
