use std::{fmt, num::NonZeroU64};

use sea_orm::DatabaseConnection;

use crate::{
    integrations::wechat::{
        callback::MAX_FUTURE_SKEW_SECONDS, customer_service_events::CustomerText,
    },
    models::miniapp_customer_service_inboxes,
    platform::applications::AppId,
};

const RETENTION: i64 = 7 * 24 * 60 * 60;
const REPLY_WINDOW: i64 = 48 * 60 * 60;
const MAX_CLEANUP_BATCH: u32 = 500;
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
    InvalidBatch,
    Storage,
}

impl fmt::Display for InboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidClock => "客服收件时钟无效",
            Self::InvalidBatch => "客服收件清理批量无效",
            Self::Storage => "客服收件存储操作未确认",
        })
    }
}

impl std::error::Error for InboxError {}

pub struct InboxEntry {
    app: AppId,
    local_id: i64,
    message_id: NonZeroU64,
    created_seconds: i64,
    received_seconds: i64,
    expires_seconds: i64,
    body: String,
}

impl InboxEntry {
    pub(super) fn from_row(
        app: AppId,
        row: miniapp_customer_service_inboxes::ReadRow,
    ) -> Option<Self> {
        Some(Self {
            app,
            local_id: row.id,
            message_id: row.message_id.parse().ok()?,
            created_seconds: row.created_seconds,
            received_seconds: row.received_seconds,
            expires_seconds: row.expires_seconds,
            body: row.content,
        })
    }

    pub const fn app(&self) -> AppId {
        self.app
    }
    pub const fn local_id(&self) -> i64 {
        self.local_id
    }
    pub const fn message_id(&self) -> NonZeroU64 {
        self.message_id
    }
    pub const fn created_seconds(&self) -> i64 {
        self.created_seconds
    }
    pub const fn received_seconds(&self) -> i64 {
        self.received_seconds
    }
    pub const fn expires_seconds(&self) -> i64 {
        self.expires_seconds
    }

    /// 读取方须另行校验应用、动作和交付权限；不得写入日志或 stdout。
    pub fn content_for_authorized_delivery(&self) -> &str {
        &self.body
    }

    /// 只判断持久来源窗口；不表达授权、额度或发送承诺。
    pub fn reply_window_deadline(&self, now_seconds: u64) -> Option<u64> {
        let now = i64::try_from(now_seconds).ok()?;
        let deadline = self.created_seconds.checked_add(REPLY_WINDOW)?;
        (now >= self.received_seconds && now < deadline && now < self.expires_seconds)
            .then(|| u64::try_from(deadline).ok())
            .flatten()
    }
}

impl fmt::Debug for InboxEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InboxEntry([REDACTED])")
    }
}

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

pub async fn read_unexpired(
    db: &DatabaseConnection,
    app: AppId,
    local_id: i64,
    now_seconds: u64,
) -> Result<Option<InboxEntry>, InboxError> {
    miniapp_customer_service_inboxes::read_unexpired(db, app, local_id, clock(now_seconds)?)
        .await?
        .map(|row| InboxEntry::from_row(app, row).ok_or(InboxError::Storage))
        .transpose()
}

pub async fn clean_expired(
    db: &DatabaseConnection,
    app: AppId,
    now_seconds: u64,
    batch: u32,
) -> Result<u64, InboxError> {
    if !(1..=MAX_CLEANUP_BATCH).contains(&batch) {
        return Err(InboxError::InvalidBatch);
    }
    miniapp_customer_service_inboxes::clean_expired(db, app, clock(now_seconds)?, batch).await
}

fn clock(now_seconds: u64) -> Result<i64, InboxError> {
    i64::try_from(now_seconds)
        .ok()
        .filter(|&seconds| seconds > 0)
        .ok_or(InboxError::InvalidClock)
}
