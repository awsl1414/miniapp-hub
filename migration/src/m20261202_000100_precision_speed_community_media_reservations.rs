use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(include_str!(
                "m20261202_000100_precision_speed_community_media_reservations.sql"
            ))
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                r#"
DO $$ BEGIN
    LOCK TABLE precision_speed_community_media_reservations IN ACCESS EXCLUSIVE MODE;
    IF EXISTS (SELECT 1 FROM precision_speed_community_media_reservations) THEN
        RAISE EXCEPTION '图片预留不为空，禁止回退';
    END IF;
    DROP TABLE precision_speed_community_media_reservations;
END $$;
"#,
            )
            .await?;
        Ok(())
    }
}
