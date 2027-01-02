-- The binding survives grant revocation. Losing a grant must block the next
-- deployment rather than silently sending its source to the local engine.
CREATE TABLE app_build_placement (
    app_id TEXT PRIMARY KEY REFERENCES apps(id) ON DELETE CASCADE,
    server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE RESTRICT
) WITHOUT ROWID;
CREATE INDEX app_build_machine ON app_build_placement(server_id);

CREATE TRIGGER check_build_placement BEFORE INSERT ON app_build_placement
WHEN NOT EXISTS (
    SELECT 1 FROM apps a
    JOIN machine_grants g ON g.org_id = a.org_id AND g.project_id = a.project_id
    JOIN machine_state m ON m.org_id = g.org_id AND m.server_id = g.server_id
    JOIN servers s ON s.id = m.server_id
    WHERE a.id = NEW.app_id AND g.server_id = NEW.server_id
      AND s.kind = 'remote' AND m.can_build = 1 AND m.lifecycle = 'ready'
)
BEGIN
    SELECT RAISE(ABORT, 'builder is not available to this project');
END;

CREATE TRIGGER immutable_build_placement BEFORE UPDATE ON app_build_placement
BEGIN
    SELECT RAISE(ABORT, 'replace placement through a project revision');
END;
