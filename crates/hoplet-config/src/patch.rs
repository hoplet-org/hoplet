//! Comment- and format-preserving `hoplet.toml` patching powered by `toml_edit`.
//!
//! Guarantees:
//! - `patch_toml(src, &[], None) == src` byte-for-byte.
//! - Only touched values are rewritten; untouched lines, comments, whitespace, and CRLF stay intact.
//! - Semantic equality before writing (`"512M"` vs `536870912` counts as equal → no rewrite).
//! - Preserves the user's unit suffix style and inline-table vs sub-table style.
//! - Respects `[sync] annotate = false`.

use anyhow::{Result, anyhow};
use hoplet_api::SpecChange;
use serde_json::Value;
use toml_edit::{Array, DocumentMut, Formatted, InlineTable, Item, Table, Value as TomlValue};

use crate::units::{
    format_bytes, format_bytes_matching_style, format_duration, parse_bytes, parse_duration,
};

/// Patch `source` TOML text with `changes`, preserving comments, whitespace, and style.
///
/// When `changes` is empty, returns `source` byte-for-byte unchanged.
pub fn patch_toml(
    source: &str,
    changes: &[SpecChange],
    annotate_origin: Option<&str>,
) -> Result<String> {
    if changes.is_empty() {
        return Ok(source.to_string());
    }

    let crlf = source.contains("\r\n");
    let normalized_src = if crlf {
        source.replace("\r\n", "\n")
    } else {
        source.to_string()
    };

    let mut doc: DocumentMut = normalized_src
        .parse()
        .map_err(|e| anyhow!("invalid hoplet.toml syntax: {e}"))?;

    let annotate_enabled = doc
        .get("sync")
        .and_then(|s| s.as_table_like())
        .and_then(|t| t.get("annotate"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let annotation = if annotate_enabled {
        annotate_origin
    } else {
        None
    };

    let mut touched_tables: Vec<Vec<String>> = Vec::new();
    for ch in changes {
        apply_change_to_doc(&mut doc, ch, annotation, &mut touched_tables)?;
    }
    prune_empty_tables(&mut doc, &touched_tables);

    let out = doc.to_string();
    if crlf {
        Ok(out.replace('\n', "\r\n"))
    } else {
        Ok(out)
    }
}

fn apply_change_to_doc(
    doc: &mut DocumentMut,
    ch: &SpecChange,
    annotation: Option<&str>,
    touched_tables: &mut Vec<Vec<String>>,
) -> Result<()> {
    let parts: Vec<&str> = ch.path.split('.').collect();
    if parts.is_empty() {
        return Ok(());
    }

    // Special-case `services.<name>.source` which can be `image = "..."`, `git = {...}`, or `source = "..."`.
    if parts.len() == 3 && parts[0] == "services" && parts[2] == "source" {
        let svc_name = parts[1];
        match ch.new.as_ref() {
            None | Some(Value::Null) => {
                if let Some(tbl) = get_service_table_mut(doc, svc_name, false, annotation) {
                    remove_key_preserving_section_comments(tbl, "source");
                    remove_key_preserving_section_comments(tbl, "image");
                    remove_key_preserving_section_comments(tbl, "git");
                }
                touched_tables.push(vec!["services".into(), svc_name.into()]);
            }
            Some(val) => {
                if let Some(tbl) = get_service_table_mut(doc, svc_name, true, annotation) {
                    if let Some(kind) = val.get("kind").and_then(|v| v.as_str()) {
                        match kind {
                            "local" => {
                                if let Some(p) = val.get("path").and_then(|v| v.as_str()) {
                                    set_value_preserving_decor(tbl, "source", TomlValue::from(p));
                                    tbl.remove("image");
                                    tbl.remove("git");
                                }
                            }
                            "image" => {
                                if let Some(img) = val.get("image").and_then(|v| v.as_str()) {
                                    set_value_preserving_decor(tbl, "image", TomlValue::from(img));
                                    tbl.remove("source");
                                    tbl.remove("git");
                                }
                            }
                            "git" => {
                                let mut inline = InlineTable::new();
                                if let Some(u) = val.get("url").and_then(|v| v.as_str()) {
                                    inline.insert("url", TomlValue::from(u));
                                }
                                if let Some(b) = val.get("branch").and_then(|v| v.as_str()) {
                                    inline.insert("branch", TomlValue::from(b));
                                }
                                set_value_preserving_decor(
                                    tbl,
                                    "git",
                                    TomlValue::InlineTable(inline),
                                );
                                tbl.remove("source");
                                tbl.remove("image");
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        return Ok(());
    }

    // Handle removing an entire service or database if all its fields are removed.
    if parts.len() == 2 && (parts[0] == "services" || parts[0] == "databases") && ch.new.is_none() {
        if let Some(parent) = doc.get_mut(parts[0]).and_then(|i| i.as_table_mut()) {
            remove_key_preserving_section_comments(parent, parts[1]);
        }
        return Ok(());
    }

    // Navigate to the target table & leaf key.
    let (table_parts, leaf) = parts.split_at(parts.len() - 1);
    let leaf_key = leaf[0];

    // Special-case inline tables like `memory = { high = "384M", max = "512M" }` or `health = { path = "/", grace = "30s" }`
    // or `static = { output = "dist", spa = true }` or `backups = { schedule = "daily", keep = 7 }`.
    if table_parts.len() >= 2
        && matches!(
            *table_parts.last().unwrap(),
            "memory" | "health" | "static" | "backups" | "placement"
        )
        // `services.placement.<field>` is a service that happens to be named "placement".
        && !(table_parts.len() == 2 && table_parts[1] == "placement")
    {
        let parent_parts = &table_parts[..table_parts.len() - 1];
        let sub_key = *table_parts.last().unwrap();
        let create = ch.new.is_some();
        if let Some(parent_tbl) = navigate_table_mut(doc, parent_parts, create, annotation) {
            patch_subtable_or_inline(parent_tbl, sub_key, leaf_key, &ch.path, ch.new.as_ref())?;
        }
        if ch.new.is_none() || matches!(ch.new, Some(Value::Null)) {
            touched_tables.push(parent_parts.iter().map(|s| (*s).to_string()).collect());
        }
        return Ok(());
    }

    let create = ch.new.is_some();
    let Some(target_tbl) = navigate_table_mut(doc, table_parts, create, annotation) else {
        return Ok(());
    };

    match ch.new.as_ref() {
        None | Some(Value::Null) => {
            remove_key_preserving_section_comments(target_tbl, leaf_key);
            touched_tables.push(table_parts.iter().map(|s| (*s).to_string()).collect());
        }
        Some(new_val) => {
            if is_semantically_equal(target_tbl.get(leaf_key), &ch.path, new_val) {
                return Ok(());
            }
            let existing_str = target_tbl.get(leaf_key).and_then(|i| i.as_str());
            let tv = json_to_toml_value(&ch.path, new_val, existing_str);
            set_value_preserving_decor(target_tbl, leaf_key, tv);
        }
    }

    Ok(())
}

fn patch_subtable_or_inline(
    parent: &mut Table,
    sub_key: &str,
    leaf_key: &str,
    full_path: &str,
    new_val: Option<&Value>,
) -> Result<()> {
    // Check if the user already has a standard subtable `[services.web.memory]` or an inline table `memory = { ... }`.
    if let Some(existing_item) = parent.get_mut(sub_key) {
        if let Some(inline) = existing_item.as_inline_table_mut() {
            match new_val {
                None | Some(Value::Null) => {
                    inline.remove(leaf_key);
                    if inline.is_empty() {
                        remove_key_preserving_section_comments(parent, sub_key);
                    }
                }
                Some(nv) => {
                    let existing_str = inline.get(leaf_key).and_then(|v| v.as_str());
                    if is_semantically_equal_val(inline.get(leaf_key), full_path, nv) {
                        return Ok(());
                    }
                    let tv = json_to_toml_value(full_path, nv, existing_str);
                    if let Some(slot) = inline.get_mut(leaf_key) {
                        let decor = slot.decor().clone();
                        *slot = tv;
                        *slot.decor_mut() = decor;
                    } else {
                        inline.insert(leaf_key, tv);
                    }
                }
            }
            return Ok(());
        }
        if let Some(sub_tbl) = existing_item.as_table_mut() {
            match new_val {
                None | Some(Value::Null) => {
                    remove_key_preserving_section_comments(sub_tbl, leaf_key);
                    if sub_tbl.is_empty() {
                        remove_key_preserving_section_comments(parent, sub_key);
                    }
                }
                Some(nv) => {
                    if is_semantically_equal(sub_tbl.get(leaf_key), full_path, nv) {
                        return Ok(());
                    }
                    let existing_str = sub_tbl.get(leaf_key).and_then(|i| i.as_str());
                    let tv = json_to_toml_value(full_path, nv, existing_str);
                    set_value_preserving_decor(sub_tbl, leaf_key, tv);
                }
            }
            return Ok(());
        }
        // Scalar shorthand (e.g. `memory = "512M"` or `health = "/health"`).
        if sub_key == "memory"
            && leaf_key == "max"
            && let Some(nv) = new_val
        {
            if is_semantically_equal(Some(existing_item), full_path, nv) {
                return Ok(());
            }
            let existing_str = existing_item.as_str();
            let tv = json_to_toml_value(full_path, nv, existing_str);
            set_value_preserving_decor(parent, sub_key, tv);
            return Ok(());
        }
    }

    // Create a fresh inline table when adding a new field like `memory = { max = "512M" }`.
    if let Some(nv) = new_val {
        let mut inline = InlineTable::new();
        inline.insert(leaf_key, json_to_toml_value(full_path, nv, None));
        parent.insert(sub_key, Item::Value(TomlValue::InlineTable(inline)));
    }
    Ok(())
}

fn prune_empty_tables(doc: &mut DocumentMut, touched_tables: &[Vec<String>]) {
    // Walk deepest paths first so empty child tables (e.g. `[services.web.env]`) get removed
    // before checking whether `[services.web]` or `[services]` became empty.
    let mut paths: Vec<Vec<String>> = touched_tables.to_vec();
    paths.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    paths.dedup();

    for path in paths {
        for depth in (1..=path.len()).rev() {
            let sub = &path[..depth];
            let (parent_parts, leaf) = sub.split_at(sub.len() - 1);
            let leaf_key = &leaf[0];
            let parent_refs: Vec<&str> = parent_parts.iter().map(String::as_str).collect();
            let Some(cur) = navigate_table_mut(doc, &parent_refs, false, None) else {
                continue;
            };
            let is_empty_tbl = cur
                .get(leaf_key)
                .and_then(|i| i.as_table())
                .is_some_and(|t| t.is_empty());
            if is_empty_tbl {
                remove_key_preserving_section_comments(cur, leaf_key);
            }
        }
    }
}

fn get_service_table_mut<'a>(
    doc: &'a mut DocumentMut,
    name: &str,
    create: bool,
    annotation: Option<&str>,
) -> Option<&'a mut Table> {
    navigate_table_mut(doc, &["services", name], create, annotation)
}

fn navigate_table_mut<'a>(
    doc: &'a mut DocumentMut,
    parts: &[&str],
    create: bool,
    annotation: Option<&str>,
) -> Option<&'a mut Table> {
    let mut cur = doc.as_table_mut();
    for (idx, part) in parts.iter().enumerate() {
        let exists = cur.contains_key(part);
        if !exists {
            if !create {
                return None;
            }
            let mut tbl = Table::new();
            // Intermediate container tables like `[services]` or `[databases]` stay implicit so
            // `toml_edit` writes `[services.web]` cleanly instead of an empty `[services]` header.
            if idx == 0 && matches!(*part, "services" | "databases") && parts.len() > 1 {
                tbl.set_implicit(true);
            } else if idx == 1
                && matches!(parts[0], "services" | "databases")
                && let Some(origin) = annotation
            {
                tbl.decor_mut()
                    .set_prefix(format!("\n# added by hoplet ({origin})\n"));
            }
            cur.insert(part, Item::Table(tbl));
        }
        cur = cur.get_mut(part)?.as_table_mut()?;
    }
    Some(cur)
}

fn set_value_preserving_decor(tbl: &mut Table, key: &str, new_val: TomlValue) {
    if let Some(existing) = tbl.get_mut(key).and_then(|i| i.as_value_mut()) {
        let decor = existing.decor().clone();
        *existing = new_val;
        *existing.decor_mut() = decor;
    } else {
        tbl.insert(key, Item::Value(new_val));
    }
}

/// Remove `key` from `tbl`, dropping comment lines directly attached to the key while preserving
/// section comments separated by a blank line.
fn remove_key_preserving_section_comments(tbl: &mut Table, key: &str) {
    let section_prefix = tbl
        .key(key)
        .and_then(|k| k.leaf_decor().prefix())
        .and_then(|p| p.as_str())
        .and_then(|prefix| {
            // If there is a blank line (`\n\n`) inside the prefix, everything up to and including
            // the blank line is a section comment; keep it!
            prefix
                .rfind("\n\n")
                .map(|idx| prefix[..idx + 2].to_string())
        });

    let keys: Vec<String> = tbl.iter().map(|(k, _)| k.to_string()).collect();
    let pos = keys.iter().position(|k| k == key);
    let next_key = pos.and_then(|i| keys.get(i + 1).cloned());

    tbl.remove(key);

    if let (Some(sec), Some(nk)) = (section_prefix, next_key)
        && let Some(mut next_km) = tbl.key_mut(&nk)
    {
        let existing = next_km
            .leaf_decor()
            .prefix()
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_string();
        next_km
            .leaf_decor_mut()
            .set_prefix(format!("{sec}{existing}"));
    }
}

fn is_semantically_equal(existing: Option<&Item>, path: &str, new_val: &Value) -> bool {
    let Some(item) = existing else {
        return false;
    };
    is_semantically_equal_val(item.as_value(), path, new_val)
}

fn is_semantically_equal_val(existing: Option<&TomlValue>, path: &str, new_val: &Value) -> bool {
    let Some(ev) = existing else {
        return false;
    };
    if is_byte_path(path) {
        let old_bytes = match ev {
            TomlValue::String(s) => parse_bytes(s.value()).ok(),
            TomlValue::Integer(n) => u64::try_from(*n.value()).ok(),
            _ => None,
        };
        let new_bytes = match new_val {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => parse_bytes(s).ok(),
            _ => None,
        };
        if let (Some(a), Some(b)) = (old_bytes, new_bytes) {
            return a == b;
        }
    }
    if is_duration_path(path) {
        let old_secs = match ev {
            TomlValue::String(s) => parse_duration(s.value()).ok(),
            TomlValue::Integer(n) => u64::try_from(*n.value()).ok(),
            TomlValue::Boolean(b) if !b.value() => Some(0),
            _ => None,
        };
        let new_secs = match new_val {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => parse_duration(s).ok(),
            Value::Bool(false) => Some(0),
            _ => None,
        };
        if let (Some(a), Some(b)) = (old_secs, new_secs) {
            return a == b;
        }
    }
    match (ev, new_val) {
        (TomlValue::String(s), Value::String(ns)) => s.value() == ns,
        (TomlValue::Integer(i), Value::Number(n)) => n.as_i64() == Some(*i.value()),
        (TomlValue::Float(f), Value::Number(n)) => n.as_f64() == Some(*f.value()),
        (TomlValue::Boolean(b), Value::Bool(nb)) => b.value() == nb,
        (TomlValue::Array(arr), Value::Array(narr)) => {
            let a: Vec<String> = arr
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
            let b: Vec<String> = narr
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
            a == b
        }
        _ => false,
    }
}

fn is_byte_path(path: &str) -> bool {
    path.ends_with(".memory.max") || path.ends_with(".memory.high") || path.ends_with(".shm_size")
}

fn is_duration_path(path: &str) -> bool {
    path.ends_with(".sleep_after")
        || path.ends_with(".ttl")
        || path.ends_with(".grace")
        || path.ends_with(".stop_timeout")
}

fn json_to_toml_value(path: &str, v: &Value, existing_style: Option<&str>) -> TomlValue {
    if is_byte_path(path)
        && let Some(bytes) = v.as_u64()
    {
        return TomlValue::String(Formatted::new(format_bytes_matching_style(
            bytes,
            existing_style,
        )));
    }
    if is_byte_path(path)
        && let Some(s) = v.as_str()
        && let Ok(bytes) = parse_bytes(s)
    {
        return TomlValue::String(Formatted::new(format_bytes_matching_style(
            bytes,
            existing_style,
        )));
    }
    if is_duration_path(path)
        && let Some(secs) = v.as_u64()
    {
        return TomlValue::String(Formatted::new(format_duration(secs)));
    }
    match v {
        Value::String(s) => TomlValue::from(s.as_str()),
        Value::Bool(b) => TomlValue::from(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                TomlValue::from(i)
            } else if let Some(f) = n.as_f64() {
                TomlValue::from(f)
            } else {
                TomlValue::from(n.to_string())
            }
        }
        Value::Array(arr) => {
            let mut ta = Array::new();
            for item in arr {
                ta.push(json_to_toml_value(path, item, None));
            }
            TomlValue::Array(ta)
        }
        Value::Object(map) => {
            let mut it = InlineTable::new();
            for (k, val) in map {
                it.insert(k, json_to_toml_value(path, val, None));
            }
            TomlValue::InlineTable(it)
        }
        Value::Null => TomlValue::from(""),
    }
}

/// Format bytes helper exposed for tests.
#[allow(dead_code)]
fn _keep_format_bytes(b: u64) -> String {
    format_bytes(b)
}
