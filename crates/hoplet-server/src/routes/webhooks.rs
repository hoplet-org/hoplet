//! Event webhooks. Admin only, like alert channels: a webhook decides where
//! operational details leave the server.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderName, HeaderValue, StatusCode},
};
use hoplet_api::{
    CreateWebhookRequest, CreatedWebhook, ErrorBody, GithubDispatchMode, GithubWebhookTarget,
    UpdateWebhookRequest, Webhook, WebhookDelivery, WebhookDeliveryStatus, WebhookEvent,
    WebhookFilter, WebhookHeader, WebhookKind,
};
use sqlx::{Row, sqlite::SqliteRow};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    alerts,
    auth::{Admin, Auth},
    crypto::random_token,
    error::{ApiError, ApiResult},
    github,
    routes::auth::validate_name,
    state::{AppState, new_id, now},
    webhooks,
};

const MAX_WEBHOOKS: i64 = 20;
/// Changing or firing a target can send data somewhere new, so an agent or an
/// API token may not.
const INTERACTIVE: &str = "sign in to change or test webhooks; API tokens cannot";
const MAX_HEADERS: usize = 10;
const MAX_FILTER_IDS: usize = 100;
const DEFAULT_COOLDOWN: u32 = 300;
const DEFAULT_MAX_PER_HOUR: u32 = 12;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_webhooks, create_webhook))
        .routes(routes!(get_webhook, update_webhook, delete_webhook))
        .routes(routes!(test_webhook))
        .routes(routes!(list_deliveries))
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::Validation(message.into())
}

const COLUMNS: &str = "id, name, kind, url_host, headers_enc, github_json, events_json, \
    filter_json, cooldown_seconds, max_per_hour, enabled, last_attempt_at, last_success_at, \
    last_error, created_at";

fn from_row(state: &AppState, r: &SqliteRow) -> ApiResult<Webhook> {
    let internal = |e: serde_json::Error| ApiError::Internal(e.into());
    let header_names = match r.get::<Option<String>, _>("headers_enc") {
        None => Vec::new(),
        Some(enc) => serde_json::from_str::<Vec<WebhookHeader>>(&state.vault.decrypt(&enc)?)
            .map_err(internal)?
            .into_iter()
            .map(|h| h.name)
            .collect(),
    };
    Ok(Webhook {
        id: r.get("id"),
        name: r.get("name"),
        kind: if r.get::<String, _>("kind") == "github" {
            WebhookKind::Github
        } else {
            WebhookKind::Json
        },
        url_host: r.get("url_host"),
        header_names,
        github: r
            .get::<Option<String>, _>("github_json")
            .map(|j| serde_json::from_str(&j))
            .transpose()
            .map_err(internal)?,
        events: serde_json::from_str(r.get("events_json")).map_err(internal)?,
        filter: serde_json::from_str(r.get("filter_json")).map_err(internal)?,
        cooldown_seconds: r.get::<i64, _>("cooldown_seconds") as u32,
        max_per_hour: r.get::<i64, _>("max_per_hour") as u32,
        enabled: r.get::<i64, _>("enabled") != 0,
        last_attempt_at: r.get("last_attempt_at"),
        last_success_at: r.get("last_success_at"),
        last_error: r.get("last_error"),
        created_at: r.get("created_at"),
    })
}

async fn load(state: &AppState, org_id: &str, id: &str) -> ApiResult<Webhook> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM event_webhooks WHERE id = ? AND org_id = ?"
    )))
    .bind(id)
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("webhook not found"))?;
    from_row(state, &row)
}

fn check_events(events: &[WebhookEvent]) -> ApiResult<String> {
    let chosen: Vec<WebhookEvent> = WebhookEvent::ALL
        .into_iter()
        .filter(|e| events.contains(e))
        .collect();
    if chosen.is_empty() {
        return Err(invalid("pick at least one event"));
    }
    serde_json::to_string(&chosen).map_err(|e| ApiError::Internal(e.into()))
}

fn check_range(what: &str, value: u32, min: u32, max: u32) -> ApiResult<u32> {
    if (min..=max).contains(&value) {
        Ok(value)
    } else {
        Err(invalid(format!("{what} must be between {min} and {max}")))
    }
}

async fn check_filter(state: &AppState, org_id: &str, f: &WebhookFilter) -> ApiResult<String> {
    if f.project_ids.len() > MAX_FILTER_IDS || f.app_ids.len() > MAX_FILTER_IDS {
        return Err(invalid(format!(
            "pick at most {MAX_FILTER_IDS} projects or apps"
        )));
    }
    for id in &f.project_ids {
        sqlx::query_scalar::<_, i64>("SELECT 1 FROM projects WHERE id = ? AND org_id = ?")
            .bind(id)
            .bind(org_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound("project not found"))?;
    }
    for id in &f.app_ids {
        sqlx::query_scalar::<_, i64>("SELECT 1 FROM apps WHERE id = ? AND org_id = ?")
            .bind(id)
            .bind(org_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound("app not found"))?;
    }
    if f.environments
        .iter()
        .any(|e| !matches!(e.as_str(), "production" | "staging" | "preview"))
    {
        return Err(invalid("environments are production, staging or preview"));
    }
    serde_json::to_string(f).map_err(|e| ApiError::Internal(e.into()))
}

fn check_headers(headers: &[WebhookHeader]) -> ApiResult<()> {
    if headers.len() > MAX_HEADERS {
        return Err(invalid(format!("at most {MAX_HEADERS} custom headers")));
    }
    for h in headers {
        let name = HeaderName::from_bytes(h.name.as_bytes())
            .map_err(|_| invalid("a header name is not valid"))?;
        let reserved = matches!(
            name.as_str(),
            "host" | "content-length" | "content-type" | "transfer-encoding" | "connection"
        ) || name.as_str().starts_with("x-hoplet-");
        if reserved {
            return Err(invalid(format!("Hoplet sets the {name} header itself")));
        }
        if h.value.len() > 2048 || HeaderValue::from_str(&h.value).is_err() {
            return Err(invalid(format!("the value of {name} is not valid")));
        }
    }
    Ok(())
}

fn check_github(state: &AppState, t: &GithubWebhookTarget) -> ApiResult<String> {
    if let Some(repo) = &t.repository {
        let web = state.config.github_web.to_string();
        let web = web.trim_end_matches('/');
        if github::parse_repo(web, &format!("{web}/{repo}")).is_none() {
            return Err(invalid("write the repository as owner/name"));
        }
    }
    let plain = |s: &str| {
        !s.is_empty()
            && s.len() <= 255
            && !s.starts_with('.')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match (t.mode, &t.workflow) {
        (GithubDispatchMode::WorkflowDispatch, Some(w)) if plain(w) => {}
        (GithubDispatchMode::WorkflowDispatch, _) => {
            return Err(invalid("name the workflow file, such as triage.yml"));
        }
        (GithubDispatchMode::RepositoryDispatch, _) => {}
    }
    if t.git_ref
        .as_ref()
        .is_some_and(|r| r.is_empty() || r.len() > 255 || r.chars().any(char::is_control))
    {
        return Err(invalid("the branch or tag is not valid"));
    }
    serde_json::to_string(t).map_err(|e| ApiError::Internal(e.into()))
}

/// Event webhooks of this organization.
#[utoipa::path(get, path = "/api/v1/webhooks", tag = "webhooks",
    responses((status = 200, body = Vec<Webhook>)))]
async fn list_webhooks(
    State(state): State<AppState>,
    auth: Auth<Admin>,
) -> ApiResult<Json<Vec<Webhook>>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM event_webhooks WHERE org_id = ? ORDER BY created_at"
    )))
    .bind(&auth.org_id)
    .fetch_all(&state.db)
    .await?;
    rows.iter()
        .map(|r| from_row(&state, r))
        .collect::<ApiResult<_>>()
        .map(Json)
}

/// One event webhook.
#[utoipa::path(get, path = "/api/v1/webhooks/{id}", tag = "webhooks",
    params(("id" = String, Path)),
    responses((status = 200, body = Webhook), (status = 404, body = ErrorBody)))]
async fn get_webhook(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<Json<Webhook>> {
    load(&state, &auth.org_id, &id).await.map(Json)
}

/// Add a webhook. The signing secret of a `json` webhook is returned only here.
#[utoipa::path(post, path = "/api/v1/webhooks", tag = "webhooks",
    request_body = CreateWebhookRequest,
    responses((status = 201, body = CreatedWebhook), (status = 422, body = ErrorBody)))]
async fn create_webhook(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Json(req): Json<CreateWebhookRequest>,
) -> ApiResult<(StatusCode, Json<CreatedWebhook>)> {
    auth.require_interactive(INTERACTIVE)?;
    let name = validate_name("webhook name", &req.name, 60)?;
    let events = check_events(&req.events)?;
    let filter = check_filter(&state, &auth.org_id, &req.filter).await?;
    let cooldown = check_range(
        "the cooldown in seconds",
        req.cooldown_seconds.unwrap_or(DEFAULT_COOLDOWN),
        60,
        86_400,
    )?;
    let per_hour = check_range(
        "the hourly limit",
        req.max_per_hour.unwrap_or(DEFAULT_MAX_PER_HOUR),
        1,
        60,
    )?;
    let (mut url_enc, mut url_host, mut secret, mut headers_enc, mut github_json) =
        (None, None, None, None, None);
    let kind = match req.kind {
        WebhookKind::Json => {
            if req.github.is_some() {
                return Err(invalid("a json webhook has no GitHub target"));
            }
            let raw = req.url.as_deref().ok_or_else(|| invalid("enter a URL"))?;
            let url = alerts::validate_url(raw, false).map_err(|e| invalid(e.to_string()))?;
            url_host = url.host_str().map(str::to_owned);
            url_enc = Some(state.vault.encrypt(url.as_str())?);
            check_headers(&req.headers)?;
            if !req.headers.is_empty() {
                let json = serde_json::to_string(&req.headers)
                    .map_err(|e| ApiError::Internal(e.into()))?;
                headers_enc = Some(state.vault.encrypt(&json)?);
            }
            secret = Some(random_token(24));
            "json"
        }
        WebhookKind::Github => {
            if req.url.is_some() || !req.headers.is_empty() {
                return Err(invalid("a GitHub webhook has no URL or headers"));
            }
            let target = req
                .github
                .as_ref()
                .ok_or_else(|| invalid("choose how to trigger GitHub"))?;
            github_json = Some(check_github(&state, target)?);
            if github::creds(&state, &auth.org_id).await?.is_none() {
                return Err(invalid("connect GitHub first"));
            }
            "github"
        }
    };
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event_webhooks WHERE org_id = ?")
        .bind(&auth.org_id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_WEBHOOKS {
        return Err(invalid(format!(
            "an organization can have at most {MAX_WEBHOOKS} webhooks"
        )));
    }
    let id = new_id();
    let secret_enc = secret
        .as_deref()
        .map(|s| state.vault.encrypt(s))
        .transpose()?;
    sqlx::query(
        "INSERT INTO event_webhooks
           (id, org_id, name, kind, url_enc, url_host, secret_enc, headers_enc, github_json,
            events_json, filter_json, cooldown_seconds, max_per_hour, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth.org_id)
    .bind(&name)
    .bind(kind)
    .bind(url_enc)
    .bind(&url_host)
    .bind(secret_enc)
    .bind(headers_enc)
    .bind(github_json)
    .bind(events)
    .bind(filter)
    .bind(cooldown)
    .bind(per_hour)
    .bind(now())
    .execute(&state.db)
    .await?;
    auth.audit(&state, "webhook.create", Some(&id), url_host.as_deref())
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedWebhook {
            webhook: load(&state, &auth.org_id, &id).await?,
            signing_secret: secret,
        }),
    ))
}

/// Change a webhook or pause it.
#[utoipa::path(patch, path = "/api/v1/webhooks/{id}", tag = "webhooks",
    params(("id" = String, Path)), request_body = UpdateWebhookRequest,
    responses((status = 200, body = Webhook), (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
async fn update_webhook(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
    Json(req): Json<UpdateWebhookRequest>,
) -> ApiResult<Json<Webhook>> {
    auth.require_interactive(INTERACTIVE)?;
    let current = load(&state, &auth.org_id, &id).await?;
    let json_kind = current.kind == WebhookKind::Json;
    if json_kind && req.github.is_some() {
        return Err(invalid("a json webhook has no GitHub target"));
    }
    if !json_kind && (req.url.is_some() || req.headers.is_some()) {
        return Err(invalid("a GitHub webhook has no URL or headers"));
    }
    let name = req
        .name
        .as_deref()
        .map(|n| validate_name("webhook name", n, 60))
        .transpose()?;
    let events = req.events.as_deref().map(check_events).transpose()?;
    let filter = match &req.filter {
        Some(f) => Some(check_filter(&state, &auth.org_id, f).await?),
        None => None,
    };
    let cooldown = req
        .cooldown_seconds
        .map(|v| check_range("the cooldown in seconds", v, 60, 86_400))
        .transpose()?;
    let per_hour = req
        .max_per_hour
        .map(|v| check_range("the hourly limit", v, 1, 60))
        .transpose()?;
    let mut url_enc = None;
    if let Some(raw) = &req.url {
        let url = alerts::validate_url(raw, false).map_err(|e| invalid(e.to_string()))?;
        // Its secret, headers and earlier signatures belong to the receiver
        // they were made for, so only the path and query may change.
        let stored: String = sqlx::query_scalar("SELECT url_enc FROM event_webhooks WHERE id = ?")
            .bind(&id)
            .fetch_one(&state.db)
            .await?;
        let old = reqwest::Url::parse(&state.vault.decrypt(&stored)?)
            .map_err(|e| ApiError::Internal(e.into()))?;
        if url.origin() != old.origin() {
            return Err(invalid(
                "a webhook cannot move to another host; add a new one instead",
            ));
        }
        url_enc = Some(state.vault.encrypt(url.as_str())?);
    }
    let headers_enc = match &req.headers {
        Some(h) => {
            check_headers(h)?;
            let json = serde_json::to_string(h).map_err(|e| ApiError::Internal(e.into()))?;
            Some(state.vault.encrypt(&json)?)
        }
        None => None,
    };
    let github_json = req
        .github
        .as_ref()
        .map(|t| check_github(&state, t))
        .transpose()?;
    sqlx::query(
        "UPDATE event_webhooks
            SET name = COALESCE(?, name), url_enc = COALESCE(?, url_enc),
                headers_enc = COALESCE(?, headers_enc),
                github_json = COALESCE(?, github_json), events_json = COALESCE(?, events_json),
                filter_json = COALESCE(?, filter_json),
                cooldown_seconds = COALESCE(?, cooldown_seconds),
                max_per_hour = COALESCE(?, max_per_hour), enabled = COALESCE(?, enabled)
          WHERE id = ? AND org_id = ?",
    )
    .bind(name)
    .bind(url_enc)
    .bind(headers_enc)
    .bind(github_json)
    .bind(events)
    .bind(filter)
    .bind(cooldown)
    .bind(per_hour)
    .bind(req.enabled.map(i64::from))
    .bind(&id)
    .bind(&auth.org_id)
    .execute(&state.db)
    .await?;
    auth.audit(&state, "webhook.update", Some(&id), None)
        .await?;
    load(&state, &auth.org_id, &id).await.map(Json)
}

/// Remove a webhook and its delivery log.
#[utoipa::path(delete, path = "/api/v1/webhooks/{id}", tag = "webhooks",
    params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
async fn delete_webhook(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.require_interactive(INTERACTIVE)?;
    let done = sqlx::query("DELETE FROM event_webhooks WHERE id = ? AND org_id = ?")
        .bind(&id)
        .bind(&auth.org_id)
        .execute(&state.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound("webhook not found"));
    }
    auth.audit(&state, "webhook.delete", Some(&id), None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn delivery_from_row(r: &SqliteRow) -> WebhookDelivery {
    WebhookDelivery {
        id: r.get("id"),
        event_id: r.get("event_id"),
        event_type: r.get("event_type"),
        status: match r.get::<String, _>("status").as_str() {
            "delivered" => WebhookDeliveryStatus::Delivered,
            "failed" => WebhookDeliveryStatus::Failed,
            _ => WebhookDeliveryStatus::Pending,
        },
        attempts: r.get::<i64, _>("attempts") as u32,
        response_status: r
            .get::<Option<i64>, _>("response_status")
            .and_then(|s| u16::try_from(s).ok()),
        error: r.get("error"),
        next_attempt_at: r.get("next_attempt_at"),
        created_at: r.get("created_at"),
        finished_at: r.get("finished_at"),
    }
}

const DELIVERY_COLUMNS: &str = "id, event_id, event_type, status, attempts, response_status, \
    error, next_attempt_at, created_at, finished_at";

/// Send a test event now and report what happened.
#[utoipa::path(post, path = "/api/v1/webhooks/{id}/test", tag = "webhooks",
    params(("id" = String, Path)),
    responses((status = 200, body = WebhookDelivery), (status = 404, body = ErrorBody),
        (status = 429, body = ErrorBody)))]
async fn test_webhook(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<Json<WebhookDelivery>> {
    auth.require_interactive(INTERACTIVE)?;
    load(&state, &auth.org_id, &id).await?;
    let delivery = webhooks::send_test(&state, &auth.org_id, &id)
        .await?
        .ok_or(ApiError::RateLimited)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {DELIVERY_COLUMNS} FROM webhook_deliveries WHERE id = ?"
    )))
    .bind(delivery)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(delivery_from_row(&row)))
}

/// The newest 50 deliveries of a webhook.
#[utoipa::path(get, path = "/api/v1/webhooks/{id}/deliveries", tag = "webhooks",
    params(("id" = String, Path)),
    responses((status = 200, body = Vec<WebhookDelivery>), (status = 404, body = ErrorBody)))]
async fn list_deliveries(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<WebhookDelivery>>> {
    load(&state, &auth.org_id, &id).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {DELIVERY_COLUMNS} FROM webhook_deliveries
          WHERE webhook_id = ? ORDER BY created_at DESC, id DESC LIMIT 50"
    )))
    .bind(&id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.iter().map(delivery_from_row).collect()))
}
