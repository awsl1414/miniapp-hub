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
/// 业务预算必须覆盖整条链：只覆盖判定本身时，每个凭证轮换后的首个提交都会超时，
/// 把可发布内容判成不可用。
const COLD_CHAIN: Duration = Duration::from_millis(900);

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
            "暂停样本" => {
                self.ready.notify_one();
                self.resume.notified().await;
                TextVerdict::Pass
            }
            _ => TextVerdict::Pass,
        }
    }
}
