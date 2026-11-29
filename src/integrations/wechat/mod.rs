//! 微信服务端接口适配。

use std::{env, error::Error, fmt, time::Duration};

use async_trait::async_trait;
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;
use tokio::time::{Instant, timeout};

pub mod access_token;
pub mod callback;
pub mod customer_service_events;
pub mod text_safety;

pub const DEFAULT_EXCHANGE_TIMEOUT: Duration = Duration::from_secs(2);
const CODE_SESSION_ENDPOINT: &str = "https://api.weixin.qq.com/sns/jscode2session";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub struct WechatCredentials {
    app_id: String,
    secret: String,
}

impl WechatCredentials {
    pub fn new(app_id: String, secret: String) -> Self {
        Self { app_id, secret }
    }

    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    pub fn secret(&self) -> &str {
        &self.secret
    }
}

impl fmt::Debug for WechatCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WechatCredentials").finish_non_exhaustive()
    }
}

pub trait SecretReader: Send + Sync {
    fn read(&self, name: &str) -> Result<String, SecretReadError>;
}

pub struct EnvSecretReader;

impl SecretReader for EnvSecretReader {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        env::var(name).map_err(|_| SecretReadError)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretReadError;

impl fmt::Display for SecretReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("无法读取微信应用秘密")
    }
}

impl Error for SecretReadError {}

#[derive(PartialEq, Eq)]
pub struct CodeSession {
    open_id: String,
}

impl CodeSession {
    pub fn new(open_id: String) -> Result<Self, ExchangeError> {
        if !valid_session_field(&open_id) {
            return Err(ExchangeError::Malformed);
        }
        Ok(Self { open_id })
    }

    pub fn open_id(&self) -> &str {
        &self.open_id
    }
}

impl fmt::Debug for CodeSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodeSession").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExchangeError {
    InvalidCode,
    Blocked,
    Throttled,
    Busy,
    Timeout,
    Transport,
    Malformed,
    UnexpectedUpstream,
}

impl fmt::Display for ExchangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidCode => "微信登录码无效",
            Self::Blocked => "微信拒绝登录",
            Self::Throttled => "微信兑换受限",
            Self::Busy => "微信服务暂不可用",
            Self::Timeout => "微信兑换超时",
            Self::Transport => "微信兑换传输失败",
            Self::Malformed => "微信兑换响应不符合协议",
            Self::UnexpectedUpstream => "微信兑换返回未知错误",
        };
        f.write_str(message)
    }
}

impl Error for ExchangeError {}

#[async_trait]
pub trait CodeSessionExchange: Send + Sync {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> Result<CodeSession, ExchangeError>;
}

pub struct WechatClient {
    client: Client,
    endpoint: Url,
    budget: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientBuildError;

impl fmt::Display for ClientBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("无法初始化微信兑换客户端")
    }
}

impl Error for ClientBuildError {}

impl WechatClient {
    pub fn new(budget: Duration) -> Result<Self, ClientBuildError> {
        Self::build(CODE_SESSION_ENDPOINT, budget, true)
    }

    fn build(endpoint: &str, budget: Duration, https_only: bool) -> Result<Self, ClientBuildError> {
        let endpoint = Url::parse(endpoint).map_err(|_| ClientBuildError)?;
        let client = Client::builder()
            .tls_backend_rustls()
            .https_only(https_only)
            // 不使用 HTTP/2 等协议的重发机制；池只复用尚可发送请求的连接。
            .http1_only()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| ClientBuildError)?;
        Ok(Self {
            client,
            endpoint,
            budget,
        })
    }

    async fn exchange_once(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> Result<CodeSession, ExchangeError> {
        let mut response = self
            .client
            .get(self.endpoint.clone())
            .query(&[
                ("appid", credentials.app_id()),
                ("secret", credentials.secret()),
                ("js_code", code),
                ("grant_type", "authorization_code"),
            ])
            .send()
            .await
            .map_err(|_| ExchangeError::Transport)?;

        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(ExchangeError::Throttled);
        }
        if status.is_server_error() {
            return Err(ExchangeError::Busy);
        }
        if !status.is_success() {
            return Err(ExchangeError::UnexpectedUpstream);
        }

        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(ExchangeError::Malformed);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| ExchangeError::Transport)?
        {
            if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
                return Err(ExchangeError::Malformed);
            }
            body.extend_from_slice(&chunk);
        }
        decode_response(&body)
    }
}

#[async_trait]
impl CodeSessionExchange for WechatClient {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> Result<CodeSession, ExchangeError> {
        let start = Instant::now();
        let result = timeout(self.budget, self.exchange_once(credentials, code)).await;
        // JSON 解析不让出执行权，不能仅依赖异步定时器判定总预算。
        if start.elapsed() >= self.budget {
            return Err(ExchangeError::Timeout);
        }
        result.map_err(|_| ExchangeError::Timeout)?
    }
}

#[derive(Deserialize)]
struct WireResponse {
    #[serde(default)]
    errcode: i64,
    #[serde(default)]
    openid: String,
    #[serde(default)]
    session_key: String,
}

fn decode_response(body: &[u8]) -> Result<CodeSession, ExchangeError> {
    // Serde 也能从数组反序列化结构体，但微信的协议只接受对象。
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(ExchangeError::Malformed);
    }
    let response: WireResponse =
        serde_json::from_slice(body).map_err(|_| ExchangeError::Malformed)?;
    match response.errcode {
        0 => {
            if !valid_session_field(&response.session_key) {
                return Err(ExchangeError::Malformed);
            }
            CodeSession::new(response.openid)
        }
        40029 => Err(ExchangeError::InvalidCode),
        40226 => Err(ExchangeError::Blocked),
        45011 => Err(ExchangeError::Throttled),
        -1 => Err(ExchangeError::Busy),
        _ => Err(ExchangeError::UnexpectedUpstream),
    }
}

fn valid_session_field(value: &str) -> bool {
    !value.is_empty()
        && !value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

#[cfg(test)]
mod tests;
