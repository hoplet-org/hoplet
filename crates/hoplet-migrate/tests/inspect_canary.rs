//! Canary leak checks for `hoplet_migrate::inspect`.
//!
//! Every fixture embeds `HOPLET_CANARY_*` markers in fields the inventory must
//! never expose: environment values, commands, label values, and bind/volume
//! source paths. The serialized `Resource` must contain none of them and must
//! have exactly the documented set of keys.

use hoplet_migrate::inspect;
use serde_json::Value;

const CANARY: &str = "HOPLET_CANARY";

const FIXTURES: &[(&str, &str)] = &[
    ("compose_web", include_str!("fixtures/compose_web.json")),
    ("coolify_app", include_str!("fixtures/coolify_app.json")),
    ("coolify_proxy", include_str!("fixtures/coolify_proxy.json")),
    ("dokploy_app", include_str!("fixtures/dokploy_app.json")),
    (
        "dokploy_traefik",
        include_str!("fixtures/dokploy_traefik.json"),
    ),
    ("swarm_task", include_str!("fixtures/swarm_task.json")),
    ("podman_web", include_str!("fixtures/podman_web.json")),
    ("hoplet_caddy", include_str!("fixtures/hoplet_caddy.json")),
];

const EXPECTED_KEYS: &[&str] = &[
    "id",
    "mounts",
    "name",
    "networks",
    "source",
    "state",
    "status",
    "writable_mounts",
];

#[test]
fn fixtures_actually_contain_canaries() {
    // Guard against a vacuous pass: the leak check below is only meaningful if
    // the raw payloads really carry the canary markers.
    for (name, raw) in FIXTURES {
        assert!(raw.contains(CANARY), "{name} has no canary marker");
    }
}

#[test]
fn serialized_resources_never_contain_canaries() {
    for (name, raw) in FIXTURES {
        let v: Value = serde_json::from_str(raw).expect("fixture is valid JSON");
        let resource = inspect(&v).unwrap_or_else(|| panic!("{name} should be inspectable"));
        let out = serde_json::to_string(&resource).expect("Resource serializes");
        assert!(
            !out.contains(CANARY),
            "{name}: serialized inventory leaked a canary: {out}"
        );
    }
}

#[test]
fn serialized_resources_have_only_the_documented_keys() {
    for (name, raw) in FIXTURES {
        let v: Value = serde_json::from_str(raw).expect("fixture is valid JSON");
        let resource = inspect(&v).expect("inspectable");
        let out = serde_json::to_value(&resource).expect("Resource serializes");
        let mut keys: Vec<&str> = out
            .as_object()
            .expect("Resource serializes to an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, EXPECTED_KEYS, "{name}: unexpected inventory keys");
    }
}
