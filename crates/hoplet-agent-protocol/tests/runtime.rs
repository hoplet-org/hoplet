use std::collections::BTreeMap;

use hoplet_agent_protocol::*;

fn target() -> ReleaseTarget {
    ReleaseTarget {
        service_id: "svc-web".into(),
        release_id: "rel-1".into(),
        generation: 3,
    }
}

fn spec() -> ReleaseSpec {
    ReleaseSpec {
        image: ImageRef {
            repository: "registry.example.com/p1/web".into(),
            digest: format!("sha256:{}", "a".repeat(64)),
        },
        platform: "linux/amd64".into(),
        port: 8080,
        command: None,
        entrypoint: None,
        env: BTreeMap::from([("MODE".to_string(), "prod".to_string())]),
        release_command: None,
        volumes: Vec::new(),
        secrets_revision: "r1".into(),
        memory_mb: 256,
        cpu_millis: 500,
    }
}

fn prepare(spec: ReleaseSpec) -> RuntimeCommand {
    RuntimeCommand {
        request_id: "req-1".into(),
        machine_id: "m1".into(),
        action: RuntimeAction::Prepare {
            target: target(),
            spec,
            secrets: BTreeMap::from([("TOKEN".to_string(), Secret::new("hunter2-secret"))]),
            credential: None,
        },
    }
}

#[test]
fn a_well_formed_command_validates_and_round_trips() {
    let command = prepare(spec());
    command.validate().unwrap();
    let text = encode(
        5,
        &RuntimeControllerFrame::Command(Box::new(command.clone())),
    )
    .unwrap();
    let back: Envelope<RuntimeControllerFrame> = decode(&text).unwrap();
    assert_eq!(back.epoch, 5);
    assert_eq!(
        back.frame,
        RuntimeControllerFrame::Command(Box::new(command))
    );
}

#[test]
fn images_must_be_pinned_by_digest() {
    for (repository, digest) in [
        (
            "registry.example.com/p1/web:latest",
            format!("sha256:{}", "a".repeat(64)),
        ),
        ("registry.example.com/p1/web", "latest".to_string()),
        ("registry.example.com/p1/web", "sha256:abc".to_string()),
        ("nginx", format!("sha256:{}", "a".repeat(64))),
    ] {
        let mut bad = spec();
        bad.image = ImageRef {
            repository: repository.into(),
            digest,
        };
        assert_eq!(prepare(bad).validate(), Err("image"), "{repository}");
    }
}

#[test]
fn unsafe_values_are_refused() {
    for path in [
        "/",
        "/etc/passwd",
        "/var/run/docker.sock",
        "/data/../host",
        "/tmp:/data",
        "foreign",
    ] {
        let mut bad = spec();
        bad.volumes.push(path.into());
        assert_eq!(prepare(bad).validate(), Err("volumes"));
    }
    let mut bad = spec();
    bad.env.insert("A=B".into(), "x".into());
    assert_eq!(prepare(bad).validate(), Err("env"));

    let mut bad = spec();
    bad.port = 0;
    assert_eq!(prepare(bad).validate(), Err("port"));

    // A name may not be both plain and secret.
    let mut bad = spec();
    bad.env.insert("TOKEN".into(), "x".into());
    assert_eq!(prepare(bad).validate(), Err("secrets"));

    let mut command = prepare(spec());
    command.action = RuntimeAction::Probe {
        target: target(),
        path: "http://evil.example/".into(),
        timeout_ms: 1000,
    };
    assert_eq!(command.validate(), Err("path"));
}

#[test]
fn secrets_never_show_in_debug_output_or_the_spec_hash() {
    let command = prepare(spec());
    let shown = format!("{:?}", RuntimeControllerFrame::Command(Box::new(command)));
    assert!(!shown.contains("hunter2-secret"), "{shown}");

    let mut rotated = spec();
    rotated.secrets_revision = "r2".into();
    assert_ne!(rotated.hash(), spec().hash());
}

#[test]
fn terminal_frames_are_bounded_redacted_and_scoped() {
    let mut cmd = prepare(spec());
    cmd.action = RuntimeAction::Terminal {
        service_id: "app".into(),
        release_id: "dep".into(),
        session: "s1".into(),
        open: true,
        close: false,
        size: Some((80, 24)),
        input_hex: Secret::new("deadbeef"),
    };
    assert!(cmd.validate().is_ok());
    assert!(!format!("{cmd:?}").contains("deadbeef"));
    if let RuntimeAction::Terminal { size, .. } = &mut cmd.action {
        *size = Some((600, 24));
    }
    assert_eq!(cmd.validate(), Err("size"));
}

#[test]
fn there_is_no_free_form_exec_operation() {
    let text = r#"{"epoch":1,"type":"command","request_id":"r","machine_id":"m1",
        "action":{"op":"exec","command":["sh"]}}"#;
    assert!(decode::<RuntimeControllerFrame>(text).is_err());
}

#[test]
fn route_names_are_per_release_and_valid_host_labels() {
    let name = route_name("svc-web", "rel-1");
    assert_ne!(name, route_name("svc-web", "rel-2"));
    // The separator cannot be confused across the two IDs.
    assert_ne!(route_name("a-b", "c"), route_name("a", "b-c"));
    let label = name.strip_suffix(".gateway.hoplet.internal").unwrap();
    assert!(
        label.len() <= 63
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
}
