use std::{fmt, num::NonZeroU64};

use serde::Deserialize;

use crate::platform::{applications::AppId, customer_service::inbox::CustomerText};

use super::callback::VerifiedCallback;

pub const TEXT_CALLBACK_KIND: (&str, Option<&str>) = ("text", None);
const MAX_OPEN_ID_BYTES: usize = 128;
const MAX_CONTENT_BYTES: usize = 4 * 1024;
// 保留可作为四位年份 UTC 时间存储的范围，不在协议层判定回复时效。
const MAX_CREATE_TIME_SECONDS: u64 = 253_402_300_799;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    Malformed,
    LimitExceeded,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Malformed => "微信客服文本格式无效",
            Self::LimitExceeded => "微信客服文本字段超过上限",
        })
    }
}

impl std::error::Error for ParseError {}

/// 接收字段不授予回复资格；是否确认非文本由回调登记决定。
pub fn parse_text(event: VerifiedCallback<AppId>) -> Result<CustomerText, ParseError> {
    if event.kind() != TEXT_CALLBACK_KIND {
        return Err(ParseError::Malformed);
    }
    let fields: TextFields =
        serde_json::from_slice(event.payload_json()).map_err(|_| ParseError::Malformed)?;
    fields.into_text(event.app(), event.verified_times())
}

#[derive(Deserialize)]
struct TextFields {
    #[serde(rename = "FromUserName")]
    sender: String,
    #[serde(rename = "MsgId")]
    message_id: NonZeroU64,
    #[serde(rename = "CreateTime")]
    created_at_seconds: u64,
    #[serde(rename = "Content")]
    content: String,
}

impl TextFields {
    fn into_text(self, app: AppId, verified_times: (u64, u64)) -> Result<CustomerText, ParseError> {
        if self.sender.len() > MAX_OPEN_ID_BYTES || self.content.len() > MAX_CONTENT_BYTES {
            return Err(ParseError::LimitExceeded);
        }
        if self.sender.is_empty()
            || !self.sender.bytes().all(|byte| byte.is_ascii_graphic())
            || self.created_at_seconds == 0
            || self.created_at_seconds > MAX_CREATE_TIME_SECONDS
            || self.content.trim().is_empty()
            || self
                .content
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        {
            return Err(ParseError::Malformed);
        }
        Ok(CustomerText::from_validated_fields(
            app,
            self.sender,
            self.message_id,
            self.created_at_seconds,
            verified_times,
            self.content,
        ))
    }
}

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_customer_service_k1/events.rs"]
mod tests;
