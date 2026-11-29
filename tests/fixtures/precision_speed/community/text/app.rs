use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, StartMode},
    environment::Environment,
};
use miniapp_hub::platform::runtime::ControlledDependencies;
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    miniapps::precision_speed::community::{Community, moderation::text::TextReviewer},
    platform::{applications::AppId, auth::Dependencies},
};
use sea_orm::{DatabaseConnection, prelude::Uuid};
use serde_json::json;

pub const NOW: u64 = 1_800_000_000_000;
const APPS: [(&str, &str, bool); 4] = [
    ("precision-speed", "text-fixture-a", true),
    ("text-other", "text-fixture-b", true),
    ("text-disabled", "text-fixture-c", false),
    ("text-no-capability", "text-fixture-d", true),
];

#[derive(Default)]
struct Wechat(Mutex<HashSet<(&'static str, &'static str)>>);

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        (name == "TEXT_FIXTURE_SECRET")
            .then(|| "synthetic-text".into())
            .ok_or(SecretReadError)
    }
}

#[async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        let (key, action, identity) = match (credentials.app_id(), credentials.secret(), code) {
            ("text-fixture-a", "synthetic-text", "text-login-a") => {
                ("a", "login-a", "text-same-open-id")
            }
            ("text-fixture-a", "synthetic-text", "text-login-a-again") => {
                ("a", "login-a-again", "text-same-open-id")
            }
            ("text-fixture-a", "synthetic-text", "text-login-b") => {
                ("a", "login-b", "text-other-open-id")
            }
            ("text-fixture-b", "synthetic-text", "text-login-other") => {
                ("b", "login-other", "text-same-open-id")
            }
            _ => return Err(ExchangeError::InvalidCode),
        };
        if !self
            .0
            .lock()
            .map_err(|_| ExchangeError::Busy)?
            .insert((key, action))
        {
            return Err(ExchangeError::InvalidCode);
        }
        CodeSession::new(identity.into())
    }
}

pub struct Isolation {
    pub db: DatabaseConnection,
}

impl Isolation {
    pub fn open(scope: &crate::common::db::Scope) -> Result<Self> {
        let db = scope.db().clone();
        Ok(Self { db })
    }

    pub async fn router(
        &self,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextReviewer>,
        enable: bool,
    ) -> Result<axum::Router> {
        let environment = Environment::Test;
        let mut config = App::load_config(&environment)
            .await
            .map_err(|_| Error::string("无法加载测试配置"))?;
        config.database.enable_logging = false;
        config.settings = Some(
            json!({"platform": {"apps": APPS.iter().enumerate().map(|(i, (key, appid, enabled))| json!({
            "key": key, "id": Uuid::from_u128(i as u128 + 1).to_string(), "wechat": {"app_id": appid, "secret_env": "TEXT_FIXTURE_SECRET"}, "enabled": enabled,
        })).collect::<Vec<_>>()}}),
        );
        let ctx = crate::common::db::context::<App>(config, self.db.clone())
            .await
            .map_err(|_| Error::string("无法初始化社区测试应用"))?;
        let clock: miniapp_hub::platform::auth::Clock =
            Arc::new(move || clock.load(Ordering::Acquire));
        let wechat = Arc::new(Wechat::default());
        ControlledDependencies::new(Dependencies {
            secrets: wechat.clone(),
            exchange: wechat,
            unix_millis: clock.clone(),
        })
        .stage(&ctx)?;
        if enable {
            let apps =
                [1, 2].map(|id| AppId::new(Uuid::from_u128(id)).expect("合成应用 UUID 非 nil"));
            let mut cursor_secret = [0; 32];
            getrandom::fill(&mut cursor_secret)
                .map_err(|_| Error::string("无法生成社区测试游标密钥"))?;
            ctx.shared_store.insert(Arc::new(Community::controlled(
                apps,
                clock,
                cursor_secret,
                reviewer,
                Duration::from_millis(700),
            )));
        }
        boot::run_app::<App>(&StartMode::ServerOnly, ctx)
            .await?
            .router
            .ok_or_else(|| Error::string("未生成社区 HTTP 路由"))
    }
}
