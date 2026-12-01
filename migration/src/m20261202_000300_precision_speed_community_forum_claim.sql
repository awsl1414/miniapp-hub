ALTER TABLE precision_speed_community_media_admissions
    ADD COLUMN forum_group_seal bytea,
    ADD CONSTRAINT ps_community_forum_group_seal CHECK (
        forum_group_seal IS NULL OR (approved AND octet_length(forum_group_seal) = 32)
    );

ALTER TABLE miniapp_media_review_attempts
    ADD COLUMN forum_claim_until_ms bigint,
    ADD CONSTRAINT miniapp_forum_claim_scope CHECK (
        forum_claim_until_ms IS NULL OR (
            purpose = 1 AND scene = 3 AND forum_claim_until_ms > 0 AND phase <> 'staged'
            AND ticket_until <= to_timestamp(forum_claim_until_ms / 1000.0)
        )
    );
