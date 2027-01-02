//! The private ingress gateway over real TLS.
mod runtime_common;

use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use hoplet_agent::runtime::{Runtime, gateway};
use hoplet_agent_protocol::*;
use runtime_common::*;
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, pem::PemObject},
};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::TlsConnector;

#[derive(Clone)]
struct Client {
    cert: Vec<u8>,
    key: Vec<u8>,
}

fn client() -> Client {
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(vec!["edge".to_string()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    Client {
        cert: cert.der().to_vec(),
        key: key.serialize_der(),
    }
}

impl Client {
    fn pin(&self) -> String {
        hex::encode(Sha256::digest(&self.cert))
    }
}

/// Echoes every byte, standing in for the container.
async fn echo() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (mut r, mut w) = s.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

async fn serve(runtime: Arc<Runtime>, dir: &Path, peers: &[&str]) -> (SocketAddr, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let identity = gateway::Identity::load_or_create(dir).unwrap();
    let pem = identity.certificate_pem.clone();
    let peers = peers.iter().map(|p| p.parse().unwrap()).collect();
    tokio::spawn(gateway::serve(listener, identity, runtime, peers));
    (address, pem)
}

/// Send `ping` through the gateway and read it back.
async fn ping(
    address: SocketAddr,
    server_pem: &str,
    client: Option<&Client>,
    name: &str,
) -> Result<()> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(server_pem.as_bytes())?)?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots);
    let config = match client {
        Some(c) => builder.with_client_auth_cert(
            vec![CertificateDer::from(c.cert.clone())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(c.key.clone())),
        )?,
        None => builder.with_no_client_auth(),
    };
    let tcp = TcpStream::connect(address).await?;
    let attempt = async {
        let mut tls = TlsConnector::from(Arc::new(config))
            .connect(ServerName::try_from(name.to_string())?, tcp)
            .await?;
        tls.write_all(b"ping").await?;
        let mut back = [0; 4];
        tls.read_exact(&mut back).await?;
        anyhow::ensure!(&back == b"ping");
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(5), attempt)
        .await
        .context("timed out")?
}

async fn exposed_release(dir: &Path) -> (Arc<Runtime>, Arc<FakeEngine>) {
    let engine = Arc::new(FakeEngine::default());
    *engine.port.lock().unwrap() = Some(echo().await);
    let runtime = open(dir, engine.clone());
    let t = || target("rel-1", 1);
    run(&runtime, prepare("rel-1", 1)).await.unwrap();
    run(&runtime, RuntimeAction::Start { target: t() })
        .await
        .unwrap();
    run(&runtime, RuntimeAction::Expose { target: t() })
        .await
        .unwrap();
    (runtime, engine)
}

#[tokio::test]
async fn machines_remote_route_admits_only_the_pinned_edge() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) = exposed_release(dir.path()).await;
    let (edge, intruder) = (client(), client());
    let (address, pem) = serve(runtime.clone(), dir.path(), &["127.0.0.1"]).await;
    let name = route_name("svc", "rel-1");

    // Closed until the controller names the edge.
    assert!(ping(address, &pem, Some(&edge), &name).await.is_err());
    runtime.set_edge(Some(edge.pin())).unwrap();
    ping(address, &pem, Some(&edge), &name).await.unwrap();

    assert!(ping(address, &pem, None, &name).await.is_err());
    assert!(ping(address, &pem, Some(&intruder), &name).await.is_err());
    let unknown = route_name("svc", "rel-2");
    assert!(ping(address, &pem, Some(&edge), &unknown).await.is_err());

    // A new pin shuts the old edge out.
    runtime.set_edge(Some(intruder.pin())).unwrap();
    assert!(ping(address, &pem, Some(&edge), &name).await.is_err());
    ping(address, &pem, Some(&intruder), &name).await.unwrap();
}

#[tokio::test]
async fn other_hosts_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) = exposed_release(dir.path()).await;
    let edge = client();
    runtime.set_edge(Some(edge.pin())).unwrap();
    let (address, pem) = serve(runtime, dir.path(), &["10.9.9.9"]).await;
    let name = route_name("svc", "rel-1");
    assert!(ping(address, &pem, Some(&edge), &name).await.is_err());
}

#[tokio::test]
async fn routes_survive_an_agent_restart_and_end_with_unexpose() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, engine) = exposed_release(dir.path()).await;
    let edge = client();
    runtime.set_edge(Some(edge.pin())).unwrap();
    let first = gateway::Identity::load_or_create(dir.path())
        .unwrap()
        .certificate_pem;
    drop(runtime);

    // No controller involved.
    let runtime = open(dir.path(), engine.clone());
    let (address, pem) = serve(runtime.clone(), dir.path(), &["127.0.0.1"]).await;
    assert_eq!(pem, first);
    let name = route_name("svc", "rel-1");
    ping(address, &pem, Some(&edge), &name).await.unwrap();

    let t = || target("rel-1", 1);
    run(&runtime, RuntimeAction::Stop { target: t() })
        .await
        .unwrap();
    assert!(ping(address, &pem, Some(&edge), &name).await.is_err());
    run(&runtime, RuntimeAction::Start { target: t() })
        .await
        .unwrap();
    ping(address, &pem, Some(&edge), &name).await.unwrap();
    run(&runtime, RuntimeAction::Unexpose { target: t() })
        .await
        .unwrap();
    assert!(ping(address, &pem, Some(&edge), &name).await.is_err());
}
