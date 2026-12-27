-- Binds an approval in `spec_plans` to one database restore by one connection.
-- Only `plan_id` cascades: losing the binding while the plan remains would turn
-- it into an ordinary plan.
CREATE TABLE restore_approvals (
  plan_id     TEXT PRIMARY KEY REFERENCES spec_plans(id) ON DELETE CASCADE,
  token_id    TEXT NOT NULL,
  backup_id   TEXT NOT NULL,
  database_id TEXT NOT NULL,
  -- Set once, when the restore starts.
  claimed_at  TEXT
);
CREATE INDEX idx_restore_approvals_backup ON restore_approvals (token_id, backup_id);
