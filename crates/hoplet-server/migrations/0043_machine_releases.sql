ALTER TABLE spec_plans ADD COLUMN runtimes_json TEXT NOT NULL DEFAULT '{}'
    CHECK (json_valid(runtimes_json));

CREATE TABLE app_run_placement (
    app_id TEXT PRIMARY KEY REFERENCES apps(id) ON DELETE CASCADE,
    server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE RESTRICT,
    generation INTEGER NOT NULL DEFAULT 0 CHECK (generation >= 0),
    UNIQUE (app_id, server_id)
) WITHOUT ROWID;

CREATE TRIGGER check_runtime_grant BEFORE INSERT ON app_run_placement
WHEN NOT EXISTS (
    SELECT 1 FROM apps a
    JOIN machine_grants g ON g.org_id=a.org_id AND g.project_id=a.project_id
    JOIN machine_state m ON m.org_id=g.org_id AND m.server_id=g.server_id
    JOIN servers s ON s.id=m.server_id
    WHERE a.id=NEW.app_id AND g.server_id=NEW.server_id
      AND s.kind='remote' AND m.can_run=1 AND m.lifecycle='ready'
)
BEGIN
    SELECT RAISE(ABORT, 'runtime is not available to this project');
END;

CREATE TRIGGER fence_runtime_generation BEFORE UPDATE ON app_run_placement
WHEN NEW.app_id != OLD.app_id OR NEW.server_id != OLD.server_id OR NEW.generation < OLD.generation
BEGIN
    SELECT RAISE(ABORT, 'runtime binding or generation changed');
END;

CREATE TABLE machine_releases (
    deployment_id TEXT PRIMARY KEY REFERENCES deployments(id) ON DELETE CASCADE,
    app_id TEXT NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
    server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE RESTRICT,
    generation INTEGER NOT NULL CHECK (generation > 0),
    image_ref TEXT NOT NULL,
    route_name TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('preparing','active','retired','failed')),
    UNIQUE (app_id, generation)
);
CREATE UNIQUE INDEX machine_release_active ON machine_releases(app_id) WHERE state='active';
CREATE INDEX machine_release_host ON machine_releases(server_id, state);
CREATE TRIGGER check_release_owner BEFORE INSERT ON machine_releases
WHEN NOT EXISTS (
    SELECT 1 FROM deployments d JOIN app_run_placement p ON p.app_id=d.app_id
    WHERE d.id=NEW.deployment_id AND p.app_id=NEW.app_id
      AND p.server_id=NEW.server_id AND p.generation=NEW.generation
)
BEGIN
    SELECT RAISE(ABORT, 'release does not match its deployment and runtime');
END;
