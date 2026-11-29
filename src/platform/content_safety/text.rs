use std::{collections::HashSet, sync::Arc};

use async_trait::async_trait;
use loco_rs::{Error, Result, app::AppContext};
use sea_orm::DatabaseConnection;
use serde::Deserialize;
use tokio::time::Instant;

use crate::{
    integrations::wechat::text_safety::WechatTextSafety,
    platform::auth::{Authenticated, EnabledApp, Sessions},
};

#[derive(Default, Deserialize)]
struct Settings {
    #[serde(default)]
    wechat_text_safety: Vec<String>,
}

pub struct TextReviewers;

impl TextReviewers {
    pub(crate) fn initialize(ctx: &AppContext) -> Result<()> {
        let settings = ctx
            .config
            .settings::<Settings>()
            .map_err(|_| Error::string("微信文本审核设置格式无效"))?;
        if settings.wechat_text_safety.is_empty() {
            return Ok(());
        }

        let invalid_app = || Error::string("微信文本审核须唯一引用已启用稳定凭证的小程序登记");
        let sessions = Sessions::get(ctx).ok_or_else(invalid_app)?;
        let mut apps = HashSet::new();
        for key in &settings.wechat_text_safety {
            let app = sessions.resolve(key).ok_or_else(invalid_app)?;
            if !app.stable_token_enabled() || !apps.insert(app.id()) {
                return Err(invalid_app());
            }
        }

        let reviewer: Arc<dyn TextSafety> = Arc::new(
            WechatTextSafety::initialize(ctx, apps)
                .map_err(|_| Error::string("无法初始化微信文本审核客户端"))?,
        );
        ctx.shared_store.insert(reviewer);
        Ok(())
    }

    /// 缺席表示能力关闭；调用方不得将其视作审核通过。
    pub fn get(ctx: &AppContext) -> Option<Arc<dyn TextSafety>> {
        ctx.shared_store.get::<Arc<dyn TextSafety>>()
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
