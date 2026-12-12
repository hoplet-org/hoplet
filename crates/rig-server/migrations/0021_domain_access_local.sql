-- no-transaction
-- Widen domains.access CHECK constraint to allow 'local' (loopback-only) routes
-- matching access::LOCAL_RANGES and the Web dashboard selector.
PRAGMA foreign_keys = OFF;
BEGIN;

CREATE TABLE domains_new (
  id             TEXT PRIMARY KEY,
  org_id         TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  app_id         TEXT NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
  host           TEXT NOT NULL COLLATE NOCASE,
  tls_mode       TEXT NOT NULL DEFAULT 'auto'
                 CHECK (tls_mode IN ('auto','internal','off','tailscale')),
  access         TEXT NOT NULL DEFAULT 'public'
                 CHECK (access IN ('public','lan','tailscale','local')),
  port           INTEGER CHECK (port IS NULL OR port BETWEEN 1024 AND 65535),
  created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  path           TEXT NOT NULL DEFAULT '/',
  strip_path     INTEGER NOT NULL DEFAULT 0,
  internal_path  TEXT,
  container_port INTEGER CHECK (container_port IS NULL OR container_port BETWEEN 1 AND 65535),
  service_name   TEXT
);

INSERT INTO domains_new (
  id, org_id, app_id, host, tls_mode, access, port, created_at,
  path, strip_path, internal_path, container_port, service_name
)
SELECT
  id, org_id, app_id, host, tls_mode, access, port, created_at,
  path, strip_path, internal_path, container_port, service_name
FROM domains;

DROP TABLE domains;
ALTER TABLE domains_new RENAME TO domains;
CREATE INDEX idx_domains_app ON domains(app_id);
CREATE UNIQUE INDEX idx_domains_host_port_path
  ON domains(host COLLATE NOCASE, ifnull(port, 0), path);

COMMIT;
PRAGMA foreign_keys = ON;
