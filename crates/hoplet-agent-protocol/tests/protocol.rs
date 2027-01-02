use hoplet_agent_protocol::*;

fn hello(min: u16, max: u16) -> Hello {
    Hello {
        machine_id: "m1".into(),
        agent_version: "0".into(),
        protocol: ProtocolRange { min, max },
    }
}

fn inventory() -> Inventory {
    Inventory {
        capabilities: vec![Capability::Build],
        engine: Some("docker 29".into()),
        os: "linux".into(),
        arch: "amd64".into(),
        cpus: 2,
        memory_bytes: 1 << 30,
        free_disk_bytes: 1 << 30,
        slots: 2,
        available_slots: 2,
    }
}

fn beat(free: u32) -> Heartbeat {
    Heartbeat {
        free_disk_bytes: 1,
        available_slots: free,
        active_jobs: vec![],
    }
}

fn spec() -> JobSpec {
    let build = BuildPayload {
        project_id: "p1".into(),
        source_commit: "abcdef1".into(),
        archive_sha256: "a".repeat(64),
        archive_bytes: 10,
        dockerfile: "Dockerfile".into(),
        platform: "linux/amd64".into(),
        repository: "localhost:5000/p1/web".into(),
        build_args: Default::default(),
        limits: BuildLimits {
            memory_mb: 512,
            cpu_millis: 1000,
            timeout_ms: 1000,
            max_source_bytes: 1000,
        },
    };
    JobSpec {
        job_id: "j1".into(),
        deployment_id: "d1".into(),
        operation: Operation::Build,
        machine_id: "m1".into(),
        generation: 1,
        attempt: 1,
        payload_hash: build.hash(),
        build,
    }
}

#[test]
fn machines_version_skew() {
    let mut s = Sessions::default();
    assert_eq!(
        s.open("m1", &hello(2, 3), 1, [], 0),
        Err(ErrorCode::UnsupportedVersion)
    );
    assert_eq!(
        s.open("m2", &hello(1, 1), 1, [], 0),
        Err(ErrorCode::IdentityMismatch)
    );
    // A newer agent that still speaks 1 is accepted on 1.
    assert_eq!(s.open("m1", &hello(1, 2), 1, [], 0), Ok(1));
    let n = ProtocolRange { min: 1, max: 2 };
    assert_eq!(n.negotiate(ProtocolRange { min: 1, max: 1 }), Some(1));

    // Unknown fields from a newer minor are ignored; unknown frames are errors.
    let ack: Envelope<ControllerFrame> =
        decode(r#"{"epoch":1,"type":"ack","job_id":"j1","new":true}"#).unwrap();
    assert_eq!(
        ack.frame,
        ControllerFrame::Ack {
            job_id: "j1".into()
        }
    );
    assert!(decode::<ControllerFrame>(r#"{"epoch":1,"type":"later"}"#).is_err());
    assert!(matches!(
        decode::<ControllerFrame>(&" ".repeat(MAX_FRAME_BYTES + 1)),
        Err(FrameError::TooLarge)
    ));
}

#[test]
fn machines_stale_session() {
    let mut s = Sessions::default();
    s.open("m1", &hello(1, 1), 1, [Capability::Build], 0)
        .unwrap();
    s.inventory("m1", 1, inventory(), 0).unwrap();
    s.set_draining("m1", true);
    s.open("m1", &hello(1, 1), 2, [Capability::Build], 1)
        .unwrap();
    // A replayed or out-of-order connection cannot take over.
    assert_eq!(
        s.open("m1", &hello(1, 1), 2, [], 2),
        Err(ErrorCode::StaleSession)
    );
    // Fresh inventory is required again, and the old session changes nothing.
    assert_eq!(s.liveness("m1", 2), Liveness::Connecting);
    assert_eq!(
        s.inventory("m1", 1, inventory(), 2),
        Err(ErrorCode::StaleSession)
    );
    assert_eq!(
        s.heartbeat("m1", 1, &beat(9), 2),
        Err(ErrorCode::StaleSession)
    );
    s.close("m1", 1);
    s.inventory("m1", 2, inventory(), 3).unwrap();
    assert_eq!(s.liveness("m1", 3), Liveness::Ready);
    assert!(!s.schedulable("m1", Capability::Build, 3), "still draining");
    s.set_draining("m1", false);
    assert!(s.schedulable("m1", Capability::Build, 3));
    s.revoke("m1");
    assert_eq!(s.touch("m1", 2, 4), Err(ErrorCode::StaleSession));
}

#[test]
fn machines_heartbeat() {
    let mut s = Sessions::default();
    s.open("m1", &hello(1, 1), 1, [], 0).unwrap();
    s.inventory("m1", 1, inventory(), 0).unwrap();
    // Not granted, so not schedulable whatever the agent reports.
    assert!(s.inventory_of("m1").unwrap().capabilities.is_empty());
    assert!(!s.schedulable("m1", Capability::Build, 0));

    s.heartbeat("m1", 1, &beat(9), 10_000).unwrap();
    assert_eq!(s.inventory_of("m1").unwrap().available_slots, 2, "clamped");
    assert_eq!(s.liveness("m1", 39_999), Liveness::Ready);
    assert_eq!(s.liveness("m1", 40_000), Liveness::Stale);
    assert_eq!(s.liveness("m1", 70_000), Liveness::Offline);
    s.heartbeat("m1", 1, &beat(1), 70_000).unwrap();
    assert_eq!(s.liveness("m1", 70_000), Liveness::Ready);
    s.close("m1", 1);
    assert_eq!(s.liveness("m1", 70_001), Liveness::Stale);
}

#[test]
fn job_validation_rejects_unsafe_fields() {
    assert_eq!(spec().validate(), Ok(()));
    type Mutation = fn(&mut JobSpec);
    let cases: [(&str, Mutation); 6] = [
        ("job_id", |s| s.job_id = "../x".into()),
        ("dockerfile", |s| {
            s.build.dockerfile = "../Dockerfile".into()
        }),
        ("dockerfile", |s| s.build.dockerfile = "/etc/passwd".into()),
        ("repository", |s| s.build.repository = "web:latest".into()),
        ("repository", |s| s.build.repository = "-x.io/web".into()),
        ("platform", |s| s.build.platform = "linux/386".into()),
    ];
    for (field, mutate) in cases {
        let mut s = spec();
        mutate(&mut s);
        s.payload_hash = s.build.hash();
        assert_eq!(s.validate(), Err(field));
    }
    let mut tampered = spec();
    tampered.build.source_commit = "1234567".into();
    assert_eq!(tampered.validate(), Err("payload_hash"));
}

#[test]
fn credentials_are_not_debug_printed() {
    let c = RegistryCredential {
        registry: "r.io".into(),
        username: "robot".into(),
        password: "hunter2".into(),
    };
    assert!(!format!("{c:?}").contains("hunter2"));
}

#[test]
fn only_a_current_result_is_applied() {
    let ok = JobResult::Succeeded {
        artifact: Artifact {
            repository: "r.io/a".into(),
            digest: format!("sha256:{}", "0".repeat(64)),
            platform: "linux/amd64".into(),
            source_commit: "abcdef1".into(),
            job_id: "j1".into(),
        },
    };
    let view = |state| JobView {
        state,
        attempt: 2,
        generation: 3,
    };
    use JobState::*;
    for state in [Assigned, Running, Reconciling] {
        assert_eq!(
            judge_result(view(state), 2, 3, &ok),
            Disposition::Apply(Succeeded)
        );
    }
    assert_eq!(
        judge_result(view(Succeeded), 2, 3, &ok),
        Disposition::Duplicate
    );
    // Cancel wins over a late image; old attempts and generations are ignored.
    assert_eq!(
        judge_result(view(Canceled), 2, 3, &ok),
        Disposition::Superseded
    );
    assert_eq!(
        judge_result(view(Running), 1, 3, &ok),
        Disposition::Superseded
    );
    assert_eq!(
        judge_result(view(Running), 2, 2, &ok),
        Disposition::Superseded
    );
    assert!(!Canceled.can_become(Succeeded));
}

#[test]
fn every_frame_round_trips() {
    fn check<T>(frame: T)
    where
        T: serde::Serialize + for<'de> serde::Deserialize<'de> + PartialEq + std::fmt::Debug,
    {
        let text = encode(3, &frame).unwrap();
        assert_eq!(decode::<T>(&text).unwrap(), Envelope { epoch: 3, frame });
    }
    let id = || "j1".to_string();
    check(AgentFrame::Hello(hello(1, 1)));
    check(AgentFrame::Inventory(inventory()));
    check(AgentFrame::Heartbeat(beat(1)));
    check(AgentFrame::Accept { job_id: id() });
    check(AgentFrame::Reject {
        job_id: id(),
        code: RejectCode::NoSlot,
        message: "full".into(),
    });
    check(AgentFrame::Progress {
        job_id: id(),
        gap: true,
        lines: vec![LogLine {
            seq: 1,
            stream: LogStream::Build,
            text: "x".into(),
        }],
    });
    check(AgentFrame::Result {
        job_id: id(),
        attempt: 1,
        generation: 2,
        result: JobResult::Canceled,
    });
    check(AgentFrame::Error(ProtocolError {
        code: ErrorCode::BadFrame,
        message: "x".into(),
    }));
    check(ControllerFrame::Welcome(Welcome {
        protocol: 1,
        heartbeat_interval_ms: 1,
        log_cursors: vec![LogCursor {
            job_id: id(),
            next_seq: 2,
        }],
    }));
    check(ControllerFrame::Offer(Offer {
        job: spec(),
        credential: None,
    }));
    check(ControllerFrame::Cancel { job_id: id() });
    check(ControllerFrame::Ack { job_id: id() });

    // The worst-case log batch still fits in one frame.
    let line = LogLine {
        seq: u64::MAX,
        stream: LogStream::Stderr,
        text: "\u{1}".repeat(MAX_LOG_LINE),
    };
    check(AgentFrame::Progress {
        job_id: "j".repeat(64),
        gap: false,
        lines: vec![line; MAX_LOG_BATCH],
    });
}
