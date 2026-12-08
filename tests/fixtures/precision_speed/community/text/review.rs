use std::{
    future::pending,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Duration,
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

/// 一次冷链路审核的实际耗时：进程内没有可用稳定凭证时，先等凭证取回（本机实测约 0.3 秒），
/// 再发一次 `msg_sec_check`（本机实测约 0.4 秒），合计 0.72–0.79 秒。
const COLD_CHAIN: Duration = Duration::from_millis(900);

/// 「凭证刷新逼近其 2 秒单次上限 + 一次判定」的极端组合。
/// 整链预算取 3.5 秒正是为了覆盖这种组合而不是实测冷路径的倍数；2 秒预算下这条链会被判超时。
const SLOW_CREDENTIAL: Duration = Duration::from_millis(2_400);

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
            "冷链路样本" => {
                tokio::time::sleep(COLD_CHAIN).await;
                TextVerdict::Pass
            }
            "慢凭证样本" => {
                tokio::time::sleep(SLOW_CREDENTIAL).await;
                TextVerdict::Pass
            }
            "暂停样本" => {
                self.ready.notify_one();
                self.resume.notified().await;
                TextVerdict::Pass
            }
            _ => TextVerdict::Pass,
        }
    }
}
