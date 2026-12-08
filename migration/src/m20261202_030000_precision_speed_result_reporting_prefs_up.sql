-- 成绩上报改为默认开启的用户开关；用途登记、告知与数值政策改由配置提供。
-- 本迁移删除不再使用的登记表与同意代次列，并建立唯一需要持久化的用户级上报偏好。

DROP TABLE IF EXISTS precision_speed_result_registrations;
DROP TABLE IF EXISTS precision_speed_result_policies;
DROP TABLE IF EXISTS precision_speed_result_purposes;
DROP TABLE IF EXISTS precision_speed_result_notices;

-- 上报不再需要逐次同意；主体行只保留时钟下界与稳定 revision。
ALTER TABLE precision_speed_reporting_subjects
    DROP COLUMN state,
    DROP COLUMN generation,
    DROP COLUMN notice_version,
    DROP COLUMN granted_at_ms,
    DROP COLUMN expires_at_ms;

-- 私存行不再绑定同意代次。
ALTER TABLE precision_speed_private_rounds
    DROP COLUMN consent_generation,
    DROP COLUMN consent_revision;

-- 原动作只保留删除与公开动作需要的字段；同意授予/撤回动作不再产生。
ALTER TABLE precision_speed_private_actions
    DROP COLUMN notice_version,
    DROP COLUMN outcome_revision,
    DROP COLUMN outcome_generation,
    DROP COLUMN outcome_expires_at_ms;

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
