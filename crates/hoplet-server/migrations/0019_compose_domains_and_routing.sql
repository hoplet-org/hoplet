-- Multi-service Compose domain routing: target service, container port, path prefix, strip-path, and internal path.

ALTER TABLE domains ADD COLUMN path TEXT NOT NULL DEFAULT '/';
ALTER TABLE domains ADD COLUMN strip_path INTEGER NOT NULL DEFAULT 0;
ALTER TABLE domains ADD COLUMN internal_path TEXT;
ALTER TABLE domains ADD COLUMN container_port INTEGER CHECK (container_port IS NULL OR container_port BETWEEN 1 AND 65535);
ALTER TABLE domains ADD COLUMN service_name TEXT;

-- Allow multiple paths on the same host+listener port (e.g. example.com/ -> web and example.com/api -> api).
DROP INDEX IF EXISTS idx_domains_host_port;
CREATE UNIQUE INDEX idx_domains_host_port_path
  ON domains(host COLLATE NOCASE, ifnull(port, 0), path);
