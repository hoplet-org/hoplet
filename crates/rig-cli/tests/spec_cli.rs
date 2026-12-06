use std::process::Command;

fn rig_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rig"))
}

#[test]
fn init_validate_schema_and_export_quadlet() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"name":"demo-next","dependencies":{"next":"15.0.0","react":"19.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("next.config.mjs"),
        "export default { output: 'standalone' }\n",
    )
    .unwrap();

    let out = rig_bin()
        .current_dir(dir.path())
        .args(["init", "--project", "demo", "--service", "web"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "rig init failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let toml = std::fs::read_to_string(dir.path().join("rig.toml")).unwrap();
    assert!(toml.contains("version = 2"));
    assert!(toml.contains("framework = \"nextjs\""));

    let out = rig_bin()
        .current_dir(dir.path())
        .args(["config", "validate"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "rig config validate failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let out = rig_bin()
        .current_dir(dir.path())
        .args(["config", "schema"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let schema: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(schema["properties"]["services"].is_object());

    let out = rig_bin()
        .current_dir(dir.path())
        .args(["export", "quadlet"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let quadlet = String::from_utf8_lossy(&out.stdout);
    assert!(quadlet.contains("[Container]"));
}

#[test]
fn config_migrate_preserves_comments() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("rig.toml"),
        "# keep this header\napp = \"web\"\nproject = \"prod\"\nport = 3000\n",
    )
    .unwrap();

    let out = rig_bin()
        .current_dir(dir.path())
        .args(["config", "migrate", "--write"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "rig config migrate failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let migrated = std::fs::read_to_string(dir.path().join("rig.toml")).unwrap();
    assert!(migrated.contains("# keep this header"));
    assert!(migrated.contains("version = 2"));
}
