use std::{fmt, num::NonZeroU64};

use crate::platform::applications::AppId;

pub struct CustomerText {
    sender: CustomerSender,
    message_id: NonZeroU64,
    created_at_seconds: u64,
    verified_times: (u64, u64),
    content: String,
}

impl CustomerText {
    pub(crate) fn from_validated_fields(
        app: AppId,
        open_id: String,
        message_id: NonZeroU64,
        created_at_seconds: u64,
        verified_times: (u64, u64),
        content: String,
    ) -> Self {
        Self {
            sender: CustomerSender { app, open_id },
            message_id,
            created_at_seconds,
            verified_times,
            content,
        }
    }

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
