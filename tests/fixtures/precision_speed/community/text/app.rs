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
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::{auth::Dependencies, content_safety::text::TextSafety},
};
use sea_orm::{DatabaseConnection, prelude::Uuid};
use serde_json::json;

pub const NOW: u64 = 1_800_000_000_000;
/// 社区写入口都要经成绩域取附件事实，因此测试装配必须装上成绩域。
pub const DEPLOYMENT_SECRET: &str = "TEXT_RESULTS_DEPLOYMENT";
/// 合成部署标识：附件用例的私存行按它写入。
pub const DEPLOYMENT: &str = "6a1c2f0b-3d7e-4b8a-9c51-2f0e8d7c6b41";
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
            DEPLOYMENT_SECRET => Ok(DEPLOYMENT.into()),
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
        config.settings = Some(app_settings(enable, true, true));
        self.router_with(config, clock, reviewer).await
    }

    /// 未装配成绩域的部署：社区照旧启停，只是没有可核对的成绩事实。
    #[allow(dead_code, reason = "只有附件用例装配这种部署")]
    pub async fn without_results(
        &self,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextSafety>,
    ) -> Result<axum::Router> {
        let mut config = App::load_config(&Environment::Test).await?;
        config.database.enable_logging = false;
        config.settings = Some(app_settings(true, true, false));
        self.router_with(config, clock, reviewer).await
    }

    #[allow(dead_code)]
    pub async fn without_t1(
        &self,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextSafety>,
    ) -> Result<axum::Router> {
        let mut config = App::load_config(&Environment::Test).await?;
        config.database.enable_logging = false;
        config.settings = Some(app_settings(true, false, true));
        self.router_with(config, clock, reviewer).await
    }

    async fn router_with(
        &self,
        config: loco_rs::config::Config,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextSafety>,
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
        App::routes(&ctx).to_router::<App>(ctx, axum::Router::new())
    }
}

fn app_settings(product: bool, text_safety: bool, results: bool) -> serde_json::Value {
    let apps: Vec<_> = APPS.iter().enumerate().map(|(i, (key, appid, enabled))| {
        let mut app = json!({
            "key": key, "id": Uuid::from_u128(i as u128 + 1).to_string(),
            "wechat": {"app_id": appid, "secret_env": "TEXT_FIXTURE_SECRET"}, "enabled": enabled,
        });
        if product && i < 3 {
            app["product"] = json!("precision-speed");
            if *enabled && text_safety {
                app["wechat"]["stable_token"] = json!(true);
                app["platform"]["content_safety"]["text"]["enabled"] = json!(true);
            }
        }
        app
    }).collect();
    // 下行来源是启动硬校验项：装配候选或成绩的部署都要显式声明，否则 before_run 拒启。
    // 成绩行要记这条成绩的下行是从镜像还是节点量的，所以启用成绩时同样必需。
    let mut product = json!({"candidates": {"download_source": "node"}});
    if results {
        product["results_deployment_env"] = json!(DEPLOYMENT_SECRET);
    }
    json!({"platform": {"apps": apps}, "products": {"precision_speed": product}})
}
