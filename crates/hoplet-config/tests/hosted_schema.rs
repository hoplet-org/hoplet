//! The website serves the schema that generated `hoplet.toml` files link to.

#[test]
fn hosted_schema_matches_the_code() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/public/schema/hoplet.v2.json"
    );
    let hosted: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        hosted,
        hoplet_config::json_schema_v2(),
        "run `cargo run -p hoplet-cli -- config schema > docs/public/schema/hoplet.v2.json`"
    );
}
