CREATE TABLE precision_speed_web_job_batches (
    source text NOT NULL CHECK (source ~ '^[A-Za-z0-9._/-]{1,128}$'),
    -- 批次序号按采集顺序单调递增；失败批次也占用序号，便于按序对账。
    generation bigint NOT NULL CHECK (generation > 0),
    batch_id text NOT NULL CHECK (batch_id ~ '^[A-Za-z0-9:._-]{1,128}$'),
    classification text NOT NULL CHECK (classification IN ('complete', 'incomplete', 'rejected')),
    -- 失败原因只描述本次采集，不指向上一份有效目录。
    failure text CHECK (failure IS NULL OR failure ~ '^[a-z-]{1,32}$'),
    -- 每个参数集的原始响应散列与结果；并集口径随批次留痕。
    attempts jsonb NOT NULL
        CHECK (jsonb_typeof(attempts) = 'array' AND jsonb_array_length(attempts) BETWEEN 1 AND 8),
    raw_digest bytea NOT NULL CHECK (octet_length(raw_digest) = 32),
    content_digest bytea NOT NULL CHECK (octet_length(content_digest) = 32),
    reported_nodes integer NOT NULL CHECK (reported_nodes >= 0),
    accepted_nodes integer NOT NULL CHECK (accepted_nodes >= 0 AND accepted_nodes <= reported_nodes),
    observed_at_ms bigint NOT NULL CHECK (observed_at_ms >= 0),
    recorded_at_ms bigint NOT NULL CHECK (recorded_at_ms >= observed_at_ms),
    -- 只有完整批次携带目录内容；其余分类不得复制上一份有效目录。
    payload jsonb CHECK (payload IS NULL OR jsonb_typeof(payload) = 'array'),
    PRIMARY KEY (source, generation),
    UNIQUE (source, batch_id),
    CHECK ((classification = 'complete') = (payload IS NOT NULL)),
    CHECK ((classification = 'complete') = (failure IS NULL))
);

CREATE TABLE precision_speed_web_job_heads (
    source text PRIMARY KEY,
    generation bigint NOT NULL CHECK (generation > 0),
    updated_at_ms bigint NOT NULL CHECK (updated_at_ms >= 0),
    FOREIGN KEY (source, generation)
        REFERENCES precision_speed_web_job_batches (source, generation)
);

-- 逐节点探测证据。双向吞吐协议尚未逆向，bidirectional 只允许未测，避免把握手当成功。
CREATE TABLE precision_speed_web_job_node_probes (
    source text NOT NULL,
    batch_id text NOT NULL,
    node_id text NOT NULL CHECK (node_id ~ '^[A-Za-z0-9:._-]{1,128}$'),
    endpoint_fingerprint bytea NOT NULL CHECK (octet_length(endpoint_fingerprint) = 32),
    state text NOT NULL
        CHECK (state IN ('tls-failed', 'hello-failed', 'download-marker-mismatch', 'socket-failed', 'handshake-ok')),
    tls_protocol text CHECK (tls_protocol IS NULL OR tls_protocol IN ('tls1.2', 'tls1.3')),
    hello_ms integer CHECK (hello_ms IS NULL OR hello_ms >= 0),
    download_marker_bytes integer CHECK (download_marker_bytes IS NULL OR download_marker_bytes >= 0),
    bidirectional text NOT NULL DEFAULT 'unmeasured' CHECK (bidirectional = 'unmeasured'),
    probed_at_ms bigint NOT NULL CHECK (probed_at_ms >= 0),
    PRIMARY KEY (source, batch_id, node_id),
    FOREIGN KEY (source, batch_id)
        REFERENCES precision_speed_web_job_batches (source, batch_id) ON DELETE CASCADE,
    CHECK (state <> 'handshake-ok' OR tls_protocol IS NOT NULL)
);
