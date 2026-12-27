//! Event webhooks: wake an agent or a CI workflow the moment something breaks.
//!
//! An event becomes one row per subscribed webhook in `webhook_deliveries`.
//! That table is the retry queue and also enforces the cooldown and hourly
//! limit, so a crash-looping app cannot wake an agent forever, even across
//! restarts. Payloads carry facts and redacted hints only, never logs,
//! environment values or raw error output.
//!
//! Generic targets are SSRF-checked like alert channels, on every attempt.
//! GitHub targets go to the configured GitHub API through the organization's
//! App, with a short-lived token scoped to one repository.

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use anyhow::{Context, Result};
use futures_util::{StreamExt, stream};
use hmac::{Hmac, KeyInit, Mac};
use hoplet_api::{
    GithubDispatchMode, GithubWebhookTarget, WebhookCrash, WebhookEvent, WebhookFilter,
    WebhookHeader, WebhookPayload, WebhookPlan, WebhookRef,
};
use serde_json::json;
use sha2::Sha256;
use sqlx::{Row, sqlite::SqliteRow};
use tokio::sync::Notify;

use crate::{
    alerts::{self, SafeDnsResolver},
    github,
    state::{AppState, new_id, now, ts},
};

/// The event type of the "send test" button.
pub const TEST_EVENT: &str = "webhook.test";
/// Attempts per delivery, the first one included.
const MAX_ATTEMPTS: u32 = 5;
/// Seconds to wait after the first, second, third and fourth failure.
const BACKOFF_SECS: [i64; 4] = [30, 120, 600, 3600];
const RETENTION: time::Duration = time::Duration::days(7);
const POLL: Duration = Duration::from_secs(5);

static WAKE: LazyLock<Notify> = LazyLock::new(Notify::new);

fn client(resolver: Option<Arc<SafeDnsResolver>>) -> reqwest::Client {
    let mut b = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        // A redirect could send the signed body somewhere the admin did not choose.
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("hoplet/", env!("CARGO_PKG_VERSION")));
    // A proxy from the environment would resolve names past the check.
    if let Some(r) = resolver {
        b = b.no_proxy().dns_resolver(r);
    }
    b.build().expect("static client settings are valid")
}

/// For webhook URLs. Unlike alert channels, no server setting opens this up.
static SAFE_CLIENT: LazyLock<reqwest::Client> =
    LazyLock::new(|| client(Some(Arc::new(SafeDnsResolver))));
/// Only for the GitHub API address the operator configured.
static OPEN_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| client(None));

/// Loopback receivers that unit tests may post to.
#[cfg(test)]
static TEST_RECEIVERS: LazyLock<std::sync::Mutex<Vec<String>>> = LazyLock::new(Default::default);

fn target(raw: &str) -> Result<(reqwest::Url, &'static reqwest::Client), SendError> {
    #[cfg(test)]
    if TEST_RECEIVERS
        .lock()
        .unwrap()
        .iter()
        .any(|base| raw.starts_with(&format!("{base}/")))
    {
        let url = raw.parse().map_err(|_| SendError::fatal("bad test URL"))?;
        return Ok((url, &OPEN_CLIENT));
    }
    let url = alerts::validate_url(raw, false)
        .map_err(|_| SendError::fatal("target address is not allowed"))?;
    Ok((url, &SAFE_CLIENT))
}

// ------------------------------------------------------------------- events

/// Something that happened, before it is matched against webhooks.
#[derive(Debug, Clone, Default)]
pub struct Event {
    /// Most specific first. A webhook gets the first one it subscribes to;
    /// the last one names the cooldown, so an OOM kill and a crash of the same
    /// app share it.
    pub types: Vec<WebhookEvent>,
    pub app_id: Option<String>,
    pub database_id: Option<String>,
    pub project_id: Option<String>,
    pub plan: Option<WebhookPlan>,
    pub summary: String,
    pub exit_code: Option<i64>,
    pub oom_killed: bool,
    /// About the whole server, so filters do not apply.
    pub server_wide: bool,
}

impl Event {
    pub fn crash(app_id: &str, oom_killed: bool, exit_code: Option<i64>) -> Self {
        let mut types = vec![WebhookEvent::AppCrashed];
        if oom_killed {
            types.insert(0, WebhookEvent::AppOomKilled);
        }
        Self {
            types,
            app_id: Some(app_id.into()),
            summary: if oom_killed {
                "An app was killed for running out of memory".into()
            } else {
                "An app crashed".into()
            },
            exit_code,
            oom_killed,
            ..Default::default()
        }
    }

    pub fn deploy_failed(app_id: &str, healthcheck: bool) -> Self {
        let mut types = vec![WebhookEvent::DeployFailed];
        if healthcheck {
            types.insert(0, WebhookEvent::AppHealthcheckFailed);
        }
        Self {
            types,
            app_id: Some(app_id.into()),
            summary: if healthcheck {
                "A deployment did not pass its health check".into()
            } else {
                "A deployment failed".into()
            },
            ..Default::default()
        }
    }

    /// `database_id` is unset when the off-site storage itself is failing.
    pub fn backup_failed(database_id: Option<&str>) -> Self {
        Self {
            types: vec![WebhookEvent::BackupFailed],
            database_id: database_id.map(Into::into),
            summary: "A backup failed".into(),
            server_wide: database_id.is_none(),
            ..Default::default()
        }
    }

    pub fn plan_approval(project_id: &str, plan_id: &str, approval_url: Option<String>) -> Self {
        Self {
            types: vec![WebhookEvent::PlanApprovalRequested],
            project_id: Some(project_id.into()),
            plan: Some(WebhookPlan {
                id: plan_id.into(),
                approval_url,
            }),
            summary: "A plan is waiting for approval".into(),
            ..Default::default()
        }
    }

    pub fn disk_low(free_bytes: u64) -> Self {
        Self {
            types: vec![WebhookEvent::DiskThresholdExceeded],
            summary: format!("Disk space is low: {} MB free", free_bytes / (1024 * 1024)),
            server_wide: true,
            ..Default::default()
        }
    }
}

/// Queue `event` for the organization's webhooks, in the background.
pub fn emit(state: &AppState, org_id: &str, event: Event) {
    let (state, org_id) = (state.clone(), org_id.to_owned());
    tokio::spawn(async move {
        if let Err(e) = dispatch(&state, &org_id, &event).await {
            tracing::warn!("queueing webhooks: {e:#}");
        }
    });
}

/// [`emit`] to every organization; for host-wide trouble.
pub fn emit_all(state: &AppState, event: Event) {
    let state = state.clone();
    tokio::spawn(async move {
        let orgs: Vec<String> = match sqlx::query_scalar(
            "SELECT DISTINCT org_id FROM event_webhooks WHERE enabled = 1",
        )
        .fetch_all(&state.db)
        .await
        {
            Ok(o) => o,
            Err(e) => return tracing::warn!("listing webhooks: {e}"),
        };
        for org in orgs {
            if let Err(e) = dispatch(&state, &org, &event).await {
                tracing::warn!("queueing webhooks: {e:#}");
            }
        }
    });
}

#[derive(Default)]
struct Subject {
    project: Option<WebhookRef>,
    app: Option<WebhookRef>,
    database: Option<WebhookRef>,
    environment: Option<String>,
}

async fn subject(state: &AppState, org_id: &str, event: &Event) -> Result<Subject> {
    let mut s = Subject::default();
    let row = if let Some(id) = &event.app_id {
        sqlx::query(
            "SELECT a.id, a.name, p.id AS project_id, p.name AS project_name,
                    CASE WHEN a.parent_app_id IS NOT NULL THEN 'preview'
                         ELSE a.environment END AS environment
               FROM apps a JOIN projects p ON p.id = a.project_id
              WHERE a.id = ? AND a.org_id = ?",
        )
        .bind(id)
        .bind(org_id)
        .fetch_optional(&state.db)
        .await?
    } else if let Some(id) = &event.database_id {
        sqlx::query(
            "SELECT d.id, d.name, p.id AS project_id, p.name AS project_name,
                    NULL AS environment
               FROM databases d JOIN projects p ON p.id = d.project_id
              WHERE d.id = ? AND d.org_id = ?",
        )
        .bind(id)
        .bind(org_id)
        .fetch_optional(&state.db)
        .await?
    } else if let Some(id) = &event.project_id {
        let name: Option<String> =
            sqlx::query_scalar("SELECT name FROM projects WHERE id = ? AND org_id = ?")
                .bind(id)
                .bind(org_id)
                .fetch_optional(&state.db)
                .await?;
        s.project = name.map(|name| WebhookRef {
            id: id.clone(),
            name,
        });
        None
    } else {
        None
    };
    if let Some(r) = row {
        let this = WebhookRef {
            id: r.get("id"),
            name: r.get("name"),
        };
        if event.app_id.is_some() {
            s.app = Some(this);
        } else {
            s.database = Some(this);
        }
        s.project = Some(WebhookRef {
            id: r.get("project_id"),
            name: r.get("project_name"),
        });
        s.environment = r.get("environment");
    }
    Ok(s)
}

fn wanted(filter: &WebhookFilter, event: &Event, s: &Subject) -> bool {
    if event.server_wide {
        return true;
    }
    let listed =
        |ids: &[String], it: &Option<WebhookRef>| it.as_ref().is_some_and(|r| ids.contains(&r.id));
    let in_scope = (filter.project_ids.is_empty() && filter.app_ids.is_empty())
        || listed(&filter.project_ids, &s.project)
        || listed(&filter.app_ids, &s.app);
    in_scope
        && (filter.environments.is_empty()
            || s.environment
                .as_ref()
                .is_some_and(|e| filter.environments.contains(e)))
}

/// Where an MCP client reaches this server, when remote MCP is on.
async fn mcp_url(state: &AppState) -> Option<String> {
    if !crate::remote_mcp::is_enabled(&state.db).await.ok()? {
        return None;
    }
    let domain = crate::proxy::dashboard_domain(&state.db).await.ok()??;
    (domain.tls_mode != hoplet_api::TlsMode::Off).then(|| format!("https://{}/mcp", domain.host))
}

async fn payload(
    state: &AppState,
    org_id: &str,
    event: &Event,
    s: &Subject,
) -> Result<WebhookPayload> {
    let mut p = WebhookPayload {
        event_id: new_id(),
        event_type: String::new(),
        occurred_at: now(),
        summary: event.summary.clone(),
        project: s.project.clone(),
        app: s.app.clone(),
        database: s.database.clone(),
        crash: None,
        incident_id: None,
        resource_uri: None,
        mcp_url: mcp_url(state).await,
        plan: event.plan.clone(),
    };
    if let Some(app) = &s.app {
        let crashed = event.types.contains(&WebhookEvent::AppCrashed);
        // The watcher's own facts, kept even if the incident cannot be built.
        p.crash = crashed.then(|| WebhookCrash {
            exit_code: event.exit_code,
            oom_killed: event.oom_killed,
            root_cause_hints: Vec::new(),
        });
        p.resource_uri = Some(format!("hoplet://apps/{}/incidents/latest", app.id));
        match crate::incident::build(state, org_id, &app.id).await {
            Ok(b) => {
                let crash = p.crash.get_or_insert(WebhookCrash {
                    exit_code: None,
                    oom_killed: false,
                    root_cause_hints: Vec::new(),
                });
                if crashed {
                    crash.exit_code = crash.exit_code.or(b.container.exit_code);
                }
                crash.root_cause_hints = b.root_cause_hints;
                p.incident_id = Some(b.incident_id);
            }
            // The wake-up matters more than the extra detail.
            Err(e) => tracing::warn!("building the incident for a webhook: {e}"),
        }
    }
    Ok(p)
}

struct Claim<'a> {
    webhook_id: &'a str,
    payload: &'a WebhookPayload,
    dedup_key: &'a str,
    cooldown_seconds: i64,
    max_per_hour: i64,
}

/// Insert a delivery unless the cooldown or the hourly limit says no. One
/// statement, so two events arriving together cannot both get through.
async fn claim(state: &AppState, c: Claim<'_>) -> Result<bool> {
    let at = time::OffsetDateTime::now_utc();
    let created = ts(at);
    let done = sqlx::query(
        "INSERT INTO webhook_deliveries
           (id, webhook_id, event_id, event_type, dedup_key, payload, next_attempt_at, created_at)
         SELECT ?, ?, ?, ?, ?, ?, ?, ?
          WHERE NOT EXISTS (SELECT 1 FROM webhook_deliveries
                             WHERE webhook_id = ? AND dedup_key = ? AND is_test = 0
                               AND created_at > ?)
            AND (SELECT COUNT(*) FROM webhook_deliveries
                  WHERE webhook_id = ? AND is_test = 0 AND created_at > ?) < ?",
    )
    .bind(new_id())
    .bind(c.webhook_id)
    .bind(&c.payload.event_id)
    .bind(&c.payload.event_type)
    .bind(c.dedup_key)
    .bind(serde_json::to_string(c.payload)?)
    .bind(&created)
    .bind(&created)
    .bind(c.webhook_id)
    .bind(c.dedup_key)
    .bind(ts(at - time::Duration::seconds(c.cooldown_seconds)))
    .bind(c.webhook_id)
    .bind(ts(at - time::Duration::hours(1)))
    .bind(c.max_per_hour)
    .execute(&state.db)
    .await?;
    sqlx::query("DELETE FROM webhook_deliveries WHERE webhook_id = ? AND created_at < ?")
        .bind(c.webhook_id)
        .bind(ts(at - RETENTION))
        .execute(&state.db)
        .await?;
    Ok(done.rows_affected() == 1)
}

async fn dispatch(state: &AppState, org_id: &str, event: &Event) -> Result<()> {
    let hooks = sqlx::query(
        "SELECT id, events_json, filter_json, cooldown_seconds, max_per_hour
           FROM event_webhooks WHERE org_id = ? AND enabled = 1",
    )
    .bind(org_id)
    .fetch_all(&state.db)
    .await?;
    if hooks.is_empty() {
        return Ok(());
    }
    let s = subject(state, org_id, event).await?;
    let mut matched = Vec::new();
    for r in &hooks {
        let events: Vec<WebhookEvent> = serde_json::from_str(r.get("events_json"))?;
        let filter: WebhookFilter = serde_json::from_str(r.get("filter_json"))?;
        if let Some(kind) = event.types.iter().find(|t| events.contains(t))
            && wanted(&filter, event, &s)
        {
            matched.push((r, *kind));
        }
    }
    if matched.is_empty() {
        return Ok(());
    }
    let mut p = payload(state, org_id, event, &s).await?;
    let target = event
        .app_id
        .as_deref()
        .or(event.database_id.as_deref())
        .or(event.plan.as_ref().map(|p| p.id.as_str()))
        .unwrap_or("server");
    let family = event.types.last().context("an event has a type")?;
    let dedup_key = format!("{}|{target}", family.as_str());
    for (r, kind) in matched {
        p.event_type = kind.as_str().into();
        claim(
            state,
            Claim {
                webhook_id: r.get("id"),
                payload: &p,
                dedup_key: &dedup_key,
                cooldown_seconds: r.get("cooldown_seconds"),
                max_per_hour: r.get("max_per_hour"),
            },
        )
        .await?;
    }
    WAKE.notify_one();
    Ok(())
}

// ----------------------------------------------------------------- delivery

/// Why an attempt failed, in words safe to show the admin.
#[derive(Debug)]
struct SendError {
    status: Option<u16>,
    message: String,
    retry: bool,
}

impl SendError {
    fn fatal(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: message.into(),
            retry: false,
        }
    }

    fn transient(message: impl Into<String>) -> Self {
        Self {
            retry: true,
            ..Self::fatal(message)
        }
    }

    fn http(status: reqwest::StatusCode, message: String) -> Self {
        Self {
            status: Some(status.as_u16()),
            message,
            retry: status.is_server_error() || matches!(status.as_u16(), 408 | 429),
        }
    }

    /// Transport errors carry URLs and addresses; say only what kind it was.
    fn transport(e: reqwest::Error) -> Self {
        if format!("{:?}", e).contains("target address is not allowed") {
            Self::fatal("target address is not allowed")
        } else if e.is_timeout() {
            Self::transient("connection timed out")
        } else {
            Self::transient("connection failed")
        }
    }
}

/// Run the delivery queue.
pub async fn worker(state: AppState) {
    loop {
        if let Err(e) = process_due(&state).await {
            tracing::warn!("sending webhooks: {e:#}");
        }
        tokio::select! {
            _ = WAKE.notified() => {}
            _ = tokio::time::sleep(POLL) => {}
        }
    }
}

async fn process_due(state: &AppState) -> Result<()> {
    let due: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM webhook_deliveries
          WHERE status = 'pending' AND is_test = 0 AND next_attempt_at <= ?
          ORDER BY next_attempt_at LIMIT 20",
    )
    .bind(now())
    .fetch_all(&state.db)
    .await?;
    stream::iter(due)
        .for_each_concurrent(4, |id| async move {
            if let Err(e) = attempt(state, &id).await {
                tracing::warn!("sending a webhook: {e:#}");
            }
        })
        .await;
    Ok(())
}

/// One attempt at one delivery, recorded on it and on its webhook.
async fn attempt(state: &AppState, delivery_id: &str) -> Result<()> {
    let Some(r) = sqlx::query(
        "SELECT w.id AS webhook_id, w.org_id, w.kind, w.url_enc, w.secret_enc, w.headers_enc,
                w.github_json, w.enabled, d.payload, d.attempts, d.is_test, d.event_type
           FROM webhook_deliveries d JOIN event_webhooks w ON w.id = d.webhook_id
          WHERE d.id = ? AND d.status = 'pending'",
    )
    .bind(delivery_id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(());
    };
    let test = r.get::<i64, _>("is_test") != 0;
    let outcome = if r.get::<i64, _>("enabled") == 0 && !test {
        Err(SendError::fatal("the webhook was turned off"))
    } else {
        send(state, delivery_id, &r).await
    };
    let attempts = r.get::<i64, _>("attempts") as u32 + 1;
    let at = time::OffsetDateTime::now_utc();
    let (status, code, error, next) = match &outcome {
        Ok(code) => ("delivered", Some(*code), None, None),
        Err(e) if e.retry && !test && attempts < MAX_ATTEMPTS => (
            "pending",
            e.status,
            Some(e.message.as_str()),
            Some(ts(at
                + time::Duration::seconds(
                    BACKOFF_SECS[attempts as usize - 1],
                ))),
        ),
        Err(e) => ("failed", e.status, Some(e.message.as_str()), None),
    };
    sqlx::query(
        "UPDATE webhook_deliveries
            SET status = ?, attempts = ?, response_status = ?, error = ?, next_attempt_at = ?,
                finished_at = ?
          WHERE id = ?",
    )
    .bind(status)
    .bind(attempts)
    .bind(code)
    .bind(error)
    .bind(&next)
    .bind(next.is_none().then(|| ts(at)))
    .bind(delivery_id)
    .execute(&state.db)
    .await?;
    sqlx::query(
        "UPDATE event_webhooks
            SET last_attempt_at = ?, last_error = ?,
                last_success_at = COALESCE(?, last_success_at)
          WHERE id = ?",
    )
    .bind(ts(at))
    .bind(error)
    .bind(outcome.is_ok().then(|| ts(at)))
    .bind(r.get::<String, _>("webhook_id"))
    .execute(&state.db)
    .await?;
    Ok(())
}

fn decrypt(state: &AppState, value: Option<String>) -> Result<String, SendError> {
    value
        .and_then(|v| state.vault.decrypt(&v).ok())
        .ok_or_else(|| SendError::fatal("the webhook's stored settings cannot be read"))
}

async fn send(state: &AppState, delivery_id: &str, r: &SqliteRow) -> Result<u16, SendError> {
    let payload: WebhookPayload = serde_json::from_str(r.get("payload"))
        .map_err(|_| SendError::fatal("the stored payload cannot be read"))?;
    if r.get::<String, _>("kind") == "github" {
        let target: GithubWebhookTarget = r
            .get::<Option<String>, _>("github_json")
            .and_then(|j| serde_json::from_str(&j).ok())
            .ok_or_else(|| SendError::fatal("the webhook has no GitHub target"))?;
        return send_github(state, r.get("org_id"), &target, &payload).await;
    }
    let (url, client) = target(&decrypt(state, r.get("url_enc"))?)?;
    let secret = decrypt(state, r.get("secret_enc"))?;
    let headers: Vec<WebhookHeader> = match r.get::<Option<String>, _>("headers_enc") {
        None => Vec::new(),
        Some(enc) => serde_json::from_str(&decrypt(state, Some(enc))?)
            .map_err(|_| SendError::fatal("the webhook's headers cannot be read"))?,
    };
    let body = serde_json::to_vec(&payload)
        .map_err(|_| SendError::fatal("the payload cannot be encoded"))?;
    let mut req = client.post(url);
    for h in headers {
        req = req.header(h.name, h.value);
    }
    let res = req
        .header("content-type", "application/json")
        .header("x-hoplet-event", &payload.event_type)
        .header("x-hoplet-delivery", delivery_id)
        .header("x-hoplet-signature-256", sign(&secret, &body))
        .body(body)
        .send()
        .await
        .map_err(SendError::transport)?;
    let status = res.status();
    if status.is_success() {
        Ok(status.as_u16())
    } else {
        Err(SendError::http(
            status,
            format!("endpoint returned HTTP {}", status.as_u16()),
        ))
    }
}

pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

// ------------------------------------------------------------------- GitHub

async fn send_github(
    state: &AppState,
    org_id: &str,
    target: &GithubWebhookTarget,
    payload: &WebhookPayload,
) -> Result<u16, SendError> {
    let (owner, name) = repository(state, org_id, target, payload).await?;
    let (permission, label) = match target.mode {
        GithubDispatchMode::RepositoryDispatch => ("contents", "Contents: write"),
        GithubDispatchMode::WorkflowDispatch => ("actions", "Actions: write"),
    };
    let creds = github::creds(state, org_id)
        .await
        .map_err(|_| SendError::transient("the GitHub App settings cannot be read"))?
        .ok_or_else(|| SendError::fatal("GitHub is not connected"))?;
    let jwt = github::app_jwt(
        creds.app_id,
        &creds.private_key,
        time::OffsetDateTime::now_utc().unix_timestamp(),
    )
    .map_err(|_| SendError::fatal("the GitHub App key was rejected"))?;
    let api = state.config.github_api.to_string();
    let api = api.trim_end_matches('/');
    let github = |req: reqwest::RequestBuilder, bearer: &str| {
        req.bearer_auth(bearer)
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
    };

    // The API address is the operator's, not the webhook's.
    let res = github(
        OPEN_CLIENT.get(format!("{api}/repos/{owner}/{name}/installation")),
        &jwt,
    )
    .send()
    .await
    .map_err(SendError::transport)?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(SendError::fatal(format!(
            "the GitHub App is not installed on {owner}/{name}"
        )));
    }
    if !res.status().is_success() {
        return Err(SendError::http(
            res.status(),
            format!("GitHub answered {}", res.status()),
        ));
    }
    let installation = res
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v["id"].as_i64())
        .ok_or_else(|| SendError::transient("unexpected reply from GitHub"))?;

    let mut permissions = serde_json::Map::new();
    permissions.insert(permission.into(), "write".into());
    let res = github(
        OPEN_CLIENT.post(format!(
            "{api}/app/installations/{installation}/access_tokens"
        )),
        &jwt,
    )
    .json(&json!({ "repositories": [name], "permissions": permissions }))
    .send()
    .await
    .map_err(SendError::transport)?;
    let status = res.status();
    if !status.is_success() {
        let message = if matches!(status.as_u16(), 403 | 422) {
            format!(
                "the GitHub App lacks \"{label}\". Grant it in the App's settings on GitHub, \
                 then accept it on the installation"
            )
        } else {
            format!("GitHub answered {status}")
        };
        return Err(SendError::http(status, message));
    }
    let token = res
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v["token"].as_str().map(str::to_owned))
        .ok_or_else(|| SendError::transient("unexpected reply from GitHub"))?;

    let (url, body) = match target.mode {
        GithubDispatchMode::RepositoryDispatch => (
            format!("{api}/repos/{owner}/{name}/dispatches"),
            json!({
                "event_type": format!("hoplet.{}", payload.event_type),
                "client_payload": client_payload(payload),
            }),
        ),
        GithubDispatchMode::WorkflowDispatch => {
            let workflow = target
                .workflow
                .as_deref()
                .ok_or_else(|| SendError::fatal("the webhook has no workflow"))?;
            (
                format!("{api}/repos/{owner}/{name}/actions/workflows/{workflow}/dispatches"),
                json!({
                    "ref": target.git_ref.as_deref().unwrap_or("main"),
                    "inputs": { "hoplet_event": client_payload(payload).to_string() },
                }),
            )
        }
    };
    let res = github(OPEN_CLIENT.post(url), &token)
        .json(&body)
        .send()
        .await
        .map_err(SendError::transport)?;
    let status = res.status();
    if status.is_success() {
        Ok(status.as_u16())
    } else {
        Err(SendError::http(
            status,
            format!("GitHub answered {status} to the dispatch"),
        ))
    }
}

/// The payload with at most ten top-level keys, GitHub's limit.
fn client_payload(p: &WebhookPayload) -> serde_json::Value {
    json!({
        "event_id": p.event_id,
        "event_type": p.event_type,
        "occurred_at": p.occurred_at,
        "summary": p.summary,
        "project": p.project,
        "app": p.app,
        "incident_id": p.incident_id,
        "resource_uri": p.resource_uri,
        "mcp_url": p.mcp_url,
        "details": { "database": p.database, "crash": p.crash, "plan": p.plan },
    })
}

async fn repository(
    state: &AppState,
    org_id: &str,
    target: &GithubWebhookTarget,
    payload: &WebhookPayload,
) -> Result<(String, String), SendError> {
    let web = state.config.github_web.to_string();
    let web = web.trim_end_matches('/');
    let url = match (&target.repository, &payload.app) {
        (Some(full), _) => format!("{web}/{full}"),
        (None, Some(app)) => sqlx::query_scalar::<_, Option<String>>(
            "SELECT git_url FROM apps WHERE id = ? AND org_id = ?",
        )
        .bind(&app.id)
        .bind(org_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| SendError::transient("the app cannot be read"))?
        .flatten()
        .ok_or_else(|| {
            SendError::fatal("the app has no GitHub repository; set one on the webhook")
        })?,
        (None, None) => {
            return Err(SendError::fatal(
                "this event has no app; set a repository on the webhook",
            ));
        }
    };
    github::parse_repo(web, &url)
        .ok_or_else(|| SendError::fatal("not a repository on the connected GitHub"))
}

/// Seconds between two tests of one webhook.
const TEST_COOLDOWN_SECS: i64 = 10;

/// The app a test stands in for when a GitHub webhook names no repository: the
/// newest GitHub-backed app its filter covers.
async fn sample_app(state: &AppState, org_id: &str, webhook_id: &str) -> Result<Option<Subject>> {
    let Some(r) = sqlx::query(
        "SELECT github_json, filter_json FROM event_webhooks
          WHERE id = ? AND org_id = ? AND kind = 'github'",
    )
    .bind(webhook_id)
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(None);
    };
    let target: GithubWebhookTarget = serde_json::from_str(r.get("github_json"))?;
    if target.repository.is_some() {
        return Ok(None);
    }
    let filter: WebhookFilter = serde_json::from_str(r.get("filter_json"))?;
    let web = state.config.github_web.to_string();
    let web = web.trim_end_matches('/');
    let apps: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, git_url FROM apps WHERE org_id = ? AND git_url IS NOT NULL
          ORDER BY created_at DESC, id DESC",
    )
    .bind(org_id)
    .fetch_all(&state.db)
    .await?;
    for (app_id, url) in apps {
        if github::parse_repo(web, &url).is_none() {
            continue;
        }
        let event = Event::crash(&app_id, false, None);
        let s = subject(state, org_id, &event).await?;
        if wanted(&filter, &event, &s) {
            return Ok(Some(s));
        }
    }
    Ok(None)
}

/// Send a test event right now, without retries, and return the delivery's id.
/// `None`: too soon after the last test, or over the webhook's hourly limit.
pub async fn send_test(state: &AppState, org_id: &str, webhook_id: &str) -> Result<Option<String>> {
    let id = new_id();
    let time = time::OffsetDateTime::now_utc();
    let at = ts(time);
    let sample = sample_app(state, org_id, webhook_id)
        .await?
        .unwrap_or_default();
    let payload = WebhookPayload {
        event_id: new_id(),
        event_type: TEST_EVENT.into(),
        occurred_at: at.clone(),
        summary: "Test event from Hoplet".into(),
        project: sample.project,
        app: sample.app,
        database: None,
        crash: None,
        incident_id: None,
        resource_uri: None,
        mcp_url: mcp_url(state).await,
        plan: None,
    };
    // Scoped to the organization so a guessed id cannot reach another's webhook.
    // The limit is part of the insert, so parallel requests cannot pass it.
    let done = sqlx::query(
        "INSERT INTO webhook_deliveries
           (id, webhook_id, event_id, event_type, dedup_key, payload, is_test, created_at)
         SELECT ?, id, ?, ?, 'test', ?, 1, ? FROM event_webhooks w
          WHERE id = ? AND org_id = ?
            AND NOT EXISTS (SELECT 1 FROM webhook_deliveries
                             WHERE webhook_id = w.id AND is_test = 1 AND created_at > ?)
            AND (SELECT COUNT(*) FROM webhook_deliveries
                  WHERE webhook_id = w.id AND is_test = 1 AND created_at > ?) < w.max_per_hour",
    )
    .bind(&id)
    .bind(&payload.event_id)
    .bind(TEST_EVENT)
    .bind(serde_json::to_string(&payload)?)
    .bind(&at)
    .bind(webhook_id)
    .bind(org_id)
    .bind(ts(time - time::Duration::seconds(TEST_COOLDOWN_SECS)))
    .bind(ts(time - time::Duration::hours(1)))
    .execute(&state.db)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(None);
    }
    attempt(state, &id).await?;
    Ok(Some(id))
}

#[cfg(test)]
#[path = "webhooks_tests.rs"]
mod tests;
