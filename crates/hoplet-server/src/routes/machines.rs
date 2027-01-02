//! Machine inventory, enrollment, drain, revocation and project grants.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use hoplet_api::{
    CreateMachineRequest, ErrorBody, GatewayEndpoint, Machine, MachineGateway, MachineInvitation,
    MachineProject, MachineRole,
};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{Auth, Developer, Owner},
    error::ApiResult,
    machines::{self, enrollment, runtime_session},
    state::AppState,
};

const INTERACTIVE: &str = "sign in or use a paired device to manage machine identities";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_machines, create_machine))
        .routes(routes!(get_machine))
        .routes(routes!(invite_machine))
        .routes(routes!(drain_machine))
        .routes(routes!(resume_machine))
        .routes(routes!(revoke_machine))
        .routes(routes!(
            get_machine_gateway,
            approve_machine_gateway,
            withdraw_machine_gateway
        ))
        .routes(routes!(list_machine_projects))
        .routes(routes!(grant_machine_project, ungrant_machine_project))
}

/// List machines in this workspace.
#[utoipa::path(get, path = "/api/v1/machines", tag = "machines",
    responses((status = 200, body = Vec<Machine>)))]
async fn list_machines(
    State(state): State<AppState>,
    auth: Auth<Developer>,
) -> ApiResult<Json<Vec<Machine>>> {
    machines::list(&state, &auth.org_id).await.map(Json)
}

/// Show a machine and its last reported capacity.
#[utoipa::path(get, path = "/api/v1/machines/{id}", tag = "machines",
    params(("id" = String, Path)),
    responses((status = 200, body = Machine), (status = 404, body = ErrorBody)))]
async fn get_machine(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<Json<Machine>> {
    machines::get(&state, &auth.org_id, &id).await.map(Json)
}

async fn invitation(
    state: &AppState,
    auth: &Auth<Owner>,
    id: &str,
    action: &str,
) -> ApiResult<Json<MachineInvitation>> {
    let endpoint = state.caches.machines.endpoint()?;
    let (invitation, expires_at) =
        enrollment::invite(state, &endpoint.ca, &auth.org_id, id, &auth.user_id).await?;
    auth.audit(state, action, Some(id), None).await?;
    let expires_at =
        time::OffsetDateTime::from_unix_timestamp(expires_at).map_err(anyhow::Error::from)?;
    Ok(Json(MachineInvitation {
        machine: machines::get(state, &auth.org_id, id).await?,
        invitation,
        expires_at: crate::state::ts(expires_at),
        controller_url: endpoint.url.clone(),
    }))
}

/// Add a machine and return the one-time invitation that enrolls it.
#[utoipa::path(post, path = "/api/v1/machines", tag = "machines",
    request_body = CreateMachineRequest,
    responses((status = 201, body = MachineInvitation), (status = 403, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 422, body = ErrorBody), (status = 503, body = ErrorBody)))]
async fn create_machine(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Json(req): Json<CreateMachineRequest>,
) -> ApiResult<(StatusCode, Json<MachineInvitation>)> {
    auth.require_interactive(INTERACTIVE)?;
    // Refuse before adding a machine that could never be invited.
    state.caches.machines.endpoint()?;
    let roles = if req.roles.is_empty() {
        vec![MachineRole::Build]
    } else {
        req.roles
    };
    let id = machines::create(&state, &auth.org_id, &req.name, &roles).await?;
    let body = invitation(&state, &auth, &id, "machine.create").await?;
    Ok((StatusCode::CREATED, body))
}

/// A new invitation, to enroll a pending machine or recover one whose
/// certificate expired.
#[utoipa::path(post, path = "/api/v1/machines/{id}/invitation", tag = "machines",
    params(("id" = String, Path)),
    responses((status = 200, body = MachineInvitation), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 503, body = ErrorBody)))]
async fn invite_machine(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Path(id): Path<String>,
) -> ApiResult<Json<MachineInvitation>> {
    auth.require_interactive(INTERACTIVE)?;
    machines::get(&state, &auth.org_id, &id).await?;
    invitation(&state, &auth, &id, "machine.invite").await
}

async fn set_draining(
    state: &AppState,
    auth: &Auth<Owner>,
    id: &str,
    drain: bool,
) -> ApiResult<Json<Machine>> {
    machines::set_draining(state, &auth.org_id, id, drain).await?;
    let action = if drain {
        "machine.drain"
    } else {
        "machine.resume"
    };
    auth.audit(state, action, Some(id), None).await?;
    machines::get(state, &auth.org_id, id).await.map(Json)
}

/// Stop assigning new jobs to this machine.
#[utoipa::path(post, path = "/api/v1/machines/{id}/drain", tag = "machines",
    params(("id" = String, Path)),
    responses((status = 200, body = Machine), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn drain_machine(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Path(id): Path<String>,
) -> ApiResult<Json<Machine>> {
    auth.require_interactive(INTERACTIVE)?;
    set_draining(&state, &auth, &id, true).await
}

/// Allow this machine to accept new jobs again.
#[utoipa::path(post, path = "/api/v1/machines/{id}/resume", tag = "machines",
    params(("id" = String, Path)),
    responses((status = 200, body = Machine), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn resume_machine(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Path(id): Path<String>,
) -> ApiResult<Json<Machine>> {
    auth.require_interactive(INTERACTIVE)?;
    set_draining(&state, &auth, &id, false).await
}

/// Revoke the machine identity and disconnect its agent.
#[utoipa::path(post, path = "/api/v1/machines/{id}/revoke", tag = "machines",
    params(("id" = String, Path)),
    responses((status = 200, body = Machine), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn revoke_machine(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Path(id): Path<String>,
) -> ApiResult<Json<Machine>> {
    auth.require_interactive(INTERACTIVE)?;
    machines::revoke(&state, &auth.org_id, &id).await?;
    auth.audit(&state, "machine.revoke", Some(&id), None)
        .await?;
    machines::get(&state, &auth.org_id, &id).await.map(Json)
}

/// Show the gateway a machine advertises and the one approved for it.
#[utoipa::path(get, path = "/api/v1/machines/{id}/gateway", tag = "machines",
    params(("id" = String, Path)),
    responses((status = 200, body = MachineGateway), (status = 404, body = ErrorBody)))]
async fn get_machine_gateway(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<Json<MachineGateway>> {
    runtime_session::binding(&state, &auth.org_id, &id)
        .await
        .map(Json)
}

/// Let the edge send traffic to the advertised gateway. The body repeats what
/// was reviewed, so a change in between is refused.
#[utoipa::path(put, path = "/api/v1/machines/{id}/gateway", tag = "machines",
    params(("id" = String, Path)),
    request_body = GatewayEndpoint,
    responses((status = 200, body = MachineGateway), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn approve_machine_gateway(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Path(id): Path<String>,
    Json(req): Json<GatewayEndpoint>,
) -> ApiResult<Json<MachineGateway>> {
    auth.require_interactive(INTERACTIVE)?;
    runtime_session::approve(&state, &auth.org_id, &id, &req, &auth.user_id).await?;
    let detail = format!("{} {}", req.address, req.certificate_sha256);
    auth.audit(&state, "machine.gateway_approve", Some(&id), Some(&detail))
        .await?;
    runtime_session::binding(&state, &auth.org_id, &id)
        .await
        .map(Json)
}

/// Stop the edge using this machine's gateway.
#[utoipa::path(delete, path = "/api/v1/machines/{id}/gateway", tag = "machines",
    params(("id" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn withdraw_machine_gateway(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.require_interactive(INTERACTIVE)?;
    runtime_session::withdraw(&state, &auth.org_id, &id).await?;
    auth.audit(&state, "machine.gateway_withdraw", Some(&id), None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// List the projects allowed to use a machine.
#[utoipa::path(get, path = "/api/v1/machines/{id}/projects", tag = "machines",
    params(("id" = String, Path)),
    responses((status = 200, body = Vec<MachineProject>), (status = 404, body = ErrorBody)))]
async fn list_machine_projects(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<MachineProject>>> {
    machines::projects(&state, &auth.org_id, &id)
        .await
        .map(Json)
}

async fn set_grant(
    state: &AppState,
    auth: &Auth<Owner>,
    id: &str,
    project_id: &str,
    granted: bool,
) -> ApiResult<StatusCode> {
    machines::set_grant(state, &auth.org_id, id, project_id, granted).await?;
    let action = if granted {
        "machine.grant"
    } else {
        "machine.ungrant"
    };
    auth.audit(state, action, Some(id), Some(project_id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Allow a project to use this machine.
#[utoipa::path(put, path = "/api/v1/machines/{id}/projects/{project_id}", tag = "machines",
    params(("id" = String, Path), ("project_id" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn grant_machine_project(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Path((id, project_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    auth.require_interactive(INTERACTIVE)?;
    set_grant(&state, &auth, &id, &project_id, true).await
}

/// Stop a project using this machine and cancel its unfinished jobs there.
#[utoipa::path(delete, path = "/api/v1/machines/{id}/projects/{project_id}", tag = "machines",
    params(("id" = String, Path), ("project_id" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn ungrant_machine_project(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Path((id, project_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    auth.require_interactive(INTERACTIVE)?;
    set_grant(&state, &auth, &id, &project_id, false).await
}

#[cfg(test)]
mod tests {
    use reqwest::{Method, StatusCode};
    use serde_json::Value;

    use crate::state::{AppState, test_support};

    const SCHEMA: &str = "
        INSERT INTO organizations (id, name, slug) VALUES ('b', 'B', 'b');
        INSERT INTO projects (id, org_id, name, slug) VALUES ('theirs', 'b', 'Theirs', 'theirs');
        INSERT INTO servers (id, org_id, name, kind) VALUES
            ('m1', 'org', 'builder', 'remote'), ('gone', 'org', 'gone', 'remote'),
            ('here', 'org', 'here', 'local'), ('mb', 'b', 'theirs', 'remote');
        INSERT INTO machine_state (org_id, server_id, lifecycle, can_build) VALUES
            ('org', 'm1', 'ready', 1), ('org', 'gone', 'revoked', 1), ('b', 'mb', 'ready', 1);
        INSERT INTO machine_grants VALUES ('b', 'mb', 'theirs'), ('org', 'gone', 'project');
    ";

    async fn serve() -> (tempfile::TempDir, AppState, String) {
        let (dir, state, _, listener) = test_support::test_state_with_listener().await;
        sqlx::raw_sql(SCHEMA).execute(&state.db).await.unwrap();
        for (id, role, kind) in [("ci", "owner", "api"), ("admin", "admin", "device")] {
            sqlx::query(
                "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
                 VALUES (?, 'org', 'owner', ?, ?, 'hoplet_test', ?, ?)",
            )
            .bind(id)
            .bind(id)
            .bind(crate::crypto::hash_token(id))
            .bind(role)
            .bind(kind)
            .execute(&state.db)
            .await
            .unwrap();
        }
        let (base, _task) = test_support::serve_on(listener, crate::routes::app(state.clone()));
        (dir, state, base)
    }

    async fn call(base: &str, token: &str, method: Method, path: &str) -> (StatusCode, Value) {
        let res = reqwest::Client::new()
            .request(method, format!("{base}/api/v1/machines/{path}"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        let status = res.status();
        (status, res.json().await.unwrap_or(Value::Null))
    }

    async fn count(state: &AppState, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&state.db).await.unwrap()
    }

    #[tokio::test]
    async fn owner_grants_lists_and_removes_projects() {
        let (_dir, state, base) = serve().await;
        let owner = test_support::TOKEN;
        for _ in 0..2 {
            let res = call(&base, owner, Method::PUT, "m1/projects/project").await;
            assert_eq!(res.0, StatusCode::NO_CONTENT, "{res:?}");
        }
        let (status, list) = call(&base, "ci", Method::GET, "m1/projects").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            list,
            serde_json::json!([{"id": "project", "name": "Demo", "slug": "demo"}])
        );
        for _ in 0..2 {
            let res = call(&base, owner, Method::DELETE, "m1/projects/project").await;
            assert_eq!(res.0, StatusCode::NO_CONTENT, "{res:?}");
        }
        assert_eq!(
            count(
                &state,
                "SELECT count(*) FROM machine_grants WHERE server_id = 'm1'"
            )
            .await,
            0
        );
        for action in ["machine.grant", "machine.ungrant"] {
            let logged: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM audit_log
                 WHERE action = ? AND target = 'm1' AND detail = 'project'",
            )
            .bind(action)
            .fetch_one(&state.db)
            .await
            .unwrap();
            assert_eq!(logged, 2, "{action}");
        }
    }

    #[tokio::test]
    async fn grants_need_an_interactive_owner() {
        let (_dir, state, base) = serve().await;
        for token in ["ci", "admin"] {
            for method in [Method::PUT, Method::DELETE] {
                let res = call(&base, token, method, "m1/projects/project").await;
                assert_eq!(res.0, StatusCode::FORBIDDEN, "{token} {res:?}");
            }
        }
        assert_eq!(
            count(
                &state,
                "SELECT count(*) FROM machine_grants WHERE server_id = 'm1'"
            )
            .await,
            0
        );
    }

    #[tokio::test]
    async fn grants_stay_inside_the_workspace() {
        let (_dir, state, base) = serve().await;
        let owner = test_support::TOKEN;
        for path in [
            "m1/projects/theirs",
            "mb/projects/project",
            "mb/projects/theirs",
        ] {
            for method in [Method::PUT, Method::DELETE] {
                let res = call(&base, owner, method, path).await;
                assert_eq!(res.0, StatusCode::NOT_FOUND, "{path} {res:?}");
            }
        }
        let res = call(&base, owner, Method::GET, "mb/projects").await;
        assert_eq!(res.0, StatusCode::NOT_FOUND, "{res:?}");
        assert_eq!(
            count(
                &state,
                "SELECT count(*) FROM machine_grants WHERE org_id = 'b'"
            )
            .await,
            1
        );
    }

    #[tokio::test]
    async fn local_and_revoked_machines_take_no_grants() {
        let (_dir, _state, base) = serve().await;
        let owner = test_support::TOKEN;
        for path in ["here/projects/project", "gone/projects/project"] {
            let res = call(&base, owner, Method::PUT, path).await;
            assert_eq!(res.0, StatusCode::CONFLICT, "{path} {res:?}");
        }
        // Taking access away from a revoked machine is always allowed.
        let res = call(&base, owner, Method::DELETE, "gone/projects/project").await;
        assert_eq!(res.0, StatusCode::NO_CONTENT, "{res:?}");
    }
}
