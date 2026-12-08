-- 回退：按 030000 的原定义重建开关表，让旧代码可以继续读写偏好。
-- 回退不恢复已删除的用户偏好行；旧代码缺行按默认开启处理。
CREATE TABLE precision_speed_result_reporting_prefs (
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    subject_kind smallint NOT NULL CHECK (subject_kind IN (1, 2)),
    subject_id uuid NOT NULL,
    enabled boolean NOT NULL DEFAULT true,
    last_action_key uuid,
    last_action_enabled boolean,
    updated_at_ms bigint NOT NULL DEFAULT 0 CHECK (updated_at_ms BETWEEN 0 AND 9007199254740991),
    PRIMARY KEY (deployment_id, app_id, subject_kind, subject_id),
    CHECK ((last_action_key IS NULL) = (last_action_enabled IS NULL))
);
