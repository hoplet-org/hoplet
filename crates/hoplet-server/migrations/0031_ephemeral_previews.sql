-- TTL metadata and throwaway databases for ephemeral previews.
-- No foreign keys on purpose: the reaper needs the references after the row they
-- point at is gone, and the client badge outlives a revoked connection.
ALTER TABLE apps ADD COLUMN preview_ttl_seconds INTEGER;
ALTER TABLE apps ADD COLUMN preview_connection_id TEXT;
ALTER TABLE apps ADD COLUMN preview_connection_name TEXT;
ALTER TABLE databases ADD COLUMN preview_app_id TEXT;
CREATE INDEX idx_databases_preview_app ON databases (preview_app_id) WHERE preview_app_id IS NOT NULL;
CREATE INDEX idx_apps_preview_connection ON apps (preview_connection_id) WHERE preview_connection_id IS NOT NULL;
