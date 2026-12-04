-- 回退：把 direct 读数退回 NULL，再收回约束到 010000 的取值集合。
--
-- 不把 direct 改写成某个供应商名：回退本身就会丢掉「当时用的是哪个地址」这个事实，
-- NULL 表示「没有可信的来源记录」，比伪记一个供应商更接近事实。这与 010000 的 down
-- 把 apple 退回 NULL 是同一口径。
UPDATE precision_speed_private_rounds SET download_source = NULL
WHERE download_source = 'direct';

ALTER TABLE precision_speed_private_rounds
DROP CONSTRAINT precision_speed_private_rounds_download_source_check;

ALTER TABLE precision_speed_private_rounds
ADD CONSTRAINT precision_speed_private_rounds_download_source_check
CHECK (download_source IS NULL OR download_source IN ('tuna', 'node', 'apple'));
