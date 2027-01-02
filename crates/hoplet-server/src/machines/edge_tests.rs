//! The edge against the real agent gateway over real TLS.

#[path = "../../../hoplet-agent/tests/runtime_common/mod.rs"]
mod runtime_common;

use std::{
    collections::HashMap,
    net::SocketAddr,
    path::Path,
    sync::{Arc, Mutex},
};

use hoplet_agent::runtime::{Runtime, gateway};
use hoplet_agent_protocol::*;
use runtime_common::*;
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;

use super::*;
use crate::{
    proxy::{CaddyOptions, Proxy, Route, RouteTarget, sync},
    state::AppState,
};

/// A client certificate written as the operator would configure it.
fn client_files(dir: &Path, name: &str) -> (EdgeFiles, String) {
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(vec!["edge".to_string()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let files = EdgeFiles {
        certificate: dir.join(format!("{name}.crt")),
        key: dir.join(format!("{name}.key")),
    };
    std::fs::write(&files.certificate, cert.pem()).unwrap();
    std::fs::write(&files.key, key.serialize_pem()).unwrap();
    (files, hex::encode(Sha256::digest(cert.der())))
}

/// Stands in for the container.
async fn release() -> u16 {
    use axum::{Router, http::HeaderMap, http::StatusCode, routing::get};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let router = Router::new()
        .route(
            "/health",
            get(|headers: HeaderMap| async move { headers["host"].to_str().unwrap().to_owned() }),
        )
        .route("/bad", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    port
}

struct Remote {
    _dir: tempfile::TempDir,
    _runtime: Arc<Runtime>,
    advert: GatewayAdvert,
    files: EdgeFiles,
    name: String,
}

async fn remote() -> Remote {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    *engine.port.lock().unwrap() = Some(release().await);
    let runtime = open(dir.path(), engine);
    let t = || target("rel-1", 1);
    run(&runtime, prepare("rel-1", 1)).await.unwrap();
    run(&runtime, RuntimeAction::Start { target: t() })
        .await
        .unwrap();
    run(&runtime, RuntimeAction::Expose { target: t() })
        .await
        .unwrap();
    let (files, pin) = client_files(dir.path(), "edge");
    runtime.set_edge(Some(pin)).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address: SocketAddr = listener.local_addr().unwrap();
    let identity = gateway::Identity::load_or_create(dir.path()).unwrap();
    let advert = GatewayAdvert {
        address: address.to_string(),
        certificate_pem: identity.certificate_pem.clone(),
    };
    tokio::spawn(gateway::serve(
        listener,
        identity,
        runtime.clone(),
        ["127.0.0.1".parse().unwrap()].into(),
    ));
    Remote {
        _dir: dir,
        _runtime: runtime,
        advert,
        files,
        name: route_name("svc", "rel-1"),
    }
}

/// A controller that has approved `advert` for machine `m1`.
async fn controller(advert: &GatewayAdvert, files: &EdgeFiles) -> (tempfile::TempDir, AppState) {
    let (dir, state, _) = crate::state::test_support::test_state().await;
    sqlx::raw_sql(
        "INSERT INTO servers (id, org_id, name, kind) VALUES ('m1', 'org', 'prod', 'remote');
         INSERT INTO machine_state (org_id, server_id, lifecycle, can_run)
             VALUES ('org', 'm1', 'ready', 1);
         INSERT INTO machine_grants (org_id, server_id, project_id)
             VALUES ('org', 'm1', 'project');",
    )
    .execute(&state.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO machine_gateways (org_id, server_id, address, certificate_pem,
             certificate_sha256, approved_address, approved_sha256)
         VALUES ('org', 'm1', ?1, ?2, 'pin', ?1, 'pin')",
    )
    .bind(&advert.address)
    .bind(&advert.certificate_pem)
    .execute(&state.db)
    .await
    .unwrap();
    state
        .caches
        .machines
        .runtime
        .edge
        .set(Some(files.clone()))
        .unwrap();
    runtime_session::load_gateways(&state).await.unwrap();
    (dir, state)
}

#[tokio::test]
async fn machines_edge_probe_needs_a_reachable_release_and_both_pins() {
    let r = remote().await;
    let (_dir, state) = controller(&r.advert, &r.files).await;
    // No agent is connected to this controller: the approved gateway is enough.
    probe(&state, "m1", &r.name, "/health").await.unwrap();
    // A newly failing release must not receive traffic.
    assert!(probe(&state, "m1", &r.name, "/bad").await.is_err());
    probe(&state, "m1", &r.name, "/missing").await.unwrap();
    let unknown = route_name("svc", "rel-2");
    assert!(probe(&state, "m1", &unknown, "/health").await.is_err());
    assert!(probe(&state, "m2", &r.name, "/health").await.is_err());
    // A path cannot redirect the request elsewhere.
    assert!(
        probe(&state, "m1", &r.name, "@127.0.0.1/health")
            .await
            .is_err()
    );

    let (intruder, _) = client_files(r._dir.path(), "intruder");
    let target = upstream(&r.advert, &intruder, &r.name).unwrap();
    assert!(request(&target, "/health").await.is_err());

    let elsewhere = tempfile::tempdir().unwrap();
    let wrong = GatewayAdvert {
        certificate_pem: gateway::Identity::load_or_create(elsewhere.path())
            .unwrap()
            .certificate_pem,
        ..r.advert.clone()
    };
    let target = upstream(&wrong, &r.files, &r.name).unwrap();
    assert!(request(&target, "/health").await.is_err());
}

#[tokio::test]
async fn machines_edge_accepts_only_private_addresses_names_and_matching_keys() {
    let r = remote().await;
    for address in [
        "8.8.8.8:7443",
        "gateway.example.test:7443",
        "0.0.0.0:7443",
        "10.0.0.5:0",
    ] {
        let advert = GatewayAdvert {
            address: address.into(),
            ..r.advert.clone()
        };
        assert!(upstream(&advert, &r.files, &r.name).is_err(), "{address}");
    }
    for address in ["10.0.0.5:7443", "100.64.1.2:7443", "[fd00::1]:7443"] {
        let advert = GatewayAdvert {
            address: address.into(),
            ..r.advert.clone()
        };
        upstream(&advert, &r.files, &r.name).unwrap();
    }
    for name in [
        "example.test",
        "{env.X}.gateway.hoplet.internal",
        "gateway.hoplet.internal",
    ] {
        assert!(upstream(&r.advert, &r.files, name).is_err(), "{name}");
    }
    let (other, _) = client_files(r._dir.path(), "other");
    let mismatched = EdgeFiles {
        key: other.key,
        ..r.files.clone()
    };
    assert!(upstream(&r.advert, &mismatched, &r.name).is_err());
}

#[derive(Default)]
struct Captured(Mutex<Vec<Route>>);

#[async_trait::async_trait]
impl Proxy for Captured {
    async fn ready(&self) -> bool {
        true
    }
    async fn apply(
        &self,
        routes: &[Route],
        _: Option<&hoplet_api::DashboardDomain>,
        _: &[String],
    ) -> anyhow::Result<()> {
        *self.0.lock().unwrap() = routes.to_vec();
        Ok(())
    }
    fn ports(&self) -> (u16, u16) {
        (80, 443)
    }
}

fn caddy_options(http: u16, https: u16, admin: u16) -> CaddyOptions {
    CaddyOptions {
        admin: format!("http://127.0.0.1:{admin}").parse().unwrap(),
        http_port: http,
        https_port: https,
        dashboard_port: None,
        dashboard_access: None,
        internal_port: None,
        access_log_addr: None,
        wake_secret: None,
    }
}

/// Only an active remote release serves, from the approved gateway, while local
/// apps keep their own routes.
#[tokio::test]
async fn machines_active_remote_releases_route_through_the_gateway() {
    let r = remote().await;
    let advert = GatewayAdvert {
        address: "10.0.0.5:7443".into(),
        ..r.advert.clone()
    };
    let (_dir, mut state) = controller(&advert, &r.files).await;
    let routes = Arc::new(Captured::default());
    state.proxy = routes.clone();
    sqlx::raw_sql(
        "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, status, webhook_secret)
         VALUES ('far', 'org', 'project', 'Far', 'far', 'local', 'running', ''),
                ('near', 'org', 'project', 'Near', 'near', 'local', 'running', '');
         INSERT INTO deployments (id, org_id, app_id, status, host_port)
         VALUES ('old', 'org', 'far', 'running', 4100),
                ('new', 'org', 'far', 'deploying', NULL),
                ('here', 'org', 'near', 'running', 4200);
         UPDATE apps SET current_deployment_id = 'old' WHERE id = 'far';
         UPDATE apps SET current_deployment_id = 'here' WHERE id = 'near';
         INSERT INTO domains (id, org_id, app_id, host, tls_mode, path)
         VALUES ('d1', 'org', 'far', 'far.example.test', 'auto', '/'),
                ('d2', 'org', 'near', 'near.example.test', 'auto', '/');
         INSERT INTO app_run_placement (app_id, server_id, generation) VALUES ('far', 'm1', 1);",
    )
    .execute(&state.db)
    .await
    .unwrap();
    let name = route_name("far", "new");
    sqlx::query(
        "INSERT INTO machine_releases
             (deployment_id, app_id, server_id, generation, image_ref, route_name, state)
         VALUES ('new', 'far', 'm1', 1, 'registry/far@sha256:0', ?, 'preparing')",
    )
    .bind(&name)
    .execute(&state.db)
    .await
    .unwrap();
    let targets = || {
        routes
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|r| (r.host.clone(), r.target.clone().unwrap()))
            .collect::<HashMap<_, _>>()
    };
    let near = RouteTarget::Upstream(4200);

    // Not active yet: the old local release keeps serving.
    sync(&state).await.unwrap();
    assert_eq!(targets()["far.example.test"], RouteTarget::Upstream(4100));

    sqlx::query("UPDATE machine_releases SET state = 'active'")
        .execute(&state.db)
        .await
        .unwrap();
    sync(&state).await.unwrap();
    let RouteTarget::Gateway(target) = targets()["far.example.test"].clone() else {
        panic!("not routed to the gateway: {:?}", targets());
    };
    assert_eq!(target.server_name, name);
    assert_eq!(targets()["near.example.test"], near);
    assert_eq!(state.caches.proxy_sync_status().applied_routes["far"], 1);

    let config = crate::proxy::caddy_config_with_blocked(
        &caddy_options(80, 443, 2019),
        &routes.0.lock().unwrap(),
        None,
        &[],
    )
    .to_string();
    for expected in [
        r#""dial":"10.0.0.5:7443""#,
        r#""provider":"inline""#,
        "edge.crt",
        "edge.key",
        "{http.request.hostport}",
        "127.0.0.1:4200",
    ] {
        assert!(config.contains(expected), "{expected}: {config}");
    }
    assert!(!config.contains("insecure_skip_verify"));

    // A redeploy in progress does not take the active release down.
    sqlx::query(
        "UPDATE apps SET status = 'deploying', current_deployment_id = 'new' WHERE id = 'far'",
    )
    .execute(&state.db)
    .await
    .unwrap();
    sync(&state).await.unwrap();
    assert!(matches!(
        targets()["far.example.test"],
        RouteTarget::Gateway(_)
    ));

    // A withdrawn gateway gets no traffic, and no stale local release does.
    runtime_session::withdraw(&state, "org", "m1")
        .await
        .unwrap();
    assert!(!targets().contains_key("far.example.test"));
    assert_eq!(targets()["near.example.test"], near);

    let endpoint = runtime_session::binding(&state, "org", "m1")
        .await
        .unwrap()
        .advertised
        .unwrap();
    runtime_session::approve(&state, "org", "m1", &endpoint, "user")
        .await
        .unwrap();
    assert!(matches!(
        targets()["far.example.test"],
        RouteTarget::Gateway(_)
    ));
    assert_eq!(targets()["near.example.test"], near);
}

/// `cargo test -p hoplet-server real_caddy -- --ignored` with Docker.
#[tokio::test]
#[ignore = "needs Docker"]
async fn machines_edge_real_caddy_forwards_through_the_gateway() {
    let r = remote().await;
    let port = || {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    };
    let (http, admin) = (port(), port());
    let opts = caddy_options(http, port(), admin);
    let route = Route {
        host: "remote.example.test".into(),
        tls: hoplet_api::TlsMode::Off,
        upstream_port: 0,
        access: hoplet_api::Access::Public,
        port: None,
        path: "/".into(),
        strip_path: false,
        internal_path: None,
        target: Some(RouteTarget::Gateway(Box::new(
            upstream(&r.advert, &r.files, &r.name).unwrap(),
        ))),
        on_demand_tls: false,
    };
    let dir = r._dir.path();
    let config = crate::proxy::caddy_config_with_blocked(&opts, &[route], None, &[]);
    std::fs::write(dir.join("caddy.json"), config.to_string()).unwrap();
    let name = format!("hoplet-edge-test-{http}");
    let mount = format!("{0}:{0}:ro", dir.display());
    let config_path = dir.join("caddy.json");
    let started = std::process::Command::new("docker")
        .args([
            "run",
            "-d",
            "--rm",
            "--network",
            "host",
            "--name",
            &name,
            "-v",
            &mount,
        ])
        .args([
            "docker.io/library/caddy:2-alpine",
            "caddy",
            "run",
            "--config",
        ])
        .arg(&config_path)
        .status()
        .unwrap();
    assert!(started.success());

    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{http}/health");
    let mut answer = String::new();
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        if let Ok(res) = client
            .get(&url)
            .header("host", "remote.example.test")
            .send()
            .await
        {
            answer = format!("{} {}", res.status(), res.text().await.unwrap_or_default());
            break;
        }
    }
    let logs = std::process::Command::new("docker")
        .args(["logs", &name])
        .output()
        .unwrap();
    let _ = std::process::Command::new("docker")
        .args(["rm", "-f", &name])
        .status();
    // The app still sees the public host name.
    assert_eq!(
        answer,
        "200 OK remote.example.test",
        "{}",
        String::from_utf8_lossy(&logs.stderr)
    );
}
