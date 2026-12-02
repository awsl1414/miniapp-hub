-- 图票只记「谁的版、哪一种依据、哪个变体、覆盖哪几张图」与摘要/截止，
-- 不存明文票、不存介质地址：每次读字节都重验当版与精确 F1 出处。
CREATE TABLE precision_speed_community_media_grants (
    app_id uuid NOT NULL,
    digest bytea NOT NULL CHECK (octet_length(digest) = 32),
    post_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision BETWEEN 1 AND 9007199254740991),
    -- 1=public（无主体）、2=mine（作者会话）、3=report（维护者会话 + 案件键）。
    view smallint NOT NULL CHECK (view IN (1, 2, 3)),
    variant smallint NOT NULL CHECK (variant IN (1, 2)),
    user_id uuid,
    session_id bigint CHECK (session_id IS NULL OR session_id > 0),
    report_id uuid,
    expires_at_ms bigint NOT NULL CHECK (expires_at_ms > 0),
    PRIMARY KEY (app_id, digest),
    FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities (app_id, id),
    -- 三种依据的凭据列成套出现：缺一列就是另一条依据，不能靠补列放宽。
    CHECK (
        (view = 1 AND user_id IS NULL AND session_id IS NULL AND report_id IS NULL)
        OR (view = 2 AND user_id IS NOT NULL AND session_id IS NOT NULL AND report_id IS NULL)
        OR (view = 3 AND user_id IS NOT NULL AND session_id IS NOT NULL AND report_id IS NOT NULL)
    )
);

CREATE TABLE precision_speed_community_media_grant_images (
    app_id uuid NOT NULL,
    digest bytea NOT NULL,
    image_id uuid NOT NULL,
    PRIMARY KEY (app_id, digest, image_id),
    FOREIGN KEY (app_id, digest)
        REFERENCES precision_speed_community_media_grants (app_id, digest) ON DELETE CASCADE
);
