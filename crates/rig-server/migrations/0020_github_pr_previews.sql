ALTER TABLE github_apps ADD COLUMN events TEXT NOT NULL DEFAULT '["push"]';
ALTER TABLE apps ADD COLUMN preview_pr_number INTEGER;
