pub mod moderation;
pub(crate) mod policy;
pub(crate) mod posts;
pub(crate) mod receipts;
pub(crate) mod topics;
pub(crate) mod workflow;

pub use policy::Author;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use loco_rs::app::AppContext;
use sea_orm::prelude::Uuid;
use tokio::sync::Semaphore;

use crate::platform::{applications::AppId, auth::Clock, content_safety::text::TextSafety};
use moderation::text::TextReview;
use policy::{Error, MAX_SAFE_INTEGER, Result, Viewer};

const MINUTE_MS: i64 = 60_000;

/// 一次文字审核（标题、正文、话题并发）允许占用的最长时间。
///
/// 这条链是「同一应用的稳定凭证 + 一次 `msg_sec_check`」：凭证由进程级缓存后台刷新，
/// 轮换后的首个提交要等它取回，因此预算必须覆盖整条链，而不只是判定本身。
/// 实测冷路径约 0.8 秒（凭证约 0.3 秒 + 判定约 0.4 秒），暖路径约 0.4 秒；
/// 只留 0.7 秒会让每次凭证轮换后的首个提交必然超时，把可发布内容判成不可用。
/// 2 秒约为冷路径实测的 2.5 倍，仍在请求超时（5 秒）之内，故障时客户端拿到 503 而不是网关超时。
pub(crate) const REVIEW_BUDGET: Duration = Duration::from_millis(2_000);

pub struct Community {
    pub(crate) clock: Clock,
    pub(crate) review: TextReview,
    buckets: Mutex<QuotaWindow>,
    reviews: Semaphore,
}

#[derive(Default)]
struct QuotaWindow {
    minute: i64,
    buckets: HashMap<(AppId, Option<Uuid>), u16>,
}

impl Community {
    pub fn new(
        clock: Clock,
        reviewer: Option<Arc<dyn TextSafety>>,
        review_timeout: Duration,
    ) -> Self {
        Self {
            clock,
            review: TextReview::new(reviewer, review_timeout),
            buckets: Mutex::default(),
            reviews: Semaphore::new(16),
        }
    }

    pub(crate) fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    pub(crate) fn now(&self) -> Result<i64> {
        i64::try_from((self.clock)())
            .ok()
            .filter(|ms| (0..=MAX_SAFE_INTEGER).contains(ms))
            .ok_or(Error::Storage)
    }

    pub(crate) fn admit(&self, viewer: Viewer) -> Result<()> {
        let now = self.now()?;
        let mut quota = self.buckets.lock().map_err(|_| Error::Storage)?;
        let minute = now / MINUTE_MS;
        if quota.minute != minute {
            quota.minute = minute;
            quota.buckets.clear();
        }
        let key = (viewer.app, viewer.user);
        let retry = || Error::RateLimited((MINUTE_MS - now % MINUTE_MS + 999) as u64 / 1000);
        if quota.buckets.len() >= 8192 && !quota.buckets.contains_key(&key) {
            return Err(retry());
        }
        let used = quota.buckets.entry(key).or_default();
        if *used >= if viewer.user.is_some() { 240 } else { 600 } {
            return Err(retry());
        }
        *used += 1;
        Ok(())
    }
}
