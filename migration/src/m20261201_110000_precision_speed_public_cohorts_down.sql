DROP INDEX precision_speed_public_results_cohort_order;

ALTER TABLE precision_speed_public_results
    DROP CONSTRAINT precision_speed_public_results_cohort_parent,
    DROP CONSTRAINT precision_speed_public_results_cohort_shape,
    DROP COLUMN sample_node,
    DROP COLUMN sample_method;

ALTER TABLE precision_speed_private_rounds
    DROP CONSTRAINT precision_speed_private_rounds_cohort_key,
    DROP CONSTRAINT precision_speed_private_rounds_cohort_shape,
    DROP COLUMN sample_node,
    DROP COLUMN sample_method;
