use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(r#"
CREATE TABLE miniapp_media_review_attempts (
    app_id uuid NOT NULL,
    subject_id uuid NOT NULL,
    attempt_id uuid NOT NULL,
    business_version uuid NOT NULL,
    slot_id uuid NOT NULL,
    purpose smallint NOT NULL CHECK (purpose IN (1, 2)),
    session_id bigint NOT NULL CHECK (session_id > 0),
    staged_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    image_generation uuid NOT NULL,
    image_digest bytea NOT NULL CHECK (octet_length(image_digest) = 32),
    image_format text NOT NULL CHECK (image_format IN ('jpeg', 'png')),
    image_bytes integer NOT NULL CHECK (image_bytes BETWEEN 1 AND 10000000),
    scene smallint NOT NULL CHECK ((purpose = 2 AND scene = 1) OR (purpose = 1 AND scene IN (2, 3))),
    phase text NOT NULL DEFAULT 'staged'
        CHECK (phase IN ('staged', 'sending', 'accepted', 'unknown', 'rejected', 'not_sent')),
    intent_at timestamptz,
    deadline_at timestamptz,
    ticket_until timestamptz,
    ticket_digest bytea CHECK (octet_length(ticket_digest) = 32),
    trace_id text COLLATE "C" CHECK (trace_id ~ '^[!-~]{1,128}$'),
    verdict text CHECK (verdict IN ('pass', 'review', 'risky', 'unclear')),
    revoked_at timestamptz,
    conflict_at timestamptz,
    published_at timestamptz,
    PRIMARY KEY (app_id, attempt_id),
    FOREIGN KEY (app_id, subject_id) REFERENCES miniapp_identities (app_id, id),
    UNIQUE (app_id, subject_id, business_version, image_generation),
    UNIQUE (app_id, trace_id),
    UNIQUE (ticket_digest),
    CHECK ((phase = 'staged' AND intent_at IS NULL AND deadline_at IS NULL
                AND ticket_until IS NULL AND ticket_digest IS NULL)
        OR (phase <> 'staged' AND intent_at IS NOT NULL AND deadline_at IS NOT NULL
                AND ticket_until IS NOT NULL AND ticket_digest IS NOT NULL
                AND deadline_at = intent_at + interval '35 minutes'
                AND ticket_until > intent_at AND ticket_until <= intent_at + interval '40 minutes')),
    CHECK ((phase = 'accepted') = (trace_id IS NOT NULL)),
    CHECK (verdict IS NULL OR phase = 'accepted'),
    CHECK (published_at IS NULL OR (verdict IS NOT NULL AND verdict = 'pass'))
);
CREATE INDEX miniapp_media_review_pending_idx
    ON miniapp_media_review_attempts (app_id, staged_at, attempt_id)
    WHERE phase = 'staged' AND revoked_at IS NULL;
CREATE TABLE miniapp_media_review_receipts (
    app_id uuid NOT NULL REFERENCES miniapp_applications (id),
    trace_id text COLLATE "C" NOT NULL CHECK (trace_id ~ '^[!-~]{1,128}$'),
    verdict text NOT NULL CHECK (verdict IN ('pass', 'review', 'risky', 'unclear')),
    signed_seconds bigint NOT NULL CHECK (signed_seconds >= 0),
    received_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL CHECK (expires_at > received_at),
    conflict_at timestamptz,
    PRIMARY KEY (app_id, trace_id)
);
CREATE INDEX miniapp_media_review_receipt_expiry_idx
    ON miniapp_media_review_receipts (expires_at, app_id, trace_id);
"#).await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(
            "DROP TABLE miniapp_media_review_receipts; DROP TABLE miniapp_media_review_attempts;",
        ).await?;
        Ok(())
    }
}
