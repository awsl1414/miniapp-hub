CREATE TABLE fixture_clock (now_ms bigint NOT NULL, floor_ms bigint NOT NULL);

CREATE TABLE fixture_qualification (
    deployment uuid NOT NULL,
    app uuid NOT NULL,
    node text NOT NULL,
    method text NOT NULL,
    rev text NOT NULL,
    state smallint NOT NULL CHECK (state IN (0, 1, 2)),
    ends_at_ms bigint NOT NULL,
    PRIMARY KEY (deployment, app, node, method, rev)
);

CREATE TABLE fixture_comparison (
    deployment uuid NOT NULL,
    app uuid NOT NULL,
    node text NOT NULL,
    method text NOT NULL,
    state smallint NOT NULL CHECK (state IN (0, 1, 2)),
    ends_at_ms bigint NOT NULL,
    max_download bigint NOT NULL,
    PRIMARY KEY (deployment, app, node, method)
);
