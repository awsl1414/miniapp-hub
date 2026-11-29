use std::{collections::HashSet, sync::Arc};

use async_trait::async_trait;
use loco_rs::{Error, Result, app::AppContext};
use sea_orm::DatabaseConnection;
use tokio::time::Instant;

use crate::{
    integrations::wechat::text_safety::WechatTextSafety,
    platform::{
        applications::AppId,
        auth::{Authenticated, EnabledApp},
        runtime::PlatformRuntime,
        settings::EnabledSettings,
    },
};

pub struct TextReviewers;

impl TextReviewers {
    pub(crate) fn prepare(
        settings: &[EnabledSettings],
        controlled: Option<Arc<dyn TextSafety>>,
        #[cfg(test)] addr: Option<std::net::SocketAddr>,
    ) -> Result<Option<Arc<dyn TextSafety>>> {
        let mut apps = settings
            .iter()
            .filter(|app| app.capabilities.text_safety)
            .map(|app| app.binding.id())
            .peekable();
        if apps.peek().is_none() {
            return Ok(None);
        }
        if let Some(reviewer) = controlled {
            return Ok(Some(Arc::new(ControlledReview {
                apps: apps.collect(),
                reviewer,
            })));
        }
        #[cfg(test)]
        if let Some(addr) = addr {
            return Ok(Some(Arc::new(WechatTextSafety::loopback(addr, apps))));
        }
        let reviewer = WechatTextSafety::new(apps)
            .map_err(|_| Error::string("无法初始化微信文本审核客户端"))?;
        Ok(Some(Arc::new(reviewer)))
    }

    /// 缺席表示能力关闭；调用方不得将其视作审核通过。
    pub fn get(ctx: &AppContext) -> Option<Arc<dyn TextSafety>> {
        PlatformRuntime::get(ctx)?.text_review.clone()
    }
}

struct ControlledReview {
    apps: HashSet<AppId>,
    reviewer: Arc<dyn TextSafety>,
}

#[async_trait]
impl TextSafety for ControlledReview {
    async fn check(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        text: &str,
        deadline: Instant,
    ) -> TextVerdict {
        if app.id() != actor.app_id() || !self.apps.contains(&app.id()) {
            return TextVerdict::Unavailable;
        }
        self.reviewer
            .check(db, app, actor, scene, text, deadline)
            .await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextScene {
    Profile,
    Reply,
    PostOrTopic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum TextVerdict {
    Pass,
    Rejected,
    Unavailable,
}

#[async_trait]
pub trait TextSafety: Send + Sync {
    /// 仅接受领域选定的场景和最终持久化的文字；端口不做归一化，不代替写入时的权限及版本复验。
    async fn check(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        canonical_text: &str,
        deadline: Instant,
    ) -> TextVerdict;
}
