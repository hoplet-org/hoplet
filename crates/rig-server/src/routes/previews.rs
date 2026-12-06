//! Preview deployments, manual wake, and loopback-only Caddy on-demand TLS `ask` gate.

use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, Path, Query, State},
    http::StatusCode,
};
use rig_api::{CreatePreviewRequest, ErrorBody, PreviewInfo};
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
        .routes(routes!(wake_app_endpoint))
        .routes(routes!(tls_ask))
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
    let (info, _dep_id) = previews::create_or_update_preview(
        &state,
        &auth.org_id,
        Some(&auth.user_id),
        &id,
        &req,
    )
    .await?;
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
    previews::delete_preview(&state, &auth.org_id, &id, &name).await?;
    auth.audit(&state, "preview.delete", Some(&id), Some(&name))
        .await?;
    Ok(StatusCode::NO_CONTENT)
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
    Ok(Json(serde_json::json!({ "status": "running", "host_port": host_port })))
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
    match previews::is_approved_preview_domain(&state, &q.domain).await {
        Ok(true) => StatusCode::OK,
        _ => StatusCode::NOT_FOUND,
    }
}
