mod runtime_common;

use std::{fs, path::Path, sync::Arc};

use hoplet_agent::runtime::{Container, RuntimeConfig};
use hoplet_agent_protocol::*;
use runtime_common::*;

fn disk(dir: &Path) -> String {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let path = e.unwrap().path();
            if path.is_dir() {
                disk(&path)
            } else {
                String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned()
            }
        })
        .collect()
}

fn observed(reply: RuntimeReply) -> ObservedRelease {
    match reply {
        RuntimeReply::Release(release) => release,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn release_job_is_once_only_and_failure_keeps_the_previous_release() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    let runtime = open(dir.path(), engine.clone());
    run(&runtime, prepare("old", 1)).await.unwrap();
    let mut spec = spec();
    spec.release_command = Some(Secret::new("migrate"));
    *engine.release_exit.lock().unwrap() = Some(1);
    let failed = prepare_spec("failed", 2, spec.clone());
    assert!(run(&runtime, failed.clone()).await.is_err());
    assert!(run(&runtime, failed).await.is_err());
    assert_eq!(engine.containers.lock().unwrap().len(), 1);
    assert_eq!(engine.plans.lock().unwrap().len(), 2);
    *engine.release_exit.lock().unwrap() = Some(0);
    let next = prepare_spec("next", 3, spec);
    run(&runtime, next.clone()).await.unwrap();
    run(&runtime, next).await.unwrap();
    let plans = engine.plans.lock().unwrap();
    assert_eq!(plans.len(), 4);
    assert!(plans[2].one_shot && !plans[3].one_shot);
    assert!(!disk(dir.path()).contains("migrate"));
}

#[tokio::test]
async fn persistent_volumes_are_scoped_and_never_shared_by_live_releases() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    let runtime = open(dir.path(), engine.clone());
    let mut spec = spec();
    spec.volumes = vec!["/data".into()];
    run(&runtime, prepare_spec("old", 1, spec.clone()))
        .await
        .unwrap();
    assert_eq!(
        code(&runtime, prepare_spec("new", 2, spec.clone())).await,
        RuntimeErrorCode::Conflict
    );
    run(
        &runtime,
        RuntimeAction::Remove {
            target: target("old", 3),
        },
    )
    .await
    .unwrap();
    run(&runtime, prepare_spec("new", 4, spec)).await.unwrap();
    let plans = engine.plans.lock().unwrap();
    assert_eq!(plans[0].volumes, plans[1].volumes);
    assert!(plans[0].volumes[0].0.starts_with("hoplet-data-"));
}

#[tokio::test]
async fn machines_runtime_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    let runtime = open(dir.path(), engine.clone());

    let created = observed(run(&runtime, prepare("rel-1", 1)).await.unwrap());
    assert_eq!(created.state, ContainerState::Created);
    assert_eq!(created.image, spec().image.reference());
    let plan = engine.plans.lock().unwrap()[0].clone();
    assert_eq!(plan.image, spec().image.reference());
    assert!(plan.env.contains(&("TOKEN".into(), SECRET.into())));
    assert!(plan.env.contains(&("MODE".into(), "prod".into())));
    assert!(!format!("{:?}", plan).contains(SECRET));
    assert!(!format!("{:?}", plan.labels).contains(SECRET));
    assert!(!disk(dir.path()).contains(SECRET));

    let t = || target("rel-1", 1);
    let started = run(&runtime, RuntimeAction::Start { target: t() });
    assert_eq!(
        observed(started.await.unwrap()).state,
        ContainerState::Running
    );
    let stopped = run(&runtime, RuntimeAction::Stop { target: t() });
    assert_eq!(
        observed(stopped.await.unwrap()).state,
        ContainerState::Stopped
    );
    for _ in 0..2 {
        let removed = run(&runtime, RuntimeAction::Remove { target: t() }).await;
        assert_eq!(removed.unwrap(), RuntimeReply::Removed);
    }
    assert!(engine.containers.lock().unwrap().is_empty());
    assert_eq!(
        code(&runtime, RuntimeAction::Start { target: t() }).await,
        RuntimeErrorCode::NotFound
    );
}

#[tokio::test]
async fn repeated_commands_are_safe_and_a_release_cannot_change() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    let runtime = open(dir.path(), engine.clone());
    run(&runtime, prepare("rel-1", 1)).await.unwrap();
    // A lost reply: the controller sends it again.
    run(&runtime, prepare("rel-1", 1)).await.unwrap();
    assert_eq!(engine.plans.lock().unwrap().len(), 1);

    let mut changed = spec();
    changed.secrets_revision = "r2".into();
    assert_eq!(
        code(&runtime, prepare_spec("rel-1", 2, changed)).await,
        RuntimeErrorCode::PayloadChanged
    );
    assert_eq!(engine.plans.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_late_command_from_an_older_generation_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    let runtime = open(dir.path(), engine.clone());
    run(&runtime, prepare("rel-1", 1)).await.unwrap();
    // Roll back: a newer generation starts the older release.
    let start = RuntimeAction::Start {
        target: target("rel-1", 5),
    };
    run(&runtime, start).await.unwrap();

    // Also after a restart of the agent.
    drop(runtime);
    let runtime = open(dir.path(), engine.clone());
    for action in [
        RuntimeAction::Stop {
            target: target("rel-1", 4),
        },
        RuntimeAction::Remove {
            target: target("rel-1", 4),
        },
        prepare("rel-2", 4),
    ] {
        assert_eq!(code(&runtime, action).await, RuntimeErrorCode::Superseded);
    }
    let containers = engine.containers.lock().unwrap();
    assert_eq!(containers.len(), 1);
    assert!(
        containers
            .values()
            .all(|c| c.state == ContainerState::Running)
    );
}

#[tokio::test]
async fn machines_runtime_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    let runtime = open(dir.path(), engine.clone());
    run(&runtime, prepare("rel-1", 1)).await.unwrap();
    let name = engine.plans.lock().unwrap()[0].name.clone();

    let other = runtime
        .handle(RuntimeCommand {
            request_id: "req".into(),
            machine_id: "m2".into(),
            action: RuntimeAction::Remove {
                target: target("rel-1", 1),
            },
        })
        .await;
    assert_eq!(other.unwrap_err().code, RuntimeErrorCode::WrongMachine);

    // Same name, but not ours: never touched.
    let foreign = Container {
        name: name.clone(),
        labels: Default::default(),
        state: ContainerState::Running,
        health: None,
        oom_killed: false,
        exit_code: None,
        port: None,
    };
    engine.containers.lock().unwrap().insert(name, foreign);
    let t = || target("rel-1", 1);
    for action in [
        prepare("rel-1", 1),
        RuntimeAction::Stop { target: t() },
        RuntimeAction::Restart { target: t() },
        RuntimeAction::Remove { target: t() },
    ] {
        assert_eq!(code(&runtime, action).await, RuntimeErrorCode::Conflict);
    }
    assert_eq!(engine.containers.lock().unwrap().len(), 1);
    let inventory = run(&runtime, RuntimeAction::Inspect { service_id: None }).await;
    assert_eq!(
        inventory.unwrap(),
        RuntimeReply::Inventory {
            releases: vec![],
            truncated: false
        }
    );
}

#[tokio::test]
async fn host_policy_is_checked_again_on_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    let runtime = open(dir.path(), engine.clone());

    let mut big = spec();
    big.memory_mb = 2048;
    assert_eq!(
        code(&runtime, prepare_spec("rel-1", 1, big)).await,
        RuntimeErrorCode::Limit
    );
    let mut tagged = spec();
    tagged.image.digest = "latest".into();
    assert_eq!(
        code(&runtime, prepare_spec("rel-1", 1, tagged)).await,
        RuntimeErrorCode::Invalid
    );
    *engine.image_platform.lock().unwrap() = Some("linux/riscv64".into());
    assert_eq!(
        code(&runtime, prepare("rel-1", 1)).await,
        RuntimeErrorCode::WrongPlatform
    );
    assert!(engine.plans.lock().unwrap().is_empty());
}

#[tokio::test]
async fn engine_errors_never_carry_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    *engine.fail_create.lock().unwrap() = Some(format!("bad env TOKEN={SECRET}"));
    let runtime = open(dir.path(), engine);
    let error = run(&runtime, prepare("rel-1", 1)).await.unwrap_err();
    assert_eq!(error.code, RuntimeErrorCode::Engine);
    assert!(!error.message.contains(SECRET), "{}", error.message);
}

#[tokio::test]
async fn expose_probe_logs_and_stats() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(FakeEngine::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    *engine.port.lock().unwrap() = Some(listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut s, _) = listener.accept().await.unwrap();
        let _ = s.read(&mut [0; 1024]).await;
        s.write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .await
            .unwrap();
    });
    let runtime = open(dir.path(), engine);
    let t = || target("rel-1", 1);
    assert_eq!(
        code(&runtime, RuntimeAction::Expose { target: t() }).await,
        RuntimeErrorCode::NotFound
    );
    run(&runtime, prepare("rel-1", 1)).await.unwrap();
    let probe = || RuntimeAction::Probe {
        target: t(),
        path: "/health".into(),
        timeout_ms: 2000,
    };
    assert_eq!(code(&runtime, probe()).await, RuntimeErrorCode::Unreachable);
    run(&runtime, RuntimeAction::Start { target: t() })
        .await
        .unwrap();
    assert_eq!(
        run(&runtime, probe()).await.unwrap(),
        RuntimeReply::Probe { status: 204 }
    );

    let exposed = run(&runtime, RuntimeAction::Expose { target: t() }).await;
    assert_eq!(
        exposed.unwrap(),
        RuntimeReply::Exposed {
            route_name: route_name("svc", "rel-1")
        }
    );
    let one = RuntimeAction::Inspect {
        service_id: Some("svc".into()),
    };
    match run(&runtime, one).await.unwrap() {
        RuntimeReply::Inventory { releases, .. } => assert!(releases[0].exposed),
        other => panic!("unexpected {other:?}"),
    }

    let logs = RuntimeAction::Logs {
        service_id: "svc".into(),
        release_id: "rel-1".into(),
        tail: 500,
    };
    match run(&runtime, logs).await.unwrap() {
        RuntimeReply::Logs { lines, truncated } => {
            assert!(truncated);
            assert!(lines.iter().map(String::len).sum::<usize>() <= MAX_LOG_BYTES);
            // The newest lines are the ones kept.
            assert!(lines.last().unwrap().starts_with("499 "));
        }
        other => panic!("unexpected {other:?}"),
    }
    let stats = RuntimeAction::Stats {
        service_id: "svc".into(),
        release_id: "rel-1".into(),
    };
    assert!(matches!(
        run(&runtime, stats).await.unwrap(),
        RuntimeReply::Stats(_)
    ));
}

#[test]
fn the_gateway_only_listens_on_private_addresses() {
    let config = |listen: &str, peers: &[&str]| -> RuntimeConfig {
        serde_json::from_value(serde_json::json!({
            "gateway": { "listen": listen, "allowed_peers": peers },
        }))
        .unwrap()
    };
    for private in [
        "10.0.0.2:8443",
        "192.168.1.4:8443",
        "100.101.1.2:8443",
        "[fd00::2]:8443",
    ] {
        config(private, &["10.0.0.1"]).validate().unwrap();
    }
    for public in ["0.0.0.0:8443", "[::]:8443", "203.0.113.5:8443"] {
        assert!(
            config(public, &["10.0.0.1"]).validate().is_err(),
            "{public}"
        );
    }
    assert!(config("10.0.0.2:8443", &[]).validate().is_err());
}
