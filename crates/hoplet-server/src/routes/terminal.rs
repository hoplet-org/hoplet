//! A shell in an app's running container, over a WebSocket.
//!
//! Binary frames carry terminal bytes in both directions. Text frames are
//! JSON control messages from the client: `{"type":"resize","cols":N,"rows":N}`.
//! Being a shell, this is gated at developer and every session is audited.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use axum::{
    extract::{
        ConnectInfo, Path, Query, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code},
    },
    http::{HeaderMap, header},
    response::Response,
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use hoplet_api::Role;
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use utoipa_axum::router::OpenApiRouter;

use crate::{
    auth::{self, Auth, AuthSnapshot, Developer, Via, check_origin},
    error::{ApiError, ApiResult},
    runtime::Shell,
    state::AppState,
};

/// A terminal left alone this long is closed, so forgotten tabs do not keep
/// root shells open.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const AUTH_RECHECK_INTERVAL: Duration = Duration::from_secs(30);
const MAX_FRAME_BYTES: usize = 64 * 1024;
const MAX_COLS: u16 = 500;
const MAX_ROWS: u16 = 200;
const MAX_CONCURRENT_PER_APP: usize = 5;
const MAX_CONCURRENT_PER_USER: usize = 5;

struct ActiveTerminals {
    by_app: HashMap<String, usize>,
    by_user: HashMap<String, usize>,
}

static ACTIVE: LazyLock<Mutex<ActiveTerminals>> = LazyLock::new(|| {
    Mutex::new(ActiveTerminals {
        by_app: HashMap::new(),
        by_user: HashMap::new(),
    })
});

struct TerminalLease {
    app_id: String,
    user_id: String,
}

impl TerminalLease {
    fn acquire(app_id: String, user_id: String) -> ApiResult<Self> {
        let mut active = ACTIVE.lock().unwrap_or_else(|p| p.into_inner());
        let app_count = active.by_app.get(&app_id).copied().unwrap_or(0);
        if app_count >= MAX_CONCURRENT_PER_APP {
            return Err(ApiError::Conflict(
                "too many terminal sessions are already open for this app".into(),
            ));
        }
        let user_count = active.by_user.get(&user_id).copied().unwrap_or(0);
        if user_count >= MAX_CONCURRENT_PER_USER {
            return Err(ApiError::Conflict(
                "you have too many terminal sessions open; close one first".into(),
            ));
        }
        *active.by_app.entry(app_id.clone()).or_insert(0) += 1;
        *active.by_user.entry(user_id.clone()).or_insert(0) += 1;
        Ok(Self { app_id, user_id })
    }
}

impl Drop for TerminalLease {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(n) = active.by_app.get_mut(&self.app_id) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                active.by_app.remove(&self.app_id);
            }
        }
        if let Some(n) = active.by_user.get_mut(&self.user_id) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                active.by_user.remove(&self.user_id);
            }
        }
    }
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().route("/api/v1/apps/{id}/terminal", get(open))
}

#[derive(Deserialize)]
struct Size {
    cols: Option<u16>,
    rows: Option<u16>,
    /// Optional Docker Compose service name to shell into.
    service: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Control {
    Resize { cols: u16, rows: u16 },
}

fn clamp(cols: u16, rows: u16) -> (u16, u16) {
    (cols.clamp(20, MAX_COLS), rows.clamp(5, MAX_ROWS))
}

async fn open(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(id): Path<String>,
    Query(size): Query<Size>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    // A WebSocket upgrade is a GET, so the CSRF header check does not apply
    // and the cookie alone would authenticate it. Browsers always send
    // `Origin` on upgrades: require it and require scheme + host to match.
    if auth.via == Via::Session {
        if !headers.contains_key(header::ORIGIN) {
            return Err(ApiError::Forbidden("cross-origin request blocked"));
        }
        check_origin(&state, &headers, Some(addr.ip()))?;
    }

    let row: Option<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT a.name, d.container_id, a.build_type FROM apps a
           LEFT JOIN deployments d ON d.id = a.current_deployment_id
          WHERE a.id = ? AND a.org_id = ? AND a.status = 'running'",
    )
    .bind(&id)
    .bind(&auth.org_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((name, primary_container, build_type)) = row else {
        // One answer for "no such app" and "not running" is enough here.
        return Err(ApiError::Conflict(
            "the app is not running, so there is nothing to open a shell in".into(),
        ));
    };

    if let Some(target) = crate::machines::remote::current(&state.db, &id).await? {
        auth.require_interactive(
            "remote terminals require an interactive session or paired device",
        )?;
        if size.service.is_some() {
            return Err(ApiError::validation("this release has no Compose service"));
        }
        let lease = TerminalLease::acquire(id.clone(), auth.user_id.clone())?;
        let dims = clamp(size.cols.unwrap_or(80), size.rows.unwrap_or(24));
        let snap = auth.snapshot();
        auth.audit(&state, "app.terminal", Some(&name), Some("remote"))
            .await?;
        return Ok(upgrade
            .max_message_size(MAX_FRAME_BYTES)
            .max_frame_size(MAX_FRAME_BYTES)
            .on_upgrade(move |socket| remote_session(state, socket, target, snap, lease, dims)));
    }

    let requested_service = size
        .service
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let container = if let Some(svc) = requested_service {
        if build_type != "compose" {
            return Err(ApiError::validation(
                "selecting a service is only supported for Docker Compose apps",
            ));
        }
        crate::compose::validate_compose_service(svc)
            .map_err(|e| ApiError::validation(e.to_string()))?;
        crate::compose::resolve_service_container(&state, &id, svc)
            .await
            .map_err(ApiError::Internal)?
            .ok_or_else(|| {
                ApiError::Conflict(format!(
                    "compose service `{svc}` is not running, so there is nothing to open a shell in"
                ))
            })?
    } else {
        let Some(c) = primary_container else {
            return Err(ApiError::Conflict(
                "the app is not running, so there is nothing to open a shell in".into(),
            ));
        };
        c
    };

    let lease = TerminalLease::acquire(id.clone(), auth.user_id.clone())?;
    let (cols, rows) = clamp(size.cols.unwrap_or(80), size.rows.unwrap_or(24));
    let shell = state
        .runtime
        .shell(&container, cols, rows)
        .await
        .map_err(ApiError::Internal)?;
    let snap = auth.snapshot();
    let audit_detail = requested_service.map(|svc| format!("service={svc}"));
    auth.audit(&state, "app.terminal", Some(&name), audit_detail.as_deref())
        .await?;

    Ok(upgrade
        .max_message_size(MAX_FRAME_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .on_upgrade(move |socket| session(state, socket, shell, snap, lease)))
}

async fn remote_session(
    state: AppState,
    mut socket: WebSocket,
    target: crate::machines::remote::Target,
    snap: AuthSnapshot,
    _lease: TerminalLease,
    dims: (u16, u16),
) {
    use crate::machines::{remote, runtime_session};
    use hoplet_agent_protocol::{RuntimeAction, RuntimeReply, Secret};
    let session = crate::state::new_id();
    let action = |open, close, size, input_hex| RuntimeAction::Terminal {
        service_id: target.app_id.clone(),
        release_id: target.release_id.clone(),
        session: session.clone(),
        open,
        close,
        size,
        input_hex: Secret::new(input_hex),
    };
    let mut open = true;
    let mut size = Some(dims);
    let mut input = String::new();
    let mut last_input = tokio::time::Instant::now();
    let mut checked = None;
    let reason = loop {
        if last_input.elapsed() >= IDLE_TIMEOUT {
            break "Closed after 30 minutes without input";
        }
        if !input.is_empty()
            || checked.is_none_or(|t: tokio::time::Instant| t.elapsed() >= Duration::from_secs(5))
        {
            if !auth::verify_still_valid(&state, &snap, Role::Developer).await
                || remote::current(&state.db, &target.app_id)
                    .await
                    .ok()
                    .flatten()
                    .as_ref()
                    != Some(&target)
            {
                break "Session revoked or release changed";
            }
            let granted = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM apps a JOIN machine_grants g
                 ON g.project_id=a.project_id AND g.org_id=a.org_id
                 WHERE a.id=? AND g.server_id=? AND a.status='running' AND a.sleeping=0)",
            )
            .bind(&target.app_id)
            .bind(&target.machine_id)
            .fetch_one(&state.db)
            .await;
            if !matches!(granted, Ok(true)) {
                break "Machine access withdrawn";
            }
            checked = Some(tokio::time::Instant::now());
        }
        let request = action(open, false, size.take(), std::mem::take(&mut input));
        let Ok(Ok(RuntimeReply::Terminal { output_hex, closed })) = tokio::time::timeout(
            Duration::from_secs(6),
            runtime_session::execute(&state, &target.machine_id, request),
        )
        .await
        else {
            break "Terminal unavailable. Check the agent version and connection";
        };
        open = false;
        let Ok(bytes) = hex::decode(output_hex.expose()) else {
            break "Invalid terminal data";
        };
        let wait = if bytes.is_empty() { 100 } else { 1 };
        if !bytes.is_empty()
            && !matches!(
                tokio::time::timeout(
                    Duration::from_secs(5),
                    socket.send(Message::Binary(bytes.into())),
                )
                .await,
                Ok(Ok(()))
            )
        {
            break "Client disconnected";
        }
        if closed {
            break "The shell exited";
        }
        match tokio::time::timeout(Duration::from_millis(wait), socket.next()).await {
            Err(_) => continue,
            Ok(Some(Ok(Message::Binary(data)))) => {
                input = hex::encode(data);
                last_input = tokio::time::Instant::now();
            }
            Ok(Some(Ok(Message::Text(text)))) => {
                if let Ok(Control::Resize { cols, rows }) = serde_json::from_str(&text) {
                    size = Some(clamp(cols, rows));
                }
            }
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
            _ => break "Client disconnected",
        }
    };
    if !open {
        let close = action(false, true, None, String::new());
        let _ = tokio::time::timeout(
            Duration::from_secs(2),
            runtime_session::execute(&state, &target.machine_id, close),
        )
        .await;
    }
    let _ = socket
        .send(Message::Close(Some(CloseFrame {
            code: close_code::NORMAL,
            reason: reason.into(),
        })))
        .await;
}

async fn session(
    state: AppState,
    socket: WebSocket,
    shell: Shell,
    snap: AuthSnapshot,
    _lease: TerminalLease,
) {
    let Shell {
        id,
        mut output,
        mut input,
    } = shell;
    let (mut tx, mut rx) = socket.split();
    let mut auth_tick = tokio::time::interval(AUTH_RECHECK_INTERVAL);
    auth_tick.tick().await;
    let reason = loop {
        tokio::select! {
            _ = auth_tick.tick() => {
                if !auth::verify_still_valid(&state, &snap, Role::Developer).await {
                    break "Session revoked or permissions changed";
                }
            }
            chunk = output.next() => match chunk {
                Some(Ok(bytes)) => {
                    if tx.send(Message::Binary(bytes)).await.is_err() {
                        return;
                    }
                }
                // The shell exited (`exit`, ctrl-d) or its container went away.
                Some(Err(_)) | None => break "The shell exited",
            },
            frame = tokio::time::timeout(IDLE_TIMEOUT, rx.next()) => match frame {
                Err(_) => break "Closed after 30 minutes without input",
                Ok(Some(Ok(Message::Binary(bytes)))) => {
                    if input.write_all(&bytes).await.is_err() || input.flush().await.is_err() {
                        break "The shell exited";
                    }
                }
                Ok(Some(Ok(Message::Text(text)))) => {
                    if let Ok(Control::Resize { cols, rows }) = serde_json::from_str(&text) {
                        let (cols, rows) = clamp(cols, rows);
                        state.runtime.resize_shell(&id, cols, rows).await.ok();
                    }
                }
                Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) | Ok(None) => return,
                Ok(Some(Ok(_))) => {}
            },
        }
    };
    let close = CloseFrame {
        code: close_code::NORMAL,
        reason: reason.into(),
    };
    tx.send(Message::Close(Some(close))).await.ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_clamped_and_controls_parse() {
        assert_eq!(clamp(0, 0), (20, 5));
        assert_eq!(clamp(9999, 9999), (MAX_COLS, MAX_ROWS));
        assert_eq!(clamp(120, 40), (120, 40));
        let parsed: Control =
            serde_json::from_str(r#"{"type":"resize","cols":100,"rows":30}"#).unwrap();
        assert!(matches!(
            parsed,
            Control::Resize {
                cols: 100,
                rows: 30
            }
        ));
        assert!(serde_json::from_str::<Control>(r#"{"type":"exec","cmd":"rm"}"#).is_err());
    }
}
