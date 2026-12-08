use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(
            r#"
CREATE TABLE miniapp_customer_service_inboxes (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    app_id uuid NOT NULL REFERENCES miniapp_applications (id) ON DELETE CASCADE,
    message_id text COLLATE "C" NOT NULL CHECK (
        message_id ~ '^[1-9][0-9]{0,19}$'
        AND (length(message_id) < 20 OR message_id <= '18446744073709551615')
    ),
    created_seconds bigint,
    received_seconds bigint NOT NULL CHECK (received_seconds > 0),
    expires_seconds bigint NOT NULL CHECK (expires_seconds > received_seconds),
    sender text COLLATE "C",
    content text COLLATE "C",
    conflict_seconds bigint CHECK (conflict_seconds >= received_seconds AND conflict_seconds < expires_seconds),
    UNIQUE (app_id, message_id),
    CHECK (
        (created_seconds IS NULL AND sender IS NULL AND content IS NULL AND conflict_seconds IS NULL)
        OR (created_seconds IS NOT NULL AND created_seconds > 0 AND created_seconds <= received_seconds
            AND sender IS NOT NULL AND octet_length(sender) BETWEEN 1 AND 128
            AND content IS NOT NULL AND octet_length(content) BETWEEN 1 AND 4096)
    )
);
CREATE INDEX miniapp_customer_service_inboxes_expiry_idx
    ON miniapp_customer_service_inboxes (app_id, expires_seconds, id);
"#,
        ).await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("miniapp_customer_service_inboxes"))
                .to_owned(),
        )
        .await
    }
}
