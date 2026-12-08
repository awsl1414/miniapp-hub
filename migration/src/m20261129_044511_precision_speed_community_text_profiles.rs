use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                r#"
CREATE TABLE precision_speed_community_text_profiles (
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    nickname text NOT NULL,
    PRIMARY KEY (app_id, user_id),
    UNIQUE (app_id, nickname),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id)
);
"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_community_text_profiles"))
                .to_owned(),
        )
        .await
    }
}
