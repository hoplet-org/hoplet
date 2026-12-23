//! Pure-Rust zero-config framework & runtime detector.
//!
//! Runs client-side (CLI/Desktop, instant & offline) and server-side (`POST /api/v1/detect`).
//! Never executes repository code — reads only well-known manifest files.

use std::{collections::BTreeMap, path::Path};

use hoplet_api::{
    DetectConfidence, DetectHint, DetectReport, HealthDefaults, PackageManager, ServiceKind,
    ServiceSourceSpec, ServiceSpec, StaticSiteSpec,
};
use serde_json::Value;

/// Manifest files read during detection.
pub const MANIFEST_FILES: &[&str] = &[
    "Dockerfile",
    "Containerfile",
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yml",
    "compose.yaml",
    "package.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "package-lock.json",
    "next.config.js",
    "next.config.mjs",
    "next.config.ts",
    "next.config.cjs",
    "vite.config.js",
    "vite.config.ts",
    "vite.config.mjs",
    "vite.config.mts",
    "nest-cli.json",
    "astro.config.mjs",
    "astro.config.ts",
    "astro.config.js",
    "svelte.config.js",
    "svelte.config.ts",
    "nuxt.config.ts",
    "nuxt.config.js",
    "remix.config.js",
    "remix.config.mjs",
    "pyproject.toml",
    "requirements.txt",
    "Pipfile",
    "poetry.lock",
    "uv.lock",
    "manage.py",
    "app.py",
    "wsgi.py",
    "main.py",
    "server.py",
    "go.mod",
    "Cargo.toml",
    "composer.json",
    "Procfile",
    ".nvmrc",
    ".node-version",
    ".python-version",
    "prisma/schema.prisma",
];

const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

/// Read manifest files from `dir` on disk and run detection.
pub fn detect_dir(dir: &Path) -> DetectReport {
    let mut files = BTreeMap::new();
    for &rel in MANIFEST_FILES {
        let p = dir.join(rel);
        if let Ok(meta) = std::fs::metadata(&p)
            && meta.is_file()
            && meta.len() <= MAX_MANIFEST_BYTES
            && let Ok(text) = std::fs::read_to_string(&p)
        {
            files.insert(rel.to_string(), text);
        }
    }
    // Also detect top-level Django settings/wsgi module if manage.py exists.
    if files.contains_key("manage.py")
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                let name = entry.file_name().to_string_lossy().to_string();
                let wsgi = entry.path().join("wsgi.py");
                if wsgi.is_file()
                    && let Ok(text) = std::fs::read_to_string(&wsgi)
                {
                    files.insert(format!("{name}/wsgi.py"), text);
                }
            }
        }
    }
    // Check for TypeORM migrations dir or Prisma dir
    if dir.join("prisma").is_dir() && !files.contains_key("prisma/schema.prisma") {
        files.insert("prisma/schema.prisma".into(), String::new());
    }
    detect_from_map(&files)
}

const COMPOSE_CANDIDATES: &[&str] = &[
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yml",
    "compose.yaml",
];

/// Pure manifest-map detection (used directly by `POST /api/v1/detect`).
pub fn detect_from_map(files: &BTreeMap<String, String>) -> DetectReport {
    let has_dockerfile = files.contains_key("Dockerfile") || files.contains_key("Containerfile");
    let compose_file = COMPOSE_CANDIDATES
        .iter()
        .find(|&&name| files.contains_key(name))
        .map(|s| (*s).to_string());
    let has_compose = compose_file.is_some();

    let mut report = detect_from_map_inner(files, has_dockerfile);
    report.has_compose = has_compose;
    report.compose_file = compose_file;
    report.recommended_build_type = Some(
        if has_compose && !has_dockerfile && report.framework_id == "unknown" {
            hoplet_api::BuildType::Compose
        } else if has_dockerfile {
            hoplet_api::BuildType::Dockerfile
        } else if report.kind == ServiceKind::Static {
            hoplet_api::BuildType::Spa
        } else if has_compose {
            hoplet_api::BuildType::Compose
        } else {
            hoplet_api::BuildType::Railpack
        },
    );
    if has_compose && report.reason.is_some() {
        report.reason = None;
    }
    report
}

fn detect_from_map_inner(files: &BTreeMap<String, String>, has_dockerfile: bool) -> DetectReport {
    if let Some(pkg_raw) = files.get("package.json") {
        return detect_js_ts(files, pkg_raw, has_dockerfile);
    }
    if files.contains_key("pyproject.toml")
        || files.contains_key("requirements.txt")
        || files.contains_key("Pipfile")
        || files.contains_key("manage.py")
    {
        return detect_python(files, has_dockerfile);
    }
    if files.contains_key("go.mod") {
        return DetectReport {
            framework_id: "go".into(),
            framework_label: "Go".into(),
            runtime: "go".into(),
            package_manager: Some(PackageManager::Go),
            kind: ServiceKind::Server,
            build_cmd: None,
            start_cmd: None,
            release_cmd: None,
            port: 8080,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 0,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: Vec::new(),
            hints: Vec::new(),
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }
    if files.contains_key("Cargo.toml") {
        return DetectReport {
            framework_id: "rust".into(),
            framework_label: "Rust".into(),
            runtime: "rust".into(),
            package_manager: Some(PackageManager::Cargo),
            kind: ServiceKind::Server,
            build_cmd: None,
            start_cmd: None,
            release_cmd: None,
            port: 8080,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 0,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: Vec::new(),
            hints: Vec::new(),
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }
    if files.contains_key("composer.json") {
        return DetectReport {
            framework_id: "php".into(),
            framework_label: "PHP".into(),
            runtime: "php".into(),
            package_manager: Some(PackageManager::Composer),
            kind: ServiceKind::Server,
            build_cmd: None,
            start_cmd: None,
            release_cmd: None,
            port: 8080,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 0,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: Vec::new(),
            hints: Vec::new(),
            confidence: DetectConfidence::Medium,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    DetectReport {
        framework_id: "unknown".into(),
        framework_label: "Unknown".into(),
        runtime: "unknown".into(),
        package_manager: None,
        kind: ServiceKind::Server,
        build_cmd: None,
        start_cmd: parse_procfile_web(files.get("Procfile")),
        release_cmd: None,
        port: 3000,
        health: HealthDefaults::default(),
        static_output: None,
        spa: false,
        build_env_prefixes: Vec::new(),
        hints: Vec::new(),
        confidence: DetectConfidence::Low,
        reason: if has_dockerfile {
            None
        } else {
            Some("could not detect a known framework; add a Dockerfile or set `start` in hoplet.toml".into())
        },
        has_dockerfile,
        ..Default::default()
    }
}

fn pnpm_workspace_missing_packages(yaml: &str) -> bool {
    let mut has_packages_key = false;
    let mut in_packages = false;
    let mut has_package_item = false;
    for raw_line in yaml.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let is_top_level = !raw_line.starts_with(' ') && !raw_line.starts_with('\t');
        if is_top_level {
            if let Some(rest) = trimmed.strip_prefix("packages:") {
                has_packages_key = true;
                in_packages = true;
                let rest = rest.trim();
                if rest.starts_with('[') && rest != "[]" {
                    has_package_item = true;
                }
            } else {
                in_packages = false;
            }
        } else if in_packages && trimmed.starts_with('-') {
            has_package_item = true;
        }
    }
    !has_packages_key || !has_package_item
}

fn detect_js_ts(
    files: &BTreeMap<String, String>,
    pkg_raw: &str,
    has_dockerfile: bool,
) -> DetectReport {
    let pkg: Value = serde_json::from_str(pkg_raw).unwrap_or(Value::Null);
    let pm = detect_js_pm(files, &pkg);
    let node_ver = detect_node_version(files, &pkg);
    let runtime = if pm == PackageManager::Bun {
        "bun".to_string()
    } else {
        format!("node@{node_ver}")
    };

    let has_dep = |name: &str| -> Option<String> {
        for section in ["dependencies", "devDependencies", "peerDependencies"] {
            if let Some(v) = pkg
                .get(section)
                .and_then(|m| m.get(name))
                .and_then(|v| v.as_str())
            {
                return Some(v.to_string());
            }
        }
        None
    };
    let has_runtime_dep = |name: &str| -> Option<String> {
        pkg.get("dependencies")
            .and_then(|m| m.get(name))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let script = |name: &str| -> Option<String> {
        pkg.get("scripts")
            .and_then(|s| s.get(name))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let pm_cmd = |name: &str| -> String {
        match pm {
            PackageManager::Pnpm => format!("pnpm {name}"),
            PackageManager::Yarn => format!("yarn {name}"),
            PackageManager::Bun => format!("bun run {name}"),
            _ => format!("npm run {name}"),
        }
    };
    let pm_start = || -> String {
        match pm {
            PackageManager::Pnpm => "pnpm start".into(),
            PackageManager::Yarn => "yarn start".into(),
            PackageManager::Bun => "bun run start".into(),
            _ => "npm start".into(),
        }
    };

    let mut hints: Vec<DetectHint> = Vec::new();
    if pm == PackageManager::Pnpm
        && let Some(ws_yaml) = files.get("pnpm-workspace.yaml")
        && pnpm_workspace_missing_packages(ws_yaml)
        && pkg.get("packageManager").and_then(|v| v.as_str()).is_none()
        && pkg
            .pointer("/devEngines/packageManager/version")
            .and_then(|v| v.as_str())
            .is_none()
    {
        hints.push(DetectHint {
            code: "pnpm_workspace_v10".into(),
            severity: "warning".into(),
            message: "pnpm-workspace.yaml has no `packages:` field (pnpm v10+ format), which fails under pnpm v9. Add `\"packageManager\": \"pnpm@10.11.0\"` to package.json (or remove pnpm-workspace.yaml if not a monorepo).".into(),
        });
    }
    let has_prisma = has_dep("prisma").is_some()
        || has_dep("@prisma/client").is_some()
        || files.contains_key("prisma/schema.prisma");
    let has_typeorm = has_dep("typeorm").is_some();
    let prisma_release = if has_prisma {
        Some(match pm {
            PackageManager::Pnpm => "pnpm prisma migrate deploy".into(),
            PackageManager::Yarn => "yarn prisma migrate deploy".into(),
            PackageManager::Bun => "bunx prisma migrate deploy".into(),
            _ => "npx prisma migrate deploy".into(),
        })
    } else if has_typeorm {
        Some(pm_cmd("migration:run"))
    } else {
        None
    };

    // 1. Next.js
    if let Some(next_ver) = has_dep("next") {
        let major = parse_major_version(&next_ver);
        let label = match major {
            Some(m) => format!("Next.js {m}"),
            None => "Next.js".into(),
        };
        let next_cfg = [
            "next.config.ts",
            "next.config.mjs",
            "next.config.js",
            "next.config.cjs",
        ]
        .iter()
        .filter_map(|k| files.get(*k))
        .next()
        .map(String::as_str)
        .unwrap_or("");
        let is_export = next_cfg.contains("output")
            && (next_cfg.contains("'export'") || next_cfg.contains("\"export\""));
        let is_standalone = next_cfg.contains("output")
            && (next_cfg.contains("'standalone'") || next_cfg.contains("\"standalone\""));

        if is_export {
            return DetectReport {
                framework_id: "nextjs".into(),
                framework_label: format!("{label} (static export)"),
                runtime,
                package_manager: Some(pm),
                kind: ServiceKind::Static,
                build_cmd: Some(pm_cmd("build")),
                start_cmd: None,
                release_cmd: None,
                port: 0,
                health: HealthDefaults {
                    path: None,
                    grace_secs: 0,
                },
                static_output: Some("out".into()),
                spa: false,
                build_env_prefixes: vec!["NEXT_PUBLIC_".into()],
                hints,
                confidence: DetectConfidence::High,
                reason: None,
                has_dockerfile,
                ..Default::default()
            };
        }

        if !is_standalone {
            hints.push(DetectHint {
                code: "nextjs_standalone".into(),
                message: "enable `output: 'standalone'` in next.config to cut image size ~85% (~150 MB instead of ~1 GB)".into(),
                severity: "info".into(),
            });
        }
        return DetectReport {
            framework_id: "nextjs".into(),
            framework_label: label,
            runtime,
            package_manager: Some(pm),
            kind: ServiceKind::Server,
            build_cmd: Some(pm_cmd("build")),
            start_cmd: Some(if is_standalone {
                "node .next/standalone/server.js".into()
            } else {
                pm_start()
            }),
            release_cmd: prisma_release,
            port: 3000,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 30,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: vec!["NEXT_PUBLIC_".into()],
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 2. Astro
    if has_dep("astro").is_some() {
        let astro_cfg = ["astro.config.ts", "astro.config.mjs", "astro.config.js"]
            .iter()
            .filter_map(|k| files.get(*k))
            .next()
            .map(String::as_str)
            .unwrap_or("");
        let is_server = astro_cfg.contains("adapter")
            || astro_cfg.contains("'server'")
            || astro_cfg.contains("\"server\"")
            || has_dep("@astrojs/node").is_some();
        return DetectReport {
            framework_id: "astro".into(),
            framework_label: if is_server {
                "Astro (SSR)".into()
            } else {
                "Astro (static)".into()
            },
            runtime,
            package_manager: Some(pm),
            kind: if is_server {
                ServiceKind::Server
            } else {
                ServiceKind::Static
            },
            build_cmd: Some(pm_cmd("build")),
            start_cmd: is_server.then(|| "node ./dist/server/entry.mjs".into()),
            release_cmd: None,
            port: if is_server { 4321 } else { 0 },
            health: HealthDefaults {
                path: is_server.then(|| "/".into()),
                grace_secs: 0,
            },
            static_output: (!is_server).then(|| "dist".into()),
            spa: false,
            build_env_prefixes: vec!["PUBLIC_".into()],
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 3. SvelteKit
    if has_dep("@sveltejs/kit").is_some() {
        let is_static = has_dep("@sveltejs/adapter-static").is_some();
        return DetectReport {
            framework_id: "sveltekit".into(),
            framework_label: "SvelteKit".into(),
            runtime,
            package_manager: Some(pm),
            kind: if is_static {
                ServiceKind::Static
            } else {
                ServiceKind::Server
            },
            build_cmd: Some(pm_cmd("build")),
            start_cmd: (!is_static).then(|| "node build".into()),
            release_cmd: prisma_release,
            port: if is_static { 0 } else { 3000 },
            health: HealthDefaults {
                path: (!is_static).then(|| "/".into()),
                grace_secs: 0,
            },
            static_output: is_static.then(|| "build".into()),
            spa: is_static,
            build_env_prefixes: vec!["PUBLIC_".into(), "VITE_".into()],
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 4. Nuxt
    if has_dep("nuxt").is_some() {
        let nuxt_cfg = ["nuxt.config.ts", "nuxt.config.js"]
            .iter()
            .filter_map(|k| files.get(*k))
            .next()
            .map(String::as_str)
            .unwrap_or("");
        let is_static = nuxt_cfg.contains("ssr: false");
        return DetectReport {
            framework_id: "nuxt".into(),
            framework_label: "Nuxt".into(),
            runtime,
            package_manager: Some(pm),
            kind: if is_static {
                ServiceKind::Static
            } else {
                ServiceKind::Server
            },
            build_cmd: Some(pm_cmd("build")),
            start_cmd: (!is_static).then(|| "node .output/server/index.mjs".into()),
            release_cmd: prisma_release,
            port: if is_static { 0 } else { 3000 },
            health: HealthDefaults {
                path: (!is_static).then(|| "/".into()),
                grace_secs: 15,
            },
            static_output: is_static.then(|| ".output/public".into()),
            spa: is_static,
            build_env_prefixes: vec!["NUXT_PUBLIC_".into()],
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 5. Remix
    if has_dep("@remix-run/node").is_some() || has_dep("@remix-run/react").is_some() {
        return DetectReport {
            framework_id: "remix".into(),
            framework_label: "Remix".into(),
            runtime,
            package_manager: Some(pm),
            kind: ServiceKind::Server,
            build_cmd: Some(pm_cmd("build")),
            start_cmd: Some(pm_start()),
            release_cmd: prisma_release,
            port: 3000,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 10,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: vec!["VITE_".into()],
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 6. NestJS
    if has_dep("@nestjs/core").is_some() || files.contains_key("nest-cli.json") {
        hints.push(DetectHint {
            code: "nestjs_health".into(),
            message: "add a lightweight `/health` route (e.g. @nestjs/terminus) and set `health.path = \"/health\"`".into(),
            severity: "info".into(),
        });
        return DetectReport {
            framework_id: "nestjs".into(),
            framework_label: "NestJS".into(),
            runtime,
            package_manager: Some(pm),
            kind: ServiceKind::Server,
            build_cmd: Some(pm_cmd("build")),
            start_cmd: Some("node dist/main".into()),
            release_cmd: prisma_release,
            port: 3000,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 10,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: Vec::new(),
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    let has_node_server_framework = has_runtime_dep("fastify").is_some()
        || has_runtime_dep("express").is_some()
        || has_runtime_dep("hono").is_some()
        || has_runtime_dep("koa").is_some();

    // 7. Vite SPA (React / Vue / Svelte / Solid) — skip if a Node backend framework is in dependencies
    if !has_node_server_framework
        && (has_dep("vite").is_some() || files.keys().any(|k| k.starts_with("vite.config.")))
    {
        let flavor = if has_dep("react").is_some() {
            "Vite (React)"
        } else if has_dep("vue").is_some() {
            "Vite (Vue)"
        } else if has_dep("svelte").is_some() {
            "Vite (Svelte)"
        } else {
            "Vite"
        };
        return DetectReport {
            framework_id: "vite".into(),
            framework_label: flavor.into(),
            runtime,
            package_manager: Some(pm),
            kind: ServiceKind::Static,
            build_cmd: Some(pm_cmd("build")),
            start_cmd: None,
            release_cmd: None,
            port: 0,
            health: HealthDefaults {
                path: None,
                grace_secs: 0,
            },
            static_output: Some("dist".into()),
            spa: true,
            build_env_prefixes: vec!["VITE_".into()],
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 8. Create React App (CRA)
    if has_dep("react-scripts").is_some() {
        return DetectReport {
            framework_id: "cra".into(),
            framework_label: "Create React App".into(),
            runtime,
            package_manager: Some(pm),
            kind: ServiceKind::Static,
            build_cmd: Some(pm_cmd("build")),
            start_cmd: None,
            release_cmd: None,
            port: 0,
            health: HealthDefaults {
                path: None,
                grace_secs: 0,
            },
            static_output: Some("build".into()),
            spa: true,
            build_env_prefixes: vec!["REACT_APP_".into()],
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 9. Express / Fastify / plain Node
    let (framework_id, framework_label) = if has_dep("fastify").is_some() {
        ("fastify", "Fastify")
    } else if has_dep("express").is_some() {
        ("express", "Express")
    } else if has_dep("hono").is_some() {
        ("node", "Hono / Node")
    } else {
        ("node", "Node.js")
    };
    let build_cmd = script("build").map(|_| pm_cmd("build"));
    let main_entry = pkg
        .get("main")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty());
    let start_cmd = if script("start").is_some() {
        Some(pm_start())
    } else if let Some(main) = main_entry {
        Some(format!("node {main}"))
    } else {
        parse_procfile_web(files.get("Procfile"))
    };
    let reason = if start_cmd.is_none() && !has_dockerfile {
        Some(
            "no `start` script in package.json and no `main` field → set `start` in hoplet.toml"
                .into(),
        )
    } else {
        None
    };

    DetectReport {
        framework_id: framework_id.into(),
        framework_label: framework_label.into(),
        runtime,
        package_manager: Some(pm),
        kind: ServiceKind::Server,
        build_cmd,
        start_cmd,
        release_cmd: prisma_release,
        port: 3000,
        health: HealthDefaults {
            path: Some("/".into()),
            grace_secs: 0,
        },
        static_output: None,
        spa: false,
        build_env_prefixes: Vec::new(),
        hints,
        confidence: if reason.is_none() {
            DetectConfidence::High
        } else {
            DetectConfidence::Medium
        },
        reason,
        has_dockerfile,
        ..Default::default()
    }
}

fn detect_python(files: &BTreeMap<String, String>, has_dockerfile: bool) -> DetectReport {
    let pm = if files.contains_key("uv.lock") {
        PackageManager::Uv
    } else if files.contains_key("poetry.lock")
        || files
            .get("pyproject.toml")
            .is_some_and(|s| s.contains("[tool.poetry]"))
    {
        PackageManager::Poetry
    } else {
        PackageManager::Pip
    };
    let py_ver = files
        .get(".python-version")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "3.12".into());
    let runtime = format!("python@{py_ver}");

    let deps_blob = [
        files
            .get("pyproject.toml")
            .map(String::as_str)
            .unwrap_or(""),
        files
            .get("requirements.txt")
            .map(String::as_str)
            .unwrap_or(""),
        files.get("Pipfile").map(String::as_str).unwrap_or(""),
    ]
    .join("\n")
    .to_ascii_lowercase();

    let mut hints = Vec::new();

    // 1. Django
    if files.contains_key("manage.py") || deps_blob.contains("django") {
        let project_mod = detect_django_wsgi_module(files).unwrap_or_else(|| "app".into());
        if !deps_blob.contains("whitenoise") {
            hints.push(DetectHint {
                code: "django_static".into(),
                message: "Django static files: Hoplet injects ALLOWED_HOSTS & CSRF_TRUSTED_ORIGINS automatically; install `whitenoise` or mount a static volume for Caddy".into(),
                severity: "info".into(),
            });
        }
        let has_gunicorn = deps_blob.contains("gunicorn");
        if !has_gunicorn {
            hints.push(DetectHint {
                code: "missing_gunicorn".into(),
                message: "gunicorn not found in Python dependencies; add `gunicorn` for production WSGI serving or set `start` in hoplet.toml".into(),
                severity: "warning".into(),
            });
        }
        let start_cmd = if has_gunicorn {
            format!("gunicorn -w ${{WEB_CONCURRENCY:-2}} -b 0.0.0.0:$PORT {project_mod}.wsgi")
        } else {
            "python manage.py runserver 0.0.0.0:$PORT".into()
        };
        return DetectReport {
            framework_id: "django".into(),
            framework_label: "Django".into(),
            runtime,
            package_manager: Some(pm),
            kind: ServiceKind::Server,
            build_cmd: Some("python manage.py collectstatic --noinput".into()),
            start_cmd: Some(start_cmd),
            release_cmd: Some("python manage.py migrate --noinput".into()),
            port: 8000,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 20,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: Vec::new(),
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 2. FastAPI
    if deps_blob.contains("fastapi") {
        let module = detect_python_asgi_module(files);
        return DetectReport {
            framework_id: "fastapi".into(),
            framework_label: "FastAPI".into(),
            runtime,
            package_manager: Some(pm),
            kind: ServiceKind::Server,
            build_cmd: None,
            start_cmd: Some(format!("uvicorn {module} --host 0.0.0.0 --port $PORT")),
            release_cmd: None,
            port: 8000,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 5,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: Vec::new(),
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // 3. Flask
    if deps_blob.contains("flask") {
        let module = detect_python_wsgi_module(files);
        let has_gunicorn = deps_blob.contains("gunicorn");
        if !has_gunicorn {
            hints.push(DetectHint {
                code: "missing_gunicorn".into(),
                message: "gunicorn not found in Python dependencies; add `gunicorn` for production WSGI serving or set `start` in hoplet.toml".into(),
                severity: "warning".into(),
            });
        }
        let start_cmd = if has_gunicorn {
            format!("gunicorn -w ${{WEB_CONCURRENCY:-2}} -b 0.0.0.0:$PORT {module}")
        } else {
            let app_mod = module.split(':').next().unwrap_or("app");
            format!("flask --app {app_mod} run --host 0.0.0.0 --port $PORT")
        };
        return DetectReport {
            framework_id: "flask".into(),
            framework_label: "Flask".into(),
            runtime,
            package_manager: Some(pm),
            kind: ServiceKind::Server,
            build_cmd: None,
            start_cmd: Some(start_cmd),
            release_cmd: None,
            port: 8000,
            health: HealthDefaults {
                path: Some("/".into()),
                grace_secs: 5,
            },
            static_output: None,
            spa: false,
            build_env_prefixes: Vec::new(),
            hints,
            confidence: DetectConfidence::High,
            reason: None,
            has_dockerfile,
            ..Default::default()
        };
    }

    // Generic Python
    let start = parse_procfile_web(files.get("Procfile")).or_else(|| {
        if files.contains_key("main.py") {
            Some("python main.py".into())
        } else if files.contains_key("app.py") {
            Some("python app.py".into())
        } else {
            None
        }
    });
    let reason = if start.is_none() && !has_dockerfile {
        Some("could not determine Python entrypoint → set `start` in hoplet.toml".into())
    } else {
        None
    };

    DetectReport {
        framework_id: "python".into(),
        framework_label: "Python".into(),
        runtime,
        package_manager: Some(pm),
        kind: ServiceKind::Server,
        build_cmd: None,
        start_cmd: start,
        release_cmd: None,
        port: 8000,
        health: HealthDefaults {
            path: Some("/".into()),
            grace_secs: 0,
        },
        static_output: None,
        spa: false,
        build_env_prefixes: Vec::new(),
        hints,
        confidence: DetectConfidence::Medium,
        reason,
        has_dockerfile,
        ..Default::default()
    }
}

fn detect_js_pm(files: &BTreeMap<String, String>, pkg: &Value) -> PackageManager {
    if let Some(pm_str) = pkg.get("packageManager").and_then(|v| v.as_str()) {
        if pm_str.starts_with("pnpm") {
            return PackageManager::Pnpm;
        }
        if pm_str.starts_with("yarn") {
            return PackageManager::Yarn;
        }
        if pm_str.starts_with("bun") {
            return PackageManager::Bun;
        }
        if pm_str.starts_with("npm") {
            return PackageManager::Npm;
        }
    }
    if files.contains_key("pnpm-lock.yaml") {
        PackageManager::Pnpm
    } else if files.contains_key("yarn.lock") {
        PackageManager::Yarn
    } else if files.contains_key("bun.lock") || files.contains_key("bun.lockb") {
        PackageManager::Bun
    } else {
        PackageManager::Npm
    }
}

fn detect_node_version(files: &BTreeMap<String, String>, pkg: &Value) -> String {
    if let Some(v) = files
        .get(".nvmrc")
        .or_else(|| files.get(".node-version"))
        .map(|s| s.trim().trim_start_matches('v').to_string())
        .filter(|s| !s.is_empty())
    {
        return v;
    }
    if let Some(eng) = pkg
        .get("engines")
        .and_then(|e| e.get("node"))
        .and_then(|v| v.as_str())
        && let Some(m) = parse_major_version(eng)
    {
        return m.to_string();
    }
    "22".into()
}

fn parse_major_version(spec: &str) -> Option<u32> {
    let digits: String = spec
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

fn detect_django_wsgi_module(files: &BTreeMap<String, String>) -> Option<String> {
    // Check `manage.py` for `DJANGO_SETTINGS_MODULE', '<proj>.settings'`
    if let Some(manage) = files.get("manage.py") {
        for line in manage.lines() {
            if line.contains("DJANGO_SETTINGS_MODULE") {
                for quote in ['\'', '"'] {
                    if let Some(idx) = line.find(".settings") {
                        let before = &line[..idx];
                        if let Some(q) = before.rfind(quote) {
                            let mod_name = before[q + 1..].trim();
                            if !mod_name.is_empty() && !mod_name.contains(' ') {
                                return Some(mod_name.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    // Check `<dir>/wsgi.py`
    for k in files.keys() {
        if let Some(prefix) = k.strip_suffix("/wsgi.py")
            && !prefix.contains('/')
        {
            return Some(prefix.to_string());
        }
    }
    None
}

fn detect_python_asgi_module(files: &BTreeMap<String, String>) -> String {
    for candidate in ["main.py", "app.py", "server.py"] {
        if let Some(content) = files.get(candidate) {
            let mod_name = candidate.trim_end_matches(".py");
            if content.contains("FastAPI(") {
                return format!("{mod_name}:app");
            }
        }
    }
    if files.contains_key("app.py") {
        "app:app".into()
    } else {
        "main:app".into()
    }
}

fn detect_python_wsgi_module(files: &BTreeMap<String, String>) -> String {
    if let Some(wsgi) = files.get("wsgi.py") {
        if wsgi.contains("application") {
            return "wsgi:application".into();
        }
        return "wsgi:app".into();
    }
    if let Some(app_py) = files.get("app.py") {
        if app_py.contains("def create_app") {
            return "app:create_app()".into();
        }
        return "app:app".into();
    }
    if files.contains_key("main.py") {
        return "main:app".into();
    }
    "app:app".into()
}

fn parse_procfile_web(procfile: Option<&String>) -> Option<String> {
    let text = procfile?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("web:") {
            let cmd = rest.trim();
            if !cmd.is_empty() {
                return Some(cmd.to_string());
            }
        }
    }
    None
}

/// Convert a [`DetectReport`] into a `hoplet.toml` v2 [`ServiceSpec`].
pub fn report_to_service_spec(report: &DetectReport, source_path: &str) -> ServiceSpec {
    let mut svc = ServiceSpec {
        source: Some(ServiceSourceSpec::Local {
            path: source_path.to_string(),
        }),
        framework: (report.framework_id != "unknown").then(|| report.framework_id.clone()),
        kind: Some(report.kind),
        build: report.build_cmd.clone(),
        start: report.start_cmd.clone(),
        release: report.release_cmd.clone(),
        ..Default::default()
    };
    if report.kind == ServiceKind::Static {
        svc.static_site = Some(StaticSiteSpec {
            output: report
                .static_output
                .clone()
                .unwrap_or_else(|| "dist".into()),
            spa: report.spa,
            headers: BTreeMap::new(),
            redirects: Vec::new(),
        });
    } else {
        svc.port = Some(report.port);
        if report.health.path.is_some() || report.health.grace_secs > 0 {
            svc.health = Some(hoplet_api::HealthSpec {
                path: report.health.path.clone(),
                grace_secs: (report.health.grace_secs > 0).then_some(report.health.grace_secs),
            });
        }
    }
    svc
}

/// Derive Python `WEB_CONCURRENCY` from `memory.max` bytes (~1 worker per 128 MB, capped at 8).
pub fn recommended_python_concurrency(memory_max_bytes: Option<u64>, cpus: u32) -> u32 {
    let by_mem = match memory_max_bytes {
        Some(bytes) if bytes > 0 => ((bytes / (128 * 1024 * 1024)) as u32).max(1),
        _ => 2,
    };
    by_mem.min(cpus.max(1)).min(8)
}
