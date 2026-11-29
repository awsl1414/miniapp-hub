use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
CREATE TABLE miniapp_privacy_notices (
    app_id uuid NOT NULL REFERENCES miniapp_applications(id),
    version text NOT NULL CHECK (version ~ '^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$'),
    publication bigint GENERATED ALWAYS AS IDENTITY,
    purposes jsonb NOT NULL CHECK (jsonb_typeof(purposes) = 'array'),
    PRIMARY KEY (app_id, version)
);
CREATE INDEX miniapp_privacy_notice_current ON miniapp_privacy_notices (app_id, publication DESC);
CREATE FUNCTION miniapp_privacy_notice_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'published miniapp privacy notices are immutable';
END;
$$;
CREATE TRIGGER miniapp_privacy_notice_immutable
    BEFORE UPDATE OR DELETE ON miniapp_privacy_notices
    FOR EACH ROW EXECUTE FUNCTION miniapp_privacy_notice_immutable();

CREATE TABLE miniapp_profiles (
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision BETWEEN 1 AND 9007199254740991),
    nickname text CHECK (octet_length(nickname) BETWEEN 1 AND 1024 AND nickname IS NFC NORMALIZED),
    PRIMARY KEY (app_id, user_id),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id)
);
CREATE TABLE miniapp_privacy_consents (
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose = 'nickname'),
    notice_version text NOT NULL,
    granted boolean NOT NULL,
    acted_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    event_id bigint GENERATED ALWAYS AS IDENTITY,
    PRIMARY KEY (app_id, user_id, purpose),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id),
    FOREIGN KEY (app_id, notice_version) REFERENCES miniapp_privacy_notices(app_id, version)
);
CREATE INDEX miniapp_privacy_consent_notice ON miniapp_privacy_consents (app_id, notice_version);
CREATE TABLE miniapp_privacy_erase_fences (
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    generation uuid NOT NULL DEFAULT gen_random_uuid(),
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (app_id, user_id),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id)
);
CREATE INDEX miniapp_privacy_fence_expiry ON miniapp_privacy_erase_fences (expires_at, app_id, user_id);
"#).await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
DROP TABLE miniapp_privacy_erase_fences, miniapp_privacy_consents, miniapp_profiles, miniapp_privacy_notices;
DROP FUNCTION miniapp_privacy_notice_immutable();
"#).await?;
        Ok(())
    }
}
