//! Remote MCP settings, connected apps, and OAuth consent JSON API.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use hoplet_api::{
    ApproveOauthRequest, ErrorBody, McpConnection, McpScopePolicy, OauthConsent, OauthRedirect,
    RemoteMcpStatus, Role, ServerMode, UpdateMcpConnectionRequest, UpdateRemoteMcpRequest,
};
use sqlx::Row;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{Admin, Auth, Viewer},
    crypto,
    error::{ApiError, ApiResult},
    oauth, remote_mcp, scope,
    state::{AppState, now, ts},
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_status, update_status))
        .routes(routes!(list_connections))
        .routes(routes!(update_connection, delete_connection))
        .routes(routes!(get_oauth_request))
        .routes(routes!(approve_oauth_request))
        .routes(routes!(deny_oauth_request))
}

fn connection_from_row(r: &sqlx::sqlite::SqliteRow) -> McpConnection {
    McpConnection {
        // An unreadable policy is refused on every call; show the connection anyway
        // so it can be edited or removed.
        scope_policy: r
            .get::<Option<String>, _>("scope_policy")
            .and_then(|json| serde_json::from_str(&json).ok()),
        id: r.get("id"),
        name: r.get("name"),
        client_host: r.get("client_host"),
        role: Role::parse(r.get("role")).unwrap_or(Role::Viewer),
        last_ip: r.get("last_ip"),
        last_used_at: r.get("last_used_at"),
        created_at: r.get("created_at"),
    }
}

/// Short form of a policy for the audit log.
fn describe(p: &McpScopePolicy) -> String {
    let preset = serde_json::to_value(p.preset).unwrap_or_default();
    let projects = p.project_ids.as_ref().map_or("all projects".into(), |ids| {
        format!("{} project(s)", ids.len())
    });
    format!(", {} on {projects}", preset.as_str().unwrap_or("custom"))
}

async fn ensure_consent_enabled(state: &AppState) -> ApiResult<()> {
    if state.config.mode == ServerMode::Headless || !remote_mcp::is_enabled(&state.db).await? {
        return Err(ApiError::NotFound("authorization request"));
    }
    Ok(())
}

/// Remote MCP status and any blocking configuration issue.
#[utoipa::path(get, path = "/api/v1/mcp", tag = "mcp",
    responses((status = 200, body = RemoteMcpStatus)))]
async fn get_status(
    State(state): State<AppState>,
    _auth: Auth<Viewer>,
) -> ApiResult<Json<RemoteMcpStatus>> {
    Ok(Json(remote_mcp::status(&state).await?))
}

/// Enable or disable the remote MCP endpoint (`/mcp`) and OAuth authorization server.
#[utoipa::path(put, path = "/api/v1/mcp", tag = "mcp",
    request_body = UpdateRemoteMcpRequest,
    responses((status = 200, body = RemoteMcpStatus), (status = 403, body = ErrorBody)))]
async fn update_status(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Json(req): Json<UpdateRemoteMcpRequest>,
) -> ApiResult<Json<RemoteMcpStatus>> {
    auth.require_interactive(
        "sign in to the dashboard or Hoplet Desktop to change remote MCP settings",
    )?;
    remote_mcp::set_enabled(&state.db, req.enabled).await?;
    let detail = if req.enabled { "on" } else { "off" };
    auth.audit(&state, "system.remote_mcp", None, Some(detail))
        .await?;
    Ok(Json(remote_mcp::status(&state).await?))
}

/// Your connected remote MCP apps in this organization, newest first.
#[utoipa::path(get, path = "/api/v1/mcp/connections", tag = "mcp",
    responses((status = 200, body = Vec<McpConnection>)))]
async fn list_connections(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
) -> ApiResult<Json<Vec<McpConnection>>> {
    let rows = sqlx::query(
        "SELECT t.id, t.name, c.client_host, c.scope_policy, t.role, t.last_ip, t.last_used_at, t.created_at
         FROM api_tokens t
         JOIN oauth_connections c ON c.token_id = t.id
         WHERE t.org_id = ? AND t.user_id = ? AND t.kind = 'oauth'
         ORDER BY t.created_at DESC, t.id DESC",
    )
    .bind(&auth.org_id)
    .bind(&auth.user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.iter().map(connection_from_row).collect()))
}

/// Change the role ceiling or policy of one of your remote MCP connections.
/// It applies from the connection's next request.
#[utoipa::path(patch, path = "/api/v1/mcp/connections/{id}", tag = "mcp",
    params(("id" = String, Path)),
    request_body = UpdateMcpConnectionRequest,
    responses((status = 200, body = McpConnection), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn update_connection(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
    Json(req): Json<UpdateMcpConnectionRequest>,
) -> ApiResult<Json<McpConnection>> {
    auth.require_interactive(
        "sign in to the dashboard or Hoplet Desktop to manage connected apps",
    )?;
    if req.role == Role::Owner || req.role > auth.role {
        return Err(ApiError::Forbidden(
            "a connection cannot have owner role or a higher role than your own",
        ));
    }
    let policy = match req.scope_policy {
        Some(p) => Some(scope::validate(&state, &auth.org_id, p).await?),
        None => None,
    };
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    let updated = sqlx::query(
        "UPDATE api_tokens SET role = ?
         WHERE id = ? AND org_id = ? AND user_id = ? AND kind = 'oauth'
         RETURNING id, name",
    )
    .bind(req.role.as_str())
    .bind(&id)
    .bind(&auth.org_id)
    .bind(&auth.user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound("connection"))?;
    let name: String = updated.get("name");
    if let Some(policy) = &policy {
        sqlx::query("UPDATE oauth_connections SET scope_policy = ? WHERE token_id = ?")
            .bind(serde_json::to_string(policy).map_err(|e| ApiError::Internal(e.into()))?)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE api_tokens SET expires_at = ? WHERE id = ?")
            .bind(&policy.expires_at)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    // Earlier results may hold things the new access no longer covers.
    sqlx::query(
        "UPDATE mcp_tasks SET status = 'failed', progress = 'connection access changed',
                result_json = NULL, plan_id = NULL, last_updated_at = ?
          WHERE org_id = ? AND credential_key = ?",
    )
    .bind(now())
    .bind(&auth.org_id)
    .bind(format!("token:{id}"))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    auth.audit(
        &state,
        "mcp.connection_role",
        Some(&id),
        Some(&format!(
            "{name}: {}{}",
            req.role.as_str(),
            policy.as_ref().map(describe).unwrap_or_default()
        )),
    )
    .await?;
    let row = sqlx::query(
        "SELECT t.id, t.name, c.client_host, c.scope_policy, t.role, t.last_ip, t.last_used_at, t.created_at
         FROM api_tokens t
         JOIN oauth_connections c ON c.token_id = t.id
         WHERE t.id = ? AND t.org_id = ? AND t.user_id = ? AND t.kind = 'oauth'",
    )
    .bind(&id)
    .bind(&auth.org_id)
    .bind(&auth.user_id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(connection_from_row(&row)))
}

/// Disconnect one of your remote MCP connections and revoke all of its tokens.
#[utoipa::path(delete, path = "/api/v1/mcp/connections/{id}", tag = "mcp",
    params(("id" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn delete_connection(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.require_interactive("sign in to the dashboard or Hoplet Desktop to disconnect apps")?;
    let n = sqlx::query(
        "DELETE FROM api_tokens WHERE id = ? AND org_id = ? AND user_id = ? AND kind = 'oauth'",
    )
    .bind(&id)
    .bind(&auth.org_id)
    .bind(&auth.user_id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("connection"));
    }
    state.events.notify_token_revoked(&id);
    auth.audit(&state, "mcp.connection_revoke", Some(&id), None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Load a pending OAuth authorization request for the browser consent page.
#[utoipa::path(get, path = "/api/v1/oauth/requests/{id}", tag = "mcp",
    params(("id" = String, Path)),
    responses((status = 200, body = OauthConsent), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn get_oauth_request(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<Json<OauthConsent>> {
    auth.require_session("approve remote MCP connections from the web dashboard")?;
    ensure_consent_enabled(&state).await?;
    let current = now();
    let row = sqlx::query(
        "SELECT r.client_id, r.redirect_uri, r.requested_role, r.expires_at,
                c.source, c.name AS client_name
         FROM oauth_requests r
         JOIN oauth_clients c ON c.client_id = r.client_id
         WHERE r.id_hash = ? AND r.expires_at > ?",
    )
    .bind(crypto::hash_token(&id))
    .bind(&current)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("authorization request"))?;

    let client_id: String = row.get("client_id");
    let source: String = row.get("source");
    let redirect_uri: String = row.get("redirect_uri");
    let requested_role = Role::parse(row.get("requested_role")).unwrap_or(Role::Viewer);
    let max_role = auth.role.min(Role::Admin);
    let suggested_role = requested_role.min(max_role);

    Ok(Json(OauthConsent {
        client_name: row.get("client_name"),
        client_host: oauth::client_host(&redirect_uri),
        verified: source == "metadata"
            && oauth::redirect_host_matches_client_id(&client_id, &redirect_uri),
        local: oauth::is_loopback_redirect(&redirect_uri),
        suggested_role,
        max_role,
        expires_at: row.get("expires_at"),
    }))
}

/// Approve a pending OAuth request and return the client redirect URI with an authorization code.
#[utoipa::path(post, path = "/api/v1/oauth/requests/{id}/approve", tag = "mcp",
    params(("id" = String, Path)),
    request_body = ApproveOauthRequest,
    responses((status = 200, body = OauthRedirect), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn approve_oauth_request(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
    Json(req): Json<ApproveOauthRequest>,
) -> ApiResult<Json<OauthRedirect>> {
    auth.require_session("approve remote MCP connections from the web dashboard")?;
    ensure_consent_enabled(&state).await?;
    let max_role = auth.role.min(Role::Admin);
    if req.role == Role::Owner || req.role > max_role {
        return Err(ApiError::Forbidden(
            "cannot grant owner role or a role higher than your own",
        ));
    }

    let policy = match req.scope_policy {
        Some(p) => Some(scope::validate(&state, &auth.org_id, p).await?),
        None => None,
    };
    let policy_json = policy
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| ApiError::Internal(e.into()))?;

    let current = now();
    let code = crypto::random_token(32);
    let code_expires =
        ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(oauth::CODE_TTL_SECS));

    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    let consumed = sqlx::query(
        "DELETE FROM oauth_requests
         WHERE id_hash = ? AND expires_at > ?
         RETURNING client_id, redirect_uri, state, code_challenge, resource, issuer",
    )
    .bind(crypto::hash_token(&id))
    .bind(&current)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound("authorization request"))?;

    let client_id: String = consumed.get("client_id");
    let redirect_uri: String = consumed.get("redirect_uri");
    let req_state: Option<String> = consumed.get("state");
    let code_challenge: String = consumed.get("code_challenge");
    let resource: String = consumed.get("resource");
    let issuer: String = consumed.get("issuer");

    let client_name: String =
        sqlx::query_scalar("SELECT name FROM oauth_clients WHERE client_id = ?")
            .bind(&client_id)
            .fetch_one(&mut *tx)
            .await?;

    sqlx::query(
        "INSERT INTO oauth_codes (code_hash, client_id, org_id, user_id, redirect_uri, code_challenge, resource, role, expires_at, scope_policy)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(crypto::hash_token(&code))
    .bind(&client_id)
    .bind(&auth.org_id)
    .bind(&auth.user_id)
    .bind(&redirect_uri)
    .bind(&code_challenge)
    .bind(&resource)
    .bind(req.role.as_str())
    .bind(&code_expires)
    .bind(&policy_json)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let host = oauth::client_host(&redirect_uri);
    auth.audit(
        &state,
        "mcp.connection_approve",
        Some(&client_name),
        Some(&format!(
            "{} via {host}{}",
            req.role.as_str(),
            policy.as_ref().map(describe).unwrap_or_default()
        )),
    )
    .await?;

    let mut params = vec![("code", code.as_str())];
    if let Some(s) = req_state.as_deref() {
        params.push(("state", s));
    }
    params.push(("iss", issuer.as_str()));
    Ok(Json(OauthRedirect {
        redirect_to: oauth::append_query(&redirect_uri, &params),
    }))
}

/// Deny a pending OAuth request and return the client redirect URI with `access_denied`.
#[utoipa::path(post, path = "/api/v1/oauth/requests/{id}/deny", tag = "mcp",
    params(("id" = String, Path)),
    responses((status = 200, body = OauthRedirect), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn deny_oauth_request(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<Json<OauthRedirect>> {
    auth.require_session("approve remote MCP connections from the web dashboard")?;
    ensure_consent_enabled(&state).await?;
    let current = now();
    let consumed = sqlx::query(
        "DELETE FROM oauth_requests
         WHERE id_hash = ? AND expires_at > ?
         RETURNING redirect_uri, state, issuer",
    )
    .bind(crypto::hash_token(&id))
    .bind(&current)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("authorization request"))?;

    let redirect_uri: String = consumed.get("redirect_uri");
    let req_state: Option<String> = consumed.get("state");
    let issuer: String = consumed.get("issuer");
    let mut params = vec![("error", "access_denied")];
    if let Some(s) = req_state.as_deref() {
        params.push(("state", s));
    }
    params.push(("iss", issuer.as_str()));
    Ok(Json(OauthRedirect {
        redirect_to: oauth::append_query(&redirect_uri, &params),
    }))
}
