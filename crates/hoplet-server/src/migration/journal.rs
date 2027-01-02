//! Reads and writes of the migration tables.

use hoplet_api::{
    MigrationCheckpoint, MigrationPlan, MigrationRun, MigrationRunDetail, MigrationRunState,
    MigrationStep,
};
use serde::de::DeserializeOwned;
use sqlx::{Row, SqliteConnection, SqlitePool, sqlite::SqliteRow};

use crate::{
    approvals::wire,
    error::{ApiError, ApiResult},
    state::now,
};

pub const RUN_COLUMNS: &str = "id, name, source_instance, state, phase, version, plan_digest, \
     verified, lease_owner IS NOT NULL AS busy, cancel_requested, created_at, updated_at";

pub fn parse<T: DeserializeOwned>(value: String) -> ApiResult<T> {
    serde_json::from_value(serde_json::Value::String(value))
        .map_err(|e| ApiError::Internal(e.into()))
}

pub fn run_from(row: &SqliteRow) -> ApiResult<MigrationRun> {
    Ok(MigrationRun {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        source_instance: row.try_get("source_instance")?,
        state: parse(row.try_get("state")?)?,
        phase: row
            .try_get::<Option<String>, _>("phase")?
            .map(parse)
            .transpose()?,
        version: row.try_get("version")?,
        plan_digest: row.try_get("plan_digest")?,
        verified: row.try_get("verified")?,
        busy: row.try_get("busy")?,
        cancel_requested: row.try_get("cancel_requested")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub async fn run(db: &SqlitePool, org_id: &str, id: &str) -> ApiResult<MigrationRun> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM migration_runs WHERE id = ? AND org_id = ?"
    )))
    .bind(id)
    .bind(org_id)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError::NotFound("migration"))?;
    run_from(&row)
}

pub async fn plan(db: &SqlitePool, run_id: &str) -> ApiResult<Option<MigrationPlan>> {
    let json: Option<String> =
        sqlx::query_scalar("SELECT plan_json FROM migration_runs WHERE id = ?")
            .bind(run_id)
            .fetch_one(db)
            .await?;
    json.map(|j| serde_json::from_str(&j).map_err(|e| ApiError::Internal(e.into())))
        .transpose()
}

pub async fn detail(db: &SqlitePool, org_id: &str, id: &str) -> ApiResult<MigrationRunDetail> {
    let run = run(db, org_id, id).await?;
    let rows = sqlx::query(
        "SELECT s.step_key, s.phase, s.action, s.status, s.code,
                c.step_key IS NOT NULL AS observed, c.observed_ref, c.observed_digest
           FROM migration_steps s
           LEFT JOIN migration_checkpoints c USING (run_id, step_key)
          WHERE s.run_id = ? ORDER BY s.ordinal",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let mut steps = Vec::with_capacity(rows.len());
    for row in rows {
        let observed: bool = row.try_get("observed")?;
        steps.push(MigrationStep {
            key: row.try_get("step_key")?,
            phase: parse(row.try_get("phase")?)?,
            action: row.try_get("action")?,
            status: parse(row.try_get("status")?)?,
            code: row.try_get("code")?,
            checkpoint: observed
                .then(|| {
                    Ok::<_, sqlx::Error>(MigrationCheckpoint {
                        observed_ref: row.try_get("observed_ref")?,
                        observed_digest: row.try_get("observed_digest")?,
                    })
                })
                .transpose()?,
        });
    }
    Ok(MigrationRunDetail {
        plan: plan(db, id).await?,
        run,
        steps,
    })
}

pub async fn event(
    tx: &mut SqliteConnection,
    run_id: &str,
    kind: &str,
    state: MigrationRunState,
    step_key: Option<&str>,
    code: Option<&str>,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO migration_events (run_id, kind, state, step_key, code, at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(run_id)
    .bind(kind)
    .bind(wire(state))
    .bind(step_key)
    .bind(code)
    .bind(now())
    .execute(tx)
    .await?;
    Ok(())
}

/// Moves a run to `state`, drops its lease and bumps its version. Terminal
/// states that leave nothing behind also release its locks.
pub async fn settle(
    tx: &mut SqliteConnection,
    run_id: &str,
    state: MigrationRunState,
    code: Option<&str>,
) -> ApiResult<()> {
    sqlx::query(
        "UPDATE migration_runs SET state = ?, lease_owner = NULL, lease_expires_at = NULL,
                version = version + 1, updated_at = ? WHERE id = ?",
    )
    .bind(wire(state))
    .bind(now())
    .bind(run_id)
    .execute(&mut *tx)
    .await?;
    use MigrationRunState::{Cancelled, Finalized, RolledBack};
    if matches!(state, Cancelled | Finalized | RolledBack) {
        sqlx::query("DELETE FROM settings WHERE key = ?")
            .bind(format!("migration_proxy:{run_id}"))
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM migration_locks WHERE run_id = ?")
            .bind(run_id)
            .execute(&mut *tx)
            .await?;
    }
    event(tx, run_id, "run", state, None, code).await
}

/// Whether any step may have changed something.
pub async fn touched(db: &SqlitePool, run_id: &str) -> ApiResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM migration_steps
                        WHERE run_id = ? AND status IN ('succeeded','running','ambiguous'))",
    )
    .bind(run_id)
    .fetch_one(db)
    .await?)
}

/// Whether a target project changed or vanished since the plan was made.
pub async fn drifted(db: &SqlitePool, org_id: &str, run_id: &str) -> ApiResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM migration_targets t
                         LEFT JOIN projects p ON p.id = t.project_id AND p.org_id = ?
                        WHERE t.run_id = ?
                          AND (p.id IS NULL OR COALESCE(p.spec_revision, 0) <> t.revision))",
    )
    .bind(org_id)
    .bind(run_id)
    .fetch_one(db)
    .await?)
}
