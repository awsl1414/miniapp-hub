#[path = "../tests/fixtures/precision_speed/community/text/app.rs"]
mod fixture;
#[path = "../tests/fixtures/precision_speed/community/text/review.rs"]
mod review;

use std::{
    net::Ipv4Addr,
    sync::{Arc, atomic::AtomicU64},
};

use loco_rs::{Error, Result};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<()> {
    let port = std::env::var("BRUNO_PORT")
        .unwrap_or_else(|_| "0".into())
        .parse::<u16>()
        .map_err(|_| Error::string("BRUNO_PORT 必须是有效端口"))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let isolated = fixture::Isolation::open().await?;
    let result = serve(listener, &isolated).await;
    isolated.close().await?;
    result
}

async fn serve(listener: TcpListener, isolated: &fixture::Isolation) -> Result<()> {
    let router = isolated
        .router(
            Arc::new(AtomicU64::new(fixture::NOW)),
            Arc::new(review::Reviewer::default()),
            true,
        )
        .await?;
    println!("Bruno community fixture: http://{}", listener.local_addr()?);
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
