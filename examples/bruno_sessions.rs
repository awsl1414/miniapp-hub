#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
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
    platform::auth::Dependencies,
};
use sea_orm::DatabaseConnection;
use serde_json::json;

const APPS: [(&str, &str, &str, bool); 3] = [
    ("bruno-a", "bruno-fixture-a", "BRUNO_FIXTURE_A", true),
    ("bruno-b", "bruno-fixture-b", "BRUNO_FIXTURE_B", true),
    ("bruno-c", "bruno-fixture-c", "BRUNO_FIXTURE_C", false),
];

#[derive(Default)]
struct Fixture(Mutex<HashSet<&'static str>>);

impl SecretReader for Fixture {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "BRUNO_FIXTURE_A" => Ok("synthetic-a".into()),
            "BRUNO_FIXTURE_B" => Ok("synthetic-b".into()),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait]
impl CodeSessionExchange for Fixture {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        let one_time = match (credentials.app_id(), credentials.secret(), code) {
            ("bruno-fixture-a", "synthetic-a", "bruno-login-a") => "a",
            ("bruno-fixture-b", "synthetic-b", "bruno-login-b") => "b",
            _ => return Err(ExchangeError::InvalidCode),
        };
        if !self
            .0
            .lock()
            .map_err(|_| ExchangeError::Busy)?
            .insert(one_time)
        {
            return Err(ExchangeError::InvalidCode);
        }
        CodeSession::new("bruno-shared-open-id".into())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let listener = bruno::Server::bind().await?;
    common::db::Scope::run(async move |scope| run(listener, scope.db().clone()).await).await
}

async fn run(listener: bruno::Server, db: DatabaseConnection) -> Result<()> {
    let environment = Environment::Test;
    let mut config = App::load_config(&environment)
        .await
        .map_err(|_| Error::string("无法加载测试配置"))?;
    config.database.enable_logging = false;
    config.settings = Some(
        json!({"platform": {"apps": APPS.iter().enumerate().map(|(i, (key, appid, env, enabled))| json!({
        "key": key, "id": sea_orm::prelude::Uuid::from_u128(i as u128 + 1).to_string(),
        "wechat": {"app_id": appid, "secret_env": env}, "enabled": enabled,
    })).collect::<Vec<_>>()}}),
    );
    let ctx = common::db::context::<App>(config, db)
        .await
        .map_err(|_| Error::string("无法初始化 Bruno 应用上下文"))?;
    let fixture = Arc::new(Fixture::default());
    ControlledDependencies::new(Dependencies {
        secrets: fixture.clone(),
        exchange: fixture,
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)?;
    let router = boot::run_app::<App>(&StartMode::ServerOnly, ctx)
        .await?
        .router
        .ok_or_else(|| Error::string("未生成 Bruno HTTP 路由"))?;
    println!("Bruno fixture: http://{}", listener.addr()?);
    listener.serve(router).await
}
