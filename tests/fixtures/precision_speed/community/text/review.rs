use std::{
    future::pending,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use async_trait::async_trait;
use miniapp_hub::miniapps::precision_speed::community::{
    Author,
    moderation::text::{ReviewOutcome, ReviewPart, TextReviewer},
};
use tokio::sync::Notify;

#[derive(Default)]
pub struct Reviewer {
    pub allow_retry: AtomicBool,
    pub calls: AtomicUsize,
    pub ready: Notify,
    pub resume: Notify,
}

#[async_trait]
impl TextReviewer for Reviewer {
    async fn check(&self, _author: Author, _part: ReviewPart, text: &str) -> ReviewOutcome {
        self.calls.fetch_add(1, Ordering::Relaxed);
        match text {
            "拒绝样本" => ReviewOutcome::Rejected,
            "不可用样本" if !self.allow_retry.load(Ordering::Acquire) => {
                ReviewOutcome::Unavailable
            }
            "超时样本" => pending().await,
            "暂停样本" => {
                self.ready.notify_one();
                self.resume.notified().await;
                ReviewOutcome::Pass
            }
            _ => ReviewOutcome::Pass,
        }
    }
}
