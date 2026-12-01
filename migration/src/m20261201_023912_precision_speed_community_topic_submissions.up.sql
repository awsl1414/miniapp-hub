ALTER TABLE precision_speed_community_topic_snapshots
    ALTER COLUMN reviewed_choices DROP NOT NULL,
    ADD COLUMN submitted_choices_v1 jsonb,
    ADD CONSTRAINT ps_topic_snapshot_evidence CHECK (
        (reviewed_choices IS NOT NULL OR submitted_choices_v1 IS NOT NULL)
        AND CASE
            WHEN reviewed_choices IS NULL THEN true
            WHEN jsonb_typeof(reviewed_choices) = 'array' THEN jsonb_array_length(reviewed_choices) BETWEEN 0 AND 5
            ELSE false
        END
        AND CASE
            WHEN submitted_choices_v1 IS NULL THEN true
            WHEN jsonb_typeof(submitted_choices_v1) = 'array' THEN jsonb_array_length(submitted_choices_v1) BETWEEN 0 AND 5
            ELSE false
        END
    );
