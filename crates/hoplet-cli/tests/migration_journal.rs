//! `hoplet migrate list|status|events` against a mock server, and the typed
//! client calls for the rest of the migration journal API.

use std::process::Output;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use hoplet_api::{
    CreateMigrationRequest, MigrationActionRequest, MigrationPhase, MigrationPlan,
    MigrationRunState, MigrationVersionRequest, SubmitMigrationPlanRequest,
};
use hoplet_client::{Client, ClientOptions};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::process::Command;

/// `METHOD /path?query [last-event-id] body` of every request.
type Seen = Arc<Mutex<Vec<String>>>;

fn run(id: &str) -> Value {
    json!({
        "id": id, "name": "Old box", "source_instance": "coolify.example",
        "state": "paused", "phase": "prepare", "version": 3, "plan_digest": "abc123",
        "verified": false, "busy": false, "cancel_requested": false,
        "created_at": "2030-01-01T00:00:00Z", "updated_at": "2030-01-01T00:00:00Z"
    })
}

fn event(id: i64, run_id: &str) -> String {
    let data = json!({
        "id": id, "run_id": run_id, "kind": "step", "state": "preparing",
        // Text from the server must not reach the terminal as control codes.
        "step_key": format!("copy-{id}\u{1b}[2J"), "code": null, "at": "2030-01-01T00:00:00Z"
    });
    format!("id: {id}\nevent: migration\ndata: {data}\n\n")
}

const END: &str = "event: end\ndata: {}\n\n";

fn sse(body: String) -> Response {
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

async fn handle(
    State(seen): State<Seen>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Response {
    let resume = headers
        .get("last-event-id")
        .map(|v| format!(" [{}]", v.to_str().unwrap()))
        .unwrap_or_default();
    let path = uri.path_and_query().unwrap().as_str();
    seen.lock()
        .unwrap()
        .push(format!("{method} {path}{resume} {body}").trim_end().into());
    match (method.as_str(), uri.path()) {
        ("GET", "/api/v1/migrations") => Json(json!([run("m-1")])).into_response(),
        ("POST", "/api/v1/migrations") => (StatusCode::CREATED, Json(run("m-1"))).into_response(),
        ("GET", "/api/v1/migrations/m-1") => Json(json!({
            "run": run("m-1"),
            "plan": null,
            "steps": [{
                "key": "copy", "phase": "prepare", "action": "copy_volume",
                "status": "failed", "code": "disk_full", "checkpoint": null
            }]
        }))
        .into_response(),
        // Drops after two events, then finishes from where the client left off.
        ("GET", "/api/v1/migrations/m-1/events") => match uri.query() {
            None => sse(event(1, "m-1") + &event(2, "m-1")),
            Some("after=2") => sse(event(3, "m-1") + END),
            Some("after=7") => sse(event(8, "m-1")),
            Some("after=8") => sse(END.into()),
            other => panic!("unexpected query {other:?}"),
        },
        ("GET", "/api/v1/migrations/revoked/events") => {
            sse(event(1, "revoked") + "event: revoked\ndata: {\"reason\":\"auth_invalid\"}\n\n")
        }
        ("GET", "/api/v1/migrations/garbled/events") => {
            sse("id: 1\nevent: migration\ndata: {\"id\":1}\n\n".into())
        }
        // Never says `end`.
        ("GET", "/api/v1/migrations/open/events") => sse(String::new()),
        ("POST", _) => Json(run("m-1")).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

async fn mock() -> (String, Seen) {
    let seen = Seen::default();
    let app = Router::new().fallback(handle).with_state(seen.clone());
    (serve(app).await, seen)
}

async fn hoplet(base: &str, args: &[&str]) -> Output {
    let home = TempDir::new().unwrap();
    Command::new(env!("CARGO_BIN_EXE_hoplet"))
        .env("HOPLET_CONFIG", home.path().join("config.toml"))
        .env("HOPLET_TOKEN", "hoplet_migration_token")
        .env("NO_COLOR", "1")
        .env_remove("HOPLET_CONTEXT")
        .env_remove("HOPLET_URL")
        .env_remove("HOPLET_INSECURE")
        .current_dir(home.path())
        .stdin(std::process::Stdio::null())
        .args(["--server", base])
        .args(args)
        .output()
        .await
        .unwrap()
}

fn stdout(out: &Output) -> String {
    assert!(out.status.success(), "{}", stderr(out));
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[tokio::test]
async fn list_and_status_read_the_journal() {
    let (base, seen) = mock().await;
    let table = stdout(&hoplet(&base, &["migrate", "list"]).await);
    assert!(table.contains("m-1") && table.contains("Old box") && table.contains("paused"));

    let ids = stdout(&hoplet(&base, &["migrate", "list", "-o", "name"]).await);
    assert_eq!(ids, "m-1\n");

    let shown = stdout(&hoplet(&base, &["migrate", "status", "m-1"]).await);
    for wanted in ["paused", "prepare", "abc123", "copy_volume", "disk_full"] {
        assert!(shown.contains(wanted), "{wanted} missing from {shown}");
    }

    let json: Value = serde_json::from_str(&stdout(
        &hoplet(&base, &["migrate", "status", "m-1", "--json"]).await,
    ))
    .unwrap();
    assert_eq!(json["run"]["version"], 3);
    assert_eq!(json["steps"][0]["status"], "failed");

    assert!(seen.lock().unwrap().iter().all(|r| r.starts_with("GET ")));
}

#[tokio::test]
async fn events_resume_after_a_dropped_stream() {
    let (base, seen) = mock().await;
    let out = stdout(&hoplet(&base, &["migrate", "events", "m-1"]).await);
    for wanted in ["copy-1", "copy-2", "copy-3"] {
        assert_eq!(out.matches(wanted).count(), 1, "{out}");
    }
    assert!(!out.contains('\u{1b}'), "{out:?}");
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "GET /api/v1/migrations/m-1/events",
            "GET /api/v1/migrations/m-1/events?after=2 [2]",
        ]
    );
}

#[tokio::test]
async fn events_start_after_a_given_id_and_print_one_json_object_per_line() {
    let (base, seen) = mock().await;
    let out = stdout(
        &hoplet(
            &base,
            &["migrate", "events", "m-1", "--after", "7", "--json"],
        )
        .await,
    );
    let lines: Vec<Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["id"], 8);
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "GET /api/v1/migrations/m-1/events?after=7 [7]",
            "GET /api/v1/migrations/m-1/events?after=8 [8]",
        ]
    );
}

#[tokio::test]
async fn events_fail_when_revoked_unreadable_or_cut_off() {
    let (base, seen) = mock().await;
    let revoked = hoplet(&base, &["migrate", "events", "revoked"]).await;
    assert!(!revoked.status.success());
    assert!(
        stderr(&revoked).contains("no longer allowed"),
        "{}",
        stderr(&revoked)
    );
    assert_eq!(seen.lock().unwrap().len(), 1, "it must not reconnect");

    let garbled = hoplet(&base, &["migrate", "events", "garbled"]).await;
    assert!(!garbled.status.success());
    assert!(
        stderr(&garbled).contains("could not read"),
        "{}",
        stderr(&garbled)
    );

    // Takes the client's whole backoff, about 8 s.
    let open = hoplet(&base, &["migrate", "events", "open"]).await;
    assert!(!open.status.success());
    assert!(
        stderr(&open).contains("before the run finished"),
        "{}",
        stderr(&open)
    );
}

#[tokio::test]
async fn an_older_server_is_named_as_the_problem() {
    let base = serve(Router::new()).await;
    let out = hoplet(&base, &["migrate", "list"]).await;
    assert!(!out.status.success());
    assert!(stderr(&out).contains("does not support migrations"));
}

#[tokio::test]
async fn client_sends_each_change_to_its_route() {
    let (base, seen) = mock().await;
    let mut options = ClientOptions::new(base);
    options.token = Some("hoplet_migration_token".into());
    let client = Client::build(options).unwrap();
    let action = MigrationActionRequest {
        confirm_cutover: None,
        version: 3,
        plan_digest: "abc123".into(),
        idempotency_key: "k".into(),
    };
    let version = MigrationVersionRequest { version: 3 };
    let created = client
        .create_migration(&CreateMigrationRequest {
            name: "Old box".into(),
            source_instance: "coolify.example".into(),
            idempotency_key: "k".into(),
        })
        .await
        .unwrap();
    assert_eq!(created.state, MigrationRunState::Paused);
    assert_eq!(created.phase, Some(MigrationPhase::Prepare));
    let plan = SubmitMigrationPlanRequest {
        version: 3,
        plan: MigrationPlan {
            source_fingerprint: "f".into(),
            targets: vec![],
            resources: vec![],
            locks: vec![],
            steps: vec![],
            required_bytes: 0,
            apps: Vec::new(),
        },
    };
    client.plan_migration("m-1", &plan).await.unwrap();
    client.prepare_migration("m-1", &action).await.unwrap();
    client.verify_migration("m-1", &action).await.unwrap();
    client.cutover_migration("m-1", &action).await.unwrap();
    client.rollback_migration("m-1", &action).await.unwrap();
    client.finalize_migration("m-1", &action).await.unwrap();
    client.cancel_migration("m-1", &version).await.unwrap();
    client.reconcile_migration("m-1", &version).await.unwrap();
    // An id is one path segment.
    client.cancel_migration("a/b", &version).await.unwrap();

    let paths: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.split(' ').nth(1).unwrap().to_string())
        .collect();
    assert_eq!(
        paths,
        [
            "/api/v1/migrations",
            "/api/v1/migrations/m-1/plan",
            "/api/v1/migrations/m-1/prepare",
            "/api/v1/migrations/m-1/verify",
            "/api/v1/migrations/m-1/cutover",
            "/api/v1/migrations/m-1/rollback",
            "/api/v1/migrations/m-1/finalize",
            "/api/v1/migrations/m-1/cancel",
            "/api/v1/migrations/m-1/reconcile",
            "/api/v1/migrations/a%2Fb/cancel",
        ]
    );
}
