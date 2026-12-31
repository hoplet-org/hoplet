//! The outbound mTLS WebSocket, with jittered reconnect.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use hoplet_agent_protocol::*;
use rustls::{
    SignatureScheme,
    client::ResolvesClientCert,
    crypto::CryptoProvider,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    sign::CertifiedKey,
};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::{
    Connector, connect_async_tls_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use crate::{
    config::Config,
    runner::{Agent, SessionCursor},
};

pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const SEND_TIMEOUT: Duration = Duration::from_secs(30);
const FLUSH_INTERVAL: Duration = Duration::from_millis(200);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// The certificate and key, read for each handshake so that a renewed
/// certificate is used without a restart.
#[derive(Debug)]
struct FileIdentity {
    cert_file: PathBuf,
    key_file: PathBuf,
    provider: Arc<CryptoProvider>,
}

impl FileIdentity {
    fn load(&self) -> Result<CertifiedKey> {
        let certs = certs(&self.cert_file)?;
        let key = PrivateKeyDer::from_pem_file(&self.key_file)
            .with_context(|| format!("reading {}", self.key_file.display()))?;
        Ok(CertifiedKey::from_der(certs, key, &self.provider)?)
    }
}

impl ResolvesClientCert for FileIdentity {
    fn resolve(&self, _: &[&[u8]], _: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        self.load()
            .map(Arc::new)
            .inspect_err(|e| tracing::warn!("loading the machine certificate: {e:#}"))
            .ok()
    }

    fn has_certs(&self) -> bool {
        true
    }
}

fn certs(path: &Path) -> Result<Vec<CertificateDer<'static>>> {
    CertificateDer::pem_file_iter(path)
        .and_then(|iter| iter.collect())
        .with_context(|| format!("reading {}", path.display()))
}

/// Trusts only the configured CA and presents the machine certificate.
pub fn tls_config(config: &Config) -> Result<Arc<rustls::ClientConfig>> {
    let mut roots = rustls::RootCertStore::empty();
    for cert in certs(&config.ca_file)? {
        roots.add(cert)?;
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let identity = FileIdentity {
        cert_file: config.cert_file.clone(),
        key_file: config.key_file.clone(),
        provider: provider.clone(),
    };
    // Fail at start, not at the first handshake.
    identity.load()?;
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_client_cert_resolver(Arc::new(identity));
    // A resumed session would keep presenting the certificate it started with.
    tls.resumption = rustls::client::Resumption::disabled();
    Ok(Arc::new(tls))
}

/// Full jitter over an exponentially growing window.
pub fn backoff(failures: u32) -> Duration {
    let window = Duration::from_secs(1 << failures.min(5)).min(MAX_BACKOFF);
    window.mul_f64(0.5 + rand::random::<f64>() / 2.0)
}

/// Stay connected forever. Jobs keep running while disconnected.
pub async fn run(agent: Arc<Agent>, tls: Arc<rustls::ClientConfig>) -> Result<()> {
    let mut failures = 0;
    loop {
        let mut welcomed = false;
        if let Err(e) = session(&agent, tls.clone(), &mut welcomed).await {
            tracing::warn!("controller connection: {e:#}");
        }
        failures = if welcomed { 0 } else { failures + 1 };
        tokio::time::sleep(backoff(failures)).await;
    }
}

async fn session(
    agent: &Arc<Agent>,
    tls: Arc<rustls::ClientConfig>,
    welcomed: &mut bool,
) -> Result<()> {
    let base = agent.config.controller_url.trim_end_matches('/');
    let host = base.strip_prefix("https://").context("controller_url")?;
    let limits = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_BYTES))
        .max_frame_size(Some(MAX_FRAME_BYTES));
    let (mut ws, _) = tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        connect_async_tls_with_config(
            format!("wss://{host}{STREAM_PATH}"),
            Some(limits),
            true,
            Some(Connector::Rustls(tls)),
        ),
    )
    .await
    .context("connect timed out")??;

    macro_rules! send {
        ($epoch:expr, $frame:expr) => {{
            let text = encode($epoch, $frame)?;
            tokio::time::timeout(SEND_TIMEOUT, ws.send(Message::text(text)))
                .await
                .context("the controller is not reading")??
        }};
    }

    send!(
        0,
        &AgentFrame::Hello(Hello {
            machine_id: agent.config.machine_id.clone(),
            agent_version: env!("CARGO_PKG_VERSION").into(),
            protocol: ProtocolRange::CURRENT,
        })
    );
    let (epoch, welcome) = tokio::time::timeout(HANDSHAKE_TIMEOUT, async {
        while let Some(message) = ws.next().await {
            if let Message::Text(text) = message? {
                let envelope = decode::<ControllerFrame>(&text)?;
                return match envelope.frame {
                    ControllerFrame::Welcome(welcome) => Ok((envelope.epoch, welcome)),
                    ControllerFrame::Error(e) => Err(anyhow!("refused: {}", e.message)),
                    _ => Err(anyhow!("expected a welcome")),
                };
            }
        }
        Err(anyhow!("closed before welcome"))
    })
    .await
    .context("no welcome")??;
    if ProtocolRange::CURRENT.min > welcome.protocol
        || welcome.protocol > ProtocolRange::CURRENT.max
    {
        bail!("unsupported protocol {}", welcome.protocol);
    }
    *welcomed = true;
    let mut cursor = SessionCursor::resume(&welcome.log_cursors);
    send!(epoch, &AgentFrame::Inventory(agent.inventory().await));

    let period = Duration::from_millis(welcome.heartbeat_interval_ms.clamp(100, 60_000));
    let mut heartbeat = tokio::time::interval_at(Instant::now() + period, period);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut flush = tokio::time::interval(FLUSH_INTERVAL);
    flush.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut heard = Instant::now();

    loop {
        tokio::select! {
            message = ws.next() => {
                let Some(message) = message else { bail!("closed by the controller") };
                heard = Instant::now();
                let Message::Text(text) = message? else { continue };
                let envelope = match decode::<ControllerFrame>(&text) {
                    Ok(envelope) => envelope,
                    Err(e) => {
                        tracing::warn!("ignoring a frame: {e}");
                        continue;
                    }
                };
                if envelope.epoch != epoch {
                    continue;
                }
                match envelope.frame {
                    ControllerFrame::Offer(offer) => {
                        if let Some(reject) = agent.offer(offer, &mut cursor) {
                            send!(epoch, &reject);
                        }
                    }
                    ControllerFrame::Cancel { job_id } => agent.cancel(&job_id),
                    ControllerFrame::Ack { job_id } => agent.ack(&job_id),
                    ControllerFrame::Error(e) => bail!("{}", e.message),
                    ControllerFrame::Welcome(_) => bail!("unexpected second welcome"),
                }
            }
            _ = heartbeat.tick() => {
                if heard.elapsed() > period * 3 {
                    bail!("the controller went silent");
                }
                send!(epoch, &AgentFrame::Heartbeat(agent.heartbeat()));
                tokio::time::timeout(SEND_TIMEOUT, ws.send(Message::Ping(Default::default())))
                    .await
                    .context("the controller is not reading")??;
                continue;
            }
            _ = flush.tick() => {}
            _ = agent.finished.notified() => {}
        }
        let frames = agent.pending(&mut cursor);
        // Publish returned capacity before a result can unblock the next deploy.
        if frames
            .iter()
            .any(|frame| matches!(frame, AgentFrame::Result { .. }))
        {
            send!(epoch, &AgentFrame::Heartbeat(agent.heartbeat()));
        }
        for frame in frames {
            send!(epoch, &frame);
        }
    }
}
