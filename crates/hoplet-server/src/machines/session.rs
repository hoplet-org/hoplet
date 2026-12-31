//! The agent listener: TLS with the machine CA, enrollment, the control stream
//! and job source downloads. It serves nothing else, so enrolling a machine
//! never exposes the dashboard or API.

use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    task::{Context as TaskContext, Poll},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use axum::{
    Json, Router,
    body::Body,
    extract::{
        ConnectInfo, DefaultBodyLimit, Path, State, WebSocketUpgrade,
        connect_info::Connected,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{get, post},
    serve::IncomingStream,
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use hoplet_agent_protocol::*;
use rustls::{RootCertStore, ServerConfig, server::WebPkiClientVerifier};
use sqlx::Row;
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore, watch},
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

use super::{
    Capacity,
    enrollment::{self, Ca, unix_now},
    jobs, runtime_session,
};
use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

pub(super) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const SEND_TIMEOUT: Duration = Duration::from_secs(30);
/// How often an open session rechecks its authorization and looks for work.
pub(super) const TICK: Duration = Duration::from_secs(1);
/// Most cancels and offers sent before reading from the agent again.
const MAX_DISPATCH: usize = 64;
const MAX_HANDSHAKES: usize = 32;
const MAX_CONNECTIONS: usize = 256;
/// A connection with no client certificate is only for joining.
const UNAUTHENTICATED_LIFETIME: Duration = Duration::from_secs(30);

/// Where agents reach this controller, and what signs their certificates.
pub struct Endpoint {
    pub url: String,
    pub ca: Ca,
}

/// Process-local session state. Empty until [`listen`] succeeds.
pub struct Hub {
    endpoint: OnceLock<Arc<Endpoint>>,
    sessions: Mutex<Sessions>,
    started: Instant,
    /// Bumped whenever open connections should recheck their authorization.
    changed: watch::Sender<()>,
    /// Runtime stream links, gateway bindings and the edge identity.
    pub(super) runtime: runtime_session::Links,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            endpoint: OnceLock::new(),
            sessions: Mutex::default(),
            started: Instant::now(),
            changed: watch::Sender::new(()),
            runtime: Default::default(),
        }
    }
}

impl Hub {
    pub fn endpoint(&self) -> ApiResult<Arc<Endpoint>> {
        self.endpoint.get().cloned().ok_or_else(|| {
            ApiError::Unavailable(
                "remote machines are off; start Hoplet with --agent-listen and --agent-url".into(),
            )
        })
    }

    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn liveness(&self, machine_id: &str) -> Liveness {
        self.sessions().liveness(machine_id, self.now_ms())
    }

    /// Whether new work of this kind may be placed on the machine now.
    #[allow(dead_code)]
    pub fn schedulable(&self, machine_id: &str, needs: Capability) -> bool {
        self.sessions()
            .schedulable(machine_id, needs, self.now_ms())
    }

    pub fn set_draining(&self, machine_id: &str, draining: bool) {
        self.sessions().set_draining(machine_id, draining);
        self.changed();
    }

    pub fn revoke(&self, machine_id: &str) {
        self.sessions().revoke(machine_id);
        self.runtime.forget(machine_id);
        self.changed();
    }

    pub fn changed(&self) {
        self.changed.send_replace(());
    }

    pub(super) fn subscribe(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }
}

/// Start the agent listener and return its bound address. `url` is the
/// `https://host:port` agents are told to use; its host goes in the certificate.
pub async fn listen(
    state: AppState,
    addr: SocketAddr,
    url: &str,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let parsed = url::Url::parse(url).context("the agent URL")?;
    let host = parsed.host_str().context("the agent URL has no host")?;
    if parsed.scheme() != "https" || parsed.path() != "/" {
        bail!("the agent URL must look like https://host:port");
    }
    let ca = Ca::open(&state.config.data_dir)?;
    let tls = tls_config(&ca, host.trim_matches(['[', ']']))?;
    state
        .caches
        .machines
        .runtime
        .configure_edge(&state.config.data_dir, true)?;
    runtime_session::load_gateways(&state).await?;
    let tcp = TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding the agent listener to {addr}"))?;
    let local = tcp.local_addr()?;
    let endpoint = Endpoint {
        url: url.trim_end_matches('/').to_string(),
        ca,
    };
    if state
        .caches
        .machines
        .endpoint
        .set(Arc::new(endpoint))
        .is_err()
    {
        bail!("the agent listener is already running");
    }
    let listener = TlsListener {
        tcp,
        acceptor: TlsAcceptor::from(Arc::new(tls)),
        handshakes: FuturesUnordered::new(),
        connections: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
    };
    let app = Router::new()
        .route(JOIN_PATH, post(join))
        .route(RENEW_PATH, post(renew))
        .route(STREAM_PATH, get(stream))
        .route(RUNTIME_STREAM_PATH, get(runtime_session::stream))
        .route("/agent/v1/jobs/{job_id}/source", get(source))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(state);
    let task = tokio::spawn(async move {
        if let Err(e) =
            axum::serve(listener, app.into_make_service_with_connect_info::<Peer>()).await
        {
            tracing::error!("agent listener stopped: {e}");
        }
    });
    Ok((local, task))
}

fn tls_config(ca: &Ca, host: &str) -> Result<ServerConfig> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut roots = RootCertStore::empty();
    roots.add(ca.der.clone())?;
    // A certificate that is offered must chain to the CA; joining offers none.
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .allow_unauthenticated()
        .build()?;
    let (chain, key) = ca.server_identity(host)?;
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_client_cert_verifier(verifier)
        .with_single_cert(chain, key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

#[derive(Debug, Clone)]
pub(super) struct Peer {
    addr: SocketAddr,
    /// Of the verified client certificate.
    fingerprint: Option<String>,
}

struct Connection {
    stream: TlsStream<TcpStream>,
    deadline: Option<Pin<Box<tokio::time::Sleep>>>,
    _permit: OwnedSemaphorePermit,
}

/// `None` when the handshake failed or took too long.
type Handshake = Pin<Box<dyn Future<Output = Option<(Connection, Peer)>> + Send>>;

struct TlsListener {
    tcp: TcpListener,
    acceptor: TlsAcceptor,
    handshakes: FuturesUnordered<Handshake>,
    connections: Arc<Semaphore>,
}

impl axum::serve::Listener for TlsListener {
    type Io = Connection;
    type Addr = Peer;

    /// Handshakes run side by side, so a slow peer delays no one else.
    async fn accept(&mut self) -> (Connection, Peer) {
        loop {
            tokio::select! {
                Some(done) = self.handshakes.next() => {
                    if let Some(accepted) = done {
                        return accepted;
                    }
                }
                tcp = self.tcp.accept(), if self.handshakes.len() < MAX_HANDSHAKES => {
                    let Ok((tcp, addr)) = tcp else {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    };
                    let Ok(permit) = self.connections.clone().try_acquire_owned() else {
                        continue;
                    };
                    let acceptor = self.acceptor.clone();
                    self.handshakes.push(Box::pin(async move {
                        let stream = tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp))
                            .await
                            .ok()?
                            .ok()?;
                        let fingerprint = stream
                            .get_ref()
                            .1
                            .peer_certificates()
                            .and_then(|c| c.first())
                            .map(|c| enrollment::fingerprint(c));
                        let deadline = fingerprint
                            .is_none()
                            .then(|| Box::pin(tokio::time::sleep(UNAUTHENTICATED_LIFETIME)));
                        let connection = Connection { stream, deadline, _permit: permit };
                        Some((connection, Peer { addr, fingerprint }))
                    }));
                }
            }
        }
    }

    fn local_addr(&self) -> io::Result<Peer> {
        Ok(Peer {
            addr: self.tcp.local_addr()?,
            fingerprint: None,
        })
    }
}

impl Connected<IncomingStream<'_, TlsListener>> for Peer {
    fn connect_info(stream: IncomingStream<'_, TlsListener>) -> Self {
        stream.remote_addr().clone()
    }
}

impl AsyncRead for Connection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if let Some(deadline) = &mut self.deadline
            && deadline.as_mut().poll(cx).is_ready()
        {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        }
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// User, device, OAuth and API credentials have no meaning here.
fn refuse_user_credentials(headers: &HeaderMap) -> ApiResult<()> {
    if headers.contains_key(header::AUTHORIZATION) || headers.contains_key(header::COOKIE) {
        return Err(ApiError::Unauthorized);
    }
    Ok(())
}

/// A machine whose presented certificate is current and not revoked.
pub(super) struct Identity {
    pub(super) org_id: String,
    pub(super) id: String,
    pub(super) fingerprint: String,
}

pub(super) async fn authorize(
    state: &AppState,
    peer: &Peer,
    headers: &HeaderMap,
) -> ApiResult<Identity> {
    refuse_user_credentials(headers)?;
    let fingerprint = peer.fingerprint.clone().ok_or(ApiError::Unauthorized)?;
    let row = sqlx::query(
        "SELECT m.org_id, m.server_id FROM machine_certificates c
         JOIN machine_state m ON m.org_id = c.org_id AND m.server_id = c.server_id
         WHERE c.fingerprint = ? AND c.expires_at > ? AND m.lifecycle IN ('ready', 'draining')",
    )
    .bind(&fingerprint)
    .bind(unix_now())
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::Unauthorized)?;
    Ok(Identity {
        org_id: row.get("org_id"),
        id: row.get("server_id"),
        fingerprint,
    })
}

async fn join(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    headers: HeaderMap,
    Json(req): Json<JoinRequest>,
) -> ApiResult<Json<IssuedIdentity>> {
    refuse_user_credentials(&headers)?;
    let endpoint = state.caches.machines.endpoint()?;
    let ip = peer.addr.ip().to_string();
    enrollment::redeem(&state, &endpoint.ca, &req.secret, &req.csr_pem, Some(&ip))
        .await
        .map(Json)
}

async fn renew(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    headers: HeaderMap,
    Json(req): Json<RenewRequest>,
) -> ApiResult<Json<IssuedIdentity>> {
    let identity = authorize(&state, &peer, &headers).await?;
    let endpoint = state.caches.machines.endpoint()?;
    enrollment::renew(&state, &endpoint.ca, &identity.fingerprint, &req.csr_pem)
        .await
        .map(Json)
}

async fn source(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    headers: HeaderMap,
    Path(job_id): Path<String>,
) -> ApiResult<Response> {
    let identity = authorize(&state, &peer, &headers).await?;
    if !is_safe_id(&job_id) {
        return Err(ApiError::NotFound("job"));
    }
    // Refusal and absence look the same to the agent.
    let path = jobs::source_path(&state.db, &identity.id, &job_id)
        .await
        .map_err(|e| {
            tracing::warn!("refused a job source: {e:#}");
            ApiError::NotFound("job")
        })?;
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| ApiError::NotFound("job"))?;
    let length = file.metadata().await.map_err(anyhow::Error::from)?.len();
    Ok((
        [
            (header::CONTENT_TYPE, "application/zstd".to_string()),
            (header::CONTENT_LENGTH, length.to_string()),
        ],
        Body::from_stream(tokio_util::io::ReaderStream::new(file)),
    )
        .into_response())
}

async fn stream(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    let identity = authorize(&state, &peer, &headers).await?;
    Ok(upgrade
        .max_message_size(MAX_FRAME_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .on_failed_upgrade(|e| tracing::debug!("agent upgrade failed: {e}"))
        .on_upgrade(move |socket| async move {
            let id = identity.id.clone();
            if let Err(e) = session(state, identity, socket).await {
                tracing::warn!(machine = %id, "agent session ended: {e:#}");
            }
        })
        .into_response())
}

async fn send(socket: &mut WebSocket, epoch: u64, frame: &ControllerFrame) -> Result<()> {
    let text = encode(epoch, frame)?;
    tokio::time::timeout(SEND_TIMEOUT, socket.send(Message::Text(text.into())))
        .await
        .context("the agent is not reading")??;
    Ok(())
}

async fn refuse(socket: &mut WebSocket, epoch: u64, code: ErrorCode) -> Result<()> {
    let message = format!("{code:?}");
    let error = ControllerFrame::Error(ProtocolError { code, message });
    send(socket, epoch, &error).await
}

/// The next frame that decodes, or `None` when the peer closed. Unknown frame
/// types from a newer minor are skipped.
async fn receive(socket: &mut WebSocket) -> Result<Option<Envelope<AgentFrame>>> {
    while let Some(message) = socket.recv().await {
        let Message::Text(text) = message? else {
            continue;
        };
        match decode::<AgentFrame>(&text) {
            Ok(envelope) => return Ok(Some(envelope)),
            Err(e) => tracing::warn!("ignoring an agent frame: {e}"),
        }
    }
    Ok(None)
}

async fn session(state: AppState, identity: Identity, mut socket: WebSocket) -> Result<()> {
    let hello = tokio::time::timeout(HANDSHAKE_TIMEOUT, receive(&mut socket))
        .await
        .context("no hello")??
        .context("closed before hello")?;
    let AgentFrame::Hello(hello) = hello.frame else {
        return refuse(&mut socket, 0, ErrorCode::BadFrame).await;
    };
    if hello.machine_id != identity.id {
        return refuse(&mut socket, 0, ErrorCode::IdentityMismatch).await;
    }
    if ProtocolRange::CURRENT.negotiate(hello.protocol).is_none() {
        return refuse(&mut socket, 0, ErrorCode::UnsupportedVersion).await;
    }

    // Assign the epoch in the same statement that rechecks revocation.
    let row = sqlx::query(
        "UPDATE machine_state SET session_epoch = session_epoch + 1
         WHERE org_id = ? AND server_id = ? AND lifecycle IN ('ready', 'draining')
           AND EXISTS (SELECT 1 FROM machine_certificates
                       WHERE fingerprint = ? AND expires_at > ?)
         RETURNING session_epoch, lifecycle, can_build",
    )
    .bind(&identity.org_id)
    .bind(&identity.id)
    .bind(&identity.fingerprint)
    .bind(unix_now())
    .fetch_optional(&state.db)
    .await?;
    let Some(row) = row else {
        return refuse(&mut socket, 0, ErrorCode::Revoked).await;
    };
    let epoch = row.get::<i64, _>("session_epoch") as u64;
    let grants = row.get::<bool, _>("can_build").then_some(Capability::Build);
    let hub = &state.caches.machines;
    let mut changed = hub.changed.subscribe();
    let opened = {
        let mut sessions = hub.sessions();
        let opened = sessions.open(&identity.id, &hello, epoch, grants, hub.now_ms());
        if opened.is_ok() {
            sessions.set_draining(
                &identity.id,
                row.get::<String, _>("lifecycle") == "draining",
            );
        }
        opened
    };
    let protocol = match opened {
        Ok(protocol) => protocol,
        Err(code) => return refuse(&mut socket, 0, code).await,
    };
    hub.changed();

    // Using a renewed certificate retires its predecessors.
    sqlx::query(
        "DELETE FROM machine_certificates WHERE org_id = ? AND server_id = ?
           AND serial < (SELECT serial FROM machine_certificates WHERE fingerprint = ?)",
    )
    .bind(&identity.org_id)
    .bind(&identity.id)
    .bind(&identity.fingerprint)
    .execute(&state.db)
    .await?;
    sqlx::query(
        "UPDATE machine_state SET protocol = ?, last_seen = ? WHERE org_id = ? AND server_id = ?",
    )
    .bind(i64::from(protocol))
    .bind(unix_now())
    .bind(&identity.org_id)
    .bind(&identity.id)
    .execute(&state.db)
    .await?;

    let result = serve(
        &state,
        &identity,
        epoch,
        protocol,
        &hello.agent_version,
        &mut socket,
        &mut changed,
    )
    .await;
    state.caches.machines.sessions().close(&identity.id, epoch);
    result
}

/// The session is still the machine's newest and its certificate still valid.
async fn still_current(state: &AppState, identity: &Identity, epoch: u64) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT 1 FROM machine_certificates c
         JOIN machine_state m ON m.org_id = c.org_id AND m.server_id = c.server_id
         WHERE c.fingerprint = ? AND c.expires_at > ? AND m.session_epoch = ?
           AND m.lifecycle IN ('ready', 'draining')",
    )
    .bind(&identity.fingerprint)
    .bind(unix_now())
    .bind(epoch as i64)
    .fetch_optional(&state.db)
    .await?
    .is_some())
}

async fn serve(
    state: &AppState,
    identity: &Identity,
    epoch: u64,
    protocol: u16,
    agent_version: &str,
    socket: &mut WebSocket,
    changed: &mut watch::Receiver<()>,
) -> Result<()> {
    let welcome = ControllerFrame::Welcome(Welcome {
        protocol,
        heartbeat_interval_ms: HEARTBEAT_INTERVAL_MS,
        log_cursors: jobs::log_cursors(&state.db, &identity.id).await?,
    });
    send(socket, epoch, &welcome).await?;
    let hub = &state.caches.machines;
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut heard = Instant::now();
    loop {
        let mut look_for_work = false;
        tokio::select! {
            frame = receive(socket) => {
                let Some(envelope) = frame? else { return Ok(()) };
                if envelope.epoch != epoch {
                    continue;
                }
                if !still_current(state, identity, epoch).await? {
                    return refuse(socket, epoch, ErrorCode::StaleSession).await;
                }
                heard = Instant::now();
                let touched = hub.sessions().touch(&identity.id, epoch, hub.now_ms());
                if let Err(code) = touched {
                    return refuse(socket, epoch, code).await;
                }
                match &envelope.frame {
                    AgentFrame::Hello(_) => return refuse(socket, epoch, ErrorCode::BadFrame).await,
                    AgentFrame::Inventory(inventory) => {
                        record_inventory(state, identity, epoch, agent_version, inventory.clone()).await?;
                        look_for_work = true;
                    }
                    AgentFrame::Heartbeat(beat) => {
                        record_heartbeat(state, identity, epoch, beat).await?;
                    }
                    _ => {}
                }
                if let Some(reply) =
                    jobs::handle_frame(&state.db, &identity.id, epoch, envelope.frame).await?
                {
                    send(socket, epoch, &reply).await?;
                    if matches!(reply, ControllerFrame::Error(_)) {
                        return Ok(());
                    }
                }
            }
            _ = tick.tick() => {
                if heard.elapsed() >= Duration::from_millis(OFFLINE_AFTER_MS) {
                    bail!("the agent went silent");
                }
                look_for_work = true;
            }
            _ = changed.changed() => {
                if !still_current(state, identity, epoch).await? {
                    return refuse(socket, epoch, ErrorCode::Revoked).await;
                }
            }
        }
        if !look_for_work {
            continue;
        }
        // Revocation is rechecked on every dispatch.
        if !still_current(state, identity, epoch).await? {
            return refuse(socket, epoch, ErrorCode::Revoked).await;
        }
        // Draining machines are asked too: they still receive cancellations,
        // and `next_offer` assigns them nothing new.
        if hub.liveness(&identity.id) == Liveness::Ready {
            for _ in 0..MAX_DISPATCH {
                let Some(frame) = jobs::next_offer(&state.db, &identity.id, epoch).await? else {
                    break;
                };
                send(socket, epoch, &frame).await?;
            }
        }
    }
}

async fn record_inventory(
    state: &AppState,
    identity: &Identity,
    epoch: u64,
    agent_version: &str,
    inventory: Inventory,
) -> Result<()> {
    let hub = &state.caches.machines;
    // Persist what survives the intersection with the controller's grants.
    let inventory = {
        let mut sessions = hub.sessions();
        if sessions
            .inventory(&identity.id, epoch, inventory, hub.now_ms())
            .is_err()
        {
            return Ok(());
        }
        sessions.inventory_of(&identity.id).cloned()
    };
    let Some(inventory) = inventory else {
        return Ok(());
    };
    let short = |s: &str| s.chars().take(128).collect::<String>();
    let platform = format!("{}/{}", short(&inventory.os), short(&inventory.arch));
    let capacity = serde_json::to_string(&Capacity {
        agent_version: short(agent_version),
        inventory: Inventory {
            engine: inventory.engine.as_deref().map(short),
            ..inventory
        },
    })?;
    sqlx::query(
        "UPDATE machine_state SET platform = ?, capacity_json = ?, last_seen = ?
         WHERE org_id = ? AND server_id = ? AND session_epoch = ?",
    )
    .bind(platform)
    .bind(capacity)
    .bind(unix_now())
    .bind(&identity.org_id)
    .bind(&identity.id)
    .bind(epoch as i64)
    .execute(&state.db)
    .await?;
    Ok(())
}

async fn record_heartbeat(
    state: &AppState,
    identity: &Identity,
    epoch: u64,
    beat: &Heartbeat,
) -> Result<()> {
    let hub = &state.caches.machines;
    let available = {
        let mut sessions = hub.sessions();
        if sessions
            .heartbeat(&identity.id, epoch, beat, hub.now_ms())
            .is_err()
        {
            return Ok(());
        }
        sessions
            .inventory_of(&identity.id)
            .map(|i| (i.free_disk_bytes, i.available_slots))
    };
    sqlx::query(
        "UPDATE machine_state SET last_seen = ?1, capacity_json = CASE WHEN ?2 IS NULL THEN capacity_json
             ELSE json_set(capacity_json, '$.free_disk_bytes', ?2, '$.available_slots', ?3) END
         WHERE org_id = ?4 AND server_id = ?5 AND session_epoch = ?6",
    )
    .bind(unix_now())
    .bind(available.map(|a| a.0 as i64))
    .bind(available.map(|a| a.1))
    .bind(&identity.org_id)
    .bind(&identity.id)
    .bind(epoch as i64)
    .execute(&state.db)
    .await?;
    Ok(())
}
