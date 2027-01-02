//! Podman Quadlet (`.container`, `.network`, `.volume`) unit export from `hoplet.toml` v2.

use anyhow::{Result, bail};
use std::collections::BTreeSet;

use hoplet_api::{DatabaseEngine, ProjectSpec, ServiceKind, ServiceSourceSpec};

use crate::{canonical::normalize, units::format_bytes};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuadletFile {
    pub filename: String,
    pub content: String,
}

fn slug(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Shell-quote an argument vector into a POSIX-safe command string (for `hoplet.toml` `start` / Quadlet `Exec=`).
pub fn shell_quote_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if !arg.is_empty()
                && arg.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || matches!(c, '_' | '-' | '.' | '/' | ':' | '=' | '@' | '+' | ',')
                })
            {
                arg.clone()
            } else {
                let escaped = arg.replace('\'', "'\\''");
                format!("'{escaped}'")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Quote a `KEY=VALUE` pair for a systemd/Quadlet `Environment=` directive.
fn quote_quadlet_env(key: &str, value: &str) -> String {
    let mut escaped = String::with_capacity(key.len() + value.len() + 4);
    escaped.push('"');
    for c in key.chars().chain(std::iter::once('=')).chain(value.chars()) {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '%' => escaped.push_str("%%"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            _ => escaped.push(c),
        }
    }
    escaped.push('"');
    escaped
}

/// Escape systemd specifiers and control characters for a Quadlet `Exec=` line.
fn escape_quadlet_exec(cmd: &str) -> String {
    cmd.replace('%', "%%")
        .replace('\r', " ")
        .replace('\n', " ")
        .trim()
        .to_string()
}

/// Portable health probe that does not assume `curl` is installed in minimal/Alpine images.
fn portable_health_cmd(port: u16, path: &str) -> String {
    let safe_path = path.replace('\'', "");
    let url = format!("http://127.0.0.1:{port}{safe_path}");
    format!(
        "sh -c 'if command -v curl >/dev/null 2>&1; then curl -fsS {url} >/dev/null; elif command -v wget >/dev/null 2>&1; then wget -qO- {url} >/dev/null; else nc -z 127.0.0.1 {port}; fi'"
    )
}

fn database_defaults(
    engine: DatabaseEngine,
    version: Option<&str>,
) -> (String, &'static str, Option<&'static str>) {
    match engine {
        DatabaseEngine::Postgres => (
            format!("postgres:{}-alpine", version.unwrap_or("16")),
            "/var/lib/postgresql/data",
            Some("POSTGRES_PASSWORD"),
        ),
        DatabaseEngine::Mysql => (
            format!("mysql:{}", version.unwrap_or("8")),
            "/var/lib/mysql",
            Some("MYSQL_ROOT_PASSWORD"),
        ),
        DatabaseEngine::Mariadb => (
            format!("mariadb:{}", version.unwrap_or("11")),
            "/var/lib/mysql",
            Some("MARIADB_ROOT_PASSWORD"),
        ),
        DatabaseEngine::Redis => (
            format!("redis:{}-alpine", version.unwrap_or("7")),
            "/data",
            Some("REDIS_PASSWORD"),
        ),
        DatabaseEngine::Mongodb => (
            format!("mongo:{}", version.unwrap_or("7")),
            "/data/db",
            Some("MONGO_INITDB_ROOT_PASSWORD"),
        ),
    }
}

/// Export systemd Quadlet `.network`, `.volume`, and `.container` unit files for `spec`.
///
/// Fails when an exported service has `placement`: Quadlet units run on the host that
/// installs them, so exporting would silently move the service.
pub fn export_quadlet(
    spec: &ProjectSpec,
    service_filter: Option<&str>,
) -> Result<Vec<QuadletFile>> {
    let norm = normalize(spec);
    if let Some((name, _)) = norm.services.iter().find(|(name, svc)| {
        service_filter.is_none_or(|f| f == name.as_str()) && svc.placement.is_some()
    }) {
        bail!(
            "Quadlet export does not support machine placement: remove `services.{name}.placement` or export another service"
        );
    }
    let proj_slug = {
        let s = slug(&norm.project.name);
        if s.is_empty() { "project".into() } else { s }
    };
    let net_name = format!("hoplet-{proj_slug}");
    let mut files = Vec::new();
    let mut volumes = BTreeSet::new();

    files.push(QuadletFile {
        filename: format!("{net_name}.network"),
        content: format!(
            "# {net_name}.network (Podman Quadlet)\n\
             [Unit]\n\
             Description=Hoplet private network for {proj}\n\n\
             [Network]\n\
             NetworkName={net_name}\n\
             Label=hoplet.managed=true\n",
            proj = norm.project.name
        ),
    });

    for (name, svc) in &norm.services {
        if let Some(filter) = service_filter
            && filter != name
        {
            continue;
        }
        if svc.kind == Some(ServiceKind::Static) || svc.static_site.is_some() {
            continue;
        }
        let svc_slug = slug(name);
        let image = match (&svc.source, &svc.from) {
            (Some(ServiceSourceSpec::Image { image }), _) => image.clone(),
            (_, Some(from_svc)) => format!("hoplet-{proj_slug}-{}:latest", slug(from_svc)),
            _ => format!("hoplet-{proj_slug}-{svc_slug}:latest"),
        };
        let port = svc.port.unwrap_or(3000);

        let mut c = String::new();
        c.push_str(&format!(
            "# hoplet-{proj_slug}-{svc_slug}.container (Podman Quadlet)\n"
        ));
        c.push_str("[Unit]\n");
        c.push_str(&format!(
            "Description=Hoplet service {name} ({proj})\n",
            proj = norm.project.name
        ));
        c.push_str("After=network-online.target\n\n");
        c.push_str("[Container]\n");
        c.push_str(&format!("ContainerName=hoplet-{proj_slug}-{svc_slug}\n"));
        c.push_str(&format!("Image={image}\n"));
        c.push_str(&format!("Network={net_name}.network\n"));
        c.push_str(&format!("NetworkAlias={name}\n"));
        c.push_str(&format!("PublishPort=127.0.0.1::{port}\n"));
        c.push_str("Label=hoplet.managed=true\n");
        c.push_str(&format!("Label=hoplet.service={name}\n"));
        c.push_str("NoNewPrivileges=true\n");
        c.push_str("DropCapability=NET_RAW\n");
        c.push_str("PidsLimit=512\n");

        if let Some(rt) = &svc.runtime {
            if let Some(shm) = rt.shm_size_bytes {
                c.push_str(&format!("ShmSize={}\n", format_bytes(shm)));
            }
            if rt.read_only == Some(true) {
                c.push_str("ReadOnly=true\n");
            }
            if rt.init == Some(true) {
                c.push_str("RunInit=true\n");
            }
            if let Some(user) = &rt.user {
                c.push_str(&format!("User={user}\n"));
            }
            if let Some(sig) = &rt.stop_signal {
                c.push_str(&format!("StopSignal={sig}\n"));
            }
            if let Some(timeout) = rt.stop_timeout_secs {
                c.push_str(&format!("StopTimeout={timeout}\n"));
            }
            for cap in &rt.cap_add {
                c.push_str(&format!("AddCapability={cap}\n"));
            }
            for tmpfs in &rt.tmpfs {
                c.push_str(&format!("Tmpfs={tmpfs}\n"));
            }
            for (k, v) in &rt.ulimits {
                c.push_str(&format!("Ulimit={k}={v}\n"));
            }
        }

        if let Some(health) = &svc.health
            && let Some(path) = &health.path
        {
            c.push_str(&format!("HealthCmd={}\n", portable_health_cmd(port, path)));
            c.push_str("HealthInterval=15s\n");
            if let Some(grace) = health.grace_secs
                && grace > 0
            {
                c.push_str(&format!("HealthStartPeriod={grace}s\n"));
            }
        }

        let mut used_anon_vols = BTreeSet::new();
        for vol in &svc.volumes {
            if let Some((src, rest)) = vol.split_once(':') {
                if !src.starts_with('/') {
                    let vname = format!("hoplet-{proj_slug}-{}", slug(src));
                    volumes.insert(vname.clone());
                    c.push_str(&format!("Volume={vname}.volume:{rest}\n"));
                } else {
                    c.push_str(&format!("Volume={vol}\n"));
                }
            } else {
                let path_slug = {
                    let s = slug(vol);
                    if s.is_empty() { "data".into() } else { s }
                };
                let base = format!("hoplet-{proj_slug}-{svc_slug}-{path_slug}");
                let mut vname = base.clone();
                let mut idx = 2usize;
                while !used_anon_vols.insert(vname.clone()) || volumes.contains(&vname) {
                    vname = format!("{base}-{idx}");
                    idx += 1;
                }
                volumes.insert(vname.clone());
                c.push_str(&format!("Volume={vname}.volume:{vol}\n"));
            }
        }

        for (k, v) in &svc.env {
            if let Some(vault_path) = v.strip_prefix("vault:") {
                let sec_name = format!("hoplet-{proj_slug}-{}", slug(vault_path));
                c.push_str(&format!("Secret={sec_name},type=env,target={k}\n"));
            } else {
                c.push_str(&format!("Environment={}\n", quote_quadlet_env(k, v)));
            }
        }
        if let Some(start) = &svc.start {
            let escaped = escape_quadlet_exec(start);
            if !escaped.is_empty() {
                c.push_str(&format!("Exec={escaped}\n"));
            }
        }

        c.push_str("\n[Service]\n");
        c.push_str("Restart=always\n");
        if let Some(mem) = &svc.memory {
            if let Some(max) = mem.max_bytes {
                c.push_str(&format!("MemoryMax={}\n", format_bytes(max)));
            }
            if let Some(high) = mem.high_bytes {
                c.push_str(&format!("MemoryHigh={}\n", format_bytes(high)));
            }
        }
        if let Some(cpu) = svc.cpu {
            c.push_str(&format!("CPUQuota={:.0}%\n", cpu * 100.0));
        }
        c.push_str("\n[Install]\nWantedBy=default.target\n");

        files.push(QuadletFile {
            filename: format!("hoplet-{proj_slug}-{svc_slug}.container"),
            content: c,
        });
    }

    for (db_name, db) in &norm.databases {
        if let Some(filter) = service_filter
            && filter != db_name
        {
            continue;
        }
        let db_slug = slug(db_name);
        let (image, data_dir, pw_env) = database_defaults(db.engine, db.version.as_deref());
        let vol_name = format!("hoplet-{proj_slug}-{db_slug}-data");
        volumes.insert(vol_name.clone());

        let mut c = String::new();
        c.push_str(&format!(
            "# hoplet-{proj_slug}-{db_slug}.container (Podman Quadlet)\n"
        ));
        c.push_str("[Unit]\n");
        c.push_str(&format!(
            "Description=Hoplet database {db_name} ({engine}, {proj})\n",
            engine = db.engine.as_str(),
            proj = norm.project.name
        ));
        c.push_str("After=network-online.target\n\n");
        c.push_str("[Container]\n");
        c.push_str(&format!("ContainerName=hoplet-{proj_slug}-{db_slug}\n"));
        c.push_str(&format!("Image={image}\n"));
        c.push_str(&format!("Network={net_name}.network\n"));
        c.push_str(&format!("NetworkAlias={db_name}\n"));
        c.push_str("Label=hoplet.managed=true\n");
        c.push_str(&format!("Label=hoplet.database={db_name}\n"));
        c.push_str("NoNewPrivileges=true\n");
        c.push_str("DropCapability=NET_RAW\n");
        c.push_str("PidsLimit=512\n");
        c.push_str(&format!("Volume={vol_name}.volume:{data_dir}\n"));
        if let Some(env_key) = pw_env {
            c.push_str(&format!(
                "Secret=hoplet-{proj_slug}-{db_slug}-password,type=env,target={env_key}\n"
            ));
        }

        c.push_str("\n[Service]\n");
        c.push_str("Restart=always\n");
        if let Some(mem) = &db.memory {
            if let Some(max) = mem.max_bytes {
                c.push_str(&format!("MemoryMax={}\n", format_bytes(max)));
            }
            if let Some(high) = mem.high_bytes {
                c.push_str(&format!("MemoryHigh={}\n", format_bytes(high)));
            }
        }
        c.push_str("\n[Install]\nWantedBy=default.target\n");

        files.push(QuadletFile {
            filename: format!("hoplet-{proj_slug}-{db_slug}.container"),
            content: c,
        });
    }

    for vname in volumes {
        files.push(QuadletFile {
            filename: format!("{vname}.volume"),
            content: format!(
                "# {vname}.volume (Podman Quadlet)\n\
                 [Volume]\n\
                 VolumeName={vname}\n\
                 Label=hoplet.managed=true\n"
            ),
        });
    }

    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use hoplet_api::{
        DatabaseEngine, DatabaseSpec, HealthSpec, MemorySpec, ProjectMetaSpec, ProjectSpec,
        RuntimeOptionsSpec, ServiceSourceSpec, ServiceSpec,
    };

    use super::*;

    fn base_spec() -> ProjectSpec {
        let mut services = BTreeMap::new();
        services.insert(
            "api".into(),
            ServiceSpec {
                source: Some(ServiceSourceSpec::Image {
                    image: "ghcr.io/acme/api:1.2".into(),
                }),
                port: Some(8080),
                health: Some(HealthSpec {
                    path: Some("/healthz".into()),
                    grace_secs: Some(30),
                }),
                memory: Some(MemorySpec {
                    high_bytes: Some(256 * 1024 * 1024),
                    max_bytes: Some(512 * 1024 * 1024),
                }),
                cpu: Some(1.5),
                volumes: vec![
                    "/srv/uploads:/uploads:ro".into(),
                    "shared:/shared".into(),
                    "/data".into(),
                    "/cache".into(),
                ],
                env: BTreeMap::from([
                    ("APP_NAME".into(), "Acme \"API\" 100%".into()),
                    ("DB_PASS".into(), "vault:prod/db_pass".into()),
                ]),
                start: Some(shell_quote_args(&[
                    "./server".into(),
                    "--banner".into(),
                    "hello world".into(),
                ])),
                runtime: Some(RuntimeOptionsSpec {
                    shm_size_bytes: Some(128 * 1024 * 1024),
                    read_only: Some(true),
                    init: Some(true),
                    user: Some("1000:1000".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        let mut databases = BTreeMap::new();
        databases.insert(
            "main-db".into(),
            DatabaseSpec {
                engine: DatabaseEngine::Postgres,
                version: Some("16".into()),
                memory: Some(MemorySpec {
                    high_bytes: None,
                    max_bytes: Some(1024 * 1024 * 1024),
                }),
                backups: None,
            },
        );
        ProjectSpec {
            version: 2,
            project: ProjectMetaSpec {
                name: "My App".into(),
                server: None,
                node: None,
            },
            services,
            databases,
            ..Default::default()
        }
    }

    #[test]
    fn exports_unique_anonymous_volumes_quoted_env_portable_health_and_exec() {
        let units = export_quadlet(&base_spec(), None).unwrap();
        let api = units
            .iter()
            .find(|u| u.filename == "hoplet-my-app-api.container")
            .expect("api container unit");

        // Network reference matches exported .network filename exactly.
        assert!(units.iter().any(|u| u.filename == "hoplet-my-app.network"));
        assert!(api.content.contains("Network=hoplet-my-app.network"));

        // Bind mount preserved, named volume mapped, anonymous volumes uniquely named (no collision).
        assert!(api.content.contains("Volume=/srv/uploads:/uploads:ro"));
        assert!(
            api.content
                .contains("Volume=hoplet-my-app-shared.volume:/shared")
        );
        assert!(
            api.content
                .contains("Volume=hoplet-my-app-api-data.volume:/data")
        );
        assert!(
            api.content
                .contains("Volume=hoplet-my-app-api-cache.volume:/cache")
        );
        assert!(
            units
                .iter()
                .any(|u| u.filename == "hoplet-my-app-api-data.volume")
        );
        assert!(
            units
                .iter()
                .any(|u| u.filename == "hoplet-my-app-api-cache.volume")
        );
        assert!(
            units
                .iter()
                .any(|u| u.filename == "hoplet-my-app-shared.volume")
        );

        // Environment values are quoted and escaped; vault: becomes Secret=.
        assert!(
            api.content
                .contains("Environment=\"APP_NAME=Acme \\\"API\\\" 100%%\"")
        );
        assert!(
            api.content
                .contains("Secret=hoplet-my-app-prod-db-pass,type=env,target=DB_PASS")
        );

        // Exec preserves shell-quoted arguments.
        assert!(api.content.contains("Exec=./server --banner 'hello world'"));

        // Portable HealthCmd checks curl/wget/nc instead of assuming curl exists.
        assert!(api.content.contains("command -v curl"));
        assert!(api.content.contains("command -v wget"));
        assert!(api.content.contains("nc -z 127.0.0.1 8080"));
        assert!(api.content.contains("HealthStartPeriod=30s"));

        // Runtime & resource options emitted.
        assert!(api.content.contains("ShmSize=128M"));
        assert!(api.content.contains("ReadOnly=true"));
        assert!(api.content.contains("RunInit=true"));
        assert!(api.content.contains("User=1000:1000"));
        assert!(api.content.contains("MemoryMax=512M"));
        assert!(api.content.contains("MemoryHigh=256M"));
        assert!(api.content.contains("CPUQuota=150%"));
    }

    #[test]
    fn exports_databases_and_respects_service_filter() {
        let spec = base_spec();
        let all = export_quadlet(&spec, None).unwrap();
        let db = all
            .iter()
            .find(|u| u.filename == "hoplet-my-app-main-db.container")
            .expect("database container unit");
        assert!(db.content.contains("Image=postgres:16-alpine"));
        assert!(db.content.contains("Network=hoplet-my-app.network"));
        assert!(db.content.contains("NetworkAlias=main-db"));
        assert!(
            db.content
                .contains("Volume=hoplet-my-app-main-db-data.volume:/var/lib/postgresql/data")
        );
        assert!(
            db.content.contains(
                "Secret=hoplet-my-app-main-db-password,type=env,target=POSTGRES_PASSWORD"
            )
        );
        assert!(db.content.contains("MemoryMax=1G"));
        assert!(
            all.iter()
                .any(|u| u.filename == "hoplet-my-app-main-db-data.volume")
        );

        let only_api = export_quadlet(&spec, Some("api")).unwrap();
        assert!(
            only_api
                .iter()
                .any(|u| u.filename == "hoplet-my-app-api.container")
        );
        assert!(
            !only_api
                .iter()
                .any(|u| u.filename == "hoplet-my-app-main-db.container")
        );
    }
}
