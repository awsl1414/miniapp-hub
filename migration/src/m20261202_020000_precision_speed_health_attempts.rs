use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// 新增健康测量的尝试账本，供轮换选择使用。
///
/// 该表只是调度辅助状态：它不参与候选投影，丢失后下一轮会按节点 ID 重新
/// 覆盖，不会让已失效的健康证据复活。
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(include_str!(
                "m20261202_020000_precision_speed_health_attempts_up.sql"
            ))
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(include_str!(
                "m20261202_020000_precision_speed_health_attempts_down.sql"
            ))
            .await?;
        Ok(())
    }
}
