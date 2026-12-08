-- 榜单改为按下行速率排名：把 material 里的读数提成生成列，键集分页才能沿索引读。
-- 撤回行的 material 为 NULL，表达式逐层得到 NULL，不会让已有的历史行或撤回写入报错。
ALTER TABLE precision_speed_public_results
    ADD COLUMN download_bps bigint
        GENERATED ALWAYS AS ((material #>> '{summary,downloadBps}')::bigint) STORED;

-- 旧索引的前缀是完成时间，无法服务新的排序键，留着只会让每次写多维护一棵树。
DROP INDEX precision_speed_public_results_order;

CREATE INDEX precision_speed_public_results_download_order
    ON precision_speed_public_results (deployment_id, app_id, download_bps DESC,
        completed_at_ms DESC, published_at_ms DESC, publication_id DESC)
    WHERE publication_id IS NOT NULL;
