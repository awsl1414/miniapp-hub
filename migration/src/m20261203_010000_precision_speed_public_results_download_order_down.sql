DROP INDEX precision_speed_public_results_download_order;

ALTER TABLE precision_speed_public_results DROP COLUMN download_bps;

CREATE INDEX precision_speed_public_results_order
    ON precision_speed_public_results
    (deployment_id, app_id, completed_at_ms DESC, published_at_ms DESC, publication_id DESC)
    WHERE publication_id IS NOT NULL;
