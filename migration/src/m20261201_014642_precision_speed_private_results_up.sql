CREATE TABLE precision_speed_reporting_subjects (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    subject_kind smallint NOT NULL CHECK (subject_kind IN (1, 2)),
    subject_id uuid NOT NULL,
    revision uuid NOT NULL UNIQUE DEFAULT gen_random_uuid(),
    generation bigint NOT NULL DEFAULT 0 CHECK (generation >= 0),
    state smallint NOT NULL DEFAULT 0 CHECK (state IN (0, 1, 2)),
    notice_version text,
    granted_at_ms bigint,
    expires_at_ms bigint,
    clock_floor_ms bigint NOT NULL DEFAULT 0 CHECK (clock_floor_ms BETWEEN 0 AND 9007199254740991),
    UNIQUE (deployment_id, app_id, subject_kind, subject_id),
    CHECK ((state = 0) = (generation = 0)),
    CHECK (CASE WHEN state = 1 THEN
        notice_version IS NOT NULL AND granted_at_ms IS NOT NULL AND expires_at_ms IS NOT NULL
        AND granted_at_ms >= 0 AND expires_at_ms > granted_at_ms AND expires_at_ms <= 9007199254740991
        ELSE notice_version IS NULL AND granted_at_ms IS NULL AND expires_at_ms IS NULL END)
);

CREATE TABLE precision_speed_private_rounds (
    origin_id bigint NOT NULL REFERENCES precision_speed_reporting_subjects (id),
    round_id uuid NOT NULL,
    owner_id bigint NOT NULL REFERENCES precision_speed_reporting_subjects (id),
    result_id uuid NOT NULL UNIQUE DEFAULT gen_random_uuid(),
    private_revision uuid NOT NULL DEFAULT gen_random_uuid(),
    consent_generation bigint NOT NULL CHECK (consent_generation > 0),
    consent_revision uuid NOT NULL,
    summary_digest bytea NOT NULL CHECK (octet_length(summary_digest) = 32),
    summary jsonb,
    method_revision text,
    comparison_key uuid UNIQUE DEFAULT gen_random_uuid(),
    saved_at_ms bigint NOT NULL CHECK (saved_at_ms >= 0),
    retained_until_ms bigint NOT NULL CHECK (retained_until_ms > saved_at_ms AND retained_until_ms <= 9007199254740991),
    replay_until_ms bigint NOT NULL CHECK (replay_until_ms > saved_at_ms AND replay_until_ms <= 9007199254740991),
    receipt_until_ms bigint NOT NULL CHECK (receipt_until_ms > saved_at_ms AND receipt_until_ms <= 9007199254740991),
    deleted_at_ms bigint CHECK (deleted_at_ms >= saved_at_ms AND deleted_at_ms < retained_until_ms),
    PRIMARY KEY (origin_id, round_id),
    CHECK ((deleted_at_ms IS NULL AND summary IS NOT NULL AND method_revision IS NOT NULL AND comparison_key IS NOT NULL)
        OR (deleted_at_ms IS NOT NULL AND summary IS NULL AND method_revision IS NULL AND comparison_key IS NULL))
);

CREATE INDEX precision_speed_private_rounds_owner ON precision_speed_private_rounds (owner_id, result_id);

CREATE TABLE precision_speed_private_actions (
    subject_scope_id bigint NOT NULL REFERENCES precision_speed_reporting_subjects (id),
    action smallint NOT NULL CHECK (action IN (1, 2, 3)),
    action_id uuid NOT NULL,
    expected_revision text NOT NULL,
    notice_version text,
    target_result_id uuid,
    outcome_revision uuid,
    outcome_generation bigint,
    outcome_expires_at_ms bigint,
    applied_at_ms bigint NOT NULL CHECK (applied_at_ms >= 0),
    lookup_until_ms bigint NOT NULL CHECK (lookup_until_ms > applied_at_ms AND lookup_until_ms <= 9007199254740991),
    PRIMARY KEY (subject_scope_id, action, action_id),
    CHECK (CASE WHEN action = 3 THEN
        target_result_id IS NOT NULL AND outcome_revision IS NULL AND outcome_generation IS NULL AND outcome_expires_at_ms IS NULL AND notice_version IS NULL
        ELSE target_result_id IS NULL AND outcome_revision IS NOT NULL AND outcome_generation IS NOT NULL AND outcome_generation > 0
          AND ((action = 1 AND notice_version IS NOT NULL AND outcome_expires_at_ms IS NOT NULL AND outcome_expires_at_ms > applied_at_ms AND outcome_expires_at_ms <= 9007199254740991)
            OR (action = 2 AND notice_version IS NULL AND outcome_expires_at_ms IS NULL)) END)
);
