//! Bruno `demo-b` 套件的夹具：只登记合成应用，不访问微信。
//!
//! 三个应用覆盖三件事：本产品两个应用用于跨应用隔离，另一个产品的应用用于
//! 断言「应用门先于会话」。

#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use async_trait::async_trait;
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
use sea_orm::DatabaseConnection;
use serde_json::json;

struct Secrets;

impl SecretReader for Secrets {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "BRUNO_DEMO_B_SECRET" | "BRUNO_DEMO_B_OTHER_SECRET" | "BRUNO_PRECISION_SECRET" => {
                Ok("synthetic".into())
            }
            _ => Err(SecretReadError),
        }
    }
}

#[derive(Default)]
struct Exchange;

#[async_trait]
impl CodeSessionExchange for Exchange {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        match code {
            "demo-b-login" => CodeSession::new("demo-b-openid".into()),
            "demo-b-other-login" => CodeSession::new("demo-b-other-openid".into()),
            _ => Err(ExchangeError::InvalidCode),
        }
    }
}

fn settings() -> serde_json::Value {
    json!({"platform": {"apps": [
        {"key": "demo-b", "id": "b0000000-0000-4000-8000-000000000001", "enabled": true,
         "product": "miniprogram-demo",
         "wechat": {"app_id": "wx-demo-b", "secret_env": "BRUNO_DEMO_B_SECRET"}},
        {"key": "demo-b-other", "id": "b0000000-0000-4000-8000-000000000002", "enabled": true,
         "product": "miniprogram-demo",
         "wechat": {"app_id": "wx-demo-b-other", "secret_env": "BRUNO_DEMO_B_OTHER_SECRET"}},
        {"key": "precision-speed", "id": "b0000000-0000-4000-8000-000000000003", "enabled": true,
         "product": "precision-speed",
         "wechat": {"app_id": "wx-precision", "secret_env": "BRUNO_PRECISION_SECRET"}}
    ]},
    // 绑定 precision-speed 就有候选下发的可能性，下行源必须显式给出。
    "products": {"precision_speed": {"candidates": {"download_source": "node"}}}})
}

#[tokio::main]
async fn main() -> Result<()> {
    let listener = bruno::Server::bind().await?;
    common::db::Scope::run(async move |scope| run(listener, scope.db().clone()).await).await
}

async fn run(listener: bruno::Server, db: DatabaseConnection) -> Result<()> {
    let mut config = App::load_config(&Environment::Test)
        .await
        .map_err(|_| Error::string("无法加载测试配置"))?;
    config.settings = Some(settings());
    let ctx = common::db::context::<App>(config, db)
        .await
        .map_err(|_| Error::string("无法初始化 Bruno 应用上下文"))?;
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Secrets),
        exchange: Arc::new(Exchange),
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
