use std::{
    future::pending,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use async_trait::async_trait;
use miniapp_hub::platform::{
    auth::{Authenticated, EnabledApp},
    content_safety::text::{TextSafety, TextScene, TextVerdict},
};
use sea_orm::DatabaseConnection;
use tokio::sync::Notify;

#[derive(Default)]
pub struct Reviewer {
    pub allow_retry: AtomicBool,
    pub first_only_unavailable_seen: AtomicBool,
    pub calls: AtomicUsize,
    pub ready: Notify,
    pub resume: Notify,
}

#[async_trait]
impl TextSafety for Reviewer {
    async fn check(
        &self,
        _db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        text: &str,
        _deadline: tokio::time::Instant,
    ) -> TextVerdict {
        assert_eq!(app.id(), actor.app_id());
        assert!(matches!(scene, TextScene::PostOrTopic | TextScene::Reply));
        self.calls.fetch_add(1, Ordering::Relaxed);
        match text {
            "拒绝样本" => TextVerdict::Rejected,
            "不可用样本" if !self.allow_retry.load(Ordering::Acquire) => {
                TextVerdict::Unavailable
            }
            "首次不可用样本"
                if !self
                    .first_only_unavailable_seen
                    .swap(true, Ordering::AcqRel) =>
            {
                TextVerdict::Unavailable
            }
            "超时样本" => pending().await,
            "暂停样本" => {
                self.ready.notify_one();
                self.resume.notified().await;
                TextVerdict::Pass
            }
            _ => TextVerdict::Pass,
        }
    }
}
