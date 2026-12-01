use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "ALTER TABLE precision_speed_community_text_posts
                ADD CONSTRAINT ps_community_text_posts_no_pending CHECK (state <> 'pending')",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "ALTER TABLE precision_speed_community_text_posts
                DROP CONSTRAINT ps_community_text_posts_no_pending",
            )
            .await?;
        Ok(())
    }
}
