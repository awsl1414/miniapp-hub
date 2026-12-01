CREATE TABLE precision_speed_community_media_reservations (
    id uuid PRIMARY KEY,
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    draft_id text COLLATE "C" NOT NULL,
    source_revision bigint CHECK (source_revision BETWEEN 1 AND 9007199254740991),
    local_image_id text COLLATE "C" NOT NULL CHECK (octet_length(local_image_id) BETWEEN 1 AND 128),
    format smallint NOT NULL CHECK (format IN (1, 2, 3)),
    size_bytes integer NOT NULL CHECK (size_bytes BETWEEN 1 AND 20000000),
    session_id bigint NOT NULL CHECK (session_id > 0),
    expires_at_ms bigint NOT NULL CHECK (expires_at_ms > 0),
    generation uuid,
    closed boolean NOT NULL DEFAULT false,
    occupied boolean NOT NULL DEFAULT false,
    CHECK (NOT occupied OR (generation IS NOT NULL AND NOT closed)),
    replaced_by uuid UNIQUE,
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id),
    CHECK (replaced_by IS NULL OR (closed AND replaced_by <> id))
);
CREATE UNIQUE INDEX ps_community_media_live_local
    ON precision_speed_community_media_reservations(app_id, user_id, draft_id, local_image_id)
    WHERE NOT closed;
CREATE INDEX ps_community_media_draft_local
    ON precision_speed_community_media_reservations(app_id, user_id, draft_id, local_image_id);
