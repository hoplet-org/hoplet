//! `services.<name>.placement`: parse, render, patch, merge, schema and export.

use hoplet_api::{PlacementSpec, ProjectSpec, SpecPatchOp};
use hoplet_config::{
    Merge3Result, apply_patch_ops, diff, export_quadlet, json_schema_v2, merge3, normalize,
    parse_toml, patch_toml, render_v2, spec_hash, validate,
};
use serde_json::json;

const BASE: &str = r#"version = 2

[project]
name = "shop"

[services.web]
image = "nginx:1" # keep me
port = 80
"#;

fn spec(src: &str) -> ProjectSpec {
    parse_toml(src).unwrap().spec
}

fn placed(build: Option<&str>, run: Option<&str>) -> ProjectSpec {
    let mut s = spec(BASE);
    s.services.get_mut("web").unwrap().placement = Some(PlacementSpec {
        build: build.map(str::to_string),
        run: run.map(str::to_string),
    });
    s
}

fn placement_of(s: &ProjectSpec) -> Option<&PlacementSpec> {
    s.services["web"].placement.as_ref()
}

#[test]
fn parses_table_and_inline_forms() {
    let table = spec(&format!(
        "{BASE}\n[services.web.placement]\nbuild = \"builder\"\nrun = \"prod\"\n"
    ));
    let inline = spec(&format!(
        "{BASE}placement = {{ build = \"builder\", run = \"prod\" }}\n"
    ));
    assert_eq!(table, inline);
    assert_eq!(table, placed(Some("builder"), Some("prod")));
}

#[test]
fn rejects_invalid_placement() {
    for bad in [
        "placement = \"builder\"",
        "placement = { biuld = \"builder\" }",
        "placement = { build = 1 }",
        "placement = { build = \"  \" }",
    ] {
        let err = parse_toml(&format!("{BASE}{bad}\n")).unwrap_err();
        assert!(format!("{err:#}").contains("placement"), "{bad}: {err:#}");
    }
    let issues = validate(&placed(Some(""), None));
    assert!(
        issues
            .iter()
            .any(|i| i.path == "services.web.placement.build" && i.severity == "error")
    );
}

#[test]
fn omitted_and_empty_placement_keep_old_revisions() {
    let old = spec(BASE);
    assert!(placement_of(&old).is_none());
    assert!(!serde_json::to_string(&old).unwrap().contains("placement"));
    assert!(!render_v2(&old).contains("placement"));
    let empty = placed(None, None);
    assert_eq!(spec_hash(&empty), spec_hash(&old));
    assert!(placement_of(&normalize(&empty)).is_none());
    assert!(diff(&old, &empty).is_empty());
}

#[test]
fn render_round_trips() {
    for s in [
        placed(Some("builder"), None),
        placed(None, Some("prod")),
        placed(Some("builder"), Some("prod")),
    ] {
        assert_eq!(normalize(&spec(&render_v2(&s))), normalize(&s));
    }
}

#[test]
fn diff_and_patch_add_change_and_delete() {
    let none = spec(BASE);
    let both = placed(Some("builder"), Some("prod"));
    let changes = diff(&none, &both);
    let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(
        paths,
        ["services.web.placement.build", "services.web.placement.run"]
    );

    let added = patch_toml(BASE, &changes, None).unwrap();
    assert!(added.contains("# keep me"), "{added}");
    assert_eq!(normalize(&spec(&added)), normalize(&both));

    let other = placed(Some("builder2"), Some("prod"));
    let changed = patch_toml(&added, &diff(&both, &other), None).unwrap();
    assert_eq!(normalize(&spec(&changed)), normalize(&other));

    let removed = patch_toml(&changed, &diff(&other, &none), None).unwrap();
    assert_eq!(removed, BASE);

    let table = format!("{BASE}\n[services.web.placement]\nbuild = \"builder\" # why\n");
    let unrelated = patch_toml(
        &table,
        &diff(
            &spec(&table),
            &apply_patch_ops(
                &spec(&table),
                &[SpecPatchOp {
                    path: "services.web.port".into(),
                    value: Some(json!(81)),
                }],
            )
            .unwrap(),
        ),
        None,
    )
    .unwrap();
    assert!(
        unrelated.contains("build = \"builder\" # why"),
        "{unrelated}"
    );
    let gone = patch_toml(&table, &diff(&spec(&table), &none), None).unwrap();
    assert!(!gone.contains("placement"), "{gone}");
}

#[test]
fn service_named_placement_still_patches() {
    let src = BASE.replace("services.web", "services.placement");
    let next = apply_patch_ops(
        &spec(&src),
        &[SpecPatchOp {
            path: "services.placement.port".into(),
            value: Some(json!(81)),
        }],
    )
    .unwrap();
    let out = patch_toml(&src, &diff(&spec(&src), &next), None).unwrap();
    assert_eq!(out, src.replace("port = 80", "port = 81"));
}

#[test]
fn patch_ops_remove_the_last_field() {
    let next = apply_patch_ops(
        &placed(Some("builder"), None),
        &[SpecPatchOp {
            path: "services.web.placement.build".into(),
            value: None,
        }],
    )
    .unwrap();
    assert!(placement_of(&next).is_none());
}

#[test]
fn merges_three_ways() {
    let none = spec(BASE);
    let build = placed(Some("builder"), None);
    let run = placed(None, Some("prod"));

    let Merge3Result::Merged { spec: merged, .. } = merge3(&none, &build, &run, 1, 2, None) else {
        panic!("independent edits must merge");
    };
    assert_eq!(
        placement_of(&merged),
        placement_of(&placed(Some("builder"), Some("prod")))
    );

    let Merge3Result::Merged { spec: merged, .. } = merge3(&build, &build, &none, 1, 2, None)
    else {
        panic!("one-sided deletion must merge");
    };
    assert!(placement_of(&merged).is_none());

    let other = placed(Some("builder2"), None);
    for (local, remote) in [(&other, &none), (&none, &other)] {
        let Merge3Result::Conflict { conflict, .. } = merge3(&build, local, remote, 1, 2, None)
        else {
            panic!("delete against change must conflict");
        };
        assert_eq!(conflict.conflicts[0].path, "services.web.placement.build");
    }
}

#[test]
fn schema_describes_placement() {
    let schema = json_schema_v2();
    let placement =
        &schema["properties"]["services"]["additionalProperties"]["properties"]["placement"];
    assert_eq!(placement["additionalProperties"], json!(false));
    assert_eq!(placement["properties"]["build"]["type"], json!("string"));
    assert_eq!(placement["properties"]["run"]["type"], json!("string"));
}

#[test]
fn quadlet_export_refuses_placed_services() {
    let err = export_quadlet(&placed(Some("builder"), None), None).unwrap_err();
    assert!(err.to_string().contains("services.web.placement"), "{err}");
    assert!(export_quadlet(&placed(None, None), None).is_ok());
    assert!(export_quadlet(&placed(None, Some("prod")), Some("other")).is_ok());
}

#[test]
fn rejects_misspelled_json_target() {
    assert!(serde_json::from_value::<PlacementSpec>(json!({"buid": "builder"})).is_err());
}
