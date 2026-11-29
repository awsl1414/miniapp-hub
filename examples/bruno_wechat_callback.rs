#[path = "../tests/fixtures/wechat_foundation_a2/app.rs"]
mod fixture;
#[allow(dead_code)]
#[path = "../tests/fixtures/wechat_foundation_a2/vectors.rs"]
mod vectors;

use std::net::Ipv4Addr;

use loco_rs::{Error, Result};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<()> {
    let port = std::env::var("BRUNO_PORT")
        .unwrap_or_else(|_| "0".into())
        .parse::<u16>()
        .map_err(|_| Error::string("BRUNO_PORT 必须是有效端口"))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let isolation = fixture::Isolation::open().await?;
    let result = async {
        let router = isolation
            .router(Some(fixture::settings()), Some(isolation.handlers()?))
            .await?;
        println!("Bruno fixture: http://{}", listener.local_addr()?);
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        Ok(())
    }
    .await;
    isolation.close().await?;
    result
}
