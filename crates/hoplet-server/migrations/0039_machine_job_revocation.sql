-- Revoke in the same transaction as the permission change. Regranting later
-- must never resurrect a prior offer or permit its late result to win.
CREATE TRIGGER machine_job_grant_removed AFTER DELETE ON machine_grants
BEGIN
    UPDATE machine_jobs
       SET state = 'canceled', result_json = '{"status":"canceled"}', sent_epoch = NULL
     WHERE org_id = OLD.org_id AND server_id = OLD.server_id AND project_id = OLD.project_id
       AND state IN ('queued','assigned','running','reconciling');
END;

CREATE TRIGGER machine_job_role_removed AFTER UPDATE OF can_build, lifecycle ON machine_state
WHEN NEW.can_build = 0 OR NEW.lifecycle IN ('pending','revoked')
BEGIN
    UPDATE machine_jobs
       SET state = 'canceled', result_json = '{"status":"canceled"}', sent_epoch = NULL
     WHERE org_id = NEW.org_id AND server_id = NEW.server_id
       AND state IN ('queued','assigned','running','reconciling');
END;
