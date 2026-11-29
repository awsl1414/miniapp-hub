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
use tokio::{net::TcpListener, time::Instant};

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
    let port = std::env::var("BRUNO_PORT")
        .unwrap_or_else(|_| "0".into())
        .parse::<u16>()
        .map_err(|_| Error::string("BRUNO_PORT 必须是有效端口"))?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let isolation = fixture::Isolation::new().await?;
    let result = serve(listener, &isolation).await;
    isolation.close().await?;
    result
}

async fn serve(listener: TcpListener, isolation: &fixture::Isolation) -> Result<()> {
    let app = isolation
        .start("p1-v2", "显示昵称", Some(Arc::new(Reviewer)))
        .await?;
    let router = app
        .router
        .ok_or_else(|| Error::string("未生成 P1 Bruno HTTP 路由"))?;
    println!("Bruno fixture: http://{}", listener.local_addr()?);
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
