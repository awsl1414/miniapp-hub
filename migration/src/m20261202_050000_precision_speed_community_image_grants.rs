use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(include_str!(
                "m20261202_050000_precision_speed_community_image_grants.sql"
            ))
            .await?;
        Ok(())
    }

    /// 图票只是 300 秒能力位：回退即让全部未过期票同时失效，客户端按 `404` 重新申请。
    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "DROP TABLE precision_speed_community_media_grant_images;
                 DROP TABLE precision_speed_community_media_grants;",
            )
            .await?;
        Ok(())
    }
}
