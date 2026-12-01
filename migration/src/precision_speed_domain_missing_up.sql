CREATE TABLE precision_speed_domain_missing (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    app_id uuid NOT NULL,
    wechat_app_id text NOT NULL CHECK (wechat_app_id <> ''),
    authority text NOT NULL CHECK (authority <> ''),
    column_name text NOT NULL CHECK (column_name IN ('requestdomain', 'wsrequestdomain')),
    host text NOT NULL CHECK (octet_length(host) <= 253 AND host COLLATE "C" ~
        '^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'),
    port integer NOT NULL CHECK (port BETWEEN 0 AND 65535 AND (port <> 0 OR column_name = 'requestdomain')),
    first_domain_generation bigint NOT NULL CHECK (first_domain_generation > 0),
    first_missing_at_ms bigint NOT NULL CHECK (first_missing_at_ms >= 0),
    last_catalog_generation bigint NOT NULL CHECK (last_catalog_generation > 0),
    last_domain_generation bigint NOT NULL CHECK (last_domain_generation >= first_domain_generation),
    last_missing_at_ms bigint NOT NULL CHECK (last_missing_at_ms >= first_missing_at_ms),
    impact integer NOT NULL CHECK (impact BETWEEN 1 AND 1000),
    restored_domain_generation bigint CHECK (restored_domain_generation > last_domain_generation),
    restored_at_ms bigint CHECK (restored_at_ms >= last_missing_at_ms),
    CHECK ((restored_domain_generation IS NULL) = (restored_at_ms IS NULL))
);
CREATE UNIQUE INDEX precision_speed_domain_missing_open_key
    ON precision_speed_domain_missing (app_id, wechat_app_id, authority, column_name, host, port)
    WHERE restored_domain_generation IS NULL;
CREATE INDEX precision_speed_domain_missing_current
    ON precision_speed_domain_missing (app_id, wechat_app_id, authority, last_domain_generation, last_catalog_generation, id)
    WHERE restored_domain_generation IS NULL;
