//! Ephemeral preview deployments (`<service>--<preview>.<previews.domain>`),
//! on-demand TLS gate lookup, and background TTL sweeper.

use std::time::Duration;

use anyhow::{Context, Result};
use hoplet_api::spec::sanitize_preview_name;
use hoplet_api::{Access, AppStatus, CreatePreviewRequest, PreviewInfo, PreviewsSpec, TlsMode};
use sqlx::Row;

use crate::{
    access,
    crypto::random_token,
    deploy::{self, NewDeployment},
    error::{ApiError, ApiResult},
    proxy,
    state::{AppState, new_id, now, ts},
};

const DEFAULT_PREVIEW_SLEEP_SECS: i64 = 10 * 60; // 10 minutes
const DEFAULT_PREVIEW_TTL_SECS: i64 = 7 * 86_400; // 7 days
const DEFAULT_PREVIEW_MEMORY_MB: i64 = 384;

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
                (SELECT group_concat(h.host, char(10)) FROM
                   (SELECT host FROM domains WHERE app_id = a.id ORDER BY host, id) h) AS domains,
                (SELECT tls_mode FROM domains WHERE app_id = a.id ORDER BY host, id LIMIT 1)
                    AS first_tls_mode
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
    user_id: Option<&str>,
    parent_app_id: &str,
    req: &CreatePreviewRequest,
) -> ApiResult<(PreviewInfo, Option<String>)> {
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
        .map(|b| hoplet_config::units::bytes_to_mb(b) as i64)
        .unwrap_or(DEFAULT_PREVIEW_MEMORY_MB);

    let expires_at = ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(ttl_secs));
    let git_branch = req
        .git_branch
        .clone()
        .or_else(|| parent.get::<Option<String>, _>("git_branch"));
    let now_ts = now();
    let pr_number = req.pr_number.map(|n| n as i64);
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
                             preview_expires_at = ?, sleeping = 0, updated_at = ?,
                             preview_pr_number = COALESCE(?, preview_pr_number)
              WHERE id = ?",
        )
        .bind(&git_branch)
        .bind(mem_mb)
        .bind(sleep_secs)
        .bind(&expires_at)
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
                created_at, updated_at
             ) VALUES (
                ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
                ?, ?, ?, ?, ?, ?, ?, ?,
                'idle', ?, ?, ?, ?, ?,
                ?, ?, ?, ?,
                ?, ?, ?, ?, ?,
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
        .bind(pr_number)
        .bind(&now_ts)
        .bind(&now_ts)
        .execute(&mut *tx)
        .await?;

        id
    };

    let parent_envs: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT key, value_enc, is_secret FROM env_vars WHERE app_id = ?")
            .bind(parent_app_id)
            .fetch_all(&mut *tx)
            .await?;
    let mut envs: std::collections::BTreeMap<_, _> = parent_envs
        .into_iter()
        .map(|(key, value, is_secret)| (key, (value, is_secret)))
        .collect();
    if let Some(cfg) = prev_cfg {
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

    let dep_id = if req.defer_deploy {
        None
    } else {
        let id = deploy::enqueue(
            state,
            NewDeployment {
                org_id,
                app_id: &preview_app_id,
                trigger: "api",
                created_by: user_id,
                image_ref: req.image_ref.as_deref(),
                image_id: None,
                source_dir: req.source_dir.as_deref(),
                commit_sha: None,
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
        })?;
        sqlx::query(
            "UPDATE apps SET status = 'deploying', updated_at = ? WHERE id = ?
             AND EXISTS (SELECT 1 FROM deployments WHERE id = ?
                         AND status IN ('queued', 'building', 'deploying'))",
        )
        .bind(now())
        .bind(&preview_app_id)
        .bind(&id)
        .execute(&state.db)
        .await?;
        Some(id)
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
        "DELETE FROM apps WHERE id = ? AND parent_app_id IS NOT NULL RETURNING org_id, preview_name",
    )
    .bind(preview_app_id)
    .fetch_optional(&mut *tx)
    .await
    .context("deleting preview app row")?;
    tx.commit().await?;
    let Some((org_id, preview_name)) = deleted else {
        return Ok(());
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
    state.events.publish(
        org_id,
        "preview.deleted",
        "Preview deleted",
        preview_name,
        Some(preview_app_id.into()),
        None,
        None,
    );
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
            None,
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

            let (info, dep) = create_or_update_preview(&state, "org", None, "app", &request)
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
                create_or_update_preview(&state, "org", None, "app", &req).await,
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
        let (info, dep) = create_or_update_preview(&state, "org", None, "app", &req)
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
}
