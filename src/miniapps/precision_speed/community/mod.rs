pub mod moderation;
pub(crate) mod policy;
pub(crate) mod posts;
pub(crate) mod receipts;
pub(crate) mod workflow;

pub use policy::Author;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use loco_rs::app::AppContext;
use sea_orm::prelude::Uuid;
use tokio::sync::Semaphore;

use crate::platform::{applications::AppId, auth::Clock};
use moderation::text::{TextReview, TextReviewer};
use policy::{Error, MAX_SAFE_INTEGER, Result, Viewer};
use posts::CursorKey;

const MINUTE_MS: i64 = 60_000;

pub struct Community {
    apps: HashSet<AppId>,
    pub(crate) clock: Clock,
    pub(crate) cursors: CursorKey,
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
    pub fn controlled(
        apps: impl IntoIterator<Item = AppId>,
        clock: Clock,
        cursor_secret: [u8; 32],
        reviewer: Arc<dyn TextReviewer>,
        review_timeout: Duration,
    ) -> Self {
        Self {
            apps: apps.into_iter().collect(),
            clock,
            cursors: CursorKey::new(cursor_secret),
            review: TextReview::new(reviewer, review_timeout),
            buckets: Mutex::default(),
            reviews: Semaphore::new(16),
        }
    }

    pub(crate) fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    pub(crate) fn enabled(&self, app: AppId) -> bool {
        self.apps.contains(&app)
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
