//! The runtime against a real engine and a disposable registry holding
//! `httpd:2-alpine` as `<registry>/e2e/runtime:v1`. See the protocol README.
mod runtime_common;

use std::{process::Command, sync::Arc};

use hoplet_agent::runtime::{DockerEngine, Runtime};
use hoplet_agent_protocol::*;
use runtime_common::*;

fn docker(args: &[&str]) -> String {
    let out = Command::new("docker").args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test]
#[ignore = "needs Docker and HOPLET_AGENT_E2E=<registry>"]
async fn a_release_runs_on_a_real_engine() {
    let registry = std::env::var("HOPLET_AGENT_E2E").expect("HOPLET_AGENT_E2E");
    let repository = format!("{registry}/e2e/runtime");
    // What the registry has, which is not always what the local store says.
    let digest = reqwest::Client::new()
        .head(format!("http://{registry}/v2/e2e/runtime/manifests/v1"))
        .header(
            "accept",
            "application/vnd.oci.image.index.v1+json, \
             application/vnd.oci.image.manifest.v1+json, \
             application/vnd.docker.distribution.manifest.list.v2+json, \
             application/vnd.docker.distribution.manifest.v2+json",
        )
        .send()
        .await
        .unwrap()
        .headers()["docker-content-digest"]
        .to_str()
        .unwrap()
        .to_string();

    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(DockerEngine::connect(None).unwrap());
    let runtime = Runtime::open("m1", config(), dir.path(), engine).unwrap();
    let service = format!("e2e-{}", std::process::id());
    let target = ReleaseTarget {
        service_id: service.clone(),
        release_id: "rel-1".into(),
        generation: 1,
    };
    let t = || target.clone();
    let mut spec = spec();
    spec.image = ImageRef { repository, digest };
    spec.port = 80;
    let action = RuntimeAction::Prepare {
        target: t(),
        spec,
        secrets: [("TOKEN".to_string(), Secret::new(SECRET))].into(),
        credential: None,
    };

    // Everything below is removed even if an assertion fails.
    let outcome = async {
        run(&runtime, action.clone()).await?;
        run(&runtime, action).await?;
        run(&runtime, RuntimeAction::Start { target: t() }).await?;
        run(&runtime, RuntimeAction::Start { target: t() }).await?;
        let probe = RuntimeAction::Probe {
            target: t(),
            path: "/".into(),
            timeout_ms: 2000,
        };
        let mut answer = run(&runtime, probe.clone()).await;
        for _ in 0..50 {
            if answer.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            answer = run(&runtime, probe.clone()).await;
        }
        assert_eq!(answer?, RuntimeReply::Probe { status: 200 });

        let name = format!("hoplet-run-{}", release_key(&service, "rel-1"));
        let inspect = |format: &str| docker(&["inspect", &name, "--format", format]);
        assert!(inspect("{{json .Config.Env}}").contains(SECRET));
        assert!(!inspect("{{json .Config.Labels}}").contains(SECRET));
        assert_eq!(inspect("{{.HostConfig.Privileged}}"), "false");
        assert!(inspect("{{json .HostConfig.Binds}}") == "null");
        let ports = inspect("{{json .NetworkSettings.Ports}}");
        assert!(
            ports.contains("127.0.0.1") && !ports.contains("0.0.0.0"),
            "{ports}"
        );

        run(&runtime, RuntimeAction::Restart { target: t() }).await?;
        run(&runtime, RuntimeAction::Expose { target: t() }).await?;
        let logs = RuntimeAction::Logs {
            service_id: service.clone(),
            release_id: "rel-1".into(),
            tail: 50,
        };
        match run(&runtime, logs).await? {
            RuntimeReply::Logs { lines, .. } => assert!(!lines.is_empty()),
            other => panic!("unexpected {other:?}"),
        }
        let stats = RuntimeAction::Stats {
            service_id: service.clone(),
            release_id: "rel-1".into(),
        };
        match run(&runtime, stats).await? {
            RuntimeReply::Stats(s) => assert!(s.memory_bytes > 0, "{s:?}"),
            other => panic!("unexpected {other:?}"),
        }
        run(&runtime, RuntimeAction::Stop { target: t() }).await?;
        let listed = RuntimeAction::Inspect {
            service_id: Some(service.clone()),
        };
        match run(&runtime, listed).await? {
            RuntimeReply::Inventory { releases, .. } => {
                assert_eq!(releases.len(), 1);
                assert_eq!(releases[0].state, ContainerState::Stopped);
                assert!(releases[0].exposed);
            }
            other => panic!("unexpected {other:?}"),
        }
        Ok::<_, RuntimeError>(())
    }
    .await;
    let removed = run(&runtime, RuntimeAction::Remove { target: t() }).await;
    outcome.unwrap();
    removed.unwrap();
    let left = docker(&[
        "ps",
        "-aq",
        "--filter",
        &format!("label=hoplet.agent.service={service}"),
    ]);
    assert_eq!(left, "");
}
