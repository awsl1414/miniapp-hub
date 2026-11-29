#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/fixtures/precision_speed/candidates.rs"]
mod fixture;

#[tokio::main]
async fn main() -> loco_rs::Result<()> {
    let listener = bruno::Server::bind().await?;
    common::db::Scope::run(async move |scope| {
        let (router, wechat) = fixture::router(scope.db().clone(), true, 1, 1000).await?;
        fixture::seed(scope.db()).await?;
        println!("Bruno fixture: http://{}", listener.addr()?);
        listener.serve(router).await?;
        if wechat.exchanges() != 0 {
            return Err(loco_rs::Error::string("候选请求触发了微信兑换"));
        }
        Ok(())
    })
    .await
}
