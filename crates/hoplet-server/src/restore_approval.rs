//! Human approval of one database restore. It waits in `spec_plans` so the usual
//! approval channels can decide it, and `restore_approvals` ties it to the
//! connection, backup and database it was asked for. It is never a config plan:
//! only retrying the restore can use it.

use hoplet_api::PendingRestore;
use sqlx::Row;

use crate::{
    approvals,
    auth::{self, AuditEvent, AuditToken, Auth, MinRole},
    budget,
    error::{ApiError, ApiResult},
    spec_service,
    state::{AppState, new_id, now, ts},
};

/// What one restore request is about.
pub struct Restore<'a> {
    pub backup_id: &'a str,
    pub database_id: &'a str,
    pub database_name: &'a str,
    pub taken_at: &'a str,
}

/// Whether `plan_id` approves a restore rather than a config change.
pub async fn is_restore(state: &AppState, plan_id: &str) -> ApiResult<bool> {
    let found: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM restore_approvals WHERE plan_id = ?")
            .bind(plan_id)
            .fetch_optional(&state.db)
            .await?;
    Ok(found.is_some())
}

/// Whether `plan_id` is a restore that the connection `token_id` asked for.
pub(crate) async fn owns(state: &AppState, plan_id: &str, token_id: &str) -> ApiResult<bool> {
    let found: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM restore_approvals WHERE plan_id = ? AND token_id = ?")
            .bind(plan_id)
            .bind(token_id)
            .fetch_optional(&state.db)
            .await?;
    Ok(found.is_some())
}

async fn pending(state: &AppState, plan_id: String, backup_id: &str) -> PendingRestore {
    PendingRestore {
        status: "pending_approval".into(),
        approval_url: approvals::approval_url(state, &plan_id).await,
        plan_id,
        backup_id: backup_id.into(),
    }
}

/// Ask a person to approve `restore`, or return the request already open for it.
pub async fn request<R: MinRole>(
    state: &AppState,
    auth: &Auth<R>,
    restore: &Restore<'_>,
) -> ApiResult<PendingRestore> {
    let token_id = auth.token_id.as_deref().ok_or(ApiError::Unauthorized)?;
    let project_id: String =
        sqlx::query_scalar("SELECT project_id FROM databases WHERE id = ? AND org_id = ?")
            .bind(restore.database_id)
            .bind(&auth.org_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound("database"))?;
    let head = spec_service::get_head(state, &auth.org_id, &project_id).await?;
    let budget = budget::compute_budget(state, &auth.org_id, Some(&project_id), Some(&head.spec))
        .await
        .map_err(ApiError::Internal)?;
    let op = format!(
        "restore database `{}` from backup `{}` taken {}",
        restore.database_name, restore.backup_id, restore.taken_at
    );
    let json = |v: serde_json::Result<String>| v.map_err(|e| ApiError::Internal(e.into()));

    let plan_id = format!("pln_{}", new_id());
    let url = approvals::approval_url(state, &plan_id).await;
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    let open: Option<String> = sqlx::query_scalar(
        "SELECT ra.plan_id FROM restore_approvals ra JOIN spec_plans sp ON sp.id = ra.plan_id
          WHERE ra.token_id = ? AND ra.backup_id = ? AND ra.database_id = ?
            AND ra.claimed_at IS NULL AND sp.expires_at > ?
            AND sp.approval_status IN ('pending', 'approved')",
    )
    .bind(token_id)
    .bind(restore.backup_id)
    .bind(restore.database_id)
    .bind(now())
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(plan_id) = open {
        tx.commit().await?;
        return Ok(pending(state, plan_id, restore.backup_id).await);
    }
    let expires_at =
        ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(spec_service::PLAN_TTL_SECS));
    sqlx::query(
        "INSERT INTO spec_plans (
            id, project_id, base_revision, head_revision, spec_json, ops_json,
            budget_json, validation_json, rendered_diff, requires_approval,
            approval_status, created_by, origin, created_at, expires_at,
            destructive_ops_json, rebuild_services_json
         ) VALUES (?, ?, ?, ?, ?, '[]', ?, '[]', ?, 1, 'pending', ?, 'mcp', ?, ?, ?, '[]')",
    )
    .bind(&plan_id)
    .bind(&project_id)
    .bind(head.revision)
    .bind(head.revision)
    .bind(json(serde_json::to_string(&head.spec))?)
    .bind(json(serde_json::to_string(&budget))?)
    .bind(format!("{op}. Current data is overwritten."))
    .bind(&auth.user_id)
    .bind(now())
    .bind(expires_at)
    .bind(json(serde_json::to_string(&[&op]))?)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO restore_approvals (plan_id, token_id, backup_id, database_id)
         VALUES (?, ?, ?, ?)",
    )
    .bind(&plan_id)
    .bind(token_id)
    .bind(restore.backup_id)
    .bind(restore.database_id)
    .execute(&mut *tx)
    .await?;
    let card = approvals::prepare_request(&mut tx, auth, &plan_id, url.clone()).await?;
    let action = "backup.restore_request";
    let token = AuditToken {
        id: token_id,
        name: auth.token_name.as_deref().unwrap_or("unknown"),
        kind: auth.token_kind.ok_or(ApiError::Unauthorized)?,
    };
    auth::insert_audit(
        &mut *tx,
        &AuditEvent {
            org_id: Some(&auth.org_id),
            user_id: Some(&auth.user_id),
            actor: &auth.email,
            action,
            target: Some(restore.backup_id),
            detail: Some(&format!("{} (plan {plan_id})", restore.database_name)),
            ip: auth.ip.as_deref(),
        },
        Some(&token),
    )
    .await?;
    tx.commit().await?;
    crate::telemetry::action(action, auth.token_kind);
    approvals::announce_request(state, &auth.org_id, card);
    Ok(PendingRestore {
        status: "pending_approval".into(),
        approval_url: url,
        plan_id,
        backup_id: restore.backup_id.into(),
    })
}

/// Check the approval a retry presents. `Some` while nobody has decided; `None`
/// when it is approved and ready to [`claim`].
pub async fn check<R: MinRole>(
    state: &AppState,
    auth: &Auth<R>,
    plan_id: &str,
    restore: &Restore<'_>,
) -> ApiResult<Option<PendingRestore>> {
    let row = sqlx::query(
        "SELECT ra.token_id, ra.backup_id, ra.database_id, ra.claimed_at,
                sp.approval_status, sp.expires_at, pa.reason
           FROM restore_approvals ra
           JOIN spec_plans sp ON sp.id = ra.plan_id
           JOIN projects p ON p.id = sp.project_id
           LEFT JOIN plan_approvals pa ON pa.plan_id = ra.plan_id
          WHERE ra.plan_id = ? AND p.org_id = ?",
    )
    .bind(plan_id)
    .bind(&auth.org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("restore approval"))?;
    if auth.token_id.as_deref() != Some(row.get::<&str, _>("token_id")) {
        return Err(ApiError::Forbidden(
            "this approval belongs to another connection",
        ));
    }
    if row.get::<&str, _>("backup_id") != restore.backup_id
        || row.get::<&str, _>("database_id") != restore.database_id
    {
        return Err(ApiError::Conflict(
            "this approval is for a different restore".into(),
        ));
    }
    if row.get::<Option<&str>, _>("claimed_at").is_some() {
        return Err(ApiError::Conflict(
            "this approval has already been used; request the restore again".into(),
        ));
    }
    let status: &str = row.get("approval_status");
    if status == "rejected" {
        let reason = row
            .get::<Option<String>, _>("reason")
            .map(|r| format!(": {r}"))
            .unwrap_or_default();
        return Err(ApiError::Conflict(format!(
            "a person rejected this restore{reason}"
        )));
    }
    if row.get::<&str, _>("expires_at") <= now().as_str() {
        return Err(ApiError::Conflict(
            "this approval has expired; request the restore again".into(),
        ));
    }
    Ok(match status {
        "approved" => None,
        _ => Some(pending(state, plan_id.into(), restore.backup_id).await),
    })
}

/// Spend an approval. Exactly one caller gets `true`.
pub async fn claim(state: &AppState, plan_id: &str, token_id: &str) -> ApiResult<bool> {
    let claimed = sqlx::query(
        "UPDATE restore_approvals SET claimed_at = ?
          WHERE plan_id = ? AND token_id = ? AND claimed_at IS NULL
            AND EXISTS (SELECT 1 FROM spec_plans sp
                         WHERE sp.id = restore_approvals.plan_id AND sp.applied_at IS NULL
                           AND sp.approval_status = 'approved' AND sp.expires_at > ?)",
    )
    .bind(now())
    .bind(plan_id)
    .bind(token_id)
    .bind(now())
    .execute(&state.db)
    .await?
    .rows_affected();
    Ok(claimed == 1)
}

/// Record how an approved restore ended and tell open approval lists.
pub async fn finish(state: &AppState, org_id: &str, plan_id: &str, restored: bool) {
    if restored
        && let Err(e) = sqlx::query("UPDATE spec_plans SET applied_at = ? WHERE id = ?")
            .bind(now())
            .bind(plan_id)
            .execute(&state.db)
            .await
    {
        tracing::warn!("marking restore {plan_id} done: {e}");
    }
    let (title, status) = if restored {
        ("Approved restore finished", "applied")
    } else {
        ("Approved restore failed", "failed")
    };
    state.events.publish_plan(
        org_id,
        "plan.approval_decided",
        title.to_owned(),
        None,
        plan_id,
        status,
    );
}

#[cfg(test)]
#[path = "restore_approval_tests.rs"]
mod tests;
