use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
CREATE TABLE precision_speed_community_moderation_actions (
    id uuid PRIMARY KEY,
    app_id uuid NOT NULL,
    case_id uuid NOT NULL,
    actor_id uuid NOT NULL,
    processed_at_ms bigint NOT NULL,
    UNIQUE (app_id, case_id),
    FOREIGN KEY (app_id, case_id) REFERENCES precision_speed_community_moderation_cases(app_id, id),
    FOREIGN KEY (app_id, actor_id) REFERENCES miniapp_identities(app_id, id)
);
CREATE INDEX ps_mod_actions_actor ON precision_speed_community_moderation_actions (app_id, actor_id);
"#).await?;
        Ok(())
    }
    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_community_moderation_actions"))
                .to_owned(),
        )
        .await
    }
}
