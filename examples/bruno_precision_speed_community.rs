#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;

#[path = "../tests/fixtures/precision_speed/community/text/app.rs"]
mod fixture;
#[path = "../tests/fixtures/precision_speed/community/text/review.rs"]
mod review;

use std::sync::{Arc, atomic::AtomicU64};

use loco_rs::Result;
use sea_orm::ConnectionTrait;

#[tokio::main]
async fn main() -> Result<()> {
    let listener = bruno::Server::bind().await?;
    common::db::Scope::run(async move |scope| {
        let isolated = fixture::Isolation::open(scope)?;
        serve(listener, &isolated).await
    })
    .await
}

async fn serve(listener: bruno::Server, isolated: &fixture::Isolation) -> Result<()> {
    let clock = Arc::new(AtomicU64::new(fixture::NOW));
    let reviewer = Arc::new(review::Reviewer::default());
    let router = if std::env::var("BRUNO_COMMUNITY_SUITE").as_deref() == Ok("moderation") {
        let router = isolated.cases(clock, reviewer).await?;
        isolated.db.execute_unprepared("WITH actor AS (
            INSERT INTO miniapp_identities (app_id, open_id)
            VALUES ('00000000-0000-0000-0000-000000000001', 'text-same-open-id') RETURNING app_id, id
        ) INSERT INTO precision_speed_community_moderation_maintainers (app_id,user_id)
          SELECT app_id,id FROM actor").await?;
        router
    } else {
        isolated.router(clock, reviewer, true).await?
    };
    println!("Bruno community fixture: http://{}", listener.addr()?);
    listener.serve(router).await
}
