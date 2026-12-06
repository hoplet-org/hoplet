//! Ephemeral preview deployments (`<service>--<preview>.<previews.domain>`),
//! on-demand TLS gate lookup, and background TTL sweeper.

use std::time::Duration;

use anyhow::{Context, Result};
use rig_api::{AppStatus, CreatePreviewRequest, PreviewInfo};
use sqlx::Row;

use crate::{
    crypto::random_token,
    deploy::{self, NewDeployment},
    error::{ApiError, ApiResult},
    proxy,
    routes::auth::slugify,
    state::{AppState, new_id, now, ts},
};

const DEFAULT_PREVIEW_SLEEP_SECS: i64 = 10 * 60; // 10 minutes
const DEFAULT_PREVIEW_TTL_SECS: i64 = 7 * 86_400; // 7 days
const DEFAULT_PREVIEW_MEMORY_MB: i64 = 384;

/// Normalize a branch or preview label into a safe single-label DNS token (`feat-login`).
pub fn sanitize_preview_name(raw: &str) -> String {
    let s = slugify(raw);
    let trimmed: String = s.chars().take(40).collect();
    trimmed.trim_matches('-').to_string()
}

/// Build the single-level wildcard hostname: `<service>--<preview>.<previews_domain>`.
pub fn preview_hostname(service_slug: &str, preview_name: &str, preview_domain: &str) -> String {
    let svc = sanitize_preview_name(service_slug);
    let prev = sanitize_preview_name(preview_name);
    format!(
        "{svc}--{prev}.{}",
        preview_domain.trim().trim_start_matches("*.").to_ascii_lowercase()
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

/// List all previews belonging to `parent_app_id`.
pub async fn list_previews(
    state: &AppState,
    org_id: &str,
    parent_app_id: &str,
) -> ApiResult<Vec<PreviewInfo>> {
    let parent_name: String = sqlx::query_scalar(
        "SELECT name FROM apps WHERE id = ? AND org_id = ?",
    )
    .bind(parent_app_id)
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("app"))?;

    let rows = sqlx::query(
        "SELECT a.id, a.parent_app_id, a.project_id, a.preview_name, a.status,
                a.sleeping, a.last_request_at, a.memory_mb, a.sleep_after_secs,
                a.preview_expires_at, a.created_at, a.updated_at,
                (SELECT group_concat(h.host, char(10)) FROM
                   (SELECT host FROM domains WHERE app_id = a.id ORDER BY host) h) AS domains
           FROM apps a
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
        let url = domains.first().map(|h| format!("https://{h}"));
        let status = AppStatus::parse(r.get("status")).unwrap_or(AppStatus::Idle);
        out.push(PreviewInfo {
            id: r.get("id"),
            parent_app_id: parent_app_id.to_string(),
            parent_app_name: parent_name.clone(),
            project_id: r.get("project_id"),
            preview_name: r.get::<Option<String>, _>("preview_name").unwrap_or_default(),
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
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        });
    }
    Ok(out)
}

/// Create or update an ephemeral preview app inheriting from `parent_app_id` and queue its deploy
/// (unless `req.defer_deploy` is set, e.g. when a local build or source upload follows immediately).
pub async fn create_or_update_preview(
    state: &AppState,
    org_id: &str,
    user_id: Option<&str>,
    parent_app_id: &str,
    req: &CreatePreviewRequest,
) -> ApiResult<(PreviewInfo, Option<String>)> {
    let preview_name = sanitize_preview_name(&req.preview_name);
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
    if !req.defer_deploy
        && parent_source_kind == "local"
        && req.image_ref.is_none()
        && req.source_dir.is_none()
    {
        return Err(ApiError::validation(
            "local apps require a local build or source upload to deploy a preview",
        ));
    }

    let project_id: String = parent.get("project_id");
    let parent_name: String = parent.get("name");
    let parent_slug: String = parent.get("slug");

    // Read `[previews]` settings from the project's head spec revision if configured.
    let head_spec = crate::spec_service::load_head_spec_optional(state, &project_id).await?;
    let prev_cfg = head_spec.as_ref().and_then(|s| s.previews.as_ref());

    let preview_domain = prev_cfg
        .map(|p| p.domain.clone())
        .filter(|d| !d.trim().is_empty());

    let sleep_secs = prev_cfg
        .and_then(|p| p.sleep_after_secs)
        .map(|s| s as i64)
        .unwrap_or(DEFAULT_PREVIEW_SLEEP_SECS);
    let ttl_secs = prev_cfg
        .and_then(|p| p.ttl_secs)
        .map(|s| s as i64)
        .unwrap_or(DEFAULT_PREVIEW_TTL_SECS);
    let mem_mb = prev_cfg
        .and_then(|p| p.memory.as_ref())
        .and_then(|m| m.max_bytes)
        .map(|b| rig_config::units::bytes_to_mb(b) as i64)
        .unwrap_or(DEFAULT_PREVIEW_MEMORY_MB);

    let expires_at = ts(chrono::Utc::now() + chrono::Duration::seconds(ttl_secs));
    let git_branch = req
        .git_branch
        .clone()
        .or_else(|| parent.get::<Option<String>, _>("git_branch"));
    let now_ts = now();

    // Check if preview already exists for `(parent_app_id, preview_name)`.
    let existing_id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM apps WHERE parent_app_id = ? AND preview_name = ? AND org_id = ?",
    )
    .bind(parent_app_id)
    .bind(&preview_name)
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?;

    let preview_app_id = if let Some(id) = existing_id {
        sqlx::query(
            "UPDATE apps SET git_branch = ?, memory_mb = ?, sleep_after_secs = ?,
                             preview_expires_at = ?, sleeping = 0, updated_at = ?
              WHERE id = ?",
        )
        .bind(&git_branch)
        .bind(mem_mb)
        .bind(sleep_secs)
        .bind(&expires_at)
        .bind(&now_ts)
        .bind(&id)
        .execute(&state.db)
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
                health_grace_secs, parent_app_id, preview_name, preview_expires_at,
                created_at, updated_at
             ) VALUES (
                ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
                ?, ?, ?, ?, ?, ?, ?, ?,
                'idle', ?, ?, ?, ?, ?,
                ?, ?, ?, ?,
                ?, ?, ?, ?,
                ?, ?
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
        .bind(parent.get::<Option<String>, _>("build_env_json"))
        .bind(parent.get::<Option<String>, _>("runtime_opts_json"))
        .bind(parent.get::<Option<i64>, _>("health_grace_secs"))
        .bind(parent_app_id)
        .bind(&preview_name)
        .bind(&expires_at)
        .bind(&now_ts)
        .bind(&now_ts)
        .execute(&state.db)
        .await?;

        // Copy parent env vars and apply `[previews.env]` overlay!
        let parent_envs: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT key, value_enc, is_secret FROM env_vars WHERE app_id = ?",
        )
        .bind(parent_app_id)
        .fetch_all(&state.db)
        .await?;
        for (k, val_enc, is_sec) in parent_envs {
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
            .bind(&id)
            .bind(&k)
            .bind(&val_enc)
            .bind(is_sec)
            .bind(&now_ts)
            .execute(&state.db)
            .await?;
        }
        if let Some(cfg) = prev_cfg {
            for (k, v) in &cfg.env {
                let enc = state.vault.encrypt(v).map_err(ApiError::Internal)?;
                let is_sec = i64::from(v.starts_with("vault:"));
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
                .bind(&id)
                .bind(k)
                .bind(&enc)
                .bind(is_sec)
                .bind(&now_ts)
                .execute(&state.db)
                .await?;
            }
        }

        // Attach preview domain if `[previews].domain` is configured.
        if let Some(dom_base) = &preview_domain {
            let host = preview_hostname(&parent_slug, &preview_name, dom_base);
            let _ = sqlx::query(
                "INSERT OR IGNORE INTO domains (id, org_id, app_id, host, tls_mode, access, created_at)
                 VALUES (?, ?, ?, ?, 'auto', 'public', ?)",
            )
            .bind(new_id())
            .bind(org_id)
            .bind(&id)
            .bind(&host)
            .bind(&now_ts)
            .execute(&state.db)
            .await;
        }
        id
    };

    let dep_id = if req.defer_deploy {
        None
    } else {
        Some(
            deploy::enqueue(
                state,
                NewDeployment {
                    org_id,
                    app_id: &preview_app_id,
                    trigger: "api",
                    created_by: user_id,
                    image_ref: req.image_ref.as_deref(),
                    image_id: None,
                    source_dir: req.source_dir.as_deref(),
                    commit_msg: Some(&format!("preview {preview_name}")),
                },
            )
            .await
            .map_err(|e| {
                if deploy::is_active_deploy_conflict(&e) {
                    ApiError::Conflict("a deployment is already running for this preview".into())
                } else {
                    ApiError::from(e)
                }
            })?,
        )
    };

    let previews = list_previews(state, org_id, parent_app_id).await?;
    let info = previews
        .into_iter()
        .find(|p| p.id == preview_app_id)
        .ok_or(ApiError::NotFound("preview"))?;

    Ok((info, dep_id))
}

/// Delete a preview app, stop/remove its container(s), and sync proxy.
pub async fn delete_preview(
    state: &AppState,
    org_id: &str,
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
    delete_preview_by_id(state, &app_id)
        .await
        .map_err(ApiError::Internal)?;
    Ok(())
}

pub async fn delete_preview_by_id(state: &AppState, preview_app_id: &str) -> Result<()> {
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
    let static_dir = crate::static_site::app_static_base(&state.config.data_dir, preview_app_id);
    let _ = std::fs::remove_dir_all(static_dir);
    sqlx::query("DELETE FROM apps WHERE id = ?")
        .bind(preview_app_id)
        .execute(&state.db)
        .await
        .context("deleting preview app row")?;
    let _ = proxy::sync(state).await;
    Ok(())
}

/// Background sweeper deleting expired preview deployments every 5 minutes.
pub async fn ttl_sweeper(state: AppState) {
    loop {
        tokio::time::sleep(Duration::from_secs(5 * 60)).await;
        let current = now();
        let expired: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM apps
              WHERE parent_app_id IS NOT NULL
                AND preview_expires_at IS NOT NULL
                AND preview_expires_at < ?",
        )
        .bind(&current)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

        for id in expired {
            tracing::info!(preview_app_id = %id, "deleting expired preview deployment");
            if let Err(e) = delete_preview_by_id(&state, &id).await {
                tracing::warn!(preview_app_id = %id, error = %format!("{e:#}"), "failed to delete expired preview");
            }
        }
    }
}
