//! The real transport against a fake controller requiring a client certificate.
mod common;

use std::{sync::Arc, time::Duration};

use common::*;
use futures_util::{SinkExt, StreamExt};
use hoplet_agent::{
    runner::Agent,
    source::{HttpSource, Source},
    transport,
};
use hoplet_agent_protocol::*;
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rustls::{
    RootCertStore, ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    server::WebPkiClientVerifier,
};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

struct Pki {
    acceptor: TlsAcceptor,
    ca: String,
    cert: String,
    key: String,
}

fn pki() -> Pki {
    let ca_key = KeyPair::generate().unwrap();
    let mut ca_params = CertificateParams::new(Vec::new()).unwrap();
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca = ca_params.self_signed(&ca_key).unwrap();
    let issuer = Issuer::new(ca_params, ca_key);
    let leaf = |name: &str, usage| {
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::new(vec![name.to_string()]).unwrap();
        params.extended_key_usages = vec![usage];
        (params.signed_by(&key, &issuer).unwrap(), key)
    };
    let (server, server_key) = leaf("localhost", rcgen::ExtendedKeyUsagePurpose::ServerAuth);
    let (client, client_key) = leaf("m1", rcgen::ExtendedKeyUsagePurpose::ClientAuth);

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(ca.der().to_vec())).unwrap();
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .unwrap();
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![server.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(server_key.serialize_der())),
        )
        .unwrap();
    Pki {
        acceptor: TlsAcceptor::from(Arc::new(config)),
        ca: ca.pem(),
        cert: client.pem(),
        key: client_key.serialize_pem(),
    }
}

type Ws = WebSocketStream<TlsStream<TcpStream>>;

async fn accept(listener: &TcpListener, pki: &Pki) -> Ws {
    let (tcp, _) = listener.accept().await.unwrap();
    accept_async(pki.acceptor.accept(tcp).await.unwrap())
        .await
        .unwrap()
}

async fn recv(ws: &mut Ws) -> Envelope<AgentFrame> {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("a frame in time")
            .unwrap()
            .unwrap();
        if let Message::Text(text) = message {
            return decode(&text).unwrap();
        }
    }
}

async fn send(ws: &mut Ws, epoch: u64, frame: ControllerFrame) {
    ws.send(Message::text(encode(epoch, &frame).unwrap()))
        .await
        .unwrap();
}

async fn welcome(ws: &mut Ws, epoch: u64) {
    let hello = recv(ws).await;
    assert!(matches!(hello.frame, AgentFrame::Hello(ref h) if h.machine_id == "m1"));
    send(
        ws,
        epoch,
        ControllerFrame::Welcome(Welcome {
            protocol: 1,
            heartbeat_interval_ms: 200,
            log_cursors: vec![],
        }),
    )
    .await;
}

#[tokio::test]
async fn jobs_heartbeats_and_unacked_results_over_mtls() {
    let pki = pki();
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        path
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = config(dir.path(), 1);
    config.controller_url = format!(
        "https://localhost:{}",
        listener.local_addr().unwrap().port()
    );
    config.ca_file = write("ca.pem", &pki.ca);
    config.cert_file = write("cert.pem", &pki.cert);
    config.key_file = write("key.pem", &pki.key);
    let tls = transport::tls_config(&config).unwrap();
    let exec = Gated::new(1);
    let agent = Agent::open(config.clone(), exec.clone()).await.unwrap();
    let client = tokio::spawn(transport::run(agent, tls.clone()));

    let mut ws = accept(&listener, &pki).await;
    welcome(&mut ws, 7).await;
    assert!(matches!(
        recv(&mut ws).await.frame,
        AgentFrame::Inventory(_)
    ));
    // A frame from another epoch is ignored.
    send(
        &mut ws,
        6,
        ControllerFrame::Offer(offer(spec("stale", payload()))),
    )
    .await;
    send(
        &mut ws,
        7,
        ControllerFrame::Offer(offer(spec("j1", payload()))),
    )
    .await;
    let mut seen = Vec::new();
    let mut heartbeat = false;
    while !(heartbeat && seen.len() == 3) {
        let envelope = recv(&mut ws).await;
        assert_eq!(envelope.epoch, 7);
        match envelope.frame {
            AgentFrame::Heartbeat(beat) => heartbeat = beat.available_slots == config.slots,
            AgentFrame::Accept { job_id } => seen.push(format!("accept {job_id}")),
            AgentFrame::Progress { lines, .. } => seen.push(lines[0].text.clone()),
            AgentFrame::Result { job_id, .. } => {
                assert!(
                    heartbeat,
                    "the controller must see the newly free slot before the result"
                );
                seen.push(format!("result {job_id}"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(seen, ["accept j1", "building", "result j1"]);

    // Drop without acking: the result is sent again on the next connection.
    drop(ws);
    let mut ws = accept(&listener, &pki).await;
    welcome(&mut ws, 8).await;
    loop {
        if let AgentFrame::Result { job_id, .. } = recv(&mut ws).await.frame {
            assert_eq!(job_id, "j1");
            break;
        }
    }
    send(
        &mut ws,
        8,
        ControllerFrame::Ack {
            job_id: "j1".into(),
        },
    )
    .await;
    assert_eq!(exec.runs.load(std::sync::atomic::Ordering::SeqCst), 1);
    client.abort();

    // The source download uses the same identity and verifies the bytes.
    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(pki.acceptor.accept(tcp).await.unwrap());
            let mut request = String::new();
            stream.read_line(&mut request).await.unwrap();
            assert_eq!(request.trim_end(), "GET /agent/v1/jobs/j1/source HTTP/1.1");
            loop {
                let mut header = String::new();
                stream.read_line(&mut header).await.unwrap();
                if header == "\r\n" {
                    break;
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 3\r\nconnection: close\r\n\r\nabc")
                .await
                .unwrap();
            stream.shutdown().await.unwrap();
        }
    });
    let source = HttpSource::new(&config.controller_url, tls).unwrap();
    let dest = dir.path().join("source");
    let mut build = payload();
    build.archive_bytes = 3;
    build.archive_sha256 = hex::encode(Sha256::digest(b"abc"));
    source.fetch("j1", &build, &dest).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"abc");
    build.archive_sha256 = "0".repeat(64);
    assert!(source.fetch("j1", &build, &dest).await.is_err());
    server.await.unwrap();
}
