use sea_orm_migration::prelude::*;

/// 补齐投影额外需要的三类发布证据。
///
/// 旧固定目录与准入表已在前一笔迁移中退役；这里只新增端点技术事实、
/// 健康与计量，不含任何许可或批准列。回退会删除这三张表，因此只在
/// 未生产使用、显式回滚时执行。
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(include_str!("precision_speed_publication_evidence_up.sql"))
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(include_str!(
                "precision_speed_publication_evidence_down.sql"
            ))
            .await?;
        Ok(())
    }
}
