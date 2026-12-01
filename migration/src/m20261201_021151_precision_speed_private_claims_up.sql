ALTER TABLE precision_speed_reporting_subjects ADD UNIQUE (deployment_id, app_id, id);
ALTER TABLE precision_speed_private_rounds ADD deployment_id uuid, ADD app_id uuid;
UPDATE precision_speed_private_rounds r SET deployment_id = s.deployment_id, app_id = s.app_id
FROM precision_speed_reporting_subjects s WHERE r.origin_id = s.id;
ALTER TABLE precision_speed_private_rounds
    ALTER deployment_id SET NOT NULL, ALTER app_id SET NOT NULL,
    ADD FOREIGN KEY (deployment_id, app_id, origin_id) REFERENCES precision_speed_reporting_subjects (deployment_id, app_id, id),
    ADD FOREIGN KEY (deployment_id, app_id, owner_id) REFERENCES precision_speed_reporting_subjects (deployment_id, app_id, id),
    DROP CONSTRAINT precision_speed_private_rounds_origin_id_fkey,
    DROP CONSTRAINT precision_speed_private_rounds_owner_id_fkey;

CREATE TABLE precision_speed_guest_credentials (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    guest_subject uuid NOT NULL,
    verifier bytea NOT NULL CHECK (octet_length(verifier) = 32),
    expires_at_ms bigint NOT NULL CHECK (expires_at_ms BETWEEN 1 AND 9007199254740991),
    revoked boolean NOT NULL DEFAULT false,
    UNIQUE (deployment_id, app_id, verifier),
    UNIQUE (deployment_id, app_id, id)
);

CREATE TABLE precision_speed_claim_tickets (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    deployment_id uuid NOT NULL,
    app_id uuid NOT NULL,
    guest_credential_id uuid NOT NULL,
    origin_id bigint NOT NULL,
    account_id bigint NOT NULL,
    session_id bigint NOT NULL,
    result_id uuid NOT NULL,
    private_revision uuid NOT NULL,
    verifier bytea NOT NULL CHECK (octet_length(verifier) = 32),
    expires_at_ms bigint NOT NULL CHECK (expires_at_ms BETWEEN 1 AND 9007199254740991),
    UNIQUE (deployment_id, app_id, verifier),
    UNIQUE (account_id, id),
    FOREIGN KEY (deployment_id, app_id, origin_id) REFERENCES precision_speed_reporting_subjects (deployment_id, app_id, id),
    FOREIGN KEY (deployment_id, app_id, account_id) REFERENCES precision_speed_reporting_subjects (deployment_id, app_id, id),
    FOREIGN KEY (deployment_id, app_id, guest_credential_id) REFERENCES precision_speed_guest_credentials (deployment_id, app_id, id),
    CHECK (origin_id <> account_id)
);
CREATE INDEX precision_speed_claim_tickets_origin ON precision_speed_claim_tickets (origin_id);
CREATE INDEX precision_speed_claim_tickets_credential ON precision_speed_claim_tickets (guest_credential_id);

CREATE TABLE precision_speed_claim_actions (
    account_id bigint NOT NULL,
    action_id uuid NOT NULL,
    ticket_id uuid NOT NULL UNIQUE,
    applied_at_ms bigint NOT NULL CHECK (applied_at_ms >= 0),
    lookup_until_ms bigint NOT NULL CHECK (lookup_until_ms > applied_at_ms AND lookup_until_ms <= 9007199254740991),
    applied_revision uuid NOT NULL,
    retained_until_ms bigint NOT NULL CHECK (retained_until_ms > applied_at_ms AND retained_until_ms <= 9007199254740991),
    PRIMARY KEY (account_id, action_id),
    FOREIGN KEY (account_id, ticket_id) REFERENCES precision_speed_claim_tickets (account_id, id)
);
