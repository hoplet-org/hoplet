#![cfg(unix)]

use std::ffi::CStr;
use std::fs::File;
use std::io::Read;
use std::os::unix::io::{FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use axum::{
    Json, Router,
    extract::ws::{Message as AxumMessage, WebSocketUpgrade},
    routing::get,
};
use hoplet_api::{App, AppStatus, BuildType, ServiceKind, SourceKind};
use tempfile::TempDir;

fn open_pty_pair() -> (RawFd, RawFd) {
    // SAFETY: Standard POSIX PTY allocation sequence.
    unsafe {
        let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(master >= 0, "posix_openpt failed");
        assert_eq!(libc::grantpt(master), 0, "grantpt failed");
        assert_eq!(libc::unlockpt(master), 0, "unlockpt failed");
        let name_ptr = libc::ptsname(master);
        assert!(!name_ptr.is_null(), "ptsname returned null");
        let slave_path = CStr::from_ptr(name_ptr);
        let slave = libc::open(slave_path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
        assert!(slave >= 0, "open slave pty failed");
        (master, slave)
    }
}

fn get_termios(fd: RawFd) -> libc::termios {
    let mut t = std::mem::MaybeUninit::<libc::termios>::uninit();
    // SAFETY: `fd` is a valid open PTY slave descriptor.
    assert_eq!(unsafe { libc::tcgetattr(fd, t.as_mut_ptr()) }, 0);
    unsafe { t.assume_init() }
}

/// Regression test for M11 P1-3: `hoplet exec` attached to a real controlling PTY
/// must exit promptly when the remote WebSocket shell closes without requiring
/// an extra Enter keystroke, and must restore the PTY's termios flags.
#[tokio::test]
async fn hoplet_exec_exits_promptly_on_remote_close_without_extra_enter() {
    let app = Router::new()
        .route(
            "/api/v1/apps/resolve",
            get(|| async {
                Json(App {
                    id: "app-pty-1".into(),
                    project_id: "p1".into(),
                    project_name: "Alpha".into(),
                    name: "shell-check".into(),
                    slug: "shell-check".into(),
                    source_kind: SourceKind::Image,
                    build_type: BuildType::Auto,
                    image: Some("nginx:alpine".into()),
                    git_url: None,
                    git_branch: None,
                    dockerfile_path: "Dockerfile".into(),
                    compose_path: "docker-compose.yml".into(),
                    compose_service: None,
                    port: 80,
                    memory_mb: Some(256),
                    cpu_millis: Some(500),
                    health_path: None,
                    status: AppStatus::Running,
                    current_deployment_id: Some("d1".into()),
                    host_port: Some(41001),
                    domains: vec![],
                    primary_url: None,
                    volumes: vec![],
                    last_crash: None,
                    auto_deploy: false,
                    created_at: "2026-12-13T00:00:00Z".into(),
                    updated_at: "2026-12-13T00:00:00Z".into(),
                    framework: None,
                    service_kind: ServiceKind::default(),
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
                })
            }),
        )
        .route(
            "/api/v1/apps/app-pty-1/terminal",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket| async move {
                    let _ = socket
                        .send(AxumMessage::Binary(
                            b"M11_REMOTE_CLOSED\r\n".to_vec().into(),
                        ))
                        .await;
                    // Give the client a brief moment to enter raw mode and start stdin read,
                    // then close the remote shell cleanly with no stdin input ever sent.
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    let _ = socket.send(AxumMessage::Close(None)).await;
                })
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let dir = TempDir::new().unwrap();
    let cfg = dir.path().join("config.toml");
    let (master_fd, slave_fd) = open_pty_pair();
    let initial_termios = get_termios(slave_fd);

    // SAFETY: dup slave_fd for child stdio; child gets its own session & controlling PTY.
    let child_stdin = unsafe { File::from_raw_fd(libc::dup(slave_fd)) };
    let child_stdout = unsafe { File::from_raw_fd(libc::dup(slave_fd)) };
    let child_stderr = unsafe { File::from_raw_fd(libc::dup(slave_fd)) };

    let started = Instant::now();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hoplet"));
    cmd.args(["--server", &format!("http://{addr}"), "exec", "shell-check"])
        .env("HOPLET_CONFIG", &cfg)
        .env("HOPLET_TOKEN", "test-token")
        .env_remove("HOPLET_CONTEXT")
        .env_remove("HOPLET_URL")
        .env_remove("HOPLET_INSECURE")
        .stdin(child_stdin)
        .stdout(child_stdout)
        .stderr(child_stderr);

    // SAFETY: `setsid` and `TIOCSCTTY` are async-signal-safe syscalls used in pre_exec.
    unsafe {
        cmd.pre_exec(move || {
            let _ = libc::setsid();
            let _ = libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }

    let mut child = cmd.spawn().expect("failed to spawn hoplet exec");

    // Wait up to 3 seconds for clean exit WITHOUT writing Enter or any bytes to master_fd.
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break st;
        }
        assert!(
            Instant::now() < deadline,
            "hoplet exec stalled after remote close (would have needed extra Enter)"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    // Read master PTY output first so any failure message includes child output.
    // Set O_NONBLOCK on master_fd before reading so read never hangs if drained.
    unsafe {
        let flags = libc::fcntl(master_fd, libc::F_GETFL);
        libc::fcntl(master_fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    let mut master_file = unsafe { File::from_raw_fd(master_fd) };
    let mut buf = [0u8; 512];
    let n = master_file.read(&mut buf).unwrap_or(0);
    let text = String::from_utf8_lossy(&buf[..n]);

    let elapsed = started.elapsed();
    assert!(
        status.success(),
        "hoplet exec exited with non-zero status: {status:?}, pty output: {text:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "hoplet exec took {elapsed:?} to exit after remote close"
    );

    // Verify PTY termios settings were restored after raw mode.
    let restored = get_termios(slave_fd);
    assert_eq!(restored.c_lflag, initial_termios.c_lflag);
    assert_eq!(restored.c_iflag, initial_termios.c_iflag);
    assert_eq!(restored.c_oflag, initial_termios.c_oflag);

    // Verify marker output arrived on master PTY.
    assert!(
        text.contains("M11_REMOTE_CLOSED"),
        "expected remote marker on PTY master, got {text:?}"
    );

    unsafe {
        libc::close(slave_fd);
    }
    server.abort();
}
