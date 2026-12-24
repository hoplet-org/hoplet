//! Backup storage: the S3-compatible bucket database backups are copied to.
//!
//! Connecting, disconnecting and revealing the recovery key take a signed-in person. Agents and
//! API tokens can watch, check and import, but never handle the bucket's secrets.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use hoplet_api::{
    Backup, BackupRecoveryKey, BackupStorageCheck, BackupStorageStatus,
    ConnectBackupStorageRequest, ConnectedBackupStorage, ErrorBody, ImportBackupRequest,
    OffsiteCopy,
};
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{Admin, Auth, Viewer},
    backups,
    error::{ApiError, ApiResult},
    offsite,
    routes::databases,
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_storage, connect_storage, disconnect_storage))
        .routes(routes!(check_storage))
        .routes(routes!(reveal_recovery_key))
        .routes(routes!(list_copies, delete_copy))
        .routes(routes!(import_backup))
}

/// Whether backups are copied off-site, and how that is going.
#[utoipa::path(get, path = "/api/v1/backup-storage", tag = "backup storage",
    responses((status = 200, body = BackupStorageStatus)))]
async fn get_storage(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
) -> ApiResult<Json<BackupStorageStatus>> {
    offsite::status(&state, &auth.org_id).await.map(Json)
}

/// Connect a bucket, or change its credentials. Access is checked before anything is saved.
/// Existing backups are copied to it in the background.
#[utoipa::path(put, path = "/api/v1/backup-storage", tag = "backup storage",
    request_body = ConnectBackupStorageRequest,
    responses((status = 200, body = ConnectedBackupStorage), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn connect_storage(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Json(req): Json<ConnectBackupStorageRequest>,
) -> ApiResult<Json<ConnectedBackupStorage>> {
    auth.require_interactive(
        "connect backup storage from the dashboard, Hoplet Desktop or `hoplet storage connect`",
    )?;
    let connected = offsite::connect(&state, &auth.org_id, &req).await?;
    auth.audit(
        &state,
        "backup_storage.connect",
        None,
        Some(&format!(
            "{} {}",
            connected.storage.endpoint, connected.storage.bucket
        )),
    )
    .await?;
    Ok(Json(connected))
}

/// Stop copying backups off-site. Copies already in the bucket stay there.
#[utoipa::path(delete, path = "/api/v1/backup-storage", tag = "backup storage",
    responses((status = 204), (status = 404, body = ErrorBody)))]
async fn disconnect_storage(
    State(state): State<AppState>,
    auth: Auth<Admin>,
) -> ApiResult<StatusCode> {
    auth.require_interactive(
        "disconnect backup storage from the dashboard, Hoplet Desktop or `hoplet storage disconnect`",
    )?;
    if !offsite::disconnect(&state, &auth.org_id).await? {
        return Err(ApiError::NotFound("backup storage"));
    }
    auth.audit(&state, "backup_storage.disconnect", None, None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Check access to the bucket now, and retry copies that were waiting or failed.
#[utoipa::path(post, path = "/api/v1/backup-storage/check", tag = "backup storage",
    responses((status = 200, body = BackupStorageCheck), (status = 409, body = ErrorBody)))]
async fn check_storage(
    State(state): State<AppState>,
    auth: Auth<Admin>,
) -> ApiResult<Json<BackupStorageCheck>> {
    offsite::check(&state, &auth.org_id).await.map(Json)
}

/// Reveal the key that decrypts the copies. Recorded in the audit log.
#[utoipa::path(post, path = "/api/v1/backup-storage/recovery-key", tag = "backup storage",
    responses((status = 200, body = BackupRecoveryKey), (status = 403, body = ErrorBody)))]
async fn reveal_recovery_key(
    State(state): State<AppState>,
    auth: Auth<Admin>,
) -> ApiResult<Json<BackupRecoveryKey>> {
    auth.require_interactive(
        "reveal the recovery key from the dashboard, Hoplet Desktop or `hoplet storage key`",
    )?;
    // Recorded before the secret leaves the vault.
    auth.audit(&state, "backup_storage.reveal_key", None, None)
        .await?;
    let recovery_key = offsite::recovery_key(&state, &auth.org_id).await?;
    Ok(Json(BackupRecoveryKey { recovery_key }))
}

/// Every database backup in the bucket, newest first, including those of other servers and of
/// databases that were deleted.
#[utoipa::path(get, path = "/api/v1/backup-storage/copies", tag = "backup storage",
    responses((status = 200, body = Vec<OffsiteCopy>), (status = 409, body = ErrorBody),
              (status = 503, body = ErrorBody)))]
async fn list_copies(
    State(state): State<AppState>,
    auth: Auth<Admin>,
) -> ApiResult<Json<Vec<OffsiteCopy>>> {
    offsite::list(&state, &auth.org_id).await.map(Json)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct CopyQuery {
    /// `key` of the copy.
    key: String,
}

/// Delete a copy whose backup this server no longer lists.
#[utoipa::path(delete, path = "/api/v1/backup-storage/copies", tag = "backup storage", params(CopyQuery),
    responses((status = 204), (status = 409, body = ErrorBody), (status = 503, body = ErrorBody)))]
async fn delete_copy(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Query(q): Query<CopyQuery>,
) -> ApiResult<StatusCode> {
    let name = offsite::delete_copy(&state, &auth.org_id, &q.key).await?;
    auth.audit(
        &state,
        "backup_storage.delete_copy",
        Some(&name.backup_id),
        Some(&format!("{}/{}", name.project, name.database)),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Bring an off-site copy onto this server as a backup of this database, ready to restore.
/// The download runs in the background; poll the database's backups.
#[utoipa::path(post, path = "/api/v1/databases/{id}/backups/import", tag = "backup storage",
    params(("id" = String, Path)), request_body = ImportBackupRequest,
    responses((status = 202, body = Backup), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn import_backup(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
    Json(req): Json<ImportBackupRequest>,
) -> ApiResult<(StatusCode, Json<Backup>)> {
    let db = databases::load(&state, &auth.org_id, &id).await?;
    offsite::check_import(&state, &auth.org_id, &req.key, db.engine).await?;
    let Some(backup_id) = backups::begin(&state, &auth.org_id, &id, false).await? else {
        return Err(ApiError::Conflict(format!(
            "{} is not running, or another backup or restore is in progress",
            db.name
        )));
    };
    auth.audit(&state, "backup.import", Some(&id), Some(&req.key))
        .await?;
    tokio::spawn(offsite::import(
        state.clone(),
        auth.org_id.clone(),
        backup_id.clone(),
        id,
        req.key,
    ));
    let backup = databases::load_backup(&state, &auth.org_id, &backup_id)
        .await?
        .backup;
    Ok((StatusCode::ACCEPTED, Json(backup)))
}
