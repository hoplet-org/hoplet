//! Scale-to-zero (`sleep_after`) idle tracker, sweeper, Caddy access log listener,
//! and single-flight wake activator (`/__rig/wake/<app_id>`).

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use axum::{
    body::Body,
    extract::{Path, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use sqlx::Row;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::Notify,
};

use crate::{
    deploy,
    proxy,
    runtime::ContainerState,
    state::{AppState, now},
};

const SWEEP_INTERVAL: Duration = Duration::from_secs(30);
const WAKE_TIMEOUT: Duration = Duration::from_secs(30);
const BROWSER_HOLD_MS: u64 = 800;

/// Process-local idle tracker with zero DB writes per request and O(apps) memory.
#[derive(Default)]
pub struct IdleTracker {
    /// app_id -> last request Instant
    last_request: RwLock<HashMap<String, Instant>>,
    /// lowercase hostname -> app_id (refreshed on proxy::sync)
    host_to_app: RwLock<HashMap<String, String>>,
    /// app_id -> in-flight wake notification (single-flight)
    waking: tokio::sync::Mutex<HashMap<String, Arc<Notify>>>,
}

impl IdleTracker {
    pub fn record_app_hit(&self, app_id: &str) {
        self.last_request
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .insert(app_id.to_string(), Instant::now());
    }

    pub fn record_host_hit(&self, host: &str) {
        let lower = host
            .split(':')
            .next()
            .unwrap_or(host)
            .trim()
            .to_ascii_lowercase();
        let app_id = self
            .host_to_app
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(&lower)
            .cloned();
        if let Some(id) = app_id {
            self.record_app_hit(&id);
        }
    }

    pub fn update_host_map(&self, map: HashMap<String, String>) {
        *self.host_to_app.write().unwrap_or_else(|p| p.into_inner()) = map;
    }

    pub fn idle_for(&self, app_id: &str) -> Option<Duration> {
        self.last_request
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(app_id)
            .map(|t| t.elapsed())
    }
}

/// Bind an ephemeral loopback TCP listener for Caddy JSON access logs.
///
/// Loopback TCP works seamlessly with containerized Caddy (`--network host`)
/// without needing bind mounts or socket permission changes under `data_dir`.
pub async fn bind_access_log_listener() -> Option<(tokio::net::TcpListener, SocketAddr)> {
    match tokio::net::TcpListener::bind("127.0.0.1:0").await {
        Ok(listener) => match listener.local_addr() {
            Ok(addr) => Some((listener, addr)),
            Err(e) => {
                tracing::debug!(error = %e, "could not read caddy access log listener addr");
                None
            }
        },
        Err(e) => {
            tracing::debug!(error = %e, "could not bind caddy access log listener");
            None
        }
    }
}

/// Listen on `listener` for Caddy JSON access logs and record idle hits.
pub async fn access_log_listener(listener: tokio::net::TcpListener, state: AppState) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(250)).await;
            continue;
        };
        let idle = state.idle.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line)
                    && let Some(host) = v
                        .get("request")
                        .and_then(|r| r.get("host"))
                        .and_then(|h| h.as_str())
                {
                    idle.record_host_hit(host);
                }
            }
        });
    }
}

/// Every 30 seconds, stop running non-static apps that have been idle longer than `sleep_after_secs`
/// and have no sibling worker (`from_service`).
pub async fn idle_sweeper(state: AppState) {
    loop {
        tokio::time::sleep(SWEEP_INTERVAL).await;
        if let Err(e) = sweep_once(&state).await {
            tracing::warn!(error = %format!("{e:#}"), "idle sweeper tick failed");
        }
    }
}

pub async fn sweep_once(state: &AppState) -> Result<usize> {
    let rows = sqlx::query(
        "SELECT a.id, a.slug, a.project_id, a.sleep_after_secs, a.updated_at,
                d.container_id
           FROM apps a
           JOIN deployments d ON d.id = a.current_deployment_id
          WHERE a.status = 'running'
            AND a.sleeping = 0
            AND a.service_kind = 'server'
            AND a.sleep_after_secs IS NOT NULL
            AND a.sleep_after_secs > 0
            AND d.container_id IS NOT NULL
            AND NOT EXISTS (
                SELECT 1 FROM apps w
                 WHERE w.project_id = a.project_id
                   AND w.from_service = a.name
                   AND w.status = 'running'
            )",
    )
    .fetch_all(&state.db)
    .await?;

    let mut put_to_sleep = 0usize;
    for r in rows {
        let app_id: String = r.get("id");
        let slug: String = r.get("slug");
        let sleep_after = u64::try_from(r.get::<i64, _>("sleep_after_secs")).unwrap_or(0);
        if sleep_after == 0 {
            continue;
        }
        let cid: String = r.get("container_id");
        let idle = match state.idle.idle_for(&app_id) {
            Some(d) => d,
            None => {
                // Fall back to `updated_at` when no request has hit since server start.
                let updated: String = r.get("updated_at");
                let elapsed = chrono::DateTime::parse_from_rfc3339(&updated)
                    .ok()
                    .and_then(|dt| (chrono::Utc::now() - dt.with_timezone(&chrono::Utc)).to_std().ok())
                    .unwrap_or_default();
                elapsed
            }
        };
        if idle < Duration::from_secs(sleep_after) {
            continue;
        }

        // Stop (not remove!) so wake is fast (< 1.5s).
        if let Err(e) = state.runtime.stop(&cid, 10).await {
            tracing::warn!(app = %slug, error = %format!("{e:#}"), "stopping idle container");
            continue;
        }
        sqlx::query("UPDATE apps SET sleeping = 1, last_request_at = COALESCE(last_request_at, ?) WHERE id = ?")
            .bind(now())
            .bind(&app_id)
            .execute(&state.db)
            .await?;
        tracing::info!(app = %slug, idle_secs = idle.as_secs(), "put idle app to sleep");
        put_to_sleep += 1;
    }

    if put_to_sleep > 0 {
        let _ = proxy::sync(state).await;
    }
    Ok(put_to_sleep)
}

/// Wake a sleeping app with single-flight deduplication and return its loopback `host_port`.
pub async fn wake_app(state: &AppState, app_id: &str) -> Result<u16> {
    // Check if another request is already waking this app.
    let (notify, is_leader) = {
        let mut map = state.idle.waking.lock().await;
        if let Some(existing) = map.get(app_id) {
            (existing.clone(), false)
        } else {
            let n = Arc::new(Notify::new());
            map.insert(app_id.to_string(), n.clone());
            (n, true)
        }
    };

    if !is_leader {
        let _ = tokio::time::timeout(WAKE_TIMEOUT, notify.notified()).await;
        return current_host_port(state, app_id).await;
    }

    let res = wake_app_inner(state, app_id).await;
    {
        let mut map = state.idle.waking.lock().await;
        map.remove(app_id);
    }
    notify.notify_waiters();
    res
}

async fn wake_app_inner(state: &AppState, app_id: &str) -> Result<u16> {
    let row = sqlx::query(
        "SELECT a.port, a.health_path, a.sleeping, a.org_id, a.slug,
                d.id AS deployment_id, d.container_id, d.host_port
           FROM apps a
           JOIN deployments d ON d.id = a.current_deployment_id
          WHERE a.id = ?",
    )
    .bind(app_id)
    .fetch_optional(&state.db)
    .await?
    .context("app has no active deployment to wake")?;

    let dep_id: String = row.get("deployment_id");
    let cid: String = row
        .get::<Option<String>, _>("container_id")
        .context("deployment has no container")?;
    let port = u16::try_from(row.get::<i64, _>("port")).unwrap_or(3000);
    let health_path: Option<String> = row.get("health_path");
    let org_id: String = row.get("org_id");
    let slug: String = row.get("slug");

    // Start the stopped container.
    let health = state.runtime.health(&cid).await?;
    let needs_start = !matches!(health.as_ref().map(|h| &h.state), Some(ContainerState::Running));
    if needs_start {
        state
            .runtime
            .start(&cid)
            .await
            .context("starting sleeping container")?;
    }

    let after = state
        .runtime
        .health(&cid)
        .await?
        .context("container missing after wake")?;
    let host_port = after
        .host_port
        .or_else(|| row.get::<Option<i64>, _>("host_port").and_then(|p| u16::try_from(p).ok()))
        .context("container has no published loopback port")?;

    // Wait for health before routing traffic.
    let (tx, _rx) = tokio::sync::mpsc::channel(32);
    let sink = crate::runtime::LogSink::new(tx);
    let started = crate::runtime::Started {
        id: cid.clone(),
        host_port,
    };
    deploy::wait_container_healthy(state, &started, port, health_path.as_deref(), &sink).await?;

    sqlx::query("UPDATE deployments SET host_port = ? WHERE id = ?")
        .bind(i64::from(host_port))
        .bind(&dep_id)
        .execute(&state.db)
        .await?;
    sqlx::query("UPDATE apps SET sleeping = 0, last_request_at = ?, updated_at = ? WHERE id = ?")
        .bind(now())
        .bind(now())
        .bind(app_id)
        .execute(&state.db)
        .await?;

    state.idle.record_app_hit(app_id);
    let _ = proxy::sync(state).await;
    state.events.publish(
        org_id,
        "app.woke",
        format!("Woke {slug}"),
        None,
        Some(app_id.to_string()),
        Some(dep_id),
        Some("running".into()),
    );
    Ok(host_port)
}

async fn current_host_port(state: &AppState, app_id: &str) -> Result<u16> {
    let port: Option<i64> = sqlx::query_scalar(
        "SELECT d.host_port FROM apps a JOIN deployments d ON d.id = a.current_deployment_id
          WHERE a.id = ? AND a.sleeping = 0",
    )
    .bind(app_id)
    .fetch_optional(&state.db)
    .await?
    .flatten();
    port.and_then(|p| u16::try_from(p).ok())
        .ok_or_else(|| anyhow::anyhow!("app did not finish waking in time"))
}

const WAKING_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <meta http-equiv="refresh" content="2" />
  <title>Waking up…</title>
  <style>
    body { font-family: system-ui, -apple-system, sans-serif; background: #141413; color: #f4f3ef;
           display: grid; place-items: center; min-height: 100vh; margin: 0; }
    .card { text-align: center; padding: 2rem; border: 1px solid #2b2a27; border-radius: 12px; }
    .dot { display: inline-block; width: 10px; height: 10px; border-radius: 50%; background: #10b981;
           margin-right: 8px; animation: pulse 1.2s infinite; }
    @keyframes pulse { 0%,100% { opacity: 1; } 50% { opacity: .35; } }
    p { color: #a19e96; font-size: 0.9rem; margin: 0.5rem 0 0; }
  </style>
</head>
<body>
  <div class="card">
    <div><span class="dot"></span><strong>Waking up…</strong></div>
    <p>This app scaled to zero while idle. Retrying automatically.</p>
  </div>
</body>
</html>"#;

/// Axum handler mounted at `/__rig/wake/{app_id}` and `/__rig/wake/{app_id}/{*rest}`.
pub async fn wake_proxy_root(
    State(state): State<AppState>,
    Path(app_id): Path<String>,
    req: Request,
) -> Response {
    handle_wake_proxy(state, app_id, String::new(), req).await
}

pub async fn wake_proxy_path(
    State(state): State<AppState>,
    Path((app_id, rest)): Path<(String, String)>,
    req: Request,
) -> Response {
    handle_wake_proxy(state, app_id, rest, req).await
}

async fn handle_wake_proxy(
    state: AppState,
    app_id: String,
    rest: String,
    req: Request,
) -> Response {
    let wants_html = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("text/html"));

    let st_clone = state.clone();
    let id_clone = app_id.clone();
    let wake_task = tokio::spawn(async move { wake_app(&st_clone, &id_clone).await });

    let port = if wants_html {
        // Hold browser request up to 800 ms; if still waking, show lightweight auto-retry page.
        match tokio::time::timeout(Duration::from_millis(BROWSER_HOLD_MS), wake_task).await {
            Ok(Ok(Ok(port))) => port,
            Ok(Ok(Err(e))) => {
                tracing::warn!(app = %app_id, error = %format!("{e:#}"), "wake failed");
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    [(header::RETRY_AFTER, HeaderValue::from_static("5"))],
                    "App failed to wake. Retry shortly.",
                )
                    .into_response();
            }
            Ok(Err(_)) => {
                return (StatusCode::SERVICE_UNAVAILABLE, "Wake interrupted").into_response();
            }
            Err(_) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    [(header::RETRY_AFTER, HeaderValue::from_static("2"))],
                    Html(WAKING_HTML),
                )
                    .into_response();
            }
        }
    } else {
        match tokio::time::timeout(WAKE_TIMEOUT, wake_task).await {
            Ok(Ok(Ok(port))) => port,
            _ => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    [(header::RETRY_AFTER, HeaderValue::from_static("5"))],
                    "App is waking up; retry shortly.",
                )
                    .into_response();
            }
        }
    };

    // Forward the held request to the newly awake container on 127.0.0.1:<port>.
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let forward_path = if rest.is_empty() {
        format!("/{query}")
    } else {
        format!("/{rest}{query}")
    };
    let target_url = format!("http://127.0.0.1:{port}{forward_path}");
    let method = req.method().clone();
    let headers = req.headers().clone();
    let body_bytes = match axum::body::to_bytes(req.into_body(), 10 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default();
    let mut out_req = client.request(method, &target_url).body(body_bytes);
    for (k, v) in headers.iter() {
        if k != header::HOST {
            out_req = out_req.header(k, v);
        }
    }
    match out_req.send().await {
        Ok(resp) => {
            let status = resp.status();
            let resp_headers = resp.headers().clone();
            let bytes = resp.bytes().await.unwrap_or_default();
            let mut builder = Response::builder().status(status);
            for (k, v) in resp_headers.iter() {
                builder = builder.header(k, v);
            }
            builder
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
        }
        Err(e) => {
            tracing::warn!(error = %e, "proxying held request after wake");
            (StatusCode::BAD_GATEWAY, "Upstream unavailable after wake").into_response()
        }
    }
}
