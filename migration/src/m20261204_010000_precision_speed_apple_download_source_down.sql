-- 回退：把 apple 读数退回 NULL，再收回约束到 020000 的取值集合。
--
-- 不把 apple 改写成 tuna：那会让回退后的成绩看起来像从公共镜像站量的，与事实不符。
-- NULL 在 020000 里本就表示「这一行没有可信的来源记录」（该变更之前写入的旧行就是 NULL），
-- 比伪记一个来源更接近事实；回退本身就会丢掉来源这个事实，和 020000 的 down 直接删列
-- 是同一口径。
UPDATE precision_speed_private_rounds
SET download_source = NULL
WHERE download_source = 'apple';

ALTER TABLE precision_speed_private_rounds
DROP CONSTRAINT precision_speed_private_rounds_download_source_check;

ALTER TABLE precision_speed_private_rounds
ADD CONSTRAINT precision_speed_private_rounds_download_source_check
CHECK (download_source IS NULL OR download_source IN ('tuna', 'node'));
