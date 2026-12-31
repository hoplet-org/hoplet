//! Ephemeral preview deployments (`<service>--<preview>.<previews.domain>`),
//! on-demand TLS gate lookup, and background TTL sweeper.

use std::time::Duration;

use anyhow::{Context, Result};
use hoplet_api::spec::sanitize_preview_name;
use hoplet_api::{
    Access, AppStatus, CreatePreviewRequest, DatabaseEngine, DatabaseStatus, McpScopePolicy,
    PreviewInfo, PreviewsSpec, TlsMode,
};
use sqlx::Row;

use crate::{
    access,
    auth::{self, AuditEvent},
    budget,
    crypto::random_token,
    databases::{self, DEFAULT_DATABASE_MEMORY_MB},
    deploy::{self, NewDeployment},
    error::{ApiError, ApiResult},
    proxy,
    state::{AppState, new_id, now, ts},
};

const DEFAULT_PREVIEW_SLEEP_SECS: i64 = 10 * 60; // 10 minutes
const DEFAULT_PREVIEW_TTL_SECS: i64 = 7 * 86_400; // 7 days
const DEFAULT_PREVIEW_MEMORY_MB: i64 = 384;
const PREVIEW_DB_MEMORY_MB: u32 = 256;
const MIN_PREVIEW_TTL_SECS: u64 = 60;
const MAX_PREVIEW_TTL_SECS: u64 = 30 * 86_400;
const MIN_PREVIEW_MEMORY_MB: u32 = 64;
const REAP_INTERVAL: Duration = Duration::from_secs(60);

/// One create at a time, so two requests cannot both pass the RAM and count caps.
static CREATE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Who is asking for a preview.
#[derive(Debug, Clone, Default)]
pub struct Caller {
    pub user_id: Option<String>,
    /// Token or OAuth connection, with its display name.
    pub connection: Option<(String, String)>,
    /// The connection's policy, which may cap preview RAM and count.
    pub policy: Option<McpScopePolicy>,
}

impl Caller {
    /// Whether this caller is an agent (OAuth connection or API token) that may
    /// not touch a preview owned by `owner`.
    pub fn may_not_touch(&self, owner: Option<&str>) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|(id, _)| owner != Some(id.as_str()))
    }
}

const NOT_YOUR_PREVIEW: &str = "this preview belongs to someone else";

/// Refuse an agent that did not create the preview.
pub async fn require_owner(state: &AppState, caller: &Caller, preview_id: &str) -> ApiResult<()> {
    if caller.connection.is_none() {
        return Ok(());
    }
    let owner: Option<String> =
        sqlx::query_scalar("SELECT preview_connection_id FROM apps WHERE id = ?")
            .bind(preview_id)
            .fetch_optional(&state.db)
            .await?
            .flatten();
    if caller.may_not_touch(owner.as_deref()) {
        return Err(ApiError::Forbidden(NOT_YOUR_PREVIEW));
    }
    Ok(())
}

/// The engine network shared by one preview and its throwaway database.
pub fn preview_network(preview_app_id: &str) -> String {
    format!("hoplet-preview-{preview_app_id}")
}

fn check_ttl(ttl: u64) -> ApiResult<i64> {
    if !(MIN_PREVIEW_TTL_SECS..=MAX_PREVIEW_TTL_SECS).contains(&ttl) {
        return Err(ApiError::validation(format!(
            "ttl_seconds must be between {MIN_PREVIEW_TTL_SECS} and {MAX_PREVIEW_TTL_SECS}"
        )));
    }
    Ok(ttl as i64)
}

fn expiry(ttl_secs: i64) -> String {
    ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(ttl_secs))
}

fn preview_db_memory(engine: DatabaseEngine) -> u32 {
    // MySQL and MariaDB do not start reliably in less than the usual default.
    match engine {
        DatabaseEngine::Mysql | DatabaseEngine::Mariadb => DEFAULT_DATABASE_MEMORY_MB,
        _ => PREVIEW_DB_MEMORY_MB,
    }
}

/// Build the single-level wildcard hostname: `<service>--<preview>.<previews_domain>`.
pub fn preview_hostname(service_slug: &str, preview_name: &str, preview_domain: &str) -> String {
    let svc = sanitize_preview_name(service_slug);
    let prev = sanitize_preview_name(preview_name);
    format!(
        "{svc}--{prev}.{}",
        preview_domain
            .trim()
            .trim_start_matches("*.")
            .to_ascii_lowercase()
    )
}

/// Check if `domain` is an active preview hostname (used by loopback-only `/api/v1/internal/tls/ask`).
pub async fn is_approved_preview_domain(state: &AppState, domain: &str) -> Result<bool> {
    let lower = domain.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Ok(false);
    }
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM domains d
           JOIN apps a ON a.id = d.app_id
          WHERE d.host = ? AND a.parent_app_id IS NOT NULL
          LIMIT 1",
    )
    .bind(&lower)
    .fetch_optional(&state.db)
    .await?;
    Ok(found.is_some())
}

/// The parent app id of a preview in this organization.
async fn parent_of(state: &AppState, org_id: &str, preview_id: &str) -> ApiResult<String> {
    sqlx::query_scalar(
        "SELECT parent_app_id FROM apps
          WHERE id = ? AND org_id = ? AND parent_app_id IS NOT NULL",
    )
    .bind(preview_id)
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("preview"))
}

pub async fn get_preview(
    state: &AppState,
    org_id: &str,
    preview_id: &str,
) -> ApiResult<PreviewInfo> {
    let parent = parent_of(state, org_id, preview_id).await?;
    list_previews(state, org_id, &parent)
        .await?
        .into_iter()
        .find(|p| p.id == preview_id)
        .ok_or(ApiError::NotFound("preview"))
}

/// Keep a preview for at least `ttl_secs` from now. Never shortens its life.
pub async fn extend_preview(
    state: &AppState,
    org_id: &str,
    preview_id: &str,
    ttl_secs: u64,
) -> ApiResult<PreviewInfo> {
    let ttl = check_ttl(ttl_secs)?;
    let done = sqlx::query(
        "UPDATE apps SET preview_ttl_seconds = ?1,
                preview_expires_at = max(COALESCE(preview_expires_at, ''), ?2), updated_at = ?3
          WHERE id = ?4 AND org_id = ?5 AND parent_app_id IS NOT NULL",
    )
    .bind(ttl)
    .bind(expiry(ttl))
    .bind(now())
    .bind(preview_id)
    .bind(org_id)
    .execute(&state.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound("preview"));
    }
    get_preview(state, org_id, preview_id).await
}

/// List all previews belonging to `parent_app_id`.
pub async fn list_previews(
    state: &AppState,
    org_id: &str,
    parent_app_id: &str,
) -> ApiResult<Vec<PreviewInfo>> {
    let parent_name: String =
        sqlx::query_scalar("SELECT name FROM apps WHERE id = ? AND org_id = ?")
            .bind(parent_app_id)
            .bind(org_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound("app"))?;

    let rows = sqlx::query(
        "SELECT a.id, a.parent_app_id, a.project_id, a.preview_name, a.status,
                a.sleeping, a.last_request_at, a.memory_mb, a.sleep_after_secs,
                a.preview_expires_at, a.created_at, a.updated_at, a.git_branch, a.preview_pr_number,
                a.preview_ttl_seconds, a.preview_connection_id, a.preview_connection_name,
                db.id AS db_id, db.engine AS db_engine, db.status AS db_status,
                (SELECT group_concat(h.host, char(10)) FROM
                   (SELECT host FROM domains WHERE app_id = a.id ORDER BY host, id) h) AS domains,
                (SELECT tls_mode FROM domains WHERE app_id = a.id ORDER BY host, id LIMIT 1)
                    AS first_tls_mode
           FROM apps a
           LEFT JOIN databases db ON db.preview_app_id = a.id
          WHERE a.parent_app_id = ? AND a.org_id = ?
          ORDER BY a.updated_at DESC",
    )
    .bind(parent_app_id)
    .bind(org_id)
    .fetch_all(&state.db)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let domains: Vec<String> = r
            .get::<Option<String>, _>("domains")
            .map(|d| d.lines().map(str::to_owned).collect())
            .unwrap_or_default();
        let url = domains.first().map(|h| {
            let scheme = if r.get::<Option<&str>, _>("first_tls_mode") == Some("off") {
                "http"
            } else {
                "https"
            };
            format!("{scheme}://{h}")
        });
        let status = AppStatus::parse(r.get("status")).unwrap_or(AppStatus::Idle);
        out.push(PreviewInfo {
            id: r.get("id"),
            parent_app_id: parent_app_id.to_string(),
            parent_app_name: parent_name.clone(),
            project_id: r.get("project_id"),
            preview_name: r
                .get::<Option<String>, _>("preview_name")
                .unwrap_or_default(),
            git_branch: r.get("git_branch"),
            pr_number: r
                .get::<Option<i64>, _>("preview_pr_number")
                .and_then(|n| u64::try_from(n).ok()),
            status,
            sleeping: r.get::<i64, _>("sleeping") != 0,
            last_request_at: r.get("last_request_at"),
            url,
            domains,
            memory_mb: r
                .get::<Option<i64>, _>("memory_mb")
                .and_then(|v| u32::try_from(v).ok()),
            sleep_after_secs: r
                .get::<Option<i64>, _>("sleep_after_secs")
                .and_then(|v| u64::try_from(v).ok()),
            expires_at: r.get("preview_expires_at"),
            ttl_seconds: r
                .get::<Option<i64>, _>("preview_ttl_seconds")
                .and_then(|v| u64::try_from(v).ok()),
            created_by_connection_id: r.get("preview_connection_id"),
            created_by_client: r.get("preview_connection_name"),
            ephemeral_db_id: r.get("db_id"),
            database_engine: r
                .get::<Option<&str>, _>("db_engine")
                .and_then(DatabaseEngine::parse),
            database_status: r
                .get::<Option<&str>, _>("db_status")
                .and_then(DatabaseStatus::parse),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        });
    }
    Ok(out)
}

pub(crate) async fn load_config(
    state: &AppState,
    project_id: &str,
) -> ApiResult<Option<PreviewsSpec>> {
    let spec = crate::spec_service::load_head_spec_optional(state, project_id).await?;
    Ok(spec.and_then(|spec| spec.previews))
}

/// Create or update an ephemeral preview app inheriting from `parent_app_id` and queue its deploy
/// (unless `req.defer_deploy` is set, e.g. when a local build or source upload follows immediately).
pub async fn create_or_update_preview(
    state: &AppState,
    org_id: &str,
    caller: &Caller,
    parent_app_id: &str,
    req: &CreatePreviewRequest,
) -> ApiResult<(PreviewInfo, Option<String>)> {
    let user_id = caller.user_id.as_deref();
    let preview_name = if req.preview_name.trim().is_empty()
        && let Some(n) = req.pr_number
    {
        format!("pr-{n}")
    } else {
        sanitize_preview_name(&req.preview_name)
    };
    if preview_name.is_empty() {
        return Err(ApiError::validation("preview_name cannot be empty"));
    }

    let parent = sqlx::query(
        "SELECT id, project_id, name, slug, source_kind, build_type, image, git_url, git_branch,
                dockerfile_path, compose_path, compose_service, port, memory_mb, cpu_millis, health_path, framework,
                service_kind, build_cmd, start_cmd, release_cmd, static_config_json,
                build_env_json, runtime_opts_json, health_grace_secs
           FROM apps WHERE id = ? AND org_id = ? AND parent_app_id IS NULL",
    )
    .bind(parent_app_id)
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("app"))?;

    let parent_source_kind: String = parent.get("source_kind");
    if parent_source_kind == "image" && req.image_ref.as_deref().is_none_or(|s| s.trim().is_empty())
    {
        return Err(ApiError::validation(
            "Image apps require an explicit image_ref to create a preview",
        ));
    }
    if !req.defer_deploy
        && parent_source_kind == "local"
        && req.image_ref.is_none()
        && req.source_dir.is_none()
    {
        return Err(ApiError::validation(
            "local apps require a local build or source upload to deploy a preview",
        ));
    }

    let ttl_request = req.ttl_seconds.map(check_ttl).transpose()?;
    if req.memory_mb.is_some_and(|m| m < MIN_PREVIEW_MEMORY_MB) {
        return Err(ApiError::validation(format!(
            "memory_mb must be at least {MIN_PREVIEW_MEMORY_MB}"
        )));
    }
    // Agent previews inherit nothing that could reach the parent's data.
    let agent = caller.connection.is_some();
    let compose = parent.get::<String, _>("build_type") == "compose";
    if compose && agent {
        return Err(ApiError::validation(
            "Agent previews of Compose apps are not supported: a Compose file can reach the host",
        ));
    }
    if compose && req.database.is_some() {
        return Err(ApiError::validation(
            "Compose previews bring their own databases",
        ));
    }
    if agent && req.source_dir.is_some() {
        return Err(ApiError::validation(
            "Agent previews cannot build a folder on the server",
        ));
    }

    let project_id: String = parent.get("project_id");
    let parent_name: String = parent.get("name");
    let parent_slug: String = parent.get("slug");

    // Read `[previews]` settings from the project's head spec revision if configured.
    let config = load_config(state, &project_id).await?;
    let prev_cfg = config.as_ref();
    let domain = if let Some(cfg) = prev_cfg.filter(|cfg| !cfg.domain.trim().is_empty()) {
        let tls_mode = match cfg.tls_mode {
            Some(mode) => mode,
            None => proxy::dashboard_domain(&state.db)
                .await?
                .map_or(TlsMode::Auto, |d| d.tls_mode),
        };
        let access = match cfg.access {
            Some(mode) => mode,
            None => match access::load(&state.db).await? {
                Access::Local => Access::Lan,
                mode => mode,
            },
        };
        Some((
            preview_hostname(&parent_slug, &preview_name, &cfg.domain),
            tls_mode,
            access,
        ))
    } else {
        None
    };

    let sleep_secs = req
        .sleep_after_idle_secs
        .or_else(|| prev_cfg.and_then(|p| p.sleep_after_secs))
        .map(|s| s.min(MAX_PREVIEW_TTL_SECS) as i64)
        .unwrap_or(DEFAULT_PREVIEW_SLEEP_SECS);
    let ram_limit = caller.policy.as_ref().and_then(|p| p.preview_ram_limit_mb);
    let mem_mb = req
        .memory_mb
        .map(i64::from)
        .or_else(|| {
            prev_cfg
                .and_then(|p| p.memory.as_ref())
                .and_then(|m| m.max_bytes)
                .map(|b| hoplet_config::units::bytes_to_mb(b) as i64)
        })
        .unwrap_or(DEFAULT_PREVIEW_MEMORY_MB);

    let git_branch = req
        .git_branch
        .clone()
        .or_else(|| parent.get::<Option<String>, _>("git_branch"));
    let now_ts = now();
    let pr_number = req.pr_number.map(|n| n as i64);
    let is_static = parent.get::<String, _>("service_kind") == "static";
    let _creating = CREATE_LOCK.lock().await;

    let current: Option<(String, Option<i64>, Option<i64>, Option<String>)> = sqlx::query_as(
        "SELECT id, memory_mb, preview_ttl_seconds, preview_connection_id FROM apps
          WHERE parent_app_id = ? AND preview_name = ? AND org_id = ?",
    )
    .bind(parent_app_id)
    .bind(&preview_name)
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?;
    if let Some(current) = &current
        && caller.may_not_touch(current.3.as_deref())
    {
        return Err(ApiError::Forbidden(NOT_YOUR_PREVIEW));
    }
    // Once made by an agent, a preview stays isolated whoever updates it.
    let isolated = match &current {
        Some(current) => current.3.is_some(),
        None => agent,
    };
    if current.is_none()
        && let Some((connection, _)) = &caller.connection
        && let Some(max) = caller.policy.as_ref().and_then(|p| p.max_previews)
    {
        let held: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM apps WHERE preview_connection_id = ? AND parent_app_id IS NOT NULL",
        )
        .bind(connection)
        .fetch_one(&state.db)
        .await?;
        if held >= i64::from(max) {
            return Err(ApiError::Forbidden(
                "this connection already has its maximum number of previews. Delete one first",
            ));
        }
    }
    let database: Option<(String, String, String, String)> = match &current {
        Some((id, ..)) => {
            sqlx::query_as(
                "SELECT id, name, engine, status FROM databases WHERE preview_app_id = ?",
            )
            .bind(id)
            .fetch_optional(&state.db)
            .await?
        }
        None => None,
    };
    if let (Some(engine), Some((_, _, existing, _))) = (req.database, &database)
        && engine.as_str() != existing
    {
        return Err(ApiError::Conflict(format!(
            "this preview already has a {existing} database. Delete the preview to change it"
        )));
    }
    if database.as_ref().is_some_and(|d| d.3 == "creating") {
        return Err(ApiError::Conflict(
            "this preview's database is still starting. Try again shortly".into(),
        ));
    }
    let new_engine = req.database.filter(|_| database.is_none());
    let added_db_mb = new_engine.map_or(0, preview_db_memory);
    let mut mem_mb = mem_mb;
    // The policy's RAM limit covers every app and database this connection holds.
    if let Some((connection, _)) = &caller.connection
        && let Some(limit) = ram_limit
    {
        let preview_id = current.as_ref().map(|c| c.0.as_str()).unwrap_or_default();
        let others: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(
                    CASE WHEN a.id != ?2 AND a.service_kind != 'static'
                         THEN COALESCE(a.memory_mb, ?3) ELSE 0 END
                    + COALESCE((SELECT SUM(COALESCE(d.memory_mb, ?4)) FROM databases d
                                 WHERE d.preview_app_id = a.id), 0)), 0)
               FROM apps a WHERE a.preview_connection_id = ?1 AND a.parent_app_id IS NOT NULL",
        )
        .bind(connection)
        .bind(preview_id)
        .bind(DEFAULT_PREVIEW_MEMORY_MB)
        .bind(i64::from(DEFAULT_DATABASE_MEMORY_MB))
        .fetch_one(&state.db)
        .await?;
        let left = i64::from(limit) - others - i64::from(added_db_mb);
        if !is_static {
            // A size nobody asked for shrinks to fit; an explicit one must fit.
            if req.memory_mb.is_none() {
                mem_mb = mem_mb.min(left.max(i64::from(MIN_PREVIEW_MEMORY_MB)));
            }
        }
        if left < if is_static { 0 } else { mem_mb } {
            return Err(ApiError::Forbidden(
                "this would exceed the connection's total preview RAM limit (apps and databases). Delete a preview first",
            ));
        }
    }
    let added_app_mb = if is_static {
        0
    } else {
        let held = current.as_ref().and_then(|c| c.1).unwrap_or(0);
        u32::try_from((mem_mb - held).max(0)).unwrap_or(u32::MAX)
    };
    if added_app_mb > 0 || added_db_mb > 0 {
        let report = budget::compute_budget(state, org_id, None, None).await?;
        budget::check_headroom(&report, added_app_mb, added_db_mb).map_err(ApiError::Conflict)?;
    }
    let ttl_secs = ttl_request
        .or_else(|| current.as_ref().and_then(|c| c.2))
        .or_else(|| {
            prev_cfg
                .and_then(|p| p.ttl_secs)
                .map(|s| s.min(MAX_PREVIEW_TTL_SECS) as i64)
        })
        .unwrap_or(DEFAULT_PREVIEW_TTL_SECS);
    let expires_at = expiry(ttl_secs);

    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;

    // Check if preview already exists for `(parent_app_id, preview_name)`.
    let existing_id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM apps WHERE parent_app_id = ? AND preview_name = ? AND org_id = ?",
    )
    .bind(parent_app_id)
    .bind(&preview_name)
    .bind(org_id)
    .fetch_optional(&mut *tx)
    .await?;

    let created = existing_id.is_none();
    let preview_app_id = if let Some(id) = existing_id {
        sqlx::query(
            "UPDATE apps SET git_branch = ?, memory_mb = ?, sleep_after_secs = ?,
                             preview_expires_at = ?, preview_ttl_seconds = ?, sleeping = 0,
                             updated_at = ?,
                             preview_pr_number = COALESCE(?, preview_pr_number)
              WHERE id = ?",
        )
        .bind(&git_branch)
        .bind(mem_mb)
        .bind(sleep_secs)
        .bind(&expires_at)
        .bind(ttl_secs)
        .bind(&now_ts)
        .bind(pr_number)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        id
    } else {
        let id = new_id();
        let name = format!("{parent_name}--{preview_name}");
        let slug = format!("{parent_slug}--{preview_name}");
        let webhook_secret = state
            .vault
            .encrypt(&random_token(24))
            .map_err(ApiError::Internal)?;

        sqlx::query(
            "INSERT INTO apps (
                id, org_id, project_id, name, slug, source_kind, build_type, image, git_url, git_branch,
                dockerfile_path, compose_path, compose_service, port, memory_mb, cpu_millis, health_path, webhook_secret,
                status, framework, service_kind, build_cmd, start_cmd, release_cmd,
                sleep_after_secs, static_config_json, build_env_json, runtime_opts_json,
                health_grace_secs, parent_app_id, preview_name, preview_expires_at, preview_pr_number,
                preview_ttl_seconds, preview_connection_id, preview_connection_name,
                created_at, updated_at
             ) VALUES (
                ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
                ?, ?, ?, ?, ?, ?, ?, ?,
                'idle', ?, ?, ?, ?, ?,
                ?, ?, ?, ?,
                ?, ?, ?, ?, ?,
                ?, ?, ?, ?, ?
             )",
        )
        .bind(&id)
        .bind(org_id)
        .bind(&project_id)
        .bind(&name)
        .bind(&slug)
        .bind(parent.get::<String, _>("source_kind"))
        .bind(parent.get::<String, _>("build_type"))
        .bind(parent.get::<Option<String>, _>("image"))
        .bind(parent.get::<Option<String>, _>("git_url"))
        .bind(&git_branch)
        .bind(parent.get::<String, _>("dockerfile_path"))
        .bind(parent.get::<String, _>("compose_path"))
        .bind(parent.get::<Option<String>, _>("compose_service"))
        .bind(parent.get::<i64, _>("port"))
        .bind(mem_mb)
        .bind(parent.get::<Option<i64>, _>("cpu_millis"))
        .bind(parent.get::<Option<String>, _>("health_path"))
        .bind(&webhook_secret)
        .bind(parent.get::<Option<String>, _>("framework"))
        .bind(parent.get::<String, _>("service_kind"))
        .bind(parent.get::<Option<String>, _>("build_cmd"))
        .bind(parent.get::<Option<String>, _>("start_cmd"))
        .bind(parent.get::<Option<String>, _>("release_cmd"))
        .bind(sleep_secs)
        .bind(parent.get::<Option<String>, _>("static_config_json"))
        .bind(
            parent
                .get::<Option<String>, _>("build_env_json")
                .filter(|_| !isolated),
        )
        .bind(
            parent
                .get::<Option<String>, _>("runtime_opts_json")
                .filter(|_| !isolated),
        )
        .bind(parent.get::<Option<i64>, _>("health_grace_secs"))
        .bind(parent_app_id)
        .bind(&preview_name)
        .bind(&expires_at)
        .bind(pr_number)
        .bind(ttl_secs)
        .bind(caller.connection.as_ref().map(|c| &c.0))
        .bind(caller.connection.as_ref().map(|c| &c.1))
        .bind(&now_ts)
        .bind(&now_ts)
        .execute(&mut *tx)
        .await?;

        id
    };

    // Copy the concrete binding inside the creation transaction. The preview
    // has its own service ID, generation fence, network, route and cleanup.
    let runtime: Option<String> =
        sqlx::query_scalar("SELECT server_id FROM app_run_placement WHERE app_id=?")
            .bind(parent_app_id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(machine) = runtime {
        if database.is_some() || new_engine.is_some() || req.source_dir.is_some() {
            return Err(ApiError::validation(
                "remote previews require Git or a pinned image and cannot attach a local database",
            ));
        }
        if let Some(image) = req.image_ref.as_deref() {
            crate::machines::rollout::parse_image(image).map_err(|_| {
                ApiError::validation("remote preview images must be pinned by digest")
            })?;
        }
        sqlx::query(
            "INSERT INTO app_run_placement(app_id, server_id) VALUES (?, ?)
             ON CONFLICT(app_id) DO NOTHING",
        )
        .bind(&preview_app_id)
        .bind(&machine)
        .execute(&mut *tx)
        .await?;
        let bound: String =
            sqlx::query_scalar("SELECT server_id FROM app_run_placement WHERE app_id=?")
                .bind(&preview_app_id)
                .fetch_one(&mut *tx)
                .await?;
        if bound != machine {
            return Err(ApiError::Conflict(
                "delete this preview before changing its machine".into(),
            ));
        }
        // Preview branches must never run the production migration hook.
        sqlx::query("UPDATE apps SET release_cmd=NULL WHERE id=?")
            .bind(&preview_app_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO app_build_placement(app_id,server_id)
             SELECT ?,server_id FROM app_build_placement WHERE app_id=?
             ON CONFLICT(app_id) DO NOTHING",
        )
        .bind(&preview_app_id)
        .bind(parent_app_id)
        .execute(&mut *tx)
        .await?;
    }

    // (id, name, engine) of the throwaway database, and whether it needs starting.
    let mut preview_db: Option<(String, String, DatabaseEngine)> = None;
    let mut start_db = false;
    if let Some((id, name, engine, status)) = database {
        if let Some(engine) = DatabaseEngine::parse(&engine) {
            start_db = status != "running";
            preview_db = Some((id, name, engine));
        }
    } else if let Some(engine) = new_engine {
        let id = new_id();
        let tail = &preview_app_id[preview_app_id.len().saturating_sub(12)..];
        let name = format!("preview-{}", tail.to_ascii_lowercase());
        let (username, db_name) = databases::identifiers(engine, &name);
        sqlx::query(
            "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                    db_name, username, password_enc, memory_mb, preview_app_id,
                                    status, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'creating', ?)",
        )
        .bind(&id)
        .bind(org_id)
        .bind(&project_id)
        .bind(&name)
        .bind(&name)
        .bind(engine.as_str())
        .bind(databases::engine_spec(engine).versions[0])
        .bind(databases::volume_name(&id))
        .bind(db_name)
        .bind(username)
        .bind(state.vault.encrypt(&databases::new_password())?)
        .bind(i64::from(added_db_mb))
        .bind(&preview_app_id)
        .bind(&now_ts)
        .execute(&mut *tx)
        .await?;
        start_db = true;
        preview_db = Some((id, name, engine));
    }
    if start_db && let Some((id, ..)) = &preview_db {
        sqlx::query("UPDATE databases SET status = 'creating', error = NULL WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if preview_db.is_some() && !isolated {
        sqlx::query("UPDATE apps SET extra_networks = ? WHERE id = ?")
            .bind(serde_json::json!([preview_network(&preview_app_id)]).to_string())
            .bind(&preview_app_id)
            .execute(&mut *tx)
            .await?;
    }

    let parent_envs: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT key, value_enc, is_secret FROM env_vars WHERE app_id = ?")
            .bind(Some(parent_app_id).filter(|_| !isolated))
            .fetch_all(&mut *tx)
            .await?;
    let mut envs: std::collections::BTreeMap<_, _> = parent_envs
        .into_iter()
        .map(|(key, value, is_secret)| (key, (value, is_secret)))
        .collect();
    if let Some(cfg) = prev_cfg.filter(|_| !isolated) {
        for (key, value) in &cfg.env {
            envs.insert(
                key.clone(),
                (
                    state.vault.encrypt(value)?,
                    i64::from(value.starts_with("vault:")),
                ),
            );
        }
    }
    if let Some((_, db_name, engine)) = &preview_db {
        // Inherited references to a real database of this kind are repointed at
        // the throwaway one, so the preview cannot write to production data.
        let reference = format!("${{databases.{db_name}.url}}");
        let same_engine: Vec<String> =
            sqlx::query_scalar("SELECT name FROM databases WHERE project_id = ? AND engine = ?")
                .bind(&project_id)
                .bind(engine.as_str())
                .fetch_all(&mut *tx)
                .await?;
        for (value_enc, _) in envs.values_mut() {
            let value = state.vault.decrypt(value_enc)?;
            let repointed = deploy::repoint_databases(&value, &same_engine, db_name);
            if repointed != value {
                *value_enc = state.vault.encrypt(&repointed)?;
            }
        }
        let key = match engine {
            DatabaseEngine::Redis => "REDIS_URL",
            _ => "DATABASE_URL",
        };
        envs.insert(key.into(), (state.vault.encrypt(&reference)?, 0));
    }
    for (key, (value_enc, is_secret)) in envs {
        sqlx::query(
            "INSERT INTO env_vars (id, org_id, app_id, key, value_enc, is_secret, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(app_id, key) DO UPDATE SET
                value_enc = excluded.value_enc,
                is_secret = excluded.is_secret,
                updated_at = excluded.updated_at",
        )
        .bind(new_id())
        .bind(org_id)
        .bind(&preview_app_id)
        .bind(key)
        .bind(value_enc)
        .bind(is_secret)
        .bind(&now_ts)
        .execute(&mut *tx)
        .await?;
    }

    if let Some((host, tls_mode, access)) = domain {
        let saved = sqlx::query(
            "INSERT INTO domains (id, org_id, app_id, host, tls_mode, access, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(host COLLATE NOCASE, ifnull(port, 0), path) DO UPDATE SET
                tls_mode = excluded.tls_mode, access = excluded.access
             WHERE domains.app_id = excluded.app_id",
        )
        .bind(new_id())
        .bind(org_id)
        .bind(&preview_app_id)
        .bind(host)
        .bind(tls_mode.as_str())
        .bind(access.as_str())
        .bind(&now_ts)
        .execute(&mut *tx)
        .await?;
        if saved.rows_affected() == 0 {
            return Err(ApiError::Conflict(
                "preview domain is already in use".into(),
            ));
        }
    }
    tx.commit().await?;

    let deploy = PreviewDeploy {
        org_id: org_id.into(),
        app_id: preview_app_id.clone(),
        preview_name: preview_name.clone(),
        user_id: user_id.map(str::to_owned),
        image_ref: req.image_ref.clone(),
        source_dir: req.source_dir.clone(),
    };
    let dep_id = if start_db && let Some((db_id, ..)) = preview_db {
        // The deploy waits for the database, which may need an image pull.
        let deploy = (!req.defer_deploy).then_some(deploy);
        tokio::spawn(start_database_then_deploy(state.clone(), db_id, deploy));
        None
    } else if req.defer_deploy {
        None
    } else {
        if preview_db.is_some() {
            state
                .runtime
                .ensure_network(&preview_network(&preview_app_id))
                .await?;
        }
        Some(enqueue_preview(state, &deploy).await?)
    };

    let previews = list_previews(state, org_id, parent_app_id).await?;
    let info = previews
        .into_iter()
        .find(|p| p.id == preview_app_id)
        .ok_or(ApiError::NotFound("preview"))?;

    if req.defer_deploy && info.status == AppStatus::Running {
        let _ = proxy::sync(state).await;
    }
    let (kind, title) = if created {
        ("preview.created", "Preview created")
    } else {
        ("preview.updated", "Preview updated")
    };
    state.events.publish(
        org_id,
        kind,
        title,
        Some(preview_name),
        Some(preview_app_id),
        dep_id.clone(),
        None,
    );
    Ok((info, dep_id))
}

/// Delete a preview app, stop/remove its container(s), and sync proxy.
pub async fn delete_preview(
    state: &AppState,
    org_id: &str,
    caller: &Caller,
    parent_app_id: &str,
    preview_name: &str,
) -> ApiResult<()> {
    let sanitized = sanitize_preview_name(preview_name);
    let app_id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM apps
          WHERE parent_app_id = ? AND org_id = ? AND (preview_name = ? OR preview_name = ?)",
    )
    .bind(parent_app_id)
    .bind(org_id)
    .bind(preview_name)
    .bind(&sanitized)
    .fetch_optional(&state.db)
    .await?;

    let Some(app_id) = app_id else {
        return Err(ApiError::NotFound("preview"));
    };
    require_owner(state, caller, &app_id).await?;
    delete_preview_by_id(state, &app_id)
        .await
        .map_err(ApiError::Internal)?;
    Ok(())
}

pub async fn delete_preview_by_id(state: &AppState, preview_app_id: &str) -> Result<()> {
    remove_preview(state, preview_app_id, None).await.map(drop)
}

/// Delete a preview, or with `expired_before` only if it is still expired.
/// Returns the organization and name of what was deleted.
async fn remove_preview(
    state: &AppState,
    preview_app_id: &str,
    expired_before: Option<&str>,
) -> Result<Option<(String, Option<String>)>> {
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    let image_volumes: Vec<String> =
        sqlx::query_scalar("SELECT name FROM app_image_volumes WHERE app_id = ?")
            .bind(preview_app_id)
            .fetch_all(&mut *tx)
            .await?;
    let active: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM deployments WHERE app_id = ? AND status IN ('queued', 'building', 'deploying')",
    )
    .bind(preview_app_id)
    .fetch_all(&mut *tx)
    .await?;
    let deleted: Option<(String, Option<String>)> = sqlx::query_as(
        "DELETE FROM apps WHERE id = ?1 AND parent_app_id IS NOT NULL
           AND (?2 IS NULL OR preview_expires_at < ?2)
         RETURNING org_id, preview_name",
    )
    .bind(preview_app_id)
    .bind(expired_before)
    .fetch_optional(&mut *tx)
    .await
    .context("deleting preview app row")?;
    tx.commit().await?;
    let Some((org_id, preview_name)) = deleted else {
        return Ok(None);
    };
    for deployment_id in active {
        state.deploys.signal_cancel(&deployment_id);
        state.deploys.touch_deployment(&deployment_id);
    }
    if let Ok(cids) = state
        .runtime
        .list_by_label(deploy::LABEL_APP, preview_app_id)
        .await
    {
        for cid in cids {
            let _ = state.runtime.stop(&cid, 5).await;
            let _ = state.runtime.remove(&cid).await;
        }
    }
    for volume in image_volumes {
        if let Err(e) = state.runtime.remove_volume(&volume).await {
            tracing::warn!(%volume, error = %format!("{e:#}"), "removing a preview volume");
        }
    }
    let static_dir = crate::static_site::app_static_base(&state.config.data_dir, preview_app_id);
    let _ = std::fs::remove_dir_all(static_dir);
    remove_database(state, preview_app_id).await;
    let _ = state
        .runtime
        .remove_network(&preview_network(preview_app_id))
        .await;
    state.events.publish(
        org_id.clone(),
        "preview.deleted",
        "Preview deleted",
        preview_name.clone(),
        Some(preview_app_id.into()),
        None,
        None,
    );
    let _ = proxy::sync(state).await;
    Ok(Some((org_id, preview_name)))
}

struct PreviewDeploy {
    org_id: String,
    app_id: String,
    preview_name: String,
    user_id: Option<String>,
    image_ref: Option<String>,
    source_dir: Option<String>,
}

async fn enqueue_preview(state: &AppState, d: &PreviewDeploy) -> ApiResult<String> {
    let id = deploy::enqueue(
        state,
        NewDeployment {
            org_id: &d.org_id,
            app_id: &d.app_id,
            trigger: "api",
            created_by: d.user_id.as_deref(),
            image_ref: d.image_ref.as_deref(),
            image_id: None,
            source_dir: d.source_dir.as_deref(),
            commit_sha: None,
            commit_msg: Some(&format!("preview {}", d.preview_name)),
        },
    )
    .await
    .map_err(|e| {
        if deploy::is_active_deploy_conflict(&e) {
            ApiError::Conflict("a deployment is already running for this preview".into())
        } else {
            ApiError::from(e)
        }
    })?;
    sqlx::query(
        "UPDATE apps SET status = 'deploying', updated_at = ? WHERE id = ?
         AND EXISTS (SELECT 1 FROM deployments WHERE id = ?
                     AND status IN ('queued', 'building', 'deploying'))",
    )
    .bind(now())
    .bind(&d.app_id)
    .bind(&id)
    .execute(&state.db)
    .await?;
    Ok(id)
}

async fn start_database_then_deploy(state: AppState, db_id: String, then: Option<PreviewDeploy>) {
    let owner: Option<(String, String)> =
        sqlx::query_as("SELECT preview_app_id, volume FROM databases WHERE id = ?")
            .bind(&db_id)
            .fetch_optional(&state.db)
            .await
            .unwrap_or_default();
    let Some((app_id, volume)) = owner else {
        return;
    };
    databases::provision(state.clone(), db_id.clone()).await;
    let status: Option<String> = match sqlx::query_scalar(
        "SELECT d.status FROM databases d JOIN apps a ON a.id = d.preview_app_id WHERE d.id = ?",
    )
    .bind(&db_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(status) => status,
        Err(e) => {
            tracing::warn!(database = %db_id, error = %e, "could not check the preview database");
            return;
        }
    };
    let Some(status) = status else {
        // The preview was destroyed while its database was starting.
        if let Err(e) = databases::destroy(&state, &db_id, &volume).await {
            tracing::warn!(database = %db_id, error = %format!("{e:#}"), "removing a preview database");
        }
        let _ = state
            .runtime
            .remove_network(&preview_network(&app_id))
            .await;
        return;
    };
    let Some(then) = then else { return };
    let result = if status == "running" {
        match state
            .runtime
            .ensure_network(&preview_network(&app_id))
            .await
        {
            Ok(()) => enqueue_preview(&state, &then).await.map(drop),
            Err(e) => Err(ApiError::Internal(e)),
        }
    } else {
        Err(ApiError::Unavailable("the database did not start".into()))
    };
    if let Err(e) = result {
        tracing::warn!(preview_app_id = %app_id, error = %e, "preview was not deployed");
        let _ = sqlx::query("UPDATE apps SET status = 'failed', updated_at = ? WHERE id = ?")
            .bind(now())
            .bind(&app_id)
            .execute(&state.db)
            .await;
    }
}

/// Destroy a deleted preview's database and network. The row stays until the
/// volume is gone, so the reaper can try again.
async fn remove_database(state: &AppState, preview_app_id: &str) {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, volume FROM databases WHERE preview_app_id = ?")
            .bind(preview_app_id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
    if rows.is_empty() {
        return;
    }
    for (id, volume) in rows {
        if let Err(e) = databases::destroy(state, &id, &volume).await {
            tracing::warn!(database = %id, error = %format!("{e:#}"), "removing a preview database");
            return;
        }
        crate::backups::remove_all(state, &id).await;
        if let Err(e) = sqlx::query("DELETE FROM databases WHERE id = ?")
            .bind(&id)
            .execute(&state.db)
            .await
        {
            tracing::warn!(database = %id, error = %e, "removing a preview database row");
        }
    }
    let _ = state
        .runtime
        .remove_network(&preview_network(preview_app_id))
        .await;
}

/// Destroy expired previews and databases whose preview is already gone.
pub async fn reap(state: &AppState) -> Result<()> {
    let current = now();
    let expired: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM apps
          WHERE parent_app_id IS NOT NULL
            AND preview_expires_at IS NOT NULL
            AND preview_expires_at < ?",
    )
    .bind(&current)
    .fetch_all(&state.db)
    .await?;
    for id in expired {
        match remove_preview(state, &id, Some(&current)).await {
            Ok(Some((org_id, name))) => {
                tracing::info!(preview_app_id = %id, "destroyed an expired preview");
                let event = AuditEvent {
                    org_id: Some(&org_id),
                    user_id: None,
                    actor: "hoplet",
                    action: "preview.expire",
                    target: Some(&id),
                    detail: name.as_deref(),
                    ip: None,
                };
                if let Err(e) = auth::audit(state, event).await {
                    tracing::warn!(preview_app_id = %id, error = %e, "could not audit preview expiry");
                }
            }
            Ok(None) => {}
            Err(e) => {
                tracing::warn!(preview_app_id = %id, error = %format!("{e:#}"), "failed to delete expired preview");
            }
        }
    }
    let orphans: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT preview_app_id FROM databases
          WHERE preview_app_id IS NOT NULL
            AND preview_app_id NOT IN (SELECT id FROM apps)",
    )
    .fetch_all(&state.db)
    .await?;
    for id in orphans {
        remove_database(state, &id).await;
    }
    Ok(())
}

/// Background reaper for expired previews.
pub async fn ttl_sweeper(state: AppState) {
    loop {
        if let Err(e) = reap(&state).await {
            tracing::warn!(error = %format!("{e:#}"), "preview cleanup failed");
        }
        tokio::time::sleep(REAP_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_support::test_state;

    #[tokio::test]
    async fn updating_preview_syncs_env_domains_and_live_proxy_routes() {
        let (_dir, state, proxy_routes) = test_state().await;
        sqlx::query(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, webhook_secret)
             VALUES ('app', 'org', 'project', 'Web', 'web', 'local', '')",
        )
        .execute(&state.db)
        .await
        .unwrap();
        let (initial, _) = create_or_update_preview(
            &state,
            "org",
            &Caller::default(),
            "app",
            &CreatePreviewRequest {
                pr_number: Some(7),
                git_branch: Some("feature/preview".into()),
                defer_deploy: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(initial.preview_name, "pr-7");
        assert!(initial.domains.is_empty());

        // Simulate an already running static preview before adding a configured domain.
        sqlx::query("UPDATE apps SET status = 'running', service_kind = 'static', static_root = '/tmp' WHERE id = ?")
            .bind(&initial.id).execute(&state.db).await.unwrap();
        proxy::store_dashboard_domain(&state.db, Some("hoplet.example.test"), TlsMode::Internal)
            .await
            .unwrap();
        access::store(&state.db, Access::Local).await.unwrap();
        let mut spec = hoplet_config::parse_toml(
            "version = 2\n[previews]\ndomain = \"example.test\"\n[previews.env]\nSHARED = \"preview\"",
        ).unwrap().spec;
        let request = CreatePreviewRequest {
            preview_name: initial.preview_name.clone(),
            defer_deploy: true,
            ..Default::default()
        };
        for (parent_value, override_value, tls, access) in [
            ("first", "preview", TlsMode::Internal, Access::Lan),
            (
                "changed",
                "vault:preview/shared",
                TlsMode::Off,
                Access::Tailscale,
            ),
        ] {
            let cfg = spec.previews.as_mut().unwrap();
            cfg.env.insert("SHARED".into(), override_value.into());
            if tls == TlsMode::Off {
                cfg.tls_mode = Some(tls);
                cfg.access = Some(access);
            }
            sqlx::query(
                "INSERT INTO spec_revisions (id, project_id, revision, hash, spec_json, origin, summary, created_at)
                 VALUES ('rev', 'project', 1, '', ?, 'api', '', '')
                 ON CONFLICT(id) DO UPDATE SET spec_json = excluded.spec_json",
            )
            .bind(serde_json::to_string(&spec).unwrap())
            .execute(&state.db).await.unwrap();
            sqlx::query(
                "INSERT INTO env_vars (id, org_id, app_id, key, value_enc, is_secret)
                 VALUES ('env', 'org', 'app', 'PARENT', ?, 0), ('shared', 'org', 'app', 'SHARED', ?, 0)
                 ON CONFLICT(app_id, key) DO UPDATE SET value_enc = excluded.value_enc",
            )
            .bind(state.vault.encrypt(parent_value).unwrap())
            .bind(state.vault.encrypt("parent").unwrap())
            .execute(&state.db).await.unwrap();

            let (info, dep) =
                create_or_update_preview(&state, "org", &Caller::default(), "app", &request)
                    .await
                    .unwrap();
            assert!(dep.is_none());
            assert_eq!(info.id, initial.id);
            assert_eq!(info.pr_number, Some(7));
            assert_eq!(info.status, AppStatus::Running);
            let scheme = if tls == TlsMode::Off { "http" } else { "https" };
            assert_eq!(
                info.url.unwrap(),
                format!("{scheme}://web--pr-7.example.test")
            );
            let routes = proxy_routes.0.lock().unwrap().clone();
            assert_eq!(routes.len(), 1);
            assert_eq!((routes[0].tls, routes[0].access), (tls, access));

            let env: Vec<(String, i64)> = sqlx::query_as(
                "SELECT value_enc, is_secret FROM env_vars WHERE app_id = ? ORDER BY key",
            )
            .bind(&info.id)
            .fetch_all(&state.db)
            .await
            .unwrap();
            assert_eq!(env.len(), 2);
            assert_eq!(state.vault.decrypt(&env[0].0).unwrap(), parent_value);
            assert_eq!(state.vault.decrypt(&env[1].0).unwrap(), override_value);
            assert_eq!(env[1].1, i64::from(override_value.starts_with("vault:")));
        }
    }

    #[tokio::test]
    async fn image_preview_requires_a_nonblank_image_reference() {
        let (_dir, state, _) = test_state().await;
        sqlx::query(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, image, webhook_secret)
             VALUES ('app', 'org', 'project', 'Image', 'image', 'image', 'nginx:latest', '')",
        )
        .execute(&state.db).await.unwrap();
        let mut req = CreatePreviewRequest {
            preview_name: "image".into(),
            ..Default::default()
        };
        for image in [None, Some("  ".into())] {
            req.image_ref = image;
            assert!(matches!(
                create_or_update_preview(&state, "org", &Caller::default(), "app", &req).await,
                Err(ApiError::Validation(ref msg))
                    if msg == "Image apps require an explicit image_ref to create a preview"
            ));
        }
        assert!(
            list_previews(&state, "org", "app")
                .await
                .unwrap()
                .is_empty()
        );

        req.image_ref = Some("nginx:preview".into());
        let (info, dep) = create_or_update_preview(&state, "org", &Caller::default(), "app", &req)
            .await
            .unwrap();
        assert_eq!(info.status, AppStatus::Deploying);
        let image: String = sqlx::query_scalar("SELECT image_ref FROM deployments WHERE id = ?")
            .bind(dep.unwrap())
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(image, "nginx:preview");
    }

    fn agent(id: &str, ram_limit: Option<u32>) -> Caller {
        Caller {
            user_id: None,
            connection: Some((id.into(), format!("{id} client"))),
            policy: ram_limit.map(|mb| {
                serde_json::from_value(serde_json::json!({
                    "preset": "preview_sandbox",
                    "preview_ram_limit_mb": mb,
                }))
                .unwrap()
            }),
        }
    }

    fn request(name: &str) -> CreatePreviewRequest {
        CreatePreviewRequest {
            preview_name: name.into(),
            defer_deploy: true,
            ..Default::default()
        }
    }

    /// A parent app with everything an agent preview must not inherit.
    async fn parent_with_secrets(state: &AppState) {
        sqlx::raw_sql(
            r#"INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, webhook_secret,
                                 build_env_json, runtime_opts_json)
                 VALUES ('app', 'org', 'project', 'Web', 'web', 'local', '',
                         '{"NPM_TOKEN":"vault:npm"}', '{"privileged":true}');
               INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                      db_name, username, password_enc, status)
                 VALUES ('prod', 'org', 'project', 'main', 'main', 'postgres', '17', 'vol',
                         'main', 'main', 'enc', 'running');"#,
        )
        .execute(&state.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO env_vars (id, org_id, app_id, key, value_enc, is_secret)
             VALUES ('e1', 'org', 'app', 'PRIMARY_URL', ?, 0), ('e2', 'org', 'app', 'KEY', ?, 1)",
        )
        .bind(state.vault.encrypt("${databases.main.url}").unwrap())
        .bind(state.vault.encrypt("live-secret").unwrap())
        .execute(&state.db)
        .await
        .unwrap();
    }

    async fn env_of(state: &AppState, app_id: &str) -> Vec<(String, String)> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT key, value_enc FROM env_vars WHERE app_id = ? ORDER BY key")
                .bind(app_id)
                .fetch_all(&state.db)
                .await
                .unwrap();
        rows.into_iter()
            .map(|(k, v)| (k, state.vault.decrypt(&v).unwrap()))
            .collect()
    }

    #[tokio::test]
    async fn agent_previews_inherit_nothing_and_people_get_a_repointed_database() {
        let (_dir, state, _) = test_state().await;
        parent_with_secrets(&state).await;
        let mut req = request("agent");
        req.database = Some(DatabaseEngine::Postgres);
        req.ttl_seconds = Some(3600);
        let (info, _) = create_or_update_preview(&state, "org", &agent("a", None), "app", &req)
            .await
            .unwrap();
        assert_eq!(info.ttl_seconds, Some(3600));
        assert_eq!(info.created_by_client.as_deref(), Some("a client"));
        assert_eq!(info.database_engine, Some(DatabaseEngine::Postgres));
        let env = env_of(&state, &info.id).await;
        assert_eq!(env.len(), 1, "{env:?}");
        assert_eq!(env[0].0, "DATABASE_URL");
        assert!(env[0].1.starts_with("${databases.preview-"));
        let inherited: (Option<String>, Option<String>) =
            sqlx::query_as("SELECT build_env_json, runtime_opts_json FROM apps WHERE id = ?")
                .bind(&info.id)
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(inherited, (None, None));
        // The throwaway database stays out of the project's hoplet.toml.
        let spec = crate::spec_service::load_head_spec_optional(&state, "project")
            .await
            .unwrap();
        assert!(spec.is_none());

        let mut req = request("human");
        req.database = Some(DatabaseEngine::Postgres);
        let (info, _) = create_or_update_preview(&state, "org", &Caller::default(), "app", &req)
            .await
            .unwrap();
        let env = env_of(&state, &info.id).await;
        assert_eq!(env.len(), 3, "{env:?}");
        assert!(
            env.iter().all(|(_, v)| v != "${databases.main.url}"),
            "{env:?}"
        );
    }

    #[tokio::test]
    async fn agents_cannot_touch_other_previews_or_use_unsafe_sources() {
        let (_dir, state, _) = test_state().await;
        parent_with_secrets(&state).await;
        let (mine, _) =
            create_or_update_preview(&state, "org", &agent("a", None), "app", &request("mine"))
                .await
                .unwrap();
        create_or_update_preview(&state, "org", &Caller::default(), "app", &request("human"))
            .await
            .unwrap();
        for (caller, name) in [(agent("b", None), "mine"), (agent("a", None), "human")] {
            assert!(matches!(
                create_or_update_preview(&state, "org", &caller, "app", &request(name)).await,
                Err(ApiError::Forbidden(_))
            ));
            assert!(matches!(
                delete_preview(&state, "org", &caller, "app", name).await,
                Err(ApiError::Forbidden(_))
            ));
        }
        assert!(
            require_owner(&state, &agent("b", None), &mine.id)
                .await
                .is_err()
        );
        require_owner(&state, &agent("a", None), &mine.id)
            .await
            .unwrap();

        let mut req = request("folder");
        req.source_dir = Some("/etc".into());
        assert!(
            create_or_update_preview(&state, "org", &agent("a", None), "app", &req)
                .await
                .is_err()
        );
        sqlx::query("UPDATE apps SET build_type = 'compose' WHERE id = 'app'")
            .execute(&state.db)
            .await
            .unwrap();
        assert!(matches!(
            create_or_update_preview(&state, "org", &agent("a", None), "app", &request("c")).await,
            Err(ApiError::Validation(_))
        ));
    }

    #[tokio::test]
    async fn ram_limit_covers_apps_and_databases_across_creates_and_updates() {
        let (_dir, state, _) = test_state().await;
        parent_with_secrets(&state).await;
        let caller = agent("a", Some(700));
        let mut req = request("one");
        req.database = Some(DatabaseEngine::Postgres);
        req.memory_mb = Some(384);
        create_or_update_preview(&state, "org", &caller, "app", &req)
            .await
            .unwrap();
        // 640 MB held: a second preview needs at least 64 MB and 60 are left.
        let mut two = request("two");
        assert!(matches!(
            create_or_update_preview(&state, "org", &caller, "app", &two).await,
            Err(ApiError::Forbidden(_))
        ));
        req.database = None;
        req.memory_mb = Some(500);
        sqlx::query("UPDATE databases SET status = 'running' WHERE preview_app_id IS NOT NULL")
            .execute(&state.db)
            .await
            .unwrap();
        assert!(matches!(
            create_or_update_preview(&state, "org", &caller, "app", &req).await,
            Err(ApiError::Forbidden(_))
        ));
        req.memory_mb = Some(128);
        create_or_update_preview(&state, "org", &caller, "app", &req)
            .await
            .unwrap();
        // Unasked sizes shrink into what is left.
        two.sleep_after_idle_secs = Some(60);
        let (info, _) = create_or_update_preview(&state, "org", &caller, "app", &two)
            .await
            .unwrap();
        assert_eq!(info.memory_mb, Some(316));
    }

    #[tokio::test]
    async fn expired_previews_are_reaped_audited_and_extension_never_shortens() {
        let (_dir, state, _) = test_state().await;
        parent_with_secrets(&state).await;
        let (info, _) =
            create_or_update_preview(&state, "org", &Caller::default(), "app", &request("x"))
                .await
                .unwrap();
        let long = extend_preview(&state, "org", &info.id, 7200).await.unwrap();
        assert_eq!(long.expires_at, info.expires_at);
        assert!(extend_preview(&state, "org", &info.id, 1).await.is_err());
        assert!(
            extend_preview(&state, "other", &info.id, 7200)
                .await
                .is_err()
        );

        sqlx::query("UPDATE apps SET preview_expires_at = '2000-01-01T00:00:00Z' WHERE id = ?")
            .bind(&info.id)
            .execute(&state.db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                    db_name, username, password_enc, preview_app_id)
             VALUES ('tmp', 'org', 'project', 'tmp', 'tmp', 'redis', '7.4', 'v', '0', 'default',
                     'enc', ?)",
        )
        .bind(&info.id)
        .execute(&state.db)
        .await
        .unwrap();
        reap(&state).await.unwrap();
        assert!(get_preview(&state, "org", &info.id).await.is_err());
        let audited: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_log WHERE action = 'preview.expire' AND target = ?",
        )
        .bind(&info.id)
        .fetch_one(&state.db)
        .await
        .unwrap();
        assert_eq!(audited, 1);
        // The engine is unreachable here, so the row is kept for the next pass.
        let kept: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM databases WHERE id = 'tmp'")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(kept, 1);
    }
}
