ALTER TABLE precision_speed_community_text_posts
    DROP CONSTRAINT precision_speed_community_text_posts_state_check,
    ADD CONSTRAINT precision_speed_community_text_posts_state_check CHECK
        (state IN ('published','rejected','reviewUnavailable','takenDown','deleted','media_pending_v1')),
    ADD CONSTRAINT ps_community_media_pending_private CHECK
        (state <> 'media_pending_v1' OR (published_at_ms IS NULL AND reply_count = 0 AND review_fields = '[]'::jsonb)),
    ADD CONSTRAINT ps_community_media_post_owner UNIQUE (app_id,id,revision,user_id,draft_id),
    ADD COLUMN media_pending_revision bigint GENERATED ALWAYS AS
        (CASE WHEN state = 'media_pending_v1' THEN revision END) STORED,
    ADD COLUMN media_pending_approved boolean GENERATED ALWAYS AS
        (CASE WHEN state = 'media_pending_v1' THEN true END) STORED;

ALTER TABLE precision_speed_community_media_reservations
    ADD CONSTRAINT ps_community_media_slot_exact UNIQUE (id,app_id,user_id,draft_id,session_id,generation);

CREATE TABLE precision_speed_community_media_admissions (
    app_id uuid NOT NULL,
    post_id uuid NOT NULL,
    revision bigint NOT NULL,
    user_id uuid NOT NULL,
    draft_id text COLLATE "C" NOT NULL,
    session_id bigint NOT NULL CHECK (session_id > 0),
    work_id uuid NOT NULL UNIQUE CHECK (work_id <> '00000000-0000-0000-0000-000000000000'),
    approved boolean NOT NULL,
    deadline_ms bigint NOT NULL CHECK (deadline_ms > 0),
    last_position smallint NOT NULL CHECK (last_position BETWEEN 0 AND 8),
    PRIMARY KEY (app_id,post_id,revision),
    UNIQUE (app_id,post_id,revision,approved),
    UNIQUE (work_id,app_id,user_id,draft_id,session_id,last_position,approved),
    FOREIGN KEY (app_id,post_id,revision,user_id,draft_id)
        REFERENCES precision_speed_community_text_posts(app_id,id,revision,user_id,draft_id) DEFERRABLE INITIALLY DEFERRED
);

CREATE TABLE precision_speed_community_media_private_images (
    work_id uuid NOT NULL,
    app_id uuid NOT NULL,
    user_id uuid NOT NULL,
    draft_id text COLLATE "C" NOT NULL,
    session_id bigint NOT NULL,
    last_position smallint NOT NULL,
    position smallint NOT NULL CHECK (position BETWEEN 0 AND last_position),
    previous_position smallint GENERATED ALWAYS AS (NULLIF(position,0) - 1) STORED,
    slot_id uuid NOT NULL,
    generation uuid NOT NULL,
    attempt_id uuid UNIQUE,
    approved boolean GENERATED ALWAYS AS (attempt_id IS NOT NULL) STORED,
    PRIMARY KEY (work_id,position),
    UNIQUE (work_id,slot_id),
    FOREIGN KEY (work_id,app_id,user_id,draft_id,session_id,last_position,approved)
        REFERENCES precision_speed_community_media_admissions(work_id,app_id,user_id,draft_id,session_id,last_position,approved),
    FOREIGN KEY (slot_id,app_id,user_id,draft_id,session_id,generation)
        REFERENCES precision_speed_community_media_reservations(id,app_id,user_id,draft_id,session_id,generation),
    FOREIGN KEY (app_id,attempt_id) REFERENCES miniapp_media_review_attempts(app_id,attempt_id),
    FOREIGN KEY (work_id,previous_position)
        REFERENCES precision_speed_community_media_private_images(work_id,position) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX ps_community_media_private_slot ON precision_speed_community_media_private_images(slot_id);

ALTER TABLE precision_speed_community_media_admissions ADD CONSTRAINT ps_community_media_nonempty
    FOREIGN KEY (work_id,last_position)
    REFERENCES precision_speed_community_media_private_images(work_id,position) DEFERRABLE INITIALLY DEFERRED;

ALTER TABLE precision_speed_community_text_posts ADD CONSTRAINT ps_community_media_pending_origin
    FOREIGN KEY (app_id,id,media_pending_revision,media_pending_approved)
    REFERENCES precision_speed_community_media_admissions(app_id,post_id,revision,approved) DEFERRABLE INITIALLY DEFERRED;
