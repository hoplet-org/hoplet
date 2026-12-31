//! Durable migration runs. Admins read and plan; an Owner in the dashboard or
//! Hoplet Desktop approves anything that changes the source or target.

use std::{collections::HashSet, convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
    routing::get,
};
use hoplet_api::{
    CreateMigrationRequest, ErrorBody, MigrationActionRequest, MigrationDisposition,
    MigrationEvent, MigrationLockKind, MigrationPhase, MigrationPlan, MigrationRun,
    MigrationRunDetail, MigrationRunState, MigrationVersionRequest, Role,
    SubmitMigrationPlanRequest, TokenKind,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::Row;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    approvals::wire,
    auth::{self, Admin, Auth, MinRole, Owner},
    error::{ApiError, ApiResult},
    migration::{
        Coordinator, apps,
        executor::{self, Requester},
        journal,
    },
    state::{AppState, new_id, now},
};

pub fn router() -> OpenApiRouter<AppState> {
    router_with(Arc::default())
}

pub fn router_with(coordinator: Arc<Coordinator>) -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_migrations, create_migration))
        .routes(routes!(get_migration))
        .routes(routes!(plan_migration))
        .routes(routes!(prepare_migration))
        .routes(routes!(verify_migration))
        .routes(routes!(cutover_migration))
        .routes(routes!(rollback_migration))
        .routes(routes!(finalize_migration))
        .routes(routes!(cancel_migration))
        .routes(routes!(reconcile_migration))
        .route("/api/v1/migrations/{id}/events", get(migration_events))
        .layer(Extension(coordinator))
}

/// Host-wide and cross-project, so MCP connections cannot use it.
fn people<R: MinRole>(auth: &Auth<R>) -> ApiResult<()> {
    if auth.token_kind == Some(TokenKind::Oauth) {
        return Err(ApiError::Forbidden(
            "migrations are not available to MCP connections",
        ));
    }
    Ok(())
}

fn check_version(run: &MigrationRun, version: i64) -> ApiResult<()> {
    if run.version != version {
        return Err(stale());
    }
    Ok(())
}

fn stale() -> ApiError {
    ApiError::Conflict("the migration changed; reload it and try again".into())
}

fn conflict(message: &str) -> ApiError {
    ApiError::Conflict(message.into())
}

/// Identifiers have no room for credentials, queries or embedded files.
fn identifier(field: &str, value: &str) -> ApiResult<()> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || " ._:/-".contains(c);
    if value.is_empty()
        || value.len() > 256
        || !value.chars().all(allowed)
        || hoplet_migrate::apps::looks_like_token(value)
    {
        return Err(ApiError::validation(format!(
            "{field} must be 1 to 256 characters of letters, digits, spaces and . _ : / -"
        )));
    }
    Ok(())
}

/// Migration runs, newest first.
#[utoipa::path(get, path = "/api/v1/migrations", tag = "migrations",
    responses((status = 200, body = Vec<MigrationRun>)))]
async fn list_migrations(
    State(state): State<AppState>,
    auth: Auth<Admin>,
) -> ApiResult<Json<Vec<MigrationRun>>> {
    people(&auth)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM migration_runs WHERE org_id = ? ORDER BY id DESC LIMIT 100",
        journal::RUN_COLUMNS
    )))
    .bind(&auth.org_id)
    .fetch_all(&state.db)
    .await?;
    rows.iter()
        .map(journal::run_from)
        .collect::<ApiResult<_>>()
        .map(Json)
}

/// Start a draft run.
#[utoipa::path(post, path = "/api/v1/migrations", tag = "migrations",
    request_body = CreateMigrationRequest,
    responses((status = 201, body = MigrationRun), (status = 200, body = MigrationRun),
        (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn create_migration(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Json(req): Json<CreateMigrationRequest>,
) -> ApiResult<(StatusCode, Json<MigrationRun>)> {
    people(&auth)?;
    let name = req.name.trim();
    if name.is_empty()
        || name.len() > 100
        || name.chars().any(char::is_control)
        || hoplet_migrate::apps::looks_like_token(name)
    {
        return Err(ApiError::validation("name must be 1 to 100 characters"));
    }
    identifier("source_instance", &req.source_instance)?;
    identifier("idempotency_key", &req.idempotency_key)?;
    let id = new_id();
    let mut tx = state.db.begin().await?;
    let created = sqlx::query(
        "INSERT INTO migration_runs
             (id, org_id, name, source_instance, create_key, state, created_by, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, 'draft', ?, ?, ?)
         ON CONFLICT (org_id, create_key) DO NOTHING",
    )
    .bind(&id)
    .bind(&auth.org_id)
    .bind(name)
    .bind(&req.source_instance)
    .bind(&req.idempotency_key)
    .bind(&auth.user_id)
    .bind(now())
    .bind(now())
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if created {
        journal::event(&mut tx, &id, "run", MigrationRunState::Draft, None, None).await?;
    }
    let id: String =
        sqlx::query_scalar("SELECT id FROM migration_runs WHERE org_id = ? AND create_key = ?")
            .bind(&auth.org_id)
            .bind(&req.idempotency_key)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
    let run = journal::run(&state.db, &auth.org_id, &id).await?;
    if !created {
        if run.name != name || run.source_instance != req.source_instance {
            return Err(conflict(
                "that idempotency key belongs to another migration",
            ));
        }
        return Ok((StatusCode::OK, Json(run)));
    }
    auth.audit(&state, "migration.create", Some(&id), None)
        .await?;
    Ok((StatusCode::CREATED, Json(run)))
}

/// A run with its plan, steps and checkpoints.
#[utoipa::path(get, path = "/api/v1/migrations/{id}", tag = "migrations",
    params(("id" = String, Path)),
    responses((status = 200, body = MigrationRunDetail), (status = 404, body = ErrorBody)))]
async fn get_migration(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<Json<MigrationRunDetail>> {
    people(&auth)?;
    journal::detail(&state.db, &auth.org_id, &id)
        .await
        .map(Json)
}

fn validate(plan: &MigrationPlan) -> ApiResult<()> {
    if plan.targets.is_empty()
        || plan.targets.len() > 100
        || plan.resources.len() > 2000
        || plan.locks.len() > 2000
        || plan.steps.len() > 500
    {
        return Err(ApiError::validation(
            "a plan needs 1 to 100 targets, at most 2000 resources and locks, and 500 steps",
        ));
    }
    identifier("source_fingerprint", &plan.source_fingerprint)?;
    for resource in &plan.resources {
        identifier("server_id", &resource.server_id)?;
        identifier("environment", &resource.environment)?;
        identifier("kind", &resource.kind)?;
        identifier("native_id", &resource.native_id)?;
    }
    for lock in &plan.locks {
        identifier("lock key", &lock.key)?;
    }
    let mut keys = HashSet::new();
    for step in &plan.steps {
        identifier("step key", &step.key)?;
        identifier("step action", &step.action)?;
        if !keys.insert(&step.key) {
            return Err(ApiError::validation("step keys must be unique"));
        }
    }
    use MigrationPhase::*;
    for phase in [Prepare, Verify, Cutover, PostVerify, Rollback, Finalize] {
        if !plan.steps.iter().any(|s| s.phase == phase) {
            return Err(ApiError::validation(format!(
                "the plan has no {} step",
                wire(phase)
            )));
        }
    }
    Ok(())
}

/// Store the plan to approve. Replacing it changes the digest.
#[utoipa::path(post, path = "/api/v1/migrations/{id}/plan", tag = "migrations",
    params(("id" = String, Path)), request_body = SubmitMigrationPlanRequest,
    responses((status = 200, body = MigrationRun), (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn plan_migration(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
    Json(req): Json<SubmitMigrationPlanRequest>,
) -> ApiResult<Json<MigrationRun>> {
    people(&auth)?;
    let run = journal::run(&state.db, &auth.org_id, &id).await?;
    check_version(&run, req.version)?;
    let plan = req.plan;
    validate(&plan)?;
    apps::validate(&plan)?;
    let json = serde_json::to_string(&plan).map_err(|e| ApiError::Internal(e.into()))?;
    let digest = hex::encode(Sha256::digest(json.as_bytes()));

    let mut tx = state.db.begin().await?;
    let updated = sqlx::query(
        "UPDATE migration_runs SET state = 'planned', plan_json = ?, plan_digest = ?,
                version = version + 1, updated_at = ?
          WHERE id = ? AND version = ? AND state IN ('draft','planned')",
    )
    .bind(&json)
    .bind(&digest)
    .bind(now())
    .bind(&id)
    .bind(req.version)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated != 1 {
        return Err(conflict("only a draft or planned migration can be planned"));
    }
    for table in [
        "DELETE FROM migration_resources WHERE run_id = ?",
        "DELETE FROM migration_targets WHERE run_id = ?",
        "DELETE FROM migration_steps WHERE run_id = ?",
    ] {
        sqlx::query(table).bind(&id).execute(&mut *tx).await?;
    }
    for target in &plan.targets {
        let current: Option<i64> = sqlx::query_scalar(
            "SELECT COALESCE(spec_revision, 0) FROM projects WHERE id = ? AND org_id = ?",
        )
        .bind(&target.project_id)
        .bind(&auth.org_id)
        .fetch_optional(&mut *tx)
        .await?;
        if current.ok_or(ApiError::NotFound("project"))? != target.revision {
            return Err(conflict("a target project changed since the plan was made"));
        }
        sqlx::query(
            "INSERT INTO migration_targets (run_id, project_id, revision) VALUES (?, ?, ?)",
        )
        .bind(&id)
        .bind(&target.project_id)
        .bind(target.revision)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::validation("targets must be unique"))?;
    }
    for r in &plan.resources {
        sqlx::query(
            "INSERT INTO migration_resources
                 (run_id, server_id, environment, kind, native_id, disposition)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&r.server_id)
        .bind(&r.environment)
        .bind(&r.kind)
        .bind(&r.native_id)
        .bind(wire(r.disposition))
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::validation("resources must be unique"))?;
    }
    for (ordinal, step) in plan.steps.iter().enumerate() {
        sqlx::query(
            "INSERT INTO migration_steps (run_id, step_key, ordinal, phase, action)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&step.key)
        .bind(ordinal as i64)
        .bind(wire(step.phase))
        .bind(&step.action)
        .execute(&mut *tx)
        .await?;
    }
    journal::event(&mut tx, &id, "run", MigrationRunState::Planned, None, None).await?;
    tx.commit().await?;
    auth.audit(&state, "migration.plan", Some(&id), Some(&digest))
        .await?;
    journal::run(&state.db, &auth.org_id, &id).await.map(Json)
}

#[derive(Clone, Copy)]
enum Action {
    Prepare,
    Verify,
    Cutover,
    Rollback,
    Finalize,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::Prepare => "prepare",
            Self::Verify => "verify",
            Self::Cutover => "cutover",
            Self::Rollback => "rollback",
            Self::Finalize => "finalize",
        }
    }

    /// The phase this action runs from where `run` stands.
    fn phase(self, run: &MigrationRun) -> ApiResult<MigrationPhase> {
        use MigrationPhase as P;
        use MigrationRunState as S;
        let phase = match (self, run.state, run.phase) {
            (Self::Prepare, S::Planned, _)
            | (Self::Prepare, S::Paused | S::Failed, Some(P::Prepare)) => P::Prepare,
            (Self::Verify, S::Prepared, _)
            | (Self::Verify, S::Paused | S::Failed, Some(P::Verify)) => P::Verify,
            (Self::Verify, S::Verifying, _) | (Self::Verify, S::Paused, Some(P::PostVerify)) => {
                P::PostVerify
            }
            (Self::Cutover, S::Prepared, _) if run.verified => P::Cutover,
            (Self::Cutover, S::Paused, Some(P::Cutover)) => P::Cutover,
            (Self::Rollback, S::Prepared | S::Failed | S::Paused | S::Verifying | S::Active, _) => {
                P::Rollback
            }
            (Self::Finalize, S::Active, _) | (Self::Finalize, S::Paused, Some(P::Finalize)) => {
                P::Finalize
            }
            _ => {
                return Err(ApiError::Conflict(format!(
                    "a {} migration cannot {} now",
                    wire(run.state),
                    self.name()
                )));
            }
        };
        Ok(phase)
    }
}

/// Checks the approval, takes the locks and lease, and starts the phase.
/// Nothing is written unless every step has an executor.
async fn begin<R: MinRole>(
    state: &AppState,
    auth: &Auth<R>,
    coordinator: &Arc<Coordinator>,
    id: &str,
    action: Action,
    req: &MigrationActionRequest,
) -> ApiResult<(StatusCode, MigrationRun)> {
    let run = journal::run(&state.db, &auth.org_id, id).await?;
    identifier("idempotency_key", &req.idempotency_key)?;
    let earlier: Option<String> = sqlx::query_scalar(
        "SELECT action FROM migration_requests WHERE run_id = ? AND idempotency_key = ?",
    )
    .bind(id)
    .bind(&req.idempotency_key)
    .fetch_optional(&state.db)
    .await?;
    if let Some(earlier) = earlier {
        if earlier != action.name() {
            return Err(conflict("that idempotency key was used for another action"));
        }
        return Ok((StatusCode::OK, run));
    }
    check_version(&run, req.version)?;
    if run.plan_digest.as_deref() != Some(req.plan_digest.as_str()) {
        return Err(conflict("the approved plan is not the current plan"));
    }
    if run.busy {
        return Err(conflict("the migration is already running"));
    }
    let phase = action.phase(&run)?;
    let plan = journal::plan(&state.db, id)
        .await?
        .ok_or_else(|| conflict("the migration has no plan"))?;
    if !plan.apps.is_empty() && phase != MigrationPhase::Rollback {
        // Older plans remain removable but cannot bypass the current guards.
        apps::validate(&plan)?;
        if phase == MigrationPhase::Cutover && req.confirm_cutover.as_deref() != Some(id) {
            return Err(conflict(
                "confirm data readiness and cutover with this run ID",
            ));
        }
    }
    // A switched app that drifted must reach its health check so it can
    // restore the old ingress instead of returning a preflight conflict.
    let checking_live = !plan.apps.is_empty()
        && matches!(phase, MigrationPhase::PostVerify | MigrationPhase::Finalize);
    if phase != MigrationPhase::Rollback && !checking_live {
        if plan
            .resources
            .iter()
            .any(|r| r.disposition == MigrationDisposition::AwaitingInput)
        {
            return Err(conflict("the plan has resources awaiting input"));
        }
        match executor::blocker(state, &auth.org_id, id).await? {
            Some("target_changed") => {
                return Err(conflict("a target project changed since the plan was made"));
            }
            Some(_) => return Err(conflict("there is not enough free disk")),
            None => {}
        }
    }
    if let Some(step) = plan
        .steps
        .iter()
        .find(|s| s.phase == phase && !coordinator.supports(&s.action))
    {
        return Err(ApiError::Unavailable(format!(
            "this server cannot run the migration step '{}' yet",
            step.action
        )));
    }

    let mut tx = state.db.begin().await?;
    let taken = sqlx::query(
        "UPDATE migration_runs SET state = ?, phase = ?, lease_owner = ?, lease_expires_at = ?,
                cancel_requested = 0, version = version + 1, updated_at = ?
          WHERE id = ? AND version = ? AND lease_owner IS NULL",
    )
    .bind(wire(executor::busy_state(phase)))
    .bind(wire(phase))
    .bind(coordinator.owner())
    .bind(executor::lease_until())
    .bind(now())
    .bind(id)
    .bind(req.version)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if taken != 1 {
        return Err(stale());
    }
    if phase == MigrationPhase::Verify && !plan.apps.is_empty() {
        sqlx::query("UPDATE migration_runs SET verified = 0 WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE migration_steps SET status = 'pending' WHERE run_id = ? AND action = 'app_verify'")
            .bind(id).execute(&mut *tx).await?;
    }
    let projects = plan
        .targets
        .iter()
        .map(|t| (MigrationLockKind::Project, t.project_id.as_str()));
    let listed = plan.locks.iter().map(|l| (l.kind, l.key.as_str()));
    let ingress = plan
        .apps
        .iter()
        .any(|app| app.route_host.is_some())
        .then_some((MigrationLockKind::Route, "migration-ingress"));
    for (kind, key) in projects.chain(listed).chain(ingress) {
        sqlx::query("INSERT OR IGNORE INTO migration_locks (kind, key, run_id) VALUES (?, ?, ?)")
            .bind(wire(kind))
            .bind(key)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let holder: String =
            sqlx::query_scalar("SELECT run_id FROM migration_locks WHERE kind = ? AND key = ?")
                .bind(wire(kind))
                .bind(key)
                .fetch_one(&mut *tx)
                .await?;
        if holder != id {
            return Err(ApiError::Conflict(format!(
                "another migration holds a {} this one needs",
                wire(kind)
            )));
        }
    }
    sqlx::query(
        "INSERT INTO migration_requests (run_id, idempotency_key, action) VALUES (?, ?, ?)",
    )
    .bind(id)
    .bind(&req.idempotency_key)
    .bind(action.name())
    .execute(&mut *tx)
    .await?;
    journal::event(&mut tx, id, "run", executor::busy_state(phase), None, None).await?;
    tx.commit().await?;

    let accepted = journal::run(&state.db, &auth.org_id, id).await?;
    coordinator.clone().start(
        state.clone(),
        auth.org_id.clone(),
        id.to_string(),
        phase,
        Requester {
            snapshot: auth.snapshot(),
            email: auth.email.clone(),
            ip: auth.ip.clone(),
            auth: Arc::new(auth.as_viewer()),
        },
    );
    Ok((StatusCode::ACCEPTED, accepted))
}

async fn act<R: MinRole>(
    state: AppState,
    auth: Auth<R>,
    coordinator: Arc<Coordinator>,
    id: String,
    action: Action,
    req: MigrationActionRequest,
) -> ApiResult<(StatusCode, Json<MigrationRun>)> {
    people(&auth)?;
    let result = async {
        auth.require_interactive(
            "migration changes are approved by a person in the dashboard or Hoplet Desktop",
        )?;
        begin(&state, &auth, &coordinator, &id, action, &req).await
    }
    .await;
    let detail = match &result {
        Ok(_) => "accepted".to_string(),
        Err(ApiError::Internal(_)) => "refused: internal error".to_string(),
        Err(e) => format!("refused: {e}"),
    };
    auth.audit(
        &state,
        &format!("migration.{}", action.name()),
        Some(&id),
        Some(&detail),
    )
    .await?;
    result.map(|(status, run)| (status, Json(run)))
}

macro_rules! action_route {
    ($(#[$doc:meta])* $handler:ident, $path:literal, $role:ty, $action:expr) => {
        $(#[$doc])*
        #[utoipa::path(post, path = $path, tag = "migrations",
            params(("id" = String, Path)), request_body = MigrationActionRequest,
            responses((status = 202, body = MigrationRun), (status = 200, body = MigrationRun),
                (status = 403, body = ErrorBody), (status = 409, body = ErrorBody),
                (status = 503, body = ErrorBody)))]
        async fn $handler(
            State(state): State<AppState>,
            auth: Auth<$role>,
            Extension(coordinator): Extension<Arc<Coordinator>>,
            Path(id): Path<String>,
            Json(req): Json<MigrationActionRequest>,
        ) -> ApiResult<(StatusCode, Json<MigrationRun>)> {
            act(state, auth, coordinator, id, $action, req).await
        }
    };
}

action_route!(
    /// Copy into a private target.
    prepare_migration, "/api/v1/migrations/{id}/prepare", Owner, Action::Prepare);
action_route!(
    /// Check the prepared target, or the switched one.
    verify_migration, "/api/v1/migrations/{id}/verify", Admin, Action::Verify);
action_route!(
    /// Hand the workload and its routes to Hoplet.
    cutover_migration, "/api/v1/migrations/{id}/cutover", Owner, Action::Cutover);
action_route!(
    /// Return to the source.
    rollback_migration, "/api/v1/migrations/{id}/rollback", Owner, Action::Rollback);
action_route!(
    /// Run the approved cleanup and release the run's locks.
    finalize_migration, "/api/v1/migrations/{id}/finalize", Owner, Action::Finalize);

/// Stop before the next step. A run that changed something must be rolled back.
#[utoipa::path(post, path = "/api/v1/migrations/{id}/cancel", tag = "migrations",
    params(("id" = String, Path)), request_body = MigrationVersionRequest,
    responses((status = 200, body = MigrationRun), (status = 409, body = ErrorBody)))]
async fn cancel_migration(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
    Json(req): Json<MigrationVersionRequest>,
) -> ApiResult<Json<MigrationRun>> {
    people(&auth)?;
    auth.require_interactive("cancelling a migration requires a signed-in person")?;
    let run = journal::run(&state.db, &auth.org_id, &id).await?;
    if run.state == MigrationRunState::Cancelled {
        return Ok(Json(run));
    }
    check_version(&run, req.version)?;
    use MigrationRunState as S;
    if run.busy
        && matches!(
            run.phase,
            Some(
                MigrationPhase::Cutover
                    | MigrationPhase::PostVerify
                    | MigrationPhase::Rollback
                    | MigrationPhase::Finalize
            )
        )
    {
        return Err(conflict(
            "wait for traffic changes to settle, then roll back",
        ));
    }
    if !run.busy {
        if !matches!(run.state, S::Draft | S::Planned | S::Paused | S::Failed) {
            return Err(conflict("this migration cannot be cancelled"));
        }
        if journal::touched(&state.db, &id).await? {
            return Err(conflict(
                "this migration already changed something; roll it back",
            ));
        }
    }
    let mut tx = state.db.begin().await?;
    let updated = sqlx::query(
        "UPDATE migration_runs SET cancel_requested = 1, updated_at = ? WHERE id = ? AND version = ?",
    )
    .bind(now())
    .bind(&id)
    .bind(req.version)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated != 1 {
        return Err(stale());
    }
    if run.busy {
        journal::event(&mut tx, &id, "cancel_requested", run.state, None, None).await?;
    } else {
        journal::settle(&mut tx, &id, S::Cancelled, None).await?;
    }
    tx.commit().await?;
    auth.audit(&state, "migration.cancel", Some(&id), None)
        .await?;
    journal::run(&state.db, &auth.org_id, &id).await.map(Json)
}

/// Look again at steps whose outcome is unknown. Changes nothing outside Hoplet.
#[utoipa::path(post, path = "/api/v1/migrations/{id}/reconcile", tag = "migrations",
    params(("id" = String, Path)), request_body = MigrationVersionRequest,
    responses((status = 200, body = MigrationRun), (status = 409, body = ErrorBody)))]
async fn reconcile_migration(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Extension(coordinator): Extension<Arc<Coordinator>>,
    Path(id): Path<String>,
    Json(req): Json<MigrationVersionRequest>,
) -> ApiResult<Json<MigrationRun>> {
    people(&auth)?;
    auth.require_interactive(
        "migration changes are approved by a person in the dashboard or Hoplet Desktop",
    )?;
    let run = journal::run(&state.db, &auth.org_id, &id).await?;
    check_version(&run, req.version)?;
    coordinator.reconcile(&state, &auth.org_id, &id).await?;
    auth.audit(&state, "migration.reconcile", Some(&id), None)
        .await?;
    journal::run(&state.db, &auth.org_id, &id).await.map(Json)
}

#[derive(Deserialize)]
struct After {
    after: Option<i64>,
}

/// SSE of `migration` events from the journal. Resume with `?after=` or
/// `Last-Event-ID`. Ends with `end` once a finished run is drained.
async fn migration_events(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<After>,
) -> ApiResult<impl IntoResponse> {
    people(&auth)?;
    journal::run(&state.db, &auth.org_id, &id).await?;
    let mut last = query
        .after
        .or_else(|| headers.get("last-event-id")?.to_str().ok()?.parse().ok())
        .unwrap_or(0);
    let snapshot = auth.snapshot();
    let org = auth.org_id.clone();
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        loop {
            if !auth::verify_still_valid(&state, &snapshot, Role::Admin).await {
                let _ = tx
                    .send(Ok(Event::default()
                        .event("revoked")
                        .data("{\"reason\":\"auth_invalid\"}")))
                    .await;
                return;
            }
            // Read the state first: events written before it finished are all visible.
            let Ok(run) = journal::run(&state.db, &org, &id).await else {
                return;
            };
            let Ok(events) = events_after(&state, &id, last).await else {
                return;
            };
            let drained = events.is_empty();
            for event in events {
                last = event.id;
                let Ok(sse) = Event::default()
                    .event("migration")
                    .id(event.id.to_string())
                    .json_data(&event)
                else {
                    return;
                };
                if tx.send(Ok(sse)).await.is_err() {
                    return;
                }
            }
            use MigrationRunState as S;
            if drained {
                if matches!(run.state, S::Cancelled | S::Finalized | S::RolledBack) {
                    let _ = tx.send(Ok(Event::default().event("end").data("{}"))).await;
                    return;
                }
                tokio::select! {
                    _ = tx.closed() => return,
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
            }
        }
    });
    Ok(Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(20))))
}

async fn events_after(state: &AppState, id: &str, after: i64) -> ApiResult<Vec<MigrationEvent>> {
    let rows = sqlx::query(
        "SELECT id, run_id, kind, state, step_key, code, at FROM migration_events
          WHERE run_id = ? AND id > ? ORDER BY id LIMIT 200",
    )
    .bind(id)
    .bind(after)
    .fetch_all(&state.db)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(MigrationEvent {
                id: row.try_get("id")?,
                run_id: row.try_get("run_id")?,
                kind: row.try_get("kind")?,
                state: journal::parse(row.try_get("state")?)?,
                step_key: row.try_get("step_key")?,
                code: row.try_get("code")?,
                at: row.try_get("at")?,
            })
        })
        .collect()
}
