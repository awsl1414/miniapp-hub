CREATE TABLE precision_speed_community_image_publication_facts (
    app_id uuid NOT NULL REFERENCES miniapp_applications (id),
    semantics text COLLATE "C" NOT NULL CHECK (semantics = 'community.post.images.published.v1'),
    post_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision BETWEEN 1 AND 9007199254740991),
    author_id uuid NOT NULL,
    -- 最终门业务毫秒向下取整到秒：S1 以它为 24 小时保守上界增量读取，它不是 COMMIT 时间。
    occurred_at_ms bigint NOT NULL CHECK (
        occurred_at_ms BETWEEN 0 AND 9007199254740991 AND occurred_at_ms % 1000 = 0
    ),
    PRIMARY KEY (app_id, semantics, post_id, revision)
);

CREATE INDEX precision_speed_community_image_publication_fact_stream
    ON precision_speed_community_image_publication_facts (app_id, semantics, occurred_at_ms, post_id);

-- 已交付事实不可重写：发布之后才到的冲突/回收不能倒转消费者已读到的公开事件。
CREATE FUNCTION precision_speed_community_image_publication_fact_frozen()
RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '已提交的图片公开事实不可改写';
END
$$;

CREATE TRIGGER precision_speed_community_image_publication_fact_no_update
    BEFORE UPDATE ON precision_speed_community_image_publication_facts
    FOR EACH ROW EXECUTE FUNCTION precision_speed_community_image_publication_fact_frozen();
