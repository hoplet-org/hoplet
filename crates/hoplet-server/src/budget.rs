//! cgroup v2 `memory.high` support and server-wide RAM budget calculation.

use std::path::Path;

use anyhow::Result;
use hoplet_api::{BudgetItem, BudgetReport, BudgetSeverity, ProjectSpec, ServiceKind};
use hoplet_config::units::mb_to_bytes;
use sqlx::Row;

use crate::{
    databases::DEFAULT_DATABASE_MEMORY_MB, deploy::DEFAULT_APP_MEMORY_MB,
    metrics::cached_system_snapshot, state::AppState,
};

const MIB: u64 = 1024 * 1024;
const MIN_SYSTEM_RESERVE_BYTES: u64 = 512 * MIB;
const DEFAULT_HOPLET_OVERHEAD_BYTES: u64 = 64 * MIB;
const DEFAULT_DB_MEMORY_BYTES: u64 = DEFAULT_DATABASE_MEMORY_MB as u64 * MIB;
pub const DEFAULT_OVERCOMMIT_RATIO: f64 = 1.25;

/// True when the host exposes a writable cgroup v2 `memory` controller.
pub fn memory_high_supported() -> bool {
    let controllers = Path::new("/sys/fs/cgroup/cgroup.controllers");
    let Ok(text) = std::fs::read_to_string(controllers) else {
        return false;
    };
    text.split_whitespace().any(|c| c == "memory")
}

/// Best-effort cgroup v2 `memory.high` writer for a running container.
/// Searches standard Docker/Podman systemd & cgroupfs paths under `/sys/fs/cgroup`.
pub fn apply_cgroup_memory_high(container_id: &str, memory_high_bytes: u64) -> Result<bool> {
    if !memory_high_supported() || container_id.len() < 12 {
        return Ok(false);
    }
    let short = &container_id[..12];
    let root = Path::new("/sys/fs/cgroup");
    let Some(mem_high_file) = find_container_memory_high(root, container_id, short, 0) else {
        return Ok(false);
    };
    match std::fs::write(&mem_high_file, memory_high_bytes.to_string()) {
        Ok(()) => Ok(true),
        Err(e) => {
            tracing::debug!(
                path = %mem_high_file.display(),
                error = %e,
                "could not write cgroup v2 memory.high"
            );
            Ok(false)
        }
    }
}

fn find_container_memory_high(
    dir: &Path,
    full_id: &str,
    short_id: &str,
    depth: usize,
) -> Option<std::path::PathBuf> {
    if depth > 4 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let ft = entry.file_type().ok()?;
        if !ft.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if name.contains(full_id) || name.contains(short_id) {
            let candidate = path.join("memory.high");
            if candidate.exists() {
                return Some(candidate);
            }
        }
        if name.ends_with(".slice")
            || name == "docker"
            || name == "libpod_parent"
            || name == "user.slice"
            || name == "system.slice"
            || name.starts_with("user-")
        {
            if let Some(found) = find_container_memory_high(&path, full_id, short_id, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Whether `report` has room for `app_mb` more of service memory and a new
/// database of `db_mb`, judged by the same limits as the report itself.
pub fn check_headroom(report: &BudgetReport, app_mb: u32, db_mb: u32) -> Result<(), String> {
    let (app, db) = (mb_to_bytes(app_mb), mb_to_bytes(db_mb));
    let available = report.available_bytes.saturating_sub(db);
    let guaranteed = report.guaranteed_high_bytes.saturating_add(app / 4 * 3);
    let worst = report.worst_case_max_bytes.saturating_add(app);
    if db <= report.available_bytes
        && guaranteed <= available
        && worst as f64 <= available as f64 * report.max_overcommit_ratio
    {
        return Ok(());
    }
    Err(format!(
        "not enough server RAM: {} more is needed and {} is available to services",
        hoplet_config::format_bytes(app.saturating_add(db)),
        hoplet_config::format_bytes(report.available_bytes)
    ))
}

/// Compute the host RAM budget, optionally overlaying a proposed [`ProjectSpec`] for `proposed_project_id`.
pub async fn compute_budget(
    state: &AppState,
    org_id: &str,
    proposed_project_id: Option<&str>,
    proposed_spec: Option<&ProjectSpec>,
) -> Result<BudgetReport> {
    let snap = cached_system_snapshot(state).await.ok();
    let host_total_bytes = snap
        .as_ref()
        .map(|s| s.memory_total)
        .filter(|&t| t > 0)
        .unwrap_or(4 * 1024 * MIB);

    let system_reserve_bytes = MIN_SYSTEM_RESERVE_BYTES.max(host_total_bytes / 10);
    let server_overhead_bytes = DEFAULT_HOPLET_OVERHEAD_BYTES;

    let mut items = Vec::new();
    let mut databases_bytes: u64 = 0;

    // 1. Existing running/active managed databases in other projects (or all projects if no proposal).
    let db_rows = sqlx::query(
        "SELECT d.name, d.project_id, p.name AS project_name, d.memory_mb, d.preview_app_id
           FROM databases d JOIN projects p ON p.id = d.project_id
          WHERE d.org_id = ? AND d.status != 'stopped'",
    )
    .bind(org_id)
    .fetch_all(&state.db)
    .await?;

    for r in db_rows {
        let proj_id: String = r.get("project_id");
        // An apply replaces only declarative databases. Live sandboxes keep their reservation.
        if proposed_project_id == Some(proj_id.as_str())
            && proposed_spec.is_some()
            && r.get::<Option<String>, _>("preview_app_id").is_none()
        {
            continue;
        }
        let name: String = r.get("name");
        let project_name: String = r.get("project_name");
        let db_mem_bytes = r
            .try_get::<Option<i64>, _>("memory_mb")
            .ok()
            .flatten()
            .and_then(|v| u32::try_from(v).ok())
            .map(mb_to_bytes)
            .unwrap_or(DEFAULT_DB_MEMORY_BYTES);
        databases_bytes = databases_bytes.saturating_add(db_mem_bytes);
        items.push(BudgetItem {
            kind: "database".into(),
            name,
            project_name: Some(project_name),
            memory_high_bytes: db_mem_bytes,
            memory_max_bytes: db_mem_bytes,
            sleeping: false,
        });
    }

    // 2. Existing non-static apps in other projects (or all projects if no proposal).
    let app_rows = sqlx::query(
        "SELECT a.name, a.project_id, p.name AS project_name, a.service_kind,
                a.memory_mb, a.memory_high_mb, a.sleeping, a.status, a.parent_app_id
           FROM apps a JOIN projects p ON p.id = a.project_id
          WHERE a.org_id = ? AND a.status != 'stopped'",
    )
    .bind(org_id)
    .fetch_all(&state.db)
    .await?;

    let mut guaranteed_high_bytes: u64 = 0;
    let mut worst_case_max_bytes: u64 = 0;

    for r in app_rows {
        let proj_id: String = r.get("project_id");
        let is_preview = r.get::<Option<String>, _>("parent_app_id").is_some();
        if proposed_project_id == Some(proj_id.as_str()) && proposed_spec.is_some() && !is_preview {
            continue;
        }
        let kind: String = r.get("service_kind");
        if kind == "static" {
            continue;
        }
        let max_mb = r
            .get::<Option<i64>, _>("memory_mb")
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(DEFAULT_APP_MEMORY_MB);
        let max_b = mb_to_bytes(max_mb);
        let high_b = r
            .get::<Option<i64>, _>("memory_high_mb")
            .and_then(|v| u32::try_from(v).ok())
            .map(mb_to_bytes)
            .unwrap_or((max_b * 3) / 4);
        let sleeping = r.get::<i64, _>("sleeping") != 0;

        // Sleeping services count toward worst-case max (they can wake), but 0 toward active guaranteed high.
        if !sleeping {
            guaranteed_high_bytes = guaranteed_high_bytes.saturating_add(high_b);
        }
        worst_case_max_bytes = worst_case_max_bytes.saturating_add(max_b);
        items.push(BudgetItem {
            kind: "service".into(),
            name: r.get("name"),
            project_name: Some(r.get("project_name")),
            memory_high_bytes: if sleeping { 0 } else { high_b },
            memory_max_bytes: max_b,
            sleeping,
        });
    }

    // 3. Overlay proposed spec if present.
    if let Some(spec) = proposed_spec {
        let norm = hoplet_config::normalize(spec);
        for (db_name, db) in &norm.databases {
            let max_b = db
                .memory
                .as_ref()
                .and_then(|m| m.max_bytes)
                .unwrap_or(DEFAULT_DB_MEMORY_BYTES);
            let high_b = db
                .memory
                .as_ref()
                .and_then(|m| m.high_bytes)
                .unwrap_or(max_b);
            databases_bytes = databases_bytes.saturating_add(max_b);
            items.push(BudgetItem {
                kind: "database".into(),
                name: db_name.clone(),
                project_name: Some(norm.project.name.clone()),
                memory_high_bytes: high_b,
                memory_max_bytes: max_b,
                sleeping: false,
            });
        }
        for (svc_name, svc) in &norm.services {
            if svc.kind == Some(ServiceKind::Static) || svc.static_site.is_some() {
                continue;
            }
            let max_b = svc
                .memory
                .as_ref()
                .and_then(|m| m.max_bytes)
                .unwrap_or(mb_to_bytes(DEFAULT_APP_MEMORY_MB));
            let high_b = svc
                .memory
                .as_ref()
                .and_then(|m| m.high_bytes)
                .unwrap_or((max_b * 3) / 4);
            guaranteed_high_bytes = guaranteed_high_bytes.saturating_add(high_b);
            worst_case_max_bytes = worst_case_max_bytes.saturating_add(max_b);
            items.push(BudgetItem {
                kind: "service".into(),
                name: svc_name.clone(),
                project_name: Some(norm.project.name.clone()),
                memory_high_bytes: high_b,
                memory_max_bytes: max_b,
                sleeping: false,
            });
        }
    }

    let available_bytes = host_total_bytes
        .saturating_sub(system_reserve_bytes)
        .saturating_sub(databases_bytes)
        .saturating_sub(server_overhead_bytes);

    let (overcommit_ratio, zero_available_overflow) = if available_bytes > 0 {
        (worst_case_max_bytes as f64 / available_bytes as f64, false)
    } else if worst_case_max_bytes > 0 {
        // Use a finite sentinel so JSON never serializes `f64::INFINITY` as `null`.
        (99.99, true)
    } else {
        (0.0, false)
    };

    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let mem_high_ok = memory_high_supported();
    if !mem_high_ok {
        warnings.push("memory.high unsupported on this host; only memory.max enforced".into());
    }

    if guaranteed_high_bytes > available_bytes {
        errors.push(format!(
            "guaranteed memory.high sum ({}) exceeds available host RAM ({})",
            hoplet_config::format_bytes(guaranteed_high_bytes),
            hoplet_config::format_bytes(available_bytes)
        ));
    }
    if zero_available_overflow {
        errors.push(format!(
            "no host RAM remains for services ({} requested) after system reserve, overhead, and databases",
            hoplet_config::format_bytes(worst_case_max_bytes),
        ));
    } else if overcommit_ratio > DEFAULT_OVERCOMMIT_RATIO {
        errors.push(format!(
            "worst-case memory.max sum ({}) is {:.0}% of available RAM (overcommit limit: {:.0}%)",
            hoplet_config::format_bytes(worst_case_max_bytes),
            overcommit_ratio * 100.0,
            DEFAULT_OVERCOMMIT_RATIO * 100.0
        ));
    } else if overcommit_ratio > 1.0 {
        warnings.push(format!(
            "worst-case memory.max sum ({}) is {:.0}% of available RAM (overcommit allowed up to {:.0}%)",
            hoplet_config::format_bytes(worst_case_max_bytes),
            overcommit_ratio * 100.0,
            DEFAULT_OVERCOMMIT_RATIO * 100.0
        ));
    }

    let status = if !errors.is_empty() {
        BudgetSeverity::Error
    } else if !warnings.is_empty() {
        BudgetSeverity::Warning
    } else {
        BudgetSeverity::Ok
    };

    Ok(BudgetReport {
        host_total_bytes,
        system_reserve_bytes,
        databases_bytes,
        server_overhead_bytes,
        available_bytes,
        guaranteed_high_bytes,
        worst_case_max_bytes,
        overcommit_ratio,
        max_overcommit_ratio: DEFAULT_OVERCOMMIT_RATIO,
        status,
        memory_high_supported: mem_high_ok,
        warnings,
        errors,
        items,
    })
}
