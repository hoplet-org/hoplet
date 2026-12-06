-- Explicit build strategies (auto, dockerfile, railpack, spa, compose) and Docker Compose settings.

ALTER TABLE apps ADD COLUMN build_type TEXT NOT NULL DEFAULT 'auto';
ALTER TABLE apps ADD COLUMN compose_path TEXT NOT NULL DEFAULT 'docker-compose.yml';
ALTER TABLE apps ADD COLUMN compose_service TEXT;

-- Backfill existing static-site apps so their build_type accurately reflects 'spa'.
UPDATE apps SET build_type = 'spa' WHERE service_kind = 'static' AND build_type = 'auto';
