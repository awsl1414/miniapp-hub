use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
CREATE TABLE precision_speed_community_moderation_reports (
    id uuid PRIMARY KEY,
    app_id uuid NOT NULL,
    case_id uuid NOT NULL,
    reporter_id uuid NOT NULL,
    reason text NOT NULL CHECK (reason IN ('spam', 'personalInfo', 'inappropriate', 'other')),
    reported_at_ms bigint NOT NULL CHECK (reported_at_ms BETWEEN 0 AND 9007199254740991),
    UNIQUE (app_id, case_id, reporter_id),
    FOREIGN KEY (app_id, case_id) REFERENCES precision_speed_community_moderation_cases(app_id, id),
    FOREIGN KEY (app_id, reporter_id) REFERENCES miniapp_identities(app_id, id)
);
CREATE INDEX ps_mod_reports_feed ON precision_speed_community_moderation_reports (app_id, reported_at_ms DESC, id DESC);
CREATE INDEX ps_mod_reports_reporter ON precision_speed_community_moderation_reports (app_id, reporter_id);
"#).await?;
        Ok(())
    }
    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_community_moderation_reports"))
                .to_owned(),
        )
        .await
    }
}
