use std::{fmt, time::Duration};

use reqwest::{Client, Response, Url, header};
use serde::Serialize;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_REQUEST_BYTES: usize = 4 * 1024;
pub(super) const MAX_RESPONSE_BYTES: usize = 16 * 1024;

pub(crate) struct NotificationText<'a> {
    pub(crate) title: &'a str,
    pub(crate) body: &'a str,
}

impl fmt::Debug for NotificationText<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NotificationText").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub(crate) enum DeliveryOutcome {
    Accepted,
    Rejected,
    NotSent,
    RateLimited { retry_after: Option<Duration> },
    Unknown(UnknownReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnknownReason {
    Timeout,
    Transport,
    UnexpectedStatus,
    InvalidResponse,
    ResponseTooLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SetupError {
    #[error("通知目标配置无效")]
    InvalidTarget,
    #[error("无法初始化通知 HTTP 客户端")]
    Client,
}

pub(super) fn client() -> Result<Client, SetupError> {
    build_client(true, TOTAL_TIMEOUT)
}

fn build_client(https_only: bool, timeout: Duration) -> Result<Client, SetupError> {
    Client::builder()
        .tls_backend_rustls()
        .https_only(https_only)
        .http1_only()
        // Hyper 可在复用连接遇到取消时重新发起请求；通知不复用空闲连接。
        .pool_max_idle_per_host(0)
        .connection_verbose(false)
        .no_proxy()
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(timeout)
        .build()
        .map_err(|_| SetupError::Client)
}

#[cfg(test)]
pub(super) fn loopback_client(timeout: Duration) -> Client {
    build_client(false, timeout).unwrap()
}

pub(super) async fn post_json(
    client: &Client,
    endpoint: &Url,
    payload: &impl Serialize,
) -> Result<Response, DeliveryOutcome> {
    let body = serde_json::to_vec(payload).map_err(|_| DeliveryOutcome::NotSent)?;
    if body.len() > MAX_REQUEST_BYTES {
        return Err(DeliveryOutcome::NotSent);
    }
    client
        .post(endpoint.clone())
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT_ENCODING, "identity")
        .body(body)
        .send()
        .await
        .map_err(|error| {
            if error.is_builder() || error.is_connect() {
                DeliveryOutcome::NotSent
            } else {
                transport_error(error)
            }
        })
}

fn transport_error(err: reqwest::Error) -> DeliveryOutcome {
    DeliveryOutcome::Unknown(if err.is_timeout() {
        UnknownReason::Timeout
    } else {
        UnknownReason::Transport
    })
}

pub(super) fn retry_after_header(response: &Response) -> Option<Duration> {
    let mut values = response.headers().get_all(header::RETRY_AFTER).iter();
    let value = values.next()?.to_str().ok()?;
    if values.next().is_some() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value
        .parse()
        .ok()
        .filter(|&seconds| seconds > 0)
        .map(Duration::from_secs)
}

pub(super) async fn read_bounded(mut response: Response) -> Result<Vec<u8>, DeliveryOutcome> {
    if response
        .headers()
        .get_all(header::CONTENT_ENCODING)
        .iter()
        .any(|value| !value.as_bytes().eq_ignore_ascii_case(b"identity"))
    {
        return Err(DeliveryOutcome::Unknown(UnknownReason::InvalidResponse));
    }
    let too_large = DeliveryOutcome::Unknown(UnknownReason::ResponseTooLarge);
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(too_large);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
        if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
            return Err(too_large);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub(super) fn looks_like_json(body: &[u8]) -> bool {
    matches!(
        body.iter().find(|b| !b.is_ascii_whitespace()),
        Some(b'{' | b'[')
    )
}

pub(super) fn known_negative(code: u16) -> bool {
    matches!(code, 400 | 401 | 403 | 404 | 429)
}

pub(super) fn negative(code: u16, retry_after: Option<Duration>) -> DeliveryOutcome {
    if code == 429 {
        DeliveryOutcome::RateLimited { retry_after }
    } else {
        DeliveryOutcome::Rejected
    }
}

pub(super) fn decode_object<T: serde::de::DeserializeOwned>(body: &[u8]) -> Option<T> {
    if body
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace())
        != Some(b'{')
    {
        return None;
    }
    serde_json::from_slice(body).ok()
}

#[cfg(test)]
#[path = "http_mock.rs"]
pub(super) mod mock;

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
