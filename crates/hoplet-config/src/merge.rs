//! Three-way merge on canonical field paths with element-wise set merging for domains & volumes.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use hoplet_api::{AutoMergedField, ConflictOrigin, FieldConflict, ProjectSpec, SpecConflict};
use serde_json::{Value, json};

use crate::{
    canonical::{normalize, spec_hash},
    diff::{apply_single_patch, flatten_fields, format_field_val},
};

#[derive(Debug, Clone)]
pub enum Merge3Result {
    Merged {
        spec: ProjectSpec,
        auto_merged: Vec<AutoMergedField>,
    },
    Conflict {
        partial_spec: ProjectSpec,
        conflict: SpecConflict,
    },
}

fn is_set_field(path: &str) -> bool {
    path.ends_with(".domains")
        || path.ends_with(".volumes")
        || path == "previews.services"
        || path.ends_with(".runtime.cap_add")
        || path.ends_with(".runtime.tmpfs")
}

/// Three-way merge `base`, `local`, and `remote` on canonical field paths.
///
/// Laws guaranteed:
/// - `merge3(b, b, r) == Merged(r)`
/// - `merge3(b, l, b) == Merged(l)`
/// - `merge3(b, x, x) == Merged(x)`
/// - Element-wise set merge for `domains` / `volumes` (adding different items on both sides auto-merges).
pub fn merge3(
    base: &ProjectSpec,
    local: &ProjectSpec,
    remote: &ProjectSpec,
    base_revision: i64,
    head_revision: i64,
    remote_origin: Option<ConflictOrigin>,
) -> Merge3Result {
    let norm_base = normalize(base);
    let norm_local = normalize(local);
    let norm_remote = normalize(remote);

    let f_base = flatten_fields(&norm_base);
    let f_local = flatten_fields(&norm_local);
    let f_remote = flatten_fields(&norm_remote);

    let all_keys: BTreeSet<String> = f_base
        .keys()
        .chain(f_local.keys())
        .chain(f_remote.keys())
        .cloned()
        .collect();

    let mut merged = norm_base.clone();
    let mut auto_merged = Vec::new();
    let mut conflicts = Vec::new();
    let mut skip_prefixes: Vec<String> = Vec::new();

    // Detect whole-service and whole-database delete-vs-modify conflicts before per-field
    // flattening so surviving sides keep all their unchanged fields intact.
    for (name, b_svc) in &norm_base.services {
        match (
            norm_local.services.get(name),
            norm_remote.services.get(name),
        ) {
            (None, Some(r_svc)) if r_svc != b_svc => {
                merged.services.insert(name.clone(), r_svc.clone());
                conflicts.push(FieldConflict {
                    path: format!("services.{name}"),
                    base: serde_json::to_value(b_svc).ok(),
                    local: None,
                    remote: serde_json::to_value(r_svc).ok(),
                    remote_origin: remote_origin.clone(),
                });
                skip_prefixes.push(format!("services.{name}."));
            }
            (Some(l_svc), None) if l_svc != b_svc => {
                merged.services.remove(name);
                conflicts.push(FieldConflict {
                    path: format!("services.{name}"),
                    base: serde_json::to_value(b_svc).ok(),
                    local: serde_json::to_value(l_svc).ok(),
                    remote: None,
                    remote_origin: remote_origin.clone(),
                });
                skip_prefixes.push(format!("services.{name}."));
            }
            _ => {}
        }
    }
    for (name, b_db) in &norm_base.databases {
        match (
            norm_local.databases.get(name),
            norm_remote.databases.get(name),
        ) {
            (None, Some(r_db)) if r_db != b_db => {
                merged.databases.insert(name.clone(), r_db.clone());
                conflicts.push(FieldConflict {
                    path: format!("databases.{name}"),
                    base: serde_json::to_value(b_db).ok(),
                    local: None,
                    remote: serde_json::to_value(r_db).ok(),
                    remote_origin: remote_origin.clone(),
                });
                skip_prefixes.push(format!("databases.{name}."));
            }
            (Some(l_db), None) if l_db != b_db => {
                merged.databases.remove(name);
                conflicts.push(FieldConflict {
                    path: format!("databases.{name}"),
                    base: serde_json::to_value(b_db).ok(),
                    local: serde_json::to_value(l_db).ok(),
                    remote: None,
                    remote_origin: remote_origin.clone(),
                });
                skip_prefixes.push(format!("databases.{name}."));
            }
            _ => {}
        }
    }

    for path in all_keys {
        if skip_prefixes.iter().any(|prefix| path.starts_with(prefix)) {
            continue;
        }
        let b = f_base.get(&path);
        let l = f_local.get(&path);
        let r = f_remote.get(&path);

        if l == r {
            // Both identical (either unchanged or both made the exact same edit).
            let _ = apply_single_patch(&mut merged, &path, l);
            continue;
        }
        if l == b {
            // Only remote changed -> take remote.
            let _ = apply_single_patch(&mut merged, &path, r);
            auto_merged.push(AutoMergedField {
                path: path.clone(),
                from: "remote".into(),
                change: describe_change(&path, b, r),
            });
            continue;
        }
        if r == b {
            // Only local changed -> take local.
            let _ = apply_single_patch(&mut merged, &path, l);
            auto_merged.push(AutoMergedField {
                path: path.clone(),
                from: "local".into(),
                change: describe_change(&path, b, l),
            });
            continue;
        }

        // Both sides changed differently. If this is a set field, try element-wise merge!
        if is_set_field(&path) {
            let b_set = to_str_set(b);
            let l_set = to_str_set(l);
            let r_set = to_str_set(r);

            let l_add: BTreeSet<_> = l_set.difference(&b_set).cloned().collect();
            let l_rem: BTreeSet<_> = b_set.difference(&l_set).cloned().collect();
            let r_add: BTreeSet<_> = r_set.difference(&b_set).cloned().collect();
            let r_rem: BTreeSet<_> = b_set.difference(&r_set).cloned().collect();

            // Element-wise union of additions minus union of removals.
            // (Disjoint edits like adding different domains never conflict.)
            let mut result_set = b_set.clone();
            for item in &l_rem {
                result_set.remove(item);
            }
            for item in &r_rem {
                result_set.remove(item);
            }
            for item in &l_add {
                result_set.insert(item.clone());
            }
            for item in &r_add {
                result_set.insert(item.clone());
            }

            let merged_vec: Vec<String> = result_set.into_iter().collect();
            let merged_val = if merged_vec.is_empty() {
                None
            } else {
                Some(json!(merged_vec))
            };
            let _ = apply_single_patch(&mut merged, &path, merged_val.as_ref());

            let mut parts = Vec::new();
            for a in &r_add {
                parts.push(format!("+ {a}"));
            }
            for d in &r_rem {
                parts.push(format!("- {d}"));
            }
            for a in &l_add {
                if !r_add.contains(a) {
                    parts.push(format!("+ {a} (local)"));
                }
            }
            for d in &l_rem {
                if !r_rem.contains(d) {
                    parts.push(format!("- {d} (local)"));
                }
            }
            auto_merged.push(AutoMergedField {
                path: path.clone(),
                from: "both".into(),
                change: parts.join(", "),
            });
            continue;
        }

        // True conflict! Keep remote on the partial spec until resolved.
        let _ = apply_single_patch(&mut merged, &path, r);
        conflicts.push(FieldConflict {
            path,
            base: b.cloned(),
            local: l.cloned(),
            remote: r.cloned(),
            remote_origin: remote_origin.clone(),
        });
    }

    // Prune services/databases that were completely removed on both/one side cleanly.
    prune_removed_containers(&mut merged, base, local, remote, &conflicts);
    let merged = normalize(&merged);

    if conflicts.is_empty() {
        Merge3Result::Merged {
            spec: merged,
            auto_merged,
        }
    } else {
        let project = if !remote.project.name.is_empty() {
            remote.project.name.clone()
        } else {
            local.project.name.clone()
        };
        Merge3Result::Conflict {
            partial_spec: merged,
            conflict: SpecConflict {
                kind: "spec_conflict".into(),
                project,
                base_revision,
                head_revision,
                local_hash: spec_hash(local),
                auto_merged,
                conflicts,
                choices: vec![
                    "keep_local".into(),
                    "take_remote".into(),
                    "per_field".into(),
                ],
            },
        }
    }
}

fn prune_removed_containers(
    merged: &mut ProjectSpec,
    base: &ProjectSpec,
    local: &ProjectSpec,
    remote: &ProjectSpec,
    conflicts: &[FieldConflict],
) {
    let conflicted_services: BTreeSet<&str> = conflicts
        .iter()
        .filter_map(|c| c.path.strip_prefix("services.")?.split('.').next())
        .collect();
    let svc_names: Vec<String> = merged.services.keys().cloned().collect();
    for name in svc_names {
        if conflicted_services.contains(name.as_str()) {
            continue;
        }
        let in_b = base.services.contains_key(&name);
        let in_l = local.services.contains_key(&name);
        let in_r = remote.services.contains_key(&name);
        if (in_b && !in_l && in_r && base.services.get(&name) == remote.services.get(&name))
            || (in_b && !in_r && in_l && base.services.get(&name) == local.services.get(&name))
            || (!in_l && !in_r)
        {
            merged.services.remove(&name);
        }
    }

    let conflicted_databases: BTreeSet<&str> = conflicts
        .iter()
        .filter_map(|c| c.path.strip_prefix("databases.")?.split('.').next())
        .collect();
    let db_names: Vec<String> = merged.databases.keys().cloned().collect();
    for name in db_names {
        if conflicted_databases.contains(name.as_str()) {
            continue;
        }
        let in_b = base.databases.contains_key(&name);
        let in_l = local.databases.contains_key(&name);
        let in_r = remote.databases.contains_key(&name);
        if (in_b && !in_l && in_r && base.databases.get(&name) == remote.databases.get(&name))
            || (in_b && !in_r && in_l && base.databases.get(&name) == local.databases.get(&name))
            || (!in_l && !in_r)
        {
            merged.databases.remove(&name);
        }
    }
}

/// Apply conflict resolution choices (`keep_local`, `take_remote`, `per_field` + optional `overrides`)
/// on top of a [`merge3`] run to produce a clean merged [`ProjectSpec`].
pub fn resolve_conflicts(
    base: &ProjectSpec,
    local: &ProjectSpec,
    remote: &ProjectSpec,
    strategy: &str,
    fields: Option<&BTreeMap<String, String>>,
    overrides: Option<&BTreeMap<String, Value>>,
) -> Result<ProjectSpec> {
    match strategy {
        "keep_local" => return Ok(normalize(local)),
        "take_remote" => return Ok(normalize(remote)),
        _ => {}
    }

    let mut spec = match merge3(base, local, remote, 0, 0, None) {
        Merge3Result::Merged { spec, .. } => spec,
        Merge3Result::Conflict {
            mut partial_spec,
            conflict,
        } => {
            for c in &conflict.conflicts {
                if let Some(ov) = overrides.and_then(|m| m.get(&c.path)) {
                    apply_single_patch(&mut partial_spec, &c.path, Some(ov))?;
                    continue;
                }
                let pick = fields
                    .and_then(|m| m.get(&c.path))
                    .map(String::as_str)
                    .unwrap_or("remote");
                let val = match pick {
                    "local" => c.local.as_ref(),
                    "base" => c.base.as_ref(),
                    _ => c.remote.as_ref(),
                };
                apply_single_patch(&mut partial_spec, &c.path, val)?;
            }
            partial_spec
        }
    };

    if let Some(ovs) = overrides {
        for (path, val) in ovs {
            apply_single_patch(&mut spec, path, Some(val))?;
        }
    }

    Ok(normalize(&spec))
}

fn to_str_set(v: Option<&Value>) -> BTreeSet<String> {
    v.and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn describe_change(path: &str, old: Option<&Value>, new: Option<&Value>) -> String {
    match (old, new) {
        (None, Some(n)) => format!("+ {}", format_field_val(path, n)),
        (Some(o), None) => format!("- {}", format_field_val(path, o)),
        (Some(o), Some(n)) => format!(
            "{} → {}",
            format_field_val(path, o),
            format_field_val(path, n)
        ),
        (None, None) => String::new(),
    }
}
