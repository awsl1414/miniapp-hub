ALTER TABLE precision_speed_private_rounds
    ADD CONSTRAINT precision_speed_private_rounds_scope_result_key UNIQUE (deployment_id, app_id, result_id);

CREATE TABLE precision_speed_public_results (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    result_id uuid NOT NULL,
    generation uuid NOT NULL,
    publication_id uuid UNIQUE,
    source_revision uuid,
    material jsonb,
    completed_at_ms bigint,
    published_at_ms bigint,
    PRIMARY KEY (deployment_id, app_id, result_id),
    FOREIGN KEY (deployment_id, app_id, result_id)
        REFERENCES precision_speed_private_rounds (deployment_id, app_id, result_id) ON DELETE RESTRICT,
    CHECK (CASE WHEN publication_id IS NULL THEN
        source_revision IS NULL AND material IS NULL AND completed_at_ms IS NULL AND published_at_ms IS NULL
    ELSE
        publication_id <> result_id AND substring(publication_id::text FROM 15 FOR 1) = '4'
        AND substring(publication_id::text FROM 20 FOR 1) IN ('8', '9', 'a', 'b')
        AND source_revision IS NOT NULL AND material IS NOT NULL AND jsonb_typeof(material) = 'object'
        AND completed_at_ms IS NOT NULL AND completed_at_ms BETWEEN 0 AND 9007198649940991
        AND published_at_ms IS NOT NULL AND published_at_ms >= completed_at_ms
        AND published_at_ms - completed_at_ms < 604800000
    END)
);

CREATE INDEX precision_speed_public_results_order ON precision_speed_public_results
    (deployment_id, app_id, completed_at_ms DESC, published_at_ms DESC, publication_id DESC)
    WHERE publication_id IS NOT NULL;

CREATE TABLE precision_speed_public_actions (
    subject_id bigint NOT NULL REFERENCES precision_speed_reporting_subjects (id),
    action smallint NOT NULL CHECK (action IN (1, 2)),
    action_id uuid NOT NULL,
    result_id uuid NOT NULL,
    intent bytea NOT NULL CHECK (octet_length(intent) = 32),
    session_id uuid NOT NULL,
    applied_at_ms bigint NOT NULL CHECK (applied_at_ms >= 0),
    lookup_until_ms bigint NOT NULL CHECK (lookup_until_ms > applied_at_ms AND lookup_until_ms <= 9007199254740991),
    effect jsonb NOT NULL CHECK (jsonb_typeof(effect) = 'object'),
    PRIMARY KEY (subject_id, action, action_id)
);
