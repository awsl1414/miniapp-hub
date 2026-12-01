CREATE TABLE precision_speed_fact_batches (
    app_id uuid NOT NULL,
    stream text NOT NULL CHECK (stream IN ('catalog', 'domains')),
    authority text NOT NULL CHECK (authority <> ''),
    wechat_app_id text NOT NULL CHECK (wechat_app_id <> ''),
    generation bigint NOT NULL CHECK (generation > 0),
    batch_id text NOT NULL CHECK (batch_id <> ''),
    fingerprint bytea NOT NULL CHECK (octet_length(fingerprint) = 32),
    observed_at_ms bigint NOT NULL CHECK (observed_at_ms >= 0),
    recorded_at_ms bigint NOT NULL CHECK (recorded_at_ms >= observed_at_ms),
    expires_at_ms bigint CHECK (
        expires_at_ms > recorded_at_ms AND expires_at_ms <= 9007199254740991
    ),
    PRIMARY KEY (app_id, stream, generation),
    UNIQUE (app_id, stream, batch_id)
);
CREATE TABLE precision_speed_fact_heads (
    app_id uuid NOT NULL,
    stream text NOT NULL CHECK (stream IN ('catalog', 'domains')),
    generation bigint,
    payload jsonb,
    PRIMARY KEY (app_id, stream),
    CHECK (payload IS NULL OR generation IS NOT NULL),
    FOREIGN KEY (app_id, stream, generation)
        REFERENCES precision_speed_fact_batches (app_id, stream, generation)
);
