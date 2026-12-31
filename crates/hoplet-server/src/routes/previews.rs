//! Preview deployments, manual wake, and loopback-only Caddy on-demand TLS `ask` gate.

use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, Path, Query, State},
    http::StatusCode,
};
use hoplet_api::{CreatePreviewRequest, ErrorBody, ExtendPreviewRequest, PreviewInfo, TokenKind};
use serde::Deserialize;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    activator,
    auth::{Auth, Developer, Viewer},
    error::{ApiError, ApiResult},
    previews,
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_app_previews, create_app_preview))
        .routes(routes!(delete_app_preview))
        .routes(routes!(get_preview, delete_preview))
        .routes(routes!(extend_preview))
        .routes(routes!(wake_app_endpoint))
        .routes(routes!(tls_ask))
}

/// Tokens and OAuth connections are agents; sessions and paired devices are
/// people, except when asking for an `ephemeral` preview (an explicit TTL, as
/// the local agent tool sends), which is isolated whoever asks.
async fn caller(
    state: &AppState,
    auth: &Auth<Developer>,
    ephemeral: bool,
) -> ApiResult<previews::Caller> {
    let mut caller = previews::Caller {
        user_id: Some(auth.user_id.clone()),
        ..Default::default()
    };
    if ephemeral || matches!(auth.token_kind, Some(TokenKind::Oauth | TokenKind::Api)) {
        caller.connection = Some(match (&auth.token_id, &auth.token_name) {
            (Some(id), Some(name)) => (id.clone(), name.clone()),
            _ => (format!("session:{}", auth.user_id), auth.email.clone()),
        });
        caller.policy =
            crate::scope::policy_for(state, auth.token_kind, auth.token_id.as_deref()).await?;
    }
    Ok(caller)
}

#[utoipa::path(get, path = "/api/v1/apps/{id}/previews", tag = "previews",
    params(("id" = String, Path)),
    responses((status = 200, body = Vec<PreviewInfo>), (status = 404, body = ErrorBody)))]
async fn list_app_previews(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<PreviewInfo>>> {
    previews::list_previews(&state, &auth.org_id, &id)
        .await
        .map(Json)
}

#[utoipa::path(post, path = "/api/v1/apps/{id}/previews", tag = "previews",
    params(("id" = String, Path)),
    request_body = CreatePreviewRequest,
    responses((status = 201, body = PreviewInfo), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn create_app_preview(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
    Json(req): Json<CreatePreviewRequest>,
) -> ApiResult<(StatusCode, Json<PreviewInfo>)> {
    let caller = caller(&state, &auth, req.ttl_seconds.is_some()).await?;
    let (info, _dep_id) =
        previews::create_or_update_preview(&state, &auth.org_id, &caller, &id, &req).await?;
    auth.audit(
        &state,
        "preview.create",
        Some(&info.id),
        Some(&info.preview_name),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(info)))
}

#[utoipa::path(delete, path = "/api/v1/apps/{id}/previews/{name}", tag = "previews",
    params(("id" = String, Path), ("name" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
async fn delete_app_preview(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path((id, name)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let caller = caller(&state, &auth, false).await?;
    previews::delete_preview(&state, &auth.org_id, &caller, &id, &name).await?;
    auth.audit(&state, "preview.delete", Some(&id), Some(&name))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Get one ephemeral preview by id.
#[utoipa::path(get, path = "/api/v1/previews/{id}", tag = "previews",
    params(("id" = String, Path)),
    responses((status = 200, body = PreviewInfo), (status = 404, body = ErrorBody)))]
async fn get_preview(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<Json<PreviewInfo>> {
    previews::get_preview(&state, &auth.org_id, &id)
        .await
        .map(Json)
}

/// Delete an ephemeral preview, its container and its domain.
#[utoipa::path(delete, path = "/api/v1/previews/{id}", tag = "previews",
    params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
async fn delete_preview(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let info = previews::get_preview(&state, &auth.org_id, &id).await?;
    previews::require_owner(&state, &caller(&state, &auth, false).await?, &id).await?;
    previews::delete_preview_by_id(&state, &id)
        .await
        .map_err(ApiError::Internal)?;
    auth.audit(
        &state,
        "preview.delete",
        Some(&id),
        Some(&info.preview_name),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Keep an ephemeral preview alive for at least `ttl_seconds` from now.
#[utoipa::path(post, path = "/api/v1/previews/{id}/extend", tag = "previews",
    params(("id" = String, Path)),
    request_body = ExtendPreviewRequest,
    responses((status = 200, body = PreviewInfo), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn extend_preview(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
    Json(req): Json<ExtendPreviewRequest>,
) -> ApiResult<Json<PreviewInfo>> {
    // Looked up first so an id from another organization reads as not found.
    previews::get_preview(&state, &auth.org_id, &id).await?;
    previews::require_owner(&state, &caller(&state, &auth, false).await?, &id).await?;
    let info = previews::extend_preview(&state, &auth.org_id, &id, req.ttl_seconds).await?;
    auth.audit(
        &state,
        "preview.extend",
        Some(&id),
        Some(&info.preview_name),
    )
    .await?;
    Ok(Json(info))
}

/// Wake a sleeping app immediately (used by the Desktop/web Wake button).
#[utoipa::path(post, path = "/api/v1/apps/{id}/wake", tag = "apps",
    params(("id" = String, Path)),
    responses((status = 200, body = serde_json::Value), (status = 404, body = ErrorBody)))]
async fn wake_app_endpoint(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    crate::routes::apps::require_app(&state, &auth.org_id, &id).await?;
    let host_port = activator::wake_app(&state, &id)
        .await
        .map_err(|e| ApiError::Unavailable(format!("could not wake app: {e:#}")))?;
    Ok(Json(
        serde_json::json!({ "status": "running", "host_port": host_port }),
    ))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct TlsAskQuery {
    domain: String,
}

/// Loopback-only Caddy on-demand TLS gate (`GET /api/v1/internal/tls/ask?domain=`).
/// Returns 200 OK only for hostnames belonging to an existing preview app.
#[utoipa::path(get, path = "/api/v1/internal/tls/ask", tag = "internal",
    params(TlsAskQuery),
    responses((status = 200), (status = 403), (status = 404)))]
async fn tls_ask(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(q): Query<TlsAskQuery>,
) -> StatusCode {
    if !peer.ip().is_loopback() {
        return StatusCode::FORBIDDEN;
    }
    // A staged migration server must not obtain certificates for names it does not serve.
    if !matches!(crate::proxy::routing_staged(&state.db).await, Ok(false)) {
        return StatusCode::FORBIDDEN;
    }
    match previews::is_approved_preview_domain(&state, &q.domain).await {
        Ok(true) => StatusCode::OK,
        _ => StatusCode::NOT_FOUND,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_support::{TOKEN, serve, test_state};

    #[tokio::test]
    async fn staged_migration_refuses_on_demand_certificates() {
        let (_dir, state, _) = test_state().await;
        sqlx::raw_sql(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, webhook_secret)
             VALUES ('parent', 'org', 'project', 'Web', 'web', 'local', '');
             INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, webhook_secret, parent_app_id)
             VALUES ('child', 'org', 'project', 'Pr', 'pr', 'local', '', 'parent');
             INSERT INTO domains (id, org_id, app_id, host, tls_mode, path)
             VALUES ('d', 'org', 'child', 'pr.example.test', 'auto', '/');",
        )
        .execute(&state.db)
        .await
        .unwrap();
        let ask = || {
            tls_ask(
                State(state.clone()),
                ConnectInfo("127.0.0.1:1".parse().unwrap()),
                Query(TlsAskQuery {
                    domain: "pr.example.test".into(),
                }),
            )
        };
        assert_eq!(ask().await, StatusCode::OK);
        crate::proxy::stage_routing(&state.db).await.unwrap();
        assert_eq!(ask().await, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn an_explicit_ttl_isolates_even_a_paired_device() {
        let (_dir, state, _) = test_state().await;
        sqlx::query(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, webhook_secret)
             VALUES ('app', 'org', 'project', 'Web', 'web', 'local', '')",
        )
        .execute(&state.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO env_vars (id, org_id, app_id, key, value_enc, is_secret)
             VALUES ('e', 'org', 'app', 'KEY', ?, 1)",
        )
        .bind(state.vault.encrypt("live").unwrap())
        .execute(&state.db)
        .await
        .unwrap();
        let (app, _) = router().split_for_parts();
        let (base, server) = serve(app.with_state(state.clone())).await;
        for (name, ttl, isolated) in [("agent", Some(600), true), ("person", None, false)] {
            let res = reqwest::Client::new()
                .post(format!("{base}/api/v1/apps/app/previews"))
                .bearer_auth(TOKEN)
                .json(&serde_json::json!({
                    "preview_name": name, "ttl_seconds": ttl, "defer_deploy": true
                }))
                .send()
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::CREATED);
            let info: PreviewInfo = res.json().await.unwrap();
            assert_eq!(info.created_by_connection_id.is_some(), isolated);
            let envs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM env_vars WHERE app_id = ?")
                .bind(&info.id)
                .fetch_one(&state.db)
                .await
                .unwrap();
            assert_eq!(envs, i64::from(!isolated));
        }
        server.abort();
    }
}
