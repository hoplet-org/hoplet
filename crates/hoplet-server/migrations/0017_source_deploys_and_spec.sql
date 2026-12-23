-- Zero-config source deploys, hoplet.toml v2 spec revisions, vault secrets, previews, and scale-to-zero.

CREATE TABLE IF NOT EXISTS spec_revisions (
    id          TEXT PRIMARY KEY,
    project_id  TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    revision    INTEGER NOT NULL,
    hash        TEXT NOT NULL,
    spec_json   TEXT NOT NULL,
    source_text TEXT,
    origin      TEXT NOT NULL,
    author_id   TEXT,
    summary     TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    UNIQUE(project_id, revision)
);

CREATE INDEX IF NOT EXISTS idx_spec_revisions_project_hash
    ON spec_revisions(project_id, hash);

CREATE TABLE IF NOT EXISTS spec_plans (
    id                TEXT PRIMARY KEY,
    project_id        TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    base_revision     INTEGER NOT NULL,
    head_revision     INTEGER NOT NULL,
    spec_json         TEXT NOT NULL,
    ops_json          TEXT NOT NULL,
    budget_json       TEXT NOT NULL,
    validation_json   TEXT NOT NULL,
    rendered_diff     TEXT NOT NULL,
    requires_approval INTEGER NOT NULL DEFAULT 0,
    approval_status   TEXT NOT NULL DEFAULT 'not_required',
    approved_by       TEXT,
    approved_at       TEXT,
    created_by        TEXT,
    origin            TEXT NOT NULL,
    created_at        TEXT NOT NULL,
    expires_at        TEXT NOT NULL,
    applied_at        TEXT
);

CREATE INDEX IF NOT EXISTS idx_spec_plans_project_status
    ON spec_plans(project_id, approval_status, expires_at);

CREATE TABLE IF NOT EXISTS project_secrets (
    project_id  TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    value_enc   TEXT NOT NULL,
    version     INTEGER NOT NULL DEFAULT 1,
    created_by  TEXT,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (project_id, path)
);

ALTER TABLE projects ADD COLUMN spec_revision INTEGER;

ALTER TABLE apps ADD COLUMN framework TEXT;
ALTER TABLE apps ADD COLUMN service_kind TEXT NOT NULL DEFAULT 'server';
ALTER TABLE apps ADD COLUMN build_cmd TEXT;
ALTER TABLE apps ADD COLUMN start_cmd TEXT;
ALTER TABLE apps ADD COLUMN release_cmd TEXT;
ALTER TABLE apps ADD COLUMN from_service TEXT;
ALTER TABLE apps ADD COLUMN memory_high_mb INTEGER;
ALTER TABLE apps ADD COLUMN sleep_after_secs INTEGER;
ALTER TABLE apps ADD COLUMN sleeping INTEGER NOT NULL DEFAULT 0;
ALTER TABLE apps ADD COLUMN last_request_at TEXT;
ALTER TABLE apps ADD COLUMN static_config_json TEXT;
ALTER TABLE apps ADD COLUMN build_env_json TEXT;
ALTER TABLE apps ADD COLUMN runtime_opts_json TEXT;
ALTER TABLE apps ADD COLUMN health_grace_secs INTEGER;
ALTER TABLE apps ADD COLUMN parent_app_id TEXT REFERENCES apps(id) ON DELETE CASCADE;
ALTER TABLE apps ADD COLUMN preview_name TEXT;
ALTER TABLE apps ADD COLUMN preview_expires_at TEXT;
ALTER TABLE apps ADD COLUMN static_root TEXT;
ALTER TABLE apps ADD COLUMN secrets_restart_needed INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_apps_parent_preview
    ON apps(parent_app_id, preview_name);

ALTER TABLE deployments ADD COLUMN static_dir TEXT;
ALTER TABLE deployments ADD COLUMN oom_killed INTEGER NOT NULL DEFAULT 0;
