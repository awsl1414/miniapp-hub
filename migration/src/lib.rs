#![allow(elided_lifetimes_in_paths)]
#![allow(clippy::wildcard_imports)]
// Loco 生成的迁移依赖 loco_rs::schema，保留依赖可直接编译首个迁移。
use loco_rs as _;
pub use sea_orm_migration::prelude::*;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            // inject-above：Loco 生成器在此注册迁移。
        ]
    }
}
