//! Missing, null and wrongly-typed fields in runtime inspect payloads.
//!
//! `inspect` returns `None` when a field it needs to identify or count the
//! container is absent or the wrong JSON type. These tests pin that contract,
//! starting from the synthetic Compose fixture and mutating one field at a time.

use hoplet_migrate::inspect;
use serde_json::{Value, json};

const COMPOSE_WEB: &str = include_str!("fixtures/compose_web.json");

fn base() -> Value {
    serde_json::from_str(COMPOSE_WEB).expect("fixture is valid JSON")
}

/// Remove the value at a JSON pointer (e.g. `/Config/Image`).
fn remove(v: &mut Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').expect("pointer has a key");
    v.pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .expect("parent is an object")
        .remove(key);
}

/// Set the value at a JSON pointer, creating or replacing the key.
fn set(v: &mut Value, pointer: &str, value: Value) {
    let (parent, key) = pointer.rsplit_once('/').expect("pointer has a key");
    v.pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .expect("parent is an object")
        .insert(key.to_string(), value);
}

#[test]
fn base_fixture_is_inspectable() {
    assert!(inspect(&base()).is_some());
}

#[test]
fn missing_id_is_rejected() {
    let mut v = base();
    remove(&mut v, "/Id");
    assert!(inspect(&v).is_none());
}

#[test]
fn non_string_id_without_fallback_is_rejected() {
    let mut v = base();
    set(&mut v, "/Id", json!(12345));
    assert!(inspect(&v).is_none());
}

#[test]
fn uppercase_id_is_used_when_lowercase_is_not_a_string() {
    let mut v = base();
    set(&mut v, "/Id", json!(12345));
    set(&mut v, "/ID", json!("fallback-id"));
    let r = serde_json::to_value(inspect(&v).unwrap()).unwrap();
    assert_eq!(r["id"], "fallback-id");
}

#[test]
fn missing_name_is_rejected() {
    let mut v = base();
    remove(&mut v, "/Name");
    assert!(inspect(&v).is_none());
}

#[test]
fn null_name_is_rejected() {
    let mut v = base();
    set(&mut v, "/Name", Value::Null);
    assert!(inspect(&v).is_none());
}

#[test]
fn missing_image_is_rejected_when_image_name_is_also_absent() {
    let mut v = base();
    remove(&mut v, "/Config/Image");
    assert!(inspect(&v).is_none());
}

#[test]
fn image_name_is_used_when_config_image_is_absent() {
    let mut v = base();
    remove(&mut v, "/Config/Image");
    set(
        &mut v,
        "/ImageName",
        json!("example.test/shop/web:fallback"),
    );
    assert!(inspect(&v).is_some());
}

#[test]
fn missing_config_is_rejected() {
    let mut v = base();
    remove(&mut v, "/Config");
    assert!(inspect(&v).is_none());
}

#[test]
fn missing_labels_key_is_rejected() {
    let mut v = base();
    remove(&mut v, "/Config/Labels");
    assert!(inspect(&v).is_none());
}

#[test]
fn array_labels_are_rejected() {
    let mut v = base();
    set(
        &mut v,
        "/Config/Labels",
        json!(["com.docker.compose.project=shop"]),
    );
    assert!(inspect(&v).is_none());
}

#[test]
fn string_labels_are_rejected() {
    let mut v = base();
    set(
        &mut v,
        "/Config/Labels",
        json!("com.docker.compose.project=shop"),
    );
    assert!(inspect(&v).is_none());
}

#[test]
fn null_labels_are_accepted_as_unknown_source() {
    let mut v = base();
    set(&mut v, "/Config/Labels", Value::Null);
    let r = serde_json::to_value(inspect(&v).unwrap()).unwrap();
    assert_eq!(r["source"], "unknown");
    assert_eq!(r["status"], "review");
}

#[test]
fn missing_mounts_is_rejected() {
    let mut v = base();
    remove(&mut v, "/Mounts");
    assert!(inspect(&v).is_none());
}

#[test]
fn null_or_object_mounts_are_rejected() {
    let mut v = base();
    set(&mut v, "/Mounts", Value::Null);
    assert!(inspect(&v).is_none());

    let mut v = base();
    set(&mut v, "/Mounts", json!({ "Destination": "/app" }));
    assert!(inspect(&v).is_none());
}

#[test]
fn mount_without_rw_key_counts_as_writable() {
    // Only an explicit `"RW": false` is read-only; absence is treated as writable.
    let mut v = base();
    set(
        &mut v,
        "/Mounts",
        json!([
            { "Type": "bind", "Source": "/x", "Destination": "/a" },
            { "Type": "bind", "Source": "/y", "Destination": "/b", "RW": null },
            { "Type": "bind", "Source": "/z", "Destination": "/c", "RW": false }
        ]),
    );
    let r = serde_json::to_value(inspect(&v).unwrap()).unwrap();
    assert_eq!(r["mounts"], 3);
    assert_eq!(r["writable_mounts"], 2);
}

#[test]
fn missing_network_settings_is_rejected() {
    let mut v = base();
    remove(&mut v, "/NetworkSettings");
    assert!(inspect(&v).is_none());
}

#[test]
fn null_or_array_networks_are_rejected() {
    let mut v = base();
    set(&mut v, "/NetworkSettings/Networks", Value::Null);
    assert!(inspect(&v).is_none());

    let mut v = base();
    set(&mut v, "/NetworkSettings/Networks", json!(["shop_default"]));
    assert!(inspect(&v).is_none());
}

#[test]
fn empty_networks_object_counts_as_zero() {
    let mut v = base();
    set(&mut v, "/NetworkSettings/Networks", json!({}));
    let r = serde_json::to_value(inspect(&v).unwrap()).unwrap();
    assert_eq!(r["networks"], 0);
}

#[test]
fn missing_state_is_rejected() {
    let mut v = base();
    remove(&mut v, "/State");
    assert!(inspect(&v).is_none());
}

#[test]
fn missing_or_non_string_state_status_is_rejected() {
    let mut v = base();
    remove(&mut v, "/State/Status");
    assert!(inspect(&v).is_none());

    let mut v = base();
    set(&mut v, "/State/Status", json!(1));
    assert!(inspect(&v).is_none());
}
