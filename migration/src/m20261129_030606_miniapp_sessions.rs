use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared(
            r#"
CREATE TABLE miniapp_sessions (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    digest bytea NOT NULL CHECK (octet_length(digest) = 32),
    issued_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id),
    UNIQUE (app_id, digest)
)
"#,
        )
        .await?;
        db.execute_unprepared(
            r#"
CREATE INDEX miniapp_sessions_identity_idx ON miniapp_sessions (app_id, user_id)
"#,
        )
        .await?;
        db.execute_unprepared(
            r#"
CREATE INDEX miniapp_sessions_expired_idx ON miniapp_sessions (expires_at, id)
    WHERE revoked_at IS NULL
"#,
        )
        .await?;
        db.execute_unprepared(
            r#"
CREATE INDEX miniapp_sessions_revoked_idx ON miniapp_sessions (revoked_at, id)
    WHERE revoked_at IS NOT NULL
"#,
        )
        .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("miniapp_sessions"))
                .to_owned(),
        )
        .await
    }
}
