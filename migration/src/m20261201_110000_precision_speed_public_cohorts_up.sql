ALTER TABLE precision_speed_private_rounds
    ADD COLUMN sample_node text COLLATE "C" GENERATED ALWAYS AS (summary #>> '{nodeId}') STORED,
    ADD COLUMN sample_method text COLLATE "C" GENERATED ALWAYS AS (summary #>> '{methodId}') STORED,
    ADD CONSTRAINT precision_speed_private_rounds_cohort_shape CHECK (CASE WHEN deleted_at_ms IS NOT NULL THEN
        sample_node IS NULL AND sample_method IS NULL
    ELSE (
        sample_node ~ '^[A-Za-z0-9._-]{1,128}$' AND sample_method ~ '^[A-Za-z0-9._-]{1,128}$'
        AND jsonb_typeof(summary #> '{nodeId}') = 'string'
        AND jsonb_typeof(summary #> '{methodId}') = 'string'
    ) IS TRUE END),
    ADD CONSTRAINT precision_speed_private_rounds_cohort_key
        UNIQUE (deployment_id, app_id, result_id, sample_node, sample_method);

-- 空槽的复合键含 NULL，仍须由原外键绑定同域私存行。
ALTER TABLE precision_speed_public_results
    ADD COLUMN sample_node text COLLATE "C" GENERATED ALWAYS AS (material #>> '{summary,nodeId}') STORED,
    ADD COLUMN sample_method text COLLATE "C" GENERATED ALWAYS AS (material #>> '{summary,methodId}') STORED,
    ADD CONSTRAINT precision_speed_public_results_cohort_shape CHECK (CASE WHEN publication_id IS NULL THEN
        sample_node IS NULL AND sample_method IS NULL
    ELSE (
        sample_node ~ '^[A-Za-z0-9._-]{1,128}$' AND sample_method ~ '^[A-Za-z0-9._-]{1,128}$'
        AND jsonb_typeof(material #> '{summary,nodeId}') = 'string'
        AND jsonb_typeof(material #> '{summary,methodId}') = 'string'
    ) IS TRUE END),
    ADD CONSTRAINT precision_speed_public_results_cohort_parent
        FOREIGN KEY (deployment_id, app_id, result_id, sample_node, sample_method)
        REFERENCES precision_speed_private_rounds (deployment_id, app_id, result_id, sample_node, sample_method);

CREATE INDEX precision_speed_public_results_cohort_order
    ON precision_speed_public_results (deployment_id, app_id, sample_node, sample_method,
        completed_at_ms DESC, published_at_ms DESC, publication_id DESC)
    WHERE publication_id IS NOT NULL;
