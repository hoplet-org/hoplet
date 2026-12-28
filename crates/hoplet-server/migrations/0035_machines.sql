-- Keep existing local server IDs and nullable app assignments intact.
CREATE UNIQUE INDEX servers_org_identity ON servers(org_id, id);
CREATE UNIQUE INDEX projects_org_identity ON projects(org_id, id);

CREATE TABLE machine_state (
    org_id TEXT NOT NULL,
    server_id TEXT NOT NULL,
    lifecycle TEXT NOT NULL CHECK (lifecycle IN ('pending','ready','draining','revoked')),
    can_build INTEGER NOT NULL DEFAULT 0 CHECK (can_build IN (0,1)),
    can_run INTEGER NOT NULL DEFAULT 0 CHECK (can_run IN (0,1)),
    identity_serial TEXT UNIQUE,
    session_epoch INTEGER NOT NULL DEFAULT 0 CHECK (session_epoch >= 0),
    protocol INTEGER,
    platform TEXT,
    capacity_json TEXT CHECK (json_valid(capacity_json) OR capacity_json IS NULL),
    last_seen INTEGER,
    PRIMARY KEY (org_id, server_id),
    FOREIGN KEY (org_id, server_id) REFERENCES servers(org_id, id) ON DELETE CASCADE
) WITHOUT ROWID;

INSERT INTO machine_state(org_id, server_id, lifecycle, can_build, can_run)
SELECT org_id, id, 'ready', 1, 1 FROM servers WHERE kind = 'local';

CREATE TRIGGER machine_local_setup AFTER INSERT ON servers WHEN NEW.kind = 'local'
BEGIN
    INSERT INTO machine_state(org_id, server_id, lifecycle, can_build, can_run)
    VALUES (NEW.org_id, NEW.id, 'ready', 1, 1);
END;

CREATE TABLE machine_grants (
    org_id TEXT NOT NULL,
    server_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    PRIMARY KEY (org_id, server_id, project_id),
    FOREIGN KEY (org_id, server_id) REFERENCES machine_state(org_id, server_id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE
) WITHOUT ROWID;
