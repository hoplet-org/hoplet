//! Canonical field-path diffing, patch application, and Terraform-style rendering.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use hoplet_api::{
    DatabaseEngine, DatabaseSpec, DefaultsSpec, HealthSpec, MemorySpec, PlacementSpec,
    PreviewsSpec, ProjectSpec, RuntimeOptionsSpec, ServiceKind, ServiceSourceSpec, ServiceSpec,
    SpecChange, SpecPatchOp, StaticSiteSpec,
};
use serde_json::{Value, json};

use crate::{
    canonical::normalize,
    units::{format_bytes, format_duration, parse_bytes, parse_duration},
};

/// Flatten a normalized [`ProjectSpec`] into canonical `path -> JSON value` entries.
pub fn flatten_fields(spec: &ProjectSpec) -> BTreeMap<String, Value> {
    let norm = normalize(spec);
    let mut map = BTreeMap::new();

    map.insert("project.name".into(), json!(norm.project.name));
    if let Some(s) = &norm.project.server {
        map.insert("project.server".into(), json!(s));
    }
    if let Some(n) = &norm.project.node {
        map.insert("project.node".into(), json!(n));
    }

    if let Some(def) = &norm.defaults {
        if let Some(mem) = &def.memory {
            if let Some(h) = mem.high_bytes {
                map.insert("defaults.memory.high".into(), json!(h));
            }
            if let Some(m) = mem.max_bytes {
                map.insert("defaults.memory.max".into(), json!(m));
            }
        }
        if let Some(sa) = def.sleep_after_secs {
            map.insert("defaults.sleep_after".into(), json!(sa));
        }
        if let Some(bw) = &def.build_where {
            map.insert("defaults.build_where".into(), json!(bw));
        }
    }

    for (name, svc) in &norm.services {
        let p = format!("services.{name}");
        if let Some(src) = &svc.source {
            map.insert(format!("{p}.source"), serde_json::to_value(src).unwrap());
        }
        if let Some(v) = &svc.from {
            map.insert(format!("{p}.from"), json!(v));
        }
        if let Some(v) = &svc.framework {
            map.insert(format!("{p}.framework"), json!(v));
        }
        if let Some(v) = svc.kind {
            map.insert(format!("{p}.kind"), json!(v.as_str()));
        }
        if let Some(v) = svc.build_type
            && v != hoplet_api::BuildType::Auto
        {
            map.insert(format!("{p}.build_type"), json!(v.as_str()));
        }
        if let Some(v) = &svc.build {
            map.insert(format!("{p}.build"), json!(v));
        }
        if let Some(v) = &svc.start {
            map.insert(format!("{p}.start"), json!(v));
        }
        if let Some(v) = &svc.release {
            map.insert(format!("{p}.release"), json!(v));
        }
        if let Some(v) = &svc.dockerfile {
            map.insert(format!("{p}.dockerfile"), json!(v));
        }
        if let Some(v) = &svc.compose_path {
            map.insert(format!("{p}.compose_path"), json!(v));
        }
        if let Some(v) = &svc.compose_service {
            map.insert(format!("{p}.compose_service"), json!(v));
        }
        if let Some(v) = &svc.build_where {
            map.insert(format!("{p}.build_where"), json!(v));
        }
        if let Some(v) = svc.port {
            map.insert(format!("{p}.port"), json!(v));
        }
        if !svc.domains.is_empty() {
            map.insert(format!("{p}.domains"), json!(svc.domains));
        }
        if let Some(h) = &svc.health {
            if let Some(hp) = &h.path {
                map.insert(format!("{p}.health.path"), json!(hp));
            }
            if let Some(g) = h.grace_secs {
                map.insert(format!("{p}.health.grace"), json!(g));
            }
        }
        if let Some(mem) = &svc.memory {
            if let Some(h) = mem.high_bytes {
                map.insert(format!("{p}.memory.high"), json!(h));
            }
            if let Some(m) = mem.max_bytes {
                map.insert(format!("{p}.memory.max"), json!(m));
            }
        }
        if let Some(c) = svc.cpu {
            map.insert(format!("{p}.cpu"), json!(c));
        }
        if !svc.volumes.is_empty() {
            map.insert(format!("{p}.volumes"), json!(svc.volumes));
        }
        if let Some(sa) = svc.sleep_after_secs {
            map.insert(format!("{p}.sleep_after"), json!(sa));
        }
        if let Some(st) = &svc.static_site {
            map.insert(format!("{p}.static.output"), json!(st.output));
            map.insert(format!("{p}.static.spa"), json!(st.spa));
            if !st.headers.is_empty() {
                map.insert(format!("{p}.static.headers"), json!(st.headers));
            }
            if !st.redirects.is_empty() {
                map.insert(format!("{p}.static.redirects"), json!(st.redirects));
            }
        }
        for (k, v) in &svc.env {
            map.insert(format!("{p}.env.{k}"), json!(v));
        }
        for (k, v) in &svc.build_env {
            map.insert(format!("{p}.build_env.{k}"), json!(v));
        }
        if let Some(pl) = &svc.placement {
            if let Some(v) = &pl.build {
                map.insert(format!("{p}.placement.build"), json!(v));
            }
            if let Some(v) = &pl.run {
                map.insert(format!("{p}.placement.run"), json!(v));
            }
        }
        if let Some(rt) = &svc.runtime {
            if let Some(v) = rt.shm_size_bytes {
                map.insert(format!("{p}.runtime.shm_size"), json!(v));
            }
            if let Some(v) = rt.read_only {
                map.insert(format!("{p}.runtime.read_only"), json!(v));
            }
            if let Some(v) = rt.init {
                map.insert(format!("{p}.runtime.init"), json!(v));
            }
            if let Some(v) = &rt.user {
                map.insert(format!("{p}.runtime.user"), json!(v));
            }
            if let Some(v) = &rt.stop_signal {
                map.insert(format!("{p}.runtime.stop_signal"), json!(v));
            }
            if let Some(v) = rt.stop_timeout_secs {
                map.insert(format!("{p}.runtime.stop_timeout"), json!(v));
            }
            if !rt.cap_add.is_empty() {
                map.insert(format!("{p}.runtime.cap_add"), json!(rt.cap_add));
            }
            if !rt.tmpfs.is_empty() {
                map.insert(format!("{p}.runtime.tmpfs"), json!(rt.tmpfs));
            }
            if !rt.ulimits.is_empty() {
                map.insert(format!("{p}.runtime.ulimits"), json!(rt.ulimits));
            }
        }
    }

    for (name, db) in &norm.databases {
        let p = format!("databases.{name}");
        map.insert(format!("{p}.engine"), json!(db.engine.as_str()));
        if let Some(v) = &db.version {
            map.insert(format!("{p}.version"), json!(v));
        }
        if let Some(mem) = &db.memory {
            if let Some(h) = mem.high_bytes {
                map.insert(format!("{p}.memory.high"), json!(h));
            }
            if let Some(m) = mem.max_bytes {
                map.insert(format!("{p}.memory.max"), json!(m));
            }
        }
        if let Some(bk) = &db.backups {
            map.insert(format!("{p}.backups.schedule"), json!(bk.schedule));
            map.insert(format!("{p}.backups.keep"), json!(bk.keep));
        }
    }

    if let Some(prev) = &norm.previews {
        map.insert("previews.domain".into(), json!(prev.domain));
        if let Some(tls_mode) = prev.tls_mode {
            map.insert("previews.tls_mode".into(), json!(tls_mode));
        }
        if let Some(access) = prev.access {
            map.insert("previews.access".into(), json!(access));
        }
        if !prev.services.is_empty() {
            map.insert("previews.services".into(), json!(prev.services));
        }
        map.insert("previews.auto".into(), json!(prev.auto));
        if let Some(sa) = prev.sleep_after_secs {
            map.insert("previews.sleep_after".into(), json!(sa));
        }
        if let Some(ttl) = prev.ttl_secs {
            map.insert("previews.ttl".into(), json!(ttl));
        }
        if let Some(mem) = &prev.memory {
            if let Some(h) = mem.high_bytes {
                map.insert("previews.memory.high".into(), json!(h));
            }
            if let Some(m) = mem.max_bytes {
                map.insert("previews.memory.max".into(), json!(m));
            }
        }
        for (k, v) in &prev.env {
            map.insert(format!("previews.env.{k}"), json!(v));
        }
    }

    map
}

/// Compute canonical field-path changes from `a` to `b`.
pub fn diff(a: &ProjectSpec, b: &ProjectSpec) -> Vec<SpecChange> {
    let fa = flatten_fields(a);
    let fb = flatten_fields(b);
    let keys: BTreeSet<&String> = fa.keys().chain(fb.keys()).collect();
    let mut changes = Vec::new();
    for k in keys {
        match (fa.get(k), fb.get(k)) {
            (None, Some(new)) => changes.push(SpecChange {
                path: k.clone(),
                op: "add".into(),
                old: None,
                new: Some(new.clone()),
            }),
            (Some(old), None) => changes.push(SpecChange {
                path: k.clone(),
                op: "remove".into(),
                old: Some(old.clone()),
                new: None,
            }),
            (Some(old), Some(new)) if old != new => changes.push(SpecChange {
                path: k.clone(),
                op: "change".into(),
                old: Some(old.clone()),
                new: Some(new.clone()),
            }),
            _ => {}
        }
    }
    changes
}

/// Apply structured field-path patches (`SpecPatchOp`) to a [`ProjectSpec`].
pub fn apply_patch_ops(spec: &ProjectSpec, ops: &[SpecPatchOp]) -> Result<ProjectSpec> {
    let mut out = spec.clone();
    for op in ops {
        apply_single_patch(&mut out, &op.path, op.value.as_ref())?;
    }
    Ok(normalize(&out))
}

pub fn apply_single_patch(spec: &mut ProjectSpec, path: &str, value: Option<&Value>) -> Result<()> {
    let parts: Vec<&str> = path.split('.').collect();
    match parts.as_slice() {
        ["project", "name"] => {
            spec.project.name = as_string(value).unwrap_or_default();
        }
        ["project", "server"] => {
            spec.project.server = as_string(value);
        }
        ["project", "node"] => {
            spec.project.node = as_string(value);
        }
        ["defaults", "memory", sub] => {
            let def = spec.defaults.get_or_insert_with(DefaultsSpec::default);
            let mem = def.memory.get_or_insert_with(MemorySpec::default);
            match *sub {
                "high" => mem.high_bytes = parse_bytes_val(value)?,
                "max" => mem.max_bytes = parse_bytes_val(value)?,
                _ => bail!("unknown field `{path}`"),
            }
        }
        ["defaults", "sleep_after"] => {
            let def = spec.defaults.get_or_insert_with(DefaultsSpec::default);
            def.sleep_after_secs = parse_duration_val(value)?;
        }
        ["defaults", "build_where"] => {
            let def = spec.defaults.get_or_insert_with(DefaultsSpec::default);
            def.build_where = as_string(value);
        }
        ["services", name] => match value {
            None | Some(Value::Null) => {
                spec.services.remove(*name);
            }
            Some(v) => {
                let svc: ServiceSpec = serde_json::from_value(v.clone())?;
                spec.services.insert((*name).to_string(), svc);
            }
        },
        ["services", name, rest @ ..] => {
            if value.is_none() && !spec.services.contains_key(*name) {
                return Ok(());
            }
            let svc = spec.services.entry((*name).to_string()).or_default();
            apply_service_patch(svc, rest, value)?;
        }
        ["databases", name] => match value {
            None | Some(Value::Null) => {
                spec.databases.remove(*name);
            }
            Some(v) => {
                let db: DatabaseSpec = serde_json::from_value(v.clone())?;
                spec.databases.insert((*name).to_string(), db);
            }
        },
        ["databases", name, rest @ ..] => {
            if value.is_none() && !spec.databases.contains_key(*name) {
                return Ok(());
            }
            let db = spec
                .databases
                .entry((*name).to_string())
                .or_insert_with(|| DatabaseSpec {
                    engine: DatabaseEngine::Postgres,
                    version: None,
                    memory: None,
                    backups: None,
                });
            match rest {
                ["engine"] => {
                    if let Some(s) = as_string(value)
                        && let Some(e) = DatabaseEngine::parse(&s)
                    {
                        db.engine = e;
                    }
                }
                ["version"] => db.version = as_string(value),
                ["memory", "high"] => {
                    db.memory.get_or_insert_with(MemorySpec::default).high_bytes =
                        parse_bytes_val(value)?;
                }
                ["memory", "max"] => {
                    db.memory.get_or_insert_with(MemorySpec::default).max_bytes =
                        parse_bytes_val(value)?;
                }
                ["backups", "schedule"] => {
                    if let Some(s) = as_string(value) {
                        db.backups
                            .get_or_insert_with(|| hoplet_api::DatabaseBackupSpec {
                                schedule: "daily".into(),
                                keep: 7,
                            })
                            .schedule = s;
                    } else {
                        db.backups = None;
                    }
                }
                ["backups", "keep"] => {
                    if let Some(n) = value.and_then(|v| v.as_u64()) {
                        db.backups
                            .get_or_insert_with(|| hoplet_api::DatabaseBackupSpec {
                                schedule: "daily".into(),
                                keep: 7,
                            })
                            .keep = n as u32;
                    }
                }
                _ => bail!("unknown database field `{path}`"),
            }
        }
        ["previews"] => match value {
            None | Some(Value::Null) => spec.previews = None,
            Some(v) => spec.previews = Some(serde_json::from_value(v.clone())?),
        },
        ["previews", rest @ ..] => {
            if value.is_none() && spec.previews.is_none() {
                return Ok(());
            }
            let prev = spec.previews.get_or_insert_with(PreviewsSpec::default);
            match rest {
                ["domain"] => prev.domain = as_string(value).unwrap_or_default(),
                ["tls_mode"] => {
                    prev.tls_mode = serde_json::from_value(value.cloned().unwrap_or(Value::Null))?;
                }
                ["access"] => {
                    prev.access = serde_json::from_value(value.cloned().unwrap_or(Value::Null))?;
                }
                ["services"] => prev.services = as_string_vec(value),
                ["auto"] => prev.auto = value.and_then(|v| v.as_bool()).unwrap_or(false),
                ["sleep_after"] => prev.sleep_after_secs = parse_duration_val(value)?,
                ["ttl"] => prev.ttl_secs = parse_duration_val(value)?,
                ["memory", "high"] => {
                    prev.memory
                        .get_or_insert_with(MemorySpec::default)
                        .high_bytes = parse_bytes_val(value)?;
                }
                ["memory", "max"] => {
                    prev.memory
                        .get_or_insert_with(MemorySpec::default)
                        .max_bytes = parse_bytes_val(value)?;
                }
                ["env", k] => match as_string(value) {
                    Some(v) => {
                        prev.env.insert((*k).to_string(), v);
                    }
                    None => {
                        prev.env.remove(*k);
                    }
                },
                _ => bail!("unknown previews field `{path}`"),
            }
        }
        _ => bail!("unknown spec field `{path}`"),
    }
    Ok(())
}

fn apply_service_patch(svc: &mut ServiceSpec, rest: &[&str], value: Option<&Value>) -> Result<()> {
    match rest {
        ["source"] => {
            svc.source = match value {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => Some(ServiceSourceSpec::Local { path: s.clone() }),
                Some(v) => Some(serde_json::from_value(v.clone())?),
            };
        }
        ["from"] => svc.from = as_string(value),
        ["framework"] => svc.framework = as_string(value),
        ["kind"] => {
            svc.kind = as_string(value).and_then(|s| ServiceKind::parse(&s));
        }
        ["build_type"] => {
            svc.build_type = match as_string(value) {
                Some(s) => Some(
                    hoplet_api::BuildType::parse(&s.to_ascii_lowercase())
                        .ok_or_else(|| anyhow::anyhow!("invalid build_type `{s}`"))?,
                ),
                None => None,
            };
        }
        ["build"] => svc.build = as_string(value),
        ["start"] => svc.start = as_string(value),
        ["release"] => svc.release = as_string(value),
        ["dockerfile"] => svc.dockerfile = as_string(value),
        ["compose_path"] => svc.compose_path = as_string(value),
        ["compose_service"] => svc.compose_service = as_string(value),
        ["build_where"] => svc.build_where = as_string(value),
        ["port"] => {
            svc.port = value
                .and_then(|v| v.as_u64())
                .and_then(|n| u16::try_from(n).ok());
        }
        ["domains"] => svc.domains = as_string_vec(value),
        ["volumes"] => svc.volumes = as_string_vec(value),
        ["cpu"] => svc.cpu = value.and_then(|v| v.as_f64()),
        ["sleep_after"] => svc.sleep_after_secs = parse_duration_val(value)?,
        ["health", "path"] => {
            let h = svc.health.get_or_insert_with(HealthSpec::default);
            h.path = as_string(value);
            if h.path.is_none() && h.grace_secs.is_none() {
                svc.health = None;
            }
        }
        ["health", "grace"] => {
            let h = svc.health.get_or_insert_with(HealthSpec::default);
            h.grace_secs = parse_duration_val(value)?.map(|s| s as u32);
            if h.path.is_none() && h.grace_secs.is_none() {
                svc.health = None;
            }
        }
        ["memory", "high"] => {
            let m = svc.memory.get_or_insert_with(MemorySpec::default);
            m.high_bytes = parse_bytes_val(value)?;
            if m.high_bytes.is_none() && m.max_bytes.is_none() {
                svc.memory = None;
            }
        }
        ["memory", "max"] => {
            let m = svc.memory.get_or_insert_with(MemorySpec::default);
            m.max_bytes = parse_bytes_val(value)?;
            if m.high_bytes.is_none() && m.max_bytes.is_none() {
                svc.memory = None;
            }
        }
        ["static", "output"] => match as_string(value) {
            Some(o) => {
                svc.static_site
                    .get_or_insert_with(StaticSiteSpec::default)
                    .output = o;
                svc.kind = Some(ServiceKind::Static);
            }
            None => svc.static_site = None,
        },
        ["static", "spa"] => {
            svc.static_site
                .get_or_insert_with(StaticSiteSpec::default)
                .spa = value.and_then(|v| v.as_bool()).unwrap_or(false);
        }
        ["static", "headers"] => {
            if let Some(v) = value {
                svc.static_site
                    .get_or_insert_with(StaticSiteSpec::default)
                    .headers = serde_json::from_value(v.clone())?;
            } else if let Some(st) = svc.static_site.as_mut() {
                st.headers.clear();
            }
        }
        ["static", "redirects"] => {
            if let Some(v) = value {
                svc.static_site
                    .get_or_insert_with(StaticSiteSpec::default)
                    .redirects = serde_json::from_value(v.clone())?;
            } else if let Some(st) = svc.static_site.as_mut() {
                st.redirects.clear();
            }
        }
        ["placement", sub] => {
            let pl = svc.placement.get_or_insert_with(PlacementSpec::default);
            match *sub {
                "build" => pl.build = as_string(value),
                "run" => pl.run = as_string(value),
                _ => bail!("unknown placement field `{sub}`"),
            }
            if pl.is_empty() {
                svc.placement = None;
            }
        }
        ["env", k] => match as_string(value) {
            Some(v) => {
                svc.env.insert((*k).to_string(), v);
            }
            None => {
                svc.env.remove(*k);
            }
        },
        ["build_env", k] => match as_string(value) {
            Some(v) => {
                svc.build_env.insert((*k).to_string(), v);
            }
            None => {
                svc.build_env.remove(*k);
            }
        },
        ["runtime", sub] => {
            let rt = svc.runtime.get_or_insert_with(RuntimeOptionsSpec::default);
            match *sub {
                "shm_size" => rt.shm_size_bytes = parse_bytes_val(value)?,
                "read_only" => rt.read_only = value.and_then(|v| v.as_bool()),
                "init" => rt.init = value.and_then(|v| v.as_bool()),
                "user" => rt.user = as_string(value),
                "stop_signal" => rt.stop_signal = as_string(value),
                "stop_timeout" => {
                    rt.stop_timeout_secs = parse_duration_val(value)?.map(|s| s as u32)
                }
                "cap_add" => rt.cap_add = as_string_vec(value),
                "tmpfs" => rt.tmpfs = as_string_vec(value),
                "ulimits" => {
                    rt.ulimits = value
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                }
                _ => bail!("unknown runtime field `{sub}`"),
            }
            if rt.is_empty() {
                svc.runtime = None;
            }
        }
        _ => bail!("unknown service field `{}`", rest.join(".")),
    }
    Ok(())
}

fn as_string(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    }
}

fn as_string_vec(v: Option<&Value>) -> Vec<String> {
    v.and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_bytes_val(v: Option<&Value>) -> Result<Option<u64>> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_u64()),
        Some(Value::String(s)) => Ok(Some(parse_bytes(s)?)),
        Some(_) => bail!("invalid byte size value"),
    }
}

fn parse_duration_val(v: Option<&Value>) -> Result<Option<u64>> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_u64()),
        Some(Value::String(s)) => Ok(Some(parse_duration(s)?)),
        Some(Value::Bool(false)) => Ok(Some(0)),
        Some(_) => bail!("invalid duration value"),
    }
}

/// Format a human-readable Terraform-style diff summary of [`SpecChange`] entries.
pub fn render_diff(changes: &[SpecChange]) -> String {
    if changes.is_empty() {
        return "No configuration changes.".into();
    }
    let mut lines = Vec::new();
    let mut adds = 0usize;
    let mut mods = 0usize;
    let mut dels = 0usize;

    for ch in changes {
        let sym = match ch.op.as_str() {
            "add" => {
                adds += 1;
                "+"
            }
            "remove" => {
                dels += 1;
                "-"
            }
            _ => {
                mods += 1;
                "~"
            }
        };
        let detail = match (ch.old.as_ref(), ch.new.as_ref()) {
            (None, Some(new)) => format_field_val(&ch.path, new),
            (Some(old), None) => format_field_val(&ch.path, old),
            (Some(old), Some(new)) => format!(
                "{} → {}",
                format_field_val(&ch.path, old),
                format_field_val(&ch.path, new)
            ),
            (None, None) => String::new(),
        };
        lines.push(format!("  {sym} {:<32} {detail}", ch.path));
    }
    lines.push(format!(
        "\n  Plan: {adds} to add, {mods} to change, {dels} to remove."
    ));
    lines.join("\n")
}

/// Render a human-friendly value string for a given canonical path (e.g. bytes → `"512M"`).
pub fn format_field_val(path: &str, v: &Value) -> String {
    if (path.ends_with(".memory.max")
        || path.ends_with(".memory.high")
        || path.ends_with(".shm_size"))
        && let Some(bytes) = v.as_u64()
    {
        return format_bytes(bytes);
    }
    if (path.ends_with(".sleep_after")
        || path.ends_with(".ttl")
        || path.ends_with(".grace")
        || path.ends_with(".stop_timeout"))
        && let Some(secs) = v.as_u64()
    {
        return format_duration(secs);
    }
    match v {
        Value::String(s) => s.clone(),
        Value::Array(arr) => {
            let items: Vec<String> = arr
                .iter()
                .map(|x| {
                    x.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| x.to_string())
                })
                .collect();
            format!("[{}]", items.join(", "))
        }
        other => other.to_string(),
    }
}

/// Build a concise one-line revision summary string from changes (e.g. `"web.memory.max 512M→768M"`).
pub fn summarize_changes(changes: &[SpecChange]) -> String {
    if changes.is_empty() {
        return "no changes".into();
    }
    let parts: Vec<String> = changes
        .iter()
        .take(3)
        .map(|ch| {
            let short_path = ch.path.strip_prefix("services.").unwrap_or(&ch.path);
            match (ch.old.as_ref(), ch.new.as_ref()) {
                (Some(o), Some(n)) => format!(
                    "{short_path} {}→{}",
                    format_field_val(&ch.path, o),
                    format_field_val(&ch.path, n)
                ),
                (None, Some(n)) => format!("+{short_path} {}", format_field_val(&ch.path, n)),
                (Some(_), None) => format!("-{short_path}"),
                (None, None) => short_path.to_string(),
            }
        })
        .collect();
    if changes.len() > 3 {
        format!("{}, +{} more", parts.join(", "), changes.len() - 3)
    } else {
        parts.join(", ")
    }
}
