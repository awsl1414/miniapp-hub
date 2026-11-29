use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
ALTER TABLE miniapp_private_file_generations
    ADD COLUMN unbound_until bigint,
    ADD COLUMN reference_id uuid,
    ADD COLUMN reference_released_at bigint,
    ADD COLUMN legacy_unknown boolean NOT NULL DEFAULT false;

UPDATE miniapp_private_file_generations SET legacy_unknown=true
WHERE is_pair AND object_a IS NOT NULL AND reap_at IS NULL AND deleted_at IS NULL;

ALTER TABLE miniapp_private_file_generations ADD CONSTRAINT private_file_reference_state CHECK (
    (NOT legacy_unknown OR (is_pair AND object_a IS NOT NULL AND reap_at IS NULL
        AND unbound_until IS NULL AND reference_id IS NULL AND NOT reap_started))
    AND (reference_released_at IS NULL OR (reference_id IS NOT NULL AND reference_released_at > 0))
    AND (unbound_until IS NULL OR reference_id IS NOT NULL OR reap_started OR reap_at = unbound_until)
    AND (reference_id IS NULL OR (is_pair AND object_a IS NOT NULL AND unbound_until IS NOT NULL))
    AND (unbound_until IS NULL OR (is_pair AND object_a IS NOT NULL AND unbound_until > 0))
    AND (reference_id IS NULL OR reference_released_at IS NOT NULL OR
        (reap_at IS NULL AND NOT reap_started AND deleted_at IS NULL))
    AND (NOT is_pair OR object_a IS NULL OR legacy_unknown OR reap_at IS NOT NULL
        OR deleted_at IS NOT NULL OR (reference_id IS NOT NULL AND reference_released_at IS NULL))
);
ALTER TABLE miniapp_private_files ALTER COLUMN grant_digest DROP NOT NULL;
CREATE INDEX private_file_slot_expiry_idx ON miniapp_private_files(expires_at,id) WHERE grant_digest IS NOT NULL;
CREATE INDEX private_file_slot_cleared_idx ON miniapp_private_files(expires_at,id) WHERE grant_digest IS NULL;
CREATE INDEX private_file_generation_receipt_idx ON miniapp_private_file_generations(deleted_at,id)
    WHERE deleted_at IS NOT NULL;
"#).await?;
        Ok(())
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration("私有文件引用迁移仅支持向前升级".into()))
    }
}
