use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                r#"
ALTER TABLE miniapp_privacy_consents DROP CONSTRAINT miniapp_privacy_consents_purpose_check,
    ADD CHECK (purpose IN ('nickname', 'phone'));

CREATE TABLE miniapp_phone_policies (
    app_id uuid PRIMARY KEY REFERENCES miniapp_applications(id),
    notice_version text,
    claim_key_tag bytea NOT NULL CHECK (octet_length(claim_key_tag) = 32),
    FOREIGN KEY (app_id, notice_version) REFERENCES miniapp_privacy_notices(app_id, version)
);

CREATE TABLE miniapp_phone_key_versions (
    app_id uuid NOT NULL REFERENCES miniapp_phone_policies(app_id),
    key_version integer NOT NULL CHECK (key_version > 0),
    key_tag bytea NOT NULL CHECK (octet_length(key_tag) = 32),
    PRIMARY KEY (app_id, key_version)
);

CREATE TABLE miniapp_phone_attempts (
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    attempt_id uuid NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (app_id, user_id),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id)
);
CREATE INDEX miniapp_phone_attempt_expiry ON miniapp_phone_attempts (expires_at, app_id, user_id);

CREATE TABLE miniapp_phone_bindings (
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose = 'phone'),
    notice_version text NOT NULL CHECK (notice_version ~ '^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$'),
    grant_event bigint NOT NULL CHECK (grant_event > 0),
    key_version integer NOT NULL CHECK (key_version > 0),
    nonce bytea NOT NULL CHECK (octet_length(nonce) = 12),
    ciphertext bytea NOT NULL CHECK (octet_length(ciphertext) BETWEEN 19 AND 32),
    verified_at_ms bigint NOT NULL CHECK (verified_at_ms > 0),
    PRIMARY KEY (app_id, user_id),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id)
);
"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
LOCK TABLE miniapp_phone_policies, miniapp_phone_key_versions, miniapp_phone_bindings, miniapp_phone_attempts, miniapp_privacy_consents IN ACCESS EXCLUSIVE MODE;
DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM miniapp_phone_policies)
       OR EXISTS (SELECT 1 FROM miniapp_phone_bindings)
       OR EXISTS (SELECT 1 FROM miniapp_phone_attempts)
       OR EXISTS (SELECT 1 FROM miniapp_privacy_consents WHERE purpose = 'phone') THEN
        RAISE EXCEPTION '手机号业务曾启用或仍有数据，不允许回退';
    END IF;
END $$;
ALTER TABLE miniapp_privacy_consents DROP CONSTRAINT miniapp_privacy_consents_purpose_check,
    ADD CHECK (purpose = 'nickname');
DROP TABLE miniapp_phone_bindings, miniapp_phone_attempts, miniapp_phone_key_versions, miniapp_phone_policies;
"#).await?;
        Ok(())
    }
}
