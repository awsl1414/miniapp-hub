CREATE TABLE callback_receipts (
    app uuid PRIMARY KEY,
    fingerprint bytea NOT NULL CHECK (octet_length(fingerprint) = 32)
);
CREATE TABLE callback_advances (
    app uuid PRIMARY KEY REFERENCES callback_receipts (app)
);
CREATE TABLE callback_conflicts (
    app uuid NOT NULL REFERENCES callback_receipts (app),
    fingerprint bytea NOT NULL CHECK (octet_length(fingerprint) = 32),
    PRIMARY KEY (app, fingerprint)
);
CREATE TABLE callback_failure_parent (
    marker integer PRIMARY KEY
);
CREATE TABLE callback_failure_at_commit (
    marker integer NOT NULL REFERENCES callback_failure_parent (marker) DEFERRABLE INITIALLY DEFERRED
);
CREATE FUNCTION fail_callback_commit() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO callback_failure_at_commit (marker) VALUES (1);
    RETURN NEW;
END;
$$;
