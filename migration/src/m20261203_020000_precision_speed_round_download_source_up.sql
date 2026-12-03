-- 每条成绩记下它的下行是从镜像还是节点测的。
--
-- 下载源是部署级配置，换源前后同一节点、同一方法的历史样本不是同一个量；令牌不进
-- `method_revision`（测量方法没变），所以在这里单独留一列供事后核对。
-- 本列之前写下的行没有这个事实：留 NULL，不回溯填充一个猜的值。
ALTER TABLE precision_speed_private_rounds
    ADD COLUMN download_source text
    CHECK (download_source IS NULL OR download_source IN ('tuna', 'node'));
