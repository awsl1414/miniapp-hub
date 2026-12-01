use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, StartMode},
    environment::Environment,
};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::{auth::Dependencies, runtime::ControlledDependencies},
};
use sea_orm::{DatabaseConnection, prelude::Uuid};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
pub struct Wechat(AtomicUsize);

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "CANDIDATE_TEST_SECRET" => Ok("synthetic-secret".into()),
            "CANDIDATE_CURSOR_KEY" => Ok(CURSOR.into()),
            _ => Err(SecretReadError),
        }
    }
}

pub const CURSOR: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

#[async_trait::async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        if code == "candidate-fixture-login" {
            CodeSession::new("candidate-fixture-openid".into())
        } else {
            Err(ExchangeError::InvalidCode)
        }
    }
}

impl Wechat {
    pub fn exchanges(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

pub fn settings(limit: u32) -> Value {
    let apps = [("candidate-a", true, true), ("candidate-b", true, true), ("candidate-platform", true, false), ("candidate-disabled", false, true)]
        .into_iter().enumerate().map(|(i, (key, enabled, bound))| {
            let mut item = json!({"key": key, "id": Uuid::from_u128(i as u128 + 1), "enabled": enabled, "wechat": {"app_id": key, "secret_env": "CANDIDATE_TEST_SECRET"}});
            if bound { item["product"] = json!("precision-speed"); }
            item
        }).collect::<Vec<_>>();
    json!({"platform":{"apps":apps},"products":{"precision_speed":{"community_cursor_key_env":"CANDIDATE_CURSOR_KEY","candidates":{"requests_per_minute":limit}}}})
}

pub async fn router(
    db: DatabaseConnection,
    settings: Value,
) -> Result<(axum::Router, Arc<Wechat>)> {
    let mut config = App::load_config(&Environment::Test).await?;
    config.settings = Some(settings);
    let ctx = crate::common::db::context::<App>(config, db).await?;
    let wechat = Arc::new(Wechat::default());
    ControlledDependencies::new(Dependencies {
        secrets: wechat.clone(),
        exchange: wechat.clone(),
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)?;
    let router = boot::run_app::<App>(&StartMode::ServerOnly, ctx)
        .await?
        .router
        .ok_or_else(|| Error::string("合成候选路由未注册"))?;
    Ok((router, wechat))
}
