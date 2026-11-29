#![allow(elided_lifetimes_in_paths)]
#![allow(clippy::wildcard_imports)]
// Loco 生成的迁移依赖 loco_rs::schema，保留依赖可直接编译首个迁移。
use loco_rs as _;
pub use sea_orm_migration::prelude::*;

mod m20261129_030556_miniapp_applications;
mod m20261129_030601_miniapp_identities;
mod m20261129_030606_miniapp_sessions;
mod m20261129_042222_precision_speed_snapshots;
mod m20261129_042326_precision_speed_admissions;
mod m20261129_042326_precision_speed_catalogs;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261129_030556_miniapp_applications::Migration),
            Box::new(m20261129_030601_miniapp_identities::Migration),
            Box::new(m20261129_030606_miniapp_sessions::Migration),
            Box::new(m20261129_042222_precision_speed_snapshots::Migration),
            Box::new(m20261129_042326_precision_speed_catalogs::Migration),
            Box::new(m20261129_042326_precision_speed_admissions::Migration),
            // inject-above：Loco 生成器在此注册迁移。
        ]
    }
}
