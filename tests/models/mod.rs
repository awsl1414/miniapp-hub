// Loco 生成的模型测试依赖 insta 的快照设置。
use insta as _;

mod miniapp_applications;
mod miniapp_identities;
mod miniapp_sessions;

use miniapp_hub::platform::applications::{AppId, Binding, ensure_bindings};
use sea_orm::entity::prelude::*;

async fn truncate(scope: &crate::common::db::Scope) {
    crate::common::truncate_platform_fixtures(scope).await;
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
