//! Integration tests for `hoplet mcp remote <…>` and bare `hoplet mcp` stdio mode.

use std::process::Stdio;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch},
};
use hoplet_api::{
    ErrorBody, ErrorDetail, McpConnection, RemoteMcpIssue, RemoteMcpStatus, Role,
    UpdateMcpConnectionRequest, UpdateRemoteMcpRequest,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::process::Command;

const DEVICE_TOKEN: &str = "hoplet_device_tok_test";
const API_TOKEN: &str = "hoplet_plain_api_tok_test";
const CONN_1: &str = "01940000-0000-7000-8000-0000cccc0001";
const CONN_2: &str = "01940000-0000-7000-8000-0000cccc0002";

#[derive(Clone)]
struct MockState {
    status: Arc<Mutex<RemoteMcpStatus>>,
    connections: Arc<Mutex<Vec<McpConnection>>>,
    not_found_mode: Arc<Mutex<bool>>,
}

impl Default for MockState {
    fn default() -> Self {
        Self {
            status: Arc::new(Mutex::new(RemoteMcpStatus {
                enabled: false,
                url: Some("https://hoplet.example.com/mcp".into()),
                issue: None,
            })),
            connections: Arc::new(Mutex::new(Vec::new())),
            not_found_mode: Arc::new(Mutex::new(false)),
        }
    }
}

fn api_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(ErrorBody {
            error: ErrorDetail {
                code: code.into(),
                message: message.into(),
                challenge_token: None,
            },
        }),
    )
        .into_response()
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

fn check_auth(headers: &HeaderMap) -> Result<bool, Response> {
    match bearer(headers) {
        Some(DEVICE_TOKEN) => Ok(true),
        Some(API_TOKEN) => Ok(false),
        _ => Err(api_error(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "invalid token",
        )),
    }
}

async fn get_status(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(res) = check_auth(&headers) {
        return res;
    }
    if *state.not_found_mode.lock().unwrap() {
        return api_error(StatusCode::NOT_FOUND, "not_found", "not found");
    }
    let st = state.status.lock().unwrap().clone();
    (StatusCode::OK, Json(st)).into_response()
}

async fn put_status(
    State(state): State<MockState>,
    headers: HeaderMap,
    Json(req): Json<UpdateRemoteMcpRequest>,
) -> Response {
    let interactive = match check_auth(&headers) {
        Ok(i) => i,
        Err(res) => return res,
    };
    if *state.not_found_mode.lock().unwrap() {
        return api_error(StatusCode::NOT_FOUND, "not_found", "not found");
    }
    if !interactive {
        return api_error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "sign in to the dashboard or Hoplet Desktop to change remote MCP settings",
        );
    }
    let mut st = state.status.lock().unwrap();
    st.enabled = req.enabled;
    (StatusCode::OK, Json(st.clone())).into_response()
}

async fn list_connections(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(res) = check_auth(&headers) {
        return res;
    }
    if *state.not_found_mode.lock().unwrap() {
        return api_error(StatusCode::NOT_FOUND, "not_found", "not found");
    }
    let list = state.connections.lock().unwrap().clone();
    (StatusCode::OK, Json(list)).into_response()
}

async fn update_connection(
    State(state): State<MockState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<UpdateMcpConnectionRequest>,
) -> Response {
    let interactive = match check_auth(&headers) {
        Ok(i) => i,
        Err(res) => return res,
    };
    if !interactive {
        return api_error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "sign in to the dashboard or Hoplet Desktop to manage connected apps",
        );
    }
    let mut list = state.connections.lock().unwrap();
    let Some(conn) = list.iter_mut().find(|c| c.id == id) else {
        return api_error(StatusCode::NOT_FOUND, "not_found", "connection not found");
    };
    conn.role = req.role;
    (StatusCode::OK, Json(conn.clone())).into_response()
}

async fn delete_connection(
    State(state): State<MockState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let interactive = match check_auth(&headers) {
        Ok(i) => i,
        Err(res) => return res,
    };
    if !interactive {
        return api_error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "sign in to the dashboard or Hoplet Desktop to disconnect apps",
        );
    }
    let mut list = state.connections.lock().unwrap();
    let before = list.len();
    list.retain(|c| c.id != id);
    if list.len() == before {
        return api_error(StatusCode::NOT_FOUND, "not_found", "connection not found");
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn spawn_mock(state: MockState) -> (String, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route("/api/v1/mcp", get(get_status).put(put_status))
        .route("/api/v1/mcp/connections", get(list_connections))
        .route(
            "/api/v1/mcp/connections/{id}",
            patch(update_connection).delete(delete_connection),
        )
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), handle)
}

async fn run_cli(base: &str, token: &str, home: &TempDir, args: &[&str]) -> (i32, String, String) {
    let bin = env!("CARGO_BIN_EXE_hoplet");
    let output = Command::new(bin)
        .env("HOPLET_CONFIG", home.path().join("config.toml"))
        .env("HOPLET_URL", base)
        .env("HOPLET_TOKEN", token)
        .env("NO_COLOR", "1")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .unwrap();
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn sample_connections() -> Vec<McpConnection> {
    vec![
        McpConnection {
            id: CONN_1.into(),
            name: "ChatGPT".into(),
            client_host: "chatgpt.com".into(),
            role: Role::Viewer,
            scope_policy: None,
            last_ip: Some("203.0.113.10".into()),
            last_used_at: Some("2026-12-23T12:00:00Z".into()),
            created_at: "2026-12-20T00:00:00Z".into(),
        },
        McpConnection {
            id: CONN_2.into(),
            name: "Claude".into(),
            client_host: "claude.ai".into(),
            role: Role::Developer,
            scope_policy: None,
            last_ip: None,
            last_used_at: None,
            created_at: "2026-12-21T00:00:00Z".into(),
        },
    ]
}

#[tokio::test]
async fn remote_mcp_status_enable_disable_and_api_token_guard() {
    let state = MockState::default();
    let (base, srv) = spawn_mock(state.clone()).await;
    let home = TempDir::new().unwrap();

    // Status with blocking issue shows problem and fix in plain words.
    state.status.lock().unwrap().issue = Some(RemoteMcpIssue::NotPublic);
    let (code, stdout, stderr) =
        run_cli(&base, DEVICE_TOKEN, &home, &["mcp", "remote", "status"]).await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("disabled"), "stdout: {stdout}");
    assert!(
        stdout.contains("https://hoplet.example.com/mcp"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("LAN, tailnet, or this machine"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("hoplet network access public"),
        "stdout: {stdout}"
    );

    // Structured JSON output.
    let (code, stdout, stderr) = run_cli(
        &base,
        DEVICE_TOKEN,
        &home,
        &["mcp", "remote", "status", "--json"],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    let val: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(val["enabled"], false);
    assert_eq!(val["issue"], "not_public");

    // Plain API token is rejected with exit code 3 and server message preserved.
    let (code, _stdout, stderr) =
        run_cli(&base, API_TOKEN, &home, &["mcp", "remote", "enable"]).await;
    assert_eq!(code, 3, "stderr: {stderr}");
    assert!(
        stderr.contains("sign in to the dashboard or Hoplet Desktop to change remote MCP settings"),
        "stderr: {stderr}"
    );

    // Paired device enables and prints URL and next step.
    state.status.lock().unwrap().issue = None;
    let (code, stdout, stderr) =
        run_cli(&base, DEVICE_TOKEN, &home, &["mcp", "remote", "enable"]).await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("enabled"), "stdout: {stdout}");
    assert!(
        stdout.contains("https://hoplet.example.com/mcp"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("Next:"), "stdout: {stdout}");

    // Disable with zero connections succeeds without --yes.
    let (code, stdout, stderr) =
        run_cli(&base, DEVICE_TOKEN, &home, &["mcp", "remote", "disable"]).await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("disabled"), "stdout: {stdout}");

    // Re-enable, add a connection, then disable requires confirmation without --yes.
    state.status.lock().unwrap().enabled = true;
    *state.connections.lock().unwrap() = sample_connections();
    let (code, _stdout, stderr) =
        run_cli(&base, DEVICE_TOKEN, &home, &["mcp", "remote", "disable"]).await;
    assert_eq!(code, 1, "stderr: {stderr}");
    assert!(stderr.contains("--yes"), "stderr: {stderr}");
    assert!(state.status.lock().unwrap().enabled);

    // With --yes, disable proceeds.
    let (code, stdout, stderr) = run_cli(
        &base,
        DEVICE_TOKEN,
        &home,
        &["mcp", "remote", "disable", "--yes"],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("disabled"), "stdout: {stdout}");
    assert!(!state.status.lock().unwrap().enabled);

    srv.abort();
}

#[tokio::test]
async fn remote_mcp_connections_access_and_revoke() {
    let state = MockState::default();
    *state.connections.lock().unwrap() = sample_connections();
    let (base, srv) = spawn_mock(state.clone()).await;
    let home = TempDir::new().unwrap();

    // Table headers and rows.
    let (code, stdout, stderr) = run_cli(
        &base,
        DEVICE_TOKEN,
        &home,
        &["mcp", "remote", "connections"],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    let header = stdout.lines().next().unwrap_or("");
    for col in ["NAME", "HOST", "ACCESS", "LAST USED", "ID"] {
        assert!(header.contains(col), "missing column {col} in {header}");
    }
    assert!(stdout.contains("ChatGPT"), "stdout: {stdout}");
    assert!(stdout.contains("chatgpt.com"), "stdout: {stdout}");
    assert!(stdout.contains("viewer"), "stdout: {stdout}");
    assert!(stdout.contains("never"), "stdout: {stdout}");
    assert!(stdout.contains("cccc0001"), "stdout: {stdout}");

    // Change access by unique name.
    let (code, stdout, stderr) = run_cli(
        &base,
        DEVICE_TOKEN,
        &home,
        &["mcp", "remote", "access", "ChatGPT", "developer"],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("developer"), "stdout: {stdout}");
    assert_eq!(state.connections.lock().unwrap()[0].role, Role::Developer);

    // Owner role is rejected by clap (exit code 2).
    let (code, _stdout, _stderr) = run_cli(
        &base,
        DEVICE_TOKEN,
        &home,
        &["mcp", "remote", "access", "ChatGPT", "owner"],
    )
    .await;
    assert_eq!(code, 2);

    // Duplicate names fail cleanly without mutating.
    state.connections.lock().unwrap()[1].name = "ChatGPT".into();
    let (code, _stdout, stderr) = run_cli(
        &base,
        DEVICE_TOKEN,
        &home,
        &["mcp", "remote", "access", "ChatGPT", "admin"],
    )
    .await;
    assert_eq!(code, 1, "stderr: {stderr}");
    assert!(
        stderr.contains("multiple connected apps"),
        "stderr: {stderr}"
    );

    // Revoke by full id requires confirmation without --yes, succeeds with --yes.
    let (code, _stdout, stderr) = run_cli(
        &base,
        DEVICE_TOKEN,
        &home,
        &["mcp", "remote", "revoke", CONN_1],
    )
    .await;
    assert_eq!(code, 1, "stderr: {stderr}");
    assert!(stderr.contains("--yes"), "stderr: {stderr}");
    assert_eq!(state.connections.lock().unwrap().len(), 2);

    let (code, stdout, stderr) = run_cli(
        &base,
        DEVICE_TOKEN,
        &home,
        &["mcp", "remote", "revoke", CONN_1, "--yes", "--json"],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    let val: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(val["revoked"], CONN_1);
    assert_eq!(state.connections.lock().unwrap().len(), 1);

    srv.abort();
}

#[tokio::test]
async fn remote_mcp_older_server_404_message() {
    let state = MockState::default();
    *state.not_found_mode.lock().unwrap() = true;
    let (base, srv) = spawn_mock(state).await;
    let home = TempDir::new().unwrap();

    for args in [
        &["mcp", "remote", "status"][..],
        &["mcp", "remote", "enable"][..],
        &["mcp", "remote", "connections"][..],
    ] {
        let (code, _stdout, stderr) = run_cli(&base, DEVICE_TOKEN, &home, args).await;
        assert_eq!(code, 4, "args {args:?} stderr: {stderr}");
        assert!(
            stderr.contains("this server does not support remote MCP yet; update it"),
            "args {args:?} stderr: {stderr}"
        );
    }

    srv.abort();
}

#[tokio::test]
async fn bare_hoplet_mcp_still_serves_stdio() {
    let home = TempDir::new().unwrap();
    let bin = env!("CARGO_BIN_EXE_hoplet");
    let mut child = Command::new(bin)
        .env("HOPLET_CONFIG", home.path().join("config.toml"))
        .args(["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    {
        let stdin = child.stdin.as_mut().unwrap();
        let reqs = [
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2025-06-18" }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list"
            }),
        ];
        for req in reqs {
            stdin
                .write_all(format!("{req}\n").as_bytes())
                .await
                .unwrap();
        }
        stdin.flush().await.unwrap();
    }
    drop(child.stdin.take());

    let output = child.wait_with_output().await.unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "expected only 2 JSON-RPC lines, got: {stdout}"
    );

    let init: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "hoplet");

    let list: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(list["id"], 2);
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "system_status"));
}
