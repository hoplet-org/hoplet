-- Separate most recent delivery attempt timestamp from last successful delivery (`last_sent_at`).
ALTER TABLE alert_channels ADD COLUMN last_attempt_at TEXT;

UPDATE alert_channels SET last_attempt_at = last_sent_at WHERE last_sent_at IS NOT NULL;
UPDATE alert_channels SET last_sent_at = NULL WHERE last_error IS NOT NULL;
