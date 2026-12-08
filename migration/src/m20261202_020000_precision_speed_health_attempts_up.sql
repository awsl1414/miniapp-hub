-- 健康测量的逐节点尝试账本：只记录「最近一次尝试发生在何时、结果如何」。
--
-- 健康作业用它把有限的名额轮换到更久没有尝试过的节点，避免每轮都撞上
-- 同一批已知失败节点。这里不承载健康或计量证据，也不进入候选投影：
-- 记录缺失等同于「从未尝试过」，因此清空该表只会让选择回到最久未测优先。

CREATE TABLE precision_speed_health_attempts (
    app_id uuid NOT NULL REFERENCES miniapp_applications (id) ON DELETE CASCADE,
    member_key text NOT NULL CHECK (member_key ~ '^[A-Za-z0-9._-]{1,128}$'),
    attempted_at_ms bigint NOT NULL CHECK (attempted_at_ms >= 0),
    outcome text NOT NULL CHECK (outcome IN ('measured', 'failed')),
    PRIMARY KEY (app_id, member_key)
);
