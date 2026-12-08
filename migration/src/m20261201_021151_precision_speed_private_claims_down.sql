DROP TABLE precision_speed_claim_actions;
DROP TABLE precision_speed_claim_tickets;
DROP TABLE precision_speed_guest_credentials;
ALTER TABLE precision_speed_private_rounds
    DROP COLUMN deployment_id, DROP COLUMN app_id,
    ADD FOREIGN KEY (origin_id) REFERENCES precision_speed_reporting_subjects (id),
    ADD FOREIGN KEY (owner_id) REFERENCES precision_speed_reporting_subjects (id);
ALTER TABLE precision_speed_reporting_subjects DROP CONSTRAINT precision_speed_reporting_subjects_deployment_id_app_id_id_key;
