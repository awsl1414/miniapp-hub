use std::sync::Arc;

use async_trait::async_trait;
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, BootResult, StartMode},
    config::{LocalStorageConfig, StorageConfig},
    environment::Environment,
};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::auth::Dependencies,
};
use sea_orm::{DatabaseConnection, prelude::Uuid};
use serde_json::json;

struct Wechat;
impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        (name == "F1_FIXTURE")
            .then(|| "synthetic".into())
            .ok_or(SecretReadError)
    }
}
#[async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        match code {
            "alpha" | "beta" => CodeSession::new(format!("synthetic-{code}")),
            _ => Err(ExchangeError::InvalidCode),
        }
    }
}

pub struct Fixture {
    pub db: DatabaseConnection,
    pub root: tempfile::TempDir,
}

impl Fixture {
    pub fn new(scope: &crate::common::db::Scope) -> Result<Self> {
        let db = scope.db().clone();
        Ok(Self {
            db,
            root: tempfile::tempdir()?,
        })
    }

    pub async fn start(&self, enabled: bool, timeout: u64) -> Result<BootResult> {
        let env = Environment::Test;
        let mut config = App::load_config(&env).await?;
        config.database.enable_logging = false;
        config
            .server
            .middlewares
            .timeout_request
            .as_mut()
            .unwrap()
            .timeout = timeout;
        config.storage = StorageConfig::Local(LocalStorageConfig {
            path: Some(self.root.path().to_string_lossy().into_owned()),
        });
        let apps=["alpha","beta"].map(|key|json!({"key":key,"id":Uuid::new_v4(),"enabled":true,"wechat_app_id":format!("fixture-{key}"),"secret_env":"F1_FIXTURE"}));
        config.settings = Some(
            json!({"miniapp_sessions":{"apps":apps,"wechat_timeout_ms":5},"private_files":{"enabled":false}}),
        );
        let mut ctx = crate::common::db::context::<App>(config, self.db.clone())
            .await
            .map_err(|_| Error::string("F1 上下文初始化失败"))?;
        ctx.config.settings.as_mut().unwrap()["private_files"]["enabled"] = json!(enabled);
        ctx.shared_store.insert(Dependencies {
            secrets: Arc::new(Wechat),
            exchange: Arc::new(Wechat),
            unix_millis: Arc::new(|| 0),
        });
        let ctx = App::after_context(ctx).await?;
        boot::run_app::<App>(&StartMode::ServerOnly, ctx).await
    }
}
