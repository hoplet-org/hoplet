-- Backups taken by a `hoplet.toml` schedule. Only these are pruned by `keep`.
ALTER TABLE backups ADD COLUMN scheduled INTEGER NOT NULL DEFAULT 0;

-- Which credential acted. The name is copied so entries still make sense after the token is revoked.
ALTER TABLE audit_log ADD COLUMN token_id TEXT;
ALTER TABLE audit_log ADD COLUMN token_name TEXT;
ALTER TABLE audit_log ADD COLUMN token_kind TEXT;

-- Volumes for paths an image declares with `VOLUME` and the app does not configure.
-- Kept apart from `app_volumes` because they are not part of the app's settings.
CREATE TABLE app_image_volumes (
  app_id     TEXT NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
  mount_path TEXT NOT NULL,
  name       TEXT NOT NULL,
  created_at TEXT NOT NULL,
  PRIMARY KEY (app_id, mount_path)
);
