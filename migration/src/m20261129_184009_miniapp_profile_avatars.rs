use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r"
            ALTER TABLE miniapp_privacy_consents DROP CONSTRAINT miniapp_privacy_consents_purpose_check,
                ADD CHECK (purpose IN ('nickname', 'phone', 'avatar'));
            ALTER TABLE miniapp_applications ADD COLUMN profile_avatar_enabled boolean NOT NULL DEFAULT false,
                ADD COLUMN profile_avatar_epoch bigint NOT NULL DEFAULT 0;
            ALTER TABLE miniapp_private_files ADD COLUMN profile_avatar_managed boolean NOT NULL DEFAULT false;
            CREATE TABLE miniapp_profile_avatars (
                id uuid PRIMARY KEY,
                app_id uuid NOT NULL,
                user_id uuid NOT NULL,
                notice_version text NOT NULL,
                grant_event bigint NOT NULL,
                capability_epoch bigint NOT NULL,
                session_id bigint NOT NULL CHECK (session_id > 0),
                input_format smallint NOT NULL CHECK (input_format BETWEEN 1 AND 3),
                generation uuid,
                digest bytea CHECK (octet_length(digest) = 32),
                receipt jsonb,
                state text NOT NULL DEFAULT 'reserved' CHECK (state IN ('reserved','pending','active','unknown','rejected','unavailable')),
                next_check_at timestamptz NOT NULL DEFAULT clock_timestamp(),
                FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id),
                CHECK ((state = 'reserved' AND generation IS NULL AND digest IS NULL AND receipt IS NULL)
                    OR (state <> 'reserved' AND generation IS NOT NULL AND digest IS NOT NULL AND receipt IS NOT NULL))
            );
            CREATE UNIQUE INDEX miniapp_profile_avatar_current ON miniapp_profile_avatars (app_id,user_id) WHERE state = 'active';
            CREATE UNIQUE INDEX miniapp_profile_avatar_candidate ON miniapp_profile_avatars (app_id,user_id) WHERE state <> 'active';
            CREATE INDEX miniapp_profile_avatar_check ON miniapp_profile_avatars (next_check_at,id);
            CREATE INDEX miniapp_profile_avatar_subject ON miniapp_profile_avatars (app_id,user_id);
            CREATE VIEW miniapp_profile_avatar_live_uploads AS
            SELECT av.id, av.app_id, av.user_id, av.session_id
            FROM miniapp_profile_avatars av JOIN miniapp_applications ap ON ap.id=av.app_id
            JOIN miniapp_privacy_consents c ON (c.app_id,c.user_id,c.notice_version,c.event_id)=(av.app_id,av.user_id,av.notice_version,av.grant_event)
            WHERE av.state IN ('reserved','pending') AND c.purpose='avatar' AND c.granted
              AND ap.profile_avatar_enabled AND av.capability_epoch=ap.profile_avatar_epoch
              AND av.notice_version = (SELECT version FROM miniapp_privacy_notices n WHERE n.app_id=av.app_id ORDER BY publication DESC LIMIT 1);
        ").await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r"
            LOCK TABLE miniapp_applications, miniapp_profile_avatars IN ACCESS EXCLUSIVE MODE;
            DO $$ BEGIN
                IF EXISTS (SELECT FROM miniapp_applications WHERE profile_avatar_epoch <> 0) THEN
                    RAISE EXCEPTION '头像曾启用，不支持破坏性迁移回退';
                END IF;
            END $$;
            DROP VIEW miniapp_profile_avatar_live_uploads;
            DROP TABLE miniapp_profile_avatars;
            ALTER TABLE miniapp_private_files DROP COLUMN profile_avatar_managed;
            ALTER TABLE miniapp_applications DROP COLUMN profile_avatar_enabled, DROP COLUMN profile_avatar_epoch;
            ALTER TABLE miniapp_privacy_consents DROP CONSTRAINT miniapp_privacy_consents_purpose_check,
                ADD CHECK (purpose IN ('nickname', 'phone'));
        ").await?;
        Ok(())
    }
}
