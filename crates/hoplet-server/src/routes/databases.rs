use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use hoplet_api::{
    Backup, BackupOffsite, BackupStatus, CreateDatabaseRequest, Database, DatabaseCredentials,
    DatabaseEngine, DatabaseEngineInfo, DatabaseImport, DatabaseStatus, ErrorBody, OffsiteStatus,
    PendingRestore, Role,
};
use serde::Deserialize;
use sqlx::{Row, sqlite::SqliteRow};
use tokio_util::io::ReaderStream;
use utoipa::IntoParams;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{Admin, Auth, Developer, Viewer},
    backups, database_import,
    databases::{self, ENGINES, engine_spec},
    error::{ApiError, ApiResult},
    offsite,
    restore_approval::{self, Restore},
    routes::auth::{slugify, validate_name},
    scope,
    state::{AppState, new_id, now},
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_databases, create_database))
        .routes(routes!(list_engines))
        .routes(routes!(get_database, delete_database))
        .routes(routes!(start_database))
        .routes(routes!(stop_database))
        .routes(routes!(reveal_database))
        .routes(routes!(list_backups, create_backup))
        .routes(routes!(delete_backup))
        .routes(routes!(download_backup))
        .routes(routes!(restore_backup))
}

/// Raw dump uploads, outside the JSON body limit and the OpenAPI document.
pub fn streaming_router() -> axum::Router<AppState> {
    axum::Router::new().route(
        "/api/v1/databases/import",
        axum::routing::post(import_database),
    )
}

/// The shared column list, spliced into literal queries at compile time.
macro_rules! select {
    ($tail:literal) => {
        concat!(
            "SELECT d.id, d.project_id, p.name AS project_name, d.name, d.slug, d.engine,
                    d.version, d.status, d.error, d.username, d.db_name, d.host_port, d.created_at
               FROM databases d JOIN projects p ON p.id = d.project_id ",
            $tail
        )
    };
}

fn to_database(r: &SqliteRow) -> ApiResult<Database> {
    let raw_engine: &str = r.get("engine");
    let engine = DatabaseEngine::parse(raw_engine).ok_or_else(|| {
        ApiError::Internal(anyhow::anyhow!("unexpected stored engine {raw_engine:?}"))
    })?;
    let raw_status: &str = r.get("status");
    let status = DatabaseStatus::parse(raw_status).ok_or_else(|| {
        ApiError::Internal(anyhow::anyhow!("unexpected stored status {raw_status:?}"))
    })?;
    Ok(Database {
        id: r.get("id"),
        project_id: r.get("project_id"),
        project_name: r.get("project_name"),
        name: r.get("name"),
        engine,
        version: r.get("version"),
        status,
        error: r.get("error"),
        host: r.get("slug"),
        port: engine_spec(engine).port,
        username: r.get("username"),
        db_name: r.get("db_name"),
        host_port: r
            .get::<Option<i64>, _>("host_port")
            .and_then(|p| u16::try_from(p).ok()),
        created_at: r.get("created_at"),
    })
}

pub(super) async fn load(state: &AppState, org_id: &str, id: &str) -> ApiResult<Database> {
    let row = sqlx::query(select!("WHERE d.id = ? AND d.org_id = ?"))
        .bind(id)
        .bind(org_id)
        .fetch_optional(&state.db)
        .await?;
    match row {
        Some(r) => to_database(&r),
        None => Err(ApiError::NotFound("database")),
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct ListQuery {
    /// Only databases in this project.
    project_id: Option<String>,
}

/// List databases.
#[utoipa::path(get, path = "/api/v1/databases", tag = "databases", params(ListQuery),
    responses((status = 200, body = Vec<Database>)))]
async fn list_databases(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<Database>>> {
    let rows = match q.project_id.as_deref() {
        Some(project_id) => {
            sqlx::query(select!(
                "WHERE d.org_id = ?1 AND d.project_id = ?2 ORDER BY d.created_at DESC"
            ))
            .bind(&auth.org_id)
            .bind(project_id)
            .fetch_all(&state.db)
            .await?
        }
        None => {
            sqlx::query(select!("WHERE d.org_id = ?1 ORDER BY d.created_at DESC"))
                .bind(&auth.org_id)
                .fetch_all(&state.db)
                .await?
        }
    };
    rows.iter()
        .map(to_database)
        .collect::<ApiResult<Vec<_>>>()
        .map(Json)
}

/// Engines and versions Hoplet can run.
#[utoipa::path(get, path = "/api/v1/databases/engines", tag = "databases",
    responses((status = 200, body = Vec<DatabaseEngineInfo>)))]
async fn list_engines(_auth: Auth<Viewer>) -> Json<Vec<DatabaseEngineInfo>> {
    Json(
        ENGINES
            .iter()
            .map(|e| DatabaseEngineInfo {
                engine: e.engine,
                label: e.label.to_string(),
                versions: e.versions.iter().map(|v| v.to_string()).collect(),
                port: e.port,
            })
            .collect(),
    )
}

/// Create a database and start it. Poll the database until it is `running`.
#[utoipa::path(post, path = "/api/v1/databases", tag = "databases", request_body = CreateDatabaseRequest,
    responses((status = 202, body = Database), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn create_database(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Json(req): Json<CreateDatabaseRequest>,
) -> ApiResult<(StatusCode, Json<Database>)> {
    if !auth.is_interactive() && crate::spec_service::get_mcp_policy(&state).await == "deny" {
        return Err(ApiError::Forbidden(
            "non-interactive database mutations are disabled by server policy (mcp_apply = deny)",
        ));
    }
    let name = validate_name("database name", &req.name, 64)?;
    let slug = slugify(&name);
    let spec = engine_spec(req.engine);
    // Only offered versions: the value becomes part of an image reference.
    let version = match req
        .version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        None => spec.versions[0],
        Some(v) => spec
            .versions
            .iter()
            .copied()
            .find(|offered| *offered == v)
            .ok_or_else(|| {
                ApiError::validation(format!(
                    "{} {v} is not offered. Choose one of: {}",
                    spec.label,
                    spec.versions.join(", ")
                ))
            })?,
    };

    require_project(&state, &auth.org_id, &req.project_id).await?;
    require_free_name(&state, &req.project_id, &name, &slug).await?;

    let id = new_id();
    let (username, db_name) = databases::identifiers(req.engine, &slug);
    let password_enc = state.vault.encrypt(&databases::new_password())?;
    sqlx::query(
        "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume, db_name,
                                username, password_enc, status, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'creating', ?)",
    )
    .bind(&id)
    .bind(&auth.org_id)
    .bind(&req.project_id)
    .bind(&name)
    .bind(&slug)
    .bind(req.engine.as_str())
    .bind(version)
    .bind(databases::volume_name(&id))
    .bind(&db_name)
    .bind(&username)
    .bind(&password_enc)
    .bind(now())
    .execute(&state.db)
    .await?;
    auth.audit(&state, "database.create", Some(&id), Some(&name))
        .await?;
    let _ = crate::spec_service::record_mutation(
        &state,
        &req.project_id,
        auth.spec_origin(),
        Some(&auth.user_id),
        &format!("+database {name}"),
    )
    .await;
    tokio::spawn(databases::provision(state.clone(), id.clone()));
    Ok((
        StatusCode::ACCEPTED,
        Json(load(&state, &auth.org_id, &id).await?),
    ))
}

#[derive(Deserialize)]
struct ImportQuery {
    project_id: String,
    /// Name of the database to create. An existing one is never touched.
    name: String,
    version: Option<String>,
    /// SHA-256 of the dump file, to catch a damaged upload.
    sha256: Option<String>,
}

/// `POST /api/v1/databases/import`: restore a `pg_dump --format=custom` file
/// into a new PostgreSQL database. Answers once the restore is checked.
async fn import_database(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Query(q): Query<ImportQuery>,
    body: Body,
) -> ApiResult<(StatusCode, Json<DatabaseImport>)> {
    auth.require_interactive("importing a database dump needs a signed-in person")?;
    let name = validate_name("database name", &q.name, 64)?;
    let target = database_import::Target::new(&name, q.version.as_deref())?;
    require_project(&state, &auth.org_id, &q.project_id).await?;
    require_free_name(&state, &q.project_id, &name, &target.slug).await?;

    let spool = database_import::receive(&state, body, q.sha256.as_deref()).await?;
    // A large upload can outlive the session or an administrator's role.
    if !crate::auth::verify_still_valid(&state, &auth.snapshot(), Role::Admin).await {
        return Err(ApiError::Forbidden("admin access expired during upload"));
    }
    let id = database_import::claim(&state, &auth.org_id, &q.project_id, &name, &target).await?;
    // On its own task: a client that hangs up must not stop a restore half way.
    tokio::spawn(async move {
        // Recorded before anything runs, so a failed import is still on file.
        let audited = auth
            .audit(&state, "database.import", Some(&id), Some(&name))
            .await;
        let validation = match audited {
            Ok(()) => database_import::run(&state, &id, &target, &spool).await,
            Err(e) => {
                database_import::discard(&state, &id).await;
                Err(e)
            }
        }?;
        let _ = crate::spec_service::record_mutation(
            &state,
            &q.project_id,
            auth.spec_origin(),
            Some(&auth.user_id),
            &format!("+database {name}"),
        )
        .await;
        Ok((
            StatusCode::CREATED,
            Json(DatabaseImport {
                database: load(&state, &auth.org_id, &id).await?,
                validation,
            }),
        ))
    })
    .await
    .map_err(|e| ApiError::Internal(e.into()))?
}

async fn require_project(state: &AppState, org_id: &str, project_id: &str) -> ApiResult<()> {
    let project: Option<String> =
        sqlx::query_scalar("SELECT id FROM projects WHERE id = ? AND org_id = ?")
            .bind(project_id)
            .bind(org_id)
            .fetch_optional(&state.db)
            .await?;
    project.map(drop).ok_or(ApiError::NotFound("project"))
}

/// Apps and databases share the project's DNS names.
async fn require_free_name(
    state: &AppState,
    project_id: &str,
    name: &str,
    slug: &str,
) -> ApiResult<()> {
    let taken: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM databases WHERE project_id = ?1 AND (slug = ?2 OR name = ?3))
              + (SELECT COUNT(*) FROM apps WHERE project_id = ?1 AND slug = ?2)",
    )
    .bind(project_id)
    .bind(slug)
    .bind(name)
    .fetch_one(&state.db)
    .await?;
    if taken > 0 {
        return Err(ApiError::Conflict(format!(
            "this project already has an app or database called {name}. Choose another name"
        )));
    }
    Ok(())
}

/// Get one database.
#[utoipa::path(get, path = "/api/v1/databases/{id}", tag = "databases", params(("id" = String, Path)),
    responses((status = 200, body = Database), (status = 404, body = ErrorBody)))]
async fn get_database(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<Json<Database>> {
    load(&state, &auth.org_id, &id).await.map(Json)
}

/// Start a stopped or failed database on its existing data.
#[utoipa::path(post, path = "/api/v1/databases/{id}/start", tag = "databases", params(("id" = String, Path)),
    responses((status = 202, body = Database), (status = 409, body = ErrorBody)))]
async fn start_database(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<Database>)> {
    let db = load(&state, &auth.org_id, &id).await?;
    // The status flip is the lock: only one caller moves it to `creating`,
    // and never while a delete or restore holds `busy_op`.
    let claimed = sqlx::query(
        "UPDATE databases SET status = 'creating', error = NULL
          WHERE id = ? AND status IN ('stopped', 'failed') AND busy_op IS NULL",
    )
    .bind(&id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if claimed == 0 {
        return Err(ApiError::Conflict(format!(
            "{} is already running, starting, or busy",
            db.name
        )));
    }
    auth.audit(&state, "database.start", Some(&id), Some(&db.name))
        .await?;
    tokio::spawn(databases::provision(state.clone(), id.clone()));
    Ok((
        StatusCode::ACCEPTED,
        Json(load(&state, &auth.org_id, &id).await?),
    ))
}

/// Stop a running database. Its data is kept.
#[utoipa::path(post, path = "/api/v1/databases/{id}/stop", tag = "databases", params(("id" = String, Path)),
    responses((status = 200, body = Database), (status = 409, body = ErrorBody), (status = 503, body = ErrorBody)))]
async fn stop_database(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<Json<Database>> {
    let db = load(&state, &auth.org_id, &id).await?;
    let claimed = sqlx::query(
        "UPDATE databases SET status = 'stopped', error = NULL, container_id = NULL, host_port = NULL
          WHERE id = ? AND status IN ('running', 'failed') AND busy_op IS NULL",
    )
    .bind(&id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if claimed == 0 {
        return Err(ApiError::Conflict(format!(
            "{} is not running or is busy. Wait for the current operation to finish",
            db.name
        )));
    }
    if let Err(e) = databases::remove_containers(&state, &id).await {
        let message = format!("could not stop the database container ({e:#})");
        sqlx::query("UPDATE databases SET status = 'failed', error = ? WHERE id = ?")
            .bind(&message)
            .bind(&id)
            .execute(&state.db)
            .await?;
        return Err(ApiError::Unavailable(message));
    }
    auth.audit(&state, "database.stop", Some(&id), Some(&db.name))
        .await?;
    load(&state, &auth.org_id, &id).await.map(Json)
}

/// Delete a database and all of its data.
#[utoipa::path(delete, path = "/api/v1/databases/{id}", tag = "databases", params(("id" = String, Path)),
    responses((status = 204), (status = 409, body = ErrorBody), (status = 503, body = ErrorBody)))]
async fn delete_database(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if !auth.is_interactive() && crate::spec_service::get_mcp_policy(&state).await == "deny" {
        return Err(ApiError::Forbidden(
            "non-interactive database mutations are disabled by server policy (mcp_apply = deny)",
        ));
    }
    let db = load(&state, &auth.org_id, &id).await?;
    // Atomically claim the row for deletion so concurrent start/stop/restore/backup
    // calls cannot race and leave orphaned containers.
    let claimed = sqlx::query(
        "UPDATE databases SET busy_op = 'deleting'
          WHERE id = ? AND org_id = ? AND status != 'creating' AND busy_op IS NULL
            AND NOT EXISTS (SELECT 1 FROM backups WHERE database_id = ? AND status = 'running')",
    )
    .bind(&id)
    .bind(&auth.org_id)
    .bind(&id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if claimed == 0 {
        return Err(ApiError::Conflict(format!(
            "{} is still starting, backing up, or busy. Wait for it to finish, then delete",
            db.name
        )));
    }
    let volume: String = sqlx::query_scalar("SELECT volume FROM databases WHERE id = ?")
        .bind(&id)
        .fetch_one(&state.db)
        .await?;
    // The engine goes first: once the row is gone nothing remembers the volume.
    if let Err(e) = databases::destroy(&state, &id, &volume).await {
        let _ = sqlx::query("UPDATE databases SET busy_op = NULL WHERE id = ?")
            .bind(&id)
            .execute(&state.db)
            .await;
        return Err(ApiError::Unavailable(format!(
            "could not remove the database ({e:#}). Nothing was deleted"
        )));
    }
    backups::remove_all(&state, &id).await;
    sqlx::query("DELETE FROM databases WHERE id = ? AND org_id = ?")
        .bind(&id)
        .bind(&auth.org_id)
        .execute(&state.db)
        .await?;
    let _ = crate::spec_service::record_mutation(
        &state,
        &db.project_id,
        auth.spec_origin(),
        Some(&auth.user_id),
        &format!("-database {}", db.name),
    )
    .await;
    auth.audit(&state, "database.delete", Some(&id), Some(&db.name))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Reveal the password and connection URL. Recorded in the audit log.
#[utoipa::path(post, path = "/api/v1/databases/{id}/reveal", tag = "databases", params(("id" = String, Path)),
    responses((status = 200, body = DatabaseCredentials), (status = 404, body = ErrorBody)))]
async fn reveal_database(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<Json<DatabaseCredentials>> {
    let db = load(&state, &auth.org_id, &id).await?;
    // Recorded before the secret leaves the vault.
    auth.audit(&state, "database.reveal", Some(&id), Some(&db.name))
        .await?;
    let enc: String = sqlx::query_scalar("SELECT password_enc FROM databases WHERE id = ?")
        .bind(&id)
        .fetch_one(&state.db)
        .await?;
    let password = state.vault.decrypt(&enc)?;
    let url = engine_spec(db.engine).url(&db.username, &password, &db.host, db.port, &db.db_name);
    Ok(Json(DatabaseCredentials { password, url }))
}

// ------------------------------------------------------------------ backups

macro_rules! select_backups {
    ($tail:literal) => {
        concat!(
            "SELECT b.id, b.database_id, b.status, b.size_bytes, b.error, b.created_at, b.scheduled,
                    b.finished_at, b.path, b.original_created_at, b.offsite_status, b.offsite_error,
                    b.offsite_at, EXISTS (SELECT 1 FROM backup_storage s WHERE s.org_id = b.org_id)
                        AS has_storage, d.engine, d.busy_op, d.name AS database_name
               FROM backups b JOIN databases d ON d.id = b.database_id ",
            $tail
        )
    };
}

fn to_backup(r: &SqliteRow) -> ApiResult<Backup> {
    let status = BackupStatus::parse(r.get::<&str, _>("status")).unwrap_or(BackupStatus::Failed);
    let raw_engine: &str = r.get("engine");
    let engine = DatabaseEngine::parse(raw_engine).ok_or_else(|| {
        ApiError::Internal(anyhow::anyhow!("unexpected stored engine {raw_engine:?}"))
    })?;
    let offsite_status = match r.get::<Option<&str>, _>("offsite_status") {
        Some(s) => OffsiteStatus::parse(s),
        None => {
            (status == BackupStatus::Ok && r.get("has_storage")).then_some(OffsiteStatus::Pending)
        }
    };
    Ok(Backup {
        id: r.get("id"),
        database_id: r.get("database_id"),
        status,
        size_bytes: r.get("size_bytes"),
        error: r.get("error"),
        restorable: status == BackupStatus::Ok && backups::restorable(engine),
        scheduled: r.get("scheduled"),
        created_at: r.get("created_at"),
        finished_at: r.get("finished_at"),
        offsite: offsite_status.map(|status| BackupOffsite {
            status,
            error: r.get("offsite_error"),
            stored_at: r.get("offsite_at"),
        }),
        original_created_at: r.get("original_created_at"),
    })
}

/// A backup in the caller's org, with its file and database name.
pub(super) struct BackupFile {
    pub(super) backup: Backup,
    path: Option<String>,
    database_name: String,
    busy_op: Option<String>,
}

pub(super) async fn load_backup(state: &AppState, org_id: &str, id: &str) -> ApiResult<BackupFile> {
    let r = sqlx::query(select_backups!("WHERE b.id = ? AND b.org_id = ?"))
        .bind(id)
        .bind(org_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("backup"))?;
    Ok(BackupFile {
        backup: to_backup(&r)?,
        path: r.get("path"),
        database_name: r.get("database_name"),
        busy_op: r.get("busy_op"),
    })
}

/// Backups of a database, newest first.
#[utoipa::path(get, path = "/api/v1/databases/{id}/backups", tag = "databases", params(("id" = String, Path)),
    responses((status = 200, body = Vec<Backup>), (status = 404, body = ErrorBody)))]
async fn list_backups(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Backup>>> {
    load(&state, &auth.org_id, &id).await?;
    let rows = sqlx::query(select_backups!(
        "WHERE b.database_id = ? ORDER BY b.created_at DESC LIMIT 100"
    ))
    .bind(&id)
    .fetch_all(&state.db)
    .await?;
    rows.iter()
        .map(to_backup)
        .collect::<ApiResult<_>>()
        .map(Json)
}

/// Take a backup now. The dump runs in the background; poll the list.
#[utoipa::path(post, path = "/api/v1/databases/{id}/backups", tag = "databases", params(("id" = String, Path)),
    responses((status = 202, body = Backup), (status = 409, body = ErrorBody)))]
async fn create_backup(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<Backup>)> {
    let db = load(&state, &auth.org_id, &id).await?;
    if db.status != hoplet_api::DatabaseStatus::Running {
        return Err(ApiError::Conflict(format!(
            "{} is not running. Start it to take a backup",
            db.name
        )));
    }
    crate::deploy::ensure_disk_space(&state)
        .await
        .map_err(|e| ApiError::Unavailable(e.to_string()))?;
    let Some(backup_id) = backups::begin(&state, &auth.org_id, &id, false).await? else {
        return Err(ApiError::Conflict(format!(
            "a backup or restore of {} is already running",
            db.name
        )));
    };
    auth.audit(&state, "database.backup", Some(&id), Some(&db.name))
        .await?;
    tokio::spawn(backups::run(state.clone(), backup_id.clone(), id));
    let backup = load_backup(&state, &auth.org_id, &backup_id).await?.backup;
    Ok((StatusCode::ACCEPTED, Json(backup)))
}

/// Delete a backup, its file and its off-site copy.
#[utoipa::path(delete, path = "/api/v1/backups/{id}", tag = "databases", params(("id" = String, Path)),
    responses((status = 204), (status = 409, body = ErrorBody)))]
async fn delete_backup(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let file = load_backup(&state, &auth.org_id, &id).await?;
    if file.busy_op.as_deref() == Some("restoring") {
        return Err(ApiError::Conflict("a restore is in progress".into()));
    }
    if file.backup.status == BackupStatus::Running {
        return Err(ApiError::Conflict("this backup is still running".into()));
    }
    if let Some(path) = &file.path
        && let Err(e) = tokio::fs::remove_file(path).await
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(ApiError::Internal(
            anyhow::Error::from(e).context("removing the backup"),
        ));
    }
    let mut tx = state.db.begin().await?;
    offsite::forget(&mut tx, &id).await?;
    sqlx::query("DELETE FROM backups WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state.caches.offsite_wake.notify_one();
    auth.audit(
        &state,
        "backup.delete",
        Some(&id),
        Some(&file.database_name),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Download a backup file. It holds the database's data, so this is audited.
#[utoipa::path(get, path = "/api/v1/backups/{id}/download", tag = "databases", params(("id" = String, Path)),
    responses((status = 200, content_type = "application/octet-stream"), (status = 404, body = ErrorBody)))]
async fn download_backup(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let file = load_backup(&state, &auth.org_id, &id).await?;
    let Some(path) = file.path.filter(|_| file.backup.status == BackupStatus::Ok) else {
        return Err(ApiError::NotFound("backup file"));
    };
    let local = std::path::Path::new(&path);
    let body = if tokio::fs::try_exists(local).await.unwrap_or(false) {
        let reader = backups::open_decrypted(state.vault.clone(), local)
            .await
            .map_err(|_| ApiError::NotFound("backup file"))?;
        Body::from_stream(ReaderStream::new(reader))
    } else {
        let copy = offsite::open(&state, &id)
            .await
            .map_err(|e| ApiError::Unavailable(format!("{e:#}")))?
            .ok_or(ApiError::NotFound("backup file"))?;
        Body::from_stream(ReaderStream::new(copy))
    };
    let len = file.backup.size_bytes.and_then(|s| u64::try_from(s).ok());
    auth.audit(
        &state,
        "backup.download",
        Some(&id),
        Some(&file.database_name),
    )
    .await?;

    let extension = std::path::Path::new(&path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin");
    // Only slug characters reach the header, so it needs no quoting rules.
    let stamp: String = file
        .backup
        .original_created_at
        .as_ref()
        .unwrap_or(&file.backup.created_at)
        .chars()
        .take(19)
        .filter(char::is_ascii_digit)
        .collect();
    let filename = format!("{}-{stamp}.{extension}", slugify(&file.database_name));
    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        "application/octet-stream".parse().expect("static"),
    );
    if let Ok(v) = format!("attachment; filename=\"{filename}\"").parse() {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Some(len) = len {
        headers.insert(header::CONTENT_LENGTH, len.into());
    }
    headers.insert(header::CACHE_CONTROL, "no-store".parse().expect("static"));
    Ok(response)
}

/// Restore a backup into its database by applying the engine dump (`pg_restore --clean`
/// for PostgreSQL, SQL replay for MySQL/MariaDB, or `mongorestore --drop` for MongoDB).
/// Overwrites objects included in the dump; tables, collections, or other objects created
/// after the backup can remain. The file is checked first; if it is missing or damaged, the
/// off-site copy is used.
///
/// An MCP connection whose policy requires approval gets `202` first. Once a person approves,
/// the same connection repeats the request with `approval_id` set to the returned `plan_id`.
#[utoipa::path(post, path = "/api/v1/backups/{id}/restore", tag = "databases",
    params(("id" = String, Path), RestoreQuery),
    responses((status = 204), (status = 202, body = PendingRestore), (status = 403, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn restore_backup(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
    Query(query): Query<RestoreQuery>,
) -> ApiResult<Response> {
    // Developers only restore what a person approved for their MCP connection.
    let policy = scope::policy_for(&state, auth.token_kind, auth.token_id.as_deref()).await?;
    let admin = auth.role >= Role::Admin;
    if !admin && policy.is_none() {
        return Err(ApiError::Forbidden("your role does not allow this action"));
    }
    if query.approval_id.is_some() && policy.is_none() {
        return Err(ApiError::validation(
            "approval_id only applies to MCP connections with a policy",
        ));
    }
    let file = load_backup(&state, &auth.org_id, &id).await?;
    if !file.backup.restorable {
        return Err(ApiError::Validation(
            "this backup cannot be restored".into(),
        ));
    }
    let Some(path) = file.path else {
        return Err(ApiError::NotFound("backup file"));
    };
    let needs_approval = match (&policy, auth.token_id.as_deref()) {
        (Some(policy), Some(token_id)) => {
            scope::check_restore(
                &state,
                policy,
                &auth.org_id,
                token_id,
                &file.backup.database_id,
            )
            .await?
        }
        _ => false,
    };
    if !needs_approval && !admin {
        return Err(ApiError::Forbidden("your role does not allow this action"));
    }
    let restore = Restore {
        backup_id: &id,
        database_id: &file.backup.database_id,
        database_name: &file.database_name,
        taken_at: file
            .backup
            .original_created_at
            .as_deref()
            .unwrap_or(&file.backup.created_at),
    };
    let approval = query.approval_id;
    let waiting = match &approval {
        Some(plan) => restore_approval::check(&state, &auth, plan, &restore).await?,
        None if needs_approval => Some(restore_approval::request(&state, &auth, &restore).await?),
        None => None,
    };
    if let Some(waiting) = waiting {
        return Ok((StatusCode::ACCEPTED, Json(waiting)).into_response());
    }
    let claimed = sqlx::query(
        "UPDATE databases SET busy_op = 'restoring'
          WHERE id = ? AND status = 'running' AND busy_op IS NULL
            AND NOT EXISTS (SELECT 1 FROM backups WHERE database_id = ? AND status = 'running')",
    )
    .bind(&file.backup.database_id)
    .bind(&file.backup.database_id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if claimed == 0 {
        return Err(ApiError::Conflict(format!(
            "{} is not running or another backup/restore is already in progress",
            file.database_name
        )));
    }
    // On its own task: a client that hangs up must not stop a restore half way.
    tokio::spawn(async move {
        // Spent here, where a hang-up cannot leave the database marked busy.
        if let Some(plan) = &approval {
            let token_id = auth.token_id.as_deref().unwrap_or_default();
            let spent = restore_approval::claim(&state, plan, token_id).await;
            if !matches!(spent, Ok(true)) {
                let _ = sqlx::query("UPDATE databases SET busy_op = NULL WHERE id = ?")
                    .bind(&file.backup.database_id)
                    .execute(&state.db)
                    .await;
                spent?;
                return Err(ApiError::Conflict(
                    "this approval has already been used or has expired".into(),
                ));
            }
        }
        let detail = match &approval {
            Some(plan) => format!("{} (approved plan {plan})", file.database_name),
            None => file.database_name.clone(),
        };
        // Recorded before the data changes, so a failed restore is still on file.
        let audit_res = auth
            .audit(&state, "backup.restore", Some(&id), Some(&detail))
            .await;
        let restore_res = if let Err(e) = audit_res {
            Err(e)
        } else {
            let path = std::path::Path::new(&path);
            // Nothing is applied from a file that turns out to be cut short.
            async {
                offsite::ensure_local(&state, &id, path).await?;
                backups::restore(&state, &file.backup.database_id, path).await
            }
            .await
            .map_err(|e| ApiError::Conflict(format!("{e:#}")))
        };
        let _ = sqlx::query("UPDATE databases SET busy_op = NULL WHERE id = ?")
            .bind(&file.backup.database_id)
            .execute(&state.db)
            .await;
        crate::snapshot::record_staged_replay(
            &state,
            &auth.org_id,
            &id,
            restore_res.as_ref().err().map(ToString::to_string),
        );
        if let Some(plan) = &approval {
            restore_approval::finish(&state, &auth.org_id, plan, restore_res.is_ok()).await;
        }
        restore_res
    })
    .await
    .map_err(|e| ApiError::Internal(e.into()))??;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct RestoreQuery {
    /// The `plan_id` of an approved restore request.
    approval_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn spawn_databases_router(state: AppState) -> (String, tokio::task::JoinHandle<()>) {
        let (app, _) = router().split_for_parts();
        let app = app.with_state(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });
        (format!("http://{addr}"), handle)
    }

    #[tokio::test]
    async fn redis_ok_backup_is_downloadable_and_not_restorable() {
        let (_dir, state, _proxy) = crate::state::test_support::test_state().await;
        sqlx::query(
            "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                    db_name, username, password_enc, status, created_at)
             VALUES ('db-redis', 'org', 'project', 'cache', 'cache', 'redis', '7.4', 'vol-r',
                     '0', 'default', 'enc', 'running', '2026-12-12T00:00:00Z')",
        )
        .execute(&state.db)
        .await
        .unwrap();

        let rdb_bytes = b"REDIS0011mock-rdb-dump";
        let dump_path = state.config.data_dir.join("cache.rdb");
        tokio::fs::write(&dump_path, rdb_bytes).await.unwrap();

        sqlx::query(
            "INSERT INTO backups (id, org_id, database_id, status, path, size_bytes, created_at, finished_at)
             VALUES ('bkp-redis', 'org', 'db-redis', 'ok', ?, ?, '2026-12-12T00:01:00Z', '2026-12-12T00:01:05Z')",
        )
        .bind(dump_path.to_string_lossy().as_ref())
        .bind(rdb_bytes.len() as i64)
        .execute(&state.db)
        .await
        .unwrap();

        let (base, srv) = spawn_databases_router(state.clone()).await;
        let http = reqwest::Client::new();
        let token = crate::state::test_support::TOKEN;

        // Refusing a new backup must leave the existing recovery copy accessible.
        *state.deploys.disk_sample.lock().unwrap() = Some((1, 1 << 30));
        let refused = http
            .post(format!("{base}/api/v1/databases/db-redis/backups"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(refused.text().await.unwrap().contains("1024 MiB"));

        // 1. Listing marks Redis backup as ok and non-restorable.
        let res = http
            .get(format!("{base}/api/v1/databases/db-redis/backups"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let backups: Vec<Backup> = res.json().await.unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].status, BackupStatus::Ok);
        assert!(!backups[0].restorable);

        // 2. Download streams the RDB payload with attachment headers and content-length.
        let res = http
            .get(format!("{base}/api/v1/backups/bkp-redis/download"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()),
            Some("22")
        );
        let cd = res
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .unwrap();
        assert!(cd.contains(".rdb\""), "expected .rdb filename in {cd}");
        let dl = res.bytes().await.unwrap();
        assert_eq!(&dl[..], rdb_bytes);

        // 3. Restore is rejected with 422.
        let res = http
            .post(format!("{base}/api/v1/backups/bkp-redis/restore"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);

        sqlx::query("UPDATE databases SET busy_op = 'restoring' WHERE id = 'db-redis'")
            .execute(&state.db)
            .await
            .unwrap();
        let res = http
            .delete(format!("{base}/api/v1/backups/bkp-redis"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
        assert!(dump_path.exists());

        srv.abort();
    }

    #[tokio::test]
    async fn creating_database_rejects_duplicate_start_and_delete() {
        let (_dir, state, _proxy) = crate::state::test_support::test_state().await;
        sqlx::query(
            "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                    db_name, username, password_enc, status, created_at)
             VALUES ('db-pg', 'org', 'project', 'primary', 'primary', 'postgres', '17', 'vol-pg',
                     'primary', 'primary', 'enc', 'creating', '2026-12-12T00:00:00Z')",
        )
        .execute(&state.db)
        .await
        .unwrap();

        let (base, srv) = spawn_databases_router(state).await;
        let http = reqwest::Client::new();
        let token = crate::state::test_support::TOKEN;

        let start_res = http
            .post(format!("{base}/api/v1/databases/db-pg/start"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(start_res.status(), StatusCode::CONFLICT);

        let del_res = http
            .delete(format!("{base}/api/v1/databases/db-pg"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::CONFLICT);

        srv.abort();
    }

    #[test]
    fn restore_openapi_doc_describes_engine_scope_and_later_objects() {
        let (_, spec) = router().split_for_parts();
        let op = spec
            .paths
            .paths
            .get("/api/v1/backups/{id}/restore")
            .and_then(|item| item.post.as_ref())
            .expect("restore_backup OpenAPI operation");
        let combined = format!(
            "{} {}",
            op.summary.as_deref().unwrap_or(""),
            op.description.as_deref().unwrap_or("")
        );
        assert!(combined.contains("pg_restore --clean"), "{combined}");
        assert!(combined.contains("mongorestore --drop"), "{combined}");
        assert!(
            combined.contains("after the backup can remain"),
            "{combined}"
        );
    }
}
