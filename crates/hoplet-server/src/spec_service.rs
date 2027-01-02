//! Single write path (`SpecService`), spec revision log, three-way merge,
//! transactional plan/apply, MCP approval policy, and runtime drift detection.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use hoplet_api::{
    ApprovalDecisionKind, BudgetSeverity, ConflictOrigin, DatabaseEngine, DatabaseSpec,
    DriftReport, HealthSpec, MemorySpec, PlanValidationIssue, ProjectSpec, RuntimeDriftItem,
    RuntimeOptionsSpec, ServiceKind, ServiceSourceSpec, ServiceSpec, SpecApplyRequest,
    SpecApplyResult, SpecChange, SpecHead, SpecMergeRequest, SpecMergeResponse, SpecPlan,
    SpecPlanRequest, SpecRevisionDetail, SpecRevisionSummary, StaticSiteSpec,
};
use hoplet_config::{
    Merge3Result, apply_patch_ops,
    canonical::extract_vault_refs,
    diff, merge3, normalize, parse_toml, patch_toml, render_diff, render_v2, resolve_conflicts,
    service_hashes, spec_hash,
    units::{bytes_to_mb, mb_to_bytes},
    validate,
};
use sqlx::Row;

use crate::{
    auth::Auth,
    budget,
    crypto::random_token,
    deploy::{self, NewDeployment},
    error::{ApiError, ApiResult},
    proxy,
    routes::auth::slugify,
    runtime::ContainerState,
    state::{AppState, new_id, now, ts},
};

pub(crate) const PLAN_TTL_SECS: i64 = 15 * 60;

/// Get the server-wide `mcp_apply` policy (`allow` | `approval` | `deny`).
pub async fn get_mcp_policy(state: &AppState) -> String {
    sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = 'mcp_apply_policy'")
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .filter(|s| matches!(s.as_str(), "allow" | "approval" | "deny"))
        .unwrap_or_else(|| "approval".into())
}

pub async fn set_mcp_policy(state: &AppState, policy: &str) -> ApiResult<String> {
    if !matches!(policy, "allow" | "approval" | "deny") {
        return Err(ApiError::validation(
            "mcp_apply must be `allow`, `approval`, or `deny`",
        ));
    }
    sqlx::query("INSERT OR REPLACE INTO settings (key, value) VALUES ('mcp_apply_policy', ?)")
        .bind(policy)
        .execute(&state.db)
        .await?;
    Ok(policy.to_string())
}

/// Bootstrap revision 1 (`origin = migration`) for every existing project that does not yet have
/// a spec revision, and migrate legacy `is_secret` env vars into `project_secrets` (`prod/<KEY>`).
pub async fn bootstrap_revisions(state: &AppState) -> Result<()> {
    let projects: Vec<(String, String)> =
        sqlx::query_as("SELECT id, org_id FROM projects WHERE spec_revision IS NULL")
            .fetch_all(&state.db)
            .await?;

    for (project_id, org_id) in projects {
        // Migrate existing `is_secret = 1` env vars into project_secrets (`prod/<key>`).
        let secret_rows = sqlx::query(
            "SELECT e.app_id, e.key, e.value_enc
               FROM env_vars e
               JOIN apps a ON a.id = e.app_id
              WHERE a.project_id = ? AND a.parent_app_id IS NULL AND e.is_secret = 1",
        )
        .bind(&project_id)
        .fetch_all(&state.db)
        .await?;

        for r in secret_rows {
            let key: String = r.get("key");
            let val_enc: String = r.get("value_enc");
            if let Ok(plain) = state.vault.decrypt(&val_enc)
                && !hoplet_config::is_pure_reference_value(&plain)
            {
                let path = format!("prod/{}", key.to_ascii_lowercase());
                let _ = sqlx::query(
                    "INSERT OR IGNORE INTO project_secrets (project_id, path, value_enc, version, created_by, updated_at)
                     VALUES (?, ?, ?, 1, NULL, ?)",
                )
                .bind(&project_id)
                .bind(&path)
                .bind(&val_enc)
                .bind(now())
                .execute(&state.db)
                .await;
            }
        }

        let spec = synthesize_spec_from_db(state, &project_id).await?;
        let norm = normalize(&spec);
        let hash = spec_hash(&norm);
        let spec_json = serde_json::to_string(&norm)?;
        let source_text = render_v2(&norm);

        let mut tx = state.db.begin().await?;
        sqlx::query(
            "INSERT OR IGNORE INTO spec_revisions
             (id, project_id, revision, hash, spec_json, source_text, origin, author_id, summary, created_at)
             VALUES (?, ?, 1, ?, ?, ?, 'migration', NULL, 'initial revision from existing topology', ?)",
        )
        .bind(new_id())
        .bind(&project_id)
        .bind(&hash)
        .bind(&spec_json)
        .bind(&source_text)
        .bind(now())
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE projects SET spec_revision = 1 WHERE id = ? AND org_id = ? AND spec_revision IS NULL")
            .bind(&project_id)
            .bind(&org_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }

    Ok(())
}

/// Synthesize a [`ProjectSpec`] directly from the current DB rows for `project_id`.
pub async fn synthesize_spec_from_db(state: &AppState, project_id: &str) -> Result<ProjectSpec> {
    let proj_name: String = sqlx::query_scalar("SELECT name FROM projects WHERE id = ?")
        .bind(project_id)
        .fetch_one(&state.db)
        .await
        .context("loading project name")?;

    let mut spec = ProjectSpec {
        version: 2,
        project: hoplet_api::ProjectMetaSpec {
            name: proj_name,
            server: None,
            node: None,
        },
        ..Default::default()
    };

    // Preserve previews/defaults/sync (and database backup metadata) from previous head if one exists.
    let prev_head = load_head_spec_optional(state, project_id).await?;
    if let Some(prev) = &prev_head {
        spec.project.server = prev.project.server.clone();
        spec.project.node = prev.project.node.clone();
        spec.defaults = prev.defaults.clone();
        spec.sync = prev.sync.clone();
        spec.previews = prev.previews.clone();
    }

    let vault_secret_rows: Vec<(String, String)> =
        sqlx::query_as("SELECT path, value_enc FROM project_secrets WHERE project_id = ?")
            .bind(project_id)
            .fetch_all(&state.db)
            .await?;
    let mut vault_plain_by_path: BTreeMap<String, String> = BTreeMap::new();
    for (vpath, venc) in vault_secret_rows {
        if let Ok(vplain) = state.vault.decrypt(&venc) {
            vault_plain_by_path.insert(vpath, vplain);
        }
    }

    let app_rows = sqlx::query(
        "SELECT id, name, source_kind, build_type, image, git_url, git_branch, dockerfile_path,
                compose_path, compose_service,
                port, memory_mb, memory_high_mb, cpu_millis, health_path, health_grace_secs,
                framework, service_kind, build_cmd, start_cmd, release_cmd, from_service,
                sleep_after_secs, static_config_json, build_env_json, runtime_opts_json,
                (SELECT s.name FROM app_build_placement b JOIN servers s ON s.id = b.server_id
                 WHERE b.app_id = apps.id) AS build_machine,
                (SELECT s.name FROM app_run_placement p JOIN servers s ON s.id = p.server_id
                 WHERE p.app_id = apps.id) AS run_machine
           FROM apps
          WHERE project_id = ? AND parent_app_id IS NULL
          ORDER BY name COLLATE NOCASE",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;

    for r in app_rows {
        let app_id: String = r.get("id");
        let name: String = r.get("name");
        let source_kind: String = r.get("source_kind");
        let source = match source_kind.as_str() {
            "image" => r
                .get::<Option<String>, _>("image")
                .map(|image| ServiceSourceSpec::Image { image }),
            "git" => r
                .get::<Option<String>, _>("git_url")
                .map(|url| ServiceSourceSpec::Git {
                    url,
                    branch: r.get("git_branch"),
                }),
            _ => Some(ServiceSourceSpec::Local { path: ".".into() }),
        };

        let domains: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT host FROM domains WHERE app_id = ? AND port IS NULL AND path = '/' ORDER BY host",
        )
        .bind(&app_id)
        .fetch_all(&state.db)
        .await?;

        let volumes: Vec<String> = sqlx::query_scalar(
            "SELECT CASE WHEN read_only = 1 THEN name || ':' || mount_path || ':ro'
                         WHEN kind = 'bind' THEN name || ':' || mount_path ELSE mount_path END
               FROM app_volumes WHERE app_id = ? ORDER BY mount_path",
        )
        .bind(&app_id)
        .fetch_all(&state.db)
        .await?;

        let env_rows: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT key, value_enc, is_secret FROM env_vars WHERE app_id = ? ORDER BY key",
        )
        .bind(&app_id)
        .fetch_all(&state.db)
        .await?;
        let mut env = BTreeMap::new();
        for (k, enc, is_sec) in env_rows {
            if let Ok(plain) = state.vault.decrypt(&enc) {
                if is_sec != 0 {
                    if hoplet_config::is_pure_reference_value(&plain) {
                        env.insert(k, plain.trim().to_string());
                    } else {
                        // Only emit `vault:prod/<key>` when a matching vault secret actually exists
                        // (e.g. migrated during bootstrap). Never emit raw secret values or unbacked
                        // `vault:prod/*` references into spec revisions / `hoplet.toml`.
                        let legacy_path = format!("prod/{}", k.to_ascii_lowercase());
                        if vault_plain_by_path
                            .get(&legacy_path)
                            .is_some_and(|vp| vp == &plain)
                        {
                            env.insert(k, format!("vault:{legacy_path}"));
                        }
                    }
                } else {
                    env.insert(k, plain);
                }
            }
        }

        let max_mb = r
            .get::<Option<i64>, _>("memory_mb")
            .and_then(|v| u32::try_from(v).ok());
        let high_mb = r
            .get::<Option<i64>, _>("memory_high_mb")
            .and_then(|v| u32::try_from(v).ok());
        let memory = (max_mb.is_some() || high_mb.is_some()).then(|| MemorySpec {
            high_bytes: high_mb.map(mb_to_bytes),
            max_bytes: max_mb.map(mb_to_bytes),
        });

        let health_path: Option<String> = r.get("health_path");
        let health_grace = r
            .get::<Option<i64>, _>("health_grace_secs")
            .and_then(|v| u32::try_from(v).ok());
        let health = (health_path.is_some() || health_grace.is_some()).then(|| HealthSpec {
            path: health_path,
            grace_secs: health_grace,
        });

        let df: String = r.get("dockerfile_path");
        let bt = hoplet_api::BuildType::parse(r.get::<String, _>("build_type").as_str())
            .unwrap_or_default();
        let compose_path_raw: String = r.get("compose_path");
        let compose_service: Option<String> = r.get("compose_service");
        let static_site: Option<StaticSiteSpec> = r
            .get::<Option<String>, _>("static_config_json")
            .and_then(|j| serde_json::from_str(&j).ok());
        let build_env: BTreeMap<String, String> = r
            .get::<Option<String>, _>("build_env_json")
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
        let runtime: Option<RuntimeOptionsSpec> = r
            .get::<Option<String>, _>("runtime_opts_json")
            .and_then(|j| serde_json::from_str(&j).ok());

        let svc_kind = ServiceKind::parse(r.get::<String, _>("service_kind").as_str())
            .unwrap_or(ServiceKind::Server);
        let port = u16::try_from(r.get::<i64, _>("port")).ok();

        spec.services.insert(
            name,
            ServiceSpec {
                source,
                from: r.get("from_service"),
                framework: r.get("framework"),
                kind: Some(svc_kind),
                build_type: (bt != hoplet_api::BuildType::Auto).then_some(bt),
                build: r.get("build_cmd"),
                start: r.get("start_cmd"),
                release: r.get("release_cmd"),
                dockerfile: (df != deploy::DEFAULT_DOCKERFILE && !df.is_empty()).then_some(df),
                compose_path: (bt == hoplet_api::BuildType::Compose
                    || (compose_path_raw != crate::compose::DEFAULT_COMPOSE_FILE
                        && !compose_path_raw.is_empty()))
                .then_some(compose_path_raw),
                compose_service,
                build_where: None,
                port: if svc_kind == ServiceKind::Static {
                    None
                } else {
                    port
                },
                domains,
                health,
                memory,
                cpu: r
                    .get::<Option<i64>, _>("cpu_millis")
                    .map(|m| m as f64 / 1000.0),
                volumes,
                sleep_after_secs: r
                    .get::<Option<i64>, _>("sleep_after_secs")
                    .and_then(|v| u64::try_from(v).ok()),
                static_site,
                env,
                build_env,
                runtime,
                placement: {
                    let target = hoplet_api::PlacementSpec {
                        build: r.get("build_machine"),
                        run: r.get("run_machine"),
                    };
                    (!target.is_empty()).then_some(target)
                },
            },
        );
    }

    let db_rows = sqlx::query(
        "SELECT name, engine, version, memory_mb FROM databases WHERE project_id = ? AND preview_app_id IS NULL ORDER BY name COLLATE NOCASE",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;
    for r in db_rows {
        let name: String = r.get("name");
        let eng_str: String = r.get("engine");
        if let Some(engine) = DatabaseEngine::parse(&eng_str) {
            let mem_mb = r
                .try_get::<Option<i64>, _>("memory_mb")
                .ok()
                .flatten()
                .and_then(|v| u32::try_from(v).ok());
            let prev_db = prev_head.as_ref().and_then(|p| p.databases.get(&name));
            spec.databases.insert(
                name,
                DatabaseSpec {
                    engine,
                    version: Some(r.get("version")),
                    memory: mem_mb.map(|mb| MemorySpec {
                        high_bytes: None,
                        max_bytes: Some(mb_to_bytes(mb)),
                    }),
                    backups: prev_db.and_then(|d| d.backups.clone()),
                },
            );
        }
    }

    Ok(normalize(&spec))
}

/// Record a new spec revision whenever an existing REST endpoint (Desktop slider, web form,
/// `PATCH /apps/{id}`, `POST /domains`, `PUT /env`, `adopt`) mutates project topology.
pub async fn record_mutation(
    state: &AppState,
    project_id: &str,
    origin: &str,
    author_id: Option<&str>,
    fallback_summary: &str,
) -> Result<i64> {
    let prev = load_head_raw(state, project_id).await?;
    let next_spec = synthesize_spec_from_db(state, project_id).await?;
    let next_hash = spec_hash(&next_spec);

    if let Some((prev_rev, prev_hash, prev_spec, prev_text)) = prev {
        if prev_hash == next_hash {
            return Ok(prev_rev);
        }
        let changes = diff(&prev_spec, &next_spec);
        let summary = if changes.is_empty() {
            fallback_summary.to_string()
        } else {
            hoplet_config::diff::summarize_changes(&changes)
        };
        let patched_text = prev_text
            .as_deref()
            .and_then(|src| patch_toml(src, &changes, Some(origin)).ok())
            .unwrap_or_else(|| render_v2(&next_spec));
        let next_rev = prev_rev + 1;
        let spec_json = serde_json::to_string(&next_spec)?;
        let mut tx = state.db.begin().await?;
        sqlx::query(
            "INSERT INTO spec_revisions
             (id, project_id, revision, hash, spec_json, source_text, origin, author_id, summary, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(new_id())
        .bind(project_id)
        .bind(next_rev)
        .bind(&next_hash)
        .bind(&spec_json)
        .bind(&patched_text)
        .bind(origin)
        .bind(author_id)
        .bind(&summary)
        .bind(now())
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE projects SET spec_revision = ? WHERE id = ?")
            .bind(next_rev)
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        if origin != "migration"
            && let Ok(Some(org_id)) =
                sqlx::query_scalar::<_, String>("SELECT org_id FROM projects WHERE id = ?")
                    .bind(project_id)
                    .fetch_optional(&state.db)
                    .await
        {
            state.events.publish(
                &org_id,
                "spec.applied",
                format!("Recorded rev {next_rev} ({origin})"),
                Some(summary),
                None,
                Some(project_id.to_string()),
                Some("applied".into()),
            );
        }
        return Ok(next_rev);
    }

    // First revision for a brand-new project.
    let spec_json = serde_json::to_string(&next_spec)?;
    let source_text = render_v2(&next_spec);
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT OR REPLACE INTO spec_revisions
         (id, project_id, revision, hash, spec_json, source_text, origin, author_id, summary, created_at)
         VALUES (?, ?, 1, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new_id())
    .bind(project_id)
    .bind(&next_hash)
    .bind(&spec_json)
    .bind(&source_text)
    .bind(origin)
    .bind(author_id)
    .bind(fallback_summary)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE projects SET spec_revision = 1 WHERE id = ?")
        .bind(project_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    if origin != "migration"
        && let Ok(Some(org_id)) =
            sqlx::query_scalar::<_, String>("SELECT org_id FROM projects WHERE id = ?")
                .bind(project_id)
                .fetch_optional(&state.db)
                .await
    {
        state.events.publish(
            &org_id,
            "spec.applied",
            format!("Recorded rev 1 ({origin})"),
            Some(fallback_summary.to_string()),
            None,
            Some(project_id.to_string()),
            Some("applied".into()),
        );
    }
    Ok(1)
}

pub async fn load_head_spec_optional(
    state: &AppState,
    project_id: &str,
) -> Result<Option<ProjectSpec>> {
    Ok(load_head_raw(state, project_id)
        .await?
        .map(|(_, _, s, _)| s))
}

async fn load_head_raw(
    state: &AppState,
    project_id: &str,
) -> Result<Option<(i64, String, ProjectSpec, Option<String>)>> {
    let row = sqlx::query(
        "SELECT revision, hash, spec_json, source_text
           FROM spec_revisions
          WHERE project_id = ?
          ORDER BY revision DESC LIMIT 1",
    )
    .bind(project_id)
    .fetch_optional(&state.db)
    .await?;
    let Some(r) = row else {
        return Ok(None);
    };
    let rev: i64 = r.get("revision");
    let hash: String = r.get("hash");
    let spec: ProjectSpec = serde_json::from_str(&r.get::<String, _>("spec_json"))?;
    let text: Option<String> = r.get("source_text");
    Ok(Some((rev, hash, spec, text)))
}

/// Ensure a project has a head revision (initializing rev 1 on demand if newly created) and return [`SpecHead`].
pub async fn get_head(state: &AppState, org_id: &str, project_id: &str) -> ApiResult<SpecHead> {
    require_project(state, org_id, project_id).await?;
    if load_head_raw(state, project_id)
        .await
        .map_err(ApiError::Internal)?
        .is_none()
    {
        record_mutation(state, project_id, "migration", None, "initial revision")
            .await
            .map_err(ApiError::Internal)?;
    }
    let (revision, hash, spec, source_text) = load_head_raw(state, project_id)
        .await
        .map_err(ApiError::Internal)?
        .ok_or(ApiError::NotFound("project"))?;

    Ok(SpecHead {
        project_id: project_id.to_string(),
        revision,
        hash,
        service_hashes: service_hashes(&spec),
        source_text: Some(source_text.unwrap_or_else(|| render_v2(&spec))),
        spec,
    })
}

pub async fn list_revisions(
    state: &AppState,
    org_id: &str,
    project_id: &str,
    since: Option<i64>,
    hash_filter: Option<&str>,
) -> ApiResult<Vec<SpecRevisionSummary>> {
    require_project(state, org_id, project_id).await?;
    let rows = if let Some(h) = hash_filter {
        sqlx::query(
            "SELECT r.id, r.project_id, r.revision, r.hash, r.origin, r.author_id,
                    u.name AS author_name, r.summary, r.created_at
               FROM spec_revisions r
               LEFT JOIN users u ON u.id = r.author_id
              WHERE r.project_id = ? AND r.hash = ?
              ORDER BY r.revision DESC LIMIT 50",
        )
        .bind(project_id)
        .bind(h)
        .fetch_all(&state.db)
        .await?
    } else if let Some(s) = since {
        sqlx::query(
            "SELECT r.id, r.project_id, r.revision, r.hash, r.origin, r.author_id,
                    u.name AS author_name, r.summary, r.created_at
               FROM spec_revisions r
               LEFT JOIN users u ON u.id = r.author_id
              WHERE r.project_id = ? AND r.revision > ?
              ORDER BY r.revision DESC LIMIT 100",
        )
        .bind(project_id)
        .bind(s)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query(
            "SELECT r.id, r.project_id, r.revision, r.hash, r.origin, r.author_id,
                    u.name AS author_name, r.summary, r.created_at
               FROM spec_revisions r
               LEFT JOIN users u ON u.id = r.author_id
              WHERE r.project_id = ?
              ORDER BY r.revision DESC LIMIT 100",
        )
        .bind(project_id)
        .fetch_all(&state.db)
        .await?
    };

    Ok(rows
        .into_iter()
        .map(|r| SpecRevisionSummary {
            id: r.get("id"),
            project_id: r.get("project_id"),
            revision: r.get("revision"),
            hash: r.get("hash"),
            origin: r.get("origin"),
            author_id: r.get("author_id"),
            author_name: r.try_get("author_name").ok().flatten(),
            summary: r.get("summary"),
            created_at: r.get("created_at"),
        })
        .collect())
}

pub async fn get_revision(
    state: &AppState,
    org_id: &str,
    project_id: &str,
    revision: i64,
) -> ApiResult<SpecRevisionDetail> {
    require_project(state, org_id, project_id).await?;
    let r = sqlx::query(
        "SELECT r.id, r.project_id, r.revision, r.hash, r.spec_json, r.source_text,
                r.origin, r.author_id, u.name AS author_name, r.summary, r.created_at
           FROM spec_revisions r
           LEFT JOIN users u ON u.id = r.author_id
          WHERE r.project_id = ? AND r.revision = ?",
    )
    .bind(project_id)
    .bind(revision)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("spec revision"))?;

    let spec: ProjectSpec = serde_json::from_str(&r.get::<String, _>("spec_json"))
        .map_err(|e| ApiError::Internal(e.into()))?;
    let source_text = r
        .get::<Option<String>, _>("source_text")
        .or_else(|| Some(render_v2(&spec)));
    Ok(SpecRevisionDetail {
        summary: SpecRevisionSummary {
            id: r.get("id"),
            project_id: r.get("project_id"),
            revision: r.get("revision"),
            hash: r.get("hash"),
            origin: r.get("origin"),
            author_id: r.get("author_id"),
            author_name: r.try_get("author_name").ok().flatten(),
            summary: r.get("summary"),
            created_at: r.get("created_at"),
        },
        spec,
        source_text,
    })
}

/// Three-way merge endpoint (`POST /api/v1/projects/{id}/spec/merge`).
pub async fn merge_spec(
    state: &AppState,
    org_id: &str,
    project_id: &str,
    req: &SpecMergeRequest,
) -> ApiResult<SpecMergeResponse> {
    let head = get_head(state, org_id, project_id).await?;
    let local_spec =
        extract_proposed_spec(req.spec.as_ref(), req.toml.as_deref(), None, &head.spec)?;

    let base_spec = if req.base_revision > 0 && req.base_revision != head.revision {
        load_revision_spec(state, project_id, req.base_revision)
            .await?
            .unwrap_or_else(|| head.spec.clone())
    } else if req.base_revision == 0 {
        // Fresh clone: try finding a revision matching local_hash first.
        let local_hash = spec_hash(&local_spec);
        find_spec_by_hash(state, project_id, &local_hash)
            .await?
            .unwrap_or_default()
    } else {
        head.spec.clone()
    };

    let remote_origin = latest_conflict_origin(state, project_id, head.revision).await?;

    if let Some(strategy) = req.strategy.as_deref() {
        let resolved = resolve_conflicts(
            &base_spec,
            &local_spec,
            &head.spec,
            strategy,
            req.fields.as_ref(),
            req.overrides.as_ref(),
        )
        .map_err(|e| ApiError::validation(e.to_string()))?;
        return Ok(SpecMergeResponse {
            status: "merged".into(),
            head_revision: head.revision,
            merged_spec: Some(resolved),
            auto_merged: Vec::new(),
            conflict: None,
        });
    }

    match merge3(
        &base_spec,
        &local_spec,
        &head.spec,
        req.base_revision,
        head.revision,
        remote_origin,
    ) {
        Merge3Result::Merged { spec, auto_merged } => Ok(SpecMergeResponse {
            status: "merged".into(),
            head_revision: head.revision,
            merged_spec: Some(spec),
            auto_merged,
            conflict: None,
        }),
        Merge3Result::Conflict { conflict, .. } => Ok(SpecMergeResponse {
            status: "conflict".into(),
            head_revision: head.revision,
            merged_spec: None,
            auto_merged: conflict.auto_merged.clone(),
            conflict: Some(conflict),
        }),
    }
}

fn selected_build(svc: &ServiceSpec) -> hoplet_api::BuildType {
    use hoplet_api::BuildType;
    svc.build_type.unwrap_or(
        if svc.kind == Some(ServiceKind::Static) || svc.static_site.is_some() {
            BuildType::Spa
        } else if svc.compose_path.is_some() {
            BuildType::Compose
        } else {
            BuildType::Auto
        },
    )
}

fn strategy(svc: &ServiceSpec, image_mounts: bool, rollback: &str) -> String {
    use hoplet_api::BuildType;
    let readiness = match svc.health.as_ref().and_then(|h| h.path.as_deref()) {
        Some(path) => format!("HTTP GET {path}"),
        None => "TCP connect".into(),
    };
    let build = selected_build(svc);
    if build == BuildType::Compose {
        return format!(
            "Compose updates in place. Downtime possible. Primary readiness: {readiness}. No stack rollback. Redeploy a known-good revision."
        );
    }
    if build == BuildType::Spa || svc.kind == Some(ServiceKind::Static) || svc.static_site.is_some()
    {
        return "Static release switch. No container readiness probe. Routing changes may interrupt traffic. Rollback requires a retained release.".into();
    }
    let writable = svc.volumes.iter().any(|v| !parse_volume_spec("", v).3);
    let mode = if writable {
        "Stateful restart. Expect downtime from stop through release and readiness."
    } else if image_mounts {
        "Previously detected image volumes. Expect stateful restart downtime if still mounted."
    } else {
        "Stateless switch after readiness. No planned downtime unless the image adds writable mounts."
    };
    format!("{mode} Readiness: {readiness} twice. Rollback: {rollback}")
}

fn rollback_hint(
    svc: &ServiceSpec,
    reference: Option<&str>,
    pin: Option<&str>,
    resolved: Option<&str>,
) -> &'static str {
    if reference.is_none_or(|s| s.trim().is_empty()) {
        "no usable reference. Rebuild or redeploy a known-good version."
    } else if pin.is_some_and(|id| !id.trim().is_empty()) && pin == resolved {
        "exact local image while retained. Current configuration applies."
    } else if matches!(svc.source, Some(ServiceSourceSpec::Image { .. })) {
        "exact image unconfirmed. Pull previous reference (tags may change or disappear)."
    } else {
        "exact image unconfirmed. Verify local tag or rebuild the previous revision manually."
    }
}

async fn deployment_preview(
    state: &AppState,
    project_id: &str,
    spec: &ProjectSpec,
) -> ApiResult<String> {
    if spec.services.is_empty() {
        return Ok(String::new());
    }
    let rows = sqlx::query(
        "SELECT a.name, d.id, d.image_ref, d.image_id,
                EXISTS(SELECT 1 FROM app_image_volumes v WHERE v.app_id = a.id) AS image_mounts
         FROM apps a LEFT JOIN deployments d ON a.current_deployment_id = d.id
         WHERE a.project_id = ? AND a.parent_app_id IS NULL",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;
    let prior: BTreeMap<String, _> = rows.into_iter().map(|r| (r.get("name"), r)).collect();
    let mut out = String::from("\nDeployment strategy on next deploy (estimate)\n");
    for (name, svc) in &spec.services {
        let row = prior.get(name);
        let mounts = row.is_some_and(|r| r.get::<bool, _>("image_mounts"));
        let rollback = if let Some(r) = row.filter(|r| r.get::<Option<String>, _>("id").is_some()) {
            let reference = r.get::<Option<String>, _>("image_ref");
            let pin = r.get::<Option<String>, _>("image_id");
            let resolved = match pin.as_deref().filter(|id| !id.trim().is_empty()) {
                Some(id) => state.runtime.image_id(id).await.ok().flatten(),
                None => None,
            };
            rollback_hint(
                svc,
                reference.as_deref(),
                pin.as_deref(),
                resolved.as_deref(),
            )
        } else {
            "no prior deployment."
        };
        out.push_str(&format!("  {name}: {}\n", strategy(svc, mounts, rollback)));
    }
    out.push_str("Database migrations are never reversed automatically. Check compatibility before rollback.\n");
    Ok(out)
}

async fn resolve_runtimes(
    state: &AppState,
    org: &str,
    project: &str,
    spec: &ProjectSpec,
) -> ApiResult<BTreeMap<String, String>> {
    let mut runtimes = BTreeMap::new();
    for (name, service) in &spec.services {
        let Some(target) = &service.placement else {
            continue;
        };
        let Some(handle) = &target.run else { continue };
        if !crate::machines::remote_hosting_enabled(state) {
            return Err(ApiError::Conflict(format!(
                "service {name} requests remote hosting, which is unavailable"
            )));
        }
        let immutable_image = match &service.source {
            Some(ServiceSourceSpec::Image { image }) => {
                image.rsplit_once('@').is_some_and(|(repo, digest)| {
                    !repo.is_empty() && hoplet_agent_protocol::is_image_digest(digest)
                })
            }
            Some(ServiceSourceSpec::Git { .. }) => {
                target.build.is_some()
                    || service.build_type == Some(hoplet_api::BuildType::Compose)
                    || service.compose_path.is_some()
            }
            _ => false,
        };
        if !immutable_image
            || !hoplet_agent_protocol::valid_volume_paths(&service.volumes)
            || service.runtime.is_some()
            || service
                .static_site
                .as_ref()
                .is_some_and(|s| !s.headers.is_empty() || !s.redirects.is_empty())
            || service.from.is_some()
        {
            return Err(ApiError::Conflict(format!(
                "remote hosting for {name} requires a pinned image, a remote builder or a supported Compose file, and managed volume paths"
            )));
        }
        let id: Option<String> = sqlx::query_scalar(
            "SELECT s.id FROM servers s JOIN machine_state m ON m.server_id=s.id
             JOIN machine_grants g ON g.server_id=s.id
             WHERE s.org_id=? AND g.project_id=? AND s.name=? AND s.kind='remote'
             AND m.lifecycle='ready' AND m.can_run=1",
        )
        .bind(org)
        .bind(project)
        .bind(handle)
        .fetch_optional(&state.db)
        .await?;
        let id = id.ok_or_else(|| {
            ApiError::Conflict(format!("runtime {handle} is unavailable to this project"))
        })?;
        if !crate::machines::runtime_session::ready(state, &id)
            || crate::machines::runtime_session::gateway(state, &id).is_err()
        {
            return Err(ApiError::Conflict(format!(
                "runtime {handle} must be connected with an approved gateway"
            )));
        }
        runtimes.insert(name.clone(), id);
    }
    Ok(runtimes)
}

async fn resolve_builders(
    runtimes: &BTreeMap<String, String>,
    state: &AppState,
    org: &str,
    project: &str,
    spec: &ProjectSpec,
) -> ApiResult<BTreeMap<String, String>> {
    let mut builders = BTreeMap::new();
    for (name, service) in &spec.services {
        let Some(target) = &service.placement else {
            continue;
        };
        let Some(handle) = &target.build else {
            continue;
        };
        if !matches!(service.source, Some(ServiceSourceSpec::Git { .. }))
            || !(service.build_type == Some(hoplet_api::BuildType::Dockerfile)
                || (runtimes.contains_key(name)
                    && (service.kind == Some(ServiceKind::Static)
                        || service.static_site.is_some()
                        || service.build_type == Some(hoplet_api::BuildType::Spa))))
            || service.compose_path.is_some()
            || service.from.is_some()
            || !service.build_env.is_empty()
        {
            return Err(ApiError::Conflict(format!(
                "remote builds for {name} require a Git Dockerfile service without build variables"
            )));
        }
        if !crate::machines::artifacts::configured() || state.caches.machines.endpoint().is_err() {
            return Err(ApiError::Conflict(
                "configure the agent listener and build registry before selecting a remote builder"
                    .into(),
            ));
        }
        let id: Option<String> = sqlx::query_scalar(
            "SELECT s.id FROM servers s JOIN machine_state m ON m.server_id=s.id
             JOIN machine_grants g ON g.server_id=s.id
             WHERE s.org_id=? AND g.project_id=? AND s.name=? AND s.kind='remote'
             AND m.lifecycle='ready' AND m.can_build=1",
        )
        .bind(org)
        .bind(project)
        .bind(handle)
        .fetch_optional(&state.db)
        .await?;
        let id = id
            .filter(|id| {
                state
                    .caches
                    .machines
                    .schedulable(id, hoplet_agent_protocol::Capability::Build)
            })
            .ok_or_else(|| {
                ApiError::Conflict(format!("builder {handle} is unavailable to this project"))
            })?;
        crate::machines::artifacts::target_platform(
            &state.db,
            &id,
            runtimes.get(name).map(String::as_str),
        )
        .await
        .map_err(|e| ApiError::Conflict(format!("cannot build {name}: {e}")))?;
        builders.insert(name.clone(), id);
    }
    Ok(builders)
}

/// Plan a proposed spec change (`POST /api/v1/projects/{id}/spec/plan`), storing a 15-min `spec_plan`.
pub async fn create_plan<M: crate::auth::MinRole>(
    state: &AppState,
    auth: &Auth<M>,
    project_id: &str,
    req: &SpecPlanRequest,
) -> ApiResult<SpecPlan> {
    let head = get_head(state, &auth.org_id, project_id).await?;
    let raw_proposed = extract_proposed_spec(
        req.spec.as_ref(),
        req.toml.as_deref(),
        req.patch.as_deref(),
        &head.spec,
    )?;

    let base_rev = req.base_revision.unwrap_or(head.revision);
    let effective_spec = if base_rev > 0 && base_rev < head.revision {
        let base_spec = load_revision_spec(state, project_id, base_rev)
            .await?
            .unwrap_or_else(|| head.spec.clone());
        let remote_origin = latest_conflict_origin(state, project_id, head.revision).await?;
        match merge3(
            &base_spec,
            &raw_proposed,
            &head.spec,
            base_rev,
            head.revision,
            remote_origin,
        ) {
            Merge3Result::Merged { spec, .. } => spec,
            Merge3Result::Conflict { conflict, .. } => {
                return Err(ApiError::SpecConflict(conflict));
            }
        }
    } else {
        normalize(&raw_proposed)
    };

    let runtimes = resolve_runtimes(state, &auth.org_id, project_id, &effective_spec).await?;
    for (name, old) in &head.spec.services {
        let before = old.placement.as_ref().and_then(|p| p.run.as_ref());
        let after = effective_spec
            .services
            .get(name)
            .and_then(|s| s.placement.as_ref())
            .and_then(|p| p.run.as_ref());
        if before.is_some() && !effective_spec.services.contains_key(name) {
            return Err(ApiError::Conflict(format!(
                "evacuate {name} in a separate revision before deleting it"
            )));
        }
        if before != after
            && after.is_none()
            && !req
                .patch
                .iter()
                .flatten()
                .any(|op| op.path == format!("services.{name}.placement.run") && op.value.is_none())
        {
            return Err(ApiError::Conflict(format!(
                "stop {name} and explicitly remove services.{name}.placement.run with a patch before switching to local hosting or deleting it"
            )));
        }
    }
    let builders =
        resolve_builders(&runtimes, state, &auth.org_id, project_id, &effective_spec).await?;
    // Older JSON clients omit fields they do not know about.
    for (name, old) in &head.spec.services {
        if old.placement.as_ref().is_some_and(|p| p.build.is_some())
            && effective_spec.services.contains_key(name)
            && !builders.contains_key(name)
            && !req.patch.iter().flatten().any(|op| {
                op.path == format!("services.{name}.placement.build") && op.value.is_none()
            })
        {
            return Err(ApiError::Conflict(format!(
                "remove services.{name}.placement.build explicitly with a patch before switching to local builds"
            )));
        }
    }
    let mut validation_issues = validate(&effective_spec);

    // Validate [databases.*] versions, engine immutability, and service name collisions.
    for (db_name, db_spec) in &effective_spec.databases {
        let eng_spec = crate::databases::engine_spec(db_spec.engine);
        if let Some(ver) = db_spec
            .version
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            && !eng_spec.versions.contains(&ver)
        {
            validation_issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: format!("databases.{db_name}.version"),
                message: format!(
                    "{} {ver} is not offered (choose one of: {})",
                    eng_spec.label,
                    eng_spec.versions.join(", ")
                ),
                fix_hint: Some(format!("set version = {:?}", eng_spec.versions[0])),
            });
        }
        if effective_spec.services.contains_key(db_name) {
            validation_issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: format!("databases.{db_name}"),
                message: format!(
                    "database `{db_name}` collides with a service of the same name in this project"
                ),
                fix_hint: None,
            });
        }
        if let Some(prev_db) = head.spec.databases.get(db_name)
            && prev_db.engine != db_spec.engine
        {
            validation_issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: format!("databases.{db_name}.engine"),
                message: format!(
                    "cannot change database `{db_name}` engine from {} to {} in place; create a new database instead",
                    prev_db.engine.as_str(),
                    db_spec.engine.as_str()
                ),
                fix_hint: None,
            });
        }
    }
    validation_issues
        .extend(validate_spec_domains_and_sleep(state, project_id, &effective_spec).await?);

    // Check that all `vault:<path>` references exist in `project_secrets`.
    let vault_refs = extract_vault_refs(&effective_spec);
    if !vault_refs.is_empty() {
        let existing_paths: BTreeSet<String> =
            sqlx::query_scalar("SELECT path FROM project_secrets WHERE project_id = ?")
                .bind(project_id)
                .fetch_all(&state.db)
                .await?
                .into_iter()
                .collect();
        for (vault_path, svcs) in vault_refs {
            if !existing_paths.contains(&vault_path) {
                validation_issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: format!("vault:{vault_path}"),
                    message: format!(
                        "vault:{vault_path} referenced by {} does not exist",
                        svcs.join(", ")
                    ),
                    fix_hint: Some(format!("run `hoplet secrets set {vault_path}`")),
                });
            }
        }
    }

    let changes = diff(&head.spec, &effective_spec);
    let budget_report =
        budget::compute_budget(state, &auth.org_id, Some(project_id), Some(&effective_spec))
            .await
            .map_err(ApiError::Internal)?;

    let mut warnings: Vec<String> = budget_report.warnings.clone();
    let mut errors: Vec<String> = budget_report.errors.clone();
    for iss in &validation_issues {
        if iss.severity == "error" {
            errors.push(format!("{}: {}", iss.path, iss.message));
        } else {
            warnings.push(format!("{}: {}", iss.path, iss.message));
        }
    }

    // Identify destructive operations (removing a database, or removing a service with volumes).
    let mut destructive_ops = Vec::new();
    for (db_name, _) in &head.spec.databases {
        if !effective_spec.databases.contains_key(db_name) {
            destructive_ops.push(format!("remove database `{db_name}`"));
        }
    }
    for (svc_name, svc) in &head.spec.services {
        if !effective_spec.services.contains_key(svc_name) && !svc.volumes.is_empty() {
            destructive_ops.push(format!(
                "remove stateful service `{svc_name}` (has volumes)"
            ));
        }
    }

    let is_non_interactive_token = !auth.is_interactive();
    let requested_origin = req.origin.as_deref().unwrap_or("");
    let origin = if is_non_interactive_token {
        // Non-interactive `api` tokens cannot spoof interactive origins (`cli`/`desktop`/`web`)
        // to bypass server-side MCP approval policy.
        if requested_origin == "mcp" {
            "mcp".to_string()
        } else {
            "api".to_string()
        }
    } else if !requested_origin.is_empty() {
        requested_origin.to_string()
    } else {
        auth.spec_origin().to_string()
    };

    // MCP approval policy enforcement: enforced server-side for non-interactive `api` tokens
    // as well as explicit `mcp` plans.
    let subject_to_mcp_policy = origin == "mcp" || is_non_interactive_token;
    let mcp_policy = get_mcp_policy(state).await;
    if subject_to_mcp_policy && mcp_policy == "deny" {
        return Err(ApiError::Forbidden(
            "MCP/non-interactive config applies are disabled by server policy (mcp_apply = deny)",
        ));
    }
    let scope_policy =
        crate::scope::policy_for(state, auth.token_kind, auth.token_id.as_deref()).await?;
    let mut requires_approval =
        !destructive_ops.is_empty() || (subject_to_mcp_policy && mcp_policy == "approval");
    // Determine which services need rebuilds (changed source or build config).
    let mut rebuild_set: BTreeSet<String> = req.changed_sources.iter().cloned().collect();
    for ch in &changes {
        if let Some(rest) = ch.path.strip_prefix("services.")
            && let Some((svc_name, field)) = rest.split_once('.')
            && (matches!(
                field,
                "source"
                    | "build"
                    | "build_type"
                    | "placement.build"
                    | "placement.run"
                    | "dockerfile"
                    | "compose_path"
                    | "compose_service"
                    | "static.output"
                    | "static.spa"
            ) || field.starts_with("build_env."))
            && effective_spec.services.contains_key(svc_name)
        {
            rebuild_set.insert(svc_name.to_string());
        }
    }
    let rebuild_services: Vec<String> = rebuild_set.into_iter().collect();
    // The connection's policy only adds to the server-wide rules above.
    if let Some(policy) = &scope_policy {
        requires_approval |= crate::scope::check_plan(
            state,
            policy,
            project_id,
            &effective_spec,
            &changes,
            &rebuild_services,
        )
        .await?;
    }
    let approval_status = if requires_approval {
        "pending".to_string()
    } else {
        "not_required".to_string()
    };

    let mut rendered_diff = render_diff(&changes);
    rendered_diff.push_str(&deployment_preview(state, project_id, &effective_spec).await?);
    let plan_id = format!("pln_{}", new_id());
    let created_at = now();
    let expires_at = ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(PLAN_TTL_SECS));
    let target_revision = if changes.is_empty() && rebuild_services.is_empty() {
        head.revision
    } else {
        head.revision + 1
    };

    sqlx::query(
        "INSERT INTO spec_plans (
            id, project_id, base_revision, head_revision, spec_json, ops_json,
            budget_json, validation_json, rendered_diff, requires_approval,
            approval_status, created_by, origin, created_at, expires_at,
            destructive_ops_json, rebuild_services_json, builders_json, runtimes_json
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&plan_id)
    .bind(project_id)
    .bind(base_rev)
    .bind(head.revision)
    .bind(serde_json::to_string(&effective_spec).map_err(|e| ApiError::Internal(e.into()))?)
    .bind(serde_json::to_string(&changes).map_err(|e| ApiError::Internal(e.into()))?)
    .bind(serde_json::to_string(&budget_report).map_err(|e| ApiError::Internal(e.into()))?)
    .bind(serde_json::to_string(&validation_issues).map_err(|e| ApiError::Internal(e.into()))?)
    .bind(&rendered_diff)
    .bind(i64::from(requires_approval))
    .bind(&approval_status)
    .bind(&auth.user_id)
    .bind(&origin)
    .bind(&created_at)
    .bind(&expires_at)
    .bind(serde_json::to_string(&destructive_ops).map_err(|e| ApiError::Internal(e.into()))?)
    .bind(serde_json::to_string(&rebuild_services).map_err(|e| ApiError::Internal(e.into()))?)
    .bind(serde_json::to_string(&builders).map_err(anyhow::Error::from)?)
    .bind(serde_json::to_string(&runtimes).map_err(anyhow::Error::from)?)
    .execute(&state.db)
    .await?;

    let approval_url = if requires_approval {
        crate::approvals::request(state, auth, &plan_id).await?;
        crate::approvals::approval_url(state, &plan_id).await
    } else {
        None
    };

    Ok(SpecPlan {
        id: plan_id,
        project_id: project_id.to_string(),
        base_revision: base_rev,
        head_revision: head.revision,
        target_revision,
        spec_hash: spec_hash(&effective_spec),
        spec: effective_spec,
        changes,
        rebuild_services,
        budget: budget_report,
        validation_issues,
        warnings,
        errors,
        requires_approval,
        destructive_ops,
        approval_status,
        rendered_diff,
        origin,
        created_by: Some(auth.user_id.clone()),
        created_at,
        expires_at,
        approval_url,
    })
}

/// List pending/recent plans for a project (for Desktop/web Approval Inbox).
pub async fn list_plans(
    state: &AppState,
    org_id: &str,
    project_id: &str,
) -> ApiResult<Vec<SpecPlan>> {
    require_project(state, org_id, project_id).await?;
    let rows = sqlx::query(
        "SELECT id, project_id, base_revision, head_revision, spec_json, ops_json,
                budget_json, validation_json, rendered_diff, requires_approval,
                approval_status, created_by, origin, created_at, expires_at,
                destructive_ops_json, rebuild_services_json
           FROM spec_plans
          WHERE project_id = ? AND applied_at IS NULL AND expires_at > ?
            AND id NOT IN (SELECT plan_id FROM restore_approvals)
          ORDER BY created_at DESC LIMIT 30",
    )
    .bind(project_id)
    .bind(now())
    .fetch_all(&state.db)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let mut plan = plan_from_row(&r)?;
        if plan.requires_approval {
            plan.approval_url = crate::approvals::approval_url(state, &plan.id).await;
        }
        out.push(plan);
    }
    Ok(out)
}

/// Approve or reject a pending plan (`POST /api/v1/projects/{id}/spec/plans/{pid}/approve|reject`).
pub async fn decide_plan<M: crate::auth::MinRole>(
    state: &AppState,
    auth: &Auth<M>,
    project_id: &str,
    plan_id: &str,
    approve: bool,
) -> ApiResult<SpecPlan> {
    require_project(state, &auth.org_id, project_id).await?;
    let actor = crate::approvals::Actor::from_auth(auth)?;
    let decision = if approve {
        ApprovalDecisionKind::Approve
    } else {
        ApprovalDecisionKind::Reject
    };
    crate::approvals::decide(state, &actor, project_id, plan_id, decision, None).await?;
    let row = sqlx::query(
        "SELECT id, project_id, base_revision, head_revision, spec_json, ops_json,
                budget_json, validation_json, rendered_diff, requires_approval,
                approval_status, created_by, origin, created_at, expires_at,
                destructive_ops_json, rebuild_services_json
           FROM spec_plans WHERE id = ?",
    )
    .bind(plan_id)
    .fetch_one(&state.db)
    .await?;
    let plan = plan_from_row(&row)?;
    Ok(plan)
}

/// Atomically approve and apply a pending plan, rolling `approval_status` back to `pending`
/// if apply fails (stale head, budget error, unacknowledged warnings, etc.).
pub async fn approve_and_apply_plan<M: crate::auth::MinRole>(
    state: &AppState,
    auth: &Auth<M>,
    project_id: &str,
    plan_id: &str,
    acknowledge_warnings: bool,
) -> ApiResult<SpecApplyResult> {
    apply_plan_inner(
        state,
        auth,
        project_id,
        plan_id,
        None,
        acknowledge_warnings,
        false,
    )
    .await
}

/// Commit migration drafts without deployments or publication. Hosts require
/// staged routing and are plain HTTP behind the operator's existing TLS edge.
pub(crate) async fn apply_private_plan<M: crate::auth::MinRole>(
    state: &AppState,
    auth: &Auth<M>,
    project_id: &str,
    plan_id: &str,
    expected_head: i64,
) -> ApiResult<SpecApplyResult> {
    apply_plan_inner(
        state,
        auth,
        project_id,
        plan_id,
        Some(expected_head),
        false,
        true,
    )
    .await
}

/// Transactionally apply a planned spec revision (`POST /api/v1/projects/{id}/spec/apply`).
pub async fn apply_plan<M: crate::auth::MinRole>(
    state: &AppState,
    auth: &Auth<M>,
    project_id: &str,
    req: &SpecApplyRequest,
) -> ApiResult<SpecApplyResult> {
    apply_plan_inner(
        state,
        auth,
        project_id,
        &req.plan_id,
        Some(req.expected_head),
        req.acknowledge_warnings,
        false,
    )
    .await
}

/// A missing expected head denotes the interactive admin approve-and-apply path.
/// In that case use the head recorded in the plan itself.
async fn apply_plan_inner<M: crate::auth::MinRole>(
    state: &AppState,
    auth: &Auth<M>,
    project_id: &str,
    plan_id: &str,
    expected_head: Option<i64>,
    acknowledge_warnings: bool,
    private: bool,
) -> ApiResult<SpecApplyResult> {
    require_project(state, &auth.org_id, project_id).await?;
    let head = get_head(state, &auth.org_id, project_id).await?;

    let row = sqlx::query(
        "SELECT id, project_id, base_revision, head_revision, spec_json, ops_json,
                budget_json, validation_json, rendered_diff, requires_approval,
                approval_status, created_by, origin, created_at, expires_at, applied_at,
                destructive_ops_json, rebuild_services_json, builders_json, runtimes_json
           FROM spec_plans WHERE id = ? AND project_id = ?",
    )
    .bind(plan_id)
    .bind(project_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("spec plan"))?;

    if crate::restore_approval::is_restore(state, plan_id).await? {
        return Err(ApiError::Forbidden(
            "this approval is for a database restore; retry the restore with it as approval_id",
        ));
    }
    if row.get::<Option<String>, _>("applied_at").is_some() {
        return Err(ApiError::Conflict(
            "this plan has already been applied".into(),
        ));
    }
    let expires_at: String = row.get("expires_at");
    if expires_at < now() {
        return Err(ApiError::Conflict(
            "this plan has expired (TTL 15m); run plan again".into(),
        ));
    }

    let mut plan = plan_from_row(&row)?;
    let runtimes = resolve_runtimes(state, &auth.org_id, project_id, &plan.spec).await?;
    if serde_json::to_string(&runtimes).map_err(anyhow::Error::from)?
        != row.get::<String, _>("runtimes_json")
    {
        return Err(ApiError::Conflict(
            "runtime identity changed, create a new plan".into(),
        ));
    }
    let builders = resolve_builders(&runtimes, state, &auth.org_id, project_id, &plan.spec).await?;
    if serde_json::to_string(&builders).map_err(anyhow::Error::from)?
        != row.get::<String, _>("builders_json")
    {
        return Err(ApiError::Conflict(
            "builder identity changed, create a new plan".into(),
        ));
    }
    if private
        && (plan.spec.databases != head.spec.databases
            || (plan.spec.services.values().any(|s| !s.domains.is_empty())
                && !proxy::routing_staged(&state.db).await?))
    {
        return Err(ApiError::Conflict(
            "a private apply cannot change databases or routes".into(),
        ));
    }
    let approve = expected_head.is_none();
    let expected_head = expected_head.unwrap_or(plan.head_revision);
    if approve {
        if plan.approval_status != "pending" {
            return Err(ApiError::Conflict("plan is no longer pending".into()));
        }
        // Only the local copy changes until the revision transaction commits.
        plan.approval_status = "approved".into();
    }

    // Re-check MCP policy at apply time for non-interactive/MCP plans not approved by an interactive admin.
    if (plan.origin == "mcp" || !auth.is_interactive())
        && !(plan.approval_status == "approved" && auth.is_interactive())
        && get_mcp_policy(state).await == "deny"
    {
        return Err(ApiError::Forbidden(
            "MCP/non-interactive config applies are disabled by server policy (mcp_apply = deny)",
        ));
    }

    // Principal check: MCP/developer plans must be applied by their creator (unless admin approved).
    if plan.origin == "mcp"
        && plan.created_by.as_deref() != Some(auth.user_id.as_str())
        && plan.approval_status != "approved"
    {
        return Err(ApiError::Forbidden(
            "only the principal that created this plan may apply it",
        ));
    }

    // Optimistic concurrency check against live head.
    if expected_head != head.revision || plan.head_revision != head.revision {
        return Err(ApiError::Conflict(format!(
            "stale head revision: expected {}, server head is {}; re-plan before applying",
            expected_head, head.revision
        )));
    }

    // Budget & validation gates.
    if plan.budget.status == BudgetSeverity::Error || !plan.errors.is_empty() {
        return Err(ApiError::validation(format!(
            "plan has blocking errors and cannot be applied: {}",
            plan.errors.join("; ")
        )));
    }
    if plan.budget.status == BudgetSeverity::Warning && !acknowledge_warnings {
        return Err(ApiError::validation(
            "plan has RAM overcommit warnings; pass acknowledge_warnings: true to proceed",
        ));
    }

    // The policy may have been tightened since this plan was made.
    if let Some(policy) =
        crate::scope::policy_for(state, auth.token_kind, auth.token_id.as_deref()).await?
        && crate::scope::check_plan(
            state,
            &policy,
            project_id,
            &plan.spec,
            &plan.changes,
            &plan.rebuild_services,
        )
        .await?
        && !plan.requires_approval
    {
        // Only the request that moved the plan to pending sends notifications.
        let queued = sqlx::query(
            "UPDATE spec_plans SET requires_approval = 1, approval_status = 'pending'
              WHERE id = ? AND applied_at IS NULL AND approval_status = 'not_required'",
        )
        .bind(plan_id)
        .execute(&state.db)
        .await?;
        if queued.rows_affected() == 1 {
            crate::approvals::request(state, auth, plan_id).await?;
        }
        plan.requires_approval = true;
        plan.approval_status = "pending".into();
    }

    // Approval gate.
    if plan.approval_status == "rejected" {
        return Err(ApiError::Forbidden("this plan was rejected"));
    }
    if plan.requires_approval && plan.approval_status != "approved" {
        return Ok(SpecApplyResult {
            approval_url: crate::approvals::approval_url(state, &plan.id).await,
            status: "pending_approval".into(),
            plan_id: plan.id,
            revision: None,
            spec_hash: Some(plan.spec_hash),
            deployment_ids: Vec::new(),
            message: Some(
                "Plan requires human approval in Hoplet Desktop or the web dashboard before applying."
                    .into(),
            ),
            failed_phase: None,
        });
    }

    // Re-validate domains & compose sleep against live state before mutating,
    // in case dashboard_domain or another project's domains changed since plan time.
    let live_domain_issues = validate_spec_domains_and_sleep(state, project_id, &plan.spec).await?;
    let live_errors: Vec<String> = live_domain_issues
        .into_iter()
        .filter(|i| i.severity == "error")
        .map(|i| format!("{}: {}", i.path, i.message))
        .collect();
    if !live_errors.is_empty() {
        return Err(ApiError::validation(format!(
            "domain or service validation failed: {}",
            live_errors.join("; ")
        )));
    }

    // ---- Transactional DB mutation + revision commit
    let now_ts = now();
    let new_rev = head.revision + 1;
    let new_hash = spec_hash(&plan.spec);
    let summary = hoplet_config::diff::summarize_changes(&plan.changes);
    let prev_text = head.source_text.as_deref();
    let patched_text = prev_text
        .and_then(|src| patch_toml(src, &plan.changes, Some(&plan.origin)).ok())
        .unwrap_or_else(|| render_v2(&plan.spec));

    let mut tx = state.db.begin().await?;
    // (app_id, name, needs_auto_deploy, needs_local_restart)
    let mut created_or_changed_apps: Vec<(String, String, bool, bool)> = Vec::new();

    if approve {
        let updated = sqlx::query(
            "UPDATE spec_plans SET approval_status = 'approved', approved_by = ?, approved_at = ?
             WHERE id = ? AND project_id = ? AND applied_at IS NULL
               AND approval_status = 'pending' AND expires_at > ?",
        )
        .bind(&auth.user_id)
        .bind(&now_ts)
        .bind(plan_id)
        .bind(project_id)
        .bind(&now_ts)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(ApiError::Conflict(
                "plan expired or was already decided".into(),
            ));
        }
        let actor = crate::approvals::Actor::from_auth(auth)?;
        let decision = ApprovalDecisionKind::Approve;
        crate::approvals::record_in(&mut tx, &actor, project_id, plan_id, decision, None).await?;
    }

    // 1. Upsert services into `apps`, `domains`, `env_vars`, `app_volumes`.
    let existing_apps: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, status, service_kind FROM apps WHERE project_id = ? AND parent_app_id IS NULL",
    )
    .bind(project_id)
    .fetch_all(&mut *tx)
    .await?;
    let existing_by_name: BTreeMap<String, (String, String, String)> = existing_apps
        .into_iter()
        .map(|(id, name, status, kind)| (name, (id, status, kind)))
        .collect();

    let migration =
        if private {
            let (run, step) = plan
                .origin
                .strip_prefix("migration:")
                .and_then(|origin| origin.split_once(':'))
                .ok_or_else(|| ApiError::Conflict("missing migration owner".into()))?;
            let safe: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM migration_targets t JOIN projects p ON p.id=t.project_id
                WHERE t.run_id=?1 AND t.project_id=?2 AND p.spec_revision=t.revision)
             AND NOT EXISTS(SELECT 1 FROM databases WHERE project_id=?2)
             AND NOT EXISTS(SELECT 1 FROM apps a WHERE a.project_id=?2 AND NOT EXISTS(
                SELECT 1 FROM migration_checkpoints c JOIN migration_steps s USING(run_id,step_key)
                WHERE c.run_id=?1 AND c.observed_ref=a.id AND s.action='app_draft'))")
            .bind(run).bind(project_id).fetch_one(&mut *tx).await?;
            if !safe || existing_by_name.keys().ne(head.spec.services.keys()) {
                return Err(ApiError::Conflict("migration target changed".into()));
            }
            Some((run, step))
        } else {
            None
        };

    for (svc_name, svc) in &plan.spec.services {
        if private && existing_by_name.contains_key(svc_name) {
            // A later draft must never rewrite an earlier one.
            if head.spec.services.get(svc_name) != Some(svc) {
                return Err(ApiError::Conflict("migration draft changed".into()));
            }
            continue;
        }
        let (source_kind, image, git_url, git_branch) = match &svc.source {
            Some(ServiceSourceSpec::Image { image }) => ("image", Some(image.clone()), None, None),
            Some(ServiceSourceSpec::Git { url, branch }) => {
                ("git", None, Some(url.clone()), branch.clone())
            }
            _ => ("local", None, None, None),
        };
        let build_type = selected_build(svc);
        let service_kind = if build_type == hoplet_api::BuildType::Spa {
            ServiceKind::Static
        } else {
            svc.kind.unwrap_or(if svc.static_site.is_some() {
                ServiceKind::Static
            } else {
                ServiceKind::Server
            })
        }
        .as_str()
        .to_string();
        let compose_path = svc
            .compose_path
            .clone()
            .unwrap_or_else(|| crate::compose::DEFAULT_COMPOSE_FILE.to_string());
        let port = i64::from(
            svc.port
                .unwrap_or(if service_kind == "static" { 80 } else { 3000 }),
        );
        let mem_max_mb = svc
            .memory
            .as_ref()
            .and_then(|m| m.max_bytes)
            .map(|b| i64::from(bytes_to_mb(b)));
        let mem_high_mb = svc
            .memory
            .as_ref()
            .and_then(|m| m.high_bytes)
            .map(|b| i64::from(bytes_to_mb(b)));
        let cpu_millis = svc.cpu.map(|c| (c * 1000.0).round() as i64);
        let health_path = svc.health.as_ref().and_then(|h| h.path.clone());
        let health_grace = svc
            .health
            .as_ref()
            .and_then(|h| h.grace_secs)
            .map(i64::from);
        let dockerfile = svc
            .dockerfile
            .clone()
            .unwrap_or_else(|| deploy::DEFAULT_DOCKERFILE.to_string());
        let static_json = svc
            .static_site
            .as_ref()
            .and_then(|s| serde_json::to_string(s).ok());
        let build_env_json = if svc.build_env.is_empty() {
            None
        } else {
            serde_json::to_string(&svc.build_env).ok()
        };
        let runtime_json = svc
            .runtime
            .as_ref()
            .and_then(|r| serde_json::to_string(r).ok());
        let sleep_secs = svc.sleep_after_secs.map(|s| s as i64);

        let changed = head.spec.services.get(svc_name) != Some(svc);
        let can_auto_deploy = matches!(source_kind, "image" | "git") || svc.from.is_some();

        let (app_id, was_running_non_static) = if let Some((id, status, prev_kind)) =
            existing_by_name.get(svc_name)
        {
            let running_non_static =
                status == "running" && prev_kind != "static" && service_kind != "static";
            let mark_config_restart = i64::from(changed && !can_auto_deploy && running_non_static);
            sqlx::query(
                "UPDATE apps SET
                    source_kind = ?, build_type = ?, image = ?, git_url = ?, git_branch = ?,
                    dockerfile_path = ?, compose_path = ?, compose_service = ?, port = ?, memory_mb = ?, memory_high_mb = ?,
                    cpu_millis = ?, health_path = ?, health_grace_secs = ?,
                    framework = ?, service_kind = ?, build_cmd = ?, start_cmd = ?,
                    release_cmd = ?, from_service = ?, sleep_after_secs = ?,
                    static_config_json = ?, build_env_json = ?, runtime_opts_json = ?,
                    config_restart_needed = CASE WHEN ? = 1 THEN 1 ELSE config_restart_needed END,
                    updated_at = ?
                  WHERE id = ?",
            )
            .bind(source_kind)
            .bind(build_type.as_str())
            .bind(&image)
            .bind(&git_url)
            .bind(&git_branch)
            .bind(&dockerfile)
            .bind(&compose_path)
            .bind(&svc.compose_service)
            .bind(port)
            .bind(mem_max_mb)
            .bind(mem_high_mb)
            .bind(cpu_millis)
            .bind(&health_path)
            .bind(health_grace)
            .bind(&svc.framework)
            .bind(&service_kind)
            .bind(&svc.build)
            .bind(&svc.start)
            .bind(&svc.release)
            .bind(&svc.from)
            .bind(sleep_secs)
            .bind(&static_json)
            .bind(&build_env_json)
            .bind(&runtime_json)
            .bind(mark_config_restart)
            .bind(&now_ts)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            (id.clone(), running_non_static)
        } else {
            let id = new_id();
            let slug = slugify(svc_name);
            let webhook_secret = state
                .vault
                .encrypt(&random_token(24))
                .map_err(ApiError::Internal)?;
            sqlx::query(
                "INSERT INTO apps (
                    id, org_id, project_id, name, slug, source_kind, build_type, image, git_url, git_branch,
                    dockerfile_path, compose_path, compose_service, port, memory_mb, memory_high_mb, cpu_millis,
                    health_path, health_grace_secs, webhook_secret, status,
                    framework, service_kind, build_cmd, start_cmd, release_cmd, from_service,
                    sleep_after_secs, static_config_json, build_env_json, runtime_opts_json,
                    created_at, updated_at
                 ) VALUES (
                    ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
                    ?, ?, ?, ?, ?, ?, ?,
                    ?, ?, ?, 'idle',
                    ?, ?, ?, ?, ?, ?,
                    ?, ?, ?, ?,
                    ?, ?
                 )",
            )
            .bind(&id)
            .bind(&auth.org_id)
            .bind(project_id)
            .bind(svc_name)
            .bind(&slug)
            .bind(source_kind)
            .bind(build_type.as_str())
            .bind(&image)
            .bind(&git_url)
            .bind(&git_branch)
            .bind(&dockerfile)
            .bind(&compose_path)
            .bind(&svc.compose_service)
            .bind(port)
            .bind(mem_max_mb)
            .bind(mem_high_mb)
            .bind(cpu_millis)
            .bind(&health_path)
            .bind(health_grace)
            .bind(&webhook_secret)
            .bind(&svc.framework)
            .bind(&service_kind)
            .bind(&svc.build)
            .bind(&svc.start)
            .bind(&svc.release)
            .bind(&svc.from)
            .bind(sleep_secs)
            .bind(&static_json)
            .bind(&build_env_json)
            .bind(&runtime_json)
            .bind(&now_ts)
            .bind(&now_ts)
            .execute(&mut *tx)
            .await?;
            (id, false)
        };

        let desired = runtimes.get(svc_name);
        let bound: Option<(String, i64)> =
            sqlx::query_as("SELECT server_id, generation FROM app_run_placement WHERE app_id=?")
                .bind(&app_id)
                .fetch_optional(&mut *tx)
                .await?;
        if bound.as_ref().map(|(id, _)| id) != desired {
            let old = head
                .spec
                .services
                .get(svc_name)
                .and_then(|s| s.placement.as_ref())
                .and_then(|p| p.run.as_ref());
            let new = svc.placement.as_ref().and_then(|p| p.run.as_ref());
            if old == new || old.is_some() != bound.is_some() {
                return Err(ApiError::Conflict(
                    "runtime binding changed, create a new plan".into(),
                ));
            }
            // Recheck under the revision transaction. Never move a volume or a
            // preview implicitly, or forget containers left on a disconnected host.
            let unsafe_move: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM apps WHERE id=?1 AND status NOT IN ('idle','stopped'))
                 OR EXISTS(SELECT 1 FROM deployments WHERE app_id=?1 AND status IN ('queued','building','deploying'))
                 OR EXISTS(SELECT 1 FROM machine_releases WHERE app_id=?1 AND evacuated=0)
                 OR EXISTS(SELECT 1 FROM apps WHERE parent_app_id=?1)
                 OR EXISTS(SELECT 1 FROM app_volumes WHERE app_id=?1)
                 OR EXISTS(SELECT 1 FROM app_image_volumes WHERE app_id=?1)",
            )
            .bind(&app_id)
            .fetch_one(&mut *tx)
            .await?;
            if existing_by_name.contains_key(svc_name) && unsafe_move {
                return Err(ApiError::Conflict(format!(
                    "stop {svc_name} with the original machine connected and remove previews before moving it. Volumes cannot be moved automatically"
                )));
            }
            sqlx::query("DELETE FROM app_run_placement WHERE app_id=?")
                .bind(&app_id)
                .execute(&mut *tx)
                .await?;
            if let Some(runtime_id) = desired {
                sqlx::query(
                    "INSERT INTO app_run_placement(app_id,server_id,generation) VALUES (?,?,?)",
                )
                .bind(&app_id)
                .bind(runtime_id)
                .bind(bound.map_or(0, |(_, generation)| generation))
                .execute(&mut *tx)
                .await?;
            }
        }
        let builder = svc.placement.as_ref().and_then(|p| p.build.as_deref());
        let old_builder = head
            .spec
            .services
            .get(svc_name)
            .and_then(|s| s.placement.as_ref())
            .and_then(|p| p.build.as_deref());
        if builder != old_builder {
            sqlx::query("DELETE FROM app_build_placement WHERE app_id = ?")
                .bind(&app_id)
                .execute(&mut *tx)
                .await?;
            if let Some(name) = builder {
                let inserted = sqlx::query(
                    "INSERT INTO app_build_placement (app_id, server_id)
                     SELECT ?, s.id FROM servers s
                     JOIN machine_state m ON m.server_id = s.id
                     JOIN machine_grants g ON g.server_id = s.id AND g.project_id = ?
                     WHERE s.org_id = ? AND s.name = ? AND s.id = ? AND s.kind = 'remote'
                       AND m.lifecycle = 'ready' AND m.can_build = 1",
                )
                .bind(&app_id)
                .bind(project_id)
                .bind(&auth.org_id)
                .bind(name)
                .bind(builders.get(svc_name))
                .execute(&mut *tx)
                .await?;
                if inserted.rows_affected() != 1 {
                    return Err(ApiError::Conflict(format!(
                        "builder {name} is unavailable to this project"
                    )));
                }
            }
        }
        if let Some((run, step)) = migration {
            // Pin the ID in the same transaction as creation. A restart must
            // never infer ownership from a reused name.
            sqlx::query(
                "INSERT INTO migration_checkpoints
                (run_id, step_key, observed_ref, observed_digest, at) VALUES (?, ?, ?, ?, ?)",
            )
            .bind(run)
            .bind(step)
            .bind(&app_id)
            .bind(&new_hash)
            .bind(&now_ts)
            .execute(&mut *tx)
            .await?;
        }

        // Sync root domains (`port IS NULL AND path = '/'`) for this service, preserving
        // custom TLS/access attributes on retained hosts and leaving custom-port/subpath routes intact.
        let existing_doms: Vec<String> = sqlx::query_scalar(
            "SELECT host FROM domains WHERE app_id = ? AND port IS NULL AND path = '/'",
        )
        .bind(&app_id)
        .fetch_all(&mut *tx)
        .await?;
        let desired_doms: Vec<String> = svc
            .domains
            .iter()
            .map(|h| crate::routes::apps::validate_host(h))
            .collect::<ApiResult<Vec<_>>>()?;
        let desired_set: BTreeSet<&str> = desired_doms.iter().map(String::as_str).collect();
        for old_h in &existing_doms {
            if !desired_set.contains(old_h.to_ascii_lowercase().as_str()) {
                sqlx::query(
                    "DELETE FROM domains WHERE app_id = ? AND lower(host) = lower(?) AND port IS NULL AND path = '/'",
                )
                .bind(&app_id)
                .bind(old_h)
                .execute(&mut *tx)
                .await?;
            }
        }
        for new_h in &desired_doms {
            if !existing_doms.iter().any(|e| e.eq_ignore_ascii_case(new_h)) {
                let inserted = sqlx::query(
                    "INSERT INTO domains (id, org_id, app_id, host, tls_mode, access, path, created_at)
                     VALUES (?, ?, ?, ?, ?, 'public', '/', ?)",
                )
                .bind(new_id())
                .bind(&auth.org_id)
                .bind(&app_id)
                .bind(new_h)
                .bind(if private { "off" } else { "auto" })
                .bind(&now_ts)
                .execute(&mut *tx)
                .await;
                match inserted.map_err(ApiError::from) {
                    Ok(_) => {}
                    Err(ApiError::Conflict(_)) => {
                        return Err(ApiError::Conflict(format!(
                            "{new_h} is already routed to an app"
                        )));
                    }
                    Err(e) => return Err(e),
                }
            }
        }

        // Sync env vars (preserving vault: and ${...} references encrypted at rest,
        // and keeping app-local secrets that are intentionally omitted from hoplet.toml).
        let desired_keys: BTreeSet<&str> = svc.env.keys().map(String::as_str).collect();
        let existing_env: Vec<(String, String, i64)> =
            sqlx::query_as("SELECT key, value_enc, is_secret FROM env_vars WHERE app_id = ?")
                .bind(&app_id)
                .fetch_all(&mut *tx)
                .await?;
        for (ek, enc, is_sec) in &existing_env {
            if !desired_keys.contains(ek.as_str()) {
                let is_app_local_secret = *is_sec != 0
                    && state
                        .vault
                        .decrypt(enc)
                        .map(|p| !hoplet_config::is_pure_reference_value(&p))
                        .unwrap_or(true);
                if is_app_local_secret {
                    continue;
                }
                sqlx::query("DELETE FROM env_vars WHERE app_id = ? AND key = ?")
                    .bind(&app_id)
                    .bind(ek)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        for (k, v) in &svc.env {
            let trimmed = v.trim();
            let is_sec = i64::from(trimmed.starts_with("vault:"));
            let store_val = if is_sec != 0 { trimmed } else { v.as_str() };
            let enc = state.vault.encrypt(store_val).map_err(ApiError::Internal)?;
            sqlx::query(
                "INSERT INTO env_vars (id, org_id, app_id, key, value_enc, is_secret, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(app_id, key) DO UPDATE SET
                    value_enc = excluded.value_enc,
                    is_secret = excluded.is_secret,
                    updated_at = excluded.updated_at",
            )
            .bind(new_id())
            .bind(&auth.org_id)
            .bind(&app_id)
            .bind(k)
            .bind(&enc)
            .bind(is_sec)
            .bind(&now_ts)
            .execute(&mut *tx)
            .await?;
        }

        if desired.is_some() && existing_by_name.contains_key(svc_name) {
            let paths: Vec<String> =
                sqlx::query_scalar("SELECT mount_path FROM app_volumes WHERE app_id=?")
                    .bind(&app_id)
                    .fetch_all(&mut *tx)
                    .await?;
            if paths.iter().any(|path| !svc.volumes.contains(path)) {
                return Err(ApiError::Conflict(
                    "remote volume removal requires a separate data migration".into(),
                ));
            }
        }
        // Sync volumes.
        sqlx::query("DELETE FROM app_volumes WHERE app_id = ?")
            .bind(&app_id)
            .execute(&mut *tx)
            .await?;
        for vol in &svc.volumes {
            let (vol_name, mount_path, kind, read_only) = parse_volume_spec(&app_id, vol);
            sqlx::query(
                "INSERT INTO app_volumes (id, app_id, mount_path, name, kind, read_only, owned, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(new_id())
            .bind(&app_id)
            .bind(&mount_path)
            .bind(&vol_name)
            .bind(kind)
            .bind(i64::from(read_only))
            .bind(i64::from(kind == "volume"))
            .bind(&now_ts)
            .execute(&mut *tx)
            .await?;
        }

        created_or_changed_apps.push((
            app_id,
            svc_name.clone(),
            (changed || plan.rebuild_services.contains(svc_name)) && can_auto_deploy,
            changed && !can_auto_deploy && was_running_non_static,
        ));
    }

    // 2. Collect removed services so their containers are retired after commit.
    let mut removed_app_ids = Vec::new();
    for (old_name, (old_id, _, _)) in &existing_by_name {
        if !plan.spec.services.contains_key(old_name) {
            if private {
                // Repeat the usage check under the write transaction. Foreign-key
                // cascades must never remove a deployment or user data racing rollback.
                let expected_host = head
                    .spec
                    .services
                    .get(old_name)
                    .and_then(|svc| svc.domains.first());
                let used: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM apps WHERE id = ?1 AND
                       (auto_deploy <> 0 OR status <> 'idle' OR current_deployment_id IS NOT NULL
                        OR updated_at <> created_at))
                       OR EXISTS(SELECT 1 FROM deployments WHERE app_id = ?1)
                       OR EXISTS(SELECT 1 FROM env_vars WHERE app_id = ?1)
                       OR EXISTS(SELECT 1 FROM app_volumes WHERE app_id = ?1)
                       OR EXISTS(SELECT 1 FROM domains WHERE app_id = ?1 AND
                          (host IS NOT ?2 OR tls_mode <> 'off' OR access <> 'public'
                           OR path <> '/' OR port IS NOT NULL OR container_port IS NOT NULL))",
                )
                .bind(old_id)
                .bind(expected_host)
                .fetch_one(&mut *tx)
                .await?;
                if used {
                    return Err(ApiError::Conflict("draft in use".into()));
                }
            }
            sqlx::query("DELETE FROM apps WHERE id = ?")
                .bind(old_id)
                .execute(&mut *tx)
                .await?;
            removed_app_ids.push(old_id.clone());
        }
    }

    // 2b. Reconcile `[databases.*]` rows inside `tx` and record engine operations for post-commit.
    let existing_db_rows = sqlx::query(
        "SELECT id, name, slug, engine, version, volume, memory_mb, status, busy_op
           FROM databases WHERE project_id = ? AND preview_app_id IS NULL",
    )
    .bind(project_id)
    .fetch_all(&mut *tx)
    .await?;
    struct ExistingDbRow {
        id: String,
        engine: String,
        version: String,
        volume: String,
        memory_mb: Option<i64>,
        status: String,
        busy_op: Option<String>,
    }
    let existing_dbs: BTreeMap<String, ExistingDbRow> = existing_db_rows
        .into_iter()
        .map(|r| {
            let name: String = r.get("name");
            (
                name,
                ExistingDbRow {
                    id: r.get("id"),
                    engine: r.get("engine"),
                    version: r.get("version"),
                    volume: r.get("volume"),
                    memory_mb: r.try_get("memory_mb").ok().flatten(),
                    status: r.get("status"),
                    busy_op: r.try_get("busy_op").ok().flatten(),
                },
            )
        })
        .collect();

    let mut dbs_to_provision: Vec<String> = Vec::new();
    let mut removed_dbs: Vec<(String, String)> = Vec::new();

    for (db_name, db_spec) in &plan.spec.databases {
        let eng_spec = crate::databases::engine_spec(db_spec.engine);
        let version = match db_spec
            .version
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            None => eng_spec.versions[0],
            Some(v) => eng_spec
                .versions
                .iter()
                .copied()
                .find(|offered| *offered == v)
                .ok_or_else(|| {
                    ApiError::validation(format!(
                        "{} {v} is not offered. Choose one of: {}",
                        eng_spec.label,
                        eng_spec.versions.join(", ")
                    ))
                })?,
        };
        let mem_max_mb = db_spec
            .memory
            .as_ref()
            .and_then(|m| m.max_bytes)
            .map(|b| i64::from(bytes_to_mb(b)));

        if let Some(ex) = existing_dbs.get(db_name) {
            if ex.engine != db_spec.engine.as_str() {
                return Err(ApiError::validation(format!(
                    "cannot change database `{db_name}` engine from {} to {} in place",
                    ex.engine,
                    db_spec.engine.as_str()
                )));
            }
            if ex.version != version || ex.memory_mb != mem_max_mb {
                if ex.busy_op.is_some() || ex.status == "creating" {
                    return Err(ApiError::Conflict(format!(
                        "database `{db_name}` is currently busy; retry after it finishes"
                    )));
                }
                let next_status = if ex.status == "stopped" {
                    "stopped"
                } else {
                    "creating"
                };
                sqlx::query(
                    "UPDATE databases SET version = ?, memory_mb = ?, status = ?, error = NULL WHERE id = ?",
                )
                .bind(version)
                .bind(mem_max_mb)
                .bind(next_status)
                .bind(&ex.id)
                .execute(&mut *tx)
                .await?;
                if next_status == "creating" {
                    dbs_to_provision.push(ex.id.clone());
                }
            }
        } else {
            let slug = slugify(db_name);
            let id = new_id();
            let (username, db_ident) = crate::databases::identifiers(db_spec.engine, &slug);
            let password_enc = state
                .vault
                .encrypt(&crate::databases::new_password())
                .map_err(ApiError::Internal)?;
            let volume = crate::databases::volume_name(&id);
            sqlx::query(
                "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                        db_name, username, password_enc, memory_mb, status, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'creating', ?)",
            )
            .bind(&id)
            .bind(&auth.org_id)
            .bind(project_id)
            .bind(db_name)
            .bind(&slug)
            .bind(db_spec.engine.as_str())
            .bind(version)
            .bind(&volume)
            .bind(&db_ident)
            .bind(&username)
            .bind(&password_enc)
            .bind(mem_max_mb)
            .bind(&now_ts)
            .execute(&mut *tx)
            .await?;
            dbs_to_provision.push(id);
        }
    }

    for (old_name, ex) in &existing_dbs {
        if !plan.spec.databases.contains_key(old_name) {
            if ex.busy_op.is_some() || ex.status == "creating" {
                return Err(ApiError::Conflict(format!(
                    "database `{old_name}` is still starting or busy; wait before removing it"
                )));
            }
            let running_backup: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM backups WHERE database_id = ? AND status = 'running'",
            )
            .bind(&ex.id)
            .fetch_one(&mut *tx)
            .await?;
            if running_backup > 0 {
                return Err(ApiError::Conflict(format!(
                    "database `{old_name}` has a backup running; wait before removing it"
                )));
            }
            sqlx::query("DELETE FROM databases WHERE id = ? AND org_id = ?")
                .bind(&ex.id)
                .bind(&auth.org_id)
                .execute(&mut *tx)
                .await?;
            removed_dbs.push((ex.id.clone(), ex.volume.clone()));
        }
    }

    // 3. Commit revision row + update project head + mark plan applied atomically.
    sqlx::query(
        "INSERT INTO spec_revisions
         (id, project_id, revision, hash, spec_json, source_text, origin, author_id, summary, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new_id())
    .bind(project_id)
    .bind(new_rev)
    .bind(&new_hash)
    .bind(serde_json::to_string(&plan.spec).map_err(|e| ApiError::Internal(e.into()))?)
    .bind(&patched_text)
    .bind(&plan.origin)
    .bind(&auth.user_id)
    .bind(&summary)
    .bind(&now_ts)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE projects SET spec_revision = ? WHERE id = ?")
        .bind(new_rev)
        .bind(project_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE spec_plans SET applied_at = ? WHERE id = ?")
        .bind(&now_ts)
        .bind(&plan.id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    if private {
        removed_app_ids.clear();
        created_or_changed_apps.clear();
    }

    // 4. Retire deleted service containers, reconcile databases, & sync proxy once.
    for old_id in removed_app_ids {
        if let Ok(cids) = state
            .runtime
            .list_by_label(deploy::LABEL_APP, &old_id)
            .await
        {
            for cid in cids {
                let _ = state.runtime.stop(&cid, 10).await;
                let _ = state.runtime.remove(&cid).await;
            }
        }
    }
    for (db_id, volume) in removed_dbs {
        if let Err(e) = crate::databases::destroy(state, &db_id, &volume).await {
            tracing::warn!(database = %db_id, error = %format!("{e:#}"), "failed to destroy removed spec database container/volume");
        }
        crate::backups::remove_all(state, &db_id).await;
    }
    for db_id in dbs_to_provision {
        tokio::spawn(crate::databases::provision(state.clone(), db_id));
    }
    if !private {
        let _ = proxy::sync(state).await;
    }

    // 5. Queue deployments for changed image/git/`from` services, and restart/flag changed local services.
    let mut deployment_ids = Vec::new();
    let mut manual_restart_services: Vec<String> = Vec::new();
    for (app_id, svc_name, needs_auto_deploy, needs_local_restart) in created_or_changed_apps {
        if needs_auto_deploy {
            if let Ok(dep_id) = deploy::enqueue(
                state,
                NewDeployment {
                    org_id: &auth.org_id,
                    app_id: &app_id,
                    trigger: "api",
                    created_by: Some(&auth.user_id),
                    image_ref: None,
                    image_id: None,
                    source_dir: None,
                    commit_sha: None,
                    commit_msg: Some(&format!("spec rev {new_rev}")),
                },
            )
            .await
            {
                deployment_ids.push(dep_id);
            }
        } else if needs_local_restart {
            let needs_rebuild = plan.rebuild_services.contains(&svc_name);
            let existing_image: Option<(Option<String>, Option<String>)> = if !needs_rebuild {
                sqlx::query_as(
                    "SELECT d.image_ref, d.image_id
                       FROM apps a
                       JOIN deployments d ON d.id = a.current_deployment_id
                      WHERE a.id = ? AND d.image_ref IS NOT NULL",
                )
                .bind(&app_id)
                .fetch_optional(&state.db)
                .await
                .ok()
                .flatten()
            } else {
                None
            };
            if let Some((Some(image_ref), image_id)) = existing_image {
                if let Ok(dep_id) = deploy::enqueue(
                    state,
                    NewDeployment {
                        org_id: &auth.org_id,
                        app_id: &app_id,
                        trigger: "api",
                        created_by: Some(&auth.user_id),
                        image_ref: Some(&image_ref),
                        image_id: image_id.as_deref(),
                        source_dir: None,
                        commit_sha: None,
                        commit_msg: Some(&format!("spec rev {new_rev} (config restart)")),
                    },
                )
                .await
                {
                    deployment_ids.push(dep_id);
                    continue;
                }
            }
            manual_restart_services.push(svc_name);
        }
    }

    let message = if manual_restart_services.is_empty() {
        None
    } else {
        Some(format!(
            "Local service(s) {} require a restart or `hoplet up` redeploy to apply updated runtime config.",
            manual_restart_services.join(", ")
        ))
    };

    if approve {
        let actor = crate::approvals::Actor::from_auth(auth)?;
        let decision = ApprovalDecisionKind::Approve;
        crate::approvals::announce(state, &actor, plan_id, decision);
    }

    auth.audit(
        state,
        "spec.apply",
        Some(project_id),
        Some(&format!("rev {new_rev} ({}) — {summary}", plan.origin)),
    )
    .await?;

    state.events.publish(
        &auth.org_id,
        "spec.applied",
        format!("Applied rev {new_rev} ({})", plan.origin),
        Some(summary),
        None,
        Some(plan.id.clone()),
        Some("applied".into()),
    );

    Ok(SpecApplyResult {
        approval_url: None,
        status: "applied".into(),
        plan_id: plan.id,
        revision: Some(new_rev),
        spec_hash: Some(new_hash),
        deployment_ids,
        message,
        failed_phase: None,
    })
}

/// Compute local, remote, and live runtime drift for a project (`GET /api/v1/projects/{id}/drift`).
pub async fn get_drift(
    state: &AppState,
    org_id: &str,
    project_id: &str,
    base_revision: Option<i64>,
) -> ApiResult<DriftReport> {
    let head = get_head(state, org_id, project_id).await?;

    let remote_drift = match base_revision {
        Some(base_rev) if base_rev > 0 && base_rev < head.revision => {
            if let Some(base_spec) = load_revision_spec(state, project_id, base_rev).await? {
                diff(&base_spec, &head.spec)
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };

    // Runtime drift: compare DB head against live container engine & static files on disk.
    let mut runtime_drift = Vec::new();
    let app_rows = sqlx::query(
        "SELECT a.id, a.name, a.status, a.service_kind, a.sleeping, a.static_root,
                a.secrets_restart_needed, a.config_restart_needed, d.container_id, d.host_port
           FROM apps a
           LEFT JOIN deployments d ON d.id = a.current_deployment_id
          WHERE a.project_id = ? AND a.parent_app_id IS NULL",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;

    for r in app_rows {
        let name: String = r.get("name");
        let status: String = r.get("status");
        let kind: String = r.get("service_kind");
        let sleeping = r.get::<i64, _>("sleeping") != 0;
        let secrets_dirty = r.get::<i64, _>("secrets_restart_needed") != 0;
        let config_dirty = r.try_get::<i64, _>("config_restart_needed").unwrap_or(0) != 0;

        if secrets_dirty {
            runtime_drift.push(RuntimeDriftItem {
                service: name.clone(),
                kind: "secrets_rotated".into(),
                expected: "restarted with latest vault secret version".into(),
                actual: "running with previous secret version".into(),
            });
        }
        if config_dirty {
            runtime_drift.push(RuntimeDriftItem {
                service: name.clone(),
                kind: "config_restart_needed".into(),
                expected: "restarted with latest spec config".into(),
                actual: "running with previous config".into(),
            });
        }

        if status != "running" {
            continue;
        }
        if crate::machines::remote::current(&state.db, r.get::<&str, _>("id"))
            .await?
            .is_some()
        {
            // Reconciliation monitors the release. Local files and ports do not describe it.
            continue;
        }
        if kind == "static" {
            let root: Option<String> = r.get("static_root");
            let ok = root
                .as_deref()
                .is_some_and(|p| std::path::Path::new(p).exists());
            if !ok {
                runtime_drift.push(RuntimeDriftItem {
                    service: name,
                    kind: "static_missing".into(),
                    expected: "static release on disk".into(),
                    actual: "missing".into(),
                });
            }
            continue;
        }
        if sleeping {
            continue;
        }
        if let Some(cid) = r.get::<Option<String>, _>("container_id") {
            match state.runtime.health(&cid).await {
                Ok(None) => runtime_drift.push(RuntimeDriftItem {
                    service: name,
                    kind: "container_missing".into(),
                    expected: "running".into(),
                    actual: "missing".into(),
                }),
                Ok(Some(h)) if !matches!(h.state, ContainerState::Running) => {
                    runtime_drift.push(RuntimeDriftItem {
                        service: name,
                        kind: "container_stopped".into(),
                        expected: "running".into(),
                        actual: format_container_state(&h.state),
                    });
                }
                Ok(Some(h)) => {
                    let stored_port = r
                        .get::<Option<i64>, _>("host_port")
                        .and_then(|p| u16::try_from(p).ok());
                    if h.host_port.is_some() && h.host_port != stored_port {
                        runtime_drift.push(RuntimeDriftItem {
                            service: name,
                            kind: "port_mismatch".into(),
                            expected: stored_port
                                .map(|p| p.to_string())
                                .unwrap_or_else(|| "none".into()),
                            actual: h
                                .host_port
                                .map(|p| p.to_string())
                                .unwrap_or_else(|| "none".into()),
                        });
                    }
                }
                Err(e) => runtime_drift.push(RuntimeDriftItem {
                    service: name,
                    kind: "runtime_unavailable".into(),
                    expected: "container engine reachable".into(),
                    actual: format!("runtime check failed: {e}"),
                }),
            }
        }
    }

    let in_sync = remote_drift.is_empty() && runtime_drift.is_empty();
    Ok(DriftReport {
        project_id: project_id.to_string(),
        head_revision: head.revision,
        head_hash: head.hash,
        base_revision,
        local_drift: Vec::new(),
        remote_drift,
        runtime_drift,
        conflict: None,
        in_sync,
    })
}

fn parse_volume_spec(app_id: &str, raw: &str) -> (String, String, &'static str, bool) {
    let parts: Vec<&str> = raw.split(':').collect();
    match parts.as_slice() {
        [mount] => {
            let clean = mount.trim();
            let slug = slugify(clean);
            let name = format!(
                "hoplet-vol-{}-{}",
                &app_id[app_id.len().saturating_sub(8)..],
                slug
            );
            (name, clean.to_string(), "volume", false)
        }
        [src, dst] => {
            let kind = if src.starts_with('/') {
                "bind"
            } else {
                "volume"
            };
            (src.trim().to_string(), dst.trim().to_string(), kind, false)
        }
        [src, dst, opts] => {
            let kind = if src.starts_with('/') {
                "bind"
            } else {
                "volume"
            };
            let ro = opts.split(',').any(|o| o.trim() == "ro");
            (src.trim().to_string(), dst.trim().to_string(), kind, ro)
        }
        _ => (raw.to_string(), raw.to_string(), "volume", false),
    }
}

fn extract_proposed_spec(
    spec: Option<&ProjectSpec>,
    toml_text: Option<&str>,
    patch: Option<&[hoplet_api::SpecPatchOp]>,
    head: &ProjectSpec,
) -> ApiResult<ProjectSpec> {
    if let Some(s) = spec {
        return Ok(normalize(s));
    }
    if let Some(text) = toml_text {
        let parsed = parse_toml(text).map_err(|e| ApiError::validation(e.to_string()))?;
        return Ok(normalize(&parsed.spec));
    }
    if let Some(ops) = patch {
        return apply_patch_ops(head, ops).map_err(|e| ApiError::validation(e.to_string()));
    }
    Err(ApiError::validation(
        "provide `spec`, `toml`, or `patch` in the request",
    ))
}

async fn load_revision_spec(
    state: &AppState,
    project_id: &str,
    revision: i64,
) -> ApiResult<Option<ProjectSpec>> {
    let raw: Option<String> = sqlx::query_scalar(
        "SELECT spec_json FROM spec_revisions WHERE project_id = ? AND revision = ?",
    )
    .bind(project_id)
    .bind(revision)
    .fetch_optional(&state.db)
    .await?;
    raw.map(|s| serde_json::from_str(&s).map_err(|e| ApiError::Internal(e.into())))
        .transpose()
}

async fn find_spec_by_hash(
    state: &AppState,
    project_id: &str,
    hash: &str,
) -> ApiResult<Option<ProjectSpec>> {
    let raw: Option<String> = sqlx::query_scalar(
        "SELECT spec_json FROM spec_revisions WHERE project_id = ? AND hash = ? ORDER BY revision DESC LIMIT 1",
    )
    .bind(project_id)
    .bind(hash)
    .fetch_optional(&state.db)
    .await?;
    raw.map(|s| serde_json::from_str(&s).map_err(|e| ApiError::Internal(e.into())))
        .transpose()
}

async fn latest_conflict_origin(
    state: &AppState,
    project_id: &str,
    revision: i64,
) -> ApiResult<Option<ConflictOrigin>> {
    let row = sqlx::query(
        "SELECT r.origin, r.revision, r.created_at, u.name AS author_name
           FROM spec_revisions r
           LEFT JOIN users u ON u.id = r.author_id
          WHERE r.project_id = ? AND r.revision = ?",
    )
    .bind(project_id)
    .bind(revision)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.map(|r| ConflictOrigin {
        origin: r.get("origin"),
        author: r.get("author_name"),
        revision: r.get("revision"),
        at: r.get("created_at"),
    }))
}

fn plan_from_row(r: &sqlx::sqlite::SqliteRow) -> ApiResult<SpecPlan> {
    let spec: ProjectSpec = serde_json::from_str(&r.get::<String, _>("spec_json"))
        .map_err(|e| ApiError::Internal(e.into()))?;
    let changes: Vec<SpecChange> = serde_json::from_str(&r.get::<String, _>("ops_json"))
        .map_err(|e| ApiError::Internal(e.into()))?;
    let budget: hoplet_api::BudgetReport = serde_json::from_str(&r.get::<String, _>("budget_json"))
        .map_err(|e| ApiError::Internal(e.into()))?;
    let validation_issues: Vec<PlanValidationIssue> =
        serde_json::from_str(&r.get::<String, _>("validation_json"))
            .map_err(|e| ApiError::Internal(e.into()))?;
    let mut warnings = budget.warnings.clone();
    let mut errors = budget.errors.clone();
    for iss in &validation_issues {
        if iss.severity == "error" {
            errors.push(format!("{}: {}", iss.path, iss.message));
        } else {
            warnings.push(format!("{}: {}", iss.path, iss.message));
        }
    }
    let destructive_ops: Vec<String> = r
        .try_get::<String, _>("destructive_ops_json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let rebuild_services: Vec<String> = r
        .try_get::<String, _>("rebuild_services_json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let head_rev: i64 = r.get("head_revision");
    Ok(SpecPlan {
        id: r.get("id"),
        project_id: r.get("project_id"),
        base_revision: r.get("base_revision"),
        head_revision: head_rev,
        target_revision: if changes.is_empty() && rebuild_services.is_empty() {
            head_rev
        } else {
            head_rev + 1
        },
        spec_hash: spec_hash(&spec),
        spec,
        changes,
        rebuild_services,
        budget,
        validation_issues,
        warnings,
        errors,
        requires_approval: r.get::<i64, _>("requires_approval") != 0,
        destructive_ops,
        approval_status: r.get("approval_status"),
        rendered_diff: r.get("rendered_diff"),
        origin: r.get("origin"),
        created_by: r.get("created_by"),
        created_at: r.get("created_at"),
        expires_at: r.get("expires_at"),
        approval_url: None,
    })
}

fn format_container_state(state: &ContainerState) -> String {
    match state {
        ContainerState::Running => "running".into(),
        ContainerState::Exited(Some(code)) => format!("exited (code {code})"),
        ContainerState::Exited(None) => "exited".into(),
        ContainerState::Missing => "missing".into(),
        ContainerState::Other(s) => s.to_ascii_lowercase(),
    }
}

async fn validate_spec_domains_and_sleep(
    state: &AppState,
    project_id: &str,
    spec: &ProjectSpec,
) -> ApiResult<Vec<PlanValidationIssue>> {
    let mut issues = Vec::new();
    let existing_apps: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM apps WHERE project_id = ? AND parent_app_id IS NULL")
            .bind(project_id)
            .fetch_all(&state.db)
            .await?;
    let existing_by_name: BTreeMap<String, String> = existing_apps
        .into_iter()
        .map(|(id, name)| (name, id))
        .collect();
    let dash = proxy::dashboard_domain(&state.db).await?;
    let mut seen_hosts: BTreeMap<String, String> = BTreeMap::new();

    for (svc_name, svc) in &spec.services {
        let build_type = svc.build_type.unwrap_or(
            if svc.kind == Some(ServiceKind::Static) || svc.static_site.is_some() {
                hoplet_api::BuildType::Spa
            } else if svc.compose_path.is_some() {
                hoplet_api::BuildType::Compose
            } else {
                hoplet_api::BuildType::Auto
            },
        );
        if build_type == hoplet_api::BuildType::Compose
            && svc.sleep_after_secs.is_some_and(|s| s > 0)
        {
            issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: format!("services.{svc_name}.sleep_after_secs"),
                message: "idle sleep is not supported for Docker Compose stacks".into(),
                fix_hint: Some("remove `sleep_after` on Compose services".into()),
            });
        }

        let current_app_id = existing_by_name.get(svc_name).map(String::as_str);
        for raw_host in &svc.domains {
            let field_path = format!("services.{svc_name}.domains");
            let host = match crate::routes::apps::validate_host(raw_host) {
                Ok(h) => h,
                Err(ApiError::Validation(msg)) => {
                    issues.push(PlanValidationIssue {
                        severity: "error".into(),
                        path: field_path,
                        message: format!("invalid domain `{raw_host}`: {msg}"),
                        fix_hint: None,
                    });
                    continue;
                }
                Err(e) => return Err(e),
            };
            if let Some(prev_svc) = seen_hosts.get(&host) {
                if prev_svc != svc_name {
                    issues.push(PlanValidationIssue {
                        severity: "error".into(),
                        path: field_path,
                        message: format!(
                            "`{host}` is listed on both `{prev_svc}` and `{svc_name}`"
                        ),
                        fix_hint: None,
                    });
                }
                continue;
            }
            seen_hosts.insert(host.clone(), svc_name.clone());

            if dash
                .as_ref()
                .is_some_and(|d| d.host.eq_ignore_ascii_case(&host))
            {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: field_path,
                    message: format!("`{host}` serves the Hoplet dashboard; pick another domain"),
                    fix_hint: None,
                });
                continue;
            }

            let owner_app_id: Option<String> = sqlx::query_scalar(
                "SELECT app_id FROM domains WHERE lower(host) = lower(?) AND port IS NULL AND path = '/' LIMIT 1",
            )
            .bind(&host)
            .fetch_optional(&state.db)
            .await?;

            if let Some(owner) = owner_app_id {
                if current_app_id != Some(owner.as_str()) {
                    issues.push(PlanValidationIssue {
                        severity: "error".into(),
                        path: field_path,
                        message: format!("`{host}` is already routed to another app"),
                        fix_hint: None,
                    });
                }
                // Already owned by this service: preserve existing TLS/access attributes.
                continue;
            }

            let candidate = hoplet_api::Domain {
                id: String::new(),
                host: host.clone(),
                tls_mode: hoplet_api::TlsMode::Auto,
                access: hoplet_api::Access::Public,
                port: None,
                path: "/".into(),
                strip_path: false,
                internal_path: None,
                container_port: None,
                service_name: None,
                proxy_warning: None,
                created_at: String::new(),
            };
            if let Err(ApiError::Validation(msg)) =
                crate::routes::apps::check_domain(state, &candidate).await
            {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: field_path,
                    message: format!("`{host}`: {msg}"),
                    fix_hint: None,
                });
            }
        }
    }

    Ok(issues)
}

async fn require_project(state: &AppState, org_id: &str, project_id: &str) -> ApiResult<()> {
    let found: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM projects WHERE id = ? AND org_id = ?")
            .bind(project_id)
            .bind(org_id)
            .fetch_optional(&state.db)
            .await?;
    found.map(|_| ()).ok_or(ApiError::NotFound("project"))
}

#[cfg(test)]
mod strategy_tests {
    use super::*;

    #[test]
    fn exact_rollback_requires_reference_and_matching_local_identity() {
        let svc = ServiceSpec {
            source: Some(ServiceSourceSpec::Image {
                image: "web:latest".into(),
            }),
            ..Default::default()
        };
        let tag = Some("web:latest");
        let id = Some("sha256:abc");
        assert!(rollback_hint(&svc, tag, id, id).contains("exact local"));
        for (pin, found) in [
            (None, None),
            (Some(""), Some("")),
            (id, None),
            (id, Some("sha256:def")),
        ] {
            assert!(rollback_hint(&svc, tag, pin, found).contains("Pull previous"));
            assert!(rollback_hint(&ServiceSpec::default(), tag, pin, found).contains("rebuild"));
        }
        for missing in [None, Some(" ")] {
            assert!(rollback_hint(&svc, missing, id, id).contains("no usable reference"));
        }
    }

    #[test]
    fn mixed_mounts_and_readiness() {
        let mut svc = ServiceSpec {
            volumes: vec!["cache:/cache:ro".into(), "/host:/assets:ro".into()],
            ..Default::default()
        };
        assert!(strategy(&svc, false, "").contains("Stateless switch"));
        assert!(strategy(&svc, true, "").contains("image volumes"));
        svc.health = Some(HealthSpec {
            path: Some("/ready".into()),
            grace_secs: Some(15),
        });
        for mount in ["/data", "cache:/data", "/host:/data:rw", "legacy:a:b:c"] {
            svc.volumes.push(mount.into());
            let preview = strategy(&svc, false, "verify tag");
            assert!(preview.contains("Stateful restart"));
            assert!(preview.contains("HTTP GET /ready twice"));
            assert!(preview.contains("verify tag"));
            svc.volumes.pop();
        }
    }

    #[test]
    fn compose_and_static_do_not_promise_image_rollback() {
        let mut svc = ServiceSpec {
            compose_path: Some("compose.yml".into()),
            volumes: vec!["/data".into()],
            ..Default::default()
        };
        let compose = strategy(&svc, false, "exact image");
        assert!(compose.contains("No stack rollback"));
        assert!(!compose.contains("exact image"));
        svc.build_type = Some(hoplet_api::BuildType::Spa);
        assert!(strategy(&svc, false, "exact image").contains("retained release"));
    }
}
