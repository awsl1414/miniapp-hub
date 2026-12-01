use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use async_trait::async_trait;
use loco_rs::{Error, Result, app::Hooks, environment::Environment};
use miniapp_hub::platform::runtime::ControlledDependencies;
use miniapp_hub::{
    app::App,
    controllers::miniapps::precision_speed_community::{self as wire, BindingUnavailable},
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::{applications::AppId, auth::Dependencies, content_safety::text::TextSafety},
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
        match name {
            "TEXT_FIXTURE_SECRET" => Ok("synthetic-text".into()),
            "TEXT_FIXTURE_CURSOR" => {
                use base64::{Engine, engine::general_purpose::STANDARD};
                let mut key = [0; 32];
                getrandom::fill(&mut key).map_err(|_| SecretReadError)?;
                Ok(STANDARD.encode(key))
            }
            _ => Err(SecretReadError),
        }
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

pub fn binding(
    _: &loco_rs::app::AppContext,
    key: &str,
) -> std::result::Result<Option<AppId>, BindingUnavailable> {
    match key {
        "precision-speed" => AppId::new(Uuid::from_u128(1))
            .map(Some)
            .map_err(|_| BindingUnavailable),
        "text-other" => AppId::new(Uuid::from_u128(2))
            .map(Some)
            .map_err(|_| BindingUnavailable),
        _ => Ok(None),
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

    #[allow(dead_code)]
    pub async fn router(
        &self,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextSafety>,
        enable: bool,
    ) -> Result<axum::Router> {
        let environment = Environment::Test;
        let mut config = App::load_config(&environment)
            .await
            .map_err(|_| Error::string("无法加载测试配置"))?;
        config.database.enable_logging = false;
        config.settings = Some(app_settings(enable, true));
        self.router_with_cases(config, clock, reviewer, false).await
    }

    #[allow(dead_code)]
    pub async fn without_t1(
        &self,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextSafety>,
    ) -> Result<axum::Router> {
        let mut config = App::load_config(&Environment::Test).await?;
        config.database.enable_logging = false;
        config.settings = Some(app_settings(true, false));
        self.router_with_cases(config, clock, reviewer, false).await
    }

    #[allow(dead_code)]
    pub async fn cases(
        &self,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextSafety>,
    ) -> Result<axum::Router> {
        let mut config = App::load_config(&Environment::Test).await?;
        config.database.enable_logging = false;
        config.settings = Some(app_settings(true, true));
        self.router_with_cases(config, clock, reviewer, true).await
    }

    async fn router_with_cases(
        &self,
        config: loco_rs::config::Config,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextSafety>,
        cases: bool,
    ) -> Result<axum::Router> {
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
        .with_text_review(reviewer)
        .stage(&ctx)?;
        App::before_run(&ctx).await?;
        let mut routes = App::routes(&ctx);
        if cases {
            routes = routes.add_route(wire::cases_fixture_routes(&ctx, binding)?);
        }
        routes.to_router::<App>(ctx, axum::Router::new())
    }
}

fn app_settings(product: bool, text_safety: bool) -> serde_json::Value {
    let apps: Vec<_> = APPS.iter().enumerate().map(|(i, (key, appid, enabled))| {
        let mut app = json!({
            "key": key, "id": Uuid::from_u128(i as u128 + 1).to_string(),
            "wechat": {"app_id": appid, "secret_env": "TEXT_FIXTURE_SECRET"}, "enabled": enabled,
        });
        if product && i < 3 {
            app["product"] = json!("precision-speed");
            if *enabled && text_safety {
                app["wechat"]["stable_token"] = json!(true);
                app["capabilities"] = json!({"text_safety": true});
            }
        }
        app
    }).collect();
    json!({"platform": {"apps": apps}, "products": {"precision_speed": {"community_cursor_key_env": "TEXT_FIXTURE_CURSOR"}}})
}
