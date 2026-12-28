//! Private ingress. The edge proxy connects with mutual TLS; the server name
//! picks an exposed release and bytes are relayed to its loopback port. There
//! is no URL or address for anyone to supply.

use std::{
    collections::HashSet,
    net::IpAddr,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use hoplet_agent_protocol::GATEWAY_DOMAIN;
use rustls::{
    DigitallySignedStruct, DistinguishedName, ServerConfig, SignatureScheme,
    client::danger::HandshakeSignatureValid,
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, PrivateKeyDer, UnixTime, pem::PemObject},
    server::{
        NoServerSessionStorage,
        danger::{ClientCertVerified, ClientCertVerifier},
    },
};
use sha2::{Digest, Sha256};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::{Semaphore, watch},
};
use tokio_rustls::TlsAcceptor;

use super::{Runtime, create_private_dir, save};

const MAX_CONNECTIONS: usize = 2048;
const SETUP_TIMEOUT: Duration = Duration::from_secs(10);
const VALID_DAYS: u64 = 825;
/// A new certificate is made at start once less than this is left.
const REPLACE_DAYS: u64 = 90;
const DAY: u64 = 24 * 60 * 60;

/// The gateway's own key and self-signed certificate. The controller learns the
/// certificate over the authenticated stream and pins it in the edge proxy.
pub struct Identity {
    pub certificate_pem: String,
    key_pem: String,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Stored {
    certificate_pem: String,
    key_pem: String,
    /// Unix seconds.
    expires_at: u64,
}

impl Identity {
    pub fn load_or_create(state_dir: &Path) -> Result<Self> {
        let dir = state_dir.join("runtime");
        create_private_dir(&dir)?;
        // One private file, so certificate and key cannot get out of step.
        let path = dir.join("gateway.json");
        let stored: Stored = super::load(&path)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        if stored.expires_at > now + REPLACE_DAYS * DAY {
            return Ok(Self {
                certificate_pem: stored.certificate_pem,
                key_pem: stored.key_pem,
            });
        }
        let key = rcgen::KeyPair::generate()?;
        let mut params = rcgen::CertificateParams::new(vec![format!("*.{GATEWAY_DOMAIN}")])?;
        params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
        let start = SystemTime::now() - Duration::from_secs(DAY);
        params.not_before = start.into();
        params.not_after = (start + Duration::from_secs((VALID_DAYS + 1) * DAY)).into();
        let stored = Stored {
            certificate_pem: params.self_signed(&key)?.pem(),
            key_pem: key.serialize_pem(),
            expires_at: now + VALID_DAYS * DAY,
        };
        save(&path, &stored).context("saving the gateway certificate")?;
        Ok(Self {
            certificate_pem: stored.certificate_pem,
            key_pem: stored.key_pem,
        })
    }
}

/// Admits exactly one certificate: the one the controller named. The handshake
/// signature proves the peer holds its key.
#[derive(Debug)]
struct PinnedEdge {
    pin: watch::Receiver<Option<String>>,
    provider: Arc<CryptoProvider>,
}

impl ClientCertVerifier for PinnedEdge {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        let presented = hex::encode(Sha256::digest(end_entity));
        if self.pin.borrow().as_deref() == Some(presented.as_str()) {
            Ok(ClientCertVerified::assertion())
        } else {
            Err(rustls::Error::General("not the edge proxy".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn tls_config(identity: &Identity, pin: watch::Receiver<Option<String>>) -> Result<ServerConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = PinnedEdge {
        pin,
        provider: provider.clone(),
    };
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_client_cert_verifier(Arc::new(verifier))
        .with_single_cert(
            vec![CertificateDer::from_pem_slice(
                identity.certificate_pem.as_bytes(),
            )?],
            PrivateKeyDer::from_pem_slice(identity.key_pem.as_bytes())?,
        )?;
    // A resumed session would skip the pin check.
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.send_tls13_tickets = 0;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

async fn relay(runtime: Arc<Runtime>, acceptor: TlsAcceptor, tcp: TcpStream) -> Result<()> {
    // Subscribed before the handshake, so no later change of pin is missed.
    let mut pin = runtime.edge();
    pin.borrow_and_update();
    let setup = async {
        let edge = acceptor.accept(tcp).await?;
        let name = edge.get_ref().1.server_name().context("no server name")?;
        let port = runtime.upstream(name).await.context("no such route")?;
        let release = TcpStream::connect(("127.0.0.1", port)).await?;
        anyhow::Ok((edge, release))
    };
    let (mut edge, mut release) = tokio::time::timeout(SETUP_TIMEOUT, setup).await??;
    tokio::select! {
        copied = copy_bidirectional(&mut edge, &mut release) => { copied?; }
        _ = pin.changed() => {}
    }
    Ok(())
}

/// Serve until the task is dropped. Runs without the controller.
pub async fn serve(
    listener: TcpListener,
    identity: Identity,
    runtime: Arc<Runtime>,
    allowed_peers: HashSet<IpAddr>,
) -> Result<()> {
    let acceptor = TlsAcceptor::from(Arc::new(tls_config(&identity, runtime.edge())?));
    let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let (tcp, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) => {
                // Out of file descriptors and the like pass with time.
                tracing::warn!("gateway accept: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        if !allowed_peers.contains(&peer.ip().to_canonical()) {
            continue;
        }
        let Ok(permit) = connections.clone().try_acquire_owned() else {
            continue;
        };
        let (runtime, acceptor) = (runtime.clone(), acceptor.clone());
        tokio::spawn(async move {
            let _permit = permit;
            if let Err(e) = relay(runtime, acceptor, tcp).await {
                tracing::debug!(%peer, "gateway connection: {e:#}");
            }
        });
    }
}
