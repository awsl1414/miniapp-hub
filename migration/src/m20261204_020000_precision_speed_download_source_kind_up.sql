-- 下行来源改按下载方式命名：供应商名（tuna、apple）合并成「直链」direct。
--
-- 直链地址由部署方在 `candidates.download_url` 里给，换 CDN 只改配置。历史行里的
-- 两个供应商名都指向同一个事实「当时的客户端下行是一个固定地址」，所以一并归到
-- direct；不回填任何地址，地址本来就不进成绩行。
--
-- 先撤旧约束再改写数据：旧 CHECK 只接受 tuna/node/apple，带着它改写会当场 23514。
-- 顺序因此是「撤约束 → 归并取值 → 按新集合重建」，不能照搬「先写数据」的直觉顺序。
--
-- 约束沿用 020000 建列时 PostgreSQL 自动命名的 `<表>_<列>_check`，并叠在 010000
-- 放宽过的取值集合之上：只替换这一条，不另建第二个同义约束。
ALTER TABLE precision_speed_private_rounds
DROP CONSTRAINT precision_speed_private_rounds_download_source_check;

UPDATE precision_speed_private_rounds SET download_source = 'direct'
WHERE download_source IN ('tuna', 'apple');

ALTER TABLE precision_speed_private_rounds
ADD CONSTRAINT precision_speed_private_rounds_download_source_check
CHECK (download_source IS NULL OR download_source IN ('direct', 'node'));
