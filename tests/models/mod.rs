// Loco 生成的模型测试依赖 insta 的快照设置。
use insta as _;

mod miniapp_applications;
mod miniapp_identities;
mod miniapp_sessions;

use loco_rs::testing::prelude::boot_test;
use miniapp_hub::{
    app::App,
    platform::applications::{AppId, Binding, ensure_bindings},
};
use sea_orm::entity::prelude::*;

async fn database() -> DatabaseConnection {
    assert!(
        std::env::var("TEST_DATABASE_URL").is_ok_and(|url| !url.trim().is_empty()),
        "模型测试需要显式指定独立的 TEST_DATABASE_URL"
    );
    let db = boot_test::<App>().await.unwrap().app_context.db;
    truncate(&db).await;
    db
}

async fn truncate(db: &DatabaseConnection) {
    db.execute_unprepared("TRUNCATE precision_speed_admissions, miniapp_sessions, miniapp_identities, miniapp_applications")
        .await
        .unwrap();
}

fn binding(id: u128, key: &str, wechat_app_id: &str) -> Binding {
    Binding::new(
        AppId::new(Uuid::from_u128(id)).unwrap(),
        key.to_owned(),
        wechat_app_id.to_owned(),
    )
    .unwrap()
}

async fn two_apps(db: &DatabaseConnection) -> (AppId, AppId) {
    let a = binding(1, "app-a", "wxA");
    let b = binding(2, "app-b", "wxB");
    let ids = (a.id(), b.id());
    ensure_bindings(db, &[a, b]).await.unwrap();
    ids
}
