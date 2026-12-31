//! Remote machines: inventory, lifecycle and the agent listener.
//!
//! A machine is a `servers` row plus its `machine_state`; its ID is the server ID.

pub mod artifacts;
pub mod edge;
pub mod enrollment;
pub mod jobs;
pub mod remote;
pub mod rollout;
pub mod runtime_session;
pub mod session;
#[cfg(test)]
mod tests;

use hoplet_agent_protocol::{Inventory, Liveness, is_safe_id};
use hoplet_api::{Machine, MachineConnectivity, MachineLifecycle, MachineProject, MachineRole};
use serde::{Deserialize, Serialize};
use sqlx::{Row, sqlite::SqliteRow};

pub use session::{Hub, listen};

use crate::{
    error::{ApiError, ApiResult},
    state::{AppState, new_id},
};

/// What `machine_state.capacity_json` holds.
#[derive(Debug, Serialize, Deserialize)]
struct Capacity {
    agent_version: String,
    #[serde(flatten)]
    inventory: Inventory,
}

const SELECT: &str = "SELECT s.id, s.name, s.kind, m.lifecycle, m.can_build, m.can_run, m.protocol,
        m.platform, m.capacity_json, m.last_seen
    FROM machine_state m JOIN servers s ON s.org_id = m.org_id AND s.id = m.server_id
    WHERE m.org_id = ?";

fn machine(state: &AppState, row: &SqliteRow) -> Machine {
    let id: String = row.get("id");
    let local = row.get::<String, _>("kind") == "local";
    let lifecycle = match row.get::<String, _>("lifecycle").as_str() {
        "ready" => MachineLifecycle::Ready,
        "draining" => MachineLifecycle::Draining,
        "revoked" => MachineLifecycle::Revoked,
        _ => MachineLifecycle::Pending,
    };
    let connectivity = if local {
        MachineConnectivity::Ready
    } else {
        match state.caches.machines.liveness(&id) {
            Liveness::Offline => MachineConnectivity::Offline,
            Liveness::Connecting => MachineConnectivity::Connecting,
            Liveness::Ready => MachineConnectivity::Ready,
            Liveness::Stale => MachineConnectivity::Stale,
        }
    };
    let mut roles = Vec::new();
    if row.get::<bool, _>("can_build") {
        roles.push(MachineRole::Build);
    }
    if row.get::<bool, _>("can_run") {
        roles.push(MachineRole::Run);
    }
    let capacity = row
        .get::<Option<String>, _>("capacity_json")
        .and_then(|json| serde_json::from_str::<Capacity>(&json).ok());
    let inventory = capacity.as_ref().map(|c| &c.inventory);
    Machine {
        name: row.get("name"),
        local,
        lifecycle,
        connectivity,
        roles,
        agent_version: capacity.as_ref().map(|c| c.agent_version.clone()),
        platform: row.get("platform"),
        engine: inventory.and_then(|i| i.engine.clone()),
        protocol: row.get::<Option<i64>, _>("protocol").map(|p| p as u16),
        cpus: inventory.map(|i| i.cpus),
        memory_bytes: inventory.map(|i| i.memory_bytes),
        free_disk_bytes: inventory.map(|i| i.free_disk_bytes),
        slots: inventory.map(|i| i.slots),
        available_slots: inventory.map(|i| i.available_slots),
        last_seen_at: row
            .get::<Option<i64>, _>("last_seen")
            .and_then(|t| time::OffsetDateTime::from_unix_timestamp(t).ok())
            .map(crate::state::ts),
        id,
    }
}

pub async fn list(state: &AppState, org_id: &str) -> ApiResult<Vec<Machine>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!("{SELECT} ORDER BY s.name")))
        .bind(org_id)
        .fetch_all(&state.db)
        .await?;
    Ok(rows.iter().map(|r| machine(state, r)).collect())
}

pub async fn get(state: &AppState, org_id: &str, id: &str) -> ApiResult<Machine> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!("{SELECT} AND s.id = ?")))
        .bind(org_id)
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("machine"))?;
    Ok(machine(state, &row))
}

/// Add a pending machine. It can do nothing until an invitation is redeemed.
pub async fn create(
    state: &AppState,
    org_id: &str,
    name: &str,
    roles: &[MachineRole],
) -> ApiResult<String> {
    if !is_safe_id(name) {
        return Err(ApiError::validation(
            "a machine name is 1 to 64 letters, digits, '-', '_' or '.', starting with a letter or digit",
        ));
    }
    let (build, run) = (
        roles.contains(&MachineRole::Build),
        roles.contains(&MachineRole::Run),
    );
    if !build && !run {
        return Err(ApiError::validation("a machine needs at least one role"));
    }
    if run && state.caches.machines.runtime.edge().is_none() {
        return Err(ApiError::Unavailable(
            "remote hosting is off; start Hoplet with HOPLET_EDGE_CERT and HOPLET_EDGE_KEY".into(),
        ));
    }
    let id = new_id();
    let mut tx = state.db.begin().await?;
    sqlx::query("INSERT INTO servers (id, org_id, name, kind) VALUES (?, ?, ?, 'remote')")
        .bind(&id)
        .bind(org_id)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO machine_state (org_id, server_id, lifecycle, can_build, can_run)
         VALUES (?, ?, 'pending', ?, ?)",
    )
    .bind(org_id)
    .bind(&id)
    .bind(build)
    .bind(run)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

async fn remote(state: &AppState, org_id: &str, id: &str) -> ApiResult<Machine> {
    let machine = get(state, org_id, id).await?;
    if machine.local {
        return Err(ApiError::Conflict(
            "the controller's own machine cannot be drained or revoked".into(),
        ));
    }
    Ok(machine)
}

/// The projects allowed to use a machine.
pub async fn projects(state: &AppState, org_id: &str, id: &str) -> ApiResult<Vec<MachineProject>> {
    get(state, org_id, id).await?;
    let rows = sqlx::query(
        "SELECT p.id, p.name, p.slug
         FROM machine_grants g JOIN projects p ON p.org_id = g.org_id AND p.id = g.project_id
         WHERE g.org_id = ? AND g.server_id = ?
         ORDER BY p.name COLLATE NOCASE",
    )
    .bind(org_id)
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| MachineProject {
            id: r.get("id"),
            name: r.get("name"),
            slug: r.get("slug"),
        })
        .collect())
}

/// Allow or stop a project using a machine. Both directions are idempotent.
/// Removing a grant cancels that project's unfinished jobs on the machine
/// (a database trigger, so it cannot be skipped).
pub async fn set_grant(
    state: &AppState,
    org_id: &str,
    id: &str,
    project_id: &str,
    granted: bool,
) -> ApiResult<()> {
    let machine = get(state, org_id, id).await?;
    sqlx::query_scalar::<_, i64>("SELECT 1 FROM projects WHERE org_id = ? AND id = ?")
        .bind(org_id)
        .bind(project_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("project"))?;
    let sql = if granted {
        if machine.local {
            return Err(ApiError::Conflict(
                "the controller's own machine does not take project grants".into(),
            ));
        }
        if machine.lifecycle == MachineLifecycle::Revoked {
            return Err(ApiError::Conflict("this machine was revoked".into()));
        }
        "INSERT INTO machine_grants (org_id, server_id, project_id) VALUES (?, ?, ?)
         ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM machine_grants WHERE org_id = ? AND server_id = ? AND project_id = ?"
    };
    sqlx::query(sql)
        .bind(org_id)
        .bind(id)
        .bind(project_id)
        .execute(&state.db)
        .await?;
    // Open agent connections recheck what they may still run.
    state.caches.machines.changed();
    Ok(())
}

/// Block or allow new placements. Running work is left alone.
pub async fn set_draining(state: &AppState, org_id: &str, id: &str, drain: bool) -> ApiResult<()> {
    remote(state, org_id, id).await?;
    let (from, to) = if drain {
        ("ready", "draining")
    } else {
        ("draining", "ready")
    };
    let changed = sqlx::query(
        "UPDATE machine_state SET lifecycle = ?1
         WHERE org_id = ?2 AND server_id = ?3 AND lifecycle IN (?1, ?4)",
    )
    .bind(to)
    .bind(org_id)
    .bind(id)
    .bind(from)
    .execute(&state.db)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(ApiError::Conflict("this machine is not enrolled".into()));
    }
    state.caches.machines.set_draining(id, drain);
    Ok(())
}

/// Permanently forget a machine's identity and drop its connection. Containers
/// on the host are not touched.
pub async fn revoke(state: &AppState, org_id: &str, id: &str) -> ApiResult<()> {
    remote(state, org_id, id).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "UPDATE machine_state SET lifecycle = 'revoked', identity_serial = NULL
         WHERE org_id = ? AND server_id = ?",
    )
    .bind(org_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    for table in [
        "machine_certificates",
        "machine_invitations",
        "machine_gateways",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE org_id = ? AND server_id = ?"
        )))
        .bind(org_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    state.caches.machines.revoke(id);
    runtime_session::refresh_gateway(state, id).await?;
    Ok(())
}

// Keep the capability closed until both the authenticated gateway and the
// deployment lifecycle are available. Never interpret a run target as local.
pub fn remote_hosting_enabled(state: &AppState) -> bool {
    state.caches.machines.endpoint().is_ok() && state.caches.machines.runtime.edge().is_some()
}
