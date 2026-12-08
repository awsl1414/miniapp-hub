-- 下行来源多出第三种取值：Apple 公开固件 CDN。
--
-- 它挂载在 020000 用列内联 CHECK 建出的约束上，那条约束由 PostgreSQL 自动命名为
-- `<表>_<列>_check`，所以这里按该名字替换，不另建第二个同义约束：两次校验同一列会让
-- 以后加取值要改两处。
ALTER TABLE precision_speed_private_rounds
DROP CONSTRAINT precision_speed_private_rounds_download_source_check;

ALTER TABLE precision_speed_private_rounds
ADD CONSTRAINT precision_speed_private_rounds_download_source_check
CHECK (download_source IS NULL OR download_source IN ('tuna', 'node', 'apple'));
