//! The controller end of the runtime stream, and the operator-approved gateway
//! binding. Same machine certificate as the build stream, separate session.
//!
//! The edge proxy identifies itself to gateways with the certificate and key at
//! `HOPLET_EDGE_CERT` and `HOPLET_EDGE_KEY` or a dedicated generated pair.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use axum::{
    extract::{
        ConnectInfo, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use hoplet_agent_protocol::*;
use hoplet_api::{GatewayEndpoint, GatewayStatus, MachineGateway};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use sqlx::Row;
use tokio::sync::{mpsc, oneshot};

use super::{
    enrollment::{self, unix_now},
    session::{self, Identity, Peer},
};
use crate::{
    error::{ApiError, ApiResult},
    state::{AppState, new_id},
};

/// Commands waiting on one machine. Matches what an agent runs at once.
const MAX_PENDING: usize = 16;
const MAX_CERTIFICATE_BYTES: usize = 16 * 1024;
const PREPARE_TIMEOUT: Duration = Duration::from_secs(20 * 60);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(2 * 60);

/// The edge proxy's mTLS identity, as operator-provided PEM files.
#[derive(Debug, Clone)]
pub struct EdgeFiles {
    pub certificate: PathBuf,
    pub key: PathBuf,
}

impl EdgeFiles {
    fn managed(data: &std::path::Path, provision: bool) -> Result<Option<Self>> {
        use std::os::unix::fs::PermissionsExt;
        let parent = data.join("machine-edge");
        if provision {
            std::fs::create_dir_all(&parent)?;
            std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700))?;
        }
        let dir = parent.join("identity");
        if !dir.try_exists()? {
            if !provision {
                return Ok(None);
            }
            // Publish the pair together. Never repair or rotate a damaged identity silently.
            let staged = tempfile::tempdir_in(parent)?;
            std::fs::set_permissions(staged.path(), std::fs::Permissions::from_mode(0o700))?;
            let key = rcgen::KeyPair::generate()?;
            let mut params = rcgen::CertificateParams::default();
            params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
            params.not_before = time::OffsetDateTime::now_utc() - time::Duration::minutes(5);
            params.not_after = time::OffsetDateTime::now_utc() + time::Duration::days(825);
            enrollment::write_new(&staged.path().join("client.key"), &key.serialize_pem())?;
            enrollment::write_new(
                &staged.path().join("client.crt"),
                &params.self_signed(&key)?.pem(),
            )?;
            std::fs::rename(staged.path(), &dir)?;
        }
        let files = Self {
            certificate: dir.join("client.crt"),
            key: dir.join("client.key"),
        };
        files.fingerprint()?;
        Ok(Some(files))
    }

    fn from_env() -> Result<Option<Self>> {
        let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
        match (var("HOPLET_EDGE_CERT"), var("HOPLET_EDGE_KEY")) {
            (None, None) => Ok(None),
            (Some(certificate), Some(key)) => Ok(Some(Self {
                certificate: certificate.into(),
                key: key.into(),
            })),
            _ => bail!("set both HOPLET_EDGE_CERT and HOPLET_EDGE_KEY, or neither"),
        }
    }

    /// SHA-256 of the certificate, after checking that the key belongs to it.
    pub fn fingerprint(&self) -> Result<String> {
        let certs: Vec<_> = CertificateDer::pem_file_iter(&self.certificate)
            .and_then(Iterator::collect)
            .with_context(|| format!("reading {}", self.certificate.display()))?;
        let fingerprint =
            enrollment::fingerprint(certs.first().context("HOPLET_EDGE_CERT is empty")?);
        let key = PrivateKeyDer::from_pem_file(&self.key)
            .with_context(|| format!("reading {}", self.key.display()))?;
        rustls::sign::CertifiedKey::from_der(
            certs,
            key,
            &rustls::crypto::aws_lc_rs::default_provider(),
        )
        .context("HOPLET_EDGE_KEY does not match HOPLET_EDGE_CERT")?;
        Ok(fingerprint)
    }
}

#[cfg(test)]
#[test]
fn generated_identity_is_stable_and_fails_closed() {
    use std::os::unix::fs::PermissionsExt;
    let data = tempfile::tempdir().unwrap();
    std::fs::create_dir(data.path().join("machines")).unwrap();
    assert!(EdgeFiles::managed(data.path(), false).unwrap().is_none());
    let first = EdgeFiles::managed(data.path(), true).unwrap().unwrap();
    let pin = first.fingerprint().unwrap();
    assert_eq!(
        std::fs::metadata(&first.key).unwrap().permissions().mode() & 0o077,
        0
    );
    let second = EdgeFiles::managed(data.path(), false).unwrap().unwrap();
    assert_eq!(second.fingerprint().unwrap(), pin);
    std::fs::remove_file(first.key).unwrap();
    assert!(EdgeFiles::managed(data.path(), true).is_err());
}

struct Call {
    command: RuntimeCommand,
    reply: oneshot::Sender<RuntimeOutcome>,
}

struct Link {
    capabilities: Vec<String>,
    epoch: u64,
    commands: mpsc::Sender<Call>,
    heard: Instant,
}

/// Process-local runtime state, held by the [`super::Hub`].
#[derive(Default)]
pub struct Links {
    pub(super) edge: OnceLock<Option<EdgeFiles>>,
    links: Mutex<HashMap<String, Link>>,
    /// Approved bindings only, so routes can be built without the agent.
    gateways: Mutex<HashMap<String, GatewayAdvert>>,
    /// Orders cache refreshes, so an older read never overwrites a newer one.
    refresh: tokio::sync::Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Links {
    /// Read and check the edge identity, at listener start.
    pub(super) fn configure_edge(&self, data: &std::path::Path, provision: bool) -> Result<()> {
        if self.edge.get().is_none() {
            let files = match EdgeFiles::from_env()? {
                Some(files) => Some(files),
                None => EdgeFiles::managed(data, provision)?,
            };
            if files.is_some() {
                let _ = self.edge.set(files);
            }
        }
        if let Some(files) = self.edge() {
            files.fingerprint()?;
        }
        Ok(())
    }

    pub(super) fn edge(&self) -> Option<&EdgeFiles> {
        self.edge.get()?.as_ref()
    }

    pub(super) fn forget(&self, machine_id: &str) {
        lock(&self.links).remove(machine_id);
        lock(&self.gateways).remove(machine_id);
    }

    fn sender(&self, machine_id: &str) -> Option<mpsc::Sender<Call>> {
        lock(&self.links)
            .get(machine_id)
            .filter(|l| {
                !l.commands.is_closed() && l.heard.elapsed() < Duration::from_millis(STALE_AFTER_MS)
            })
            .map(|l| l.commands.clone())
    }

    fn open(
        &self,
        machine_id: &str,
        epoch: u64,
        commands: mpsc::Sender<Call>,
        capabilities: Vec<String>,
    ) -> bool {
        let mut links = lock(&self.links);
        if links.get(machine_id).is_some_and(|l| l.epoch >= epoch) {
            return false;
        }
        // Replacing a link drops its sender, which ends the older session.
        let link = Link {
            capabilities,
            epoch,
            commands,
            heard: Instant::now(),
        };
        links.insert(machine_id.to_string(), link);
        true
    }

    fn touch(&self, machine_id: &str, epoch: u64) {
        if let Some(link) = lock(&self.links).get_mut(machine_id)
            && link.epoch == epoch
        {
            link.heard = Instant::now();
        }
    }

    fn close(&self, machine_id: &str, epoch: u64) {
        let mut links = lock(&self.links);
        if links.get(machine_id).is_some_and(|l| l.epoch == epoch) {
            links.remove(machine_id);
        }
    }
}

/// Whether the machine's runtime agent is connected and can take a command now.
/// Draining does not change this: existing releases are still managed.
#[cfg_attr(not(test), allow(dead_code))]
pub fn ready(state: &AppState, machine_id: &str) -> bool {
    state.caches.machines.runtime.sender(machine_id).is_some()
}

/// The gateway the edge may use for this machine: the address and certificate an
/// operator approved. Kept while the agent is offline, so routes survive.
#[cfg_attr(not(test), allow(dead_code))]
pub fn gateway(state: &AppState, machine_id: &str) -> Result<GatewayAdvert> {
    let runtime = &state.caches.machines.runtime;
    ensure!(
        runtime.edge().is_some(),
        "remote hosting is off; set HOPLET_EDGE_CERT and HOPLET_EDGE_KEY"
    );
    lock(&runtime.gateways)
        .get(machine_id)
        .cloned()
        .context("this machine has no approved gateway")
}

/// The agent refused or failed a command.
#[derive(Debug, thiserror::Error)]
#[error("the machine refused the command ({:?}): {}", .0.code, .0.message)]
pub struct Refused(pub RuntimeError);

/// Whether the reply is an answer to what was asked, about what was asked.
fn answers(action: &RuntimeAction, reply: &RuntimeReply) -> bool {
    use RuntimeAction as A;
    use RuntimeReply as R;
    let same = |r: &ObservedRelease, t: &ReleaseTarget| {
        r.service_id == t.service_id && r.release_id == t.release_id
    };
    match (action, reply) {
        (A::Prepare { target, spec, .. }, R::Release(r)) => {
            same(r, target) && r.spec_hash == spec.hash() && r.image == spec.image.reference()
        }
        (A::Start { target } | A::Stop { target } | A::Restart { target }, R::Release(r)) => {
            same(r, target)
        }
        (A::Expose { target }, R::Exposed { route_name: name }) => {
            *name == route_name(&target.service_id, &target.release_id)
        }
        (A::Inspect { service_id }, R::Inventory { releases, .. }) => service_id
            .as_ref()
            .is_none_or(|id| releases.iter().all(|r| r.service_id == *id)),
        (A::Terminal { .. }, R::Terminal { .. })
        | (A::Remove { .. }, R::Removed)
        | (A::Unexpose { .. }, R::Unexposed)
        | (A::Probe { .. }, R::Probe { .. })
        | (A::Logs { .. }, R::Logs { .. })
        | (A::Stats { .. }, R::Stats(_)) => true,
        _ => false,
    }
}

/// Run one command on a machine and wait for its verified answer. An error other
/// than [`Refused`] or a failed precheck leaves the outcome unknown; commands
/// are safe to send again. Project grants are the caller's to check.
#[cfg_attr(not(test), allow(dead_code))]
pub async fn execute(
    state: &AppState,
    machine_id: &str,
    action: RuntimeAction,
) -> Result<RuntimeReply> {
    let row = sqlx::query("SELECT lifecycle, can_run FROM machine_state WHERE server_id = ?")
        .bind(machine_id)
        .fetch_optional(&state.db)
        .await?
        .context("no such machine")?;
    match row.get::<String, _>("lifecycle").as_str() {
        "ready" => {}
        "draining" => ensure!(
            !matches!(action, RuntimeAction::Prepare { .. }),
            "this machine is draining and takes no new releases"
        ),
        other => bail!("this machine is {other}"),
    }
    ensure!(
        row.get::<bool, _>("can_run"),
        "this machine does not have the run role"
    );
    // Never expose a release on a gateway the edge may not use.
    if matches!(action, RuntimeAction::Expose { .. }) {
        gateway(state, machine_id)?;
    }
    let command = RuntimeCommand {
        request_id: new_id(),
        machine_id: machine_id.to_string(),
        action,
    };
    command
        .validate()
        .map_err(|field| anyhow!("invalid runtime command: {field}"))?;
    let sender = state
        .caches
        .machines
        .runtime
        .sender(machine_id)
        .context("the machine's runtime agent is not connected")?;
    if matches!(&command.action, RuntimeAction::Prepare { spec, .. } if spec.release_command.is_some())
    {
        let links = lock(&state.caches.machines.runtime.links);
        ensure!(
            links.get(machine_id).is_some_and(|link| {
                link.commands.same_channel(&sender)
                    && link.capabilities.iter().any(|c| c == "release_command_v1")
            }),
            "upgrade this runtime agent to run release commands"
        );
    }
    if matches!(&command.action, RuntimeAction::Prepare { spec, .. } if !spec.volumes.is_empty()) {
        let links = lock(&state.caches.machines.runtime.links);
        ensure!(
            links.get(machine_id).is_some_and(|link| {
                link.commands.same_channel(&sender)
                    && link.capabilities.iter().any(|c| c == "volumes_v1")
            }),
            "upgrade this runtime agent for persistent volumes"
        );
    }
    if matches!(&command.action, RuntimeAction::Terminal { .. }) {
        let links = lock(&state.caches.machines.runtime.links);
        ensure!(
            links.get(machine_id).is_some_and(|link| {
                link.commands.same_channel(&sender)
                    && link.capabilities.iter().any(|c| c == "terminal_v1")
            }),
            "upgrade this runtime agent for terminal access"
        );
    }
    let asked = command.action.clone();
    let wait = match asked {
        RuntimeAction::Prepare { .. } => PREPARE_TIMEOUT,
        _ => COMMAND_TIMEOUT,
    };
    let (reply, answer) = oneshot::channel();
    sender
        .try_send(Call { command, reply })
        .map_err(|_| anyhow!("the machine has too many commands waiting"))?;
    let outcome = tokio::time::timeout(wait, answer)
        .await
        .context("the machine did not answer in time")?
        .context("the runtime connection ended; the outcome is unknown")?;
    match outcome {
        RuntimeOutcome::Error { error } => Err(Refused(error).into()),
        RuntimeOutcome::Ok { reply } => {
            ensure!(
                answers(&asked, &reply),
                "the machine answered a different question"
            );
            Ok(reply)
        }
    }
}

/// Private, carrier-grade NAT, unique local or loopback: the agent's own rule.
fn is_private(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_loopback() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// The certificate's fingerprint, if the advertisement is one the edge could
/// ever be allowed to use.
fn check_advert(advert: &GatewayAdvert) -> Option<String> {
    let address: SocketAddr = advert.address.parse().ok()?;
    if address.port() == 0 || !is_private(address.ip()) {
        return None;
    }
    if advert.certificate_pem.len() > MAX_CERTIFICATE_BYTES {
        return None;
    }
    let certs: Vec<_> = CertificateDer::pem_slice_iter(advert.certificate_pem.as_bytes())
        .collect::<std::result::Result<_, _>>()
        .ok()?;
    let [cert] = certs.as_slice() else {
        return None;
    };
    rustls::server::ParsedCertificate::try_from(cert).ok()?;
    Some(enrollment::fingerprint(cert))
}

const APPROVED: &str = "SELECT g.server_id, g.address, g.certificate_pem
    FROM machine_gateways g
    JOIN machine_state m ON m.org_id = g.org_id AND m.server_id = g.server_id
    WHERE m.lifecycle IN ('ready', 'draining') AND m.can_run = 1
      AND g.approved_address = g.address AND g.approved_sha256 = g.certificate_sha256";

fn advert_of(row: &sqlx::sqlite::SqliteRow) -> GatewayAdvert {
    GatewayAdvert {
        address: row.get("address"),
        certificate_pem: row.get("certificate_pem"),
    }
}

/// Fill the gateway cache from the database, at listener start.
pub(super) async fn load_gateways(state: &AppState) -> Result<()> {
    let rows = sqlx::query(APPROVED).fetch_all(&state.db).await?;
    let loaded = rows
        .iter()
        .map(|r| (r.get("server_id"), advert_of(r)))
        .collect();
    *lock(&state.caches.machines.runtime.gateways) = loaded;
    Ok(())
}

/// Bring one machine's cached binding in line with the database.
pub(super) async fn refresh_gateway(state: &AppState, machine_id: &str) -> Result<()> {
    let runtime = &state.caches.machines.runtime;
    let _order = runtime.refresh.lock().await;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{APPROVED} AND g.server_id = ?"
    )))
    .bind(machine_id)
    .fetch_optional(&state.db)
    .await?;
    {
        let mut gateways = lock(&runtime.gateways);
        match row {
            Some(row) => gateways.insert(machine_id.to_string(), advert_of(&row)),
            None => gateways.remove(machine_id),
        };
    }
    // Caddy holds its own copy of the upstream and certificate. Refresh even
    // on a repeated withdrawal so retrying after a proxy failure repairs it.
    let serving: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM machine_releases WHERE server_id = ? AND state = 'active')",
    )
    .bind(machine_id)
    .fetch_one(&state.db)
    .await?;
    if serving {
        crate::proxy::sync(state)
            .await
            .context("gateway trust changed but updating the proxy failed")?;
    }
    Ok(())
}

/// What the machine advertises and what was approved.
pub async fn binding(state: &AppState, org_id: &str, id: &str) -> ApiResult<MachineGateway> {
    super::get(state, org_id, id).await?;
    let row = sqlx::query(
        "SELECT address, certificate_sha256, approved_address, approved_sha256
         FROM machine_gateways WHERE org_id = ? AND server_id = ?",
    )
    .bind(org_id)
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let Some(row) = row else {
        return Ok(MachineGateway {
            status: GatewayStatus::Unreported,
            advertised: None,
            approved: None,
        });
    };
    let advertised = GatewayEndpoint {
        address: row.get("address"),
        certificate_sha256: row.get("certificate_sha256"),
    };
    let approved = row
        .get::<Option<String>, _>("approved_address")
        .zip(row.get::<Option<String>, _>("approved_sha256"))
        .map(|(address, certificate_sha256)| GatewayEndpoint {
            address,
            certificate_sha256,
        });
    let status = match &approved {
        None => GatewayStatus::Pending,
        Some(a) if *a == advertised => GatewayStatus::Approved,
        Some(_) => GatewayStatus::Changed,
    };
    Ok(MachineGateway {
        status,
        advertised: Some(advertised),
        approved,
    })
}

/// Approve exactly what the operator reviewed, if it is still what the machine
/// advertises.
pub async fn approve(
    state: &AppState,
    org_id: &str,
    id: &str,
    endpoint: &GatewayEndpoint,
    user_id: &str,
) -> ApiResult<()> {
    super::remote(state, org_id, id).await?;
    let changed = sqlx::query(
        "UPDATE machine_gateways
         SET approved_address = address, approved_sha256 = certificate_sha256,
             approved_by = ?, approved_at = ?
         WHERE org_id = ? AND server_id = ? AND address = ? AND certificate_sha256 = ?
           AND EXISTS (SELECT 1 FROM machine_state m
                       WHERE m.org_id = machine_gateways.org_id
                         AND m.server_id = machine_gateways.server_id
                         AND m.lifecycle IN ('ready', 'draining') AND m.can_run = 1)",
    )
    .bind(user_id)
    .bind(unix_now())
    .bind(org_id)
    .bind(id)
    .bind(&endpoint.address)
    .bind(endpoint.certificate_sha256.to_ascii_lowercase())
    .execute(&state.db)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(ApiError::Conflict(
            "the machine is not advertising that gateway; review it again".into(),
        ));
    }
    refresh_gateway(state, id).await?;
    Ok(())
}

/// Stop the edge using this machine's gateway.
pub async fn withdraw(state: &AppState, org_id: &str, id: &str) -> ApiResult<()> {
    super::get(state, org_id, id).await?;
    sqlx::query(
        "UPDATE machine_gateways
         SET approved_address = NULL, approved_sha256 = NULL, approved_by = NULL, approved_at = NULL
         WHERE org_id = ? AND server_id = ?",
    )
    .bind(org_id)
    .bind(id)
    .execute(&state.db)
    .await?;
    refresh_gateway(state, id).await?;
    Ok(())
}

pub(super) async fn stream(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    let identity = session::authorize(&state, &peer, &headers).await?;
    Ok(upgrade
        .max_message_size(MAX_FRAME_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .on_failed_upgrade(|e| tracing::debug!("agent upgrade failed: {e}"))
        .on_upgrade(move |socket| async move {
            let id = identity.id.clone();
            if let Err(e) = run(state, identity, socket).await {
                tracing::warn!(machine = %id, "runtime session ended: {e:#}");
            }
        })
        .into_response())
}

async fn send(socket: &mut WebSocket, text: String) -> Result<()> {
    tokio::time::timeout(
        session::SEND_TIMEOUT,
        socket.send(Message::Text(text.into())),
    )
    .await
    .context("the agent is not reading")??;
    Ok(())
}

async fn refuse(socket: &mut WebSocket, epoch: u64, code: ErrorCode) -> Result<()> {
    let message = format!("{code:?}");
    let error = RuntimeControllerFrame::Error(ProtocolError { code, message });
    send(socket, encode(epoch, &error)?).await
}

/// The next frame that decodes, or `None` when the peer closed.
async fn receive(socket: &mut WebSocket) -> Result<Option<Envelope<RuntimeAgentFrame>>> {
    while let Some(message) = socket.recv().await {
        let Message::Text(text) = message? else {
            continue;
        };
        match decode::<RuntimeAgentFrame>(&text) {
            Ok(envelope) => return Ok(Some(envelope)),
            Err(e) => tracing::warn!("ignoring an agent frame: {e}"),
        }
    }
    Ok(None)
}

/// The session is still the machine's newest, with a valid certificate and role.
async fn still_current(state: &AppState, identity: &Identity, epoch: u64) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT 1 FROM machine_certificates c
         JOIN machine_state m ON m.org_id = c.org_id AND m.server_id = c.server_id
         WHERE c.fingerprint = ? AND c.expires_at > ? AND m.runtime_epoch = ?
           AND m.lifecycle IN ('ready', 'draining') AND m.can_run = 1",
    )
    .bind(&identity.fingerprint)
    .bind(unix_now())
    .bind(epoch as i64)
    .fetch_optional(&state.db)
    .await?
    .is_some())
}

async fn run(state: AppState, identity: Identity, mut socket: WebSocket) -> Result<()> {
    let hello = tokio::time::timeout(session::HANDSHAKE_TIMEOUT, receive(&mut socket))
        .await
        .context("no hello")??
        .context("closed before hello")?;
    let RuntimeAgentFrame::Hello(hello) = hello.frame else {
        return refuse(&mut socket, 0, ErrorCode::BadFrame).await;
    };
    if hello.machine_id != identity.id {
        return refuse(&mut socket, 0, ErrorCode::IdentityMismatch).await;
    }
    let Some(protocol) = ProtocolRange::CURRENT.negotiate(hello.protocol) else {
        return refuse(&mut socket, 0, ErrorCode::UnsupportedVersion).await;
    };
    let Some(sha256) = check_advert(&hello.gateway) else {
        return refuse(&mut socket, 0, ErrorCode::BadFrame).await;
    };
    let links = &state.caches.machines.runtime;
    // Before the welcome, so an unreadable file leaves the agent's pin alone.
    let edge = links.edge().map(EdgeFiles::fingerprint).transpose()?;

    // Assign the epoch in the same statement that rechecks revocation.
    let epoch = sqlx::query_scalar::<_, i64>(
        "UPDATE machine_state SET runtime_epoch = runtime_epoch + 1
         WHERE org_id = ? AND server_id = ? AND can_run = 1
           AND lifecycle IN ('ready', 'draining')
           AND EXISTS (SELECT 1 FROM machine_certificates
                       WHERE fingerprint = ? AND expires_at > ?)
         RETURNING runtime_epoch",
    )
    .bind(&identity.org_id)
    .bind(&identity.id)
    .bind(&identity.fingerprint)
    .bind(unix_now())
    .fetch_optional(&state.db)
    .await?;
    let Some(epoch) = epoch else {
        return refuse(&mut socket, 0, ErrorCode::Revoked).await;
    };
    let epoch = epoch as u64;
    // An approval stays on record, but stops applying if the advert differs.
    sqlx::query(
        "INSERT INTO machine_gateways (org_id, server_id, address, certificate_pem, certificate_sha256)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (org_id, server_id) DO UPDATE SET address = excluded.address,
             certificate_pem = excluded.certificate_pem,
             certificate_sha256 = excluded.certificate_sha256",
    )
    .bind(&identity.org_id)
    .bind(&identity.id)
    .bind(&hello.gateway.address)
    .bind(&hello.gateway.certificate_pem)
    .bind(&sha256)
    .execute(&state.db)
    .await?;
    refresh_gateway(&state, &identity.id).await?;

    let welcome = RuntimeControllerFrame::Welcome(RuntimeWelcome {
        protocol,
        heartbeat_interval_ms: HEARTBEAT_INTERVAL_MS,
        edge_certificate_sha256: edge,
    });
    send(&mut socket, encode(epoch, &welcome)?).await?;
    let mut changed = state.caches.machines.subscribe();
    let (commands, queued) = mpsc::channel(MAX_PENDING);
    if !links.open(&identity.id, epoch, commands, hello.capabilities) {
        return refuse(&mut socket, epoch, ErrorCode::StaleSession).await;
    }
    let result = serve(&state, &identity, epoch, &mut socket, queued, &mut changed).await;
    links.close(&identity.id, epoch);
    result
}

async fn serve(
    state: &AppState,
    identity: &Identity,
    epoch: u64,
    socket: &mut WebSocket,
    mut queued: mpsc::Receiver<Call>,
    changed: &mut tokio::sync::watch::Receiver<()>,
) -> Result<()> {
    let links = &state.caches.machines.runtime;
    let mut waiting: HashMap<String, oneshot::Sender<RuntimeOutcome>> = HashMap::new();
    let mut tick = tokio::time::interval(session::TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut heard = Instant::now();
    loop {
        // Revocation may have happened before this session subscribed.
        if !still_current(state, identity, epoch).await? {
            return refuse(socket, epoch, ErrorCode::Revoked).await;
        }
        tokio::select! {
            frame = receive(socket) => {
                let Some(envelope) = frame? else { return Ok(()) };
                if envelope.epoch != epoch {
                    continue;
                }
                // A result is only taken from a session that is still valid.
                if !still_current(state, identity, epoch).await? {
                    return refuse(socket, epoch, ErrorCode::StaleSession).await;
                }
                heard = Instant::now();
                links.touch(&identity.id, epoch);
                match envelope.frame {
                    RuntimeAgentFrame::Hello(_) => {
                        return refuse(socket, epoch, ErrorCode::BadFrame).await;
                    }
                    RuntimeAgentFrame::Done { request_id, outcome } => {
                        if let Some(reply) = waiting.remove(&request_id) {
                            let _ = reply.send(outcome);
                        }
                    }
                    RuntimeAgentFrame::Heartbeat => {}
                }
            }
            call = queued.recv() => {
                // Closed: a newer session or revocation replaced this one.
                let Some(Call { command, reply }) = call else {
                    return refuse(socket, epoch, ErrorCode::StaleSession).await;
                };
                if !still_current(state, identity, epoch).await? {
                    return refuse(socket, epoch, ErrorCode::Revoked).await;
                }
                waiting.retain(|_, reply| !reply.is_closed());
                if reply.is_closed() {
                    continue;
                }
                let request_id = command.request_id.clone();
                let refused = |code, message: &str| RuntimeOutcome::Error {
                    error: RuntimeError { code, message: message.into() },
                };
                if waiting.len() >= MAX_PENDING {
                    let _ = reply.send(refused(RuntimeErrorCode::Busy, "too many commands at once"));
                    continue;
                }
                let frame = RuntimeControllerFrame::Command(Box::new(command));
                let Ok(text) = encode(epoch, &frame) else {
                    let _ = reply.send(refused(RuntimeErrorCode::Invalid, "the command is too large"));
                    continue;
                };
                waiting.insert(request_id, reply);
                send(socket, text).await?;
            }
            _ = tick.tick() => {
                if heard.elapsed() >= Duration::from_millis(OFFLINE_AFTER_MS) {
                    bail!("the agent went silent");
                }
            }
            _ = changed.changed() => {}
        }
    }
}
