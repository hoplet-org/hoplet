//! `hoplet migrate apps preview|prepare|rollback` as a script would run them:
//! no terminal, so nothing may be written.

use std::process::Output;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::process::Command;

type Seen = Arc<Mutex<Vec<String>>>;

async fn handle(State(seen): State<Seen>, method: Method, uri: Uri) -> Response {
    seen.lock()
        .unwrap()
        .push(format!("{method} {}", uri.path()));
    let project = |id: &str, name: &str| {
        json!({ "id": id, "name": name, "slug": name, "description": "", "created_at": "2030-01-01T00:00:00Z",
                "app_count": 0 })
    };
    let spec = |id: &str, services: Value| {
        Json(json!({ "project_id": id, "revision": 4, "hash": "h",
                     "spec": { "version": 2, "project": { "name": id }, "services": services } }))
        .into_response()
    };
    match uri.path() {
        "/api/v1/projects" => {
            Json(json!([project("p-1", "moved"), project("p-2", "busy")])).into_response()
        }
        "/api/v1/projects/p-1/spec" => spec("p-1", json!({})),
        "/api/v1/projects/p-2/spec" => spec("p-2", json!({ "old": { "image": "nginx" } })),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn mock() -> (String, Seen) {
    let seen = Seen::default();
    let app = Router::new().fallback(handle).with_state(seen.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, seen)
}

fn input() -> Value {
    json!({
        "name": "Old box",
        "source_instance": "coolify.example",
        "source_fingerprint": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "apps": [{
            "server_id": "s1", "environment": "production", "native_id": "1",
            "name": "web", "port": 8080,
            "source": { "type": "git", "url": "https://github.com/acme/web", "branch": "main" }
        }]
    })
}

async fn hoplet(base: &str, input: &Value, args: &[&str]) -> Output {
    let home = TempDir::new().unwrap();
    std::fs::write(home.path().join("apps.json"), input.to_string()).unwrap();
    Command::new(env!("CARGO_BIN_EXE_hoplet"))
        .env("HOPLET_CONFIG", home.path().join("config.toml"))
        .env("HOPLET_TOKEN", "hoplet_migration_token")
        .env("NO_COLOR", "1")
        .env_remove("HOPLET_CONTEXT")
        .env_remove("HOPLET_URL")
        .env_remove("HOPLET_INSECURE")
        .current_dir(home.path())
        .stdin(std::process::Stdio::null())
        .args(["--server", base, "migrate", "apps"])
        .args(args)
        .output()
        .await
        .unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

const PREVIEW: [&str; 5] = ["preview", "--input", "apps.json", "--project", "moved"];

#[tokio::test]
async fn preview_shows_the_plan_and_only_reads() {
    let (base, seen) = mock().await;
    let mut args = PREVIEW.to_vec();
    args.push("--json");
    let out = hoplet(&base, &input(), &args).await;
    assert!(out.status.success(), "{}", stderr(&out));
    let shown: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(shown["project_id"], "p-1");
    assert_eq!(shown["revision"], 4);
    assert_eq!(shown["digest"].as_str().unwrap().len(), 64);
    assert_eq!(shown["plan"]["apps"][0]["source"]["branch"], "main");
    assert!(seen.lock().unwrap().iter().all(|r| r.starts_with("GET ")));
}

#[tokio::test]
async fn input_that_cannot_be_carried_whole_is_refused() {
    let (base, seen) = mock().await;
    let cases = [
        ("", "source_fingerprint", json!("canary-secret")),
        ("/apps/0", "route_host", json!("bad@canary-secret.example")),
        ("/apps/0", "health_path", json!("/?canary-secret")),
        ("/apps/0/source", "branch", json!("ghp_canary-secret")),
        ("/apps/0", "env", json!({ "A": "canary-secret" })),
        ("/apps/0", "domains", json!(["canary-secret.example"])),
        ("/apps/0/source", "commit", json!("canary-secret")),
        ("", "databases", json!(["canary-secret"])),
        (
            "/apps/0/source",
            "url",
            json!("https://u:canary-secret@github.com/acme/web"),
        ),
    ];
    for (parent, field, value) in cases {
        let mut bad = input();
        bad.pointer_mut(parent).unwrap()[field] = value;
        let out = hoplet(&base, &bad, &PREVIEW).await;
        assert!(!out.status.success(), "{field}");
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), stderr(&out));
        assert!(!said.contains("canary-secret"), "{said}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_project_with_services_is_not_a_target() {
    let (base, _) = mock().await;
    let out = hoplet(
        &base,
        &input(),
        &["preview", "--input", "apps.json", "--project", "busy"],
    )
    .await;
    assert!(!out.status.success());
    assert!(stderr(&out).contains("not empty"), "{}", stderr(&out));
}

#[tokio::test]
async fn prepare_needs_a_person_and_the_reviewed_digest() {
    let (base, seen) = mock().await;
    let base_args = ["prepare", "--input", "apps.json", "--project", "moved"];

    let missing = hoplet(&base, &input(), &base_args).await;
    assert!(
        stderr(&missing).contains("--digest"),
        "{}",
        stderr(&missing)
    );

    let mut args = base_args.to_vec();
    args.extend(["--digest", "0000"]);
    let stale = hoplet(&base, &input(), &args).await;
    assert!(!stale.status.success());
    assert!(
        stderr(&stale).contains("changed since"),
        "{}",
        stderr(&stale)
    );

    let mut preview = PREVIEW.to_vec();
    preview.push("--json");
    let out = hoplet(&base, &input(), &preview).await;
    let digest = serde_json::from_slice::<Value>(&out.stdout).unwrap()["digest"]
        .as_str()
        .unwrap()
        .to_string();
    let mut args = base_args.to_vec();
    args.extend(["--digest", &digest]);
    let piped = hoplet(&base, &input(), &args).await;
    assert!(!piped.status.success());
    assert!(stderr(&piped).contains("terminal"), "{}", stderr(&piped));

    args.push("--yes");
    let yes = hoplet(&base, &input(), &args).await;
    assert!(!yes.status.success());
    assert!(stderr(&yes).contains("--yes"), "{}", stderr(&yes));

    assert!(seen.lock().unwrap().iter().all(|r| r.starts_with("GET ")));
}
