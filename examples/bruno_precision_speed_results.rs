//! 游客凭证签发的受控夹具。
//!
//! 签发配额是每应用每分钟 60 次的固定常量，没有配置项可以调小。夹具在开始服务前
//! 先把 A 应用的名额用满，Bruno 才能用一次请求断言 `429` 的形状，而不必在用例里打 61 次。
//! 这个 60 是契约值本身：代码常量变了，这里和用例必须一起改。

#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use loco_rs::{
    Error,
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
use tower::ServiceExt;

const APP: &str = "bruno-guest-a";
const OTHER: &str = "bruno-guest-b";
const DEPLOYMENT_SECRET: &str = "RESULTS_DEPLOYMENT_SECRET";
/// 应用自己的微信秘密引用：必须与部署秘密分开，否则启动预检按「不独立」拒绝。
const APP_SECRET: &str = "RESULTS_APP_SECRET";
const DEPLOYMENT: &str = "5f0f4b0a-6f6b-4a8e-9f8c-2b9d0a6e7c10";
/// 与 `Results` 里的签发配额同值；这是被断言的契约，不是可调参数。
const ISSUE_PER_MINUTE: usize = 60;

/// 合成微信：本套件只走签发，登录码一律拒绝。
#[derive(Default)]
struct Wechat;

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            DEPLOYMENT_SECRET => Ok(DEPLOYMENT.into()),
            _ if name.ends_with("_SECRET") => Ok("synthetic-wechat-secret".into()),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait::async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        _: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        Err(ExchangeError::InvalidCode)
    }
}

fn settings() -> Value {
    let apps = [APP, OTHER]
        .into_iter()
        .enumerate()
        .map(|(index, key)| {
            json!({
                "key": key,
                "id": Uuid::from_u128(index as u128 + 1),
                "enabled": true,
                "product": "precision-speed",
                "wechat": {"app_id": key, "secret_env": APP_SECRET}
            })
        })
        .collect::<Vec<_>>();
    json!({
        "platform": {"apps": apps},
        "products": {"precision_speed": {
            "candidates": {"download_source": "node"},
            "results_deployment_env": DEPLOYMENT_SECRET,
            "results": {
                "retention_ms": 1_209_600_000,
                "max_future_skew_ms": 3_000,
                "guest_ttl_ms": 604_800_000,
                "claim_ticket_ttl_ms": 60_000,
                "receipt_ttl_ms": 300_000,
                "max_download_bps": 8_000_000_000_u64,
                "max_upload_bps": 800_000_000,
                "max_latency_ms": 6_000
            }
        }}
    })
}

async fn router(db: DatabaseConnection) -> loco_rs::Result<Router> {
    let mut config = App::load_config(&Environment::Test).await?;
    config.settings = Some(settings());
    let ctx = common::db::context::<App>(config, db).await?;
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Wechat),
        exchange: Arc::new(Wechat),
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)?;
    boot::run_app::<App>(&StartMode::ServerOnly, ctx)
        .await?
        .router
        .ok_or_else(|| Error::string("合成成绩路由未装配"))
}

/// 用真实路由把某应用的签发名额用满；任何一次没拿到 `201` 都说明夹具前提不成立。
async fn exhaust(router: &Router, app: &str) -> loco_rs::Result<()> {
    for _ in 0..ISSUE_PER_MINUTE {
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!(
                "/api/v1/apps/{app}/precision-speed/results/guest-credentials"
            ))
            .body(Body::empty())
            .map_err(|_| Error::string("合成签发请求构造失败"))?;
        let response = router
            .clone()
            .oneshot(request)
            .await
            .map_err(|_| Error::string("合成签发请求失败"))?;
        if response.status() != StatusCode::CREATED {
            return Err(Error::string("合成签发预占失败，配额常量与用例已不一致"));
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> loco_rs::Result<()> {
    let listener = bruno::Server::bind().await?;
    common::db::Scope::run(async move |scope| {
        let router = router(scope.db().clone()).await?;
        exhaust(&router, APP).await?;
        println!("Bruno fixture: http://{}", listener.addr()?);
        listener.serve(router).await?;
        Ok(())
    })
    .await
}
