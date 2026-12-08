#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;

#[path = "../tests/fixtures/wechat_foundation_a2/app.rs"]
mod fixture;
#[allow(dead_code)]
#[path = "../tests/fixtures/wechat_foundation_a2/vectors.rs"]
mod vectors;

use loco_rs::Result;

#[tokio::main]
async fn main() -> Result<()> {
    let listener = bruno::Server::bind().await?;
    common::db::Scope::run(async move |scope| {
        let isolation = fixture::Isolation::open(scope).await?;
        let router = isolation
            .router(Some(fixture::settings()), Some(isolation.handlers()?))
            .await?;
        println!("Bruno fixture: http://{}", listener.addr()?);
        listener.serve(router).await
    })
    .await
}
