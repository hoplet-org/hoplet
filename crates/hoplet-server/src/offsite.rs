//! Off-site copies of database backups in an S3-compatible bucket.
//!
//! A backup is finished once it is on the server's disk. One worker then makes the bucket match:
//! it copies what is missing and deletes what is no longer wanted. Storage being down therefore
//! never fails or slows a backup; it only leaves work for later.
//!
//! Copies are encrypted under the recovery key rather than `master.key`, and object keys say what
//! each one is, so a new server needs only the bucket and the recovery key to use them.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    pin::Pin,
    task::{Context as TaskContext, Poll, ready},
    time::Duration,
};

use anyhow::{Context, Result, anyhow};
use hoplet_api::{
    BackupStorage, BackupStorageCheck, BackupStorageStatus, ConnectBackupStorageRequest,
    ConnectedBackupStorage, DatabaseEngine, OffsiteCopy,
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection};
use tokio::{
    fs,
    io::{AsyncRead, BufReader, DuplexStream, ReadBuf},
    task::JoinHandle,
};

use crate::{
    alerts::{self, Alert},
    backups::{self, Legacy},
    crypto::{BACKUP_CHUNK_SIZE, RecoveryKey, Vault},
    error::{ApiError, ApiResult},
    s3::{self, ErrorKind, S3, S3Error, UploadError},
    state::{AppState, new_id, now, ts},
};

/// How often the worker looks for work nobody woke it for.
const TICK: Duration = Duration::from_secs(30);
/// While storage fails, waits double from the first to the second.
const BACKOFF_SECS: (i64, i64) = (30, 3600);
/// Short outages pass on their own. Speak up after this many failures (about 7 minutes).
const ALERT_AFTER: i64 = 5;
/// Repeat the alert this often while the problem lasts.
const ALERT_EVERY_HOURS: i64 = 24;

const MARKER: &str = "hoplet-backups.json";
const EXTENSION: &str = ".hopbk";

/// Written once per bucket folder, so two recovery keys never mix in one place.
#[derive(Serialize, Deserialize)]
struct Marker {
    format: u32,
    recovery_key_id: String,
}

struct Storage {
    org_id: String,
    s3: S3,
    endpoint: String,
    bucket: String,
    prefix: String,
    recovery: RecoveryKey,
    failures: i64,
    next_attempt_at: Option<String>,
    alerted_at: Option<String>,
    /// Changes whenever the location does, so late results are not recorded against a new bucket.
    created_at: String,
}

async fn load(state: &AppState, org_id: &str) -> Result<Option<Storage>> {
    let Some(r) = sqlx::query("SELECT * FROM backup_storage WHERE org_id = ?")
        .bind(org_id)
        .fetch_optional(&state.db)
        .await?
    else {
        return Ok(None);
    };
    let endpoint: String = r.get("endpoint");
    let bucket: String = r.get("bucket");
    Ok(Some(Storage {
        org_id: org_id.to_owned(),
        s3: S3::new(
            &endpoint,
            r.get("region"),
            &bucket,
            r.get("access_key_id"),
            &state.vault.decrypt(r.get("secret_key_enc"))?,
            state.config.allow_local_storage,
        )?,
        endpoint,
        bucket,
        prefix: r.get("prefix"),
        recovery: RecoveryKey::parse(&state.vault.decrypt(r.get("recovery_key_enc"))?)?,
        failures: r.get("failures"),
        next_attempt_at: r.get("next_attempt_at"),
        alerted_at: r.get("alerted_at"),
        created_at: r.get("created_at"),
    }))
}

async fn require(state: &AppState, org_id: &str) -> ApiResult<Storage> {
    load(state, org_id).await?.ok_or_else(|| {
        ApiError::Conflict("no backup storage is connected. Connect a bucket first".into())
    })
}

/// Trouble with storage is not a fault of this server, and says what to do about it.
fn unavailable(e: S3Error) -> ApiError {
    ApiError::Unavailable(e.message)
}

// ------------------------------------------------------------- object keys

/// `databases/<project>/<database>/<engine>/<20261224T101500Z>-<backup id>.<ext>.hopbk`
#[derive(Debug, PartialEq, Eq)]
pub struct ObjectName {
    pub project: String,
    pub database: String,
    pub engine: DatabaseEngine,
    pub created_at: time::OffsetDateTime,
    pub backup_id: String,
    /// The dump format, such as `dump` or `sql`.
    pub extension: String,
}

const STAMP: &[time::format_description::FormatItem<'static>] =
    time::macros::format_description!("[year][month][day]T[hour][minute][second]Z");

impl ObjectName {
    fn key(&self, prefix: &str) -> String {
        format!(
            "{prefix}databases/{}/{}/{}/{}-{}.{}{EXTENSION}",
            segment(&self.project),
            segment(&self.database),
            self.engine.as_str(),
            self.created_at
                .to_offset(time::UtcOffset::UTC)
                .format(STAMP)
                .expect("valid UTC object timestamp"),
            self.backup_id,
            self.extension,
        )
    }

    /// `None` for anything Hoplet did not put there.
    pub fn parse(prefix: &str, key: &str) -> Option<Self> {
        let rest = key.strip_prefix(prefix)?.strip_prefix("databases/")?;
        let [project, database, engine, file] = rest.split('/').collect::<Vec<_>>()[..] else {
            return None;
        };
        let (stem, extension) = file.strip_suffix(EXTENSION)?.split_once('.')?;
        let (stamp, backup_id) = stem.split_once('-')?;
        // Both end up in a file name on this server.
        let extension_ok = matches!(extension, "dump" | "sql" | "archive" | "rdb");
        if !extension_ok || uuid::Uuid::parse_str(backup_id).is_err() {
            return None;
        }
        Some(Self {
            project: project.to_owned(),
            database: database.to_owned(),
            engine: DatabaseEngine::parse(engine)?,
            created_at: time::PrimitiveDateTime::parse(stamp, STAMP)
                .ok()?
                .assume_utc(),
            backup_id: backup_id.to_owned(),
            extension: extension.to_owned(),
        })
    }
}

fn segment(slug: &str) -> String {
    let s: String = slug
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if s.is_empty() { "_".into() } else { s }
}

// --------------------------------------------------------------- pipelines

/// The output of a background task, which reports the task's failure where the stream would
/// end. Without this a stream cut short by an error looks finished.
pub struct Piped {
    reader: DuplexStream,
    task: Option<JoinHandle<Result<u64>>>,
}

impl Piped {
    fn spawn<F>(work: impl FnOnce(DuplexStream) -> F) -> Self
    where
        F: Future<Output = Result<u64>> + Send + 'static,
    {
        let (writer, reader) = tokio::io::duplex(BACKUP_CHUNK_SIZE * 2);
        Self {
            reader,
            task: Some(tokio::spawn(work(writer))),
        }
    }

    fn decrypt(from: Vault, source: impl AsyncRead + Send + Unpin + 'static) -> Self {
        Self::spawn(move |mut out| async move {
            backups::decrypt_into(&from, source, &mut out, Legacy::Refuse).await
        })
    }

    fn reencrypt(
        from: Vault,
        source: impl AsyncRead + Send + Unpin + 'static,
        legacy: Legacy,
        to: Vault,
    ) -> Self {
        Self::spawn(move |mut out| async move {
            let (mut plain_in, plain_out) = tokio::io::duplex(BACKUP_CHUNK_SIZE * 2);
            let (_, total) = tokio::try_join!(
                async move { backups::decrypt_into(&from, source, &mut plain_in, legacy).await },
                backups::encrypt_into(&to, plain_out, &mut out),
            )?;
            Ok(total)
        })
    }
}

impl AsyncRead for Piped {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.reader).poll_read(cx, buf))?;
        if buf.filled().len() == before
            && buf.remaining() > 0
            && let Some(task) = &mut self.task
        {
            let result = ready!(Pin::new(task).poll(cx));
            self.task = None;
            match result {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => return Poll::Ready(Err(std::io::Error::other(format!("{e:#}")))),
                Err(e) => return Poll::Ready(Err(std::io::Error::other(e))),
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl Drop for Piped {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

// ---------------------------------------------------- connect & inspect

/// Prove that everything Hoplet needs works. Returns the marker's key id, if the folder
/// already holds backups, and whether deleting is allowed.
async fn probe(s3: &S3, prefix: &str) -> std::result::Result<(Option<String>, bool), S3Error> {
    let step = |what: &'static str| {
        move |mut e: S3Error| {
            if e.kind == ErrorKind::Denied {
                e.message = format!("{} while {what}", e.message);
            }
            e
        }
    };
    s3.list(&format!("{prefix}{MARKER}"))
        .await
        .map_err(step("listing objects. The key needs ListBucket"))?;
    let marker = match s3.get_small(&format!("{prefix}{MARKER}"), 4096).await {
        Ok(body) => {
            let marker: Marker = serde_json::from_slice(&body).map_err(|_| S3Error {
                message: format!("{prefix}{MARKER} in the bucket is not readable"),
                kind: ErrorKind::Permanent,
            })?;
            Some(marker.recovery_key_id)
        }
        Err(e) if e.kind == ErrorKind::NoSuchKey => None,
        Err(e) => return Err(step("reading. The key needs GetObject")(e)),
    };
    let key = format!("{prefix}.hoplet-check-{}", new_id());
    let body = new_id().into_bytes();
    s3.put(&key, body.clone().into())
        .await
        .map_err(step("writing. The key needs PutObject"))?;
    let read = s3
        .get_small(&key, 4096)
        .await
        .map_err(step("reading. The key needs GetObject"));
    let can_delete = match s3.delete(&key).await {
        Ok(()) => true,
        Err(e) if e.kind == ErrorKind::Denied => false,
        Err(e) => return Err(e),
    };
    if read? != body {
        return Err(S3Error {
            message: "storage returned something other than what was written".into(),
            kind: ErrorKind::Permanent,
        });
    }
    Ok((marker, can_delete))
}

fn clean_prefix(raw: &str) -> ApiResult<String> {
    let parts: Vec<&str> = raw
        .trim()
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let ok = parts.iter().all(|p| {
        !matches!(*p, "." | "..")
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    });
    let joined = parts.join("/");
    if !ok || joined.len() > 200 {
        return Err(ApiError::validation(
            "the folder can use letters, digits, dots, dashes, underscores and /",
        ));
    }
    Ok(if joined.is_empty() {
        joined
    } else {
        joined + "/"
    })
}

fn required(value: &str, what: &str) -> ApiResult<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
        return Err(ApiError::Validation(format!("enter the {what}")));
    }
    Ok(value.to_owned())
}

/// Connect a bucket or change its credentials. Nothing is saved unless storage works.
pub async fn connect(
    state: &AppState,
    org_id: &str,
    req: &ConnectBackupStorageRequest,
) -> ApiResult<ConnectedBackupStorage> {
    let endpoint = s3::parse_endpoint(&req.endpoint, state.config.allow_local_storage)
        .map_err(|e| ApiError::Validation(e.to_string()))?;
    let region = match req.region.as_deref().map(str::trim) {
        Some(r) if !r.is_empty() => required(r, "region")?,
        _ => s3::guess_region(&endpoint),
    };
    let endpoint = endpoint.as_str().trim_end_matches('/').to_owned();
    let bucket = required(&req.bucket, "bucket name")?;
    if !bucket
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(ApiError::validation(
            "enter only the bucket name. A folder inside it goes in its own field",
        ));
    }
    let prefix = clean_prefix(req.prefix.as_deref().unwrap_or_default())?;
    let access_key_id = required(&req.access_key_id, "access key id")?;
    let secret = required(&req.secret_access_key, "secret access key")?;
    let given = match req.recovery_key.as_deref().map(str::trim) {
        Some(k) if !k.is_empty() => {
            Some(RecoveryKey::parse(k).map_err(|e| ApiError::Validation(e.to_string()))?)
        }
        _ => None,
    };

    let s3 = S3::new(
        &endpoint,
        &region,
        &bucket,
        &access_key_id,
        &secret,
        state.config.allow_local_storage,
    )
    .map_err(|e| ApiError::Validation(format!("{e:#}")))?;
    let (marker, can_delete) = probe(&s3, &prefix)
        .await
        .map_err(|e| ApiError::Validation(e.message))?;

    let current = load(state, org_id).await?;
    let was_given = given.is_some();
    let known = given.or_else(|| current.as_ref().map(|c| c.recovery.clone()));
    let is_new = known.is_none() && marker.is_none();
    let recovery = match (&marker, known) {
        (None, known) => known.unwrap_or_else(RecoveryKey::generate),
        (Some(id), Some(key)) if key.fingerprint() == *id => key,
        (Some(_), _) if was_given => {
            return Err(ApiError::validation(
                "that recovery key does not match the backups in this bucket",
            ));
        }
        (Some(_), _) => {
            return Err(ApiError::validation(
                "this bucket already holds Hoplet backups. Enter their recovery key to use them, \
                 or choose another folder",
            ));
        }
    };
    if marker.is_none() {
        let body = serde_json::to_vec_pretty(&Marker {
            format: 1,
            recovery_key_id: recovery.fingerprint(),
        })
        .map_err(anyhow::Error::from)?;
        s3.put(&format!("{prefix}{MARKER}"), body.into())
            .await
            .map_err(unavailable)?;
    }
    let same_place = current.is_some_and(|c| {
        c.endpoint == endpoint
            && c.bucket == bucket
            && c.prefix == prefix
            && c.recovery.fingerprint() == recovery.fingerprint()
    });
    // Copies this server made earlier, before a disconnect or a move, need no second upload.
    let present = if same_place || marker.is_none() {
        Vec::new()
    } else {
        s3.list(&format!("{prefix}databases/"))
            .await
            .map_err(unavailable)?
    };

    let at = now();
    let mut tx = state.db.begin().await?;
    if !same_place {
        reset(&mut tx, org_id).await?;
    }
    sqlx::query(
        "INSERT INTO backup_storage (org_id, endpoint, region, bucket, prefix, access_key_id,
                                     secret_key_enc, recovery_key_enc, can_delete, last_ok_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
         ON CONFLICT (org_id) DO UPDATE SET region = ?3, access_key_id = ?6, secret_key_enc = ?7,
                can_delete = ?9, last_ok_at = ?10, failures = 0, failing_since = NULL,
                last_error = NULL, next_attempt_at = NULL, alerted_at = NULL",
    )
    .bind(org_id)
    .bind(&endpoint)
    .bind(&region)
    .bind(&bucket)
    .bind(&prefix)
    .bind(&access_key_id)
    .bind(state.vault.encrypt(&secret)?)
    .bind(state.vault.encrypt(&recovery.reveal())?)
    .bind(can_delete)
    .bind(&at)
    .execute(&mut *tx)
    .await?;
    for object in present {
        let Some(name) = ObjectName::parse(&prefix, &object.key) else {
            continue;
        };
        sqlx::query(
            "UPDATE backups SET offsite_status = 'stored', offsite_key = ?, offsite_at = ?
              WHERE id = ? AND org_id = ? AND status = 'ok'",
        )
        .bind(&object.key)
        .bind(&at)
        .bind(&name.backup_id)
        .bind(org_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    state.caches.offsite_wake.notify_one();

    let storage = status(state, org_id)
        .await?
        .storage
        .ok_or_else(|| anyhow!("the storage just saved is missing"))?;
    Ok(ConnectedBackupStorage {
        storage,
        recovery_key: recovery.reveal(),
        recovery_key_is_new: is_new,
    })
}

/// Drop the connection and everything known about copies in it. The bucket is left alone.
async fn reset(tx: &mut SqliteConnection, org_id: &str) -> sqlx::Result<bool> {
    let removed = sqlx::query("DELETE FROM backup_storage WHERE org_id = ?")
        .bind(org_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    sqlx::query(
        "UPDATE backups SET offsite_status = NULL, offsite_key = NULL, offsite_error = NULL,
                offsite_at = NULL, offsite_upload_id = NULL, offsite_attempts = 0
          WHERE org_id = ?",
    )
    .bind(org_id)
    .execute(&mut *tx)
    .await?;
    Ok(removed > 0)
}

pub async fn disconnect(state: &AppState, org_id: &str) -> ApiResult<bool> {
    let mut tx = state.db.begin().await?;
    let removed = reset(&mut tx, org_id).await?;
    tx.commit().await?;
    Ok(removed)
}

pub async fn status(state: &AppState, org_id: &str) -> ApiResult<BackupStorageStatus> {
    let row = sqlx::query(
        "SELECT s.*,
                (SELECT COUNT(*) FROM backups WHERE org_id = s.org_id AND offsite_status = 'stored') AS stored,
                (SELECT COUNT(*) FROM backups WHERE org_id = s.org_id AND offsite_status = 'failed') AS failed,
                (SELECT COUNT(*) FROM backups WHERE org_id = s.org_id AND status = 'ok' AND path IS NOT NULL
                    AND (offsite_status IS NULL OR offsite_status = 'uploading')) AS pending
           FROM backup_storage s WHERE s.org_id = ?",
    )
    .bind(org_id)
    .fetch_optional(&state.db)
    .await?;
    let storage = row.map(|r| {
        let id: String = r.get("access_key_id");
        let skip = id
            .chars()
            .count()
            .saturating_sub(4.min(id.chars().count() / 2));
        BackupStorage {
            endpoint: r.get("endpoint"),
            region: r.get("region"),
            bucket: r.get("bucket"),
            prefix: r.get("prefix"),
            access_key_hint: id.chars().skip(skip).collect(),
            can_delete: r.get("can_delete"),
            stored: r.get("stored"),
            pending: r.get("pending"),
            failed: r.get("failed"),
            last_error: r.get("last_error"),
            failing_since: r.get("failing_since"),
            next_attempt_at: r.get("next_attempt_at"),
            last_ok_at: r.get("last_ok_at"),
            created_at: r.get("created_at"),
        }
    });
    Ok(BackupStorageStatus {
        connected: storage.is_some(),
        storage,
    })
}

pub async fn recovery_key(state: &AppState, org_id: &str) -> ApiResult<String> {
    Ok(require(state, org_id).await?.recovery.reveal())
}

/// Check access now, and let anything that was waiting or given up on try again.
pub async fn check(state: &AppState, org_id: &str) -> ApiResult<BackupStorageCheck> {
    let storage = require(state, org_id).await?;
    let outcome = probe(&storage.s3, &storage.prefix)
        .await
        .and_then(|(marker, can_delete)| match marker {
            Some(id) if id != storage.recovery.fingerprint() => Err(S3Error {
                message: "the bucket now belongs to another recovery key. Connect it again".into(),
                kind: ErrorKind::Permanent,
            }),
            _ => Ok(can_delete),
        });
    match outcome {
        Ok(can_delete) => {
            record_success(state, &storage).await?;
            sqlx::query("UPDATE backup_storage SET can_delete = ? WHERE org_id = ?")
                .bind(can_delete)
                .bind(org_id)
                .execute(&state.db)
                .await?;
            sqlx::query(
                "UPDATE backups SET offsite_status = NULL, offsite_error = NULL
                  WHERE org_id = ? AND offsite_status = 'failed'",
            )
            .bind(org_id)
            .execute(&state.db)
            .await?;
            state.caches.offsite_wake.notify_one();
            Ok(BackupStorageCheck {
                ok: true,
                error: None,
                can_delete,
            })
        }
        Err(e) => {
            record_failure(state, &storage, &e).await?;
            Ok(BackupStorageCheck {
                ok: false,
                error: Some(e.message),
                can_delete: false,
            })
        }
    }
}

// ----------------------------------------------------- copies in the bucket

/// Every database backup in the bucket, newest first.
pub async fn list(state: &AppState, org_id: &str) -> ApiResult<Vec<OffsiteCopy>> {
    let storage = require(state, org_id).await?;
    let objects = storage
        .s3
        .list(&format!("{}databases/", storage.prefix))
        .await
        .map_err(unavailable)?;
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT id, offsite_key FROM backups WHERE org_id = ?")
            .bind(org_id)
            .fetch_all(&state.db)
            .await?;
    let known: HashSet<String> = rows
        .into_iter()
        .flat_map(|(id, key)| [Some(id), key])
        .flatten()
        .collect();
    let mut copies: Vec<OffsiteCopy> = objects
        .into_iter()
        .filter_map(|o| {
            let name = ObjectName::parse(&storage.prefix, &o.key)?;
            Some(OffsiteCopy {
                known: known.contains(&name.backup_id) || known.contains(&o.key),
                key: o.key,
                backup_id: name.backup_id,
                project: name.project,
                database: name.database,
                engine: name.engine,
                size_bytes: i64::try_from(backups::plaintext_len(o.size)).unwrap_or(i64::MAX),
                created_at: ts(name.created_at),
            })
        })
        .collect();
    copies.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(a.key.cmp(&b.key)));
    Ok(copies)
}

fn parse_key(storage: &Storage, key: &str) -> ApiResult<ObjectName> {
    ObjectName::parse(&storage.prefix, key)
        .ok_or_else(|| ApiError::validation("that is not the key of a database backup"))
}

/// Delete a copy whose backup this server no longer lists.
pub async fn delete_copy(state: &AppState, org_id: &str, key: &str) -> ApiResult<ObjectName> {
    let storage = require(state, org_id).await?;
    let name = parse_key(&storage, key)?;
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM backups WHERE org_id = ? AND (id = ? OR offsite_key = ?))",
    )
    .bind(org_id)
    .bind(&name.backup_id)
    .bind(key)
    .fetch_one(&state.db)
    .await?;
    if known {
        return Err(ApiError::Conflict(
            "this server still lists that backup. Delete the backup instead".into(),
        ));
    }
    storage.s3.delete(key).await.map_err(unavailable)?;
    Ok(name)
}

/// Check an import before it starts, so mistakes are answered at once.
pub async fn check_import(
    state: &AppState,
    org_id: &str,
    key: &str,
    engine: DatabaseEngine,
) -> ApiResult<()> {
    let storage = require(state, org_id).await?;
    let name = parse_key(&storage, key)?;
    if name.engine != engine {
        return Err(ApiError::Validation(format!(
            "that is a {} backup, and this database runs {}",
            name.engine.as_str(),
            engine.as_str()
        )));
    }
    match storage.s3.size(key).await {
        Ok(_) => Ok(()),
        Err(e) if e.kind == ErrorKind::NoSuchKey => Err(ApiError::NotFound("off-site copy")),
        Err(e) => Err(unavailable(e)),
    }
}

/// Bring a copy onto this server as the `running` backup `backup_id`.
pub async fn import(
    state: AppState,
    org_id: String,
    backup_id: String,
    database_id: String,
    key: String,
) {
    let result = async {
        let storage = load(&state, &org_id)
            .await?
            .context("backup storage was disconnected")?;
        let name = ObjectName::parse(&storage.prefix, &key).context("unexpected object key")?;
        let path =
            backups::dir(&state, &database_id).join(format!("{backup_id}.{}", name.extension));
        let size = fetch(&state, &storage, &key, &name.backup_id, &path).await?;
        anyhow::Ok((name, path, size))
    }
    .await;
    let saved = match result {
        Ok((name, path, size)) => {
            sqlx::query(
                "UPDATE backups SET status = 'ok', path = ?1, size_bytes = ?2, finished_at = ?3,
                        original_created_at = ?4, offsite_status = 'stored', offsite_key = ?5,
                        offsite_at = ?3
                  WHERE id = ?6",
            )
            .bind(path.to_string_lossy().into_owned())
            .bind(size)
            .bind(now())
            .bind(ts(name.created_at))
            .bind(&key)
            .bind(&backup_id)
            .execute(&state.db)
            .await
        }
        Err(e) => {
            tracing::warn!(backup = %backup_id, error = %format!("{e:#}"), "importing an off-site copy failed");
            sqlx::query(
                "UPDATE backups SET status = 'failed', error = ?, finished_at = ? WHERE id = ?",
            )
            .bind(format!("the import failed: {e:#}"))
            .bind(now())
            .bind(&backup_id)
            .execute(&state.db)
            .await
        }
    };
    if let Err(e) = saved {
        tracing::error!(backup = %backup_id, error = %e, "could not record the import");
    }
}

/// Download a copy and store it at `path` the way local backups are stored. The file only
/// appears there once all of it has been checked. Returns the size of the dump.
async fn fetch(
    state: &AppState,
    storage: &Storage,
    key: &str,
    source_id: &str,
    path: &Path,
) -> Result<i64> {
    crate::deploy::ensure_disk_space(state).await?;
    let source = storage.s3.get(key).await.map_err(|e| {
        if e.kind == ErrorKind::NoSuchKey {
            anyhow!("the off-site copy is gone from the bucket")
        } else {
            e.into()
        }
    })?;
    let mut reader = Piped::reencrypt(
        storage.recovery.vault_for(source_id),
        source,
        Legacy::Refuse,
        state.vault.clone(),
    );
    if let Some(dir) = path.parent() {
        backups::create_private_dir(dir).await?;
    }
    let partial = path.with_extension("partial");
    fs::remove_file(&partial).await.ok();
    let written = async {
        let mut file = backups::create_private_file(&partial).await?;
        let written = tokio::io::copy(&mut reader, &mut file).await?;
        file.sync_all().await?;
        fs::rename(&partial, path).await?;
        anyhow::Ok(written)
    }
    .await;
    if written.is_err() {
        fs::remove_file(&partial).await.ok();
    }
    Ok(i64::try_from(backups::plaintext_len(written?)).unwrap_or(i64::MAX))
}

struct Copy {
    storage: Storage,
    key: String,
    source_id: String,
}

/// The stored copy of a backup, if there is one.
async fn find_copy(state: &AppState, backup_id: &str) -> Result<Option<Copy>> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT org_id, offsite_key FROM backups
          WHERE id = ? AND offsite_status = 'stored' AND offsite_key IS NOT NULL",
    )
    .bind(backup_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((org_id, key)) = row else {
        return Ok(None);
    };
    let Some(storage) = load(state, &org_id).await? else {
        return Ok(None);
    };
    let source_id = ObjectName::parse(&storage.prefix, &key)
        .context("unexpected object key")?
        .backup_id;
    Ok(Some(Copy {
        storage,
        key,
        source_id,
    }))
}

/// A complete, checked local file for a backup, fetched from storage when the one on this
/// server is missing or damaged.
pub async fn ensure_local(state: &AppState, backup_id: &str, path: &Path) -> Result<()> {
    let Err(local) = backups::verify(&state.vault, path).await else {
        return Ok(());
    };
    let Some(copy) = find_copy(state, backup_id).await? else {
        return Err(local.context("the backup file on this server cannot be used"));
    };
    tracing::warn!(backup = %backup_id, error = %format!("{local:#}"), "using the off-site copy of a backup");
    fetch(state, &copy.storage, &copy.key, &copy.source_id, path)
        .await
        .context("the backup file on this server cannot be used, and neither can the off-site copy")
        .map(drop)
}

/// Stream the dump inside a backup's off-site copy.
pub async fn open(state: &AppState, backup_id: &str) -> Result<Option<Piped>> {
    let Some(copy) = find_copy(state, backup_id).await? else {
        return Ok(None);
    };
    let source = copy.storage.s3.get(&copy.key).await?;
    let vault = copy.storage.recovery.vault_for(&copy.source_id);
    Ok(Some(Piped::decrypt(vault, source)))
}

/// Queue the bucket's copy for deletion. Call in the transaction that deletes the backup.
/// Copies imported from elsewhere carry another backup's id in their key and are left alone.
pub async fn forget(tx: &mut SqliteConnection, backup_id: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO offsite_deletions (org_id, object_key, created_at)
         SELECT b.org_id, b.offsite_key, ?
           FROM backups b JOIN backup_storage s ON s.org_id = b.org_id
          WHERE b.id = ? AND b.offsite_status = 'stored' AND s.can_delete = 1
            AND instr(b.offsite_key, b.id) > 0",
    )
    .bind(now())
    .bind(backup_id)
    .execute(tx)
    .await
    .map(drop)
}

// ------------------------------------------------------------------ worker

pub async fn worker(state: AppState) {
    if let Err(e) = recover(&state).await {
        tracing::warn!(error = %format!("{e:#}"), "recovering interrupted off-site copies");
    }
    loop {
        if let Err(e) = run_once(&state).await {
            tracing::warn!(error = %format!("{e:#}"), "copying backups off-site");
        }
        tokio::select! {
            () = state.caches.offsite_wake.notified() => {}
            () = tokio::time::sleep(TICK) => {}
        }
    }
}

/// Uploads a restart cut off start over. Their parts are thrown away first, since most
/// providers bill for them.
async fn recover(state: &AppState) -> Result<()> {
    let stale: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, org_id, offsite_key, offsite_upload_id FROM backups WHERE offsite_status = 'uploading'",
    )
    .fetch_all(&state.db)
    .await?;
    for (id, org_id, key, upload_id) in stale {
        if let (Some(key), Some(upload_id)) = (key, upload_id)
            && let Ok(Some(storage)) = load(state, &org_id).await
            && let Err(e) = storage.s3.abort_upload(&key, &upload_id).await
            && e.kind != ErrorKind::NoSuchKey
        {
            tracing::warn!(backup = %id, error = %e, "aborting an interrupted upload");
        }
        requeue(state, &id).await?;
    }
    Ok(())
}

async fn requeue(state: &AppState, backup_id: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE backups SET offsite_status = NULL, offsite_key = NULL, offsite_upload_id = NULL
          WHERE id = ? AND offsite_status = 'uploading'",
    )
    .bind(backup_id)
    .execute(&state.db)
    .await
    .map(drop)
}

/// Bring every connected bucket up to date, or as far as it lets us.
pub(crate) async fn run_once(state: &AppState) -> Result<()> {
    let orgs: Vec<String> = sqlx::query_scalar(
        "SELECT org_id FROM backup_storage WHERE next_attempt_at IS NULL OR next_attempt_at <= ?",
    )
    .bind(now())
    .fetch_all(&state.db)
    .await?;
    for org_id in orgs {
        if let Err(e) = sync_org(state, &org_id).await {
            tracing::warn!(org = %org_id, error = %format!("{e:#}"), "copying backups off-site");
        }
    }
    Ok(())
}

async fn sync_org(state: &AppState, org_id: &str) -> Result<()> {
    // Loaded again for every step: the connection can change while a large upload runs.
    while let Some(storage) = load(state, org_id).await? {
        if storage
            .next_attempt_at
            .as_ref()
            .is_some_and(|at| *at > now())
        {
            break;
        }
        let step = match copy_next(state, &storage).await? {
            Step::Idle => delete_next(state, &storage).await?,
            step => step,
        };
        match step {
            Step::Idle => break,
            Step::Done => record_success(state, &storage).await?,
            Step::Skipped => {}
            Step::Storage(e) => {
                record_failure(state, &storage, &e).await?;
                break;
            }
        }
    }
    Ok(())
}

enum Step {
    /// Nothing to do.
    Idle,
    Done,
    /// This item cannot be done, but storage is not to blame.
    Skipped,
    /// Storage is the problem, so everything else would fail too.
    Storage(S3Error),
}

/// Copy one backup: the newest first, since it matters most, and ones that failed before last.
async fn copy_next(state: &AppState, storage: &Storage) -> Result<Step> {
    let Some(r) = sqlx::query(
        "SELECT b.id, b.path, b.size_bytes, COALESCE(b.original_created_at, b.created_at) AS taken_at,
                d.id AS database_id, d.name AS database_name, d.slug, d.engine, p.slug AS project
           FROM backups b JOIN databases d ON d.id = b.database_id JOIN projects p ON p.id = d.project_id
          WHERE b.org_id = ? AND b.status = 'ok' AND b.path IS NOT NULL AND b.offsite_status IS NULL
          ORDER BY b.offsite_attempts, b.created_at DESC LIMIT 1",
    )
    .bind(&storage.org_id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(Step::Idle);
    };
    let id: String = r.get("id");
    let database_id: String = r.get("database_id");
    let database_name: String = r.get("database_name");
    let path = PathBuf::from(r.get::<String, _>("path"));
    let engine: String = r.get("engine");
    let name = ObjectName {
        project: r.get("project"),
        database: r.get("slug"),
        engine: DatabaseEngine::parse(&engine).context("unknown engine")?,
        created_at: hoplet_api::parse_timestamp(r.get("taken_at"))
            .context("reading the backup time")?
            .to_offset(time::UtcOffset::UTC),
        backup_id: id.clone(),
        extension: path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("dump")
            .to_owned(),
    };
    let key = name.key(&storage.prefix);
    let claimed = sqlx::query(
        "UPDATE backups SET offsite_status = 'uploading', offsite_key = ?, offsite_error = NULL,
                offsite_attempts = offsite_attempts + 1
          WHERE id = ? AND offsite_status IS NULL
            AND EXISTS (SELECT 1 FROM backup_storage WHERE org_id = ? AND created_at = ?)",
    )
    .bind(&key)
    .bind(&id)
    .bind(&storage.org_id)
    .bind(&storage.created_at)
    .execute(&state.db)
    .await?
    .rows_affected();
    if claimed == 0 {
        return Ok(Step::Skipped);
    }

    let plain = r
        .get::<Option<i64>, _>("size_bytes")
        .and_then(|n| u64::try_from(n).ok())
        .unwrap_or(0);
    let uploaded = match fs::File::open(&path).await {
        Err(e) => Err(UploadError::Source(e)),
        Ok(file) => {
            let mut reader = Piped::reencrypt(
                state.vault.clone(),
                BufReader::with_capacity(256 * 1024, file),
                Legacy::Allow,
                storage.recovery.vault_for(&id),
            );
            storage
                .s3
                .upload(
                    &key,
                    &mut reader,
                    backups::encrypted_len(plain),
                    |upload_id| {
                        let (db, id) = (state.db.clone(), id.clone());
                        async move {
                            let saved = sqlx::query(
                                "UPDATE backups SET offsite_upload_id = ? WHERE id = ?",
                            )
                            .bind(upload_id)
                            .bind(id)
                            .execute(&db)
                            .await;
                            if let Err(e) = saved {
                                tracing::warn!(error = %e, "remembering an upload");
                            }
                        }
                    },
                )
                .await
        }
    };
    match uploaded {
        Ok(_) => {
            let saved = sqlx::query(
                "UPDATE backups SET offsite_status = 'stored', offsite_at = ?, offsite_upload_id = NULL
                  WHERE id = ? AND offsite_status = 'uploading' AND offsite_key = ?",
            )
            .bind(now())
            .bind(&id)
            .bind(&key)
            .execute(&state.db)
            .await?
            .rows_affected();
            if saved == 0 {
                discard_if_deleted(state, storage, &id, &database_id, &key).await?;
            }
            Ok(Step::Done)
        }
        Err(UploadError::Storage(e)) => {
            requeue(state, &id).await?;
            Ok(Step::Storage(e))
        }
        Err(UploadError::Source(e)) => {
            let reason = if e.kind() == std::io::ErrorKind::NotFound {
                "the backup file is missing from the server".to_owned()
            } else {
                format!("the backup file on the server cannot be read: {e}")
            };
            let marked = sqlx::query(
                "UPDATE backups SET offsite_status = 'failed', offsite_key = NULL, offsite_error = ?,
                        offsite_upload_id = NULL
                  WHERE id = ? AND offsite_status = 'uploading'",
            )
            .bind(&reason)
            .bind(&id)
            .execute(&state.db)
            .await?
            .rows_affected();
            // Deleted meanwhile: nothing is wrong.
            if marked > 0 {
                crate::webhooks::emit(
                    state,
                    &storage.org_id,
                    crate::webhooks::Event::backup_failed(Some(&database_id)),
                );
                alerts::notify(
                    state,
                    &storage.org_id,
                    Alert {
                        event: hoplet_api::AlertEvent::BackupFailed,
                        title: format!("A backup of {database_name} could not be copied off-site"),
                        detail: format!("{reason}. Take a new backup"),
                        target: Some(database_id),
                    },
                );
            }
            Ok(Step::Skipped)
        }
    }
}

/// A backup deleted while it was uploading leaves an object nobody would ever clean up.
/// If its whole database went, the copy stays like the others do.
async fn discard_if_deleted(
    state: &AppState,
    storage: &Storage,
    backup_id: &str,
    database_id: &str,
    key: &str,
) -> Result<()> {
    let unwanted: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM backups WHERE id = ?)
            AND EXISTS (SELECT 1 FROM databases WHERE id = ?)",
    )
    .bind(backup_id)
    .bind(database_id)
    .fetch_one(&state.db)
    .await?;
    if unwanted && let Err(e) = storage.s3.delete(key).await {
        tracing::warn!(%key, error = %e, "deleting the copy of a deleted backup");
    }
    Ok(())
}

async fn delete_next(state: &AppState, storage: &Storage) -> Result<Step> {
    let Some(key): Option<String> = sqlx::query_scalar(
        "SELECT object_key FROM offsite_deletions WHERE org_id = ? ORDER BY attempts, created_at LIMIT 1",
    )
    .bind(&storage.org_id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(Step::Idle);
    };
    match storage.s3.delete(&key).await {
        Ok(()) => {
            sqlx::query("DELETE FROM offsite_deletions WHERE org_id = ? AND object_key = ?")
                .bind(&storage.org_id)
                .bind(&key)
                .execute(&state.db)
                .await?;
            Ok(Step::Done)
        }
        // Append-only credentials are a sound choice, not an outage. Stop asking.
        Err(e) if e.kind == ErrorKind::Denied => {
            let mut tx = state.db.begin().await?;
            sqlx::query("UPDATE backup_storage SET can_delete = 0 WHERE org_id = ?")
                .bind(&storage.org_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM offsite_deletions WHERE org_id = ?")
                .bind(&storage.org_id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok(Step::Skipped)
        }
        Err(e) => {
            sqlx::query(
                "UPDATE offsite_deletions SET attempts = attempts + 1 WHERE org_id = ? AND object_key = ?",
            )
            .bind(&storage.org_id)
            .bind(&key)
            .execute(&state.db)
            .await?;
            Ok(Step::Storage(e))
        }
    }
}

async fn record_success(state: &AppState, storage: &Storage) -> Result<()> {
    sqlx::query(
        "UPDATE backup_storage SET failures = 0, failing_since = NULL, last_error = NULL,
                next_attempt_at = NULL, alerted_at = NULL, last_ok_at = ?
          WHERE org_id = ? AND created_at = ?",
    )
    .bind(now())
    .bind(&storage.org_id)
    .bind(&storage.created_at)
    .execute(&state.db)
    .await?;
    Ok(())
}

async fn record_failure(state: &AppState, storage: &Storage, e: &S3Error) -> Result<()> {
    tracing::warn!(org = %storage.org_id, error = %e, "backup storage failed");
    let at = time::OffsetDateTime::now_utc();
    let failures = storage.failures + 1;
    let wait = BACKOFF_SECS
        .0
        .saturating_mul(1 << storage.failures.clamp(0, 20))
        .min(BACKOFF_SECS.1);
    let quiet_until = storage
        .alerted_at
        .as_deref()
        .and_then(|t| hoplet_api::parse_timestamp(t).ok())
        .map(|t| t.to_offset(time::UtcOffset::UTC) + time::Duration::hours(ALERT_EVERY_HOURS));
    let alert = (failures >= ALERT_AFTER || e.kind != ErrorKind::Transient)
        && quiet_until.is_none_or(|t| at >= t);
    let updated = sqlx::query(
        "UPDATE backup_storage SET failures = ?1, failing_since = COALESCE(failing_since, ?2),
                last_error = ?3, next_attempt_at = ?4,
                alerted_at = CASE WHEN ?5 THEN ?2 ELSE alerted_at END
          WHERE org_id = ?6 AND created_at = ?7",
    )
    .bind(failures)
    .bind(ts(at))
    .bind(&e.message)
    .bind(ts(at + time::Duration::seconds(wait)))
    .bind(alert)
    .bind(&storage.org_id)
    .bind(&storage.created_at)
    .execute(&state.db)
    .await?
    .rows_affected();
    if alert && updated > 0 {
        crate::webhooks::emit(
            state,
            &storage.org_id,
            crate::webhooks::Event::backup_failed(None),
        );
        alerts::notify(
            state,
            &storage.org_id,
            Alert {
                event: hoplet_api::AlertEvent::BackupFailed,
                title: "Backups are not being copied off-site".into(),
                detail: format!(
                    "{} (bucket {}). Backups are still kept on the server, and Hoplet keeps trying",
                    e.message, storage.bucket
                ),
                target: Some("backup-storage".into()),
            },
        );
    }
    Ok(())
}

#[test]
fn legacy_object_name_round_trips_in_utc() {
    let key = "bucket/databases/site/db/postgres/20261225T233000Z-018f0000-0000-7000-8000-000000000001.dump.hopbk";
    let mut name = ObjectName::parse("bucket/", key).unwrap();
    assert_eq!(name.key("bucket/"), key);
    name.created_at = hoplet_api::parse_timestamp("2026-12-26T05:00:00+05:30").unwrap();
    assert_eq!(name.key("bucket/"), key);
}
