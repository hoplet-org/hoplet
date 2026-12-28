//! `hoplet machine` against a mock server: the requests it sends, what it prints,
//! and that the one-time invitation is shown once and never logged.

use std::process::Output;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use hoplet_api::{
    CreateMachineRequest, Machine, MachineConnectivity, MachineInvitation, MachineLifecycle,
    MachineRole,
};
use serde_json::Value;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::process::Command;

const INVITATION: &str = "hopinv_one_time_secret";

/// `METHOD /path body` of every request.
type Seen = Arc<Mutex<Vec<String>>>;

fn machine(id: &str, name: &str, lifecycle: MachineLifecycle) -> Machine {
    Machine {
        id: id.into(),
        name: name.into(),
        local: false,
        lifecycle,
        connectivity: MachineConnectivity::Offline,
        roles: vec![MachineRole::Build],
        agent_version: None,
        // Agent-reported text must not reach the terminal as control codes.
        platform: Some("linux/amd64\u{1b}[2J".into()),
        engine: None,
        protocol: None,
        cpus: Some(4),
        memory_bytes: Some(8 << 30),
        free_disk_bytes: None,
        slots: Some(2),
        available_slots: Some(1),
        last_seen_at: None,
    }
}

async fn handle(State(seen): State<Seen>, method: Method, uri: Uri, body: String) -> Response {
    seen.lock()
        .unwrap()
        .push(format!("{method} {} {body}", uri.path()).trim_end().into());
    let builder = machine("m-1", "builder", MachineLifecycle::Ready);
    let invitation = |name: &str| MachineInvitation {
        machine: machine("m-2", name, MachineLifecycle::Pending),
        invitation: INVITATION.into(),
        expires_at: "2030-01-01T00:00:00Z".into(),
        controller_url: "https://ctl.example:7443".into(),
    };
    let project = |id: &str, name: &str, slug: &str| serde_json::json!({"id": id, "name": name, "slug": slug});
    match (method.as_str(), uri.path()) {
        ("GET", "/api/v1/projects") => Json(serde_json::json!([{
            "id": "p-1", "name": "Demo App", "slug": "demo", "description": "",
            "app_count": 0, "created_at": "2030-01-01T00:00:00Z"
        }]))
        .into_response(),
        ("GET", "/api/v1/machines/m-1/projects") => {
            Json(vec![project("p-1", "Demo App", "demo")]).into_response()
        }
        ("PUT" | "DELETE", "/api/v1/machines/m-1/projects/p-1") => {
            StatusCode::NO_CONTENT.into_response()
        }
        ("GET" | "PUT", "/api/v1/machines/m-1/gateway") => {
            let endpoint =
                serde_json::json!({"address":"10.0.0.2:8443","certificate_sha256":"a".repeat(64)});
            let approved = method == Method::PUT;
            if approved {
                assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), endpoint);
            }
            Json(serde_json::json!({
                "status": if approved { "approved" } else { "pending" },
                "advertised": endpoint,
                "approved": approved.then_some(endpoint.clone())
            }))
            .into_response()
        }
        ("DELETE", "/api/v1/machines/m-1/gateway") => StatusCode::NO_CONTENT.into_response(),
        ("GET", "/api/v1/machines") => Json(vec![builder]).into_response(),
        ("GET", "/api/v1/machines/m-1") => Json(builder).into_response(),
        ("POST", "/api/v1/machines") => {
            let req: CreateMachineRequest = serde_json::from_str(&body).unwrap();
            (StatusCode::CREATED, Json(invitation(&req.name))).into_response()
        }
        ("POST", "/api/v1/machines/m-1/invitation") => Json(invitation("builder")).into_response(),
        ("POST", "/api/v1/machines/m-1/drain") => {
            Json(machine("m-1", "builder", MachineLifecycle::Draining)).into_response()
        }
        ("POST", "/api/v1/machines/m-1/resume") => Json(builder).into_response(),
        ("POST", "/api/v1/machines/m-1/revoke") => {
            Json(machine("m-1", "builder", MachineLifecycle::Revoked)).into_response()
        }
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
        .env("HOPLET_TOKEN", "hoplet_machines_token")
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
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[tokio::test]
async fn list_and_show_read_inventory() {
    let (base, _) = mock().await;
    let table = stdout(&hoplet(&base, &["machine", "list"]).await);
    assert!(table.contains("builder") && table.contains("offline"));

    let json: Value =
        serde_json::from_str(&stdout(&hoplet(&base, &["machines", "ls", "--json"]).await)).unwrap();
    assert_eq!(json[0]["id"], "m-1");

    for wanted in ["builder", "m-1"] {
        let shown = stdout(&hoplet(&base, &["machine", "show", wanted]).await);
        assert!(shown.contains("linux/amd64") && shown.contains("8.0 GB"));
        assert!(!shown.contains('\u{1b}'), "{shown:?}");
    }

    let missing = hoplet(&base, &["machine", "show", "nope"]).await;
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("hoplet machine list"));
}

#[tokio::test]
async fn add_shows_the_invitation_once_and_never_on_stderr() {
    let (base, seen) = mock().await;
    let out = hoplet(&base, &["-v", "machine", "add", "new", "--role", "build"]).await;
    let text = stdout(&out);
    assert_eq!(text.matches(INVITATION).count(), 1, "{text}");
    assert!(text.contains("hoplet-agent join --controller https://ctl.example:7443"));
    assert!(!String::from_utf8_lossy(&out.stderr).contains(INVITATION));
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [r#"POST /api/v1/machines {"name":"new","roles":["build"]}"#]
    );

    let json: Value = serde_json::from_str(&stdout(
        &hoplet(&base, &["machine", "add", "new", "--json"]).await,
    ))
    .unwrap();
    assert_eq!(json["invitation"], INVITATION);

    // `-o name` is only the secret, to pipe into `hoplet-agent join`.
    let piped = stdout(&hoplet(&base, &["machine", "invite", "builder", "-o", "name"]).await);
    assert_eq!(piped, format!("{INVITATION}\n"));
}

#[tokio::test]
async fn drain_resume_and_revoke() {
    let (base, seen) = mock().await;
    assert!(stdout(&hoplet(&base, &["machine", "drain", "builder"]).await).contains("draining"));
    assert!(stdout(&hoplet(&base, &["machine", "resume", "builder"]).await).contains("ready"));

    seen.lock().unwrap().clear();
    let refused = hoplet(&base, &["machine", "revoke", "builder"]).await;
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--yes"));
    assert_eq!(seen.lock().unwrap().as_slice(), ["GET /api/v1/machines"]);

    let json: Value = serde_json::from_str(&stdout(
        &hoplet(&base, &["machine", "revoke", "builder", "--yes", "--json"]).await,
    ))
    .unwrap();
    assert_eq!(json["lifecycle"], "revoked");
}

#[tokio::test]
async fn grant_list_and_ungrant_projects() {
    let (base, seen) = mock().await;
    let granted = stdout(&hoplet(&base, &["machine", "grant", "builder", "demo"]).await);
    assert!(granted.contains("Demo App") && granted.contains("builder"));
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        "PUT /api/v1/machines/m-1/projects/p-1"
    );

    let listed = stdout(&hoplet(&base, &["machine", "grants", "builder"]).await);
    assert!(listed.contains("demo") && listed.contains("Demo App"));

    seen.lock().unwrap().clear();
    let refused = hoplet(&base, &["machine", "ungrant", "builder", "p-1"]).await;
    assert!(!refused.status.success());
    assert!(!seen.lock().unwrap().iter().any(|r| r.starts_with("DELETE")));
    stdout(
        &hoplet(
            &base,
            &["machine", "ungrant", "builder", "Demo App", "--yes"],
        )
        .await,
    );
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        "DELETE /api/v1/machines/m-1/projects/p-1"
    );

    let missing = hoplet(&base, &["machine", "grant", "builder", "nope"]).await;
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("hoplet project list"));
}

#[tokio::test]
async fn an_older_server_is_named_as_the_problem() {
    let base = serve(Router::new()).await;
    let out = hoplet(&base, &["machine", "list"]).await;
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("does not support machines"));
}

#[tokio::test]
async fn runtime_gateway_actions_require_confirmation_and_exact_identity() {
    let (base, seen) = mock().await;
    let fingerprint = "a".repeat(64);
    let out = hoplet(&base, &["machine", "gateway", "builder"]).await;
    assert!(stdout(&out).contains(&fingerprint));
    let mut args = vec![
        "machine",
        "approve-gateway",
        "builder",
        "10.0.0.2:8443",
        &fingerprint,
    ];
    assert!(!hoplet(&base, &args).await.status.success());
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.starts_with("PUT "))
    );
    args.extend(["--yes", "--json"]);
    let out = hoplet(&base, &args).await;
    assert_eq!(
        serde_json::from_str::<Value>(&stdout(&out)).unwrap()["status"],
        "approved"
    );
    let out = hoplet(&base, &["machine", "withdraw-gateway", "builder", "--yes"]).await;
    stdout(&out);
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .any(|line| line == "DELETE /api/v1/machines/m-1/gateway")
    );
}
