//! Destination side of a host-to-host file move: short-lived sessions over
//! [`hoplet_migrate::transfer`] staging.
//!
//! Every request needs an Owner acting in person, and a session answers only the
//! user and credential that created it. All writes stay below
//! `<data_dir>/migration-staging`; no live data is promoted or touched. Paths
//! there derive from server-side ids, never from the request.

use std::{collections::HashMap, io::ErrorKind, sync::Arc, time::Duration};

use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post, put},
};
use hoplet_api::{
    CommitTransferRequest, CreateTransferRequest, TRANSFER_CHUNK_BYTES, TRANSFER_MAX_ENTRIES,
    TRANSFER_MAX_MANIFEST_BYTES, TransferCommit, TransferEntry, TransferKind, TransferManifest,
    TransferSession, TransferStatus,
};
use hoplet_migrate::transfer::{Entry, Kind, Manifest, Session, Staging};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::{sync::Mutex, time::Instant};

use crate::{
    auth::{Auth, Owner},
    error::{ApiError, ApiResult},
    state::{AppState, new_id, ts},
};

#[derive(Clone, Copy)]
pub struct Limits {
    pub ttl: Duration,
    pub sessions: usize,
    /// Per staging directory: cached chunks plus old and new trees.
    pub quota: u64,
    /// Disk left free for the rest of the server.
    pub reserve: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            ttl: Duration::from_secs(60 * 60),
            sessions: 16,
            quota: 64 << 30,
            reserve: 1 << 30,
        }
    }
}

struct Open {
    closed: bool,
    session: Option<Session>,
    accepted: Option<Accepted>,
}

#[derive(Clone)]
struct Accepted {
    id: String,
    files: u64,
    bytes: u64,
}

#[derive(Clone)]
struct Held {
    org_id: String,
    user_id: String,
    credential: String,
    run_id: String,
    project_id: String,
    tree: String,
    expires: Instant,
    open: Arc<Mutex<Open>>,
}

#[derive(Clone)]
struct Sessions {
    limits: Limits,
    held: Arc<Mutex<HashMap<String, Held>>>,
}

pub fn router() -> Router<AppState> {
    router_with(Limits::default())
}

pub fn router_with(limits: Limits) -> Router<AppState> {
    const BASE: &str = "/api/v1/migrations/{id}/transfers";
    Router::new()
        .route(BASE, post(create))
        .route(&format!("{BASE}/{{session}}"), delete(close))
        .route(
            &format!("{BASE}/{{session}}/manifest"),
            put(manifest).layer(DefaultBodyLimit::max(TRANSFER_MAX_MANIFEST_BYTES)),
        )
        .route(&format!("{BASE}/{{session}}/missing"), get(missing))
        .route(
            &format!("{BASE}/{{session}}/chunks/{{hash}}"),
            put(chunk).layer(DefaultBodyLimit::max(TRANSFER_CHUNK_BYTES)),
        )
        .route(&format!("{BASE}/{{session}}/commit"), post(commit))
        .layer(Extension(Sessions {
            limits,
            held: Arc::default(),
        }))
}

fn person(auth: &Auth<Owner>) -> ApiResult<()> {
    auth.require_interactive(
        "file transfers are run by a person in the dashboard or Hoplet Desktop",
    )
}

/// The run must be the caller's, unfinished, and still list the project.
async fn check_target(
    state: &AppState,
    org_id: &str,
    run_id: &str,
    project_id: &str,
) -> ApiResult<()> {
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM migration_runs r
           JOIN migration_targets t ON t.run_id = r.id
           JOIN projects p ON p.id = t.project_id AND p.org_id = r.org_id
          WHERE r.id = ? AND r.org_id = ? AND t.project_id = ?
            AND NOT EXISTS(SELECT 1 FROM migration_steps s WHERE s.run_id = r.id AND s.action = 'app_verify')
            AND r.state NOT IN ('cancelled','finalized','rolled_back')",
    )
    .bind(run_id)
    .bind(org_id)
    .bind(project_id)
    .fetch_optional(&state.db)
    .await?;
    found
        .map(drop)
        .ok_or(ApiError::NotFound("migration target"))
}

impl Sessions {
    /// Drops expired sessions, which releases their staging locks.
    fn sweep(held: &mut HashMap<String, Held>) {
        let now = Instant::now();
        held.retain(|_, s| s.expires > now);
    }

    /// Another principal learns nothing about whether the session exists.
    async fn find(
        &self,
        state: &AppState,
        auth: &Auth<Owner>,
        run_id: &str,
        id: &str,
    ) -> ApiResult<Held> {
        let found = {
            let mut held = self.held.lock().await;
            Self::sweep(&mut held);
            held.get(id).cloned()
        };
        let held = found
            .filter(|s| {
                s.org_id == auth.org_id
                    && s.user_id == auth.user_id
                    && s.credential == auth.credential_hash
                    && s.run_id == run_id
            })
            .ok_or(ApiError::NotFound("transfer session"))?;
        check_target(state, &held.org_id, &held.run_id, &held.project_id).await?;
        Ok(held)
    }
}

/// Start, or restart, the transfer of one tree into a target project of a
/// planned run.
async fn create(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Extension(sessions): Extension<Sessions>,
    Path(run_id): Path<String>,
    Json(req): Json<CreateTransferRequest>,
) -> ApiResult<(StatusCode, Json<TransferSession>)> {
    person(&auth)?;
    if req.tree.is_empty() || req.tree.len() > 256 {
        return Err(ApiError::validation("tree must be 1 to 256 bytes"));
    }
    check_target(&state, &auth.org_id, &run_id, &req.project_id).await?;
    let id = new_id();
    let ttl = sessions.limits.ttl;
    {
        let mut held = sessions.held.lock().await;
        Sessions::sweep(&mut held);
        let same =
            |s: &Held| s.run_id == run_id && s.project_id == req.project_id && s.tree == req.tree;
        if held.values().any(|s| same(s) && s.user_id != auth.user_id) {
            return Err(ApiError::Conflict(
                "another owner is transferring into this target".into(),
            ));
        }
        for previous in held.values().filter(|s| same(s)) {
            let mut open = previous.open.lock().await;
            open.closed = true;
            open.session.take();
        }
        held.retain(|_, s| !same(s));
        if held.len() >= sessions.limits.sessions {
            return Err(ApiError::RateLimited);
        }
        held.insert(
            id.clone(),
            Held {
                org_id: auth.org_id.clone(),
                user_id: auth.user_id.clone(),
                credential: auth.credential_hash.clone(),
                run_id: run_id.clone(),
                project_id: req.project_id.clone(),
                tree: req.tree.clone(),
                expires: Instant::now() + ttl,
                open: Arc::new(Mutex::new(Open {
                    closed: false,
                    session: None,
                    accepted: None,
                })),
            },
        );
    }
    auth.audit(
        &state,
        "migration.transfer.open",
        Some(&run_id),
        Some(&req.project_id),
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(TransferSession {
            id,
            project_id: req.project_id,
            expires_at: ts(time::OffsetDateTime::now_utc() + ttl),
        }),
    ))
}

async fn close(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Extension(sessions): Extension<Sessions>,
    Path((run_id, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    person(&auth)?;
    let held = sessions.find(&state, &auth, &run_id, &id).await?;
    sessions.held.lock().await.remove(&id);
    held.open.lock().await.closed = true;
    auth.audit(&state, "migration.transfer.close", Some(&run_id), None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Runs blocking staging work with the session locked, so that it finishes even
/// if the client goes away.
async fn locked<T: Send + 'static>(
    open: Arc<Mutex<Open>>,
    expires: Instant,
    work: impl FnOnce(&mut Open) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    let mut guard = open.lock_owned().await;
    tokio::task::spawn_blocking(move || {
        if guard.closed || Instant::now() >= expires {
            return Err(ApiError::NotFound("transfer session"));
        }
        work(&mut guard)
    })
    .await
    .map_err(|e| ApiError::Internal(e.into()))?
}

/// The session, if `manifest_id` is the manifest this session accepted.
fn current<'a>(open: &'a mut Open, manifest_id: &str) -> ApiResult<(&'a mut Session, Accepted)> {
    match (&mut open.session, &open.accepted) {
        (Some(session), Some(accepted)) if accepted.id == manifest_id => {
            Ok((session, accepted.clone()))
        }
        _ => Err(ApiError::Conflict(
            "stale or unknown manifest; send the manifest again".into(),
        )),
    }
}

/// Staging errors name local paths, so clients get a fixed message instead.
fn redact(error: anyhow::Error, refused: &str) -> ApiError {
    let io = error
        .chain()
        .find_map(|e| e.downcast_ref::<std::io::Error>())
        .map(std::io::Error::kind);
    match io {
        Some(ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => {
            ApiError::Unavailable("the server is out of disk space".into())
        }
        // A chunk that is not there yet is the client's to send.
        Some(ErrorKind::NotFound) | None => ApiError::Conflict(refused.into()),
        Some(_) => ApiError::Internal(error),
    }
}

fn convert(manifest: TransferManifest) -> Manifest {
    let entry = |e: TransferEntry| Entry {
        path: e.path,
        uid: e.uid,
        gid: e.gid,
        mode: e.mode,
        mtime: e.mtime,
        kind: match e.kind {
            TransferKind::Dir => Kind::Dir,
            TransferKind::File { size, chunks } => Kind::File { size, chunks },
            TransferKind::Symlink { target } => Kind::Symlink { target },
        },
    };
    Manifest {
        version: manifest.version,
        entries: manifest.entries.into_iter().map(entry).collect(),
        excluded: manifest.excluded,
    }
}

async fn manifest(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Extension(sessions): Extension<Sessions>,
    Path((run_id, id)): Path<(String, String)>,
    Json(req): Json<TransferManifest>,
) -> ApiResult<Json<TransferStatus>> {
    person(&auth)?;
    let held = sessions.find(&state, &auth, &run_id, &id).await?;
    if req.entries.len() > TRANSFER_MAX_ENTRIES || req.excluded.len() > TRANSFER_MAX_ENTRIES {
        return Err(ApiError::validation("the manifest has too many entries"));
    }
    let limits = sessions.limits;
    let data_dir = state.config.data_dir.clone();
    // One directory per tree, so a new session resumes where the last one stopped.
    // The label comes last, so it cannot imitate the ids before it.
    let key = [&held.org_id, &held.run_id, &held.project_id, &held.tree].map(String::as_str);
    let directory = hex::encode(Sha256::digest(key.join("\n").as_bytes()));
    let status = locked(held.open.clone(), held.expires, move |open| {
        let manifest = convert(req);
        let mut accepted = Accepted {
            id: manifest.id().map_err(|e| ApiError::Internal(e))?,
            files: 0,
            bytes: 0,
        };
        for entry in &manifest.entries {
            if let Kind::File { size, .. } = entry.kind {
                accepted.files += 1;
                accepted.bytes = accepted.bytes.saturating_add(size);
            }
        }
        if accepted.bytes > limits.quota {
            return Err(ApiError::Conflict(
                "the transfer is larger than this server's staging quota".into(),
            ));
        }
        if open.session.is_none() {
            let session = Staging::open(&data_dir.join("migration-staging"), limits.quota)
                .and_then(|staging| staging.session(&directory))
                .map_err(|e| {
                    tracing::warn!(error = ?e, "cannot open transfer staging");
                    ApiError::Conflict("staging for this target is busy or unusable".into())
                })?;
            open.session = Some(session);
        }
        let session = open.session.as_mut().expect("opened above");
        open.accepted = None;
        let missing = session.begin(manifest).map_err(|e| {
            redact(
                e,
                "the manifest was refused: it is unsafe or over the staging quota",
            )
        })?;
        let needed = (missing.len() as u64)
            .saturating_mul(TRANSFER_CHUNK_BYTES as u64)
            .min(accepted.bytes)
            .saturating_add(accepted.bytes)
            .saturating_add(limits.reserve);
        if crate::migration::executor::free_bytes(&data_dir).is_none_or(|free| free < needed) {
            return Err(ApiError::Unavailable(
                "there is not enough free disk for this transfer".into(),
            ));
        }
        let manifest_id = accepted.id.clone();
        open.accepted = Some(accepted);
        Ok(TransferStatus {
            manifest_id,
            missing,
        })
    })
    .await?;
    auth.audit(
        &state,
        "migration.transfer.manifest",
        Some(&run_id),
        Some(&status.manifest_id),
    )
    .await?;
    Ok(Json(status))
}

#[derive(Deserialize)]
struct Of {
    manifest_id: String,
}

async fn missing(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Extension(sessions): Extension<Sessions>,
    Path((run_id, id)): Path<(String, String)>,
    Query(of): Query<Of>,
) -> ApiResult<Json<TransferStatus>> {
    person(&auth)?;
    let held = sessions.find(&state, &auth, &run_id, &id).await?;
    locked(held.open, held.expires, move |open| {
        let (session, accepted) = current(open, &of.manifest_id)?;
        let missing = session
            .missing()
            .map_err(|e| redact(e, "staged chunks could not be checked"))?;
        Ok(TransferStatus {
            manifest_id: accepted.id,
            missing,
        })
    })
    .await
    .map(Json)
}

async fn chunk(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Extension(sessions): Extension<Sessions>,
    Path((run_id, id, hash)): Path<(String, String, String)>,
    Query(of): Query<Of>,
    data: Bytes,
) -> ApiResult<StatusCode> {
    person(&auth)?;
    let held = sessions.find(&state, &auth, &run_id, &id).await?;
    locked(held.open, held.expires, move |open| {
        let (session, accepted) = current(open, &of.manifest_id)?;
        session
            .put(&accepted.id, &hash, &data)
            .map_err(|e| redact(e, "the chunk is not in the manifest or failed verification"))
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn commit(
    State(state): State<AppState>,
    auth: Auth<Owner>,
    Extension(sessions): Extension<Sessions>,
    Path((run_id, id)): Path<(String, String)>,
    Json(req): Json<CommitTransferRequest>,
) -> ApiResult<Json<TransferCommit>> {
    person(&auth)?;
    let held = sessions.find(&state, &auth, &run_id, &id).await?;
    let data_dir = state.config.data_dir.clone();
    let reserve = sessions.limits.reserve;
    let done = locked(held.open, held.expires, move |open| {
        let (session, accepted) = current(open, &req.manifest_id)?;
        if crate::migration::executor::free_bytes(&data_dir)
            .is_none_or(|free| free < accepted.bytes.saturating_add(reserve))
        {
            return Err(ApiError::Unavailable(
                "there is not enough free disk to assemble this transfer".into(),
            ));
        }
        session.commit(&accepted.id).map_err(|e| {
            redact(
                e,
                "cannot assemble the tree: chunks are missing or corrupt, or this server \
                 cannot keep the files' ownership or permissions",
            )
        })?;
        Ok(TransferCommit {
            manifest_id: accepted.id,
            files: accepted.files,
            bytes: accepted.bytes,
        })
    })
    .await?;
    auth.audit(
        &state,
        "migration.transfer.commit",
        Some(&run_id),
        Some(&done.manifest_id),
    )
    .await?;
    Ok(Json(done))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use hoplet_client::{Client, ClientError, ClientOptions};
    use hoplet_migrate::transfer::{read_chunk, scan};

    use super::*;
    use crate::state::test_support::{TOKEN, serve, test_state};

    const LIMITS: Limits = Limits {
        ttl: Duration::from_secs(60),
        sessions: 4,
        quota: 8 << 20,
        reserve: 0,
    };

    #[tokio::test]
    async fn queued_operations_cannot_start_after_close_or_expiry() {
        for (closed, ttl) in [(true, Duration::from_secs(60)), (false, Duration::ZERO)] {
            let open = Arc::new(Mutex::new(Open {
                closed,
                session: None,
                accepted: None,
            }));
            let result = locked(open, Instant::now() + ttl, |_| Ok(())).await;
            assert!(matches!(result, Err(ApiError::NotFound(_))));
        }
    }

    fn client(base: &str, token: &str) -> Client {
        let mut options = ClientOptions::new(base);
        options.token = Some(token.into());
        Client::build(options).unwrap()
    }

    async fn token(state: &AppState, user: &str, role: &str, kind: &str) -> String {
        let token = format!("hoplet_{user}_{role}_{kind}");
        sqlx::query(
            "INSERT OR IGNORE INTO users (id, email, name, password_hash)
             VALUES (?1, ?1 || '@example.test', ?1, 'unused')",
        )
        .bind(user)
        .execute(&state.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT OR IGNORE INTO memberships (org_id, user_id, role) VALUES ('org', ?, ?)",
        )
        .bind(user)
        .bind(role)
        .execute(&state.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES (?1, 'org', ?2, ?1, ?3, 'hoplet_test', ?4, ?5)",
        )
        .bind(&token)
        .bind(user)
        .bind(crate::crypto::hash_token(&token))
        .bind(role)
        .bind(kind)
        .execute(&state.db)
        .await
        .unwrap();
        token
    }

    async fn lab(limits: Limits) -> (tempfile::TempDir, AppState, String) {
        let (dir, state, _) = test_state().await;
        sqlx::raw_sql(
            "INSERT INTO migration_runs
                 (id, org_id, name, source_instance, create_key, state, created_by,
                  created_at, updated_at)
             VALUES ('run', 'org', 'Move', 'source', 'key', 'planned', 'owner', 'now', 'now');
             INSERT INTO migration_targets (run_id, project_id, revision)
             VALUES ('run', 'project', 0);",
        )
        .execute(&state.db)
        .await
        .unwrap();
        let (base, _) = serve(router_with(limits).with_state(state.clone())).await;
        (dir, state, base)
    }

    /// A source tree owned by this user, so the commit can keep its ownership.
    fn source() -> (
        tempfile::TempDir,
        hoplet_migrate::transfer::Manifest,
        TransferManifest,
    ) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), "data").unwrap();
        let scanned = scan(dir.path(), &[]).unwrap();
        let wire: TransferManifest =
            serde_json::from_value(serde_json::to_value(&scanned).unwrap()).unwrap();
        assert_eq!(convert(wire.clone()), scanned);
        (dir, scanned, wire)
    }

    fn status(error: ClientError) -> String {
        error.to_string()
    }

    #[tokio::test]
    async fn uploads_verified_chunks_and_commits_to_private_staging() {
        let (dir, _state, base) = lab(LIMITS).await;
        let (files, scanned, wire) = source();
        let owner = client(&base, TOKEN);
        let session = owner
            .create_transfer("run", "project", "data")
            .await
            .unwrap();
        let begun = owner
            .transfer_manifest("run", &session.id, &wire)
            .await
            .unwrap();
        assert_eq!(begun.manifest_id, scanned.id().unwrap());
        let id = begun.manifest_id.as_str();
        let hash = begun.missing[0].as_str();

        let early = owner.commit_transfer("run", &session.id, id).await;
        assert!(status(early.unwrap_err()).starts_with("cannot assemble"));
        let bad = owner
            .transfer_chunk("run", &session.id, id, hash, b"DATA".to_vec())
            .await;
        assert!(status(bad.unwrap_err()).contains("failed verification"));
        let large = vec![0; TRANSFER_CHUNK_BYTES + 1];
        assert!(
            owner
                .transfer_chunk("run", &session.id, id, hash, large)
                .await
                .is_err()
        );

        // A new session takes over and resumes from the same staging directory.
        let data = read_chunk(files.path(), &scanned, "a", 0).unwrap();
        owner
            .transfer_chunk("run", &session.id, id, hash, data)
            .await
            .unwrap();
        let next = owner
            .create_transfer("run", "project", "data")
            .await
            .unwrap();
        assert!(
            owner
                .transfer_missing("run", &session.id, id)
                .await
                .is_err()
        );
        assert!(owner.commit_transfer("run", &next.id, id).await.is_err());
        let resumed = owner
            .transfer_manifest("run", &next.id, &wire)
            .await
            .unwrap();
        assert!(resumed.missing.is_empty());
        let done = owner.commit_transfer("run", &next.id, id).await.unwrap();
        assert_eq!((done.files, done.bytes), (1, 4));

        let staging = dir.path().join("migration-staging");
        assert_eq!(std::fs::metadata(&staging).unwrap().mode() & 0o777, 0o700);
        let target = std::fs::read_dir(&staging)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.is_dir())
            .unwrap();
        assert_eq!(std::fs::read(target.join("tree/a")).unwrap(), b"data");
        assert_eq!(std::fs::read(files.path().join("a")).unwrap(), b"data");
        // Another tree of the same project has its own session and directory.
        let other = owner
            .create_transfer("run", "project", "uploads")
            .await
            .unwrap();
        owner
            .transfer_manifest("run", &other.id, &wire)
            .await
            .unwrap();
        assert!(owner.transfer_missing("run", &next.id, id).await.is_ok());
        let trees = std::fs::read_dir(&staging)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir())
            .count();
        assert_eq!(trees, 2);
        owner.close_transfer("run", &next.id).await.unwrap();
        assert!(owner.transfer_missing("run", &next.id, id).await.is_err());
    }

    #[tokio::test]
    async fn only_the_creating_owner_and_credential_may_use_a_session() {
        let (_dir, state, base) = lab(LIMITS).await;
        let (_files, _, wire) = source();
        let owner = client(&base, TOKEN);
        for (user, role, kind) in [("admin", "admin", "device"), ("owner", "owner", "api")] {
            let other = client(&base, &token(&state, user, role, kind).await);
            assert!(
                other
                    .create_transfer("run", "project", "data")
                    .await
                    .is_err()
            );
        }
        assert!(owner.create_transfer("run", "nope", "data").await.is_err());
        assert!(
            owner
                .create_transfer("nope", "project", "data")
                .await
                .is_err()
        );
        let session = owner
            .create_transfer("run", "project", "data")
            .await
            .unwrap();

        let second = client(&base, &token(&state, "second", "owner", "device").await);
        let device = client(&base, &token(&state, "owner", "owner", "device").await);
        for other in [&second, &device] {
            let refused = other.transfer_manifest("run", &session.id, &wire).await;
            assert!(
                matches!(refused, Err(ClientError::NotFound(_))),
                "{refused:?}"
            );
        }
        let taken = second.create_transfer("run", "project", "data").await;
        assert!(matches!(taken, Err(ClientError::Conflict(_))), "{taken:?}");

        sqlx::query("UPDATE migration_runs SET state = 'cancelled'")
            .execute(&state.db)
            .await
            .unwrap();
        assert!(
            owner
                .transfer_manifest("run", &session.id, &wire)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn expiry_limits_and_refusals_do_not_leak_paths() {
        let (dir, _state, base) = lab(LIMITS).await;
        let (_files, _, wire) = source();
        let owner = client(&base, TOKEN);
        let session = owner
            .create_transfer("run", "project", "data")
            .await
            .unwrap();

        let mut unsafe_path = wire.clone();
        unsafe_path.entries[1].path = "../escape".into();
        let mut huge = wire.clone();
        huge.entries[1].kind = TransferKind::File {
            size: LIMITS.quota + 1,
            chunks: Vec::new(),
        };
        for manifest in [unsafe_path, huge] {
            let message = status(
                owner
                    .transfer_manifest("run", &session.id, &manifest)
                    .await
                    .unwrap_err(),
            );
            assert!(!message.contains(dir.path().to_str().unwrap()), "{message}");
            assert!(!message.contains("escape"), "{message}");
        }

        // A staging directory that others can read is refused, without its path.
        let staging = dir.path().join("migration-staging");
        std::fs::set_permissions(&staging, PermissionsExt::from_mode(0o755)).unwrap();
        let next = owner
            .create_transfer("run", "project", "data")
            .await
            .unwrap();
        let message = status(
            owner
                .transfer_manifest("run", &next.id, &wire)
                .await
                .unwrap_err(),
        );
        assert_eq!(message, "staging for this target is busy or unusable");

        let (_dir, _state, base) = lab(Limits {
            ttl: Duration::ZERO,
            ..LIMITS
        })
        .await;
        let owner = client(&base, TOKEN);
        let session = owner
            .create_transfer("run", "project", "data")
            .await
            .unwrap();
        let expired = owner.transfer_manifest("run", &session.id, &wire).await;
        assert!(
            matches!(expired, Err(ClientError::NotFound(_))),
            "{expired:?}"
        );
    }
}
