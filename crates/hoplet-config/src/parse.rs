//! Parsing, v1 legacy compatibility, comment-preserving migration, and rendering for `hoplet.toml`.

use std::collections::BTreeMap;

use anyhow::{Context, Result, anyhow, bail};
use hoplet_api::{
    Access, DatabaseBackupSpec, DatabaseEngine, DatabaseSpec, DefaultsSpec, HealthSpec, MemorySpec,
    PlacementSpec, PreviewsSpec, ProjectMetaSpec, ProjectSpec, RuntimeOptionsSpec, ServiceKind,
    ServiceSourceSpec, ServiceSpec, StaticRedirect, StaticSiteSpec, SyncSpec, TlsMode,
};
use toml_edit::{DocumentMut, Item, Table, TableLike, Value as TomlValue};

use crate::units::{format_bytes, format_duration, mb_to_bytes, parse_bytes, parse_duration};

#[derive(Debug, Clone)]
pub struct ParsedConfig {
    pub spec: ProjectSpec,
    /// `1` for legacy flat `hoplet.toml`, `2` for multi-service v2 `hoplet.toml`.
    pub format_version: u32,
    /// Original parsed `toml_edit` document for format-preserving patching.
    pub document: DocumentMut,
}

/// Parse a `hoplet.toml` string (supporting both v2 and legacy v1 flat files).
pub fn parse_toml(input: &str) -> Result<ParsedConfig> {
    let doc: DocumentMut = input
        .parse()
        .map_err(|e| anyhow!("invalid hoplet.toml syntax: {e}"))?;
    let root = doc.as_table();

    let version = root.get("version").and_then(|v| v.as_integer());
    if let Some(ver) = version {
        if ver != 2 {
            bail!("unsupported hoplet.toml version = {ver} (expected version = 2)");
        }
        let spec = parse_v2_table(root)?;
        return Ok(ParsedConfig {
            spec,
            format_version: 2,
            document: doc,
        });
    }

    // Legacy v1 detection: top-level `app = "..."` or no `[services]` table.
    if root.contains_key("app") && !root.contains_key("services") {
        let spec = parse_v1_table(root)?;
        return Ok(ParsedConfig {
            spec,
            format_version: 1,
            document: doc,
        });
    }

    // Allow v2-shaped files that omitted `version = 2` if `[services]` or `[databases]` exist.
    if root.contains_key("services")
        || root.contains_key("databases")
        || root.contains_key("project")
    {
        let spec = parse_v2_table(root)?;
        return Ok(ParsedConfig {
            spec,
            format_version: 2,
            document: doc,
        });
    }

    bail!("hoplet.toml must declare `version = 2` with `[services.*]` (or legacy `app = \"...\"`)")
}

fn parse_v1_table(root: &Table) -> Result<ProjectSpec> {
    reject_unknown_keys(
        root,
        "legacy hoplet.toml",
        &[
            "app",
            "project",
            "context",
            "server",
            "image",
            "port",
            "dockerfile",
            "health_path",
            "memory_mb",
            "cpu_millis",
            "remote_build",
            "volumes",
            "domains",
        ],
    )?;
    let app_name = get_str(root, "app")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| anyhow!("legacy hoplet.toml is missing `app`"))?;
    let project_name = get_str(root, "project")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| app_name.clone());
    let server = get_str(root, "context").or_else(|| get_str(root, "server"));

    let mut svc = ServiceSpec::default();
    if let Some(image) = get_str(root, "image") {
        svc.source = Some(ServiceSourceSpec::Image { image });
    } else {
        svc.source = Some(ServiceSourceSpec::Local { path: ".".into() });
    }
    svc.port = get_u16(root, "port")?;
    svc.dockerfile = get_str(root, "dockerfile");
    if let Some(hp) = get_str(root, "health_path") {
        svc.health = Some(HealthSpec {
            path: Some(hp),
            grace_secs: None,
        });
    }
    if let Some(mem_mb) = get_u32(root, "memory_mb")? {
        svc.memory = Some(MemorySpec {
            high_bytes: None,
            max_bytes: Some(mb_to_bytes(mem_mb)),
        });
    }
    if let Some(cpu_m) = get_u32(root, "cpu_millis")? {
        svc.cpu = Some(f64::from(cpu_m) / 1000.0);
    }
    if let Some(rb) = root.get("remote_build").and_then(|v| v.as_bool()) {
        svc.build_where = Some(if rb { "remote" } else { "local" }.into());
    }
    svc.volumes = get_string_array(root, "volumes")?;
    svc.domains = get_string_array(root, "domains")?;

    let mut services = BTreeMap::new();
    services.insert(app_name, svc);

    Ok(ProjectSpec {
        version: 2,
        project: ProjectMetaSpec {
            name: project_name,
            server,
            node: None,
        },
        defaults: None,
        sync: None,
        services,
        databases: BTreeMap::new(),
        previews: None,
    })
}

fn parse_v2_table(root: &Table) -> Result<ProjectSpec> {
    reject_unknown_keys(
        root,
        "root",
        &[
            "version",
            "project",
            "defaults",
            "sync",
            "services",
            "databases",
            "previews",
        ],
    )?;
    let project = match root.get("project").and_then(|i| i.as_table_like()) {
        Some(tbl) => {
            reject_unknown_keys(tbl, "[project]", &["name", "server", "node"])?;
            ProjectMetaSpec {
                name: get_str_like(tbl, "name").unwrap_or_default(),
                server: get_str_like(tbl, "server"),
                node: get_str_like(tbl, "node"),
            }
        }
        None => ProjectMetaSpec::default(),
    };

    let defaults = match root.get("defaults").and_then(|i| i.as_table_like()) {
        Some(tbl) => {
            reject_unknown_keys(tbl, "[defaults]", &["memory", "sleep_after", "build_where"])?;
            Some(DefaultsSpec {
                memory: parse_memory_item(tbl.get("memory"))?,
                sleep_after_secs: parse_duration_item(tbl.get("sleep_after"))?,
                build_where: get_str_like(tbl, "build_where"),
            })
        }
        None => None,
    };

    let sync = match root.get("sync").and_then(|i| i.as_table_like()) {
        Some(tbl) => {
            reject_unknown_keys(tbl, "[sync]", &["annotate"])?;
            Some(SyncSpec {
                annotate: tbl
                    .get("annotate")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
            })
        }
        None => None,
    };

    let mut services = BTreeMap::new();
    if let Some(svcs) = root.get("services").and_then(|i| i.as_table_like()) {
        for (name, item) in svcs.iter() {
            let tbl = item
                .as_table_like()
                .ok_or_else(|| anyhow!("services.{name} must be a table"))?;
            services.insert(
                name.to_string(),
                parse_service_table(tbl).map_err(|e| anyhow!("parsing services.{name}: {e:#}"))?,
            );
        }
    }

    let mut databases = BTreeMap::new();
    if let Some(dbs) = root.get("databases").and_then(|i| i.as_table_like()) {
        for (name, item) in dbs.iter() {
            let tbl = item
                .as_table_like()
                .ok_or_else(|| anyhow!("databases.{name} must be a table"))?;
            databases.insert(
                name.to_string(),
                parse_database_table(tbl)
                    .map_err(|e| anyhow!("parsing databases.{name}: {e:#}"))?,
            );
        }
    }

    let previews = match root.get("previews").and_then(|i| i.as_table_like()) {
        Some(tbl) => Some(parse_previews_table(tbl)?),
        None => None,
    };

    Ok(ProjectSpec {
        version: 2,
        project,
        defaults,
        sync,
        services,
        databases,
        previews,
    })
}

fn parse_service_table(tbl: &dyn TableLike) -> Result<ServiceSpec> {
    reject_unknown_keys(
        tbl,
        "service table",
        &[
            "source",
            "image",
            "git",
            "from",
            "framework",
            "kind",
            "build_type",
            "build",
            "start",
            "release",
            "dockerfile",
            "compose_path",
            "compose",
            "compose_service",
            "build_where",
            "port",
            "domains",
            "health",
            "memory",
            "cpu",
            "volumes",
            "sleep_after",
            "static",
            "env",
            "build_env",
            "runtime",
            "placement",
        ],
    )?;
    let source = if let Some(img) = get_str_like(tbl, "image") {
        Some(ServiceSourceSpec::Image { image: img })
    } else if let Some(git) = tbl.get("git").and_then(|i| i.as_table_like()) {
        reject_unknown_keys(git, "git table", &["url", "branch"])?;
        let url = get_str_like(git, "url").ok_or_else(|| anyhow!("git.url is required"))?;
        Some(ServiceSourceSpec::Git {
            url,
            branch: get_str_like(git, "branch"),
        })
    } else if let Some(src_item) = tbl.get("source") {
        if let Some(path) = src_item.as_str() {
            Some(ServiceSourceSpec::Local {
                path: path.to_string(),
            })
        } else if let Some(src_tbl) = src_item.as_table_like() {
            reject_unknown_keys(src_tbl, "source table", &["url", "branch", "image", "path"])?;
            if let Some(url) = get_str_like(src_tbl, "url") {
                Some(ServiceSourceSpec::Git {
                    url,
                    branch: get_str_like(src_tbl, "branch"),
                })
            } else if let Some(img) = get_str_like(src_tbl, "image") {
                Some(ServiceSourceSpec::Image { image: img })
            } else if let Some(path) = get_str_like(src_tbl, "path") {
                Some(ServiceSourceSpec::Local { path })
            } else {
                bail!("source table must specify `url`, `image`, or `path`")
            }
        } else {
            bail!("`source` must be a path string or table")
        }
    } else {
        None
    };

    let build_tbl = tbl.get("build").and_then(|i| i.as_table_like());
    if let Some(bt) = build_tbl {
        reject_unknown_keys(
            bt,
            "build table",
            &[
                "cmd",
                "dockerfile",
                "where",
                "type",
                "compose_path",
                "compose_service",
            ],
        )?;
    }
    let build = tbl
        .get("build")
        .and_then(|i| i.as_str())
        .map(str::to_string)
        .or_else(|| build_tbl.and_then(|t| get_str_like(t, "cmd")));
    let dockerfile = get_str_like(tbl, "dockerfile")
        .or_else(|| build_tbl.and_then(|t| get_str_like(t, "dockerfile")));
    let build_where = get_str_like(tbl, "build_where")
        .or_else(|| build_tbl.and_then(|t| get_str_like(t, "where")));

    let kind = match get_str_like(tbl, "kind") {
        Some(k) => Some(ServiceKind::parse(&k.to_ascii_lowercase()).ok_or_else(|| {
            anyhow!("invalid service kind `{k}` (expected `server` or `static`)")
        })?),
        None => None,
    };
    let build_type = match get_str_like(tbl, "build_type")
        .or_else(|| build_tbl.and_then(|t| get_str_like(t, "type")))
    {
        Some(bt) => Some(
            hoplet_api::BuildType::parse(&bt.to_ascii_lowercase()).ok_or_else(|| {
                anyhow!(
                    "invalid build_type `{bt}` (expected `auto`, `dockerfile`, `railpack`, `spa`, or `compose`)"
                )
            })?,
        ),
        None => None,
    };
    let compose_path = get_str_like(tbl, "compose_path")
        .or_else(|| get_str_like(tbl, "compose"))
        .or_else(|| build_tbl.and_then(|t| get_str_like(t, "compose_path")));
    let compose_service = get_str_like(tbl, "compose_service")
        .or_else(|| build_tbl.and_then(|t| get_str_like(t, "compose_service")));

    let static_site = match tbl.get("static").and_then(|i| i.as_table_like()) {
        Some(st) => {
            reject_unknown_keys(
                st,
                "static table",
                &["output", "spa", "headers", "redirects"],
            )?;
            let output = get_str_like(st, "output").unwrap_or_else(|| "dist".into());
            let spa = st.get("spa").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut headers = BTreeMap::new();
            if let Some(h_tbl) = st.get("headers").and_then(|i| i.as_table_like()) {
                for (path_pat, h_item) in h_tbl.iter() {
                    if let Some(inner) = h_item.as_table_like() {
                        let mut map = BTreeMap::new();
                        for (hk, hv) in inner.iter() {
                            if let Some(s) = hv.as_str() {
                                map.insert(hk.to_string(), s.to_string());
                            }
                        }
                        headers.insert(path_pat.to_string(), map);
                    }
                }
            }
            let mut redirects = Vec::new();
            if let Some(arr) = st.get("redirects").and_then(|i| i.as_array_of_tables()) {
                for rt in arr.iter() {
                    if let (Some(from), Some(to)) =
                        (get_str_like(rt, "from"), get_str_like(rt, "to"))
                    {
                        let status = rt
                            .get("status")
                            .and_then(|v| v.as_integer())
                            .and_then(|n| u16::try_from(n).ok())
                            .unwrap_or(301);
                        redirects.push(StaticRedirect { from, to, status });
                    }
                }
            } else if let Some(arr) = st.get("redirects").and_then(|i| i.as_array()) {
                for val in arr.iter() {
                    if let Some(inline) = val.as_inline_table()
                        && let (Some(from), Some(to)) = (
                            inline.get("from").and_then(|v| v.as_str()),
                            inline.get("to").and_then(|v| v.as_str()),
                        )
                    {
                        let status = inline
                            .get("status")
                            .and_then(|v| v.as_integer())
                            .and_then(|n| u16::try_from(n).ok())
                            .unwrap_or(301);
                        redirects.push(StaticRedirect {
                            from: from.to_string(),
                            to: to.to_string(),
                            status,
                        });
                    }
                }
            }
            Some(StaticSiteSpec {
                output,
                spa,
                headers,
                redirects,
            })
        }
        None => None,
    };

    let health = match tbl.get("health") {
        Some(item) if item.is_str() => Some(HealthSpec {
            path: item.as_str().map(str::to_string),
            grace_secs: None,
        }),
        Some(item) => {
            let ht = item
                .as_table_like()
                .ok_or_else(|| anyhow!("`health` must be a path string or table"))?;
            reject_unknown_keys(ht, "health table", &["path", "grace"])?;
            let grace_secs = match parse_duration_item(ht.get("grace"))? {
                Some(s) => Some(u32::try_from(s).context("health.grace out of range")?),
                None => None,
            };
            Some(HealthSpec {
                path: get_str_like(ht, "path"),
                grace_secs,
            })
        }
        None => None,
    };

    let cpu = match tbl.get("cpu").and_then(|i| i.as_value()) {
        Some(TomlValue::Float(f)) => Some(*f.value()),
        Some(TomlValue::Integer(n)) => Some(*n.value() as f64),
        Some(_) => bail!("`cpu` must be a number"),
        None => None,
    };

    let runtime = match tbl.get("runtime").and_then(|i| i.as_table_like()) {
        Some(rt) => Some(parse_runtime_table(rt)?),
        None => None,
    };

    let placement = match tbl.get("placement") {
        Some(item) => Some(parse_placement(item)?),
        None => None,
    };

    Ok(ServiceSpec {
        source,
        from: get_str_like(tbl, "from"),
        framework: get_str_like(tbl, "framework"),
        kind,
        build_type,
        build,
        start: get_str_like(tbl, "start"),
        release: get_str_like(tbl, "release"),
        dockerfile,
        compose_path,
        compose_service,
        build_where,
        port: get_u16_like(tbl, "port")?,
        domains: get_string_array_like(tbl, "domains")?,
        health,
        memory: parse_memory_item(tbl.get("memory"))?,
        cpu,
        volumes: get_string_array_like(tbl, "volumes")?,
        sleep_after_secs: parse_duration_item(tbl.get("sleep_after"))?,
        static_site,
        env: get_string_map_like(tbl, "env")?,
        build_env: get_string_map_like(tbl, "build_env")?,
        runtime,
        placement,
    })
}

fn parse_placement(item: &Item) -> Result<PlacementSpec> {
    let tbl = item
        .as_table_like()
        .ok_or_else(|| anyhow!("`placement` must be a table {{ build, run }}"))?;
    reject_unknown_keys(tbl, "placement table", &["build", "run"])?;
    let handle = |key: &str| -> Result<Option<String>> {
        let Some(item) = tbl.get(key) else {
            return Ok(None);
        };
        match item.as_str().filter(|s| !s.trim().is_empty()) {
            Some(s) => Ok(Some(s.to_string())),
            None => bail!("`placement.{key}` must be a non-empty machine name"),
        }
    };
    Ok(PlacementSpec {
        build: handle("build")?,
        run: handle("run")?,
    })
}

fn parse_runtime_table(tbl: &dyn TableLike) -> Result<RuntimeOptionsSpec> {
    reject_unknown_keys(
        tbl,
        "runtime table",
        &[
            "shm_size",
            "ulimits",
            "cap_add",
            "read_only",
            "tmpfs",
            "user",
            "stop_signal",
            "stop_timeout",
            "init",
        ],
    )?;
    let shm_size_bytes = parse_bytes_item(tbl.get("shm_size"))?;
    let ulimits = get_string_map_like(tbl, "ulimits")?;
    let cap_add = get_string_array_like(tbl, "cap_add")?;
    let read_only = tbl.get("read_only").and_then(|v| v.as_bool());
    let tmpfs = get_string_array_like(tbl, "tmpfs")?;
    let user = get_str_like(tbl, "user");
    let stop_signal = get_str_like(tbl, "stop_signal");
    let stop_timeout_secs = match parse_duration_item(tbl.get("stop_timeout"))? {
        Some(s) => Some(u32::try_from(s).context("stop_timeout out of range")?),
        None => None,
    };
    let init = tbl.get("init").and_then(|v| v.as_bool());

    Ok(RuntimeOptionsSpec {
        shm_size_bytes,
        ulimits,
        cap_add,
        read_only,
        tmpfs,
        user,
        stop_signal,
        stop_timeout_secs,
        init,
    })
}

fn parse_database_table(tbl: &dyn TableLike) -> Result<DatabaseSpec> {
    reject_unknown_keys(
        tbl,
        "database table",
        &["engine", "version", "memory", "backups"],
    )?;
    let eng_str =
        get_str_like(tbl, "engine").ok_or_else(|| anyhow!("database table is missing `engine`"))?;
    let engine = DatabaseEngine::parse(&eng_str.to_ascii_lowercase())
        .ok_or_else(|| anyhow!("unknown database engine `{eng_str}`"))?;
    let backups = match tbl.get("backups").and_then(|i| i.as_table_like()) {
        Some(bt) => {
            reject_unknown_keys(bt, "backups table", &["schedule", "keep"])?;
            Some(DatabaseBackupSpec {
                schedule: get_str_like(bt, "schedule").unwrap_or_else(|| "daily".into()),
                keep: bt
                    .get("keep")
                    .and_then(|v| v.as_integer())
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(7),
            })
        }
        None => None,
    };
    Ok(DatabaseSpec {
        engine,
        version: get_str_like(tbl, "version"),
        memory: parse_memory_item(tbl.get("memory"))?,
        backups,
    })
}

fn parse_previews_table(tbl: &dyn TableLike) -> Result<PreviewsSpec> {
    reject_unknown_keys(
        tbl,
        "[previews]",
        &[
            "domain",
            "tls_mode",
            "access",
            "services",
            "auto",
            "sleep_after",
            "ttl",
            "memory",
            "env",
        ],
    )?;
    let domain =
        get_str_like(tbl, "domain").ok_or_else(|| anyhow!("[previews] requires `domain`"))?;
    Ok(PreviewsSpec {
        domain,
        tls_mode: tbl
            .get("tls_mode")
            .map(|v| {
                v.as_str().and_then(TlsMode::parse).ok_or_else(|| {
                    anyhow!("previews.tls_mode must be auto, internal, off, or tailscale")
                })
            })
            .transpose()?,
        access: tbl
            .get("access")
            .map(|v| {
                v.as_str()
                    .and_then(Access::parse)
                    .filter(|mode| *mode != Access::Local)
                    .ok_or_else(|| anyhow!("previews.access must be public, lan, or tailscale"))
            })
            .transpose()?,
        services: get_string_array_like(tbl, "services")?,
        auto: tbl.get("auto").and_then(|v| v.as_bool()).unwrap_or(false),
        sleep_after_secs: parse_duration_item(tbl.get("sleep_after"))?,
        ttl_secs: parse_duration_item(tbl.get("ttl"))?,
        memory: parse_memory_item(tbl.get("memory"))?,
        env: get_string_map_like(tbl, "env")?,
    })
}

fn parse_memory_item(item: Option<&Item>) -> Result<Option<MemorySpec>> {
    let Some(item) = item else {
        return Ok(None);
    };
    if let Some(s) = item.as_str() {
        return Ok(Some(MemorySpec {
            high_bytes: None,
            max_bytes: Some(parse_bytes(s)?),
        }));
    }
    if let Some(n) = item.as_integer() {
        if n < 0 {
            bail!("memory cannot be negative");
        }
        return Ok(Some(MemorySpec {
            high_bytes: None,
            max_bytes: Some(n as u64),
        }));
    }
    let tbl = item
        .as_table_like()
        .ok_or_else(|| anyhow!("`memory` must be a string, integer, or table {{ high, max }}"))?;
    reject_unknown_keys(tbl, "memory table", &["high", "max"])?;
    Ok(Some(MemorySpec {
        high_bytes: parse_bytes_item(tbl.get("high"))?,
        max_bytes: parse_bytes_item(tbl.get("max"))?,
    }))
}

fn reject_unknown_keys(tbl: &dyn TableLike, context: &str, allowed: &[&str]) -> Result<()> {
    for (key, _) in tbl.iter() {
        if !allowed.contains(&key) {
            if let Some(suggestion) = suggest_closest_key(key, allowed) {
                bail!("unknown key `{key}` in {context} (did you mean `{suggestion}`?)");
            }
            bail!("unknown key `{key}` in {context}");
        }
    }
    Ok(())
}

fn suggest_closest_key<'a>(needle: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let needle_lc = needle.to_ascii_lowercase();
    candidates
        .iter()
        .filter_map(|&cand| {
            let d = levenshtein(&needle_lc, &cand.to_ascii_lowercase());
            let max_dist = if cand.len() <= 3 { 1 } else { 2 };
            (d <= max_dist).then_some((d, cand))
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

fn parse_bytes_item(item: Option<&Item>) -> Result<Option<u64>> {
    let Some(item) = item else {
        return Ok(None);
    };
    if let Some(s) = item.as_str() {
        return Ok(Some(parse_bytes(s)?));
    }
    if let Some(n) = item.as_integer() {
        if n < 0 {
            bail!("byte size cannot be negative");
        }
        return Ok(Some(n as u64));
    }
    bail!("expected byte size string (e.g. \"512M\") or integer")
}

fn parse_duration_item(item: Option<&Item>) -> Result<Option<u64>> {
    let Some(item) = item else {
        return Ok(None);
    };
    if let Some(s) = item.as_str() {
        return Ok(Some(parse_duration(s)?));
    }
    if let Some(n) = item.as_integer() {
        if n < 0 {
            bail!("duration cannot be negative");
        }
        return Ok(Some(n as u64));
    }
    if let Some(b) = item.as_bool() {
        if !b {
            return Ok(Some(0));
        }
    }
    bail!("expected duration string (e.g. \"10m\", \"off\") or integer seconds")
}

fn get_str(tbl: &Table, key: &str) -> Option<String> {
    tbl.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn get_str_like(tbl: &dyn TableLike, key: &str) -> Option<String> {
    tbl.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn get_u16(tbl: &Table, key: &str) -> Result<Option<u16>> {
    match tbl.get(key) {
        None => Ok(None),
        Some(i) => {
            let n = i
                .as_integer()
                .ok_or_else(|| anyhow!("`{key}` must be an integer"))?;
            Ok(Some(
                u16::try_from(n).with_context(|| format!("`{key}` out of u16 range"))?,
            ))
        }
    }
}

fn get_u16_like(tbl: &dyn TableLike, key: &str) -> Result<Option<u16>> {
    match tbl.get(key) {
        None => Ok(None),
        Some(i) => {
            let n = i
                .as_integer()
                .ok_or_else(|| anyhow!("`{key}` must be an integer"))?;
            Ok(Some(
                u16::try_from(n).with_context(|| format!("`{key}` out of u16 range"))?,
            ))
        }
    }
}

fn get_u32(tbl: &Table, key: &str) -> Result<Option<u32>> {
    match tbl.get(key) {
        None => Ok(None),
        Some(i) => {
            let n = i
                .as_integer()
                .ok_or_else(|| anyhow!("`{key}` must be an integer"))?;
            Ok(Some(
                u32::try_from(n).with_context(|| format!("`{key}` out of u32 range"))?,
            ))
        }
    }
}

fn get_string_array(tbl: &Table, key: &str) -> Result<Vec<String>> {
    get_string_array_like(tbl, key)
}

fn get_string_array_like(tbl: &dyn TableLike, key: &str) -> Result<Vec<String>> {
    let Some(item) = tbl.get(key) else {
        return Ok(Vec::new());
    };
    let arr = item
        .as_array()
        .ok_or_else(|| anyhow!("`{key}` must be an array of strings"))?;
    let mut out = Vec::with_capacity(arr.len());
    for v in arr.iter() {
        let s = v
            .as_str()
            .ok_or_else(|| anyhow!("`{key}` entries must be strings"))?;
        out.push(s.to_string());
    }
    Ok(out)
}

fn get_string_map_like(tbl: &dyn TableLike, key: &str) -> Result<BTreeMap<String, String>> {
    let Some(item) = tbl.get(key) else {
        return Ok(BTreeMap::new());
    };
    let map_tbl = item
        .as_table_like()
        .ok_or_else(|| anyhow!("`{key}` must be a table"))?;
    let mut out = BTreeMap::new();
    for (k, v) in map_tbl.iter() {
        let s = match v.as_value() {
            Some(TomlValue::String(s)) => s.value().clone(),
            Some(TomlValue::Integer(n)) => n.value().to_string(),
            Some(TomlValue::Float(f)) => f.value().to_string(),
            Some(TomlValue::Boolean(b)) => b.value().to_string(),
            _ => bail!("`{key}.{k}` must be a scalar value"),
        };
        out.insert(k.to_string(), s);
    }
    Ok(out)
}

/// Migrate a legacy v1 `hoplet.toml` to v2, preserving top-level and key comments by
/// moving them onto their mapped v2 keys.
pub fn migrate_v1_to_v2(input: &str) -> Result<String> {
    let parsed = parse_toml(input)?;
    if parsed.format_version == 2 {
        return Ok(input.to_string());
    }
    let root = parsed.document.as_table();

    // Collect leading comments attached to each v1 key.
    let key_comments = |key: &str| -> String {
        root.key(key)
            .and_then(|k| k.leaf_decor().prefix())
            .and_then(|s| s.as_str())
            .map(|p| {
                p.lines()
                    .filter(|l| l.trim_start().starts_with('#'))
                    .map(|l| format!("{l}\n"))
                    .collect::<String>()
            })
            .unwrap_or_default()
    };

    let mut out = String::new();
    out.push_str("#:schema https://raw.githubusercontent.com/hoplet-org/hoplet/main/docs/public/schema/hoplet.v2.json\n");
    out.push_str("version = 2\n\n");

    let proj_comment = key_comments("project");
    if !proj_comment.is_empty() {
        out.push_str(&proj_comment);
    }
    out.push_str("[project]\n");
    out.push_str(&format!("name = {:?}\n", parsed.spec.project.name));
    if let Some(server) = &parsed.spec.project.server {
        let c = key_comments("context");
        if !c.is_empty() {
            out.push_str(&c);
        }
        out.push_str(&format!("server = {:?}\n", server));
    }

    for (svc_name, svc) in &parsed.spec.services {
        out.push('\n');
        let app_c = key_comments("app");
        if !app_c.is_empty() {
            out.push_str(&app_c);
        }
        out.push_str(&format!("[services.{svc_name}]\n"));
        if let Some(src) = &svc.source {
            let ic = key_comments("image");
            if !ic.is_empty() {
                out.push_str(&ic);
            }
            match src {
                ServiceSourceSpec::Image { image } => {
                    out.push_str(&format!("image = {:?}\n", image));
                }
                ServiceSourceSpec::Local { path } => {
                    out.push_str(&format!("source = {:?}\n", path));
                }
                ServiceSourceSpec::Git { url, branch } => {
                    if let Some(b) = branch {
                        out.push_str(&format!("git = {{ url = {:?}, branch = {:?} }}\n", url, b));
                    } else {
                        out.push_str(&format!("git = {{ url = {:?} }}\n", url));
                    }
                }
            }
        }
        if let Some(df) = &svc.dockerfile {
            out.push_str(&key_comments("dockerfile"));
            out.push_str(&format!("dockerfile = {:?}\n", df));
        }
        if let Some(port) = svc.port {
            out.push_str(&key_comments("port"));
            out.push_str(&format!("port = {port}\n"));
        }
        if let Some(h) = &svc.health
            && let Some(path) = &h.path
        {
            out.push_str(&key_comments("health_path"));
            out.push_str(&format!("health = {{ path = {:?} }}\n", path));
        }
        if let Some(mem) = &svc.memory
            && let Some(max) = mem.max_bytes
        {
            out.push_str(&key_comments("memory_mb"));
            out.push_str(&format!("memory = {{ max = {:?} }}\n", format_bytes(max)));
        }
        if let Some(cpu) = svc.cpu {
            out.push_str(&key_comments("cpu_millis"));
            out.push_str(&format!("cpu = {cpu}\n"));
        }
        if let Some(bw) = &svc.build_where {
            out.push_str(&key_comments("remote_build"));
            out.push_str(&format!("build_where = {:?}\n", bw));
        }
        if !svc.volumes.is_empty() {
            out.push_str(&key_comments("volumes"));
            let vals: Vec<String> = svc.volumes.iter().map(|v| format!("{v:?}")).collect();
            out.push_str(&format!("volumes = [{}]\n", vals.join(", ")));
        }
        if !svc.domains.is_empty() {
            out.push_str(&key_comments("domains"));
            let vals: Vec<String> = svc.domains.iter().map(|d| format!("{d:?}")).collect();
            out.push_str(&format!("domains = [{}]\n", vals.join(", ")));
        }
    }

    Ok(out)
}

/// Render a clean human-readable `hoplet.toml` v2 file from a [`ProjectSpec`].
pub fn render_v2(spec: &ProjectSpec) -> String {
    let mut out = String::new();
    out.push_str("#:schema https://raw.githubusercontent.com/hoplet-org/hoplet/main/docs/public/schema/hoplet.v2.json\n");
    out.push_str("version = 2\n\n");

    out.push_str("[project]\n");
    out.push_str(&format!("name = {:?}\n", spec.project.name));
    if let Some(server) = &spec.project.server {
        out.push_str(&format!("server = {:?}\n", server));
    }
    if let Some(node) = &spec.project.node {
        out.push_str(&format!("node = {:?}\n", node));
    }

    if let Some(defs) = &spec.defaults
        && (defs.memory.is_some() || defs.sleep_after_secs.is_some() || defs.build_where.is_some())
    {
        out.push_str("\n[defaults]\n");
        if let Some(mem) = &defs.memory {
            out.push_str(&format!("memory = {}\n", render_memory_inline(mem)));
        }
        if let Some(sa) = defs.sleep_after_secs {
            out.push_str(&format!("sleep_after = {:?}\n", format_duration(sa)));
        }
        if let Some(bw) = &defs.build_where {
            out.push_str(&format!("build_where = {:?}\n", bw));
        }
    }

    if let Some(sync) = &spec.sync
        && !sync.annotate
    {
        out.push_str("\n[sync]\nannotate = false\n");
    }

    for (name, svc) in &spec.services {
        out.push_str(&format!("\n[services.{name}]\n"));
        if let Some(src) = &svc.source {
            match src {
                ServiceSourceSpec::Local { path } => {
                    out.push_str(&format!("source = {:?}\n", path));
                }
                ServiceSourceSpec::Image { image } => {
                    out.push_str(&format!("image = {:?}\n", image));
                }
                ServiceSourceSpec::Git { url, branch } => {
                    if let Some(b) = branch {
                        out.push_str(&format!("git = {{ url = {:?}, branch = {:?} }}\n", url, b));
                    } else {
                        out.push_str(&format!("git = {{ url = {:?} }}\n", url));
                    }
                }
            }
        }
        if let Some(from) = &svc.from {
            out.push_str(&format!("from = {:?}\n", from));
        }
        if let Some(fw) = &svc.framework {
            out.push_str(&format!("framework = {:?}\n", fw));
        }
        if let Some(kind) = svc.kind
            && kind == ServiceKind::Static
            && svc.static_site.is_none()
        {
            out.push_str("kind = \"static\"\n");
        }
        if let Some(bt) = svc.build_type
            && bt != hoplet_api::BuildType::Auto
        {
            out.push_str(&format!("build_type = {:?}\n", bt.as_str()));
        }
        if let Some(df) = &svc.dockerfile {
            out.push_str(&format!("dockerfile = {:?}\n", df));
        }
        if let Some(cp) = &svc.compose_path {
            out.push_str(&format!("compose_path = {:?}\n", cp));
        }
        if let Some(cs) = &svc.compose_service {
            out.push_str(&format!("compose_service = {:?}\n", cs));
        }
        if let Some(build) = &svc.build {
            out.push_str(&format!("build = {:?}\n", build));
        }
        if let Some(start) = &svc.start {
            out.push_str(&format!("start = {:?}\n", start));
        }
        if let Some(release) = &svc.release {
            out.push_str(&format!("release = {:?}\n", release));
        }
        if let Some(bw) = &svc.build_where {
            out.push_str(&format!("build_where = {:?}\n", bw));
        }
        if let Some(st) = &svc.static_site {
            out.push_str(&format!(
                "static = {{ output = {:?}, spa = {} }}\n",
                st.output, st.spa
            ));
        }
        if let Some(port) = svc.port
            && port > 0
        {
            out.push_str(&format!("port = {port}\n"));
        }
        if !svc.domains.is_empty() {
            let vals: Vec<String> = svc.domains.iter().map(|d| format!("{d:?}")).collect();
            out.push_str(&format!("domains = [{}]\n", vals.join(", ")));
        }
        if let Some(h) = &svc.health {
            let mut parts = Vec::new();
            if let Some(p) = &h.path {
                parts.push(format!("path = {:?}", p));
            }
            if let Some(g) = h.grace_secs
                && g > 0
            {
                parts.push(format!("grace = {:?}", format_duration(u64::from(g))));
            }
            if !parts.is_empty() {
                out.push_str(&format!("health = {{ {} }}\n", parts.join(", ")));
            }
        }
        if let Some(mem) = &svc.memory
            && (mem.high_bytes.is_some() || mem.max_bytes.is_some())
        {
            out.push_str(&format!("memory = {}\n", render_memory_inline(mem)));
        }
        if let Some(cpu) = svc.cpu {
            out.push_str(&format!("cpu = {cpu}\n"));
        }
        if !svc.volumes.is_empty() {
            let vals: Vec<String> = svc.volumes.iter().map(|v| format!("{v:?}")).collect();
            out.push_str(&format!("volumes = [{}]\n", vals.join(", ")));
        }
        if let Some(sa) = svc.sleep_after_secs {
            out.push_str(&format!("sleep_after = {:?}\n", format_duration(sa)));
        }
        if let Some(pl) = &svc.placement
            && !pl.is_empty()
        {
            let parts: Vec<String> = [("build", &pl.build), ("run", &pl.run)]
                .into_iter()
                .filter_map(|(k, v)| v.as_ref().map(|v| format!("{k} = {v:?}")))
                .collect();
            out.push_str(&format!("placement = {{ {} }}\n", parts.join(", ")));
        }

        if !svc.env.is_empty() {
            out.push_str(&format!("\n[services.{name}.env]\n"));
            for (k, v) in &svc.env {
                out.push_str(&format!("{k} = {:?}\n", v));
            }
        }
        if !svc.build_env.is_empty() {
            out.push_str(&format!("\n[services.{name}.build_env]\n"));
            for (k, v) in &svc.build_env {
                out.push_str(&format!("{k} = {:?}\n", v));
            }
        }
        if let Some(rt) = &svc.runtime
            && !rt.is_empty()
        {
            out.push_str(&format!("\n[services.{name}.runtime]\n"));
            if let Some(shm) = rt.shm_size_bytes {
                out.push_str(&format!("shm_size = {:?}\n", format_bytes(shm)));
            }
            if let Some(ro) = rt.read_only {
                out.push_str(&format!("read_only = {ro}\n"));
            }
            if let Some(init) = rt.init {
                out.push_str(&format!("init = {init}\n"));
            }
            if let Some(u) = &rt.user {
                out.push_str(&format!("user = {:?}\n", u));
            }
            if let Some(sig) = &rt.stop_signal {
                out.push_str(&format!("stop_signal = {:?}\n", sig));
            }
            if let Some(t) = rt.stop_timeout_secs {
                out.push_str(&format!(
                    "stop_timeout = {:?}\n",
                    format_duration(u64::from(t))
                ));
            }
            if !rt.cap_add.is_empty() {
                let vals: Vec<String> = rt.cap_add.iter().map(|v| format!("{v:?}")).collect();
                out.push_str(&format!("cap_add = [{}]\n", vals.join(", ")));
            }
            if !rt.tmpfs.is_empty() {
                let vals: Vec<String> = rt.tmpfs.iter().map(|v| format!("{v:?}")).collect();
                out.push_str(&format!("tmpfs = [{}]\n", vals.join(", ")));
            }
        }
    }

    for (name, db) in &spec.databases {
        out.push_str(&format!("\n[databases.{name}]\n"));
        out.push_str(&format!("engine = {:?}\n", db.engine.as_str()));
        if let Some(ver) = &db.version {
            out.push_str(&format!("version = {:?}\n", ver));
        }
        if let Some(mem) = &db.memory
            && (mem.high_bytes.is_some() || mem.max_bytes.is_some())
        {
            out.push_str(&format!("memory = {}\n", render_memory_inline(mem)));
        }
        if let Some(bk) = &db.backups {
            out.push_str(&format!(
                "backups = {{ schedule = {:?}, keep = {} }}\n",
                bk.schedule, bk.keep
            ));
        }
    }

    if let Some(prev) = &spec.previews {
        out.push_str("\n[previews]\n");
        out.push_str(&format!("domain = {:?}\n", prev.domain));
        if let Some(tls_mode) = prev.tls_mode {
            out.push_str(&format!("tls_mode = {:?}\n", tls_mode.as_str()));
        }
        if let Some(access) = prev.access {
            out.push_str(&format!("access = {:?}\n", access.as_str()));
        }
        if !prev.services.is_empty() {
            let vals: Vec<String> = prev.services.iter().map(|s| format!("{s:?}")).collect();
            out.push_str(&format!("services = [{}]\n", vals.join(", ")));
        }
        if prev.auto {
            out.push_str("auto = true\n");
        }
        if let Some(sa) = prev.sleep_after_secs {
            out.push_str(&format!("sleep_after = {:?}\n", format_duration(sa)));
        }
        if let Some(ttl) = prev.ttl_secs {
            out.push_str(&format!("ttl = {:?}\n", format_duration(ttl)));
        }
        if let Some(mem) = &prev.memory
            && (mem.high_bytes.is_some() || mem.max_bytes.is_some())
        {
            out.push_str(&format!("memory = {}\n", render_memory_inline(mem)));
        }
        if !prev.env.is_empty() {
            out.push_str("\n[previews.env]\n");
            for (k, v) in &prev.env {
                out.push_str(&format!("{k} = {:?}\n", v));
            }
        }
    }

    out
}

fn render_memory_inline(mem: &MemorySpec) -> String {
    let mut parts = Vec::new();
    if let Some(h) = mem.high_bytes {
        parts.push(format!("high = {:?}", format_bytes(h)));
    }
    if let Some(m) = mem.max_bytes {
        parts.push(format!("max = {:?}", format_bytes(m)));
    }
    format!("{{ {} }}", parts.join(", "))
}
