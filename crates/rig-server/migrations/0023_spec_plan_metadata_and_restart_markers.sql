-- Persist destructive_ops and rebuild_services on spec_plans, add config_restart_needed
-- marker on apps for local services, and store optional memory_mb on managed databases.
ALTER TABLE spec_plans ADD COLUMN destructive_ops_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE spec_plans ADD COLUMN rebuild_services_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE apps ADD COLUMN config_restart_needed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE databases ADD COLUMN memory_mb INTEGER;
