-- Human approval of pending plans: who asked and who decided, plus the Slack,
-- Discord and webhook channels a person has trusted to carry a decision.

CREATE TABLE plan_approvals (
  plan_id        TEXT PRIMARY KEY REFERENCES spec_plans(id) ON DELETE CASCADE,
  requester_name TEXT NOT NULL,
  decision       TEXT CHECK (decision IN ('approve', 'reject')),
  source         TEXT CHECK (source IN ('web', 'desktop', 'slack', 'discord', 'webhook')),
  actor          TEXT,
  reason         TEXT,
  decided_at     TEXT
);

CREATE TABLE approval_channels (
  channel_id           TEXT PRIMARY KEY REFERENCES alert_channels(id) ON DELETE CASCADE,
  platform             TEXT NOT NULL CHECK (platform IN ('slack', 'discord', 'webhook')),
  -- The destination a person agreed to. Buttons stop if the channel's URL differs.
  url_enc              TEXT NOT NULL,
  -- Slack signing secret or Discord public key.
  verification_key_enc TEXT,
  token_key_enc        TEXT NOT NULL,
  approvers_json       TEXT NOT NULL,
  configured_by        TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE
);

-- One row per message sent. Approve and reject share it, so it works once.
CREATE TABLE approval_tokens (
  token_hash TEXT PRIMARY KEY,
  plan_id    TEXT NOT NULL REFERENCES spec_plans(id) ON DELETE CASCADE,
  channel_id TEXT NOT NULL REFERENCES approval_channels(channel_id) ON DELETE CASCADE,
  expires_at TEXT NOT NULL,
  used_at    TEXT
);
