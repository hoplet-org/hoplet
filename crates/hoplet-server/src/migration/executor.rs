//! Walks one phase of a run. Intent is committed before an effect starts and
//! the observed result after it, so a crash leaves a `running` step to check.

use std::{sync::Arc, time::Duration};

use hoplet_api::{MigrationPhase, MigrationRunState, Role};
use sqlx::Row;

use super::{Applied, Coordinator, Effect, Observation, Outcome, StepContext, journal};
use crate::{
    approvals::wire,
    auth::{self, AuditEvent, Auth, AuthSnapshot},
    error::{ApiError, ApiResult},
    state::{AppState, new_id, now, ts},
};

const LEASE: Duration = Duration::from_secs(60);
const HEARTBEAT: Duration = Duration::from_secs(20);

/// Who asked, kept so access can be checked again before every step.
pub struct Requester {
    pub snapshot: AuthSnapshot,
    pub email: String,
    pub ip: Option<String>,
    pub auth: Arc<Auth>,
}

pub fn required_role(phase: MigrationPhase) -> Role {
    match phase {
        MigrationPhase::Verify | MigrationPhase::PostVerify => Role::Admin,
        _ => Role::Owner,
    }
}

pub fn busy_state(phase: MigrationPhase) -> MigrationRunState {
    match phase {
        MigrationPhase::Prepare => MigrationRunState::Preparing,
        MigrationPhase::Verify | MigrationPhase::PostVerify => MigrationRunState::Verifying,
        MigrationPhase::Cutover => MigrationRunState::Switching,
        MigrationPhase::Rollback => MigrationRunState::RollingBack,
        MigrationPhase::Finalize => MigrationRunState::Active,
    }
}

fn done_state(phase: MigrationPhase) -> MigrationRunState {
    match phase {
        MigrationPhase::Prepare | MigrationPhase::Verify => MigrationRunState::Prepared,
        MigrationPhase::Cutover => MigrationRunState::Verifying,
        MigrationPhase::PostVerify => MigrationRunState::Active,
        MigrationPhase::Rollback => MigrationRunState::RolledBack,
        MigrationPhase::Finalize => MigrationRunState::Finalized,
    }
}

pub fn lease_until() -> String {
    ts(time::OffsetDateTime::now_utc() + LEASE)
}

/// Free space on the filesystem holding `path`, when it can be told.
pub fn free_bytes(path: &std::path::Path) -> Option<u64> {
    let path = path.canonicalize().ok()?;
    sysinfo::Disks::new_with_refreshed_list()
        .ok()?
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().components().count())
        .map(|d| d.available_space())
}

/// Why the next step must not start, if anything says so.
pub async fn blocker(
    state: &AppState,
    org_id: &str,
    run_id: &str,
) -> ApiResult<Option<&'static str>> {
    if journal::drifted(&state.db, org_id, run_id).await? {
        return Ok(Some("target_changed"));
    }
    let required = journal::plan(&state.db, run_id)
        .await?
        .map_or(0, |p| p.required_bytes);
    if required > 0 && free_bytes(&state.config.data_dir).is_none_or(|free| free < required) {
        return Ok(Some("insufficient_disk"));
    }
    Ok(None)
}

impl Coordinator {
    pub fn owner(&self) -> &str {
        &self.instance
    }

    pub fn supports(&self, action: &str) -> bool {
        self.effects.contains_key(action)
    }

    /// Runs `phase` in the background. The caller has already taken the lease.
    pub fn start(
        self: Arc<Self>,
        state: AppState,
        org_id: String,
        run_id: String,
        phase: MigrationPhase,
        by: Requester,
    ) {
        tokio::spawn(async move {
            // An error leaves the lease to expire; reconcile then inspects the step.
            if let Err(e) = self.drive(&state, &org_id, &run_id, phase, &by).await {
                tracing::error!(run = %run_id, error = ?e, "migration phase stopped");
            }
        });
    }

    async fn drive(
        &self,
        state: &AppState,
        org_id: &str,
        run_id: &str,
        phase: MigrationPhase,
        by: &Requester,
    ) -> ApiResult<()> {
        let steps = sqlx::query(
            "SELECT step_key, action FROM migration_steps
              WHERE run_id = ? AND phase = ? AND status <> 'succeeded' ORDER BY ordinal",
        )
        .bind(run_id)
        .bind(wire(phase))
        .fetch_all(&state.db)
        .await?;
        for row in steps {
            let step = StepContext {
                state: state.clone(),
                actor: Some(by.auth.clone()),
                org_id: org_id.into(),
                run_id: run_id.into(),
                step_key: row.try_get("step_key")?,
                action: row.try_get("action")?,
            };
            let cancelled: bool =
                sqlx::query_scalar("SELECT cancel_requested FROM migration_runs WHERE id = ?")
                    .bind(run_id)
                    .fetch_one(&state.db)
                    .await?;
            let stop = if cancelled {
                Some("cancelled")
            } else if !auth::verify_still_valid(state, &by.snapshot, required_role(phase)).await {
                Some("access_revoked")
            } else if !self.supports(&step.action) {
                Some("executor_unavailable")
            } else if phase == MigrationPhase::Rollback
                || matches!(step.action.as_str(), "app_post_verify" | "app_finalize")
            {
                // Live checks must be able to back out after target drift.
                None
            } else {
                blocker(state, org_id, run_id).await?
            };
            if let Some(code) = stop {
                let next = if code == "cancelled" && !journal::touched(&state.db, run_id).await? {
                    MigrationRunState::Cancelled
                } else {
                    MigrationRunState::Paused
                };
                return self.end(state, &step, phase, by, next, code).await;
            }
            let effect = self.effects[&step.action].clone();

            let Some(mut tx) = self.owned(state, run_id).await? else {
                return Ok(());
            };
            sqlx::query(
                "UPDATE migration_steps SET status = 'running', code = NULL
                  WHERE run_id = ? AND step_key = ?",
            )
            .bind(run_id)
            .bind(&step.step_key)
            .execute(&mut *tx)
            .await?;
            journal::event(
                &mut tx,
                run_id,
                "step_started",
                busy_state(phase),
                Some(&step.step_key),
                None,
            )
            .await?;
            tx.commit().await?;

            let Some(outcome) = self.apply(state, effect, &step).await? else {
                return Ok(());
            };
            let Some(mut tx) = self.owned(state, run_id).await? else {
                return Ok(());
            };
            let (status, kind, code) = match &outcome {
                Outcome::Applied(_) => ("succeeded", "step_succeeded", None),
                Outcome::Failed(code) => ("failed", "step_failed", Some(*code)),
                Outcome::Unknown => ("ambiguous", "step_ambiguous", Some("outcome_unknown")),
            };
            record(&mut tx, &step, status, code).await?;
            if let Outcome::Applied(applied) = &outcome {
                checkpoint(&mut tx, &step, applied).await?;
            }
            journal::event(
                &mut tx,
                run_id,
                kind,
                busy_state(phase),
                Some(&step.step_key),
                code,
            )
            .await?;
            tx.commit().await?;
            match outcome {
                Outcome::Applied(_) => {}
                Outcome::Failed(code) => {
                    // Before the switch the source is still in charge.
                    let next = match phase {
                        _ if code == "traffic_reverted" => MigrationRunState::RolledBack,
                        MigrationPhase::Prepare | MigrationPhase::Verify => {
                            MigrationRunState::Failed
                        }
                        _ => MigrationRunState::Paused,
                    };
                    return self.end(state, &step, phase, by, next, code).await;
                }
                Outcome::Unknown => {
                    let next = MigrationRunState::ReconciliationRequired;
                    return self
                        .end(state, &step, phase, by, next, "outcome_unknown")
                        .await;
                }
            }
        }
        let step = StepContext {
            state: state.clone(),
            actor: None,
            org_id: org_id.into(),
            run_id: run_id.into(),
            step_key: String::new(),
            action: String::new(),
        };
        self.end(state, &step, phase, by, done_state(phase), "completed")
            .await
    }

    /// A write transaction, only while this process still holds the run.
    async fn owned(
        &self,
        state: &AppState,
        run_id: &str,
    ) -> ApiResult<Option<sqlx::Transaction<'static, sqlx::Sqlite>>> {
        let mut tx = state.db.begin().await?;
        let held = sqlx::query(
            "UPDATE migration_runs SET lease_expires_at = ? WHERE id = ? AND lease_owner = ?",
        )
        .bind(lease_until())
        .bind(run_id)
        .bind(&self.instance)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        Ok(held.then_some(tx))
    }

    /// Applies one effect, renewing the lease while it works. `None` when
    /// another process has taken the run.
    async fn apply(
        &self,
        state: &AppState,
        effect: Arc<dyn Effect>,
        step: &StepContext,
    ) -> ApiResult<Option<Outcome>> {
        let context = StepContext {
            state: step.state.clone(),
            actor: step.actor.clone(),
            org_id: step.org_id.clone(),
            run_id: step.run_id.clone(),
            step_key: step.step_key.clone(),
            action: step.action.clone(),
        };
        let mut task = tokio::spawn(async move { effect.apply(&context).await });
        let mut beat = tokio::time::interval(HEARTBEAT);
        beat.tick().await;
        loop {
            tokio::select! {
                done = &mut task => return Ok(Some(done.unwrap_or(Outcome::Unknown))),
                _ = beat.tick() => {
                    let Some(tx) = self.owned(state, &step.run_id).await? else {
                        task.abort();
                        return Ok(None);
                    };
                    tx.commit().await?;
                }
            }
        }
    }

    async fn end(
        &self,
        state: &AppState,
        step: &StepContext,
        phase: MigrationPhase,
        by: &Requester,
        next: MigrationRunState,
        code: &str,
    ) -> ApiResult<()> {
        let Some(mut tx) = self.owned(state, &step.run_id).await? else {
            return Ok(());
        };
        if phase == MigrationPhase::Verify && next == MigrationRunState::Prepared {
            sqlx::query("UPDATE migration_runs SET verified = 1 WHERE id = ?")
                .bind(&step.run_id)
                .execute(&mut *tx)
                .await?;
        }
        journal::settle(&mut tx, &step.run_id, next, Some(code)).await?;
        tx.commit().await?;
        auth::audit(
            state,
            AuditEvent {
                org_id: Some(&step.org_id),
                user_id: Some(&by.snapshot.user_id),
                actor: &by.email,
                action: &format!("migration.{}", wire(phase)),
                target: Some(&step.run_id),
                detail: Some(&format!("{}: {code}", wire(next))),
                ip: by.ip.as_deref(),
            },
        )
        .await
    }

    /// Settles runs whose task is gone, by looking at what really happened.
    /// A load interrupted before its health checkpoint is reversed on startup.
    pub async fn recover(&self, state: &AppState) -> ApiResult<()> {
        let rows = sqlx::query(
            "SELECT id, org_id FROM migration_runs
              WHERE lease_owner IS NOT NULL AND (lease_owner <> ? OR lease_expires_at < ?)",
        )
        .bind(&self.instance)
        .bind(now())
        .fetch_all(&state.db)
        .await?;
        for row in rows {
            let org: String = row.try_get("org_id")?;
            let id: String = row.try_get("id")?;
            let interrupted: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM migration_steps WHERE run_id = ?
                 AND action = 'app_cutover' AND status IN ('running','ambiguous'))",
            )
            .bind(&id)
            .fetch_one(&state.db)
            .await?;
            if interrupted && crate::proxy::restore_migration(state, &id).await.is_err() {
                // Keep the encrypted baseline and locks for explicit retry.
                tracing::warn!(run = %id, "interrupted migration requires ingress restoration");
            }
            self.reconcile(state, &org, &id).await?;
        }
        Ok(())
    }

    /// Observes every unsettled step, then leaves the run paused, or waiting
    /// for reconciliation when a step still cannot be told.
    pub async fn reconcile(&self, state: &AppState, org_id: &str, run_id: &str) -> ApiResult<()> {
        // Take the lease first, so the old task and other requests stand back.
        let claim = new_id();
        let claimed = sqlx::query(
            "UPDATE migration_runs SET lease_owner = ?, lease_expires_at = ?
              WHERE id = ? AND org_id = ? AND (state = 'reconciliation_required'
                    OR (lease_owner IS NOT NULL AND (lease_owner <> ? OR lease_expires_at < ?)))",
        )
        .bind(&claim)
        .bind(lease_until())
        .bind(run_id)
        .bind(org_id)
        .bind(&self.instance)
        .bind(now())
        .execute(&state.db)
        .await?
        .rows_affected();
        if claimed != 1 {
            return Err(ApiError::Conflict("there is nothing to reconcile".into()));
        }
        let rows = sqlx::query(
            "SELECT step_key, action FROM migration_steps
              WHERE run_id = ? AND status IN ('running','ambiguous') ORDER BY ordinal",
        )
        .bind(run_id)
        .fetch_all(&state.db)
        .await?;
        let mut seen = Vec::with_capacity(rows.len());
        for row in rows {
            let step = StepContext {
                state: state.clone(),
                actor: None,
                org_id: org_id.into(),
                run_id: run_id.into(),
                step_key: row.try_get("step_key")?,
                action: row.try_get("action")?,
            };
            let observation = match self.effects.get(&step.action) {
                Some(effect) => effect.observe(&step).await,
                None => Observation::Unknown,
            };
            seen.push((step, observation));
        }
        let mut tx = state.db.begin().await?;
        let held = sqlx::query(
            "UPDATE migration_runs SET lease_owner = ? WHERE id = ? AND lease_owner = ?",
        )
        .bind(&claim)
        .bind(run_id)
        .bind(&claim)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if held != 1 {
            return Ok(());
        }
        let mut next = MigrationRunState::Paused;
        // A crash between checkpoint and settlement must not skip a live
        // health check on retry or finalize without rechecking the ingress.
        sqlx::query(
            "UPDATE migration_steps SET status = 'pending'
            WHERE run_id = ? AND phase = (SELECT phase FROM migration_runs WHERE id = ?)
            AND action IN ('app_cutover','app_post_verify','app_finalize') AND status='succeeded'",
        )
        .bind(run_id)
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
        for (step, observation) in &seen {
            match observation {
                Observation::Applied(applied) => {
                    record(&mut tx, step, "succeeded", None).await?;
                    checkpoint(&mut tx, step, applied).await?;
                }
                Observation::NotApplied => record(&mut tx, step, "pending", None).await?,
                Observation::Unknown => {
                    next = MigrationRunState::ReconciliationRequired;
                    record(&mut tx, step, "ambiguous", Some("outcome_unknown")).await?;
                }
            }
        }
        journal::settle(&mut tx, run_id, next, Some("reconciled")).await?;
        tx.commit().await?;
        Ok(())
    }
}

async fn record(
    tx: &mut sqlx::SqliteConnection,
    step: &StepContext,
    status: &str,
    code: Option<&str>,
) -> ApiResult<()> {
    sqlx::query(
        "UPDATE migration_steps SET status = ?, code = ? WHERE run_id = ? AND step_key = ?",
    )
    .bind(status)
    .bind(code)
    .bind(&step.run_id)
    .bind(&step.step_key)
    .execute(tx)
    .await?;
    Ok(())
}

async fn checkpoint(
    tx: &mut sqlx::SqliteConnection,
    step: &StepContext,
    applied: &Applied,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT OR REPLACE INTO migration_checkpoints
             (run_id, step_key, observed_ref, observed_digest, at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&step.run_id)
    .bind(&step.step_key)
    .bind(&applied.checkpoint.observed_ref)
    .bind(&applied.checkpoint.observed_digest)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    for (project, revision) in &applied.revisions {
        sqlx::query(
            "UPDATE migration_targets SET revision = ? WHERE run_id = ? AND project_id = ?",
        )
        .bind(revision)
        .bind(&step.run_id)
        .bind(project)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}
