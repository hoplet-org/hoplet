//! The organization's GitHub App: create it through GitHub's manifest flow,
//! list the repositories it can read, and receive its webhook events.

use std::net::SocketAddr;

use axum::{
    Json,
    body::Bytes,
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, StatusCode, header},
};
use hoplet_api::{
    CreatePreviewRequest, ErrorBody, GithubAppInfo, GithubBranch, GithubCloneToken, GithubManifest,
    GithubManifestComplete, GithubManifestRequest, GithubPushResult, GithubRepo, GithubStatus,
    TlsMode,
};
use sqlx::Row;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{self, Admin, Auth, Developer, Viewer},
    crypto::random_token,
    error::{ApiError, ApiResult},
    github, previews, proxy,
    routes::hooks::verify_hmac,
    state::{AppState, now},
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(status, disconnect))
        .routes(routes!(manifest))
        .routes(routes!(complete))
        .routes(routes!(repos))
        .routes(routes!(branches))
        .routes(routes!(clone_token))
        .routes(routes!(push_hook))
}

fn hook_path(org_id: &str) -> String {
    format!("/api/v1/hooks/github/{org_id}")
}

/// The GitHub App connected to this organization, if any.
#[utoipa::path(get, path = "/api/v1/github", tag = "github",
    responses((status = 200, body = GithubStatus)))]
async fn status(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
) -> ApiResult<Json<GithubStatus>> {
    load_status(&state, &auth.org_id).await.map(Json)
}

async fn load_status(state: &AppState, org_id: &str) -> ApiResult<GithubStatus> {
    let app = sqlx::query(
        "SELECT name, slug, html_url, owner, created_at, events FROM github_apps WHERE org_id = ?",
    )
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?
    .map(|r| {
        let html_url: String = r.get("html_url");
        GithubAppInfo {
            name: r.get("name"),
            slug: r.get("slug"),
            install_url: format!("{html_url}/installations/new"),
            html_url,
            owner: r.get("owner"),
            created_at: r.get("created_at"),
            events: serde_json::from_str(r.get("events")).unwrap_or_default(),
        }
    });
    let webhook_url = hook_path(org_id);
    let webhook_full_url = dashboard_origin(state)
        .await?
        .map(|origin| format!("{origin}{webhook_url}"));
    Ok(GithubStatus {
        app,
        poll_interval: state.config.poll_interval,
        webhook_url,
        github_web: Some(state.config.github_web.trim_end_matches('/').to_string()),
        webhook_full_url,
    })
}

/// Forget the GitHub App. The App itself stays on GitHub until you delete it there.
#[utoipa::path(delete, path = "/api/v1/github", tag = "github",
    responses((status = 204), (status = 404, body = ErrorBody)))]
async fn disconnect(State(state): State<AppState>, auth: Auth<Admin>) -> ApiResult<StatusCode> {
    auth.require_interactive(
        "sign in to the dashboard or Hoplet Desktop to disconnect the GitHub App",
    )?;
    let done = sqlx::query("DELETE FROM github_apps WHERE org_id = ?")
        .bind(&auth.org_id)
        .execute(&state.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound("no GitHub App is connected"));
    }
    github::forget_tokens(&auth.org_id);
    auth.audit(&state, "github.disconnected", None, None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn valid_github_login(s: &str) -> bool {
    (1..=39).contains(&s.len())
        && !s.starts_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Validates an optional native-client loopback redirect URL for GitHub's manifest callback.
fn validate_loopback_redirect_url(raw: &str) -> ApiResult<String> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| ApiError::Validation("redirect_url is not a valid URL".into()))?;
    if parsed.scheme() != "http"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_none()
        || !matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
    {
        return Err(ApiError::Validation(
            "redirect_url must be a local loopback URL (http://127.0.0.1:<port>/callback)".into(),
        ));
    }
    Ok(trimmed.to_string())
}

async fn dashboard_origin(state: &AppState) -> ApiResult<Option<String>> {
    Ok(proxy::dashboard_domain(&state.db).await?.map(|domain| {
        let scheme = if domain.tls_mode == TlsMode::Off {
            "http"
        } else {
            "https"
        };
        format!("{scheme}://{}", domain.host)
    }))
}

fn request_origin(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .filter(|o| o.starts_with("https://") || o.starts_with("http://"))
        .map(|origin| origin.trim_end_matches('/').to_string())
}

async fn resolve_public_origin(
    state: &AppState,
    headers: &HeaderMap,
    peer: std::net::IpAddr,
) -> ApiResult<String> {
    if let Some(origin) = dashboard_origin(state)
        .await?
        .or_else(|| request_origin(headers))
    {
        return Ok(origin);
    }
    host_origin(state, headers, peer)
}

async fn resolve_browser_origin(
    state: &AppState,
    headers: &HeaderMap,
    peer: std::net::IpAddr,
) -> ApiResult<String> {
    if let Some(origin) = request_origin(headers) {
        return Ok(origin);
    }
    if let Some(origin) = dashboard_origin(state).await? {
        return Ok(origin);
    }
    host_origin(state, headers, peer)
}

fn host_origin(state: &AppState, headers: &HeaderMap, peer: std::net::IpAddr) -> ApiResult<String> {
    let host = if peer.is_loopback() {
        headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
    } else {
        headers.get(header::HOST)
    };
    let host = host
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|h| !h.is_empty());
    let Some(host) = host else {
        return Err(ApiError::Validation(
            "could not determine server origin for GitHub App manifest".into(),
        ));
    };
    let scheme = if auth::is_https(state, headers, Some(peer)) {
        "https"
    } else {
        "http"
    };
    Ok(format!("{scheme}://{host}"))
}

/// Start creating a GitHub App. The browser posts `manifest` to `post_url`;
/// GitHub then redirects back to `/settings/github/callback` (or the validated
/// loopback `redirect_url` for Hoplet Desktop).
#[utoipa::path(post, path = "/api/v1/github/manifest", tag = "github",
    request_body = GithubManifestRequest,
    responses((status = 200, body = GithubManifest), (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn manifest(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<GithubManifestRequest>,
) -> ApiResult<Json<GithubManifest>> {
    auth.require_interactive("sign in to the dashboard or Hoplet Desktop to connect a GitHub App")?;
    let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM github_apps WHERE org_id = ?")
        .bind(&auth.org_id)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(ApiError::Conflict(
            "a GitHub App is already connected; disconnect it first".into(),
        ));
    }
    let origin = resolve_public_origin(&state, &headers, addr.ip()).await?;
    let redirect_url = match req
        .redirect_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => validate_loopback_redirect_url(custom)?,
        None => format!(
            "{}/settings/github/callback",
            resolve_browser_origin(&state, &headers, addr.ip()).await?
        ),
    };
    let organization = req
        .organization
        .map(|o| o.trim().to_string())
        .filter(|o| !o.is_empty());
    if let Some(o) = &organization
        && !valid_github_login(o)
    {
        return Err(ApiError::Validation(
            "that is not a GitHub organization name".into(),
        ));
    }
    let manifest = serde_json::json!({
        "name": format!("Hoplet {}", &random_token(4)[..6]),
        "url": origin,
        "hook_attributes": { "url": format!("{origin}{}", hook_path(&auth.org_id)), "active": true },
        "redirect_url": redirect_url,
        "public": false,
        "default_permissions": { "contents": "read", "metadata": "read", "pull_requests": "read" },
        "default_events": ["push", "pull_request"],
    });
    let flow = github::issue_state(&auth.org_id, &auth.user_id);
    let web = &state.config.github_web;
    let post_url = match &organization {
        Some(o) => format!("{web}/organizations/{o}/settings/apps/new?state={flow}"),
        None => format!("{web}/settings/apps/new?state={flow}"),
    };
    Ok(Json(GithubManifest {
        post_url,
        manifest: manifest.to_string(),
    }))
}

/// Finish creating the GitHub App with the code GitHub redirected back with.
#[utoipa::path(post, path = "/api/v1/github/manifest/complete", tag = "github",
    request_body = GithubManifestComplete,
    responses((status = 200, body = GithubStatus), (status = 400, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 503, body = ErrorBody)))]
async fn complete(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Json(req): Json<GithubManifestComplete>,
) -> ApiResult<Json<GithubStatus>> {
    auth.require_interactive("sign in to the dashboard or Hoplet Desktop to connect a GitHub App")?;
    if !github::take_state(&req.state, &auth.org_id, &auth.user_id) {
        return Err(ApiError::Validation(
            "this GitHub link expired or was not started by you; start again".into(),
        ));
    }
    let conv = github::convert_manifest(&state, &req.code)
        .await
        .map_err(|e| ApiError::Unavailable(format!("{e:#}")))?;
    let webhook_secret = conv
        .webhook_secret
        .ok_or_else(|| ApiError::Unavailable("GitHub did not return a webhook secret".into()))?;
    let done = sqlx::query(
        "INSERT OR IGNORE INTO github_apps
           (org_id, app_id, slug, name, html_url, owner, client_id, client_secret,
            webhook_secret, private_key, created_by, created_at, events)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&auth.org_id)
    .bind(conv.id)
    .bind(&conv.slug)
    .bind(&conv.name)
    .bind(&conv.html_url)
    .bind(&conv.owner.login)
    .bind(&conv.client_id)
    .bind(state.vault.encrypt(&conv.client_secret)?)
    .bind(state.vault.encrypt(&webhook_secret)?)
    .bind(state.vault.encrypt(&conv.pem)?)
    .bind(&auth.user_id)
    .bind(now())
    .bind(serde_json::to_string(&conv.events).map_err(anyhow::Error::from)?)
    .execute(&state.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "a GitHub App is already connected".into(),
        ));
    }
    auth.audit(&state, "github.connected", Some(&conv.slug), None)
        .await?;
    load_status(&state, &auth.org_id).await.map(Json)
}

/// Repositories the GitHub App is installed on.
#[utoipa::path(get, path = "/api/v1/github/repos", tag = "github",
    responses((status = 200, body = Vec<GithubRepo>), (status = 503, body = ErrorBody)))]
async fn repos(
    State(state): State<AppState>,
    auth: Auth<Developer>,
) -> ApiResult<Json<Vec<GithubRepo>>> {
    github::installed_repos(&state, &auth.org_id)
        .await
        .map(Json)
        .map_err(|e| ApiError::Unavailable(format!("{e:#}")))
}

/// Branches of one repository the GitHub App is installed on, default first.
#[utoipa::path(get, path = "/api/v1/github/repos/{owner}/{repo}/branches", tag = "github",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses((status = 200, body = Vec<GithubBranch>), (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody)))]
async fn branches(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path((owner, repo)): Path<(String, String)>,
) -> ApiResult<Json<Vec<GithubBranch>>> {
    let ok = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !ok(&owner) || !ok(&repo) {
        return Err(ApiError::validation("not a GitHub repository name"));
    }
    match github::branches(&state, &auth.org_id, &owner, &repo).await {
        Ok(Some(list)) => Ok(Json(list)),
        Ok(None) => Err(ApiError::NotFound("repository")),
        Err(e) => Err(ApiError::Unavailable(format!("{e:#}"))),
    }
}

/// Issue a short-lived read-only GitHub App installation token scoped to a single repository
/// so interactive paired devices (Hoplet Desktop) can shallow-clone a private repo for a local build.
#[utoipa::path(post, path = "/api/v1/github/repos/{owner}/{repo}/clone-token", tag = "github",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses((status = 200, body = GithubCloneToken), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 503, body = ErrorBody)))]
async fn clone_token(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path((owner, repo)): Path<(String, String)>,
) -> ApiResult<Json<GithubCloneToken>> {
    auth.require_interactive(
        "sign in via Hoplet Desktop or the dashboard to mint a local-build clone token",
    )?;
    let ok = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !ok(&owner) || !ok(&repo) {
        return Err(ApiError::validation("not a GitHub repository name"));
    }
    let Some(token) = github::repo_token(&state, &auth.org_id, &owner, &repo)
        .await
        .map_err(|e| ApiError::Unavailable(format!("{e:#}")))?
    else {
        return Err(ApiError::NotFound("repository"));
    };
    let full = format!("{owner}/{repo}");
    auth.audit(&state, "github.clone_token", Some(&full), None)
        .await?;
    let clone_url = format!("{}/{owner}/{repo}.git", state.config.github_web);
    Ok(Json(GithubCloneToken { token, clone_url }))
}

/// Push and pull request events from the organization's GitHub App.
#[utoipa::path(post, path = "/api/v1/hooks/github/{org_id}", tag = "github",
    params(("org_id" = String, Path)),
    request_body(content = String, description = "A GitHub webhook delivery."),
    responses((status = 202, body = GithubPushResult), (status = 200, body = GithubPushResult),
        (status = 401, body = ErrorBody)))]
async fn push_hook(
    State(state): State<AppState>,
    Path(org_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<GithubPushResult>)> {
    let creds = github::creds(&state, &org_id).await?;
    // Same answer for an unknown organization and a bad signature.
    // GitHub App webhooks always use HMAC-SHA256; never accept plain X-Gitlab-Token.
    if !creds.is_some_and(|c| verify_hmac(&c.webhook_secret, &headers, &body)) {
        return Err(ApiError::Unauthorized);
    };
    let skip = |why: &str| Ok(webhook_result(Vec::new(), Some(why.into())));
    let header = |n: &str| headers.get(n).and_then(|v| v.to_str().ok());
    if let Some(id) = header("x-github-delivery")
        && !github::first_delivery(&state, &id.chars().take(64).collect::<String>()).await?
    {
        return skip("this delivery was already handled");
    }
    let event = match header("x-github-event") {
        Some(event @ ("push" | "pull_request")) => event,
        _ => return skip("not a push or pull request event"),
    };
    let Ok(ev) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return Err(ApiError::Validation("the body is not JSON".into()));
    };
    if event == "pull_request" {
        let (ids, skipped) = handle_pull_request(&state, &org_id, &ev).await?;
        return Ok(webhook_result(ids, skipped));
    }
    if ev["deleted"].as_bool() == Some(true) {
        return skip("the branch was deleted");
    }
    let Some(branch) = ev["ref"]
        .as_str()
        .and_then(|r| r.strip_prefix("refs/heads/"))
    else {
        return skip("not a branch push");
    };
    let sha = ev["after"].as_str().filter(|s| s.len() == 40);
    let full_name = ev["repository"]["full_name"].as_str().unwrap_or_default();
    let default_branch = ev["repository"]["default_branch"]
        .as_str()
        .unwrap_or("main");
    let apps = github::apps_for_push(&state, &org_id, full_name, branch, default_branch).await?;
    if apps.is_empty() {
        return skip("no app deploys this branch on push");
    }
    let mut ids = Vec::new();
    let mut why = None;
    for app_id in apps {
        match github::deploy_commit(&state, &org_id, &app_id, sha, "github").await? {
            Ok(id) => ids.push(id),
            Err(w) => why = Some(w),
        }
    }
    Ok(webhook_result(ids, why))
}

fn webhook_result(
    ids: Vec<String>,
    skipped: Option<String>,
) -> (StatusCode, Json<GithubPushResult>) {
    let code = if ids.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    (
        code,
        Json(GithubPushResult {
            skipped: if ids.is_empty() { skipped } else { None },
            deployment_ids: ids,
        }),
    )
}

async fn handle_pull_request(
    state: &AppState,
    org_id: &str,
    event: &serde_json::Value,
) -> ApiResult<(Vec<String>, Option<String>)> {
    let skip = |why: &str| Ok((Vec::new(), Some(why.into())));
    let closed = match event["action"].as_str() {
        Some("closed") => true,
        Some("opened" | "reopened" | "synchronize") => false,
        _ => return skip("pull request action has no preview work"),
    };
    let pr = &event["pull_request"];
    let (Some(number), Some(repository)) = (
        event["number"].as_u64().or_else(|| pr["number"].as_u64()),
        event["repository"]["full_name"].as_str(),
    ) else {
        return skip("pull request number or repository is missing");
    };
    let head_ref = pr["head"]["ref"]
        .as_str()
        .filter(|branch| !branch.is_empty());
    if !closed {
        let head_repo = pr["head"]["repo"]["full_name"].as_str();
        let base_repo = pr["base"]["repo"]["full_name"].as_str();
        if !head_repo.is_some_and(|head| {
            base_repo.is_some_and(|base| {
                head.eq_ignore_ascii_case(base) && base.eq_ignore_ascii_case(repository)
            })
        }) {
            return skip("fork pull requests are skipped for preview security");
        }
        if head_ref.is_none() {
            return skip("pull request head branch is missing");
        }
    }

    let apps: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, project_id, name, slug, git_url FROM apps
         WHERE org_id = ? AND parent_app_id IS NULL AND source_kind = 'git' AND git_url IS NOT NULL",
    )
    .bind(org_id)
    .fetch_all(&state.db)
    .await?;
    let req = CreatePreviewRequest {
        preview_name: format!("pr-{number}"),
        git_branch: head_ref.map(str::to_owned),
        pr_number: Some(number),
        defer_deploy: false,
        ..Default::default()
    };
    let mut ids = Vec::new();
    let mut deleted = false;
    let mut skipped = "no app enables automatic previews for this pull request".to_owned();
    for (id, project_id, name, slug, url) in apps {
        if !github::parse_repo(&state.config.github_web, &url)
            .is_some_and(|(owner, repo)| format!("{owner}/{repo}").eq_ignore_ascii_case(repository))
        {
            continue;
        }
        let Some(cfg) = previews::load_config(state, &project_id).await? else {
            continue;
        };
        if !cfg.auto
            || (!cfg.services.is_empty()
                && !cfg
                    .services
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(&name) || s.eq_ignore_ascii_case(&slug)))
        {
            continue;
        }
        if closed {
            match previews::delete_preview(
                state,
                org_id,
                &Default::default(),
                &id,
                &req.preview_name,
            )
            .await
            {
                Ok(()) => deleted = true,
                Err(ApiError::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        } else {
            match previews::create_or_update_preview(state, org_id, &Default::default(), &id, &req)
                .await
            {
                Ok((_, deployment_id)) => ids.extend(deployment_id),
                Err(ApiError::Conflict(why)) => skipped = why,
                Err(e) => return Err(e),
            }
        }
    }
    let skipped = if closed {
        (!deleted).then(|| "no active preview for this pull request".to_owned())
    } else {
        ids.is_empty().then_some(skipped)
    };
    Ok((ids, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        new_id,
        test_support::{TOKEN, serve, test_state},
    };
    use axum::{Router, routing::post};
    use hmac::{Hmac, KeyInit, Mac};
    use serde_json::{Value, json};
    use sha2::Sha256;
    use std::sync::Arc;

    #[tokio::test]
    async fn manifest_and_status_use_public_webhook_and_browser_redirect_origins() {
        let (_dir, mut state, _) = test_state().await;
        let mock = Router::new().route(
            "/app-manifests/{code}/conversions",
            post(|Path(code): Path<String>| async move {
                let mut payload = json!({
                    "id": 22, "slug": "hoplet-test", "name": "Hoplet Test",
                    "html_url": "https://github.com/apps/hoplet-test",
                    "owner": {"login": "acme"}, "client_id": "client",
                    "client_secret": "test-client-secret", "webhook_secret": "test-hook-secret",
                    "pem": "unused"
                });
                if code == "explicit" {
                    payload["events"] = json!(["push"]);
                }
                Json(payload)
            }),
        );
        let (github_api, mock_task) = serve(mock).await;
        let config = Arc::make_mut(&mut state.config);
        config.github_api = github_api;
        config.github_web = "https://github.example".into();
        proxy::store_dashboard_domain(&state.db, Some("hoplet.example.com"), TlsMode::Internal)
            .await
            .unwrap();
        assert_eq!(
            github::convert_manifest(&state, "explicit")
                .await
                .unwrap()
                .events,
            ["push"]
        );

        let (url, server_task) = serve(crate::routes::app(state.clone())).await;
        let client = reqwest::Client::new();
        let manifest: GithubManifest = client
            .post(format!("{url}/api/v1/github/manifest"))
            .bearer_auth(TOKEN)
            .header("origin", "http://localhost:8080")
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let body: Value = serde_json::from_str(&manifest.manifest).unwrap();
        assert_eq!(body["url"], "https://hoplet.example.com");
        assert_eq!(
            body["hook_attributes"]["url"],
            "https://hoplet.example.com/api/v1/hooks/github/org"
        );
        assert_eq!(
            body["redirect_url"],
            "http://localhost:8080/settings/github/callback"
        );
        assert_eq!(body["default_permissions"]["pull_requests"], "read");
        assert_eq!(body["default_events"], json!(["push", "pull_request"]));

        let flow = manifest.post_url.split_once("?state=").unwrap().1;
        let result: GithubStatus = client
            .post(format!("{url}/api/v1/github/manifest/complete"))
            .bearer_auth(TOKEN)
            .json(&json!({"code": "implicit", "state": flow}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(result.app.unwrap().events, ["push", "pull_request"]);
        assert_eq!(result.webhook_url, "/api/v1/hooks/github/org");
        assert_eq!(
            result.webhook_full_url.as_deref(),
            Some("https://hoplet.example.com/api/v1/hooks/github/org")
        );
        assert_eq!(result.github_web.as_deref(), Some("https://github.example"));
        server_task.abort();
        mock_task.abort();
    }

    async fn deliver_pr(
        state: &AppState,
        action: &str,
        head: &str,
        head_repo: Option<&str>,
    ) -> (StatusCode, GithubPushResult) {
        let payload = json!({
            "action": action, "number": 42, "repository": {"full_name": "acme/site"},
            "pull_request": {
                "head": {"ref": head, "repo": head_repo.map(|name| json!({"full_name": name}))},
                "base": {"repo": {"full_name": "acme/site"}}
            },
        });
        let body = Bytes::from(payload.to_string());
        let mut mac = Hmac::<Sha256>::new_from_slice(b"test-hook-secret").unwrap();
        mac.update(&body);
        let signature = hex::encode(mac.finalize().into_bytes());
        let mut headers = HeaderMap::new();
        headers.insert("x-github-event", "pull_request".parse().unwrap());
        headers.insert("x-github-delivery", new_id().parse().unwrap());
        headers.insert(
            "x-hub-signature-256",
            format!("sha256={signature}").parse().unwrap(),
        );
        let (status, Json(result)) =
            push_hook(State(state.clone()), Path("org".into()), headers, body)
                .await
                .unwrap();
        (status, result)
    }

    #[tokio::test]
    async fn pull_request_webhook_deploys_only_same_repo_selected_previews_and_closes_them() {
        let (_dir, state, _) = test_state().await;
        let secret = state.vault.encrypt("test-hook-secret").unwrap();
        sqlx::query(
            "INSERT INTO github_apps (org_id, app_id, slug, name, html_url, owner, client_id,
                                      client_secret, webhook_secret, private_key)
             VALUES ('org', 1, 'hoplet', 'Hoplet', '', 'acme', '', ?, ?, ?)",
        )
        .bind(&secret)
        .bind(&secret)
        .bind(&secret)
        .execute(&state.db)
        .await
        .unwrap();
        assert_eq!(
            load_status(&state, "org")
                .await
                .unwrap()
                .app
                .unwrap()
                .events,
            ["push"]
        );
        sqlx::query(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, git_url, webhook_secret)
             VALUES ('app', 'org', 'project', 'Web', 'web', 'git', 'https://github.com/acme/site.git', ''),
                    ('off', 'org', 'project', 'Other', 'other', 'git', 'https://github.com/acme/site', ''),
                    ('unrelated', 'org', 'project', 'Web', 'unrelated', 'git', 'https://github.com/acme/other', '')",
        )
        .execute(&state.db).await.unwrap();
        let spec = hoplet_config::parse_toml(
            "version = 2\n[previews]\ndomain = \"example.test\"\nauto = true\nservices = [\"Web\"]",
        )
        .unwrap()
        .spec;
        sqlx::query(
            "INSERT INTO spec_revisions (id, project_id, revision, hash, spec_json, origin, summary, created_at)
             VALUES ('rev', 'project', 1, '', ?, 'api', '', '')",
        )
        .bind(serde_json::to_string(&spec).unwrap())
        .execute(&state.db).await.unwrap();

        let (status, ignored) =
            deliver_pr(&state, "labeled", "feature/open", Some("acme/site")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(ignored.skipped.is_some());
        for head_repo in [None, Some("fork/site")] {
            let (status, fork) = deliver_pr(&state, "opened", "feature/open", head_repo).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                fork.skipped.as_deref(),
                Some("fork pull requests are skipped for preview security")
            );
        }
        let preview_count = || {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM apps WHERE parent_app_id IS NOT NULL",
            )
            .fetch_one(&state.db)
        };
        assert_eq!(preview_count().await.unwrap(), 0);
        let (status, opened) =
            deliver_pr(&state, "opened", "feature/open", Some("ACME/SITE")).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(opened.deployment_ids.len(), 1);
        assert_eq!(preview_count().await.unwrap(), 1);
        let preview = previews::list_previews(&state, "org", "app")
            .await
            .unwrap()
            .remove(0);
        assert_eq!(preview.preview_name, "pr-42");
        assert_eq!(preview.pr_number, Some(42));
        assert_eq!(preview.git_branch.as_deref(), Some("feature/open"));
        assert_eq!(preview.status, hoplet_api::AppStatus::Deploying);

        sqlx::query("UPDATE deployments SET status = 'failed' WHERE id = ?")
            .bind(&opened.deployment_ids[0])
            .execute(&state.db)
            .await
            .unwrap();
        let (status, updated) =
            deliver_pr(&state, "synchronize", "feature/updated", Some("acme/site")).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(updated.deployment_ids.len(), 1);
        let current = previews::list_previews(&state, "org", "app")
            .await
            .unwrap()
            .remove(0);
        assert_eq!(current.id, preview.id);
        assert_eq!(current.git_branch.as_deref(), Some("feature/updated"));

        let (status, closed) = deliver_pr(&state, "closed", "", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(closed.skipped.is_none());
        assert_eq!(preview_count().await.unwrap(), 0);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM deployments WHERE app_id = ?")
                .bind(&current.id)
                .fetch_one(&state.db)
                .await
                .unwrap(),
            0
        );
        let kinds: Vec<_> = state
            .events
            .since("org", 0)
            .into_iter()
            .map(|e| e.kind)
            .collect();
        assert_eq!(
            kinds,
            ["preview.created", "preview.updated", "preview.deleted"]
        );
        let (status, closed) = deliver_pr(&state, "closed", "", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            closed.skipped.as_deref(),
            Some("no active preview for this pull request")
        );
        let (status, reopened) =
            deliver_pr(&state, "reopened", "feature/updated", Some("acme/site")).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(reopened.deployment_ids.len(), 1);
    }

    #[test]
    fn loopback_redirect_url_validation() {
        assert!(validate_loopback_redirect_url("http://127.0.0.1:45123/callback").is_ok());
        assert!(validate_loopback_redirect_url("http://localhost:8080/callback").is_ok());
        assert!(validate_loopback_redirect_url("https://evil.example.com/callback").is_err());
        assert!(validate_loopback_redirect_url("http://127.0.0.1/callback").is_err());
        assert!(validate_loopback_redirect_url("http://user:pass@127.0.0.1:8080/cb").is_err());
        assert!(validate_loopback_redirect_url("https://127.0.0.1:8080/cb").is_err());
    }
}
