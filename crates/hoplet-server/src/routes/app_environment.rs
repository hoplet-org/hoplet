//! Production or staging classification of an app.
//!
//! Staging apps skip the production-change rules of agent policies, so only an
//! admin in person may read or change this.

use axum::{
    Json,
    extract::{Path, State},
};
use hoplet_api::{AppEnvironment, AppEnvironmentSetting, ErrorBody};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{Admin, Auth},
    error::{ApiError, ApiResult},
    state::AppState,
};

const INTERACTIVE: &str =
    "manage app environments from the dashboard, Hoplet Desktop, or a paired CLI";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(get_app_environment, set_app_environment))
}

/// The app's name and classification. Previews have none of their own.
async fn load(state: &AppState, org_id: &str, id: &str) -> ApiResult<(String, AppEnvironment)> {
    let (name, environment, parent): (String, String, Option<String>) = sqlx::query_as(
        "SELECT name, environment, parent_app_id FROM apps WHERE id = ? AND org_id = ?",
    )
    .bind(id)
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("app"))?;
    if parent.is_some() {
        return Err(ApiError::Validation(
            "a preview is always in the preview environment".into(),
        ));
    }
    // Anything unrecognised gets the stricter rules.
    let environment = if environment == AppEnvironment::Staging.as_str() {
        AppEnvironment::Staging
    } else {
        AppEnvironment::Production
    };
    Ok((name, environment))
}

/// Whether an app counts as production or staging. Admin only, in person.
#[utoipa::path(get, path = "/api/v1/apps/{id}/environment", tag = "apps",
    params(("id" = String, Path)),
    responses((status = 200, body = AppEnvironmentSetting), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn get_app_environment(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<Json<AppEnvironmentSetting>> {
    auth.require_interactive(INTERACTIVE)?;
    let (_, environment) = load(&state, &auth.org_id, &id).await?;
    Ok(Json(AppEnvironmentSetting { environment }))
}

/// Mark an app as production or staging. Agent policies and webhook filters
/// use the new value immediately. Admin only, in person.
#[utoipa::path(put, path = "/api/v1/apps/{id}/environment", tag = "apps",
    params(("id" = String, Path)), request_body = AppEnvironmentSetting,
    responses((status = 200, body = AppEnvironmentSetting), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn set_app_environment(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
    Json(req): Json<AppEnvironmentSetting>,
) -> ApiResult<Json<AppEnvironmentSetting>> {
    auth.require_interactive(INTERACTIVE)?;
    let (name, current) = load(&state, &auth.org_id, &id).await?;
    if current != req.environment {
        sqlx::query(
            "UPDATE apps SET environment = ?, updated_at = ?
              WHERE id = ? AND org_id = ? AND parent_app_id IS NULL",
        )
        .bind(req.environment.as_str())
        .bind(crate::state::now())
        .bind(&id)
        .bind(&auth.org_id)
        .execute(&state.db)
        .await?;
        let detail = format!("{} -> {}", current.as_str(), req.environment.as_str());
        auth.audit(
            &state,
            "app.environment_changed",
            Some(&name),
            Some(&detail),
        )
        .await?;
    }
    Ok(Json(req))
}

#[cfg(test)]
mod tests {
    use reqwest::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::state::{AppState, test_support::*};

    async fn call(
        base: &str,
        method: Method,
        app: &str,
        token: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let mut req = reqwest::Client::new()
            .request(method, format!("{base}/api/v1/apps/{app}/environment"))
            .bearer_auth(token);
        if token == "hoplet_oa_env" {
            req = req.header(
                crate::remote_mcp::INTERNAL_HEADER,
                crate::remote_mcp::internal_secret(),
            );
        }
        if !body.is_null() {
            req = req.json(&body);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        (status, res.json().await.unwrap_or(Value::Null))
    }

    async fn setup() -> (tempfile::TempDir, AppState, String) {
        let (dir, state, _) = test_state().await;
        sqlx::raw_sql(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, image, port, status, webhook_secret)
                 VALUES ('web', 'org', 'project', 'web', 'web', 'image', 'nginx', 80, 'stopped', 'x');
             INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, image, port, status, webhook_secret, parent_app_id, preview_name)
                 VALUES ('pr', 'org', 'project', 'web-pr', 'web-pr', 'image', 'nginx', 80, 'stopped', 'x', 'web', 'pr');",
        )
        .execute(&state.db)
        .await
        .unwrap();
        for (token, role, kind) in [
            ("hoplet_api", "admin", "api"),
            ("hoplet_oauth", "admin", "oauth"),
            ("hoplet_dev", "developer", "device"),
        ] {
            sqlx::query(
                "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
                 VALUES (?, 'org', 'owner', ?, ?, 'hoplet_x', ?, ?)",
            )
            .bind(token)
            .bind(token)
            .bind(crate::crypto::hash_token(token))
            .bind(role)
            .bind(kind)
            .execute(&state.db)
            .await
            .unwrap();
        }
        let (base, _) = serve(crate::routes::app(state.clone())).await;
        crate::remote_mcp::set_enabled(&state.db, true)
            .await
            .unwrap();
        attach_oauth_connection(&state, "hoplet_oauth", &base).await;
        sqlx::query(
            "INSERT INTO oauth_tokens(token_hash, token_id, kind, expires_at, created_at)
            VALUES (?, 'hoplet_oauth', 'access', '2099-01-01T00:00:00.000Z', ?)",
        )
        .bind(crate::crypto::hash_token("hoplet_oa_env"))
        .bind(crate::state::now())
        .execute(&state.db)
        .await
        .unwrap();
        (dir, state, base)
    }

    async fn stored(state: &AppState) -> (String, i64) {
        sqlx::query_as(
            "SELECT environment,
                    (SELECT COUNT(*) FROM audit_log WHERE action = 'app.environment_changed')
               FROM apps WHERE id = 'web'",
        )
        .fetch_one(&state.db)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn an_admin_classifies_an_app_and_it_is_audited_once() {
        let (_dir, state, base) = setup().await;
        let (st, got) = call(&base, Method::GET, "web", TOKEN, Value::Null).await;
        assert_eq!(st, StatusCode::OK, "{got}");
        assert_eq!(got["environment"], "production");
        for _ in 0..2 {
            let body = json!({ "environment": "staging" });
            let (st, got) = call(&base, Method::PUT, "web", TOKEN, body).await;
            assert_eq!(st, StatusCode::OK, "{got}");
        }
        assert_eq!(stored(&state).await, ("staging".into(), 1));
    }

    #[tokio::test]
    async fn agents_developers_previews_and_preview_values_are_refused() {
        let (_dir, state, base) = setup().await;
        let staging = json!({ "environment": "staging" });
        for token in ["hoplet_api", "hoplet_oa_env", "hoplet_dev"] {
            for method in [Method::GET, Method::PUT] {
                let (st, _) = call(&base, method, "web", token, staging.clone()).await;
                assert_eq!(st, StatusCode::FORBIDDEN, "{token}");
            }
        }
        let (st, _) = call(&base, Method::PUT, "pr", TOKEN, staging.clone()).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        let body = json!({ "environment": "preview" });
        let (st, _) = call(&base, Method::PUT, "web", TOKEN, body).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        let (st, _) = call(&base, Method::PUT, "missing", TOKEN, staging).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(stored(&state).await, ("production".into(), 0));
    }
}
