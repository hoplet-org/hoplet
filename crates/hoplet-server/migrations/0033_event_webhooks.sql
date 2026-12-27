-- Outbound event webhooks (generic JSON or GitHub dispatch) and their
-- delivery log. The log is also the retry queue and the cooldown and hourly
-- limit, so a crash loop stays bounded across server restarts.
CREATE TABLE event_webhooks (
  id               TEXT PRIMARY KEY,
  org_id           TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  name             TEXT NOT NULL,
  kind             TEXT NOT NULL CHECK (kind IN ('json','github')),
  url_enc          TEXT,
  url_host         TEXT,
  secret_enc       TEXT,
  headers_enc      TEXT,
  github_json      TEXT,
  events_json      TEXT NOT NULL,
  filter_json      TEXT NOT NULL,
  cooldown_seconds INTEGER NOT NULL,
  max_per_hour     INTEGER NOT NULL,
  enabled          INTEGER NOT NULL DEFAULT 1,
  last_attempt_at  TEXT,
  last_success_at  TEXT,
  last_error       TEXT,
  created_at       TEXT NOT NULL
);
CREATE INDEX idx_event_webhooks_org ON event_webhooks(org_id);

CREATE TABLE webhook_deliveries (
  id              TEXT PRIMARY KEY,
  webhook_id      TEXT NOT NULL REFERENCES event_webhooks(id) ON DELETE CASCADE,
  event_id        TEXT NOT NULL,
  event_type      TEXT NOT NULL,
  dedup_key       TEXT NOT NULL,
  payload         TEXT NOT NULL,
  is_test         INTEGER NOT NULL DEFAULT 0,
  status          TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','delivered','failed')),
  attempts        INTEGER NOT NULL DEFAULT 0,
  response_status INTEGER,
  error           TEXT,
  next_attempt_at TEXT,
  created_at      TEXT NOT NULL,
  finished_at     TEXT
);
CREATE INDEX idx_webhook_deliveries_hook ON webhook_deliveries(webhook_id, created_at);
CREATE INDEX idx_webhook_deliveries_due ON webhook_deliveries(next_attempt_at) WHERE status = 'pending';
