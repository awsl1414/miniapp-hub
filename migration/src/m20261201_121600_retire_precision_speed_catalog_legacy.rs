use sea_orm_migration::prelude::*;

use super::{
    m20261129_042222_precision_speed_snapshots, m20261129_042326_precision_speed_admissions,
    m20261129_042326_precision_speed_catalogs, m20261129_174538_precision_speed_probe_budgets,
};

/// 退役旧固定目录、准入、快照与探测预算。
///
/// 这四张表在既有开发账本中已经执行过对应迁移，历史记录不能原地删除，
/// 因此用一笔向前迁移把表撤掉；回退时重放原迁移的表结构，不恢复任何数据。
#[derive(DeriveMigrationName)]
pub struct Migration;

async fn retire(m: &SchemaManager<'_>) -> Result<(), DbErr> {
    m.get_connection()
        .execute_unprepared(
            "DROP TABLE precision_speed_catalogs;
             DROP TABLE precision_speed_admissions;
             DROP TABLE precision_speed_snapshots;
             DROP TABLE precision_speed_probe_budgets;",
        )
        .await?;
    Ok(())
}

async fn restore(m: &SchemaManager<'_>) -> Result<(), DbErr> {
    m20261129_042222_precision_speed_snapshots::Migration
        .up(m)
        .await?;
    m20261129_042326_precision_speed_catalogs::Migration
        .up(m)
        .await?;
    m20261129_042326_precision_speed_admissions::Migration
        .up(m)
        .await?;
    m20261129_174538_precision_speed_probe_budgets::Migration
        .up(m)
        .await?;
    Ok(())
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        retire(m).await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        restore(m).await
    }
}
