-- Durable migration runs. Holds identifiers and outcomes, never inspection payloads.
CREATE TABLE migration_runs (
    id               TEXT PRIMARY KEY,
    org_id           TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name             TEXT NOT NULL,
    source_instance  TEXT NOT NULL,
    create_key       TEXT NOT NULL,
    state            TEXT NOT NULL,
    phase            TEXT,
    version          INTEGER NOT NULL DEFAULT 1,
    plan_json        TEXT CHECK (plan_json IS NULL OR json_valid(plan_json)),
    plan_digest      TEXT,
    verified         INTEGER NOT NULL DEFAULT 0,
    cancel_requested INTEGER NOT NULL DEFAULT 0,
    lease_owner      TEXT,
    lease_expires_at TEXT,
    created_by       TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    UNIQUE (org_id, create_key)
);

CREATE TABLE migration_resources (
    run_id      TEXT NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    server_id   TEXT NOT NULL,
    environment TEXT NOT NULL,
    kind        TEXT NOT NULL,
    native_id   TEXT NOT NULL,
    disposition TEXT NOT NULL,
    PRIMARY KEY (run_id, server_id, environment, kind, native_id)
);

-- Expected target revisions. No project key: a deleted project must read as drift.
CREATE TABLE migration_targets (
    run_id     TEXT NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL,
    revision   INTEGER NOT NULL,
    PRIMARY KEY (run_id, project_id)
);

CREATE TABLE migration_steps (
    run_id   TEXT NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    step_key TEXT NOT NULL,
    ordinal  INTEGER NOT NULL,
    phase    TEXT NOT NULL,
    action   TEXT NOT NULL,
    status   TEXT NOT NULL DEFAULT 'pending',
    code     TEXT,
    PRIMARY KEY (run_id, step_key)
);

CREATE TABLE migration_checkpoints (
    run_id          TEXT NOT NULL,
    step_key        TEXT NOT NULL,
    observed_ref    TEXT,
    observed_digest TEXT,
    at              TEXT NOT NULL,
    PRIMARY KEY (run_id, step_key),
    FOREIGN KEY (run_id, step_key) REFERENCES migration_steps(run_id, step_key) ON DELETE CASCADE
);

CREATE TABLE migration_events (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id   TEXT NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    kind     TEXT NOT NULL,
    state    TEXT NOT NULL,
    step_key TEXT,
    code     TEXT,
    at       TEXT NOT NULL
);
CREATE INDEX idx_migration_events_run ON migration_events(run_id, id);

-- Server-wide: two runs can never hold the same project, mount, service or route.
CREATE TABLE migration_locks (
    kind   TEXT NOT NULL,
    key    TEXT NOT NULL,
    run_id TEXT NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    PRIMARY KEY (kind, key)
);

-- Accepted actions, so a repeated request never runs twice.
CREATE TABLE migration_requests (
    run_id          TEXT NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    idempotency_key TEXT NOT NULL,
    action          TEXT NOT NULL,
    PRIMARY KEY (run_id, idempotency_key)
);
