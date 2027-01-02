//! Integration tests for `hoplet_migrate::inspect` against sanitized, synthetic
//! runtime inspect payloads (Compose, Coolify, Dokploy, Swarm, Podman).
//!
//! All fixtures live in `tests/fixtures/` and contain no real hosts, users,
//! secrets or image registries.

use hoplet_migrate::{blocked, inspect};
use serde_json::{Value, json};

const COMPOSE_WEB: &str = include_str!("fixtures/compose_web.json");
const COOLIFY_APP: &str = include_str!("fixtures/coolify_app.json");
const COOLIFY_PROXY: &str = include_str!("fixtures/coolify_proxy.json");
const DOKPLOY_APP: &str = include_str!("fixtures/dokploy_app.json");
const DOKPLOY_TRAEFIK: &str = include_str!("fixtures/dokploy_traefik.json");
const SWARM_TASK: &str = include_str!("fixtures/swarm_task.json");
const PODMAN_WEB: &str = include_str!("fixtures/podman_web.json");
const HOPLET_CADDY: &str = include_str!("fixtures/hoplet_caddy.json");

fn load(raw: &str) -> Value {
    serde_json::from_str(raw).expect("fixture is valid JSON")
}

fn summary(raw: &str) -> Value {
    let resource = inspect(&load(raw)).expect("fixture should be inspectable");
    serde_json::to_value(resource).expect("Resource serializes")
}

#[test]
fn compose_service_is_reviewed_with_mount_and_network_counts() {
    assert_eq!(
        summary(COMPOSE_WEB),
        json!({
            "id": "3f1c0a9e5b2d4c6e8f0a1b2c3d4e5f60718293a4b5c6d7e8f9a0b1c2d3e4f5a6",
            "name": "shop-web-1",
            "source": "compose",
            "state": "running",
            "status": "review",
            "mounts": 2,
            "writable_mounts": 1,
            "networks": 2,
        })
    );
}

#[test]
fn coolify_application_is_reviewed_not_blocked() {
    assert_eq!(
        summary(COOLIFY_APP),
        json!({
            "id": "5a7e2c1d9f0b4e3a8c6d5b4a3f2e1d0c9b8a7f6e5d4c3b2a1f0e9d8c7b6a5f4e",
            "name": "app-x7k2m9",
            "source": "coolify",
            "state": "running",
            "status": "review",
            "mounts": 0,
            "writable_mounts": 0,
            "networks": 1,
        })
    );
}

#[test]
fn coolify_proxy_is_blocked() {
    assert_eq!(
        summary(COOLIFY_PROXY),
        json!({
            "id": "9c8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e0d9c8b",
            "name": "coolify-proxy",
            "source": "coolify",
            "state": "running",
            "status": "blocked",
            "mounts": 1,
            "writable_mounts": 1,
            "networks": 1,
        })
    );
}

#[test]
fn dokploy_application_is_reviewed() {
    assert_eq!(
        summary(DOKPLOY_APP),
        json!({
            "id": "b1c2d3e4f5061728394a5b6c7d8e9f0a1b2c3d4e5f6071829304a5b6c7d8e9f0",
            "name": "dokploy-site-1",
            "source": "dokploy",
            "state": "running",
            "status": "review",
            "mounts": 1,
            "writable_mounts": 1,
            "networks": 1,
        })
    );
}

#[test]
fn dokploy_traefik_with_no_labels_is_unknown_and_blocked_by_image() {
    // Empty labels map: no source prefix matches, but the traefik image and the
    // `dokploy-traefik` name still block it.
    assert_eq!(
        summary(DOKPLOY_TRAEFIK),
        json!({
            "id": "0e1d2c3b4a5968778695a4b3c2d1e0f9e8d7c6b5a4938271605f4e3d2c1b0a99",
            "name": "dokploy-traefik",
            "source": "unknown",
            "state": "exited",
            "status": "blocked",
            "mounts": 0,
            "writable_mounts": 0,
            "networks": 1,
        })
    );
}

#[test]
fn swarm_task_is_blocked_and_not_reported_as_compose() {
    assert_eq!(
        summary(SWARM_TASK),
        json!({
            "id": "7d6c5b4a39281706f5e4d3c2b1a09f8e7d6c5b4a39281706f5e4d3c2b1a09f8e",
            "name": "worker.1.abc123xyz",
            "source": "swarm",
            "state": "running",
            "status": "blocked",
            "mounts": 0,
            "writable_mounts": 0,
            "networks": 1,
        })
    );
}

#[test]
fn podman_container_uses_id_and_image_name_fallbacks() {
    // Synthetic shape: top-level `ID` instead of `Id`, no `Config.Image`, and
    // `ImageName` at the top level. The fallbacks must still produce a record.
    assert_eq!(
        summary(PODMAN_WEB),
        json!({
            "id": "4a3b2c1d0e9f8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c3d2e1f0a9b8c7d6e5f4a3b",
            "name": "web-pod",
            "source": "unknown",
            "state": "running",
            "status": "review",
            "mounts": 1,
            "writable_mounts": 1,
            "networks": 1,
        })
    );
}

#[test]
fn hoplet_system_container_is_excluded() {
    assert_eq!(
        summary(HOPLET_CADDY),
        json!({
            "id": "e5f4d3c2b1a0998877665544332211ffeeddccbbaa99887766554433221100f",
            "name": "hoplet-caddy",
            "source": "unknown",
            "state": "running",
            "status": "excluded",
            "mounts": 1,
            "writable_mounts": 1,
            "networks": 1,
        })
    );
}

#[test]
fn hoplet_exclusion_takes_precedence_over_blocking() {
    // A Hoplet-managed container running the traefik image is excluded, not blocked.
    let mut v = load(COMPOSE_WEB);
    v["Config"]["Image"] = json!("traefik:v3.1");
    v["Config"]["Labels"] = json!({ "hoplet.managed": "true" });
    let r = serde_json::to_value(inspect(&v).unwrap()).unwrap();
    assert_eq!(r["status"], "excluded");
    assert_eq!(r["source"], "unknown");
}

#[test]
fn hoplet_caddy_name_is_excluded_even_without_labels() {
    let mut v = load(COMPOSE_WEB);
    v["Name"] = json!("/hoplet-caddy");
    v["Config"]["Labels"] = json!({});
    let r = serde_json::to_value(inspect(&v).unwrap()).unwrap();
    assert_eq!(r["name"], "hoplet-caddy");
    assert_eq!(r["status"], "excluded");
}

#[test]
fn blocked_matches_exact_image_repository_not_substrings() {
    // Registry port and digest are stripped before comparing the repository.
    assert!(blocked(
        "web",
        "registry.example:5000/traefik@sha256:abc123",
        std::iter::empty::<&str>()
    ));
    assert!(blocked(
        "web",
        "ghcr.io/example/dokploy:1",
        std::iter::empty::<&str>()
    ));
    // Similar names are not the same repository.
    assert!(!blocked(
        "web",
        "ghcr.io/example/traefik-proxy:1",
        std::iter::empty::<&str>()
    ));
    assert!(!blocked(
        "web",
        "example.test/shop/coolify-docs:1",
        std::iter::empty::<&str>()
    ));
}

#[test]
fn blocked_matches_platform_container_names() {
    for name in [
        "coolify",
        "/coolify-redis",
        "coolify-realtime",
        "dokploy-postgres",
    ] {
        assert!(
            blocked(name, "example.test/app:1", std::iter::empty::<&str>()),
            "{name} should be blocked"
        );
    }
    assert!(!blocked(
        "coolify-db-backup-helper",
        "example.test/app:1",
        std::iter::empty::<&str>()
    ));
}

#[test]
fn blocked_matches_swarm_stack_and_kubernetes_labels() {
    assert!(blocked(
        "api",
        "example.test/api:1",
        ["io.kubernetes.pod.name"]
    ));
    assert!(blocked(
        "api",
        "example.test/api:1",
        ["com.docker.stack.namespace"]
    ));
    assert!(!blocked(
        "api",
        "example.test/api:1",
        ["com.docker.compose.project"]
    ));
}
