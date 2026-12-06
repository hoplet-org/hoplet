//! Single write path (`SpecService`), spec revision log, three-way merge,
//! transactional plan/apply, MCP approval policy, and runtime drift detection.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use rig_api::{
    BudgetSeverity, ConflictOrigin, DatabaseEngine, DatabaseSpec, DriftReport, HealthSpec,
    MemorySpec, PlanValidationIssue, ProjectSpec, RuntimeDriftItem, RuntimeOptionsSpec,
    ServiceKind, ServiceSourceSpec, ServiceSpec, SpecApplyRequest, SpecApplyResult, SpecChange,
    SpecHead, SpecMergeRequest, SpecMergeResponse, SpecPlan, SpecPlanRequest, SpecRevisionDetail,
    SpecRevisionSummary, StaticSiteSpec,
};
use rig_config::{
    Merge3Result, apply_patch_ops, canonical::extract_vault_refs, diff, merge3, normalize,
    parse_toml, patch_toml, render_diff, render_v2, resolve_conflicts, service_hashes, spec_hash,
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

const PLAN_TTL_SECS: i64 = 15 * 60;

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
    let projects: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, org_id FROM projects WHERE spec_revision IS NULL",
    )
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
                && !plain.starts_with("vault:")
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
        project: rig_api::ProjectMetaSpec {
            name: proj_name,
            server: None,
            node: None,
        },
        ..Default::default()
    };

    // Preserve previews/defaults/sync from previous head if one exists.
    if let Some(prev) = load_head_spec_optional(state, project_id).await? {
        spec.project.server = prev.project.server;
        spec.project.node = prev.project.node;
        spec.defaults = prev.defaults;
        spec.sync = prev.sync;
        spec.previews = prev.previews;
    }

    let app_rows = sqlx::query(
        "SELECT id, name, source_kind, build_type, image, git_url, git_branch, dockerfile_path,
                compose_path, compose_service,
                port, memory_mb, memory_high_mb, cpu_millis, health_path, health_grace_secs,
                framework, service_kind, build_cmd, start_cmd, release_cmd, from_service,
                sleep_after_secs, static_config_json, build_env_json, runtime_opts_json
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
            "SELECT host FROM domains WHERE app_id = ? ORDER BY host",
        )
        .bind(&app_id)
        .fetch_all(&state.db)
        .await?;

        let volumes: Vec<String> = sqlx::query_scalar(
            "SELECT CASE WHEN kind = 'bind' THEN name || ':' || mount_path ELSE mount_path END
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
                if is_sec != 0 && !plain.starts_with("vault:") && !plain.contains("${") {
                    // Never leak raw secret values into spec revisions / rig.toml!
                    env.insert(k.clone(), format!("vault:prod/{}", k.to_ascii_lowercase()));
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
        let bt = rig_api::BuildType::parse(r.get::<String, _>("build_type").as_str())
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
                build_type: (bt != rig_api::BuildType::Auto).then_some(bt),
                build: r.get("build_cmd"),
                start: r.get("start_cmd"),
                release: r.get("release_cmd"),
                dockerfile: (df != deploy::DEFAULT_DOCKERFILE && !df.is_empty()).then_some(df),
                compose_path: (bt == rig_api::BuildType::Compose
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
            },
        );
    }

    let db_rows = sqlx::query(
        "SELECT name, engine, version FROM databases WHERE project_id = ? ORDER BY name COLLATE NOCASE",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;
    for r in db_rows {
        let name: String = r.get("name");
        let eng_str: String = r.get("engine");
        if let Some(engine) = DatabaseEngine::parse(&eng_str) {
            spec.databases.insert(
                name,
                DatabaseSpec {
                    engine,
                    version: Some(r.get("version")),
                    memory: None,
                    backups: None,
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
            rig_config::diff::summarize_changes(&changes)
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
    Ok(1)
}

pub async fn load_head_spec_optional(
    state: &AppState,
    project_id: &str,
) -> Result<Option<ProjectSpec>> {
    Ok(load_head_raw(state, project_id).await?.map(|(_, _, s, _)| s))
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
            "SELECT id, project_id, revision, hash, origin, author_id, summary, created_at
               FROM spec_revisions
              WHERE project_id = ? AND hash = ?
              ORDER BY revision DESC LIMIT 50",
        )
        .bind(project_id)
        .bind(h)
        .fetch_all(&state.db)
        .await?
    } else if let Some(s) = since {
        sqlx::query(
            "SELECT id, project_id, revision, hash, origin, author_id, summary, created_at
               FROM spec_revisions
              WHERE project_id = ? AND revision > ?
              ORDER BY revision DESC LIMIT 100",
        )
        .bind(project_id)
        .bind(s)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query(
            "SELECT id, project_id, revision, hash, origin, author_id, summary, created_at
               FROM spec_revisions
              WHERE project_id = ?
              ORDER BY revision DESC LIMIT 100",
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
        "SELECT id, project_id, revision, hash, spec_json, source_text, origin, author_id, summary, created_at
           FROM spec_revisions
          WHERE project_id = ? AND revision = ?",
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
    let local_spec = extract_proposed_spec(req.spec.as_ref(), req.toml.as_deref(), None, &head.spec)?;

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

    let mut validation_issues = validate(&effective_spec);

    // Check that all `vault:<path>` references exist in `project_secrets`.
    let vault_refs = extract_vault_refs(&effective_spec);
    if !vault_refs.is_empty() {
        let existing_paths: BTreeSet<String> = sqlx::query_scalar(
            "SELECT path FROM project_secrets WHERE project_id = ?",
        )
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
                    fix_hint: Some(format!("run `rig secrets set {vault_path}`")),
                });
            }
        }
    }

    let changes = diff(&head.spec, &effective_spec);
    let budget_report = budget::compute_budget(
        state,
        &auth.org_id,
        Some(project_id),
        Some(&effective_spec),
    )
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
            destructive_ops.push(format!("remove stateful service `{svc_name}` (has volumes)"));
        }
    }

    let origin = req
        .origin
        .clone()
        .unwrap_or_else(|| "cli".into());

    // MCP approval policy enforcement.
    let mcp_policy = get_mcp_policy(state).await;
    if origin == "mcp" && mcp_policy == "deny" {
        return Err(ApiError::Forbidden(
            "MCP config applies are disabled by server policy (mcp_apply = deny)",
        ));
    }
    let requires_approval =
        !destructive_ops.is_empty() || (origin == "mcp" && mcp_policy == "approval");
    let approval_status = if requires_approval {
        "pending".to_string()
    } else {
        "not_required".to_string()
    };

    // Determine which services need rebuilds (changed source or build config).
    let mut rebuild_set: BTreeSet<String> = req.changed_sources.iter().cloned().collect();
    for ch in &changes {
        if let Some(rest) = ch.path.strip_prefix("services.")
            && let Some((svc_name, field)) = rest.split_once('.')
            && (matches!(
                field,
                "source" | "build" | "dockerfile" | "static.output" | "static.spa"
            ) || field.starts_with("build_env."))
            && effective_spec.services.contains_key(svc_name)
        {
            rebuild_set.insert(svc_name.to_string());
        }
    }
    let rebuild_services: Vec<String> = rebuild_set.into_iter().collect();

    let rendered_diff = render_diff(&changes);
    let plan_id = format!("pln_{}", new_id());
    let created_at = now();
    let expires_at = ts(chrono::Utc::now() + chrono::Duration::seconds(PLAN_TTL_SECS));
    let target_revision = if changes.is_empty() && rebuild_services.is_empty() {
        head.revision
    } else {
        head.revision + 1
    };

    sqlx::query(
        "INSERT INTO spec_plans (
            id, project_id, base_revision, head_revision, spec_json, ops_json,
            budget_json, validation_json, rendered_diff, requires_approval,
            approval_status, created_by, origin, created_at, expires_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
    .execute(&state.db)
    .await?;

    if requires_approval {
        state.events.publish(
            &auth.org_id,
            "spec.approval_needed",
            format!("Approval requested ({origin})"),
            Some(rig_config::diff::summarize_changes(&changes)),
            None,
            Some(plan_id.clone()),
            Some("pending".into()),
        );
    }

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
                approval_status, created_by, origin, created_at, expires_at
           FROM spec_plans
          WHERE project_id = ? AND applied_at IS NULL AND expires_at > ?
          ORDER BY created_at DESC LIMIT 30",
    )
    .bind(project_id)
    .bind(now())
    .fetch_all(&state.db)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(plan_from_row(&r)?);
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
    let status = if approve { "approved" } else { "rejected" };
    let n = sqlx::query(
        "UPDATE spec_plans
            SET approval_status = ?, approved_by = ?, approved_at = ?
          WHERE id = ? AND project_id = ? AND applied_at IS NULL",
    )
    .bind(status)
    .bind(&auth.user_id)
    .bind(now())
    .bind(plan_id)
    .bind(project_id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("spec plan"));
    }
    let row = sqlx::query(
        "SELECT id, project_id, base_revision, head_revision, spec_json, ops_json,
                budget_json, validation_json, rendered_diff, requires_approval,
                approval_status, created_by, origin, created_at, expires_at
           FROM spec_plans WHERE id = ?",
    )
    .bind(plan_id)
    .fetch_one(&state.db)
    .await?;
    let plan = plan_from_row(&row)?;
    auth.audit(
        state,
        if approve {
            "spec.plan_approve"
        } else {
            "spec.plan_reject"
        },
        Some(plan_id),
        Some(project_id),
    )
    .await?;
    Ok(plan)
}

/// Transactionally apply a planned spec revision (`POST /api/v1/projects/{id}/spec/apply`).
pub async fn apply_plan<M: crate::auth::MinRole>(
    state: &AppState,
    auth: &Auth<M>,
    project_id: &str,
    req: &SpecApplyRequest,
) -> ApiResult<SpecApplyResult> {
    require_project(state, &auth.org_id, project_id).await?;
    let head = get_head(state, &auth.org_id, project_id).await?;

    let row = sqlx::query(
        "SELECT id, project_id, base_revision, head_revision, spec_json, ops_json,
                budget_json, validation_json, rendered_diff, requires_approval,
                approval_status, created_by, origin, created_at, expires_at, applied_at
           FROM spec_plans WHERE id = ? AND project_id = ?",
    )
    .bind(&req.plan_id)
    .bind(project_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("spec plan"))?;

    if row.get::<Option<String>, _>("applied_at").is_some() {
        return Err(ApiError::Conflict("this plan has already been applied".into()));
    }
    let expires_at: String = row.get("expires_at");
    if expires_at < now() {
        return Err(ApiError::Conflict(
            "this plan has expired (TTL 15m); run plan again".into(),
        ));
    }

    let plan = plan_from_row(&row)?;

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
    if req.expected_head != head.revision || plan.head_revision != head.revision {
        return Err(ApiError::Conflict(format!(
            "stale head revision: expected {}, server head is {}; re-plan before applying",
            req.expected_head, head.revision
        )));
    }

    // Budget & validation gates.
    if plan.budget.status == BudgetSeverity::Error || !plan.errors.is_empty() {
        return Err(ApiError::validation(format!(
            "plan has blocking errors and cannot be applied: {}",
            plan.errors.join("; ")
        )));
    }
    if plan.budget.status == BudgetSeverity::Warning && !req.acknowledge_warnings {
        return Err(ApiError::validation(
            "plan has RAM overcommit warnings; pass acknowledge_warnings: true to proceed",
        ));
    }

    // Approval gate.
    if plan.approval_status == "rejected" {
        return Err(ApiError::Forbidden("this plan was rejected"));
    }
    if plan.requires_approval && plan.approval_status != "approved" {
        return Ok(SpecApplyResult {
            status: "pending_approval".into(),
            plan_id: plan.id,
            revision: None,
            spec_hash: Some(plan.spec_hash),
            deployment_ids: Vec::new(),
            message: Some(
                "Plan requires human approval in Rig Desktop or the web dashboard before applying."
                    .into(),
            ),
            failed_phase: None,
        });
    }

    // ---- Transactional DB mutation + revision commit
    let now_ts = now();
    let new_rev = head.revision + 1;
    let new_hash = spec_hash(&plan.spec);
    let summary = rig_config::diff::summarize_changes(&plan.changes);
    let prev_text = head.source_text.as_deref();
    let patched_text = prev_text
        .and_then(|src| patch_toml(src, &plan.changes, Some(&plan.origin)).ok())
        .unwrap_or_else(|| render_v2(&plan.spec));

    let mut tx = state.db.begin().await?;
    let mut created_or_changed_apps: Vec<(String, String, bool)> = Vec::new(); // (app_id, name, needs_deploy)

    // 1. Upsert services into `apps`, `domains`, `env_vars`, `app_volumes`.
    let existing_apps: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, name FROM apps WHERE project_id = ? AND parent_app_id IS NULL",
    )
    .bind(project_id)
    .fetch_all(&mut *tx)
    .await?;
    let existing_by_name: BTreeMap<String, String> = existing_apps
        .into_iter()
        .map(|(id, name)| (name, id))
        .collect();

    for (svc_name, svc) in &plan.spec.services {
        let (source_kind, image, git_url, git_branch) = match &svc.source {
            Some(ServiceSourceSpec::Image { image }) => ("image", Some(image.clone()), None, None),
            Some(ServiceSourceSpec::Git { url, branch }) => {
                ("git", None, Some(url.clone()), branch.clone())
            }
            _ => ("local", None, None, None),
        };
        let build_type = svc
            .build_type
            .unwrap_or(if svc.kind == Some(ServiceKind::Static) || svc.static_site.is_some() {
                rig_api::BuildType::Spa
            } else if svc.compose_path.is_some() {
                rig_api::BuildType::Compose
            } else {
                rig_api::BuildType::Auto
            });
        let service_kind = if build_type == rig_api::BuildType::Spa {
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
        let port = i64::from(svc.port.unwrap_or(if service_kind == "static" { 80 } else { 3000 }));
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

        let app_id = if let Some(id) = existing_by_name.get(svc_name) {
            sqlx::query(
                "UPDATE apps SET
                    source_kind = ?, build_type = ?, image = ?, git_url = ?, git_branch = ?,
                    dockerfile_path = ?, compose_path = ?, compose_service = ?, port = ?, memory_mb = ?, memory_high_mb = ?,
                    cpu_millis = ?, health_path = ?, health_grace_secs = ?,
                    framework = ?, service_kind = ?, build_cmd = ?, start_cmd = ?,
                    release_cmd = ?, from_service = ?, sleep_after_secs = ?,
                    static_config_json = ?, build_env_json = ?, runtime_opts_json = ?,
                    secrets_restart_needed = 0, updated_at = ?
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
            .bind(&now_ts)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            id.clone()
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
            id
        };

        // Sync domains for this service.
        let existing_doms: Vec<String> =
            sqlx::query_scalar("SELECT host FROM domains WHERE app_id = ?")
                .bind(&app_id)
                .fetch_all(&mut *tx)
                .await?;
        let desired_doms: BTreeSet<&str> = svc.domains.iter().map(String::as_str).collect();
        for old_h in &existing_doms {
            if !desired_doms.contains(old_h.as_str()) {
                sqlx::query("DELETE FROM domains WHERE app_id = ? AND host = ?")
                    .bind(&app_id)
                    .bind(old_h)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        for new_h in &svc.domains {
            if !existing_doms.iter().any(|e| e == new_h) {
                sqlx::query(
                    "INSERT OR IGNORE INTO domains (id, org_id, app_id, host, tls_mode, access, created_at)
                     VALUES (?, ?, ?, ?, 'auto', 'public', ?)",
                )
                .bind(new_id())
                .bind(&auth.org_id)
                .bind(&app_id)
                .bind(new_h)
                .bind(&now_ts)
                .execute(&mut *tx)
                .await?;
            }
        }

        // Sync env vars (preserving vault: and ${...} references encrypted at rest).
        let desired_keys: BTreeSet<&str> = svc.env.keys().map(String::as_str).collect();
        let existing_keys: Vec<String> =
            sqlx::query_scalar("SELECT key FROM env_vars WHERE app_id = ?")
                .bind(&app_id)
                .fetch_all(&mut *tx)
                .await?;
        for ek in &existing_keys {
            if !desired_keys.contains(ek.as_str()) {
                sqlx::query("DELETE FROM env_vars WHERE app_id = ? AND key = ?")
                    .bind(&app_id)
                    .bind(ek)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        for (k, v) in &svc.env {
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
            .bind(&auth.org_id)
            .bind(&app_id)
            .bind(k)
            .bind(&enc)
            .bind(is_sec)
            .bind(&now_ts)
            .execute(&mut *tx)
            .await?;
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

        let changed = head.spec.services.get(svc_name) != Some(svc);
        let can_auto_deploy = matches!(source_kind, "image" | "git") || svc.from.is_some();
        created_or_changed_apps.push((app_id, svc_name.clone(), changed && can_auto_deploy));
    }

    // 2. Collect removed services so their containers are retired after commit.
    let mut removed_app_ids = Vec::new();
    for (old_name, old_id) in &existing_by_name {
        if !plan.spec.services.contains_key(old_name) {
            sqlx::query("DELETE FROM apps WHERE id = ?")
                .bind(old_id)
                .execute(&mut *tx)
                .await?;
            removed_app_ids.push(old_id.clone());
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

    // 4. Retire deleted service containers & sync proxy once.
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
    let _ = proxy::sync(state).await;

    // 5. Queue deployments for changed image/git/`from` services.
    let mut deployment_ids = Vec::new();
    for (app_id, _name, needs_deploy) in created_or_changed_apps {
        if needs_deploy {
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
                    commit_msg: Some(&format!("spec rev {new_rev}")),
                },
            )
            .await
            {
                deployment_ids.push(dep_id);
            }
        }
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
        status: "applied".into(),
        plan_id: plan.id,
        revision: Some(new_rev),
        spec_hash: Some(new_hash),
        deployment_ids,
        message: None,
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
                a.secrets_restart_needed, d.container_id, d.host_port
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

        if secrets_dirty {
            runtime_drift.push(RuntimeDriftItem {
                service: name.clone(),
                kind: "secrets_rotated".into(),
                expected: "restarted with latest vault secret version".into(),
                actual: "running with previous secret version".into(),
            });
        }

        if status != "running" {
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
                        actual: format!("{:?}", h.state),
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
                            expected: format!("{stored_port:?}"),
                            actual: format!("{:?}", h.host_port),
                        });
                    }
                }
                Err(_) => {}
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
            let name = format!("rig-vol-{}-{}", &app_id[app_id.len().saturating_sub(8)..], slug);
            (name, clean.to_string(), "volume", false)
        }
        [src, dst] => {
            let kind = if src.starts_with('/') { "bind" } else { "volume" };
            (src.trim().to_string(), dst.trim().to_string(), kind, false)
        }
        [src, dst, opts] => {
            let kind = if src.starts_with('/') { "bind" } else { "volume" };
            let ro = opts.split(',').any(|o| o.trim() == "ro");
            (src.trim().to_string(), dst.trim().to_string(), kind, ro)
        }
        _ => (raw.to_string(), raw.to_string(), "volume", false),
    }
}

fn extract_proposed_spec(
    spec: Option<&ProjectSpec>,
    toml_text: Option<&str>,
    patch: Option<&[rig_api::SpecPatchOp]>,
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
    let budget: rig_api::BudgetReport = serde_json::from_str(&r.get::<String, _>("budget_json"))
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
    let head_rev: i64 = r.get("head_revision");
    Ok(SpecPlan {
        id: r.get("id"),
        project_id: r.get("project_id"),
        base_revision: r.get("base_revision"),
        head_revision: head_rev,
        target_revision: if changes.is_empty() {
            head_rev
        } else {
            head_rev + 1
        },
        spec_hash: spec_hash(&spec),
        spec,
        changes,
        rebuild_services: Vec::new(),
        budget,
        validation_issues,
        warnings,
        errors,
        requires_approval: r.get::<i64, _>("requires_approval") != 0,
        destructive_ops: Vec::new(),
        approval_status: r.get("approval_status"),
        rendered_diff: r.get("rendered_diff"),
        origin: r.get("origin"),
        created_by: r.get("created_by"),
        created_at: r.get("created_at"),
        expires_at: r.get("expires_at"),
    })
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
