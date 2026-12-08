-- 精确测速发布证据：端点技术事实、逐节点健康与计量。
--
-- 目录与微信双栏仍由 precision_speed_fact_batches/fact_heads 维护。这三张表
-- 只承载投影额外需要的技术事实，按 app_id 归属；端点事实额外绑定
-- catalog_revision，切版后旧记录不再被读取，不能把上一代测量继承给下一代。
-- evidence 是 JSON 文档，结构由 Rust 侧强类型校验；这里只约束归属与键。

CREATE TABLE precision_speed_endpoint_facts (
    app_id uuid NOT NULL REFERENCES miniapp_applications (id) ON DELETE CASCADE,
    member_key text NOT NULL CHECK (member_key ~ '^[A-Za-z0-9._-]{1,128}$'),
    catalog_revision text NOT NULL CHECK (catalog_revision <> ''),
    evidence jsonb NOT NULL CHECK (jsonb_typeof(evidence) = 'object'),
    PRIMARY KEY (app_id, member_key)
);

CREATE TABLE precision_speed_node_health (
    app_id uuid NOT NULL REFERENCES miniapp_applications (id) ON DELETE CASCADE,
    member_key text NOT NULL CHECK (member_key ~ '^[A-Za-z0-9._-]{1,128}$'),
    evidence jsonb NOT NULL CHECK (jsonb_typeof(evidence) = 'object'),
    PRIMARY KEY (app_id, member_key)
);

CREATE TABLE precision_speed_node_metering (
    app_id uuid NOT NULL REFERENCES miniapp_applications (id) ON DELETE CASCADE,
    member_key text NOT NULL CHECK (member_key ~ '^[A-Za-z0-9._-]{1,128}$'),
    evidence jsonb NOT NULL CHECK (jsonb_typeof(evidence) = 'object'),
    PRIMARY KEY (app_id, member_key)
);
