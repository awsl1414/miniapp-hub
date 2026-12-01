-- 有新格式输入就拒绝回退，避免丢失原样重提的依据，即使该版已经通过审核。
ALTER TABLE precision_speed_community_topic_snapshots
    ADD CONSTRAINT ps_topic_snapshot_legacy_only CHECK (submitted_choices_v1 IS NULL);
ALTER TABLE precision_speed_community_topic_snapshots
    ALTER COLUMN reviewed_choices SET NOT NULL,
    DROP CONSTRAINT ps_topic_snapshot_legacy_only,
    DROP CONSTRAINT ps_topic_snapshot_evidence,
    DROP COLUMN submitted_choices_v1;
