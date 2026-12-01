#[path = "../tests/fixtures/precision_speed/candidates.rs"]
mod candidates;
#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/fixtures/precision_speed/egress_relay.rs"]
mod relay;

use loco_rs::Error;
use serde_json::json;
use std::net::SocketAddr;
use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};

#[tokio::main]
async fn main() -> loco_rs::Result<()> {
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let hub = TcpListener::bind("127.0.0.1:0").await?;
    let backend = hub.local_addr()?;
    let edge = TcpListener::bind("127.0.0.1:0").await?;
    let address = edge.local_addr()?;
    common::db::Scope::run(async move |scope| {
        let mut settings = candidates::settings(2);
        let product = &mut settings["products"]["precision_speed"];
        product["candidates"]["ingress"] = json!("proxy");
        product["candidates"]["trusted_proxies"] = json!(["127.0.0.1"]);
        product["public_egress"] = json!({"enabled": true, "requests_per_minute": 2});
        let (router, wechat) = candidates::router(scope.db().clone(), settings).await?;
        let hub = axum::serve(
            hub,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        );
        let edge = axum::serve(edge, relay::relay(backend, &[relay::V4]));
        println!("Bruno fixture: http://{address}");
        tokio::select! {
            result = hub => result?,
            result = edge => result?,
            _ = interrupt.recv() => (),
            _ = terminate.recv() => (),
        }
        if wechat.exchanges() != 0 {
            return Err(Error::string("公网自查意外触发了微信兑换"));
        }
        Ok(())
    })
    .await
}
