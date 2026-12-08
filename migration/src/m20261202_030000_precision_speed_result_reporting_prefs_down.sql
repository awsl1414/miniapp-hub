DROP TABLE IF EXISTS precision_speed_result_reporting_prefs;

-- 恢复同意代次列；回退后数据为空，使用可用的默认值即可，不重放历史同意事实。
ALTER TABLE precision_speed_private_actions
    ADD COLUMN notice_version text,
    ADD COLUMN outcome_revision uuid,
    ADD COLUMN outcome_generation bigint,
    ADD COLUMN outcome_expires_at_ms bigint;

ALTER TABLE precision_speed_private_rounds
    ADD COLUMN consent_generation bigint NOT NULL DEFAULT 1 CHECK (consent_generation > 0),
    ADD COLUMN consent_revision uuid NOT NULL DEFAULT gen_random_uuid();

-- 已有主体行回退为「未授予」，不回放历史同意；随后恢复原结构的跨列约束。
ALTER TABLE precision_speed_reporting_subjects
    ADD COLUMN state smallint NOT NULL DEFAULT 0 CHECK (state IN (0, 1, 2)),
    ADD COLUMN generation bigint NOT NULL DEFAULT 0 CHECK (generation >= 0),
    ADD COLUMN notice_version text,
    ADD COLUMN granted_at_ms bigint,
    ADD COLUMN expires_at_ms bigint,
    ADD CONSTRAINT precision_speed_reporting_subjects_state_generation_check
        CHECK ((state = 0) = (generation = 0)),
    ADD CONSTRAINT precision_speed_reporting_subjects_grant_shape_check CHECK (CASE WHEN state = 1 THEN
        notice_version IS NOT NULL AND granted_at_ms IS NOT NULL AND expires_at_ms IS NOT NULL
        AND granted_at_ms >= 0 AND expires_at_ms > granted_at_ms AND expires_at_ms <= 9007199254740991
        ELSE notice_version IS NULL AND granted_at_ms IS NULL AND expires_at_ms IS NULL END);

-- 结构与原始迁移一致的三用途登记表；不插入任何批准数据。
CREATE TABLE precision_speed_result_notices (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    revision text COLLATE "C" NOT NULL
        CHECK (revision COLLATE "C" ~ '^[A-Za-z0-9._-]{1,128}$'),
    recipient text NOT NULL CHECK (recipient <> ''),
    purpose_text text NOT NULL CHECK (purpose_text <> ''),
    fields jsonb NOT NULL CHECK (jsonb_typeof(fields) = 'array'),
    retention_ms bigint NOT NULL CHECK (retention_ms BETWEEN 1 AND 9007199254740991),
    withdrawal_text text NOT NULL CHECK (withdrawal_text <> ''),
    deletion_text text NOT NULL CHECK (deletion_text <> ''),
    approved_at_ms bigint NOT NULL CHECK (approved_at_ms >= 0),
    ends_at_ms bigint NOT NULL CHECK (ends_at_ms > approved_at_ms AND ends_at_ms <= 9007199254740991),
    withdrawn_at_ms bigint CHECK (withdrawn_at_ms > approved_at_ms AND withdrawn_at_ms <= 9007199254740991),
    PRIMARY KEY (deployment_id, app_id, revision)
);

CREATE TABLE precision_speed_result_purposes (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('reporting', 'leaderboard', 'comparison')),
    notice_revision text NOT NULL,
    state text NOT NULL CHECK (state IN ('approved', 'denied', 'withdrawn')),
    updated_at_ms bigint NOT NULL CHECK (updated_at_ms >= 0),
    PRIMARY KEY (deployment_id, app_id, purpose),
    FOREIGN KEY (deployment_id, app_id, notice_revision)
        REFERENCES precision_speed_result_notices (deployment_id, app_id, revision)
);

CREATE TABLE precision_speed_result_policies (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('reporting', 'leaderboard', 'comparison')),
    max_future_skew_ms bigint NOT NULL CHECK (max_future_skew_ms <= 9007199254740991),
    max_submit_age_ms bigint NOT NULL CHECK (max_submit_age_ms BETWEEN 1 AND 9007199254740991),
    guest_ttl_ms bigint NOT NULL CHECK (guest_ttl_ms BETWEEN 1 AND 9007199254740991),
    claim_ticket_ttl_ms bigint NOT NULL CHECK (claim_ticket_ttl_ms BETWEEN 1 AND 9007199254740991),
    receipt_ttl_ms bigint NOT NULL CHECK (receipt_ttl_ms BETWEEN 1 AND 9007199254740991),
    updated_at_ms bigint NOT NULL CHECK (updated_at_ms >= 0),
    PRIMARY KEY (deployment_id, app_id, purpose),
    FOREIGN KEY (deployment_id, app_id, purpose)
        REFERENCES precision_speed_result_purposes (deployment_id, app_id, purpose)
);

CREATE TABLE precision_speed_result_registrations (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('reporting', 'leaderboard', 'comparison')),
    node text COLLATE "C" NOT NULL CHECK (node COLLATE "C" ~ '^[A-Za-z0-9._-]{1,128}$'),
    method text COLLATE "C" NOT NULL CHECK (method COLLATE "C" ~ '^[A-Za-z0-9._-]{1,128}$'),
    revision text COLLATE "C" NOT NULL
        CHECK (revision COLLATE "C" ~ '^[A-Za-z0-9._-]{1,128}$'),
    node_label text NOT NULL CHECK (node_label <> ''),
    valid_from_ms bigint NOT NULL CHECK (valid_from_ms >= 0),
    ends_at_ms bigint NOT NULL CHECK (ends_at_ms > valid_from_ms AND ends_at_ms <= 9007199254740991),
    max_download_bps bigint NOT NULL CHECK (max_download_bps BETWEEN 1 AND 9007199254740991),
    max_upload_bps bigint NOT NULL CHECK (max_upload_bps BETWEEN 1 AND 9007199254740991),
    max_latency_ms bigint NOT NULL CHECK (max_latency_ms BETWEEN 0 AND 9007199254740991),
    retired_at_ms bigint CHECK (retired_at_ms >= valid_from_ms AND retired_at_ms <= 9007199254740991),
    PRIMARY KEY (deployment_id, app_id, purpose, node, method, revision),
    FOREIGN KEY (deployment_id, app_id, purpose)
        REFERENCES precision_speed_result_purposes (deployment_id, app_id, purpose)
);
