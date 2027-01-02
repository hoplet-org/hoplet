-- Retirement is an intent. Evacuation requires a complete empty inventory
-- after the fenced removal. Existing records must be checked on their host.
ALTER TABLE machine_releases ADD COLUMN evacuated INTEGER NOT NULL DEFAULT 0
    CHECK (evacuated IN (0, 1) AND (evacuated = 0 OR state IN ('failed', 'retired')));
