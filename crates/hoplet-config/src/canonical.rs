//! Normalization, canonical JSON hashing, per-service hashes, and validation for [`ProjectSpec`].

use std::collections::{BTreeMap, BTreeSet};

use hoplet_api::{Access, MemorySpec, PlanValidationIssue, ProjectSpec, ServiceKind, ServiceSpec};
use sha2::{Digest, Sha256};

use crate::secrets::{classify_secret_env, is_public_build_env_key};

/// Safe allowlist of Linux capabilities permitted in `[services.*.runtime].cap_add`.
const ALLOWED_CAPS: &[&str] = &[
    "CHOWN",
    "DAC_OVERRIDE",
    "FOWNER",
    "FSETID",
    "KILL",
    "NET_BIND_SERVICE",
    "SETGID",
    "SETUID",
    "SETPCAP",
    "SYS_CHROOT",
    "AUDIT_WRITE",
];

/// Normalize `spec` into canonical form:
/// - applies `[defaults]` (memory, sleep_after, build_where) onto services that omit them
/// - infers `kind` from `static_site`
/// - lowercases and sorts domains, sorts volumes
/// - normalizes `version = 2`
pub fn normalize(spec: &ProjectSpec) -> ProjectSpec {
    let mut out = spec.clone();
    out.version = 2;
    out.project.name = out.project.name.trim().to_string();

    let def_mem = out.defaults.as_ref().and_then(|d| d.memory.clone());
    let def_sleep = out.defaults.as_ref().and_then(|d| d.sleep_after_secs);
    let def_build_where = out.defaults.as_ref().and_then(|d| d.build_where.clone());

    for svc in out.services.values_mut() {
        normalize_service(svc, def_mem.as_ref(), def_sleep, def_build_where.as_deref());
    }

    if let Some(prev) = out.previews.as_mut() {
        prev.domain = prev.domain.trim().to_ascii_lowercase();
        prev.services.sort();
        prev.services.dedup();
    }

    out
}

fn normalize_service(
    svc: &mut ServiceSpec,
    def_mem: Option<&MemorySpec>,
    def_sleep: Option<u64>,
    def_build_where: Option<&str>,
) {
    if svc.build_type == Some(hoplet_api::BuildType::Spa) || svc.static_site.is_some() {
        svc.kind = Some(ServiceKind::Static);
        if svc.build_type.is_none() {
            svc.build_type = Some(hoplet_api::BuildType::Spa);
        }
    } else if svc.kind.is_none() {
        svc.kind = Some(ServiceKind::Server);
    }

    // Apply default memory to non-static services when not set on the service.
    if svc.kind != Some(ServiceKind::Static)
        && let Some(dm) = def_mem
    {
        match svc.memory.as_mut() {
            Some(m) => {
                if m.max_bytes.is_none() {
                    m.max_bytes = dm.max_bytes;
                }
                if m.high_bytes.is_none() && dm.high_bytes.is_some() {
                    // Only inherit default high if it doesn't exceed this service's max.
                    if let (Some(dh), Some(sm)) = (dm.high_bytes, m.max_bytes) {
                        if dh <= sm {
                            m.high_bytes = Some(dh);
                        }
                    } else {
                        m.high_bytes = dm.high_bytes;
                    }
                }
            }
            None => svc.memory = Some(dm.clone()),
        }
    }

    if svc.sleep_after_secs.is_none() && svc.kind != Some(ServiceKind::Static) {
        svc.sleep_after_secs = def_sleep;
    }

    if svc.build_where.is_none()
        && let Some(bw) = def_build_where
    {
        svc.build_where = Some(bw.to_string());
    }

    // Lowercase & deduplicate domains in sorted order.
    let mut doms: Vec<String> = svc
        .domains
        .iter()
        .map(|d| d.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    doms.sort();
    doms.dedup();
    svc.domains = doms;

    // Sort & deduplicate volumes.
    let mut vols: Vec<String> = svc
        .volumes
        .iter()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect();
    vols.sort();
    vols.dedup();
    svc.volumes = vols;

    if svc.placement.as_ref().is_some_and(|p| p.is_empty()) {
        svc.placement = None;
    }

    if let Some(rt) = svc.runtime.as_mut() {
        rt.cap_add.sort();
        rt.cap_add.dedup();
        rt.tmpfs.sort();
        rt.tmpfs.dedup();
        if rt.is_empty() {
            svc.runtime = None;
        }
    }
}

/// Deterministic canonical JSON representation of a normalized [`ProjectSpec`].
pub fn canonical_json(spec: &ProjectSpec) -> String {
    let norm = normalize(spec);
    serde_json::to_string(&norm).expect("ProjectSpec always serializes to JSON")
}

/// `"sha256:<hex>"` hash of the canonical JSON of `spec`.
pub fn spec_hash(spec: &ProjectSpec) -> String {
    let json = canonical_json(spec);
    format!("sha256:{}", hex::encode(Sha256::digest(json.as_bytes())))
}

/// Per-service `"sha256:<hex>"` hashes so plans know which services changed.
pub fn service_hashes(spec: &ProjectSpec) -> BTreeMap<String, String> {
    let norm = normalize(spec);
    norm.services
        .iter()
        .map(|(name, svc)| {
            let json = serde_json::to_string(svc).expect("ServiceSpec always serializes");
            (
                name.clone(),
                format!("sha256:{}", hex::encode(Sha256::digest(json.as_bytes()))),
            )
        })
        .collect()
}

/// Validate a [`ProjectSpec`], returning errors and warnings with actionable fix hints.
pub fn validate(spec: &ProjectSpec) -> Vec<PlanValidationIssue> {
    let mut issues = Vec::new();
    let norm = normalize(spec);

    if norm.version != 2 {
        issues.push(PlanValidationIssue {
            severity: "error".into(),
            path: "version".into(),
            message: format!("unsupported version {} (expected 2)", norm.version),
            fix_hint: Some("set `version = 2`".into()),
        });
    }

    if norm.project.name.trim().is_empty() {
        issues.push(PlanValidationIssue {
            severity: "error".into(),
            path: "project.name".into(),
            message: "project.name is required".into(),
            fix_hint: Some("add `[project]\\nname = \"my-project\"`".into()),
        });
    }

    for (name, db) in &norm.databases {
        let Some(backups) = &db.backups else { continue };
        if let Err(e) = crate::units::parse_backup_schedule(&backups.schedule) {
            issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: format!("databases.{name}.backups.schedule"),
                message: e.to_string(),
                fix_hint: Some("set `schedule = \"daily\"`".into()),
            });
        }
        if backups.keep == 0 {
            issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: format!("databases.{name}.backups.keep"),
                message: "keep must be at least 1".into(),
                fix_hint: Some("set `keep = 7`, or remove `backups` to turn it off".into()),
            });
        }
    }

    // Track duplicate domains across services.
    let mut seen_domains: BTreeMap<String, String> = BTreeMap::new();

    for (name, svc) in &norm.services {
        // Check `from` target exists and has no cycles.
        if let Some(target) = &svc.from {
            if target == name {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: format!("services.{name}.from"),
                    message: format!("service `{name}` cannot reference itself in `from`"),
                    fix_hint: None,
                });
            } else if !norm.services.contains_key(target) {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: format!("services.{name}.from"),
                    message: format!("`from = \"{target}\"` references unknown service `{target}`"),
                    fix_hint: None,
                });
            } else {
                // Detect cycles in `from` chain.
                let mut visited = BTreeSet::new();
                let mut cur = Some(name.as_str());
                while let Some(c) = cur {
                    if !visited.insert(c) {
                        issues.push(PlanValidationIssue {
                            severity: "error".into(),
                            path: format!("services.{name}.from"),
                            message: format!("circular `from` dependency involving `{name}`"),
                            fix_hint: None,
                        });
                        break;
                    }
                    cur = norm.services.get(c).and_then(|s| s.from.as_deref());
                }
            }
        }

        // Check memory.high <= memory.max.
        if let Some(mem) = &svc.memory
            && let (Some(high), Some(max)) = (mem.high_bytes, mem.max_bytes)
            && high > max
        {
            issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: format!("services.{name}.memory"),
                message: format!("memory.high ({high} B) cannot exceed memory.max ({max} B)"),
                fix_hint: Some("lower `memory.high` or increase `memory.max`".into()),
            });
        }

        // Duplicate domains check.
        for dom in &svc.domains {
            if let Some(other) = seen_domains.insert(dom.clone(), name.clone()) {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: format!("services.{name}.domains"),
                    message: format!("domain `{dom}` is claimed by both `{other}` and `{name}`"),
                    fix_hint: None,
                });
            }
        }

        // Validate env vars: interpolation targets + plaintext secret guard.
        for (k, v) in &svc.env {
            check_interpolations(&norm, &format!("services.{name}.env.{k}"), v, &mut issues);
            if let Some(reason) = classify_secret_env(k, v) {
                let scope = norm
                    .project
                    .server
                    .as_deref()
                    .filter(|s| !s.contains("://") && !s.contains('/'))
                    .unwrap_or("prod");
                let slug_key = k.to_ascii_lowercase();
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: format!("services.{name}.env.{k}"),
                    message: format!(
                        "plaintext secret detected ({reason}); store it in the vault instead of hoplet.toml"
                    ),
                    fix_hint: Some(format!(
                        "run `hoplet plan --fix` or `hoplet secrets set {scope}/{slug_key}` and use `\"vault:{scope}/{slug_key}\"`"
                    )),
                });
            }
        }

        // Validate build_env: reject vault: secrets under public prefixes, and plaintext secrets.
        for (k, v) in &svc.build_env {
            check_interpolations(
                &norm,
                &format!("services.{name}.build_env.{k}"),
                v,
                &mut issues,
            );
            if v.trim().starts_with("vault:") && is_public_build_env_key(k) {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: format!("services.{name}.build_env.{k}"),
                    message: format!(
                        "vault secret `{v}` cannot be placed in `{k}` because public build_env values are embedded into client bundles"
                    ),
                    fix_hint: Some(
                        "use a non-secret public value in `build_env`, or move the secret to runtime `env`".into(),
                    ),
                });
            } else if !is_public_build_env_key(k)
                && let Some(reason) = classify_secret_env(k, v)
            {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: format!("services.{name}.build_env.{k}"),
                    message: format!("plaintext secret in build_env ({reason})"),
                    fix_hint: Some("use a `vault:` reference instead".into()),
                });
            }
        }

        // Validate volumes (refuse root bind mount `/`).
        for vol in &svc.volumes {
            let src = vol.split(':').next().unwrap_or(vol).trim();
            if src == "/" {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: format!("services.{name}.volumes"),
                    message: "host root bind mount `/` is not permitted".into(),
                    fix_hint: None,
                });
            }
        }

        if let Some(pl) = &svc.placement {
            for (field, handle) in [("build", &pl.build), ("run", &pl.run)] {
                if handle.as_ref().is_some_and(|h| h.trim().is_empty()) {
                    issues.push(PlanValidationIssue {
                        severity: "error".into(),
                        path: format!("services.{name}.placement.{field}"),
                        message: "machine name cannot be empty".into(),
                        fix_hint: Some(format!("name a machine, or remove `placement.{field}`")),
                    });
                }
            }
        }

        // Validate runtime options allowlist.
        if let Some(rt) = &svc.runtime {
            for cap in &rt.cap_add {
                let norm_cap = cap.trim().trim_start_matches("CAP_").to_ascii_uppercase();
                if !ALLOWED_CAPS.contains(&norm_cap.as_str()) {
                    issues.push(PlanValidationIssue {
                        severity: "error".into(),
                        path: format!("services.{name}.runtime.cap_add"),
                        message: format!(
                            "capability `{cap}` is not in the safe allowlist ({})",
                            ALLOWED_CAPS.join(", ")
                        ),
                        fix_hint: None,
                    });
                }
            }
            if let Some(sig) = &rt.stop_signal {
                let ok = matches!(
                    sig.to_ascii_uppercase().as_str(),
                    "SIGTERM" | "SIGINT" | "SIGQUIT" | "SIGUSR1" | "SIGUSR2" | "SIGHUP" | "SIGKILL"
                );
                if !ok {
                    issues.push(PlanValidationIssue {
                        severity: "error".into(),
                        path: format!("services.{name}.runtime.stop_signal"),
                        message: format!("unsupported stop_signal `{sig}`"),
                        fix_hint: None,
                    });
                }
            }
        }
    }

    // Validate previews section.
    if let Some(prev) = &norm.previews {
        if prev.access == Some(Access::Local) {
            issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: "previews.access".into(),
                message: "previews.access must be public, lan, or tailscale".into(),
                fix_hint: None,
            });
        }
        if prev.domain.trim().is_empty() {
            issues.push(PlanValidationIssue {
                severity: "error".into(),
                path: "previews.domain".into(),
                message: "previews.domain is required when [previews] is configured".into(),
                fix_hint: None,
            });
        }
        for svc_name in &prev.services {
            if !norm.services.contains_key(svc_name) {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: "previews.services".into(),
                    message: format!("preview service `{svc_name}` does not exist in [services]"),
                    fix_hint: None,
                });
            }
        }
        // Warn when previews share production DATABASE_URL without an override.
        let targets: Vec<&String> = if prev.services.is_empty() {
            norm.services.keys().collect()
        } else {
            prev.services.iter().collect()
        };
        let parent_uses_db = targets.iter().any(|s| {
            norm.services
                .get(*s)
                .is_some_and(|svc| svc.env.contains_key("DATABASE_URL"))
        });
        if parent_uses_db && !prev.env.contains_key("DATABASE_URL") {
            issues.push(PlanValidationIssue {
                severity: "warning".into(),
                path: "previews.env.DATABASE_URL".into(),
                message: "previews inherit production DATABASE_URL; set `[previews.env] DATABASE_URL` to isolate preview data".into(),
                fix_hint: Some("add `DATABASE_URL = \"vault:preview/database_url\"` under `[previews.env]`".into()),
            });
        }
    }

    issues
}

fn check_interpolations(
    spec: &ProjectSpec,
    path: &str,
    value: &str,
    issues: &mut Vec<PlanValidationIssue>,
) {
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            break;
        };
        let expr = after[..end].trim();
        if let Some(svc_part) = expr.strip_prefix("services.") {
            let svc_name = svc_part.split('.').next().unwrap_or("");
            if !spec.services.contains_key(svc_name) {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: path.to_string(),
                    message: format!(
                        "interpolation `${{{expr}}}` references unknown service `{svc_name}`"
                    ),
                    fix_hint: None,
                });
            }
        } else if let Some(db_part) = expr.strip_prefix("databases.") {
            let db_name = db_part.split('.').next().unwrap_or("");
            if !spec.databases.contains_key(db_name) {
                issues.push(PlanValidationIssue {
                    severity: "error".into(),
                    path: path.to_string(),
                    message: format!(
                        "interpolation `${{{expr}}}` references unknown database `{db_name}`"
                    ),
                    fix_hint: None,
                });
            }
        }
        rest = &after[end + 1..];
    }
}

/// Extract all `vault:<path>` references across services & previews, mapped to referencing service names.
pub fn extract_vault_refs(spec: &ProjectSpec) -> BTreeMap<String, Vec<String>> {
    let mut refs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (svc_name, svc) in &spec.services {
        for v in svc.env.values().chain(svc.build_env.values()) {
            if let Some(path) = v.trim().strip_prefix("vault:") {
                let entry = refs.entry(path.trim().to_string()).or_default();
                if !entry.contains(svc_name) {
                    entry.push(svc_name.clone());
                }
            }
        }
    }
    if let Some(prev) = &spec.previews {
        for v in prev.env.values() {
            if let Some(path) = v.trim().strip_prefix("vault:") {
                let entry = refs.entry(path.trim().to_string()).or_default();
                let label = "previews".to_string();
                if !entry.contains(&label) {
                    entry.push(label);
                }
            }
        }
    }
    refs
}
