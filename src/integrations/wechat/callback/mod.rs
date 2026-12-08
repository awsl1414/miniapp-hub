use std::fmt;

use serde::Deserialize;

mod dispatch;
mod query;
mod security;
mod strict_json;

pub use dispatch::{CallbackConsumer, CallbackHandlers, CallbackOutcome, Callbacks};
pub(crate) use dispatch::{DispatchOutcome, now_seconds};

#[cfg(test)]
mod tests;

pub const MAX_BODY_BYTES: usize = 64 * 1024;
pub const MAX_QUERY_BYTES: usize = 4 * 1024;
const MAX_ID_BYTES: usize = 128;
const MAX_KIND_BYTES: usize = 128;
pub(crate) const MAX_FUTURE_SKEW_SECONDS: u64 = 300;

pub struct CallbackVerifier<App> {
    app: App,
    wechat_app_id: String,
    security: security::Security,
}

impl<App: Copy> CallbackVerifier<App> {
    /// 装配时从同一已启用绑定取得应用标识和 AppID，不能从请求中取值。
    pub fn new(
        app: App,
        wechat_app_id: &str,
        token: &str,
        encoding_aes_key: &str,
    ) -> Result<Self, ConfigError> {
        check_identifier(wechat_app_id, MAX_ID_BYTES).map_err(|_| ConfigError::AppId)?;
        Ok(Self {
            app,
            wechat_app_id: wechat_app_id.to_owned(),
            security: security::Security::new(token, encoding_aes_key)?,
        })
    }

    pub fn verify_get(
        &self,
        raw_query: &str,
        now_seconds: u64,
    ) -> Result<Challenge, CallbackError> {
        let query = query::get(raw_query, now_seconds)?;
        self.security.verify(query.signed, None)?;
        Ok(Challenge(query.echo.into_bytes()))
    }

    pub fn verify_post(
        &self,
        raw_query: &str,
        body: &[u8],
        now_seconds: u64,
    ) -> Result<VerifiedCallback<App>, CallbackError> {
        let signed = query::post(raw_query, now_seconds)?;
        let envelope: Envelope = strict_json::parse(body, MAX_BODY_BYTES)?;
        if envelope.encrypt.is_empty() {
            return Err(CallbackError::Malformed);
        }
        if let Some(account) = &envelope.to_user_name {
            check_identifier(account, MAX_ID_BYTES)?;
        }
        let signed_seconds = signed.seconds;
        self.security.verify(signed, Some(&envelope.encrypt))?;
        let payload = self
            .security
            .decrypt(&envelope.encrypt, &self.wechat_app_id)?;
        let event: EventFields = strict_json::parse(&payload, strict_json::MAX_STRING_BYTES)?;
        check_identifier(&event.message_type, MAX_KIND_BYTES)?;
        check_identifier(&event.to_user_name, MAX_ID_BYTES)?;
        if let Some(name) = &event.event_type {
            check_identifier(name, MAX_KIND_BYTES)?;
        }
        if (event.message_type == "event") != event.event_type.is_some() {
            return Err(CallbackError::Malformed);
        }
        if let Some(app_id) = &event.app_id {
            check_identifier(app_id, MAX_ID_BYTES)?;
            if app_id != &self.wechat_app_id {
                return Err(CallbackError::Forbidden);
            }
        } else if event.event_type.as_deref() == Some("wxa_media_check") {
            return Err(CallbackError::Malformed);
        }
        Ok(VerifiedCallback {
            app: self.app,
            signed_seconds,
            received_seconds: now_seconds,
            message_type: event.message_type,
            event_type: event.event_type,
            payload,
        })
    }
}

pub struct Challenge(Vec<u8>);

impl Challenge {
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

pub struct VerifiedCallback<App> {
    app: App,
    signed_seconds: u64,
    received_seconds: u64,
    message_type: String,
    event_type: Option<String>,
    payload: Vec<u8>,
}

impl<App: Copy> VerifiedCallback<App> {
    pub const fn app(&self) -> App {
        self.app
    }

    pub(crate) const fn verified_times(&self) -> (u64, u64) {
        (self.signed_seconds, self.received_seconds)
    }

    pub fn kind(&self) -> (&str, Option<&str>) {
        (&self.message_type, self.event_type.as_deref())
    }

    /// 保留 JSON 原字节，消费者可按端点合同无损读取消息 ID；不得记录负载。
    pub fn payload_json(&self) -> &[u8] {
        &self.payload
    }
}

impl<App> fmt::Debug for VerifiedCallback<App> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("VerifiedCallback([REDACTED])")
    }
}

impl<App> fmt::Debug for CallbackVerifier<App> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CallbackVerifier([REDACTED])")
    }
}

impl fmt::Debug for Challenge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Challenge([REDACTED])")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallbackError {
    Malformed,
    Forbidden,
    LimitExceeded,
}

impl fmt::Display for CallbackError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Malformed => "微信回调格式无效",
            Self::Forbidden => "微信回调验证失败",
            Self::LimitExceeded => "微信回调超过解析上限",
        })
    }
}

impl std::error::Error for CallbackError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    AppId,
    Token,
    EncodingAesKey,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::AppId => "微信回调应用 AppID 无效",
            Self::Token => "微信回调 Token 无效",
            Self::EncodingAesKey => "微信回调 EncodingAESKey 无效",
        })
    }
}

impl std::error::Error for ConfigError {}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = WechatCallbackEnvelope)]
pub(crate) struct Envelope {
    #[serde(rename = "Encrypt")]
    #[schema(min_length = 1)]
    encrypt: String,
    #[serde(rename = "ToUserName", default, deserialize_with = "present_string")]
    #[schema(value_type = String, required = false, min_length = 1, max_length = 128)]
    to_user_name: Option<String>,
}

#[derive(Deserialize)]
struct EventFields {
    #[serde(rename = "MsgType")]
    message_type: String,
    #[serde(rename = "Event", default, deserialize_with = "present_string")]
    event_type: Option<String>,
    // 原始账号不等于 AppID；客服卡片的 AppId 也是业务字段。
    #[serde(rename = "ToUserName")]
    to_user_name: String,
    #[serde(rename = "appid", default, deserialize_with = "present_string")]
    app_id: Option<String>,
}

fn present_string<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    String::deserialize(de).map(Some)
}

fn check_identifier(value: &str, max_bytes: usize) -> Result<(), CallbackError> {
    if value.len() > max_bytes {
        return Err(CallbackError::LimitExceeded);
    }
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(CallbackError::Malformed);
    }
    Ok(())
}
