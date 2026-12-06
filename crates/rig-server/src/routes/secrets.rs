//! Project-scoped `vault:<scope>/<name>` secrets endpoints.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use rig_api::{ErrorBody, ProjectSecretMeta, PutSecretRequest, RevealedSecret};
use sqlx::Row;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{Admin, Auth, Developer, Viewer},
    error::{ApiError, ApiResult},
    spec_service,
    state::{AppState, now},
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_secrets))
        .routes(routes!(put_secret, delete_secret))
        .routes(routes!(reveal_secret))
}

fn validate_secret_path(raw: &str) -> ApiResult<String> {
    let clean = raw.trim().trim_start_matches('/').trim_end_matches('/');
    let ok = !clean.is_empty()
        && clean.len() <= 160
        && !clean.contains("..")
        && clean
            .split('/')
            .all(|seg| {
                !seg.is_empty()
                    && seg
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            });
    if ok {
        Ok(clean.to_string())
    } else {
        Err(ApiError::validation(
            "secret path must look like `prod/stripe_key` (letters, digits, _, -, ., /)",
        ))
    }
}

async fn require_project(state: &AppState, org_id: &str, project_id: &str) -> ApiResult<()> {
    let ok: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM projects WHERE id = ? AND org_id = ?")
            .bind(project_id)
            .bind(org_id)
            .fetch_optional(&state.db)
            .await?;
    ok.map(|_| ()).ok_or(ApiError::NotFound("project"))
}

/// List all vault secret paths and versions in a project (values are never returned here).
#[utoipa::path(get, path = "/api/v1/projects/{id}/secrets", tag = "secrets",
    params(("id" = String, Path)),
    responses((status = 200, body = Vec<ProjectSecretMeta>), (status = 404, body = ErrorBody)))]
async fn list_secrets(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<ProjectSecretMeta>>> {
    require_project(&state, &auth.org_id, &id).await?;
    let refs: BTreeMap<String, Vec<String>> = spec_service::load_head_spec_optional(&state, &id)
        .await
        .ok()
        .flatten()
        .map(|s| rig_config::canonical::extract_vault_refs(&s))
        .unwrap_or_default();

    let dirty_apps: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM apps WHERE project_id = ? AND secrets_restart_needed = 1",
    )
    .bind(&id)
    .fetch_all(&state.db)
    .await?;

    let rows = sqlx::query(
        "SELECT path, version, created_by, updated_at
           FROM project_secrets
          WHERE project_id = ?
          ORDER BY path",
    )
    .bind(&id)
    .fetch_all(&state.db)
    .await?;

    let out = rows
        .into_iter()
        .map(|r| {
            let path: String = r.get("path");
            let referenced_by = refs.get(&path).cloned().unwrap_or_default();
            let needs_restart = referenced_by.iter().any(|svc| dirty_apps.contains(svc));
            ProjectSecretMeta {
                path,
                version: r.get("version"),
                created_by: r.get("created_by"),
                updated_at: r.get("updated_at"),
                referenced_by,
                needs_restart,
            }
        })
        .collect();
    Ok(Json(out))
}

/// Set or rotate a vault secret. Accepts either an X25519 `sealed_box` or plaintext `value`.
/// Rotating an existing secret marks referencing services as needing a restart.
#[utoipa::path(put, path = "/api/v1/projects/{id}/secrets/{*path}", tag = "secrets",
    params(("id" = String, Path), ("path" = String, Path)),
    request_body = PutSecretRequest,
    responses((status = 200, body = ProjectSecretMeta), (status = 422, body = ErrorBody)))]
async fn put_secret(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path((id, raw_path)): Path<(String, String)>,
    Json(req): Json<PutSecretRequest>,
) -> ApiResult<Json<ProjectSecretMeta>> {
    require_project(&state, &auth.org_id, &id).await?;
    let path = validate_secret_path(&raw_path)?;

    let plaintext = if let Some(sealed) = req.sealed_box.as_deref() {
        state
            .vault
            .unseal_box(sealed)
            .map_err(|e| ApiError::validation(format!("invalid sealed_box payload: {e}")))?
    } else if let Some(v) = req.value {
        v
    } else {
        return Err(ApiError::validation(
            "provide either `sealed_box` or `value`",
        ));
    };

    if plaintext.len() > 64 * 1024 || plaintext.contains('\0') {
        return Err(ApiError::validation(
            "secret must be 64 KB or smaller and contain no NUL bytes",
        ));
    }

    let enc = state.vault.encrypt(&plaintext).map_err(ApiError::Internal)?;
    let prev_ver: Option<i64> = sqlx::query_scalar(
        "SELECT version FROM project_secrets WHERE project_id = ? AND path = ?",
    )
    .bind(&id)
    .bind(&path)
    .fetch_optional(&state.db)
    .await?;

    let version = prev_ver.unwrap_or(0) + 1;
    let ts = now();
    sqlx::query(
        "INSERT INTO project_secrets (project_id, path, value_enc, version, created_by, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(project_id, path) DO UPDATE SET
            value_enc = excluded.value_enc,
            version = excluded.version,
            created_by = excluded.created_by,
            updated_at = excluded.updated_at",
    )
    .bind(&id)
    .bind(&path)
    .bind(&enc)
    .bind(version)
    .bind(&auth.user_id)
    .bind(&ts)
    .execute(&state.db)
    .await?;

    // If rotated (version > 1), mark services that reference `vault:<path>` as needing a restart.
    let mut referenced_by = Vec::new();
    if let Ok(Some(spec)) = spec_service::load_head_spec_optional(&state, &id).await {
        let refs = rig_config::canonical::extract_vault_refs(&spec);
        if let Some(svcs) = refs.get(&path) {
            referenced_by = svcs.clone();
            if prev_ver.is_some() {
                for svc_name in svcs {
                    let _ = sqlx::query(
                        "UPDATE apps SET secrets_restart_needed = 1
                          WHERE project_id = ? AND name = ? AND status = 'running'",
                    )
                    .bind(&id)
                    .bind(svc_name)
                    .execute(&state.db)
                    .await;
                }
            }
        }
    }

    auth.audit(
        &state,
        if prev_ver.is_some() {
            "secret.rotate"
        } else {
            "secret.set"
        },
        Some(&id),
        Some(&format!("vault:{path} (v{version})")),
    )
    .await?;

    Ok(Json(ProjectSecretMeta {
        path,
        version,
        created_by: Some(auth.user_id),
        updated_at: ts,
        referenced_by,
        needs_restart: prev_ver.is_some(),
    }))
}

/// Delete a vault secret.
#[utoipa::path(delete, path = "/api/v1/projects/{id}/secrets/{*path}", tag = "secrets",
    params(("id" = String, Path), ("path" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
async fn delete_secret(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path((id, raw_path)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    require_project(&state, &auth.org_id, &id).await?;
    let path = validate_secret_path(&raw_path)?;
    let n = sqlx::query("DELETE FROM project_secrets WHERE project_id = ? AND path = ?")
        .bind(&id)
        .bind(&path)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("secret"));
    }
    auth.audit(&state, "secret.delete", Some(&id), Some(&format!("vault:{path}")))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Audited, interactive, admin-only secret reveal.
#[utoipa::path(post, path = "/api/v1/projects/{id}/secrets/reveal/{*path}", tag = "secrets",
    params(("id" = String, Path), ("path" = String, Path)),
    responses((status = 200, body = RevealedSecret), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn reveal_secret(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path((id, raw_path)): Path<(String, String)>,
) -> ApiResult<Json<RevealedSecret>> {
    auth.require_interactive("reveal vault secrets from the dashboard or Rig Desktop")?;
    require_project(&state, &auth.org_id, &id).await?;
    let path = validate_secret_path(&raw_path)?;
    let row = sqlx::query(
        "SELECT value_enc, version FROM project_secrets WHERE project_id = ? AND path = ?",
    )
    .bind(&id)
    .bind(&path)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("secret"))?;

    let enc: String = row.get("value_enc");
    let version: i64 = row.get("version");
    let value = state.vault.decrypt(&enc).map_err(ApiError::Internal)?;
    auth.audit(&state, "secret.reveal", Some(&id), Some(&format!("vault:{path}")))
        .await?;
    Ok(Json(RevealedSecret {
        path,
        value,
        version,
    }))
}
