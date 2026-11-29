use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                r#"
CREATE TABLE miniapp_private_files (
    id uuid PRIMARY KEY,
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    purpose smallint NOT NULL CHECK (purpose BETWEEN 1 AND 3),
    session_id bigint NOT NULL CHECK (session_id > 0),
    grant_digest bytea NOT NULL CHECK (octet_length(grant_digest) = 32),
    max_bytes integer NOT NULL CHECK (max_bytes BETWEEN 1 AND 20000000),
    expires_at bigint NOT NULL CHECK (expires_at > 0),
    released boolean NOT NULL DEFAULT false,
    pending uuid,
    staged uuid,
    sealed uuid,
    lease uuid,
    lease_until bigint,
    CHECK ((lease IS NULL) = (lease_until IS NULL)),
    CHECK (sealed IS NULL OR (pending IS NULL AND staged IS NULL AND lease IS NULL)),
    CHECK (NOT released OR (pending IS NULL AND staged IS NULL AND sealed IS NULL AND lease IS NULL)),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id),
    UNIQUE (id, app_id, user_id, purpose)
);
CREATE INDEX miniapp_private_files_identity_idx ON miniapp_private_files(app_id, user_id);
CREATE TABLE miniapp_private_file_generations (
    id uuid PRIMARY KEY,
    slot_id uuid NOT NULL,
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    purpose smallint NOT NULL,
    is_pair boolean NOT NULL,
    object_a bytea,
    length_a integer,
    format_a smallint,
    object_b bytea,
    length_b integer,
    format_b smallint,
    reap_at bigint,
    deleted_at bigint,
    reap_started boolean NOT NULL DEFAULT false,
    reap_token uuid,
    reap_until bigint,
    CHECK ((reap_token IS NULL) = (reap_until IS NULL)),
    CHECK ((object_a IS NULL) = (length_a IS NULL)),
    CHECK ((object_b IS NULL) = (length_b IS NULL)),
    CHECK ((object_b IS NULL) = (format_b IS NULL)),
    CHECK ((format_a IS NOT NULL) = (is_pair AND object_a IS NOT NULL)),
    CHECK (NOT is_pair OR (object_a IS NULL) = (object_b IS NULL)),
    CHECK (is_pair OR object_b IS NULL),
    CHECK (object_a IS NULL OR octet_length(object_a) = 32),
    CHECK (object_b IS NULL OR octet_length(object_b) = 32),
    CHECK (length_a BETWEEN 1 AND CASE WHEN is_pair THEN 5242880 ELSE 20000000 END),
    CHECK (length_b BETWEEN 1 AND 524288),
    CHECK (format_a IN (1,2)),
    CHECK (format_b IN (1,2)),
    CHECK (deleted_at IS NULL OR (reap_started AND reap_at IS NULL)),
    FOREIGN KEY (slot_id, app_id, user_id, purpose)
        REFERENCES miniapp_private_files (id, app_id, user_id, purpose),
    UNIQUE (slot_id, id)
);
ALTER TABLE miniapp_private_files
    ADD FOREIGN KEY (id, pending) REFERENCES miniapp_private_file_generations (slot_id, id),
    ADD FOREIGN KEY (id, staged) REFERENCES miniapp_private_file_generations (slot_id, id),
    ADD FOREIGN KEY (id, sealed) REFERENCES miniapp_private_file_generations (slot_id, id),
    ADD FOREIGN KEY (id, lease) REFERENCES miniapp_private_file_generations (slot_id, id);
CREATE INDEX miniapp_private_file_generations_reap_idx
    ON miniapp_private_file_generations(reap_at, id) WHERE reap_at IS NOT NULL;
"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "DROP TABLE miniapp_private_file_generations, miniapp_private_files",
            )
            .await?;
        Ok(())
    }
}
