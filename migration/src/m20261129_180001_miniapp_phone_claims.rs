use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                r#"
CREATE TABLE miniapp_phone_claims (
    app_id uuid NOT NULL REFERENCES miniapp_applications(id),
    digest bytea NOT NULL CHECK (octet_length(digest) = 32),
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (app_id, digest)
);
CREATE INDEX miniapp_phone_claim_expiry ON miniapp_phone_claims (expires_at, app_id, digest);
"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                r#"
LOCK TABLE miniapp_phone_claims IN ACCESS EXCLUSIVE MODE;
DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM miniapp_phone_claims) THEN
        RAISE EXCEPTION '手机号认领未清空，不允许回退';
    END IF;
END $$;
DROP TABLE miniapp_phone_claims;
"#,
            )
            .await?;
        Ok(())
    }
}
