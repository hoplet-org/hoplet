//! Integration tests for the non-interactive agent-facing commands: connection scope
//! policy, automation webhooks, plan approvals with reasons, and preview lifecycle.
//! Each test runs the real `hoplet` binary against a mock server and checks the request
//! body it sent, the exit code, and the JSON it printed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post},
};
use hoplet_api::{
    App, AppStatus, CreatedWebhook, ErrorBody, ErrorDetail, McpConnection, McpScopePolicy,
    PreviewInfo, Project, Role, SourceKind, Webhook, WebhookDelivery, WebhookDeliveryStatus,
    WebhookEvent, WebhookFilter, WebhookKind,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::process::Command;

const TOKEN: &str = "hoplet_agent_cli_token";
const PROJ_ID: &str = "01940000-0000-7000-8000-0000000000a1";
const APP_ID: &str = "01940000-0000-7000-8000-000000001001";
const PREVIEW_ID: &str = "01940000-0000-7000-8000-000000001099";
const CONN_ID: &str = "01940000-0000-7000-8000-0000cccc0001";
const HOOK_ID: &str = "01940000-0000-7000-8000-0000dddd0001";

#[derive(Default)]
struct Mock {
    connection: Option<McpConnection>,
    webhooks: Vec<Webhook>,
    webhook_bodies: Vec<Value>,
    deleted_webhooks: Vec<String>,
    patched_connections: Vec<Value>,
    decide_bodies: Vec<Value>,
    preview_bodies: Vec<Value>,
    extend_bodies: Vec<Value>,
}

type Shared = Arc<Mutex<Mock>>;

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

fn authorized(headers: &HeaderMap) -> Option<Response> {
    let ok = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        == Some(TOKEN);
    (!ok).then(|| api_error(StatusCode::UNAUTHORIZED, "unauthorized", "invalid token"))
}

fn prod_app() -> App {
    App {
        id: APP_ID.into(),
        project_id: PROJ_ID.into(),
        project_name: "Alpha".into(),
        name: "web".into(),
        slug: "web".into(),
        source_kind: SourceKind::Git,
        build_type: hoplet_api::BuildType::Auto,
        image: None,
        git_url: Some("https://github.com/acme/web.git".into()),
        git_branch: Some("main".into()),
        dockerfile_path: "Dockerfile".into(),
        compose_path: "docker-compose.yml".into(),
        compose_service: None,
        port: 3000,
        memory_mb: Some(256),
        cpu_millis: Some(500),
        health_path: Some("/health".into()),
        status: AppStatus::Running,
        current_deployment_id: None,
        host_port: Some(41001),
        domains: vec!["web.example.com".into()],
        primary_url: Some("https://web.example.com".into()),
        volumes: vec![],
        last_crash: None,
        auto_deploy: false,
        framework: None,
        service_kind: hoplet_api::ServiceKind::default(),
        static_site: None,
        build_cmd: None,
        start_cmd: None,
        release_cmd: None,
        from_service: None,
        memory_high_mb: None,
        sleep_after_secs: None,
        sleeping: false,
        last_request_at: None,
        secrets_restart_needed: false,
        parent_app_id: None,
        preview_name: None,
        preview_expires_at: None,
        created_at: "2026-11-20T00:00:00Z".into(),
        updated_at: "2026-11-22T00:00:00Z".into(),
    }
}

fn sample_preview(name: &str) -> PreviewInfo {
    PreviewInfo {
        id: PREVIEW_ID.into(),
        parent_app_id: APP_ID.into(),
        parent_app_name: "web".into(),
        project_id: PROJ_ID.into(),
        preview_name: name.into(),
        git_branch: Some("feat/login".into()),
        pr_number: None,
        status: AppStatus::Running,
        sleeping: false,
        last_request_at: None,
        url: Some(format!("https://{name}.preview.example.com")),
        domains: vec![],
        memory_mb: Some(256),
        sleep_after_secs: None,
        expires_at: Some("2026-12-27T00:00:00Z".into()),
        ttl_seconds: None,
        created_by_connection_id: None,
        created_by_client: None,
        ephemeral_db_id: None,
        database_engine: None,
        database_status: None,
        created_at: "2026-12-26T00:00:00Z".into(),
        updated_at: "2026-12-26T00:00:00Z".into(),
    }
}

fn sample_webhook() -> Webhook {
    Webhook {
        id: HOOK_ID.into(),
        name: "ops-agent".into(),
        kind: WebhookKind::Json,
        url_host: Some("hooks.example.com".into()),
        header_names: vec!["Authorization".into()],
        github: None,
        events: vec![WebhookEvent::AppCrashed],
        filter: WebhookFilter::default(),
        cooldown_seconds: 300,
        max_per_hour: 12,
        enabled: true,
        last_attempt_at: None,
        last_success_at: None,
        last_error: None,
        created_at: "2026-12-20T00:00:00Z".into(),
    }
}

fn sample_connection() -> McpConnection {
    McpConnection {
        id: CONN_ID.into(),
        name: "Claude".into(),
        client_host: "claude.ai".into(),
        role: Role::Developer,
        scope_policy: None,
        last_ip: None,
        last_used_at: None,
        created_at: "2026-12-21T00:00:00Z".into(),
    }
}

async fn list_projects(State(_): State<Shared>, headers: HeaderMap) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    Json(vec![Project {
        id: PROJ_ID.into(),
        name: "Alpha".into(),
        slug: "alpha".into(),
        description: String::new(),
        app_count: 1,
        spec_revision: None,
        created_at: "2026-11-20T00:00:00Z".into(),
    }])
    .into_response()
}

async fn resolve_app(headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    if q.get("ref").map(String::as_str) == Some("web") {
        Json(prod_app()).into_response()
    } else {
        api_error(StatusCode::NOT_FOUND, "not_found", "app not found")
    }
}

async fn list_connections(State(st): State<Shared>, headers: HeaderMap) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    let st = st.lock().unwrap();
    Json(st.connection.iter().cloned().collect::<Vec<_>>()).into_response()
}

async fn patch_connection(
    State(st): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    let mut st = st.lock().unwrap();
    st.patched_connections.push(body.clone());
    let Some(conn) = st.connection.as_mut() else {
        return api_error(StatusCode::NOT_FOUND, "not_found", "connection not found");
    };
    if conn.id != id {
        return api_error(StatusCode::NOT_FOUND, "not_found", "connection not found");
    }
    if let Some(role) = body.get("role").cloned() {
        conn.role = serde_json::from_value(role).unwrap();
    }
    if let Some(policy) = body.get("scope_policy").filter(|v| !v.is_null()) {
        conn.scope_policy = Some(serde_json::from_value::<McpScopePolicy>(policy.clone()).unwrap());
    }
    Json(conn.clone()).into_response()
}

async fn list_webhooks(State(st): State<Shared>, headers: HeaderMap) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    Json(st.lock().unwrap().webhooks.clone()).into_response()
}

async fn create_webhook(
    State(st): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    let mut st = st.lock().unwrap();
    st.webhook_bodies.push(body);
    let hook = sample_webhook();
    st.webhooks.push(hook.clone());
    Json(CreatedWebhook {
        webhook: hook,
        signing_secret: Some("whsec_test_once".into()),
    })
    .into_response()
}

async fn delete_webhook(
    State(st): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    let mut st = st.lock().unwrap();
    st.deleted_webhooks.push(id.clone());
    st.webhooks.retain(|h| h.id != id);
    StatusCode::NO_CONTENT.into_response()
}

async fn webhook_deliveries(
    State(_): State<Shared>,
    headers: HeaderMap,
    Path(_id): Path<String>,
) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    Json(vec![WebhookDelivery {
        id: "dlv_1".into(),
        event_id: "evt_1".into(),
        event_type: "app.crashed".into(),
        status: WebhookDeliveryStatus::Failed,
        attempts: 3,
        response_status: Some(502),
        error: Some("bad gateway".into()),
        next_attempt_at: None,
        created_at: "2026-12-26T01:00:00Z".into(),
        finished_at: Some("2026-12-26T01:00:10Z".into()),
    }])
    .into_response()
}

fn pending_card(plan_id: &str) -> Value {
    json!({
        "plan_id": plan_id,
        "project_id": PROJ_ID,
        "project_name": "Alpha",
        "status": "pending",
        "requester": { "name": "Claude", "origin": "mcp" },
        "summary": "Claude wants to apply a plan on `web`.",
        "changes": [],
        "destructive_ops": [],
        "warnings": [],
        "budget": {
            "host_total_bytes": 0, "system_reserve_bytes": 0, "databases_bytes": 0,
            "server_overhead_bytes": 0, "available_bytes": 0, "guaranteed_high_bytes": 0,
            "worst_case_max_bytes": 0, "overcommit_ratio": 0.0, "max_overcommit_ratio": 1.5,
            "status": "ok", "memory_high_supported": false, "items": []
        },
        "rendered_diff": "",
        "created_at": "2026-12-26T00:00:00Z",
        "expires_at": "2026-12-27T00:00:00Z"
    })
}

async fn list_approvals(headers: HeaderMap) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    Json(vec![pending_card("pln_42")]).into_response()
}

async fn decide(
    State(st): State<Shared>,
    headers: HeaderMap,
    Path(plan_id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    st.lock().unwrap().decide_bodies.push(body.clone());
    Json(json!({
        "plan_id": plan_id,
        "project_id": PROJ_ID,
        "project_name": "Alpha",
        "status": "rejected",
        "requester": { "name": "Claude", "origin": "mcp" },
        "summary": "Claude wants to apply a plan on `web`.",
        "changes": [],
        "destructive_ops": [],
        "warnings": [],
        "budget": {
            "host_total_bytes": 0, "system_reserve_bytes": 0, "databases_bytes": 0,
            "server_overhead_bytes": 0, "available_bytes": 0, "guaranteed_high_bytes": 0,
            "worst_case_max_bytes": 0, "overcommit_ratio": 0.0, "max_overcommit_ratio": 1.5,
            "status": "ok", "memory_high_supported": false, "items": []
        },
        "rendered_diff": "",
        "created_at": "2026-12-26T00:00:00Z",
        "expires_at": "2026-12-27T00:00:00Z",
        "decision": {
            "decision": "reject",
            "source": "web",
            "actor": "owner@example.com",
            "reason": body.get("reason").cloned().unwrap_or(Value::Null),
            "decided_at": "2026-12-26T02:00:00Z"
        }
    }))
    .into_response()
}

async fn list_previews(headers: HeaderMap) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    Json(vec![sample_preview("pr-99-checkout")]).into_response()
}

async fn create_preview(
    State(st): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    let name = body["preview_name"].as_str().unwrap_or("x").to_string();
    st.lock().unwrap().preview_bodies.push(body);
    Json(sample_preview(&name)).into_response()
}

async fn extend_preview(
    State(st): State<Shared>,
    headers: HeaderMap,
    Path(_id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = authorized(&headers) {
        return r;
    }
    st.lock().unwrap().extend_bodies.push(body);
    Json(sample_preview("pr-99-checkout")).into_response()
}

async fn spawn(state: Shared) -> String {
    let app = Router::new()
        .route("/api/v1/meta", get(|| async {
            Json(json!({"api_version":1,"server_version":"test","capabilities":["scoped_oauth","ephemeral_previews"]}))
        }))
        .route("/api/v1/projects", get(list_projects))
        .route("/api/v1/apps/resolve", get(resolve_app))
        .route("/api/v1/mcp/connections", get(list_connections))
        .route("/api/v1/mcp/connections/{id}", patch(patch_connection))
        .route("/api/v1/webhooks", get(list_webhooks).post(create_webhook))
        .route("/api/v1/webhooks/{id}", delete(delete_webhook))
        .route("/api/v1/webhooks/{id}/deliveries", get(webhook_deliveries))
        .route("/api/v1/approvals", get(list_approvals))
        .route("/api/v1/approvals/{id}/decide", post(decide))
        .route(
            "/api/v1/apps/{id}/previews",
            get(list_previews).post(create_preview),
        )
        .route("/api/v1/previews/{id}/extend", post(extend_preview))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

/// Run `hoplet --server <base> [-o json] <args…>` with a clean config. Returns (exit, stdout, stderr).
async fn run(base: &str, home: &TempDir, json: bool, args: &[&str]) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hoplet"));
    cmd.env("HOPLET_CONFIG", home.path().join("config.toml"))
        .env("HOPLET_TOKEN", TOKEN)
        .env("NO_COLOR", "1")
        .env_remove("HOPLET_CONTEXT")
        .env_remove("HOPLET_URL")
        .env_remove("HOPLET_INSECURE")
        .current_dir(home.path())
        .stdin(std::process::Stdio::null())
        .args(["--server", base]);
    if json {
        cmd.args(["-o", "json"]);
    }
    let out = cmd.args(args).output().await.unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn new_state() -> Shared {
    Arc::new(Mutex::new(Mock {
        connection: Some(sample_connection()),
        ..Default::default()
    }))
}

#[tokio::test]
async fn policy_set_keeps_role_and_sends_a_typed_scope_policy() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();

    let (code, _, stderr) = run(
        &base,
        &home,
        false,
        &[
            "mcp",
            "remote",
            "policy",
            "set",
            "Claude",
            "--preset",
            "custom",
            "--project",
            "alpha",
            "--env",
            "preview,staging",
            "--capability",
            "previews:manage,logs:read",
            "--destructive",
            "require-approval",
            "--preview-ram-mb",
            "512",
            "--max-previews",
            "3",
            "--expires",
            "7d",
        ],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");

    let st = st.lock().unwrap();
    let body = &st.patched_connections[0];
    assert_eq!(body["role"], "developer", "role must not change: {body}");
    let policy = &body["scope_policy"];
    assert_eq!(policy["preset"], "custom");
    assert_eq!(policy["project_ids"], json!([PROJ_ID]));
    assert_eq!(policy["environments"], json!(["preview", "staging"]));
    assert_eq!(
        policy["capabilities"],
        json!(["previews:manage", "logs:read"])
    );
    assert_eq!(policy["approvals"]["destructive"], "require_approval");
    assert_eq!(policy["approvals"]["prod_deploy"], "block");
    assert_eq!(policy["preview_ram_limit_mb"], 512);
    assert_eq!(policy["max_previews"], 3);
    assert!(
        policy["expires_at"]
            .as_str()
            .is_some_and(|s| s.contains('T'))
    );
}

#[tokio::test]
async fn policy_rejects_unknown_values_and_fixed_presets_with_flags() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();

    let (code, _, stderr) = run(
        &base,
        &home,
        false,
        &[
            "mcp",
            "remote",
            "policy",
            "set",
            "Claude",
            "--capability",
            "apps:delete",
        ],
    )
    .await;
    assert_ne!(code, 0);
    assert!(
        stderr.contains("apps:delete") && stderr.contains("apps:read"),
        "{stderr}"
    );

    let (code, _, stderr) = run(
        &base,
        &home,
        false,
        &[
            "mcp",
            "remote",
            "policy",
            "set",
            "Claude",
            "--preset",
            "observer",
            "--env",
            "production",
        ],
    )
    .await;
    assert_ne!(code, 0);
    assert!(stderr.contains("--preset custom"), "{stderr}");
    assert!(st.lock().unwrap().patched_connections.is_empty());
}

#[tokio::test]
async fn policy_show_json_prints_the_stored_policy() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();

    let (code, stdout, stderr) = run(
        &base,
        &home,
        true,
        &["mcp", "remote", "policy", "show", "Claude"],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(stdout.trim(), "null", "no policy stored yet: {stdout}");
}

#[tokio::test]
async fn automations_add_sends_contract_fields_and_prints_secret_once() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();

    let (code, stdout, stderr) = run(
        &base,
        &home,
        false,
        &[
            "automations",
            "add",
            "ops-agent",
            "--url",
            "https://hooks.example.com/x",
            "--events",
            "app.crashed,deploy.failed",
            "--cooldown",
            "10m",
            "--max-per-hour",
            "5",
            "--header",
            "Authorization=Bearer a=b",
        ],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("whsec_test_once"), "{stdout}");

    let st = st.lock().unwrap();
    let body = &st.webhook_bodies[0];
    assert_eq!(body["kind"], "json");
    assert_eq!(body["url"], "https://hooks.example.com/x");
    assert_eq!(body["events"], json!(["app.crashed", "deploy.failed"]));
    assert_eq!(body["cooldown_seconds"], 600);
    assert_eq!(body["max_per_hour"], 5);
    assert_eq!(
        body["headers"],
        json!([{ "name": "Authorization", "value": "Bearer a=b" }])
    );
}

#[tokio::test]
async fn automations_github_target_selects_workflow_dispatch() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();

    let (code, _, stderr) = run(
        &base,
        &home,
        true,
        &[
            "automations",
            "add",
            "triage",
            "--github",
            "acme/api",
            "--workflow",
            "triage.yml",
            "--ref",
            "main",
            "--events",
            "app.oom_killed",
        ],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    let st = st.lock().unwrap();
    let body = &st.webhook_bodies[0];
    assert_eq!(body["kind"], "github");
    assert!(body["url"].is_null());
    assert_eq!(body["github"]["mode"], "workflow_dispatch");
    assert_eq!(body["github"]["repository"], "acme/api");
    assert_eq!(body["github"]["workflow"], "triage.yml");
    assert_eq!(body["github"]["ref"], "main");
    assert_eq!(body["events"], json!(["app.oom_killed"]));
}

#[tokio::test]
async fn automations_rm_refuses_without_yes_and_logs_are_json() {
    let st = new_state();
    st.lock().unwrap().webhooks.push(sample_webhook());
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();

    // No terminal and no --yes: must refuse and send nothing.
    let (code, _, stderr) = run(&base, &home, false, &["automations", "rm", "ops-agent"]).await;
    assert_ne!(code, 0);
    assert!(stderr.contains("--yes"), "{stderr}");
    assert!(st.lock().unwrap().deleted_webhooks.is_empty());

    let (code, stdout, _) = run(&base, &home, true, &["automations", "logs", "ops-agent"]).await;
    assert_eq!(code, 0);
    let rows: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(rows[0]["status"], "failed");
    assert_eq!(rows[0]["response_status"], 502);

    let (code, _, stderr) = run(
        &base,
        &home,
        false,
        &["-y", "automations", "rm", "ops-agent"],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(
        st.lock().unwrap().deleted_webhooks,
        vec![HOOK_ID.to_string()]
    );
}

#[tokio::test]
async fn approval_reject_sends_reason_and_prints_decision_as_json() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();

    let (code, stdout, stderr) = run(
        &base,
        &home,
        true,
        &[
            "approvals",
            "reject",
            "pln_42",
            "--reason",
            "  Wait for tonight's backup  ",
        ],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    let card: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(card["plan_id"], "pln_42");
    assert_eq!(card["decision"]["reason"], "Wait for tonight's backup");

    let st = st.lock().unwrap();
    assert_eq!(st.decide_bodies[0]["decision"], "reject");
    assert_eq!(st.decide_bodies[0]["reason"], "Wait for tonight's backup");
}

#[tokio::test]
async fn approvals_ls_lists_waiting_plans_as_json() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();
    let (code, stdout, stderr) = run(&base, &home, true, &["approvals", "ls"]).await;
    assert_eq!(code, 0, "stderr: {stderr}");
    let plans: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(plans[0]["plan_id"], "pln_42");
}

#[tokio::test]
async fn approval_reason_limit_is_checked_before_any_request() {
    let home = TempDir::new().unwrap();
    // Nothing listens here, so reaching the network would fail with a different error.
    let (code, _, stderr) = run(
        "http://127.0.0.1:9",
        &home,
        false,
        &["approvals", "reject", "pln_1", "--reason", &"x".repeat(501)],
    )
    .await;
    assert_ne!(code, 0);
    assert!(stderr.contains("limit is 500"), "{stderr}");
}

#[tokio::test]
async fn previews_create_sends_lifecycle_options_and_extend_sends_ttl() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();

    let (code, _, stderr) = run(
        &base,
        &home,
        false,
        &[
            "previews",
            "create",
            "Feat Login",
            "--app",
            "web",
            "--branch",
            "feat/login",
            "--ttl",
            "2h",
            "--sleep-after-idle",
            "30m",
            "--database",
            "redis",
            "--memory-mb",
            "256",
        ],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    {
        let st = st.lock().unwrap();
        let body = &st.preview_bodies[0];
        assert_eq!(body["preview_name"], "feat-login");
        assert_eq!(body["git_branch"], "feat/login");
        assert_eq!(body["ttl_seconds"], 7_200);
        assert_eq!(body["sleep_after_idle_secs"], 1_800);
        assert_eq!(body["database"], "redis");
        assert_eq!(body["memory_mb"], 256);
    }

    let (code, _, stderr) = run(
        &base,
        &home,
        false,
        &[
            "previews",
            "extend",
            "pr-99-checkout",
            "--app",
            "web",
            "--ttl",
            "1d",
        ],
    )
    .await;
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(st.lock().unwrap().extend_bodies[0]["ttl_seconds"], 86_400);

    let (code, _, stderr) = run(
        &base,
        &home,
        false,
        &["previews", "create", "x", "--app", "web", "--ttl", "30s"],
    )
    .await;
    assert_ne!(code, 0);
    assert!(stderr.contains("between 1m and 30d"), "{stderr}");
}

#[test]
fn new_commands_are_registered_with_their_flags() {
    use clap::CommandFactory;
    let cmd = hoplet_cli::Cli::command();
    let find = |path: &[&str]| {
        let mut cur = &cmd;
        for name in path {
            cur = cur
                .get_subcommands()
                .find(|s| s.get_name() == *name || s.get_all_aliases().any(|a| a == *name))
                .unwrap_or_else(|| panic!("missing `{}`", path.join(" ")));
        }
        cur.clone()
    };
    let has_long = |path: &[&str], long: &str| {
        find(path)
            .get_arguments()
            .any(|a| a.get_long() == Some(long))
    };
    assert!(has_long(&["automation", "add"], "events"));
    assert!(has_long(&["automations", "logs"], "limit"));
    assert!(has_long(&["mcp", "remote", "policy", "set"], "capability"));
    assert!(has_long(&["approvals", "reject"], "reason"));
    assert!(has_long(&["previews", "create"], "ttl"));
    assert!(has_long(&["previews", "extend"], "ttl"));
}

#[tokio::test]
async fn policy_show_does_not_patch_the_connection() {
    let st = new_state();
    let base = spawn(st.clone()).await;
    let home = TempDir::new().unwrap();
    let (code, _, _) = run(
        &base,
        &home,
        false,
        &["mcp", "remote", "policy", "show", CONN_ID],
    )
    .await;
    assert_eq!(code, 0);
    assert!(st.lock().unwrap().patched_connections.is_empty());
}
