-- A remote release whose record is gone (its app or project was deleted) must
-- still be taken off its host. Kept until the host no longer reports it.
CREATE TABLE machine_removals (
    release_id TEXT PRIMARY KEY,
    app_id TEXT NOT NULL,
    server_id TEXT NOT NULL,
    -- Far above anything sent for the release while it was recorded, so the
    -- host accepts its removal without being fenced off from a restored app.
    generation INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TRIGGER record_release_removal AFTER DELETE ON machine_releases
BEGIN
    INSERT OR REPLACE INTO machine_removals (release_id, app_id, server_id, generation)
    VALUES (OLD.deployment_id, OLD.app_id, OLD.server_id, OLD.generation + 1000000);
END;
