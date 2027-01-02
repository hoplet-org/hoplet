//! `hoplet migrate stage-files` against a mock server, confirmed on a real PTY.

#![cfg(target_os = "linux")]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CStr;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use hoplet_migrate::transfer::{CHUNK_SIZE, Kind, Manifest, scan};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const BASE: &str = "/api/v1/migrations/run-1/transfers";

#[derive(Default)]
struct Mock {
    requests: Vec<String>,
    manifest: Option<Manifest>,
    /// Kept across sessions, as the server's staging is.
    chunks: BTreeMap<String, usize>,
    sessions: u32,
    /// Fail this many chunk uploads after the first one is stored.
    failures: u32,
    failure: u16,
    wrong_identity: bool,
}

type Shared = Arc<Mutex<Mock>>;

fn hashes(manifest: &Manifest) -> BTreeSet<String> {
    manifest
        .entries
        .iter()
        .filter_map(|e| match &e.kind {
            Kind::File { chunks, .. } => Some(chunks.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

async fn handle(State(mock): State<Shared>, method: Method, uri: Uri, body: Bytes) -> Response {
    let mut mock = mock.lock().unwrap();
    let path = uri.path().to_owned();
    mock.requests.push(format!("{method} {path}"));
    let Some(rest) = path.strip_prefix(BASE) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let parts: Vec<&str> = rest.split('/').skip(1).collect();
    let status = |mock: &Mock| {
        let manifest = mock.manifest.as_ref().unwrap();
        let missing: Vec<String> = hashes(manifest)
            .into_iter()
            .filter(|h| !mock.chunks.contains_key(h))
            .collect();
        let id = if mock.wrong_identity {
            "0".repeat(64)
        } else {
            manifest.id().unwrap()
        };
        Json(json!({ "manifest_id": id, "missing": missing })).into_response()
    };
    match (method.as_str(), parts.as_slice()) {
        ("POST", []) => {
            mock.sessions += 1;
            (
                StatusCode::CREATED,
                Json(json!({
                    "id": format!("s{}", mock.sessions),
                    "project_id": "project-1",
                    "expires_at": "2030-01-01T00:00:00Z"
                })),
            )
                .into_response()
        }
        ("PUT", [_, "manifest"]) => {
            mock.manifest = Some(serde_json::from_slice(&body).unwrap());
            status(&mock)
        }
        ("GET", [_, "missing"]) => status(&mock),
        ("PUT", [_, "chunks", hash]) => {
            if mock.failures > 0 && !mock.chunks.is_empty() {
                mock.failures -= 1;
                let code = StatusCode::from_u16(mock.failure).unwrap();
                return (code, Json(json!({ "error": "no", "code": "no" }))).into_response();
            }
            assert_eq!(hex::encode(Sha256::digest(&body)), *hash);
            mock.chunks.insert((*hash).into(), body.len());
            StatusCode::NO_CONTENT.into_response()
        }
        ("POST", [_, "commit"]) => {
            let manifest = mock.manifest.as_ref().unwrap();
            let sizes: Vec<u64> = manifest
                .entries
                .iter()
                .filter_map(|e| match e.kind {
                    Kind::File { size, .. } => Some(size),
                    _ => None,
                })
                .collect();
            Json(json!({
                "manifest_id": manifest.id().unwrap(),
                "files": sizes.len(),
                "bytes": sizes.iter().sum::<u64>()
            }))
            .into_response()
        }
        ("DELETE", [_]) => StatusCode::NO_CONTENT.into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve(mock: Mock) -> (String, Shared) {
    let shared = Arc::new(Mutex::new(mock));
    let app = Router::new().fallback(handle).with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, shared)
}

/// Two chunks of one file, a second file, and two things to leave out.
fn source() -> TempDir {
    let dir = TempDir::new().unwrap();
    let mut big = vec![1u8; CHUNK_SIZE];
    big.push(2);
    std::fs::write(dir.path().join("big"), big).unwrap();
    std::fs::create_dir(dir.path().join("cache")).unwrap();
    std::fs::write(dir.path().join("cache/skip"), "cache").unwrap();
    std::fs::write(dir.path().join("secret"), "secret").unwrap();
    std::fs::write(dir.path().join("small"), "small").unwrap();
    dir
}

fn command(base: &str, home: &TempDir, root: &TempDir, extra: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hoplet"));
    command
        .env("HOPLET_CONFIG", home.path().join("config.toml"))
        .env("HOPLET_TOKEN", "hoplet_device_token")
        .env("NO_COLOR", "1")
        .env_remove("HOPLET_CONTEXT")
        .env_remove("HOPLET_URL")
        .env_remove("HOPLET_INSECURE")
        .current_dir(home.path())
        .args(["--server", base])
        .args(["migrate", "stage-files", "--run", "run-1"])
        .args(["--project", "project-1", "--tree", "data", "--root"])
        .arg(root.path())
        .args(extra);
    command
}

const EXCLUDES: &[&str] = &["--exclude", "cache/", "--exclude", "secret"];

/// Runs the command with a terminal for stdin and stderr, types `answer`, and
/// returns success and everything written to either stream.
async fn at_terminal(mut command: Command, answer: &'static str) -> (bool, String) {
    tokio::task::spawn_blocking(move || {
        // SAFETY: standard POSIX PTY allocation; each descriptor is owned once.
        let (mut master, slave) = unsafe {
            let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC);
            assert!(master >= 0);
            assert_eq!(libc::grantpt(master), 0);
            assert_eq!(libc::unlockpt(master), 0);
            let mut name = [0 as libc::c_char; 128];
            assert_eq!(libc::ptsname_r(master, name.as_mut_ptr(), name.len()), 0);
            let flags = libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC;
            let slave = libc::open(CStr::from_ptr(name.as_ptr()).as_ptr(), flags);
            assert!(slave >= 0);
            (File::from_raw_fd(master), File::from_raw_fd(slave))
        };
        let mut child = command
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::piped())
            .stderr(Stdio::from(slave))
            .spawn()
            .unwrap();
        // The command keeps the slave open, which would hide end of file.
        drop(command);
        let mut reader = master.try_clone().unwrap();
        let output = Arc::new(Mutex::new(Vec::new()));
        let seen = output.clone();
        let drain = std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n @ 1..) = reader.read(&mut buffer) {
                seen.lock().unwrap().extend_from_slice(&buffer[..n]);
            }
        });
        let text = || String::from_utf8_lossy(&output.lock().unwrap()).into_owned();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !text().contains("[y/N]") && child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "no prompt: {}", text());
            std::thread::sleep(Duration::from_millis(10));
        }
        master.write_all(answer.as_bytes()).ok();
        let done = child.wait_with_output().unwrap();
        drain.join().unwrap();
        let all = text() + &String::from_utf8_lossy(&done.stdout);
        (done.status.success(), all)
    })
    .await
    .unwrap()
}

fn count(mock: &Shared, method: &str, suffix: &str) -> usize {
    mock.lock()
        .unwrap()
        .requests
        .iter()
        .filter(|r| r.starts_with(method) && r.ends_with(suffix))
        .count()
}

fn chunk_uploads(mock: &Shared) -> usize {
    let mock = mock.lock().unwrap();
    let chunk = |r: &&String| r.starts_with("PUT") && r.contains("/chunks/");
    mock.requests.iter().filter(chunk).count()
}

#[tokio::test]
async fn confirms_then_uploads_verifies_and_closes() {
    let (base, mock) = serve(Mock::default()).await;
    let (home, root) = (TempDir::new().unwrap(), source());
    let (ok, out) = at_terminal(command(&base, &home, &root, EXCLUDES), "y\n").await;
    assert!(ok, "{out}");
    let path = root.path().canonicalize().unwrap();
    for wanted in [
        base.as_str(),
        "run-1",
        "project-1",
        path.to_str().unwrap(),
        "  cache",
        "  secret",
        "Nothing was promoted",
    ] {
        assert!(out.contains(wanted), "{wanted} missing from {out}");
    }
    let expected = scan(&path, &["cache".into(), "secret".into()]).unwrap();
    assert_eq!(mock.lock().unwrap().manifest, Some(expected));
    assert_eq!(chunk_uploads(&mock), 3);
    assert_eq!(count(&mock, "POST", "/commit"), 1);
    assert_eq!(count(&mock, "DELETE", "/s1"), 1);
    let requests = mock.lock().unwrap().requests.clone();
    assert!(requests.iter().all(|r| r.contains(BASE)), "{requests:?}");
}

#[tokio::test]
async fn nothing_is_sent_without_a_yes_at_a_terminal() {
    let (base, mock) = serve(Mock::default()).await;
    let (home, root) = (TempDir::new().unwrap(), source());
    let (ok, out) = at_terminal(command(&base, &home, &root, &[]), "n\n").await;
    assert!(!ok && out.contains("nothing was uploaded"), "{out}");

    let mut piped = command(&base, &home, &root, &["--yes"]);
    let done = piped.stdin(Stdio::null()).output().unwrap();
    assert!(!done.status.success());
    assert!(String::from_utf8_lossy(&done.stderr).contains("at a terminal"));

    let typo = ["--exclude", "secrte"];
    let (ok, out) = at_terminal(command(&base, &home, &root, &typo), "y\n").await;
    assert!(!ok && out.contains("does not exist"), "{out}");
    assert!(mock.lock().unwrap().requests.is_empty());
}

#[tokio::test]
async fn refuses_plain_http_off_this_machine_even_when_insecure() {
    let (home, root) = (TempDir::new().unwrap(), source());
    let extra = ["--insecure"];
    let mut command = command("http://hoplet.invalid", &home, &root, &extra);
    let (ok, out) = at_terminal(
        {
            command.env("NO_PROXY", "*");
            command
        },
        "y\n",
    )
    .await;
    assert!(!ok && out.contains("needs an https:// server"), "{out}");
}

#[tokio::test]
async fn an_expired_session_is_replaced_and_only_missing_chunks_are_sent() {
    let (base, mock) = serve(Mock {
        failures: 1,
        failure: 404,
        ..Mock::default()
    })
    .await;
    let (home, root) = (TempDir::new().unwrap(), source());
    let (ok, out) = at_terminal(command(&base, &home, &root, EXCLUDES), "y\n").await;
    assert!(ok, "{out}");
    // Three chunks, one of them sent twice.
    assert_eq!(chunk_uploads(&mock), 4);
    assert_eq!(count(&mock, "DELETE", "/s1"), 1);
    assert_eq!(count(&mock, "DELETE", "/s2"), 1);
}

#[tokio::test]
async fn a_failed_run_closes_and_the_next_one_resumes() {
    let (base, mock) = serve(Mock {
        failures: 1,
        failure: 500,
        ..Mock::default()
    })
    .await;
    let (home, root) = (TempDir::new().unwrap(), source());
    let (ok, out) = at_terminal(command(&base, &home, &root, EXCLUDES), "y\n").await;
    assert!(!ok, "{out}");
    assert_eq!(count(&mock, "DELETE", "/s1"), 1);
    assert_eq!(count(&mock, "POST", "/commit"), 0);

    let (ok, out) = at_terminal(command(&base, &home, &root, EXCLUDES), "y\n").await;
    assert!(ok, "{out}");
    assert_eq!(chunk_uploads(&mock), 4);
    assert_eq!(mock.lock().unwrap().chunks.len(), 3);
}

#[tokio::test]
async fn a_different_manifest_identity_stops_before_any_chunk() {
    let (base, mock) = serve(Mock {
        wrong_identity: true,
        ..Mock::default()
    })
    .await;
    let (home, root) = (TempDir::new().unwrap(), source());
    let (ok, out) = at_terminal(command(&base, &home, &root, &[]), "y\n").await;
    assert!(!ok && out.contains("different manifest"), "{out}");
    assert_eq!(chunk_uploads(&mock), 0);
    assert_eq!(count(&mock, "DELETE", "/s1"), 1);
}
