use std::sync::Arc;

use async_trait::async_trait;
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, BootResult, StartMode},
    environment::Environment,
};
use miniapp_hub::platform::runtime::ControlledDependencies;
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::auth::Dependencies,
};
use sea_orm::DatabaseConnection;
use serde_json::{Value, json};

use miniapp_hub::platform::content_safety::text::TextSafety;

struct Wechat;

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        (name == "PROFILE_FIXTURE")
            .then(|| "synthetic".into())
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
        let open_id = match (credentials.app_id(), code) {
            ("fixture-a", "alpha") | ("fixture-b", "gamma") => "shared-synthetic-openid",
            ("fixture-a", "beta") => "other-synthetic-openid",
            ("fixture-off", "unconfigured") => "unconfigured-synthetic-openid",
            _ => return Err(ExchangeError::InvalidCode),
        };
        CodeSession::new(open_id.into())
    }
}

pub struct Isolation {
    pub db: DatabaseConnection,
}

impl Isolation {
    pub fn new(scope: &crate::common::db::Scope) -> Result<Self> {
        let db = scope.db().clone();
        Ok(Self { db })
    }

    pub async fn start(
        &self,
        version: &str,
        description: &str,
        reviewer: Option<Arc<dyn TextSafety>>,
    ) -> Result<BootResult> {
        let environment = Environment::Test;
        let mut config = App::load_config(&environment).await?;
        config.database.enable_logging = false;
        let notice = json!({"version": version, "purposes": [{"id":"nickname", "description": description, "dataTypes": ["nickname"]}]});
        let apps = ["a", "b", "off"].into_iter().enumerate().map(|(i, key)| {
            let mut app = json!({
                "key": key, "id": sea_orm::prelude::Uuid::from_u128((i + 1) as u128), "enabled": true,
                "wechat":{"app_id": format!("fixture-{key}"), "secret_env": "PROFILE_FIXTURE"}
            });
            if key != "off" {
                app["capabilities"]["profile_privacy"] = notice.clone();
                if reviewer.is_some() {
                    app["capabilities"]["text_safety"] = json!(true);
                    app["wechat"]["stable_token"] = json!(true);
                }
            }
            app
        }).collect::<Vec<Value>>();
        config.settings = Some(json!({"platform": {"apps": apps}}));
        let ctx = crate::common::db::context::<App>(config, self.db.clone())
            .await
            .map_err(|_| Error::string("无法初始化 P1 上下文"))?;
        let mut deps = ControlledDependencies::new(Dependencies {
            secrets: Arc::new(Wechat),
            exchange: Arc::new(Wechat),
            unix_millis: Arc::new(|| 0),
        });
        if let Some(reviewer) = reviewer {
            deps = deps.with_text_review(reviewer);
        }
        deps.stage(&ctx)?;
        boot::run_app::<App>(&StartMode::ServerOnly, ctx).await
    }
}
