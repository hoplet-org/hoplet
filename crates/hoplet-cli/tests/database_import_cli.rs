//! `hoplet db import` against a mock server: the one request it sends, and what it prints.

use std::process::Output;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::process::Command;

struct Upload {
    query: Vec<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
}

#[derive(Clone)]
struct Mock {
    status: StatusCode,
    uploads: Arc<Mutex<Vec<Upload>>>,
}

async fn handle(
    State(mock): State<Mock>,
    method: Method,
    uri: Uri,
    Query(query): Query<Vec<(String, String)>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match (method.as_str(), uri.path()) {
        ("GET", "/api/v1/projects") => Json(json!([{
            "id": "p 1&x", "name": "Demo App", "slug": "demo", "description": "",
            "app_count": 0, "created_at": "2030-01-01T00:00:00Z"
        }]))
        .into_response(),
        ("POST", "/api/v1/databases/import") => {
            mock.uploads.lock().unwrap().push(Upload {
                query,
                headers,
                body,
            });
            if mock.status != StatusCode::CREATED {
                let error = json!({"error": {"code": "x", "message": "the dump was refused"}});
                return (mock.status, Json(error)).into_response();
            }
            let made = json!({
                "database": {
                    "id": "d-1", "project_id": "p 1&x", "project_name": "Demo App",
                    "name": "shop", "engine": "postgres", "version": "17",
                    "status": "running", "error": null, "host": "shop", "port": 5432,
                    "username": "shop", "db_name": "shop", "host_port": null,
                    "created_at": "2030-01-01T00:00:00Z"
                },
                "validation": {"tables": 3, "indexes": 4, "sequences": 1}
            });
            (mock.status, Json(made)).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn mock(status: StatusCode) -> (String, Mock) {
    let mock = Mock {
        status,
        uploads: Arc::default(),
    };
    let app = Router::new()
        .fallback(handle)
        .layer(DefaultBodyLimit::disable())
        .with_state(mock.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, mock)
}

/// Larger than one stream chunk and not UTF-8.
fn dump() -> Vec<u8> {
    let mut bytes = b"PGDMP\x01\x0e\x00".to_vec();
    bytes.extend((0..3 * 1024 * 1024u32).map(|i| i as u8));
    bytes
}

async fn hoplet(base: &str, args: &[&str]) -> Output {
    let home = TempDir::new().unwrap();
    std::fs::write(home.path().join("shop.dump"), dump()).unwrap();
    Command::new(env!("CARGO_BIN_EXE_hoplet"))
        .env("HOPLET_CONFIG", home.path().join("config.toml"))
        .env("HOPLET_TOKEN", "hoplet_import_token")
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

const IMPORT: [&str; 6] = ["db", "import", "shop", "shop.dump", "--project", "demo"];

#[tokio::test]
async fn streams_the_file_and_prints_the_validation() {
    let (base, mock) = mock(StatusCode::CREATED).await;
    let text = stdout(&hoplet(&base, &IMPORT).await);
    assert!(text.contains("Demo App/shop"), "{text}");
    for line in ["Tables      3", "Indexes     4", "Sequences   1"] {
        assert!(text.contains(line), "{text}");
    }
    assert!(text.contains("source"), "{text}");

    let uploads = mock.uploads.lock().unwrap();
    assert_eq!(uploads.len(), 1);
    let sent = &uploads[0];
    assert!(sent.body == dump(), "the body differs from the file");
    assert_eq!(
        sent.query,
        [
            ("project_id".to_owned(), "p 1&x".to_owned()),
            ("name".to_owned(), "shop".to_owned()),
        ]
    );
    assert_eq!(sent.headers["content-type"], "application/octet-stream");
    assert_eq!(sent.headers["content-length"], dump().len().to_string());
    assert_eq!(sent.headers["authorization"], "Bearer hoplet_import_token");
}

#[tokio::test]
async fn encodes_the_name_and_sends_version_and_digest() {
    let (base, mock) = mock(StatusCode::CREATED).await;
    let digest = "a".repeat(64);
    let name = "my shop&version=1#?+";
    let args = [
        "db",
        "import",
        name,
        "shop.dump",
        "--project",
        "demo",
        "--version",
        "16",
        "--sha256",
        &digest,
        "--json",
    ];
    let made: Value = serde_json::from_str(&stdout(&hoplet(&base, &args).await)).unwrap();
    assert_eq!(made["database"]["id"], "d-1");
    assert_eq!(
        made["validation"],
        json!({"tables": 3, "indexes": 4, "sequences": 1})
    );

    let uploads = mock.uploads.lock().unwrap();
    let query: Vec<(&str, &str)> = uploads[0]
        .query
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(
        query,
        [
            ("project_id", "p 1&x"),
            ("name", name),
            ("version", "16"),
            ("sha256", digest.as_str()),
        ]
    );
}

#[tokio::test]
async fn name_output_is_only_the_database() {
    let (base, _) = mock(StatusCode::CREATED).await;
    let mut args = IMPORT.to_vec();
    args.extend(["-o", "name"]);
    assert_eq!(stdout(&hoplet(&base, &args).await), "Demo App/shop\n");
}

#[tokio::test]
async fn a_failed_import_is_sent_once() {
    for status in [
        StatusCode::BAD_REQUEST,
        StatusCode::SERVICE_UNAVAILABLE,
        StatusCode::TEMPORARY_REDIRECT,
    ] {
        let (base, mock) = mock(status).await;
        let out = hoplet(&base, &IMPORT).await;
        assert!(!out.status.success(), "{status}");
        assert_eq!(mock.uploads.lock().unwrap().len(), 1, "{status}");
    }
}

#[tokio::test]
async fn a_lost_answer_is_not_retried_and_says_to_check_first() {
    use tokio::io::AsyncReadExt as _;

    // Answers the project lookup, then takes the upload and hangs up.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let posts = Arc::new(Mutex::new(0));
    let seen = posts.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                use tokio::io::AsyncWriteExt as _;
                let mut buf = vec![0; 64 * 1024];
                let n = socket.read(&mut buf).await.unwrap();
                if buf[..n].starts_with(b"GET ") {
                    let body = r#"[{"id":"p-1","name":"Demo","slug":"demo","description":"","app_count":0,"created_at":"2030-01-01T00:00:00Z"}]"#;
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                        body.len()
                    );
                    socket.write_all(reply.as_bytes()).await.unwrap();
                } else if buf[..n].starts_with(b"POST ") {
                    *seen.lock().unwrap() += 1;
                    let mut left = dump().len().saturating_sub(n);
                    while left > 0 {
                        match socket.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => left = left.saturating_sub(n),
                        }
                    }
                }
            });
        }
    });

    let out = hoplet(&base, &IMPORT).await;
    assert!(!out.status.success());
    assert!(stderr(&out).contains("hoplet db ls"), "{}", stderr(&out));
    assert_eq!(*posts.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_missing_or_non_regular_file_sends_nothing() {
    let (base, mock) = mock(StatusCode::CREATED).await;
    for file in ["absent.dump", "."] {
        let out = hoplet(&base, &["db", "import", "shop", file, "--project", "demo"]).await;
        assert!(!out.status.success());
        assert!(stderr(&out).contains(file), "{}", stderr(&out));
    }
    assert!(mock.uploads.lock().unwrap().is_empty());
}

#[tokio::test]
async fn unreadable_success_requires_checking_before_retry() {
    let (base, mock) = mock(StatusCode::OK).await;
    let out = hoplet(&base, &IMPORT).await;
    assert!(!out.status.success());
    assert!(stderr(&out).contains("hoplet db ls"), "{}", stderr(&out));
    assert_eq!(mock.uploads.lock().unwrap().len(), 1);
}
