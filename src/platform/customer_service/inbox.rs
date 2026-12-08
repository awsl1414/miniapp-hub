use std::fmt;

use sea_orm::DatabaseConnection;

use crate::{
    integrations::wechat::callback::MAX_FUTURE_SKEW_SECONDS,
    models::miniapp_customer_service_inboxes,
};

mod text;

pub use text::{CustomerSender, CustomerText};

const RETENTION: i64 = 7 * 24 * 60 * 60;
const PUSH_MAX_FUTURE_SKEW: i64 = MAX_FUTURE_SKEW_SECONDS as i64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiveOutcome {
    Stored,
    Equivalent,
    Conflict,
    Expired,
    RejectedTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxError {
    InvalidClock,
    Storage,
}

impl fmt::Display for InboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidClock => "客服收件时钟无效",
            Self::Storage => "客服收件存储操作未确认",
        })
    }
}

impl std::error::Error for InboxError {}

pub async fn receive(
    db: &DatabaseConnection,
    text: CustomerText,
) -> Result<ReceiveOutcome, InboxError> {
    let (signed_seconds, received_seconds) = text.verified_times();
    let now = clock(received_seconds)?;
    let signed = clock(signed_seconds)?;
    if signed.saturating_sub(now) > PUSH_MAX_FUTURE_SKEW {
        return Err(InboxError::InvalidClock);
    }
    let source = i64::try_from(text.created_at_seconds()).map_err(|_| InboxError::InvalidClock)?;
    let source_expiry = source
        .checked_add(RETENTION)
        .ok_or(InboxError::InvalidClock)?;
    // 用 A2 最早可能接受该签名的时点封住首次写入，保证未来拒收键清理后原信封也不能补录。
    let admit_until = signed
        .checked_add(RETENTION - PUSH_MAX_FUTURE_SKEW)
        .ok_or(InboxError::InvalidClock)?
        .min(source_expiry);
    let rejected = source > now.min(signed);
    miniapp_customer_service_inboxes::store(
        db,
        &text,
        source,
        now,
        admit_until,
        source_expiry,
        rejected,
    )
    .await
}

fn clock(now_seconds: u64) -> Result<i64, InboxError> {
    i64::try_from(now_seconds)
        .ok()
        .filter(|&seconds| seconds > 0)
        .ok_or(InboxError::InvalidClock)
}
