use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
ALTER TABLE precision_speed_community_text_replies ADD CONSTRAINT ps_mod_reply_app_id UNIQUE (app_id, id);
CREATE TABLE precision_speed_community_moderation_cases (
    id uuid PRIMARY KEY,
    app_id uuid NOT NULL REFERENCES miniapp_applications(id),
    post_id uuid,
    reply_id uuid,
    preview text NOT NULL,
    target_revision bigint NOT NULL CHECK (target_revision BETWEEN 1 AND 9007199254740991),
    processed_at_ms bigint,
    purge_at_ms bigint,
    outcome text CHECK (outcome IN ('takenDown', 'targetRemoved')),
    UNIQUE (app_id, id),
    UNIQUE (app_id, post_id),
    UNIQUE (app_id, reply_id),
    CHECK ((post_id IS NULL) <> (reply_id IS NULL)),
    CHECK ((outcome IS NULL) = (processed_at_ms IS NULL) AND (outcome IS NULL) = (purge_at_ms IS NULL)),
    FOREIGN KEY (app_id, post_id) REFERENCES precision_speed_community_text_posts(app_id, id),
    FOREIGN KEY (app_id, reply_id) REFERENCES precision_speed_community_text_replies(app_id, id)
);
CREATE INDEX ps_mod_case_expiry ON precision_speed_community_moderation_cases (purge_at_ms, id) WHERE purge_at_ms IS NOT NULL;
"#).await?;
        Ok(())
    }
    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_community_moderation_cases"))
                .to_owned(),
        )
        .await?;
        m.get_connection().execute_unprepared("ALTER TABLE precision_speed_community_text_replies DROP CONSTRAINT ps_mod_reply_app_id").await?;
        Ok(())
    }
}
