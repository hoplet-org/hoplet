//! Enrollment and sessions over a real TLS listener with real agents.

use std::{path::Path, sync::Arc, time::Duration};

use async_trait::async_trait;
use hoplet_agent::{
    config::Config,
    identity,
    runner::{Agent, Executor, JobError, LogSink},
    source::{HttpSource, Source},
    transport,
};
use hoplet_agent_protocol::*;
use hoplet_api::{MachineConnectivity, MachineLifecycle, MachineRole};
use sha2::Digest;
use tokio::task::JoinHandle;

use super::{enrollment, *};
use crate::state::test_support::{TOKEN, serve, test_state};

struct NoBuilds;

#[async_trait]
impl Executor for NoBuilds {
    async fn execute(
        &self,
        _: &JobSpec,
        _: Option<RegistryCredential>,
        _: &LogSink,
    ) -> Result<Artifact, JobError> {
        Err(JobError::new(FailureCode::Build, "no builds in this test"))
    }

    async fn engine(&self) -> Option<String> {
        Some("test 1".into())
    }
}

async fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

async fn controller() -> (tempfile::TempDir, AppState, String, JoinHandle<()>) {
    let (dir, state, _) = test_state().await;
    let port = free_port().await;
    let url = format!("https://127.0.0.1:{port}");
    let (_, task) = listen(
        state.clone(),
        format!("127.0.0.1:{port}").parse().unwrap(),
        &url,
    )
    .await
    .unwrap();
    (dir, state, url, task)
}

async fn invite(state: &AppState, name: &str) -> (String, String) {
    let id = create(state, "org", name, &[MachineRole::Build])
        .await
        .unwrap();
    (id.clone(), invitation_for(state, &id).await)
}

async fn invitation_for(state: &AppState, id: &str) -> String {
    let endpoint = state.caches.machines.endpoint().unwrap();
    enrollment::invite(state, &endpoint.ca, "org", id, "owner")
        .await
        .unwrap()
        .0
}

async fn join(url: &str, invitation: &str, dir: &Path) -> anyhow::Result<Config> {
    identity::join(url, invitation, &dir.join("agent.json"), &dir.join("state")).await
}

async fn run(config: Config) -> JoinHandle<()> {
    let tls = transport::tls_config(&config).unwrap();
    let agent = Agent::open(config, Arc::new(NoBuilds)).await.unwrap();
    tokio::spawn(async move {
        let _ = transport::run(agent, tls).await;
    })
}

async fn wait_for(state: &AppState, id: &str, connectivity: MachineConnectivity) {
    for _ in 0..200 {
        if get(state, "org", id).await.unwrap().connectivity == connectivity {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("machine never became {connectivity:?}");
}

/// A client with the machine's own TLS identity, trusting the machine CA.
fn client(config: &Config) -> reqwest::Client {
    let tls = transport::tls_config(config).unwrap();
    reqwest::Client::builder()
        .use_preconfigured_tls((*tls).clone())
        .build()
        .unwrap()
}

/// The HTTP status of the source route, or `None` when TLS failed.
async fn source_status(client: &reqwest::Client, config: &Config) -> Option<u16> {
    let url = format!("{}{}", config.controller_url, source_path("job-1"));
    client
        .get(url)
        .send()
        .await
        .ok()
        .map(|r| r.status().as_u16())
}

async fn audit_rows(state: &AppState) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT action, COALESCE(detail, '') FROM audit_log WHERE action LIKE 'machine.%' ORDER BY id",
    )
    .fetch_all(&state.db)
    .await
    .unwrap()
}

fn csr() -> String {
    let key = rcgen::KeyPair::generate().unwrap();
    let mut params = rcgen::CertificateParams::default();
    params.is_ca = rcgen::IsCa::NoCa;
    params.serialize_request(&key).unwrap().pem().unwrap()
}

#[tokio::test]
async fn machines_enrollment_has_exactly_one_winner() {
    let (_dir, state, _url, _task) = controller().await;
    let (_, invitation) = invite(&state, "build-1").await;
    let secret = Invitation::parse(&invitation).unwrap().secret;
    let endpoint = state.caches.machines.endpoint().unwrap();

    let attempts = (0..8).map(|_| {
        let (state, endpoint, secret) = (state.clone(), endpoint.clone(), secret.clone());
        tokio::spawn(async move {
            enrollment::redeem(&state, &endpoint.ca, &secret, &csr(), None)
                .await
                .is_ok()
        })
    });
    let mut wins = 0;
    for attempt in attempts.collect::<Vec<_>>() {
        wins += u32::from(attempt.await.unwrap());
    }
    assert_eq!(wins, 1);

    let rows = audit_rows(&state).await;
    assert_eq!(rows.iter().filter(|r| r.0 == "machine.enroll").count(), 1);
    assert_eq!(
        rows.iter()
            .filter(|r| r.0 == "machine.enroll_refused" && r.1 == "already used")
            .count(),
        7
    );
    let dump: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(actor,'') || COALESCE(target,'') || COALESCE(detail,'') FROM audit_log
         UNION ALL SELECT token_hash FROM machine_invitations",
    )
    .fetch_all(&state.db)
    .await
    .unwrap();
    assert!(dump.iter().all(|row| !row.contains(&secret)));
}

#[tokio::test]
async fn machines_enrollment_expires_and_is_refused_after_revocation() {
    let (_dir, state, url, _task) = controller().await;
    let agent_dir = tempfile::tempdir().unwrap();

    let (id, expired) = invite(&state, "build-1").await;
    sqlx::query("UPDATE machine_invitations SET expires_at = 0")
        .execute(&state.db)
        .await
        .unwrap();
    assert!(join(&url, &expired, agent_dir.path()).await.is_err());
    assert_eq!(audit_rows(&state).await.last().unwrap().1, "expired");

    let invitation = invitation_for(&state, &id).await;
    revoke(&state, "org", &id).await.unwrap();
    assert!(join(&url, &invitation, agent_dir.path()).await.is_err());
    let endpoint = state.caches.machines.endpoint().unwrap();
    assert!(
        enrollment::invite(&state, &endpoint.ca, "org", &id, "owner")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn machines_enrollment_checks_the_controller_before_sending_the_secret() {
    let (_dir, state, url, _task) = controller().await;
    let agent_dir = tempfile::tempdir().unwrap();
    let (_, invitation) = invite(&state, "build-1").await;
    let mut wrong = Invitation::parse(&invitation).unwrap();
    wrong.ca_sha256 = "0".repeat(64);

    let error = join(&url, &wrong.encode(), agent_dir.path())
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("not the controller"),
        "{error:#}"
    );
    assert!(!agent_dir.path().join("state/identity/key.pem").exists());
    // The invitation was never sent, so it still works.
    join(&url, &invitation, agent_dir.path()).await.unwrap();
}

#[tokio::test]
async fn machines_sessions_drain_and_revoke() {
    let (_dir, state, url, _task) = controller().await;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first_id, first) = invite(&state, "build-1").await;
    let (second_id, second) = invite(&state, "build-2").await;
    assert_eq!(
        get(&state, "org", &first_id).await.unwrap().lifecycle,
        MachineLifecycle::Pending
    );
    let first = join(&url, &first, one.path()).await.unwrap();
    let second = join(&url, &second, two.path()).await.unwrap();
    assert_eq!(first.machine_id, first_id);
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&first.key_file)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
    let _first = run(first.clone()).await;
    let _second = run(second.clone()).await;
    wait_for(&state, &first_id, MachineConnectivity::Ready).await;
    wait_for(&state, &second_id, MachineConnectivity::Ready).await;
    let machine = get(&state, "org", &first_id).await.unwrap();
    assert_eq!(machine.engine.as_deref(), Some("test 1"));
    assert_eq!(machine.protocol, Some(PROTOCOL_MAJOR));
    assert!(
        state
            .caches
            .machines
            .schedulable(&first_id, Capability::Build)
    );

    set_draining(&state, "org", &first_id, true).await.unwrap();
    assert!(
        !state
            .caches
            .machines
            .schedulable(&first_id, Capability::Build)
    );
    set_draining(&state, "org", &first_id, false).await.unwrap();
    assert!(
        state
            .caches
            .machines
            .schedulable(&first_id, Capability::Build)
    );

    // Authorized, but no such job: 404. A user credential on top: refused.
    let http = client(&first);
    assert_eq!(source_status(&http, &first).await, Some(404));
    let with_token = http
        .get(format!("{}{}", url, source_path("job-1")))
        .bearer_auth(TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(with_token.status(), 401);
    // Trusting the CA without a client certificate gets nothing but join.
    let ca = reqwest::Certificate::from_pem(&std::fs::read(&first.ca_file).unwrap()).unwrap();
    let anonymous = reqwest::Client::builder()
        .tls_certs_only([ca])
        .build()
        .unwrap();
    assert_eq!(source_status(&anonymous, &first).await, Some(401));
    // The dashboard and API are not on this listener.
    let api = anonymous.get(format!("{url}/api/v1/meta")).send().await;
    assert_eq!(api.unwrap().status(), 404);

    revoke(&state, "org", &first_id).await.unwrap();
    wait_for(&state, &first_id, MachineConnectivity::Offline).await;
    assert_eq!(source_status(&client(&first), &first).await, Some(401));
    // The agent keeps retrying and is never let back in.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let machine = get(&state, "org", &first_id).await.unwrap();
    assert_eq!(machine.lifecycle, MachineLifecycle::Revoked);
    assert_eq!(machine.connectivity, MachineConnectivity::Offline);
    assert_eq!(
        get(&state, "org", &second_id).await.unwrap().connectivity,
        MachineConnectivity::Ready
    );
}

#[tokio::test]
async fn machines_rotation_survives_a_controller_restart() {
    let (_dir, state, url, task) = controller().await;
    let agent_dir = tempfile::tempdir().unwrap();
    let (id, invitation) = invite(&state, "build-1").await;
    let config = join(&url, &invitation, agent_dir.path()).await.unwrap();
    assert!(!identity::renewal_due(&config, identity::RENEW_BEFORE));
    assert!(identity::renewal_due(
        &config,
        Duration::from_secs(40 * 24 * 60 * 60)
    ));
    let old = std::fs::read(&config.cert_file).unwrap();

    // Restart: a new process state over the same data directory and database.
    task.abort();
    let _ = task.await;
    let mut restarted = state.clone();
    restarted.caches = Default::default();
    let addr = url.strip_prefix("https://").unwrap().parse().unwrap();
    listen(restarted.clone(), addr, &url).await.unwrap();

    let tls = transport::tls_config(&config).unwrap();
    identity::renew(&config, &tls).await.unwrap();
    assert_ne!(std::fs::read(&config.cert_file).unwrap(), old);
    // A lost renewal response leaves the previous certificate usable.
    let previous_dir = tempfile::tempdir().unwrap();
    let previous = Config {
        cert_file: previous_dir.path().join("cert.pem"),
        ..config.clone()
    };
    std::fs::write(&previous.cert_file, &old).unwrap();
    assert_eq!(
        source_status(&client(&previous), &previous).await,
        Some(404)
    );

    // Once the new one is used, the old one is retired.
    let _agent = run(config).await;
    wait_for(&restarted, &id, MachineConnectivity::Ready).await;
    assert_eq!(
        source_status(&client(&previous), &previous).await,
        Some(401)
    );
}

#[tokio::test]
async fn machines_reenrollment_replaces_the_identity() {
    let (_dir, state, url, _task) = controller().await;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (id, invitation) = invite(&state, "build-1").await;
    let lost = join(&url, &invitation, one.path()).await.unwrap();
    let fresh = join(&url, &invitation_for(&state, &id).await, two.path())
        .await
        .unwrap();
    assert_eq!(source_status(&client(&lost), &lost).await, Some(401));
    assert_eq!(source_status(&client(&fresh), &fresh).await, Some(404));
}

#[tokio::test]
async fn machines_api_requires_an_interactive_owner() {
    let (_dir, state, _url, _task) = controller().await;
    for (token, role, kind) in [("ci", "owner", "api"), ("dev", "developer", "device")] {
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES (?, 'org', 'owner', ?, ?, 'hoplet_test', ?, ?)",
        )
        .bind(token)
        .bind(token)
        .bind(crate::crypto::hash_token(&format!("hoplet_{token}")))
        .bind(role)
        .bind(kind)
        .execute(&state.db)
        .await
        .unwrap();
    }
    let (base, _server) = serve(crate::routes::app(state.clone())).await;
    let http = reqwest::Client::new();
    let create = |token: &str| {
        http.post(format!("{base}/api/v1/machines"))
            .bearer_auth(token)
            .json(&serde_json::json!({"name": "build-1"}))
            .send()
    };
    assert_eq!(create("hoplet_ci").await.unwrap().status(), 403);
    assert_eq!(create("hoplet_dev").await.unwrap().status(), 403);
    let created = create(TOKEN).await.unwrap();
    assert_eq!(created.status(), 201);
    let created: hoplet_api::MachineInvitation = created.json().await.unwrap();
    assert!(Invitation::parse(&created.invitation).is_some());

    let revoke = format!("{base}/api/v1/machines/{}/revoke", created.machine.id);
    let denied = http.post(&revoke).bearer_auth("hoplet_ci").send().await;
    assert_eq!(denied.unwrap().status(), 403);
    let done = http.post(&revoke).bearer_auth(TOKEN).send().await.unwrap();
    assert_eq!(done.status(), 200);
    let rows = audit_rows(&state).await;
    assert!(rows.iter().any(|r| r.0 == "machine.create"));
    assert!(rows.iter().any(|r| r.0 == "machine.revoke"));
}

/// Downloads the source like the real builder, then reports a failed build.
struct Fetches(Arc<std::sync::OnceLock<HttpSource>>);

#[async_trait]
impl Executor for Fetches {
    async fn execute(
        &self,
        job: &JobSpec,
        _: Option<RegistryCredential>,
        log: &LogSink,
    ) -> Result<Artifact, JobError> {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("source");
        let source = self.0.get().unwrap();
        source.fetch(&job.job_id, &job.build, &dest).await?;
        log.line(LogStream::Build, "fetched");
        Err(JobError::new(FailureCode::Build, "stop here"))
    }

    async fn engine(&self) -> Option<String> {
        Some("test 1".into())
    }
}

#[tokio::test]
async fn machines_job_runs_through_the_session() {
    let (dir, state, url, _task) = controller().await;
    let agent_dir = tempfile::tempdir().unwrap();
    let (id, invitation) = invite(&state, "build-1").await;
    let config = join(&url, &invitation, agent_dir.path()).await.unwrap();
    sqlx::query(
        "INSERT INTO machine_grants (org_id, server_id, project_id) VALUES ('org', ?, 'project')",
    )
    .bind(&id)
    .execute(&state.db)
    .await
    .unwrap();

    let tls = transport::tls_config(&config).unwrap();
    let source = Arc::new(std::sync::OnceLock::new());
    let _ = source.set(HttpSource::new(&config.controller_url, tls.clone()).unwrap());
    let agent = Agent::open(config, Arc::new(Fetches(source)))
        .await
        .unwrap();
    let _agent = tokio::spawn(async move {
        let _ = transport::run(agent, tls).await;
    });
    wait_for(&state, &id, MachineConnectivity::Ready).await;

    let archive = dir.path().join("source.tar.zst");
    std::fs::write(&archive, b"archive").unwrap();
    let job = jobs::enqueue(
        &state.db,
        jobs::NewJob {
            machine_id: id,
            deployment_id: "deployment-1".into(),
            generation: 1,
            build: BuildPayload {
                project_id: "project".into(),
                source_commit: "1234567".into(),
                archive_sha256: hex::encode(sha2::Sha256::digest(b"archive")),
                archive_bytes: 7,
                dockerfile: "Dockerfile".into(),
                build_args: Default::default(),
                platform: "linux/amd64".into(),
                repository: "localhost:5000/app".into(),
                limits: BuildLimits {
                    memory_mb: 512,
                    cpu_millis: 1000,
                    timeout_ms: 60_000,
                    max_source_bytes: 1024,
                },
            },
            source: archive,
            deadline: Duration::from_secs(60),
        },
    )
    .await
    .unwrap();

    let result = tokio::time::timeout(Duration::from_secs(30), jobs::wait(&state.db, &job))
        .await
        .expect("a result")
        .unwrap();
    assert!(
        matches!(&result, JobResult::Failed { code: FailureCode::Build, message } if message == "stop here"),
        "{result:?}"
    );
    let (gap, lines) = jobs::logs(&state.db, &job, 0).await.unwrap();
    assert!(!gap);
    assert!(lines.iter().any(|l| l.text == "fetched"));
}

#[tokio::test]
async fn machine_placement_never_falls_back_on_unconfigured_server() {
    let (_dir, state, _) = test_state().await;
    let (base, server) = serve(crate::routes::app(state.clone())).await;
    let http = reqwest::Client::new();
    for (placement, message) in [
        ("run = \"prod\"", "remote hosting"),
        ("build = \"builder\"", "agent listener"),
    ] {
        let toml = format!(
            r#"version = 2
[project]
name = "Demo"
[services.api]
git.url = "https://github.com/example/api.git"
build_type = "dockerfile"
[services.api.placement]
{placement}
"#
        );
        let response = http
            .post(format!("{base}/api/v1/projects/project/spec/plan"))
            .bearer_auth(TOKEN)
            .json(&serde_json::json!({"toml":toml}))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body = response.text().await.unwrap();
        assert_eq!(status.as_u16(), 409, "{body}");
        assert!(body.contains(message), "{body}");
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM spec_plans")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    server.abort();
}

#[path = "../../../hoplet-agent/tests/runtime_common/mod.rs"]
mod runtime_common;

mod runtime {
    use hoplet_agent::runtime::{Runtime, stream};
    use hoplet_api::{GatewayEndpoint, GatewayStatus};

    use super::{runtime_common::*, *};
    use crate::machines::runtime_session::{
        self, EdgeFiles, Refused, approve, binding, execute, gateway, ready, withdraw,
    };

    /// A self-signed certificate: PEM, key PEM and fingerprint.
    fn identity() -> (String, String, String) {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec!["edge".to_string()])
            .unwrap()
            .self_signed(&key)
            .unwrap();
        (
            cert.pem(),
            key.serialize_pem(),
            enrollment::fingerprint(cert.der()),
        )
    }

    fn edge_files(dir: &Path) -> (EdgeFiles, String) {
        let (cert, key, sha256) = identity();
        let files = EdgeFiles {
            certificate: dir.join("edge.pem"),
            key: dir.join("edge.key"),
        };
        std::fs::write(&files.certificate, cert).unwrap();
        std::fs::write(&files.key, key).unwrap();
        (files, sha256)
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        agent_dir: tempfile::TempDir,
        state: AppState,
        url: String,
        controller: JoinHandle<()>,
        edge: EdgeFiles,
        edge_sha256: String,
    }

    async fn fixture() -> Fixture {
        let (dir, state, _) = test_state().await;
        let (edge, edge_sha256) = edge_files(dir.path());
        state
            .caches
            .machines
            .runtime
            .edge
            .set(Some(edge.clone()))
            .unwrap();
        let port = free_port().await;
        let url = format!("https://127.0.0.1:{port}");
        let addr = format!("127.0.0.1:{port}").parse().unwrap();
        let (_, controller) = listen(state.clone(), addr, &url).await.unwrap();
        Fixture {
            _dir: dir,
            agent_dir: tempfile::tempdir().unwrap(),
            state,
            url,
            controller,
            edge,
            edge_sha256,
        }
    }

    async fn enrolled(f: &Fixture, roles: &[MachineRole]) -> (String, Config) {
        let id = create(&f.state, "org", "prod", roles).await.unwrap();
        let invitation = invitation_for(&f.state, &id).await;
        let config = join(&f.url, &invitation, f.agent_dir.path()).await.unwrap();
        (id, config)
    }

    fn agent_runtime(id: &str, config: &Config, engine: Arc<FakeEngine>) -> Arc<Runtime> {
        Runtime::open(id, runtime_common::config(), &config.state_dir, engine).unwrap()
    }

    fn connect(config: &Config, runtime: Arc<Runtime>, advert: GatewayAdvert) -> JoinHandle<()> {
        let tls = transport::tls_config(config).unwrap();
        let url = config.controller_url.clone();
        tokio::spawn(async move {
            let _ = stream::run(runtime, url, tls, advert).await;
        })
    }

    fn advert(address: &str) -> (GatewayAdvert, GatewayEndpoint) {
        let (certificate_pem, _, certificate_sha256) = identity();
        (
            GatewayAdvert {
                address: address.into(),
                certificate_pem,
            },
            GatewayEndpoint {
                address: address.into(),
                certificate_sha256,
            },
        )
    }

    async fn wait_until(mut done: impl FnMut() -> bool) {
        for _ in 0..200 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("timed out");
    }

    async fn status(state: &AppState, id: &str) -> GatewayStatus {
        binding(state, "org", id).await.unwrap().status
    }

    #[tokio::test]
    async fn machines_runtime_session_runs_commands_on_an_approved_gateway() {
        let f = fixture().await;
        let state = &f.state;
        let (id, config) = enrolled(&f, &[MachineRole::Run]).await;
        assert_eq!(
            get(state, "org", &id).await.unwrap().roles,
            [MachineRole::Run]
        );
        assert!(!ready(state, &id));
        assert_eq!(status(state, &id).await, GatewayStatus::Unreported);

        let engine = Arc::new(FakeEngine::default());
        let runtime = agent_runtime(&id, &config, engine.clone());
        let (first, reviewed) = advert("10.0.0.7:8443");
        let agent = connect(&config, runtime.clone(), first.clone());
        wait_until(|| ready(state, &id)).await;
        let ingress = config.state_dir.join("runtime/ingress.json");
        wait_until(|| {
            std::fs::read_to_string(&ingress).is_ok_and(|text| text.contains(&f.edge_sha256))
        })
        .await;

        // Releases can be prepared, but nothing is routed before approval.
        assert_eq!(status(state, &id).await, GatewayStatus::Pending);
        assert!(gateway(state, &id).is_err());
        let release = execute(state, &id, prepare("rel-1", 1)).await.unwrap();
        assert!(matches!(release, RuntimeReply::Release(_)), "{release:?}");
        let expose = || RuntimeAction::Expose {
            target: target("rel-1", 1),
        };
        assert!(execute(state, &id, expose()).await.is_err());

        let mut wrong = reviewed.clone();
        wrong.address = "10.0.0.8:8443".into();
        assert!(approve(state, "org", &id, &wrong, "owner").await.is_err());
        approve(state, "org", &id, &reviewed, "owner")
            .await
            .unwrap();
        assert_eq!(gateway(state, &id).unwrap(), first);
        assert_eq!(status(state, &id).await, GatewayStatus::Approved);
        execute(state, &id, expose()).await.unwrap();

        // The agent's own refusal comes back typed.
        let error = execute(
            state,
            &id,
            RuntimeAction::Start {
                target: target("missing", 2),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(
            error.downcast_ref::<Refused>().unwrap().0.code,
            RuntimeErrorCode::NotFound
        );

        set_draining(state, "org", &id, true).await.unwrap();
        assert!(execute(state, &id, prepare("rel-2", 3)).await.is_err());
        let stop = RuntimeAction::Stop {
            target: target("rel-1", 3),
        };
        execute(state, &id, stop).await.unwrap();
        set_draining(state, "org", &id, false).await.unwrap();

        // Losing the agent keeps the approved route.
        agent.abort();
        wait_until(|| !ready(state, &id)).await;
        assert_eq!(gateway(state, &id).unwrap(), first);
        assert!(
            execute(state, &id, RuntimeAction::Inspect { service_id: None })
                .await
                .is_err()
        );

        // A different certificate is not what was approved.
        let (second, _) = advert("10.0.0.7:8443");
        let agent = connect(&config, runtime.clone(), second);
        wait_until(|| ready(state, &id)).await;
        assert_eq!(status(state, &id).await, GatewayStatus::Changed);
        assert!(gateway(state, &id).is_err());
        assert!(execute(state, &id, expose()).await.is_err());
        agent.abort();

        // The approved one returning applies again, until withdrawn.
        let _agent = connect(&config, runtime.clone(), first);
        wait_until(|| gateway(state, &id).is_ok()).await;
        withdraw(state, "org", &id).await.unwrap();
        assert!(gateway(state, &id).is_err());
        approve(state, "org", &id, &reviewed, "owner")
            .await
            .unwrap();

        revoke(state, "org", &id).await.unwrap();
        assert!(!ready(state, &id));
        assert!(gateway(state, &id).is_err());
        assert!(execute(state, &id, expose()).await.is_err());
        assert!(
            approve(state, "org", &id, &reviewed, "owner")
                .await
                .is_err()
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(!ready(state, &id));
    }

    #[tokio::test]
    async fn machines_runtime_bindings_survive_a_controller_restart() {
        let f = fixture().await;
        let (id, config) = enrolled(&f, &[MachineRole::Build, MachineRole::Run]).await;
        let runtime = agent_runtime(&id, &config, Arc::new(FakeEngine::default()));
        let (first, reviewed) = advert("127.0.0.1:8443");
        let agent = connect(&config, runtime, first.clone());
        wait_until(|| ready(&f.state, &id)).await;
        approve(&f.state, "org", &id, &reviewed, "owner")
            .await
            .unwrap();
        agent.abort();
        f.controller.abort();

        let mut restarted = f.state.clone();
        restarted.caches = Default::default();
        restarted
            .caches
            .machines
            .runtime
            .edge
            .set(Some(f.edge.clone()))
            .unwrap();
        let addr = f.url.strip_prefix("https://").unwrap().parse().unwrap();
        listen(restarted.clone(), addr, &f.url).await.unwrap();
        assert_eq!(gateway(&restarted, &id).unwrap(), first);
        assert!(!ready(&restarted, &id));
    }

    #[tokio::test]
    async fn machines_runtime_refuses_other_roles_and_public_gateways() {
        let f = fixture().await;
        let (id, config) = enrolled(&f, &[MachineRole::Build]).await;
        let runtime = agent_runtime(&id, &config, Arc::new(FakeEngine::default()));
        let agent = connect(&config, runtime.clone(), advert("10.0.0.7:8443").0);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!ready(&f.state, &id));
        assert_eq!(status(&f.state, &id).await, GatewayStatus::Unreported);
        agent.abort();

        sqlx::query("UPDATE machine_state SET can_run = 1 WHERE server_id = ?")
            .bind(&id)
            .execute(&f.state.db)
            .await
            .unwrap();
        for address in [
            "203.0.113.5:8443",
            "0.0.0.0:8443",
            "10.0.0.7:0",
            "prod:8443",
        ] {
            let agent = connect(&config, runtime.clone(), advert(address).0);
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert!(!ready(&f.state, &id), "{address}");
            assert_eq!(status(&f.state, &id).await, GatewayStatus::Unreported);
            agent.abort();
        }
    }

    #[tokio::test]
    async fn machines_runtime_role_needs_a_matching_edge_identity() {
        let (dir, state, _) = test_state().await;
        state.caches.machines.runtime.edge.set(None).unwrap();
        assert!(
            create(&state, "org", "prod", &[MachineRole::Run])
                .await
                .is_err()
        );
        let (files, sha256) = edge_files(dir.path());
        assert_eq!(files.fingerprint().unwrap(), sha256);
        std::fs::write(&files.key, identity().1).unwrap();
        assert!(files.fingerprint().is_err());
    }

    #[tokio::test]
    async fn machines_runtime_gateway_approval_needs_an_interactive_owner() {
        let f = fixture().await;
        let (id, config) = enrolled(&f, &[MachineRole::Run]).await;
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES ('ci', 'org', 'owner', 'ci', ?, 'hoplet_test', 'owner', 'api')",
        )
        .bind(crate::crypto::hash_token("hoplet_ci"))
        .execute(&f.state.db)
        .await
        .unwrap();
        let runtime = agent_runtime(&id, &config, Arc::new(FakeEngine::default()));
        let (first, reviewed) = advert("10.0.0.7:8443");
        let _agent = connect(&config, runtime, first);
        wait_until(|| runtime_session::ready(&f.state, &id)).await;

        let (base, _server) = serve(crate::routes::app(f.state.clone())).await;
        let http = reqwest::Client::new();
        let url = format!("{base}/api/v1/machines/{id}/gateway");
        let put = |token: &str| http.put(&url).bearer_auth(token).json(&reviewed).send();
        assert_eq!(put("hoplet_ci").await.unwrap().status(), 403);
        assert!(gateway(&f.state, &id).is_err());
        assert_eq!(put(TOKEN).await.unwrap().status(), 200);
        assert!(gateway(&f.state, &id).is_ok());
        let delete = http.delete(&url).bearer_auth(TOKEN).send().await.unwrap();
        assert_eq!(delete.status(), 204);
        assert!(gateway(&f.state, &id).is_err());
    }
}
