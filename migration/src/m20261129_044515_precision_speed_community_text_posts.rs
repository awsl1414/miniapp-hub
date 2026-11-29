use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
CREATE TABLE precision_speed_community_text_posts (
    id uuid PRIMARY KEY,
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    draft_id text COLLATE "C" NOT NULL,
    draft_digest bytea NOT NULL CHECK (octet_length(draft_digest) = 32),
    category text COLLATE "C" NOT NULL,
    title text NOT NULL,
    body text NOT NULL,
    revision bigint NOT NULL CHECK (revision BETWEEN 1 AND 9007199254740991),
    state text NOT NULL CHECK (state IN ('published', 'pending', 'rejected', 'reviewUnavailable', 'takenDown', 'deleted')),
    submitted_at_ms bigint NOT NULL CHECK (submitted_at_ms BETWEEN 0 AND 9007199254740991),
    published_at_ms bigint CHECK (published_at_ms BETWEEN submitted_at_ms AND 9007199254740991),
    removed_at_ms bigint,
    reply_count bigint NOT NULL CHECK (reply_count BETWEEN 0 AND 9007199254740991),
    review_fields jsonb NOT NULL CHECK (jsonb_typeof(review_fields) = 'array'),
    CHECK (state <> 'published' OR published_at_ms IS NOT NULL),
    CHECK (state = 'published' OR reply_count = 0),
    UNIQUE (app_id, id),
    UNIQUE (app_id, user_id, draft_digest),
    FOREIGN KEY (app_id, user_id) REFERENCES precision_speed_community_text_profiles(app_id, user_id)
);
CREATE INDEX ps_community_text_feed
    ON precision_speed_community_text_posts (app_id, published_at_ms DESC, id DESC)
    WHERE published_at_ms IS NOT NULL;
CREATE INDEX ps_community_text_category_feed
    ON precision_speed_community_text_posts (app_id, category, published_at_ms DESC, id DESC)
    WHERE published_at_ms IS NOT NULL;
CREATE INDEX ps_community_text_author_feed
    ON precision_speed_community_text_posts (app_id, user_id, submitted_at_ms DESC, id DESC);
"#).await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_community_text_posts"))
                .to_owned(),
        )
        .await
    }
}
