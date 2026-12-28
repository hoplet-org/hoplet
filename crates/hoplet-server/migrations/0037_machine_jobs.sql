-- Durable agent jobs (see src/machines/jobs.rs). Never holds credentials.
CREATE TABLE machine_jobs (
    job_id           TEXT PRIMARY KEY,
    org_id           TEXT NOT NULL,
    server_id        TEXT NOT NULL,
    project_id       TEXT NOT NULL,
    deployment_id    TEXT NOT NULL,
    operation        TEXT NOT NULL CHECK (operation IN ('build')),
    generation       INTEGER NOT NULL CHECK (generation >= 0),
    attempt          INTEGER NOT NULL CHECK (attempt > 0),
    payload_hash     TEXT NOT NULL,
    spec_json        TEXT NOT NULL CHECK (json_valid(spec_json)),
    source_path      TEXT NOT NULL,
    state            TEXT NOT NULL CHECK (state IN
        ('queued','assigned','running','reconciling','succeeded','failed','canceled')),
    result_json      TEXT CHECK (result_json IS NULL OR json_valid(result_json)),
    -- 1 while the agent may hold the job and has not reported a result.
    agent_open       INTEGER NOT NULL DEFAULT 0 CHECK (agent_open IN (0,1)),
    -- Session that was last sent (or last reported) the job; NULL means send again.
    sent_epoch       INTEGER,
    lease_expires_ms INTEGER,
    not_before_ms    INTEGER NOT NULL DEFAULT 0,
    deadline_ms      INTEGER NOT NULL,
    log_next_seq     INTEGER NOT NULL DEFAULT 1,
    log_gap          INTEGER NOT NULL DEFAULT 0 CHECK (log_gap IN (0,1)),
    created_at_ms    INTEGER NOT NULL,
    UNIQUE (deployment_id, operation, attempt),
    FOREIGN KEY (org_id, server_id) REFERENCES machine_state(org_id, server_id) ON DELETE CASCADE
);
CREATE INDEX idx_machine_jobs_server ON machine_jobs(server_id, state, created_at_ms);

CREATE TABLE machine_job_logs (
    job_id TEXT NOT NULL REFERENCES machine_jobs(job_id) ON DELETE CASCADE,
    seq    INTEGER NOT NULL,
    stream TEXT NOT NULL,
    text   TEXT NOT NULL,
    PRIMARY KEY (job_id, seq)
) WITHOUT ROWID;
