-- One S3-compatible bucket per organization that every database backup is copied to.
CREATE TABLE backup_storage (
  org_id            TEXT PRIMARY KEY REFERENCES organizations(id) ON DELETE CASCADE,
  endpoint          TEXT NOT NULL,
  region            TEXT NOT NULL,
  bucket            TEXT NOT NULL,
  prefix            TEXT NOT NULL,                 -- '' or ends with '/'
  access_key_id     TEXT NOT NULL,
  secret_key_enc    TEXT NOT NULL,
  -- Encrypts the copies. Separate from master.key, so they can be read after this server is gone.
  recovery_key_enc  TEXT NOT NULL,
  -- 0 when the bucket refuses deletes (append-only credentials or object lock).
  can_delete        INTEGER NOT NULL DEFAULT 1,
  -- Health of the destination as a whole. One outage is one problem, not one per backup.
  failures          INTEGER NOT NULL DEFAULT 0,
  failing_since     TEXT,
  last_error        TEXT,
  next_attempt_at   TEXT,
  alerted_at        TEXT,
  last_ok_at        TEXT,
  created_at        TEXT NOT NULL
);

-- NULL means not copied yet. Whether that is "pending" depends on storage being connected.
ALTER TABLE backups ADD COLUMN offsite_status TEXT CHECK (offsite_status IN ('uploading','stored','failed'));
ALTER TABLE backups ADD COLUMN offsite_key TEXT;
ALTER TABLE backups ADD COLUMN offsite_error TEXT;
ALTER TABLE backups ADD COLUMN offsite_at TEXT;
-- An interrupted multipart upload, so a restart can abort it instead of leaving billed parts behind.
ALTER TABLE backups ADD COLUMN offsite_upload_id TEXT;
ALTER TABLE backups ADD COLUMN offsite_attempts INTEGER NOT NULL DEFAULT 0;
-- Set on backups imported from storage: when the dump was really taken. Their object may belong
-- to another server, so deleting the row leaves it alone.
ALTER TABLE backups ADD COLUMN original_created_at TEXT;
CREATE INDEX idx_backups_offsite ON backups(org_id, status, offsite_status);

-- Objects to delete. Kept apart from the backup so pruning works while storage is unreachable.
CREATE TABLE offsite_deletions (
  org_id     TEXT NOT NULL REFERENCES backup_storage(org_id) ON DELETE CASCADE,
  object_key TEXT NOT NULL,
  attempts   INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  PRIMARY KEY (org_id, object_key)
);
