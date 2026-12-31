use std::collections::BTreeMap;

use hoplet_migrate::{
    plan::{Disposition, Inputs, Plan, export, plan},
    source::{Coverage, Inventory, Mount, Resource, Variable},
};

const CANARY: &str = "ghp_CANARYcanary";

fn resource(kind: &str, id: &str, name: &str) -> Resource {
    Resource {
        kind: kind.into(),
        native_id: id.into(),
        name: name.into(),
        project_id: (!matches!(kind, "project")).then(|| "p".into()),
        environment_id: (!matches!(kind, "project" | "environment")).then(|| "prod".into()),
        ..Default::default()
    }
}

fn variable(key: &str, references: &[&str]) -> Variable {
    Variable {
        key: key.into(),
        value: "present",
        build_time: None,
        runtime: Some(true),
        preview: false,
        references: references.iter().map(|r| r.to_string()).collect(),
    }
}

fn volume(source: &str, target: &str) -> Mount {
    Mount {
        kind: "volume".into(),
        source: Some(source.into()),
        target: target.into(),
    }
}

fn inventory() -> Inventory {
    let mut web = resource("application", "web", "Web App");
    web.repository = Some(format!("https://{CANARY}@github.com/o/r.git"));
    web.branch = Some("main".into());
    web.build_type = Some("dockerfile".into());
    web.domains = vec!["https://shop.example.com/".into()];
    web.variables = vec![
        variable("API_KEY", &["project.MISSING"]),
        variable("VITE_URL", &[]),
    ];
    web.mounts = vec![volume("uploads", "/uploads")];
    let mut worker = resource("application", "worker", "web app");
    worker.image = Some("ghcr.io/o/worker:1".into());
    worker.mounts = vec![volume("uploads", "/uploads")];
    let mut db = resource("postgresql", "db", "db");
    db.image = Some("postgres:16.4".into());
    Inventory {
        schema_version: 1,
        platform: "coolify",
        instance: "https://coolify.example.com".into(),
        version: None,
        coverage: Coverage {
            complete: false,
            api_complete: true,
            gaps: vec![],
        },
        resources: vec![
            resource("project", "p", "shop"),
            resource("environment", "prod", "production"),
            web,
            worker,
            db,
        ],
    }
}

fn codes(plan: &Plan) -> Vec<&str> {
    plan.findings.iter().map(|f| f.code).collect()
}

fn disposition(plan: &Plan, id: &str) -> Disposition {
    plan.resources
        .iter()
        .find(|r| r.id == id)
        .unwrap()
        .disposition
}

#[test]
fn toml_round_trips_and_no_secret_reaches_the_export() {
    let inputs = Inputs {
        ports: BTreeMap::from([("web".into(), 3000)]),
        ..Default::default()
    };
    let made = plan(&inventory(), &inputs).unwrap();
    assert!(codes(&made).contains(&"missing_reference"));
    assert!(codes(&made).contains(&"name_adjusted"));
    assert_eq!(made.resources.len(), 5);

    let files = export(&made).unwrap();
    for (name, content) in &files {
        assert!(!content.contains("CANARY"), "{name}: {content}");
    }
    let toml = &files
        .iter()
        .find(|(n, _)| n == "shop-production.hoplet.toml")
        .unwrap()
        .1;
    let parsed = hoplet_config::parse_toml(toml).unwrap().spec;
    assert!(
        made.routes
            .iter()
            .any(|route| route.domain == "shop.example.com")
    );
    assert!(parsed.services.values().all(|s| s.domains.is_empty()));
    let expected = &made.projects["shop-production"];
    assert_eq!(
        hoplet_config::normalize(&parsed),
        hoplet_config::normalize(expected),
        "{toml}"
    );
    assert!(
        hoplet_config::validate(&parsed)
            .iter()
            .all(|i| i.severity != "error")
    );
    assert_eq!(parsed.databases["db"].version.as_deref(), Some("16.4"));
}

#[test]
fn referenced_values_stay_references() {
    let made = plan(&inventory(), &Inputs::default()).unwrap();
    let web = made.projects["shop-production"]
        .services
        .values()
        .find(|s| !s.env.is_empty())
        .unwrap();
    assert!(web.env.values().all(|v| v.starts_with("vault:")));
    assert!(!web.env.contains_key("VITE_URL"));
}

#[test]
fn cycles_group_and_unselected_dependencies_block() {
    let mut inputs = Inputs {
        select: ["web".to_string()].into(),
        depends: vec![("web".into(), "db".into())],
        ..Default::default()
    };
    let made = plan(&inventory(), &inputs).unwrap();
    assert_eq!(made.status, "blocked");
    assert!(codes(&made).contains(&"unselected_dependency"));
    assert_eq!(disposition(&made, "postgresql:db"), Disposition::Excluded);

    inputs.retain = ["db".to_string(), "worker".to_string()].into();
    let retained = plan(&inventory(), &inputs).unwrap();
    assert!(!codes(&retained).contains(&"unselected_dependency"));
    assert_eq!(
        disposition(&retained, "postgresql:db"),
        Disposition::Retained
    );
    assert_ne!(made.digest, retained.digest);

    // Shared uploads make web and worker one group, after the database.
    let all = plan(
        &inventory(),
        &Inputs {
            depends: vec![("web".into(), "db".into())],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        all.start_groups,
        vec![
            vec!["postgresql:db".to_string()],
            vec![
                "application:web".to_string(),
                "application:worker".to_string()
            ],
        ]
    );
}

#[test]
fn capacity_domains_paths_and_existing_projects_block() {
    let mut source = inventory();
    source.resources[3].domains = vec!["http://shop.example.com/".into()];
    source.resources[3].mounts.push(volume("other", "/uploads"));
    let sizes: BTreeMap<String, u64> = ["web", "worker", "db"]
        .map(|id| (id.to_string(), 100))
        .into();
    let mut inputs = Inputs {
        data_bytes: sizes.clone(),
        memory_bytes: sizes,
        ..Default::default()
    };
    inputs.target.disk_free_bytes = Some(899);
    inputs.target.memory_free_bytes = Some(1000);
    inputs.target.projects = ["shop-production".to_string()].into();
    let made = plan(&source, &inputs).unwrap();
    for code in [
        "disk_shortfall",
        "domain_conflict",
        "path_collision",
        "project_exists",
    ] {
        assert!(codes(&made).contains(&code), "{code}");
    }
    assert_eq!(made.required_disk_bytes, Some(900));
    assert_eq!(made.peak_memory_bytes, Some(300));
}

#[test]
fn drift_changes_the_digest_but_status_does_not() {
    let before = plan(&inventory(), &Inputs::default()).unwrap();
    let mut source = inventory();
    source.resources[2].status = Some("stopped".into());
    let same = plan(&source, &Inputs::default()).unwrap();
    assert_eq!(before.digest, same.digest);
    source.resources[2].branch = Some("next".into());
    let drifted = plan(&source, &Inputs::default()).unwrap();
    assert_ne!(before.source_fingerprint, drifted.source_fingerprint);
}

#[test]
fn mistyped_ids_are_rejected() {
    let inputs = Inputs {
        select: ["wbe".to_string()].into(),
        ..Default::default()
    };
    assert!(plan(&inventory(), &inputs).is_err());
}

#[test]
fn distinct_volumes_stay_distinct_and_conflicts_mark_both_services() {
    let mut source = inventory();
    let long = "x".repeat(40);
    source.resources[2].mounts = vec![volume(&format!("{long}-a"), "/a")];
    source.resources[3].mounts = vec![volume(&format!("{long}-b"), "/b")];
    source.resources[3].domains = vec!["https://shop.example.com/".into()];
    let made = plan(&source, &Inputs::default()).unwrap();
    let declared: std::collections::BTreeSet<_> = made
        .storage
        .iter()
        .filter_map(|s| s.volume.as_deref()?.split(':').next())
        .collect();
    assert_eq!(declared.len(), 2);
    for id in ["application:web", "application:worker"] {
        assert_eq!(disposition(&made, id), Disposition::Blocked, "{id}");
    }
}

#[test]
fn managed_export_is_complete_redacted_and_bound_to_inventory() {
    let mut inv = inventory();
    inv.resources.truncate(3);
    let web = &mut inv.resources[2];
    web.variables.clear();
    web.mounts.clear();
    web.server_id = Some("host-1".into());
    let inputs = Inputs {
        ports: BTreeMap::from([("web".into(), 3000)]),
        ..Default::default()
    };
    let made = plan(&inv, &inputs).unwrap();
    let files = export(&made).unwrap();
    let text = &files
        .iter()
        .find(|(name, _)| name == "apps.json")
        .unwrap()
        .1;
    assert!(!text.contains(CANARY));
    let value: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(value["source_fingerprint"], made.source_fingerprint);
    assert_eq!(value["apps"][0]["server_id"], "host-1");
    assert_eq!(value["apps"][0]["route_host"], "shop.example.com");
    assert_eq!(
        value["apps"][0]["source"]["url"],
        "https://github.com/o/r.git"
    );
    assert!(value["apps"][0].get("step_key").is_none());
    inv.resources[2].mounts.push(volume("state", "/data"));
    let files = export(&plan(&inv, &inputs).unwrap()).unwrap();
    assert!(!files.iter().any(|(name, _)| name == "apps.json"));
}
