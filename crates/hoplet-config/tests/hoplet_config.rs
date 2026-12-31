use std::path::Path;

use hoplet_api::{Access, PackageManager, ServiceKind, SpecChange, SpecPatchOp, TlsMode};
use hoplet_config::{
    Merge3Result, apply_patch_ops, detect_dir, diff, export_quadlet, json_schema_v2, merge3,
    migrate_v1_to_v2, normalize, parse_toml, patch_toml, render_v2, resolve_conflicts, spec_hash,
    validate,
};
use serde_json::json;

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

const PREVIEW_CONFIG: &str =
    "version = 2\n[project]\nname = \"demo\"\n[previews]\ndomain = \"example.test\"\n";

#[test]
fn preview_domain_options_round_trip_merge_and_remove() {
    let base = parse_toml(PREVIEW_CONFIG).unwrap().spec;
    assert_eq!(
        spec_hash(&base),
        "sha256:6972c110b3df9273d90aa5f8ba93a0ac116fa345a26a7ee580a5e3c1dfe0fbe3"
    );
    let local = parse_toml(&format!("{PREVIEW_CONFIG}tls_mode = \"internal\"\n"))
        .unwrap()
        .spec;
    let remote = parse_toml(&format!("{PREVIEW_CONFIG}access = \"tailscale\"\n"))
        .unwrap()
        .spec;
    let Merge3Result::Merged { spec, .. } = merge3(&base, &local, &remote, 1, 2, None) else {
        panic!("independent preview domain options should merge");
    };
    assert_eq!(
        spec.previews.as_ref().unwrap().tls_mode,
        Some(TlsMode::Internal)
    );
    assert_eq!(
        spec.previews.as_ref().unwrap().access,
        Some(Access::Tailscale)
    );
    assert_eq!(parse_toml(&render_v2(&spec)).unwrap().spec, spec);

    let changes = diff(&base, &spec);
    let patched_toml = patch_toml(PREVIEW_CONFIG, &changes, None).unwrap();
    assert_eq!(parse_toml(&patched_toml).unwrap().spec, spec);
    let remove: Vec<_> = changes
        .into_iter()
        .map(|change| SpecPatchOp {
            path: change.path,
            value: None,
        })
        .collect();
    assert_eq!(remove.len(), 2);
    assert_eq!(
        spec_hash(&apply_patch_ops(&spec, &remove).unwrap()),
        spec_hash(&base)
    );
}

#[test]
fn preview_domain_options_validate_access_and_tls_values() {
    for value in [
        "access = \"local\"",
        "access = true",
        "tls_mode = \"invalid\"",
    ] {
        assert!(parse_toml(&format!("{PREVIEW_CONFIG}{value}\n")).is_err());
    }
    let mut spec = parse_toml(PREVIEW_CONFIG).unwrap().spec;
    spec.previews.as_mut().unwrap().access = Some(Access::Local);
    assert!(
        validate(&spec)
            .iter()
            .any(|i| i.path == "previews.access" && i.severity == "error")
    );

    let schema = json_schema_v2();
    let preview = &schema["properties"]["previews"]["properties"];
    assert_eq!(
        preview["access"]["enum"],
        json!(["public", "lan", "tailscale"])
    );
    assert_eq!(
        preview["tls_mode"]["enum"],
        json!(["auto", "internal", "off", "tailscale"])
    );
}

#[test]
fn detects_all_framework_fixtures() {
    let next = detect_dir(&fixture("next"));
    assert_eq!(next.framework_id, "nextjs");
    assert_eq!(next.kind, ServiceKind::Server);
    assert_eq!(next.package_manager, Some(PackageManager::Pnpm));
    assert_eq!(next.port, 3000);
    assert_eq!(next.health.grace_secs, 30);
    assert!(next.hints.iter().any(|h| h.code == "nextjs_standalone"));
    assert_eq!(
        next.release_cmd.as_deref(),
        Some("pnpm prisma migrate deploy")
    );

    let next_export = detect_dir(&fixture("next-export"));
    assert_eq!(next_export.framework_id, "nextjs");
    assert_eq!(next_export.kind, ServiceKind::Static);
    assert_eq!(next_export.static_output.as_deref(), Some("out"));

    let vite = detect_dir(&fixture("vite"));
    assert_eq!(vite.framework_id, "vite");
    assert_eq!(vite.kind, ServiceKind::Static);
    assert_eq!(vite.static_output.as_deref(), Some("dist"));
    assert!(vite.spa);
    assert!(vite.build_env_prefixes.contains(&"VITE_".to_string()));

    let nest = detect_dir(&fixture("nest"));
    assert_eq!(nest.framework_id, "nestjs");
    assert_eq!(nest.start_cmd.as_deref(), Some("node dist/main"));
    assert_eq!(nest.port, 3000);

    let flask = detect_dir(&fixture("flask"));
    assert_eq!(flask.framework_id, "flask");
    assert_eq!(flask.port, 8000);
    assert!(flask.start_cmd.as_deref().unwrap().contains("gunicorn"));
    assert!(flask.start_cmd.as_deref().unwrap().contains("app:app"));

    let fastapi = detect_dir(&fixture("fastapi"));
    assert_eq!(fastapi.framework_id, "fastapi");
    assert_eq!(fastapi.port, 8000);
    assert!(
        fastapi
            .start_cmd
            .as_deref()
            .unwrap()
            .contains("uvicorn main:app")
    );

    let django = detect_dir(&fixture("django"));
    assert_eq!(django.framework_id, "django");
    assert_eq!(django.port, 8000);
    assert_eq!(
        django.build_cmd.as_deref(),
        Some("python manage.py collectstatic --noinput")
    );
    assert_eq!(
        django.release_cmd.as_deref(),
        Some("python manage.py migrate --noinput")
    );
    assert!(django.start_cmd.as_deref().unwrap().contains("acme.wsgi"));
}

const SAMPLE_V2: &str = r#"#:schema https://raw.githubusercontent.com/hoplet-org/hoplet/main/docs/public/schema/hoplet.v2.json
version = 2

[project]
name   = "acme"
server = "prod"              # saved CLI context

[defaults]
memory      = { high = "384M", max = "512M" }
sleep_after = "off"

# --- Next.js frontend --------------------------------------------------------
[services.web]
source    = "./apps/web"     # monorepo path
framework = "nextjs"
build     = "pnpm build"
start     = "node .next/standalone/server.js"
port      = 3000
domains   = ["acme.com", "www.acme.com"]
health    = { path = "/api/health", grace = "30s" }
memory    = { high = "448M", max = "640M" }   # cgroup v2 limits
cpu       = 0.5
release   = "pnpm prisma migrate deploy"

[services.web.env]
NODE_ENV     = "production"
API_URL      = "${services.api.url}"
DATABASE_URL = "${databases.db.url}"
STRIPE_KEY   = "vault:prod/stripe_key"

[services.web.build_env]
NEXT_PUBLIC_SITE = "https://acme.com"

[services.api]
source    = "./apps/api"
framework = "django"
port      = 8000
domains   = ["api.acme.com"]
volumes   = ["media:/app/media"]

[services.worker]
from   = "api"
start  = "celery -A acme worker -l info"
memory = { max = "256M" }

[services.site]
source  = "./apps/site"
static  = { output = "dist", spa = false }
domains = ["about.acme.com"]

[databases.db]
engine  = "postgres"
version = "16"
memory  = { max = "512M" }
backups = { schedule = "daily", keep = 7 }

[previews]
domain      = "preview.acme.com"
services    = ["web", "api"]
sleep_after = "10m"
ttl         = "7d"
memory      = { max = "384M" }

[previews.env]
DATABASE_URL = "vault:preview/db_url"
STRIPE_KEY   = "vault:preview/stripe_key"

[services.web.runtime]
shm_size = "256M"
"#;

#[test]
fn parses_normalizes_validates_and_exports_full_v2_spec() {
    let parsed = parse_toml(SAMPLE_V2).unwrap();
    assert_eq!(parsed.format_version, 2);
    assert_eq!(parsed.spec.project.name, "acme");
    assert_eq!(parsed.spec.services.len(), 4);
    assert_eq!(parsed.spec.databases.len(), 1);

    let issues = validate(&parsed.spec);
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");

    // Render and re-parse must produce identical spec_hash.
    let rendered = render_v2(&parsed.spec);
    let reparsed = parse_toml(&rendered).unwrap();
    assert_eq!(spec_hash(&parsed.spec), spec_hash(&reparsed.spec));

    // Quadlet export produces network + 3 server containers (static site skipped) + volume.
    let units = export_quadlet(&parsed.spec, None).unwrap();
    assert!(units.iter().any(|u| u.filename == "hoplet-acme.network"));
    assert!(
        units
            .iter()
            .any(|u| u.filename == "hoplet-acme-web.container")
    );
    assert!(
        units
            .iter()
            .any(|u| u.filename == "hoplet-acme-api.container")
    );
    assert!(
        units
            .iter()
            .any(|u| u.filename == "hoplet-acme-worker.container")
    );
    assert!(
        !units
            .iter()
            .any(|u| u.filename == "hoplet-acme-site.container")
    );
    assert!(
        units
            .iter()
            .any(|u| u.filename == "hoplet-acme-media.volume")
    );

    let schema = json_schema_v2();
    assert_eq!(
        schema["$id"],
        "https://raw.githubusercontent.com/hoplet-org/hoplet/main/docs/public/schema/hoplet.v2.json"
    );
}

#[test]
fn validation_catches_plaintext_secrets_and_public_build_env_vault() {
    let bad = r#"
version = 2
[project]
name = "acme"

[services.web]
source = "."
memory = { high = "1G", max = "512M" }

[services.web.env]
STRIPE_SECRET = "sk_live_supersecretvalue12345"
BAD_REF = "${services.missing.url}"

[services.web.build_env]
NEXT_PUBLIC_SECRET = "vault:prod/stripe"
"#;
    let parsed = parse_toml(bad).unwrap();
    let issues = validate(&parsed.spec);
    assert!(issues.iter().any(|i| i.path == "services.web.memory"));
    assert!(
        issues
            .iter()
            .any(|i| i.path == "services.web.env.STRIPE_SECRET")
    );
    assert!(issues.iter().any(|i| i.path == "services.web.env.BAD_REF"));
    assert!(
        issues
            .iter()
            .any(|i| i.path == "services.web.build_env.NEXT_PUBLIC_SECRET")
    );
}

#[test]
fn patch_invariants_preserve_comments_whitespace_and_crlf() {
    // 1. Empty patch is byte-for-byte identical.
    assert_eq!(patch_toml(SAMPLE_V2, &[], None).unwrap(), SAMPLE_V2);

    // 2. Semantic equality: 640M == 671088640 -> no rewrite.
    let noop_change = vec![SpecChange {
        path: "services.web.memory.max".into(),
        op: "change".into(),
        old: Some(json!(640 * 1024 * 1024u64)),
        new: Some(json!(640 * 1024 * 1024u64)),
    }];
    assert_eq!(
        patch_toml(SAMPLE_V2, &noop_change, None).unwrap(),
        SAMPLE_V2
    );

    // 3. Patching memory.max preserves trailing comment and untouched sections.
    let change = vec![SpecChange {
        path: "services.web.memory.max".into(),
        op: "change".into(),
        old: Some(json!(640 * 1024 * 1024u64)),
        new: Some(json!(768 * 1024 * 1024u64)),
    }];
    let patched = patch_toml(SAMPLE_V2, &change, Some("desktop · 2026-11-25")).unwrap();
    assert!(patched.contains("# --- Next.js frontend"));
    assert!(patched.contains("# cgroup v2 limits"));
    assert!(patched.contains("768M"));
    assert!(patched.contains("448M"));

    // Round-trip invariant: parse(patch(doc, d)) == apply(spec, d).
    let parsed_patched = parse_toml(&patched).unwrap().spec;
    let base_spec = parse_toml(SAMPLE_V2).unwrap().spec;
    let applied = apply_patch_ops(
        &base_spec,
        &[hoplet_api::SpecPatchOp {
            path: "services.web.memory.max".into(),
            value: Some(json!(768 * 1024 * 1024u64)),
        }],
    )
    .unwrap();
    assert_eq!(spec_hash(&parsed_patched), spec_hash(&applied));

    // 4. CRLF preserved.
    let crlf_src = SAMPLE_V2.replace('\n', "\r\n");
    let crlf_patched = patch_toml(&crlf_src, &change, None).unwrap();
    assert!(crlf_patched.contains("\r\n"));
    assert!(!crlf_patched.replace("\r\n", "").contains('\n'));
}

#[test]
fn merge3_laws_set_merge_and_conflict_resolution() {
    let base = normalize(&parse_toml(SAMPLE_V2).unwrap().spec);
    let local = apply_patch_ops(
        &base,
        &[
            hoplet_api::SpecPatchOp {
                path: "services.web.memory.max".into(),
                value: Some(json!("768M")),
            },
            hoplet_api::SpecPatchOp {
                path: "services.web.domains".into(),
                value: Some(json!(["acme.com", "www.acme.com", "local.acme.com"])),
            },
        ],
    )
    .unwrap();
    let remote = apply_patch_ops(
        &base,
        &[
            hoplet_api::SpecPatchOp {
                path: "services.api.port".into(),
                value: Some(json!(9000)),
            },
            hoplet_api::SpecPatchOp {
                path: "services.web.domains".into(),
                value: Some(json!(["acme.com", "www.acme.com", "remote.acme.com"])),
            },
        ],
    )
    .unwrap();

    // Law 1: merge3(b, b, r) = r
    match merge3(&base, &base, &remote, 1, 2, None) {
        Merge3Result::Merged { spec, .. } => assert_eq!(spec_hash(&spec), spec_hash(&remote)),
        _ => panic!("expected clean merge"),
    }
    // Law 2: merge3(b, l, b) = l
    match merge3(&base, &local, &base, 1, 1, None) {
        Merge3Result::Merged { spec, .. } => assert_eq!(spec_hash(&spec), spec_hash(&local)),
        _ => panic!("expected clean merge"),
    }
    // Non-overlapping fields + element-wise domain union auto-merge cleanly!
    match merge3(&base, &local, &remote, 1, 2, None) {
        Merge3Result::Merged { spec, .. } => {
            assert_eq!(spec.services["api"].port, Some(9000));
            assert_eq!(
                spec.services["web"].memory.as_ref().unwrap().max_bytes,
                Some(768 * 1024 * 1024)
            );
            let doms = &spec.services["web"].domains;
            assert!(doms.contains(&"local.acme.com".to_string()));
            assert!(doms.contains(&"remote.acme.com".to_string()));
        }
        Merge3Result::Conflict { conflict, .. } => {
            panic!("unexpected conflict: {conflict:?}")
        }
    }

    // Real conflict on same field (memory.max: 768M local vs 1G remote).
    let remote_conflict = apply_patch_ops(
        &base,
        &[hoplet_api::SpecPatchOp {
            path: "services.web.memory.max".into(),
            value: Some(json!("1G")),
        }],
    )
    .unwrap();
    match merge3(&base, &local, &remote_conflict, 14, 16, None) {
        Merge3Result::Conflict { conflict, .. } => {
            assert_eq!(conflict.conflicts.len(), 1);
            assert_eq!(conflict.conflicts[0].path, "services.web.memory.max");
            let mut fields = std::collections::BTreeMap::new();
            fields.insert("services.web.memory.max".into(), "local".into());
            let resolved = resolve_conflicts(
                &base,
                &local,
                &remote_conflict,
                "per_field",
                Some(&fields),
                None,
            )
            .unwrap();
            assert_eq!(
                resolved.services["web"].memory.as_ref().unwrap().max_bytes,
                Some(768 * 1024 * 1024)
            );
        }
        Merge3Result::Merged { .. } => panic!("expected conflict"),
    }
}

#[test]
fn migrates_v1_hoplet_toml_preserving_comments() {
    let v1 = r#"# My web app
app = "web"
# Project grouping
project = "acme"
context = "prod"
port = 3000
# Keep 512M cap
memory_mb = 512
domains = ["acme.com"]
"#;
    let parsed_v1 = parse_toml(v1).unwrap();
    assert_eq!(parsed_v1.format_version, 1);
    assert_eq!(parsed_v1.spec.project.name, "acme");
    assert_eq!(parsed_v1.spec.services["web"].port, Some(3000));

    let v2_text = migrate_v1_to_v2(v1).unwrap();
    assert!(v2_text.contains("version = 2"));
    assert!(v2_text.contains("# My web app"));
    assert!(v2_text.contains("# Keep 512M cap"));
    let parsed_v2 = parse_toml(&v2_text).unwrap();
    assert_eq!(parsed_v2.format_version, 2);
    assert!(diff(&parsed_v1.spec, &parsed_v2.spec).is_empty());
}

#[test]
fn diff_and_patch_round_trip_build_type_and_compose_fields() {
    let before_toml = r#"
version = 2
[project]
name = "compose-demo"

[services.web]
source = "."
build_type = "compose"
compose_path = "compose.yaml"
compose_service = "app"
port = 3000
"#;
    let after_toml = r#"
version = 2
[project]
name = "compose-demo"

[services.web]
source = "."
build_type = "dockerfile"
compose_path = "other.yaml"
compose_service = "worker"
port = 3000
"#;
    let before = parse_toml(before_toml).unwrap().spec;
    let after = parse_toml(after_toml).unwrap().spec;
    let changes = diff(&before, &after);
    assert_eq!(
        changes.len(),
        3,
        "expected 3 compose/build_type changes: {changes:?}"
    );
    assert!(changes.iter().any(|c| c.path == "services.web.build_type"));
    assert!(
        changes
            .iter()
            .any(|c| c.path == "services.web.compose_path")
    );
    assert!(
        changes
            .iter()
            .any(|c| c.path == "services.web.compose_service")
    );

    let ops: Vec<SpecPatchOp> = changes
        .iter()
        .map(|c| SpecPatchOp {
            path: c.path.clone(),
            value: c.new.clone(),
        })
        .collect();
    let applied = apply_patch_ops(&before, &ops).unwrap();
    assert_eq!(spec_hash(&applied), spec_hash(&after));

    let patched_toml = patch_toml(before_toml, &changes, None).unwrap();
    let reparsed = parse_toml(&patched_toml).unwrap().spec;
    assert_eq!(spec_hash(&reparsed), spec_hash(&after));
}

#[test]
fn parse_rejects_unknown_keys_with_typo_suggestions() {
    let typo_port = r#"
version = 2
[project]
name = "demo"

[services.web]
source = "."
ports = 8080
"#;
    let err = parse_toml(typo_port).unwrap_err().to_string();
    assert!(
        err.contains("unknown key `ports`"),
        "unexpected error: {err}"
    );
    assert!(
        err.contains("did you mean `port`?"),
        "expected typo suggestion: {err}"
    );

    let typo_root = r#"
version = 2
[projects]
name = "demo"
"#;
    let err = parse_toml(typo_root).unwrap_err().to_string();
    assert!(
        err.contains("unknown key `projects`"),
        "unexpected error: {err}"
    );
    assert!(
        err.contains("did you mean `project`?"),
        "expected typo suggestion: {err}"
    );
}

#[test]
fn merge3_preserves_all_fields_on_delete_vs_modify_conflict() {
    let base_toml = r#"
version = 2
[project]
name = "demo"

[services.web]
image = "nginx:alpine"
port = 8080
volumes = ["data:/data"]

[services.web.env]
NODE_ENV = "production"
"#;
    let base = normalize(&parse_toml(base_toml).unwrap().spec);
    let mut local = base.clone();
    local.services.remove("web");
    let remote = apply_patch_ops(
        &base,
        &[SpecPatchOp {
            path: "services.web.port".into(),
            value: Some(json!(9090)),
        }],
    )
    .unwrap();

    match merge3(&base, &local, &remote, 1, 2, None) {
        Merge3Result::Conflict { conflict, .. } => {
            assert_eq!(conflict.conflicts.len(), 1);
            assert_eq!(conflict.conflicts[0].path, "services.web");
            let mut picks = std::collections::BTreeMap::new();
            picks.insert("services.web".into(), "remote".into());
            let kept =
                resolve_conflicts(&base, &local, &remote, "per_field", Some(&picks), None).unwrap();
            let web = kept.services.get("web").expect("web service preserved");
            assert_eq!(web.port, Some(9090));
            assert_eq!(web.volumes, vec!["data:/data".to_string()]);
            assert_eq!(
                web.env.get("NODE_ENV").map(String::as_str),
                Some("production")
            );
            assert!(web.source.is_some());

            picks.insert("services.web".into(), "local".into());
            let deleted =
                resolve_conflicts(&base, &local, &remote, "per_field", Some(&picks), None).unwrap();
            assert!(!deleted.services.contains_key("web"));
        }
        Merge3Result::Merged { .. } => panic!("expected delete-vs-modify conflict"),
    }
}

#[test]
fn patch_toml_prunes_empty_service_tables_after_deletion() {
    let before = r#"version = 2
[project]
name = "demo"

[services.web]
image = "nginx:alpine"
port = 8080

[services.web.env]
FOO = "bar"

[services.api]
image = "node:22"
port = 3000
"#;
    let spec_before = parse_toml(before).unwrap().spec;
    let mut spec_after = spec_before.clone();
    spec_after.services.remove("web");
    let changes = diff(&spec_before, &spec_after);
    let patched = patch_toml(before, &changes, None).unwrap();
    assert!(
        !patched.contains("[services.web]"),
        "empty [services.web] leaked:\n{patched}"
    );
    assert!(
        !patched.contains("[services.web.env]"),
        "empty [services.web.env] leaked:\n{patched}"
    );
    assert!(patched.contains("[services.api]"));
}

#[test]
fn detect_node_backend_beats_vite_dev_dep_and_python_checks_gunicorn() {
    let mut files = std::collections::BTreeMap::new();
    files.insert(
        "package.json".into(),
        r#"{"dependencies":{"express":"^4.19.0"},"devDependencies":{"vite":"^5.0.0"},"scripts":{"start":"node server.js"}}"#.into(),
    );
    let report = hoplet_config::detect_from_map(&files);
    assert_eq!(report.framework_id, "express");
    assert_eq!(report.kind, ServiceKind::Server);
    assert_eq!(report.port, 3000);

    let mut py_files = std::collections::BTreeMap::new();
    py_files.insert("requirements.txt".into(), "flask==3.1.0\n".into());
    py_files.insert(
        "app.py".into(),
        "from flask import Flask\napp = Flask(__name__)\n".into(),
    );
    let flask_report = hoplet_config::detect_from_map(&py_files);
    assert_eq!(flask_report.framework_id, "flask");
    assert!(
        flask_report
            .hints
            .iter()
            .any(|h| h.code == "missing_gunicorn")
    );
    assert!(
        !flask_report
            .start_cmd
            .as_deref()
            .unwrap()
            .contains("gunicorn")
    );
}

#[test]
fn backup_schedules_are_checked_before_they_are_accepted() {
    use hoplet_config::parse_backup_schedule;
    assert_eq!(parse_backup_schedule("daily").unwrap(), 86_400);
    assert_eq!(parse_backup_schedule("Weekly").unwrap(), 604_800);
    assert_eq!(parse_backup_schedule("6h").unwrap(), 21_600);
    for bad in ["", "off", "10m", "0 3 * * *", "sometimes"] {
        assert!(parse_backup_schedule(bad).is_err(), "{bad}");
    }

    let toml = |backups: &str| {
        format!(
            "version = 2\n[project]\nname = \"acme\"\n[databases.db]\nengine = \"postgres\"\nbackups = {backups}\n"
        )
    };
    let issues = |backups: &str| {
        let parsed = hoplet_config::parse_toml(&toml(backups)).unwrap();
        hoplet_config::validate(&parsed.spec)
            .into_iter()
            .map(|i| i.path)
            .filter(|p| p.contains("backups"))
            .collect::<Vec<_>>()
    };
    assert!(issues("{ schedule = \"daily\", keep = 7 }").is_empty());
    assert_eq!(
        issues("{ schedule = \"0 3 * * *\", keep = 7 }"),
        ["databases.db.backups.schedule"]
    );
    assert_eq!(
        issues("{ schedule = \"daily\", keep = 0 }"),
        ["databases.db.backups.keep"]
    );
}
