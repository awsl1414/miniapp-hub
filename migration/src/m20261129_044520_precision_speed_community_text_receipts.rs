use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                r#"
CREATE TABLE precision_speed_community_text_receipts (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    operation text COLLATE "C" NOT NULL,
    action_key text COLLATE "C" NOT NULL CHECK (octet_length(action_key) BETWEEN 1 AND 128),
    payload_digest bytea NOT NULL CHECK (octet_length(payload_digest) = 32),
    result jsonb NOT NULL,
    purge_at_ms bigint NOT NULL,
    UNIQUE (app_id, user_id, operation, action_key),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id)
);
CREATE INDEX ps_community_text_receipt_expiry
    ON precision_speed_community_text_receipts (purge_at_ms, id);
"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_community_text_receipts"))
                .to_owned(),
        )
        .await
    }
}
