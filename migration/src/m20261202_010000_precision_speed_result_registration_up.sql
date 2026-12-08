-- 成绩用途的批准登记：通知、用途状态、数值政策与同应用节点/方法登记。
-- 本迁移只建结构；不插入任何批准数据，真实政策须由受控写窗另行签署。

CREATE TABLE precision_speed_result_notices (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    revision text COLLATE "C" NOT NULL
        CHECK (revision COLLATE "C" ~ '^[A-Za-z0-9._-]{1,128}$'),
    recipient text NOT NULL CHECK (recipient <> ''),
    purpose_text text NOT NULL CHECK (purpose_text <> ''),
    fields jsonb NOT NULL CHECK (jsonb_typeof(fields) = 'array'),
    retention_ms bigint NOT NULL CHECK (retention_ms BETWEEN 1 AND 9007199254740991),
    withdrawal_text text NOT NULL CHECK (withdrawal_text <> ''),
    deletion_text text NOT NULL CHECK (deletion_text <> ''),
    approved_at_ms bigint NOT NULL CHECK (approved_at_ms >= 0),
    ends_at_ms bigint NOT NULL CHECK (ends_at_ms > approved_at_ms AND ends_at_ms <= 9007199254740991),
    withdrawn_at_ms bigint CHECK (withdrawn_at_ms > approved_at_ms AND withdrawn_at_ms <= 9007199254740991),
    PRIMARY KEY (deployment_id, app_id, revision)
);

CREATE TABLE precision_speed_result_purposes (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('reporting', 'leaderboard', 'comparison')),
    notice_revision text NOT NULL,
    state text NOT NULL CHECK (state IN ('approved', 'denied', 'withdrawn')),
    updated_at_ms bigint NOT NULL CHECK (updated_at_ms >= 0),
    PRIMARY KEY (deployment_id, app_id, purpose),
    FOREIGN KEY (deployment_id, app_id, notice_revision)
        REFERENCES precision_speed_result_notices (deployment_id, app_id, revision)
);

CREATE TABLE precision_speed_result_policies (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('reporting', 'leaderboard', 'comparison')),
    max_future_skew_ms bigint NOT NULL CHECK (max_future_skew_ms <= 9007199254740991),
    max_submit_age_ms bigint NOT NULL CHECK (max_submit_age_ms BETWEEN 1 AND 9007199254740991),
    guest_ttl_ms bigint NOT NULL CHECK (guest_ttl_ms BETWEEN 1 AND 9007199254740991),
    claim_ticket_ttl_ms bigint NOT NULL CHECK (claim_ticket_ttl_ms BETWEEN 1 AND 9007199254740991),
    receipt_ttl_ms bigint NOT NULL CHECK (receipt_ttl_ms BETWEEN 1 AND 9007199254740991),
    updated_at_ms bigint NOT NULL CHECK (updated_at_ms >= 0),
    PRIMARY KEY (deployment_id, app_id, purpose),
    FOREIGN KEY (deployment_id, app_id, purpose)
        REFERENCES precision_speed_result_purposes (deployment_id, app_id, purpose)
);

CREATE TABLE precision_speed_result_registrations (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('reporting', 'leaderboard', 'comparison')),
    node text COLLATE "C" NOT NULL CHECK (node COLLATE "C" ~ '^[A-Za-z0-9._-]{1,128}$'),
    method text COLLATE "C" NOT NULL CHECK (method COLLATE "C" ~ '^[A-Za-z0-9._-]{1,128}$'),
    revision text COLLATE "C" NOT NULL
        CHECK (revision COLLATE "C" ~ '^[A-Za-z0-9._-]{1,128}$'),
    node_label text NOT NULL CHECK (node_label <> ''),
    valid_from_ms bigint NOT NULL CHECK (valid_from_ms >= 0),
    ends_at_ms bigint NOT NULL CHECK (ends_at_ms > valid_from_ms AND ends_at_ms <= 9007199254740991),
    max_download_bps bigint NOT NULL CHECK (max_download_bps BETWEEN 1 AND 9007199254740991),
    max_upload_bps bigint NOT NULL CHECK (max_upload_bps BETWEEN 1 AND 9007199254740991),
    max_latency_ms bigint NOT NULL CHECK (max_latency_ms BETWEEN 0 AND 9007199254740991),
    retired_at_ms bigint CHECK (retired_at_ms >= valid_from_ms AND retired_at_ms <= 9007199254740991),
    PRIMARY KEY (deployment_id, app_id, purpose, node, method, revision),
    FOREIGN KEY (deployment_id, app_id, purpose)
        REFERENCES precision_speed_result_purposes (deployment_id, app_id, purpose)
);

CREATE INDEX precision_speed_result_registrations_active
    ON precision_speed_result_registrations
    (deployment_id, app_id, purpose, node, method, valid_from_ms DESC)
    WHERE retired_at_ms IS NULL;

-- 本人列表按完成时间倒序；表达式与私有列同形，避免全表排序。
-- 已删除行的摘要为 NULL，表达式结果也为 NULL，WHERE 已排除它们。
CREATE INDEX precision_speed_private_rounds_owner_order
    ON precision_speed_private_rounds
    (deployment_id, app_id, owner_id, ((summary ->> 'completedAtMs')::bigint) DESC, result_id DESC)
    WHERE deleted_at_ms IS NULL;

