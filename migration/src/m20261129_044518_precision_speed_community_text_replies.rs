use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
CREATE TABLE precision_speed_community_text_replies (
    id uuid PRIMARY KEY,
    app_id uuid NOT NULL,
    post_id uuid NOT NULL,
    user_id uuid NOT NULL,
    body text NOT NULL,
    state text NOT NULL CHECK (state IN ('published', 'takenDown', 'deleted')),
    published_at_ms bigint NOT NULL CHECK (published_at_ms BETWEEN 0 AND 9007199254740991),
    removed_at_ms bigint,
    FOREIGN KEY (app_id, post_id) REFERENCES precision_speed_community_text_posts(app_id, id),
    FOREIGN KEY (app_id, user_id) REFERENCES precision_speed_community_text_profiles(app_id, user_id)
);
CREATE INDEX ps_community_text_reply_feed
    ON precision_speed_community_text_replies (app_id, post_id, published_at_ms, id);
CREATE INDEX ps_community_text_reply_author
    ON precision_speed_community_text_replies (app_id, user_id);
"#).await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_community_text_replies"))
                .to_owned(),
        )
        .await
    }
}
