ALTER TABLE precision_speed_community_text_posts
    ADD CONSTRAINT ps_topic_post_revision UNIQUE (app_id, id, revision);

CREATE TABLE precision_speed_community_topic_names (
    app_id uuid NOT NULL REFERENCES miniapp_applications(id),
    id uuid NOT NULL,
    normalized_name text COLLATE "C" NOT NULL CHECK (octet_length(normalized_name) BETWEEN 1 AND 2048),
    display_name text NOT NULL CHECK (octet_length(display_name) BETWEEN 1 AND 2048),
    public_post_count bigint NOT NULL CHECK (public_post_count BETWEEN 0 AND 9007199254740991),
    last_published_at_ms bigint CHECK (last_published_at_ms BETWEEN 0 AND 9007199254740991),
    CHECK ((public_post_count = 0) = (last_published_at_ms IS NULL)),
    PRIMARY KEY (app_id, id),
    CONSTRAINT ps_topic_unique_name UNIQUE (app_id, normalized_name)
);
CREATE INDEX ps_topic_active_keys ON precision_speed_community_topic_names (app_id, normalized_name)
    WHERE public_post_count > 0;
CREATE INDEX ps_topic_active_recent ON precision_speed_community_topic_names (app_id, last_published_at_ms DESC, id DESC)
    WHERE public_post_count > 0;

CREATE TABLE precision_speed_community_topic_snapshots (
    app_id uuid NOT NULL,
    post_id uuid NOT NULL,
    revision bigint NOT NULL,
    reviewed_choices jsonb NOT NULL CHECK (jsonb_array_length(reviewed_choices) BETWEEN 0 AND 5),
    PRIMARY KEY (app_id, post_id, revision),
    FOREIGN KEY (app_id, post_id, revision)
        REFERENCES precision_speed_community_text_posts (app_id, id, revision) ON DELETE CASCADE
);

CREATE TABLE precision_speed_community_topic_links (
    app_id uuid NOT NULL,
    post_id uuid NOT NULL,
    topic_id uuid NOT NULL,
    revision bigint NOT NULL,
    position integer NOT NULL CHECK (position BETWEEN 0 AND 4),
    published_at_ms bigint NOT NULL CHECK (published_at_ms BETWEEN 0 AND 9007199254740991),
    PRIMARY KEY (app_id, post_id, topic_id),
    UNIQUE (app_id, post_id, position),
    FOREIGN KEY (app_id, post_id, revision)
        REFERENCES precision_speed_community_text_posts (app_id, id, revision) ON DELETE RESTRICT,
    FOREIGN KEY (app_id, topic_id) REFERENCES precision_speed_community_topic_names (app_id, id)
);
CREATE INDEX ps_topic_public_feed
    ON precision_speed_community_topic_links (app_id, topic_id, published_at_ms DESC, post_id DESC);
