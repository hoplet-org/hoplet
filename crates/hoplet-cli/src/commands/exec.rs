//! `hoplet exec [app]` — interactive raw-TTY WebSocket shell into a running container.

use std::io::IsTerminal;

use clap::Args;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, client::IntoClientRequest, http::HeaderValue},
};

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::ops;

#[derive(Args)]
pub struct ExecArgs {
    /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
    pub app: Option<String>,
    /// Override initial terminal columns.
    #[arg(long)]
    pub cols: Option<u16>,
    /// Override initial terminal rows.
    #[arg(long)]
    pub rows: Option<u16>,
}

enum InputEvent {
    Data(Vec<u8>),
    Eof,
    Err(std::io::Error),
}

pub async fn run(api: &Client, args: ExecArgs) -> CliResult<()> {
    let app = ops::apps::resolve_app_or_linked(api, args.app.as_deref()).await?;
    let (detected_rows, detected_cols) = terminal_size();
    let cols = args.cols.unwrap_or(detected_cols);
    let rows = args.rows.unwrap_or(detected_rows);

    let ws_url = api.terminal_ws_url(&app.id, cols, rows)?;
    let mut req = ws_url
        .into_client_request()
        .map_err(|e| CliError::message(format!("invalid terminal URL: {e}")))?;
    let auth_val = HeaderValue::from_str(&format!("Bearer {}", api.token()))
        .map_err(|e| CliError::message(format!("invalid token header: {e}")))?;
    req.headers_mut().insert("Authorization", auth_val);

    let (ws, _) = tokio_tungstenite::connect_async(req)
        .await
        .map_err(|e| match e {
            tokio_tungstenite::tungstenite::Error::Http(res) => {
                let code = res.status().as_u16();
                match code {
                    401 | 403 => CliError::auth(format!(
                        "terminal rejected ({code}). Check your token or role (Developer+ required)"
                    )),
                    404 => CliError::not_found("app not found"),
                    409 => CliError::conflict(format!(
                        "{} is not running, so there is nothing to open a shell in",
                        app.name
                    )),
                    _ => CliError::message(format!("terminal upgrade failed with HTTP {code}")),
                }
            }
            other => CliError::network(format!("could not open terminal stream: {other}")),
        })?;

    // Put local terminal into raw mode while attached; Drop guard guarantees restore.
    let _raw_guard = if std::io::stdin().is_terminal() {
        RawModeGuard::enter()?
    } else {
        None
    };

    // Use a cancellable stdin reader rather than `tokio::io::stdin()`, whose
    // uncancellable `spawn_blocking` read can stall Tokio runtime shutdown until
    // the user presses Enter after the remote shell exits.
    let (_stdin_guard, stdin_rx) = spawn_stdin_reader()?;
    let stdout = tokio::io::stdout();

    relay_ws_session(ws, stdin_rx, stdout, terminal_size).await
}

async fn relay_ws_session<S, W, F>(
    ws: WebSocketStream<S>,
    mut stdin_rx: mpsc::Receiver<InputEvent>,
    mut stdout: W,
    get_size: F,
) -> CliResult<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    W: AsyncWrite + Unpin,
    F: Fn() -> (u16, u16),
{
    let (mut ws_tx, mut ws_rx) = ws.split();

    #[cfg(unix)]
    let mut sigwinch =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::window_change()).ok();

    let mut stdin_closed = false;

    loop {
        #[cfg(unix)]
        let resize_fut = async {
            match sigwinch.as_mut() {
                Some(sig) => sig.recv().await,
                None => std::future::pending().await,
            }
        };
        #[cfg(not(unix))]
        let resize_fut = std::future::pending::<Option<()>>();

        tokio::select! {
            msg = ws_rx.next() => {
                match msg {
                    Some(Ok(Message::Binary(data))) => {
                        stdout.write_all(&data).await?;
                        stdout.flush().await?;
                    }
                    Some(Ok(Message::Text(text))) => {
                        stdout.write_all(text.as_bytes()).await?;
                        stdout.flush().await?;
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = ws_tx.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(e)) => {
                        return Err(CliError::network(format!("terminal connection closed: {e}")));
                    }
                }
            }
            ev = stdin_rx.recv(), if !stdin_closed => {
                match ev {
                    Some(InputEvent::Data(data)) => {
                        if ws_tx.send(Message::Binary(data.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(InputEvent::Eof) | None => {
                        stdin_closed = true;
                        let _ = ws_tx.send(Message::Close(None)).await;
                    }
                    Some(InputEvent::Err(e)) => return Err(e.into()),
                }
            }
            Some(_) = resize_fut => {
                let (new_rows, new_cols) = get_size();
                let ctrl = json!({
                    "type": "resize",
                    "cols": new_cols,
                    "rows": new_rows,
                })
                .to_string();
                let _ = ws_tx.send(Message::Text(ctrl.into())).await;
            }
        }
    }

    Ok(())
}

fn terminal_size() -> (u16, u16) {
    console::Term::stdout().size_checked().unwrap_or((24, 80))
}

struct StdinReaderGuard {
    #[cfg(unix)]
    cancel_wr: std::os::unix::io::RawFd,
    #[cfg(unix)]
    handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl Drop for StdinReaderGuard {
    fn drop(&mut self) {
        // Wake the poll() loop immediately and wait for the reader thread to exit
        // without leaving any pending read on stdin or on Tokio's blocking pool.
        let byte: u8 = 1;
        // SAFETY: `cancel_wr` is a valid pipe write-end fd owned exclusively by this guard.
        unsafe {
            let _ = libc::write(self.cancel_wr, (&raw const byte).cast(), 1);
            libc::close(self.cancel_wr);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_stdin_reader() -> CliResult<(StdinReaderGuard, mpsc::Receiver<InputEvent>)> {
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        spawn_fd_reader(std::io::stdin().as_raw_fd())
    }
    #[cfg(not(unix))]
    {
        use std::io::Read;
        let (tx, rx) = mpsc::channel(32);
        // Dedicated OS thread (not Tokio's blocking pool) so runtime shutdown never blocks on Enter.
        let _ = std::thread::Builder::new()
            .name("hoplet-exec-stdin".into())
            .spawn(move || {
                let mut stdin = std::io::stdin();
                let mut buf = [0u8; 4096];
                loop {
                    match stdin.read(&mut buf) {
                        Ok(0) => {
                            let _ = tx.blocking_send(InputEvent::Eof);
                            break;
                        }
                        Ok(n) => {
                            if tx
                                .blocking_send(InputEvent::Data(buf[..n].to_vec()))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            let _ = tx.blocking_send(InputEvent::Err(e));
                            break;
                        }
                    }
                }
            });
        Ok((StdinReaderGuard {}, rx))
    }
}

#[cfg(unix)]
fn spawn_fd_reader(
    fd: std::os::unix::io::RawFd,
) -> CliResult<(StdinReaderGuard, mpsc::Receiver<InputEvent>)> {
    let mut pipe_fds = [-1i32; 2];
    // SAFETY: `pipe_fds` is a valid 2-element array for `libc::pipe`.
    if unsafe { libc::pipe(pipe_fds.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let cancel_rd = pipe_fds[0];
    let cancel_wr = pipe_fds[1];

    let (tx, rx) = mpsc::channel(32);
    let handle = std::thread::Builder::new()
        .name("hoplet-exec-stdin".into())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                let mut pfds = [
                    libc::pollfd {
                        fd,
                        events: libc::POLLIN,
                        revents: 0,
                    },
                    libc::pollfd {
                        fd: cancel_rd,
                        events: libc::POLLIN,
                        revents: 0,
                    },
                ];
                // SAFETY: `pfds` points to 2 valid `pollfd` structs.
                let rc = unsafe { libc::poll(pfds.as_mut_ptr(), 2, -1) };
                if rc < 0 {
                    let err = std::io::Error::last_os_error();
                    if err.kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    let _ = tx.blocking_send(InputEvent::Err(err));
                    break;
                }
                if pfds[1].revents != 0 {
                    break;
                }
                if pfds[0].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)
                    != 0
                {
                    // SAFETY: `buf` is a valid mutable byte slice of length `buf.len()`.
                    let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
                    if n < 0 {
                        let err = std::io::Error::last_os_error();
                        if err.kind() == std::io::ErrorKind::Interrupted {
                            continue;
                        }
                        let _ = tx.blocking_send(InputEvent::Err(err));
                        break;
                    }
                    if n == 0 {
                        let _ = tx.blocking_send(InputEvent::Eof);
                        break;
                    }
                    let chunk = buf[..n as usize].to_vec();
                    if tx.blocking_send(InputEvent::Data(chunk)).is_err() {
                        break;
                    }
                }
            }
            // SAFETY: `cancel_rd` is owned exclusively by this reader thread.
            unsafe {
                libc::close(cancel_rd);
            }
        })
        .map_err(|e| {
            // SAFETY: Clean up both fds on thread spawn failure.
            unsafe {
                libc::close(cancel_rd);
                libc::close(cancel_wr);
            }
            CliError::from(e)
        })?;

    Ok((
        StdinReaderGuard {
            cancel_wr,
            handle: Some(handle),
        },
        rx,
    ))
}

struct RawModeGuard {
    #[cfg(unix)]
    fd: std::os::unix::io::RawFd,
    #[cfg(unix)]
    original: libc::termios,
}

impl RawModeGuard {
    fn enter() -> CliResult<Option<Self>> {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            Self::enter_fd(std::io::stdin().as_raw_fd())
        }
        #[cfg(not(unix))]
        {
            Ok(None)
        }
    }

    #[cfg(unix)]
    fn enter_fd(fd: std::os::unix::io::RawFd) -> CliResult<Option<Self>> {
        // SAFETY: `tcgetattr` initializes `orig` when returning 0 on a valid tty fd.
        let mut orig = std::mem::MaybeUninit::<libc::termios>::uninit();
        if unsafe { libc::tcgetattr(fd, orig.as_mut_ptr()) } != 0 {
            return Ok(None);
        }
        let original = unsafe { orig.assume_init() };
        let mut raw = original;
        unsafe { libc::cfmakeraw(&mut raw) };
        if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &raw) } != 0 {
            return Ok(None);
        }
        Ok(Some(Self { fd, original }))
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            // SAFETY: Restores the exact termios saved in `enter_fd()`.
            unsafe {
                libc::tcsetattr(self.fd, libc::TCSANOW, &self.original);
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::ffi::CStr;
    use std::fs::File;
    use std::io::Read;
    use std::os::unix::io::{FromRawFd, RawFd};
    use std::time::{Duration, Instant};

    use axum::{
        Router,
        extract::ws::{Message as AxumMessage, WebSocketUpgrade},
        routing::get,
    };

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

    #[test]
    fn pty_session_exits_promptly_on_remote_close_without_extra_enter_and_restores_termios() {
        let (master_fd, slave_fd) = open_pty_pair();
        let initial_termios = get_termios(slave_fd);

        let started = Instant::now();

        // Build and explicitly drop a Tokio runtime to replicate `#[tokio::main]`
        // shutdown behavior (where `tokio::io::stdin()` previously stalled until Enter).
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async {
            let app = Router::new().route(
                "/ws",
                get(|ws: WebSocketUpgrade| async move {
                    ws.on_upgrade(|mut socket| async move {
                        let _ = socket
                            .send(AxumMessage::Binary(
                                b"M11_REMOTE_CLOSED\r\n".to_vec().into(),
                            ))
                            .await;
                        let _ = socket.send(AxumMessage::Close(None)).await;
                    })
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let _ = axum::serve(listener, app).await;
            });

            let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws"))
                .await
                .unwrap();

            let raw_guard = RawModeGuard::enter_fd(slave_fd).unwrap();
            assert!(raw_guard.is_some(), "should enter raw mode on PTY");
            let raw_termios = get_termios(slave_fd);
            assert_eq!(
                raw_termios.c_lflag & libc::ICANON,
                0,
                "raw mode should clear ICANON"
            );

            let (stdin_guard, stdin_rx) = spawn_fd_reader(slave_fd).unwrap();
            // Dup slave_fd for async stdout writing so closing the File does not close slave_fd.
            let out_fd = unsafe { libc::dup(slave_fd) };
            assert!(out_fd >= 0);
            let out_file = unsafe { tokio::fs::File::from_std(File::from_raw_fd(out_fd)) };

            relay_ws_session(ws, stdin_rx, out_file, || (24, 80))
                .await
                .unwrap();

            drop(stdin_guard);
            drop(raw_guard);
            server.abort();
        });

        // Explicitly shut down the runtime with a tight deadline; if stdin were still
        // stuck in a blocking Tokio task, this would hang.
        drop(rt);

        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(2),
            "PTY session + runtime shutdown took {elapsed:?}; expected immediate exit without Enter"
        );

        // Verify terminal attributes were restored to their exact pre-session values.
        let restored = get_termios(slave_fd);
        assert_eq!(restored.c_lflag, initial_termios.c_lflag);
        assert_eq!(restored.c_iflag, initial_termios.c_iflag);
        assert_eq!(restored.c_oflag, initial_termios.c_oflag);

        // Verify the remote marker arrived on the PTY master side.
        let mut master_file = unsafe { File::from_raw_fd(master_fd) };
        let mut buf = [0u8; 128];
        let n = master_file.read(&mut buf).unwrap();
        let text = String::from_utf8_lossy(&buf[..n]);
        assert!(
            text.contains("M11_REMOTE_CLOSED"),
            "expected remote marker on PTY master, got {text:?}"
        );

        unsafe {
            libc::close(slave_fd);
        }
    }
}
