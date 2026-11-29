#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;

#[allow(
    dead_code,
    reason = "此示例使用含手机号的夹具，其余接口由资料集成测试使用"
)]
#[path = "../tests/fixtures/miniapp_profile_privacy_p1/app.rs"]
mod fixture;

use std::sync::Arc;

use async_trait::async_trait;
use loco_rs::{Error, Result};
use miniapp_hub::platform::{
    auth::{Authenticated, EnabledApp},
    content_safety::text::{TextSafety, TextScene, TextVerdict},
};
use sea_orm::DatabaseConnection;
use tokio::time::Instant;

struct Reviewer;

#[async_trait]
impl TextSafety for Reviewer {
    async fn check(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        text: &str,
        _deadline: Instant,
    ) -> TextVerdict {
        if scene != TextScene::Profile || app.open_id_for_actor(db, actor).await.is_err() {
            return TextVerdict::Unavailable;
        }
        match text {
            "Café" => TextVerdict::Pass,
            "拒审" => TextVerdict::Rejected,
            _ => TextVerdict::Unavailable,
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let listener = bruno::Server::bind().await?;
    common::db::Scope::run(async move |scope| {
        let isolation = fixture::Isolation::new(scope)?;
        serve(listener, &isolation).await
    })
    .await
}

async fn serve(listener: bruno::Server, isolation: &fixture::Isolation) -> Result<()> {
    let upstream = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let private_root = tempfile::tempdir()?;
    let app = isolation
        .start_with_storage(
            "p1-v2",
            "显示昵称",
            Some(Arc::new(Reviewer)),
            Some(upstream.local_addr()?),
            Some(private_root.path()),
        )
        .await?;
    let task = tokio::spawn(async move { axum::serve(upstream, wechat_phone()).await });
    let router = app
        .router
        .ok_or_else(|| Error::string("未生成 P1 Bruno HTTP 路由"))?;
    println!("Bruno fixture: http://{}", listener.addr()?);
    let result = listener.serve(router).await;
    task.abort();
    let _ = task.await;
    result
}

fn wechat_phone() -> axum::Router {
    use axum::{Json, extract::Query, routing::post};
    use serde_json::{Value, json};
    axum::Router::new().route("/cgi-bin/stable_token", post(|Json(body): Json<Value>| async move {
        assert_eq!(body, json!({"appid":"fixture-phone","secret":"synthetic","grant_type":"client_credential","force_refresh":false}));
        Json(json!({"access_token":"bruno-p3-fixture","expires_in":7200}))
    })).route("/wxa/business/getuserphonenumber", post(|Query(query): Query<std::collections::HashMap<String,String>>, Json(body): Json<Value>| async move {
        assert_eq!(query.get("access_token").map(String::as_str), Some("bruno-p3-fixture"));
        let code = body["code"].as_str().unwrap();
        assert_eq!(body,json!({"code":code,"openid":"shared-synthetic-openid"}));
        if code == "bruno-unknown-code" { return Json(json!({"errcode":-1})); }
        if !matches!(code, "bruno-valid-code" | "bruno-rebind-code" | "bruno-erase-code") { return Json(json!({"errcode":40029})); }
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        Json(json!({"errcode":0,"phone_info":{"phoneNumber":"2025550107","purePhoneNumber":"2025550107","countryCode":"1","watermark":{"appid":"fixture-phone","timestamp":timestamp}}}))
    }))
}
