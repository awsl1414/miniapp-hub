#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;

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
    let app = isolation
        .start("p1-v2", "显示昵称", Some(Arc::new(Reviewer)))
        .await?;
    let router = app
        .router
        .ok_or_else(|| Error::string("未生成 P1 Bruno HTTP 路由"))?;
    println!("Bruno fixture: http://{}", listener.addr()?);
    listener.serve(router).await
}
