use std::{fmt, num::NonZeroU64};

use serde::Deserialize;

use crate::platform::applications::AppId;

use super::callback::VerifiedCallback;

pub const TEXT_CALLBACK_KIND: (&str, Option<&str>) = ("text", None);
const MAX_OPEN_ID_BYTES: usize = 128;
const MAX_CONTENT_BYTES: usize = 4 * 1024;
// 保留可作为四位年份 UTC 时间存储的范围，不在协议层判定回复时效。
const MAX_CREATE_TIME_SECONDS: u64 = 253_402_300_799;

#[derive(Debug)]
pub enum CustomerServiceEvent {
    Text(CustomerText),
    NonText(NonTextKind),
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NonTextKind {
    EnterSession,
    Image,
    MiniappCard,
}

pub struct CustomerText {
    sender: CustomerSender,
    message_id: NonZeroU64,
    created_at_seconds: u64,
    verified_times: (u64, u64),
    content: String,
}

impl CustomerText {
    #[must_use]
    pub const fn inbox_key(&self) -> (AppId, NonZeroU64) {
        (self.sender.app(), self.message_id)
    }

    #[must_use]
    pub const fn sender(&self) -> &CustomerSender {
        &self.sender
    }

    #[must_use]
    pub const fn created_at_seconds(&self) -> u64 {
        self.created_at_seconds
    }

    pub(crate) const fn verified_times(&self) -> (u64, u64) {
        self.verified_times
    }

    /// 仅供收件持久层保存；有权读取与输出正文由持久层另行判断。
    #[must_use]
    pub fn content_for_storage(&self) -> &str {
        &self.content
    }
}

impl fmt::Debug for CustomerText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CustomerText([REDACTED])")
    }
}

#[derive(PartialEq, Eq)]
pub struct CustomerSender {
    app: AppId,
    open_id: String,
}

impl CustomerSender {
    #[must_use]
    pub const fn app(&self) -> AppId {
        self.app
    }

    /// 持久化收件人引用时必须与同一应用一起保存，不能用作 Hub 用户身份。
    #[must_use]
    pub fn open_id_for_storage(&self) -> &str {
        &self.open_id
    }
}

impl fmt::Debug for CustomerSender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CustomerSender([REDACTED])")
    }
}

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

/// 只判断接收字段，不确认投递、不授予回复资格。非文本仅按已验事件键识别。
pub fn parse(event: VerifiedCallback<AppId>) -> Result<CustomerServiceEvent, ParseError> {
    let non_text = match event.kind() {
        TEXT_CALLBACK_KIND => {
            let fields: TextFields =
                serde_json::from_slice(event.payload_json()).map_err(|_| ParseError::Malformed)?;
            return fields
                .into_text(event.app(), event.verified_times())
                .map(CustomerServiceEvent::Text);
        }
        ("event", Some("user_enter_tempsession")) => NonTextKind::EnterSession,
        ("image", None) => NonTextKind::Image,
        ("miniprogrampage", None) => NonTextKind::MiniappCard,
        _ => return Ok(CustomerServiceEvent::Unsupported),
    };
    Ok(CustomerServiceEvent::NonText(non_text))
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
        Ok(CustomerText {
            sender: CustomerSender {
                app,
                open_id: self.sender,
            },
            message_id: self.message_id,
            created_at_seconds: self.created_at_seconds,
            verified_times,
            content: self.content,
        })
    }
}

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_customer_service_k1/events.rs"]
mod tests;
