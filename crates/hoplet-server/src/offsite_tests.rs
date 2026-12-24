//! Off-site copies against a small in-memory S3 server that can be told to misbehave.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use hoplet_api::{Backup, ConnectBackupStorageRequest, DatabaseEngine, OffsiteStatus};

use crate::{
    backups,
    data_safety_tests::{Engine, schedule, server},
    offsite,
    state::{AppState, Config},
};

#[derive(Default)]
struct Bucket {
    objects: BTreeMap<String, Vec<u8>>,
    uploads: BTreeMap<String, BTreeMap<u16, Vec<u8>>>,
    aborted: usize,
    /// Answer every request like this.
    down: Option<(u16, &'static str)>,
    /// Refuse the next so many requests with 503.
    flaky: usize,
    deny_delete: bool,
    /// Cut the next so many downloads off after this many bytes.
    cut_downloads: (usize, usize),
}

type Fake = Arc<Mutex<Bucket>>;

fn error(status: u16, code: &str) -> Response {
    (
        StatusCode::from_u16(status).unwrap(),
        format!("<Error><Code>{code}</Code></Error>"),
    )
        .into_response()
}

const NS: &str = r#"xmlns="http://s3.amazonaws.com/doc/2006-03-01/""#;

async fn handle(
    State(fake): State<Fake>,
    method: Method,
    Path(path): Path<String>,
    Query(q): Query<BTreeMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut b = fake.lock().unwrap();
    if let Some((status, code)) = b.down {
        return error(status, code);
    }
    if b.flaky > 0 {
        b.flaky -= 1;
        return error(503, "SlowDown");
    }
    let key = path
        .strip_prefix("bucket")
        .unwrap()
        .trim_start_matches('/')
        .to_owned();
    match (method, q.get("uploadId")) {
        (Method::POST, None) => {
            let id = format!("up{}", b.uploads.len() + b.aborted);
            b.uploads.insert(id.clone(), BTreeMap::new());
            format!("<InitiateMultipartUploadResult {NS}><UploadId>{id}</UploadId></InitiateMultipartUploadResult>").into_response()
        }
        (Method::PUT, Some(id)) => {
            let n: u16 = q["partNumber"].parse().unwrap();
            b.uploads.get_mut(id).unwrap().insert(n, body.to_vec());
            ([(header::ETAG, format!("\"e{n}\""))], "").into_response()
        }
        (Method::POST, Some(id)) => {
            let parts = b.uploads.remove(id).unwrap();
            assert!(parts.values().rev().skip(1).all(|p| p.len() >= 5 << 20));
            b.objects
                .insert(key, parts.into_values().flatten().collect());
            format!(
                "<CompleteMultipartUploadResult {NS}><ETag>x</ETag></CompleteMultipartUploadResult>"
            )
            .into_response()
        }
        (Method::DELETE, Some(id)) => {
            b.uploads.remove(id);
            b.aborted += 1;
            StatusCode::NO_CONTENT.into_response()
        }
        (Method::PUT, None) => {
            b.objects.insert(key, body.to_vec());
            StatusCode::OK.into_response()
        }
        (Method::DELETE, None) => {
            if b.deny_delete {
                return error(403, "AccessDenied");
            }
            b.objects.remove(&key);
            StatusCode::NO_CONTENT.into_response()
        }
        (Method::GET, None) if q.contains_key("list-type") => {
            // Two per page, to exercise paging.
            let after = q.get("continuation-token").cloned().unwrap_or_default();
            let prefix = q.get("prefix").cloned().unwrap_or_default();
            let all: Vec<_> = b
                .objects
                .iter()
                .filter(|(k, _)| k.starts_with(&prefix) && **k > after)
                .collect();
            let page: String = all
                .iter()
                .take(2)
                .map(|(k, v)| {
                    format!(
                        "<Contents><Key>{k}</Key><Size>{}</Size></Contents>",
                        v.len()
                    )
                })
                .collect();
            let more = if all.len() > 2 {
                format!(
                    "<IsTruncated>true</IsTruncated><NextContinuationToken>{}</NextContinuationToken>",
                    all[1].0
                )
            } else {
                "<IsTruncated>false</IsTruncated>".into()
            };
            format!("<ListBucketResult {NS}>{page}{more}</ListBucketResult>").into_response()
        }
        _ => {
            let Some(object) = b.objects.get(&key).cloned() else {
                return error(404, "NoSuchKey");
            };
            let from: usize = headers
                .get(header::RANGE)
                .and_then(|v| {
                    v.to_str()
                        .ok()?
                        .strip_prefix("bytes=")?
                        .strip_suffix('-')?
                        .parse()
                        .ok()
                })
                .unwrap_or(0);
            let status = if from > 0 {
                StatusCode::PARTIAL_CONTENT
            } else {
                StatusCode::OK
            };
            let rest = object[from..].to_vec();
            let (times, at) = b.cut_downloads;
            if times > 0 && rest.len() > at {
                b.cut_downloads.0 -= 1;
                let chunks: Vec<std::io::Result<Bytes>> = vec![
                    Ok(rest[..at].to_vec().into()),
                    Err(std::io::Error::other("cut")),
                ];
                let body = axum::body::Body::from_stream(futures_util::stream::iter(chunks));
                return (
                    status,
                    [(header::CONTENT_LENGTH, rest.len().to_string())],
                    body,
                )
                    .into_response();
            }
            (status, rest).into_response()
        }
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    state: AppState,
    engine: Arc<Mutex<Engine>>,
    fake: Fake,
    endpoint: String,
}

impl Rig {
    /// A server with a database, next to `fake`.
    async fn beside(fake: Fake, endpoint: String) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (mut state, engine) = server(dir.path()).await;
        state.config = Arc::new(Config {
            allow_local_storage: true,
            ..(*state.config).clone()
        });
        schedule(&state, "daily", 1).await;
        Self {
            _dir: dir,
            state,
            engine,
            fake,
            endpoint,
        }
    }

    async fn new() -> Self {
        let fake = Fake::default();
        let app = axum::Router::new()
            .route("/{*path}", axum::routing::any(handle))
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self::beside(fake, endpoint).await
    }

    fn request(&self, prefix: &str, key: Option<&str>) -> ConnectBackupStorageRequest {
        ConnectBackupStorageRequest {
            endpoint: self.endpoint.clone(),
            bucket: "bucket".into(),
            region: None,
            prefix: Some(prefix.into()),
            access_key_id: "AKIAEXAMPLE".into(),
            secret_access_key: "secret".into(),
            recovery_key: key.map(Into::into),
        }
    }

    async fn connect(&self) -> String {
        offsite::connect(&self.state, "org1", &self.request("", None))
            .await
            .unwrap()
            .recovery_key
    }

    async fn backup(&self) -> String {
        let id = backups::begin(&self.state, "org1", "db1", false)
            .await
            .unwrap()
            .unwrap();
        backups::run(self.state.clone(), id.clone(), "db1".into()).await;
        id
    }

    async fn sync(&self) {
        offsite::run_once(&self.state).await.unwrap();
    }

    async fn offsite(&self, id: &str) -> Option<String> {
        sqlx::query_scalar("SELECT offsite_status FROM backups WHERE id = ?")
            .bind(id)
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    async fn path(&self, id: &str) -> PathBuf {
        let p: String = sqlx::query_scalar("SELECT path FROM backups WHERE id = ?")
            .bind(id)
            .fetch_one(&self.state.db)
            .await
            .unwrap();
        p.into()
    }

    async fn storage(&self) -> hoplet_api::BackupStorage {
        offsite::status(&self.state, "org1")
            .await
            .unwrap()
            .storage
            .unwrap()
    }

    async fn retry_now(&self) {
        sqlx::query("UPDATE backup_storage SET next_attempt_at = NULL")
            .execute(&self.state.db)
            .await
            .unwrap();
        self.sync().await;
    }

    fn copies(&self) -> Vec<String> {
        let b = self.fake.lock().unwrap();
        b.objects
            .keys()
            .filter(|k| k.contains("databases/"))
            .cloned()
            .collect()
    }

    async fn delete(&self, id: &str) {
        let mut tx = self.state.db.begin().await.unwrap();
        offsite::forget(&mut tx, id).await.unwrap();
        sqlx::query("DELETE FROM backups WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn import(&self, key: &str) -> String {
        offsite::check_import(&self.state, "org1", key, DatabaseEngine::Postgres)
            .await
            .unwrap();
        let id = backups::begin(&self.state, "org1", "db1", false)
            .await
            .unwrap()
            .unwrap();
        offsite::import(
            self.state.clone(),
            "org1".into(),
            id.clone(),
            "db1".into(),
            key.into(),
        )
        .await;
        id
    }
}

#[tokio::test]
async fn a_new_server_recovers_a_backup_with_only_the_bucket_and_the_key() {
    let old = Rig::new().await;
    let before = old.backup().await;
    let recovery = old.connect().await;
    let after = old.backup().await;
    old.sync().await;
    for id in [&before, &after] {
        assert_eq!(old.offsite(id).await.as_deref(), Some("stored"));
    }
    assert_eq!(old.copies().len(), 2);
    assert!(old.copies()[0].starts_with("databases/alpha/main/postgres/"));
    assert!(
        old.fake
            .lock()
            .unwrap()
            .objects
            .values()
            .all(|o| !o.windows(4).any(|w| w == b"dump")),
        "nothing readable leaves the server"
    );

    let new = Rig::beside(old.fake.clone(), old.endpoint.clone()).await;
    let err = offsite::connect(&new.state, "org1", &new.request("", None))
        .await
        .err()
        .unwrap();
    assert!(err.to_string().contains("recovery key"), "{err}");
    let wrong = crate::crypto::RecoveryKey::generate().reveal();
    assert!(
        offsite::connect(&new.state, "org1", &new.request("", Some(&wrong)))
            .await
            .is_err()
    );
    let connected = offsite::connect(&new.state, "org1", &new.request("", Some(&recovery)))
        .await
        .unwrap();
    assert!(!connected.recovery_key_is_new);

    let copies = offsite::list(&new.state, "org1").await.unwrap();
    assert_eq!(copies.len(), 2);
    assert!(copies.iter().all(|c| !c.known && c.size_bytes == 4));
    let copy = copies.iter().find(|c| c.backup_id == after).unwrap();
    let id = new.import(&copy.key).await;
    let path = new.path(&id).await;
    offsite::ensure_local(&new.state, &id, &path).await.unwrap();
    backups::restore(&new.state, "db1", &path).await.unwrap();
    assert_eq!(
        new.engine.lock().unwrap().restored.as_deref(),
        Some(&b"dump"[..])
    );

    // The object belongs to the old server, so deleting the import leaves it.
    new.delete(&id).await;
    new.sync().await;
    assert_eq!(new.copies().len(), 2);
    let original: Option<String> =
        sqlx::query_scalar("SELECT original_created_at FROM backups WHERE id = ?")
            .bind(&id)
            .fetch_optional(&new.state.db)
            .await
            .unwrap()
            .flatten();
    assert_eq!(original, None);
}

#[tokio::test]
async fn an_outage_backs_off_once_and_never_fails_a_backup() {
    let rig = Rig::new().await;
    rig.connect().await;
    rig.fake.lock().unwrap().down = Some((403, "AccessDenied"));
    let ids = [rig.backup().await, rig.backup().await];
    rig.sync().await;
    rig.sync().await; // Not due yet.
    let s = rig.storage().await;
    assert_eq!((s.pending, s.stored, s.failed), (2, 0, 0));
    assert!(s.last_error.unwrap().contains("denied"));
    assert!(s.failing_since.is_some() && s.next_attempt_at.is_some());
    let failures: i64 = sqlx::query_scalar("SELECT failures FROM backup_storage")
        .fetch_one(&rig.state.db)
        .await
        .unwrap();
    assert_eq!(failures, 1, "one outage is one failure, and it waits");
    let ok: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM backups WHERE status = 'ok'")
        .fetch_one(&rig.state.db)
        .await
        .unwrap();
    assert_eq!(ok, 2);
    assert!(!offsite::check(&rig.state, "org1").await.unwrap().ok);

    rig.fake.lock().unwrap().down = None;
    rig.retry_now().await;
    let s = rig.storage().await;
    assert_eq!((s.pending, s.stored), (0, 2));
    assert!(s.last_error.is_none() && s.failing_since.is_none());
    assert_eq!(rig.offsite(&ids[0]).await.as_deref(), Some("stored"));
}

#[tokio::test]
async fn short_hiccups_are_retried_within_the_request() {
    let rig = Rig::new().await;
    rig.connect().await;
    let id = rig.backup().await;
    rig.fake.lock().unwrap().flaky = 2;
    rig.sync().await;
    assert_eq!(rig.offsite(&id).await.as_deref(), Some("stored"));
    assert!(rig.storage().await.last_error.is_none());
}

#[tokio::test]
async fn missing_and_damaged_files_are_restored_from_the_copy() {
    let rig = Rig::new().await;
    rig.connect().await;
    let id = rig.backup().await;
    let path = rig.path(&id).await;
    // Without a copy, a damaged file is an error and nothing reaches the engine.
    let good = std::fs::read(&path).unwrap();
    std::fs::write(&path, &good[..good.len() - 3]).unwrap();
    assert!(offsite::ensure_local(&rig.state, &id, &path).await.is_err());
    std::fs::write(&path, &good).unwrap();
    rig.sync().await;

    std::fs::write(&path, &good[..good.len() - 3]).unwrap();
    offsite::ensure_local(&rig.state, &id, &path).await.unwrap();
    backups::verify(&rig.state.vault, &path).await.unwrap();
    std::fs::remove_file(&path).unwrap();
    offsite::ensure_local(&rig.state, &id, &path).await.unwrap();
    backups::verify(&rig.state.vault, &path).await.unwrap();

    // A tampered copy is refused and leaves no file behind.
    std::fs::remove_file(&path).unwrap();
    let key = rig.copies()[0].clone();
    *rig.fake
        .lock()
        .unwrap()
        .objects
        .get_mut(&key)
        .unwrap()
        .last_mut()
        .unwrap() ^= 1;
    assert!(offsite::ensure_local(&rig.state, &id, &path).await.is_err());
    assert!(!path.exists());
    assert_eq!(
        std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
        0
    );
}

#[tokio::test]
async fn a_damaged_local_file_is_never_uploaded() {
    let rig = Rig::new().await;
    rig.connect().await;
    let (bad, good) = (rig.backup().await, rig.backup().await);
    let path = rig.path(&bad).await;
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    rig.sync().await;
    assert_eq!(rig.offsite(&bad).await.as_deref(), Some("failed"));
    assert_eq!(
        rig.offsite(&good).await.as_deref(),
        Some("stored"),
        "others go on"
    );
    assert_eq!(rig.copies().len(), 1);
    assert!(
        rig.storage().await.last_error.is_none(),
        "storage is not to blame"
    );
}

#[tokio::test]
async fn deletes_wait_for_storage_and_respect_append_only_buckets() {
    let rig = Rig::new().await;
    rig.connect().await;
    let first = rig.backup().await;
    rig.sync().await;
    rig.fake.lock().unwrap().down = Some((403, "InvalidAccessKeyId"));
    rig.delete(&first).await;
    rig.sync().await;
    assert_eq!(rig.copies().len(), 1);
    rig.fake.lock().unwrap().down = None;
    rig.retry_now().await;
    assert_eq!(rig.copies().len(), 0);

    let second = rig.backup().await;
    rig.sync().await;
    rig.fake.lock().unwrap().deny_delete = true;
    rig.delete(&second).await;
    rig.sync().await;
    let s = rig.storage().await;
    assert!(!s.can_delete && s.last_error.is_none());
    assert_eq!(rig.copies().len(), 1);
}

#[tokio::test]
async fn deleting_a_database_keeps_its_copies_until_told_otherwise() {
    let rig = Rig::new().await;
    rig.connect().await;
    rig.backup().await;
    rig.sync().await;
    let key = rig.copies()[0].clone();
    assert!(
        offsite::delete_copy(&rig.state, "org1", &key)
            .await
            .is_err(),
        "still listed"
    );
    sqlx::query("DELETE FROM databases")
        .execute(&rig.state.db)
        .await
        .unwrap();
    rig.sync().await;
    assert_eq!(rig.copies().len(), 1);
    assert!(
        offsite::delete_copy(&rig.state, "org1", "hoplet-backups.json")
            .await
            .is_err()
    );
    offsite::delete_copy(&rig.state, "org1", &key)
        .await
        .unwrap();
    assert!(rig.copies().is_empty());
}

#[tokio::test]
async fn moving_copies_everything_again_and_coming_back_does_not() {
    let rig = Rig::new().await;
    let key = rig.connect().await;
    let id = rig.backup().await;
    rig.sync().await;
    // Same place, new credentials: nothing to redo.
    rig.connect().await;
    assert_eq!(rig.offsite(&id).await.as_deref(), Some("stored"));
    // Another folder keeps the recovery key and starts over.
    let moved = offsite::connect(&rig.state, "org1", &rig.request("/prod/", None))
        .await
        .unwrap();
    assert_eq!(
        (moved.storage.prefix.as_str(), moved.recovery_key),
        ("prod/", key.clone())
    );
    assert_eq!(rig.offsite(&id).await, None);
    rig.sync().await;
    assert_eq!(rig.copies().len(), 2);
    assert!(offsite::disconnect(&rig.state, "org1").await.unwrap());
    assert!(!offsite::status(&rig.state, "org1").await.unwrap().connected);
    offsite::connect(&rig.state, "org1", &rig.request("", Some(&key)))
        .await
        .unwrap();
    assert_eq!(
        rig.offsite(&id).await.as_deref(),
        Some("stored"),
        "found again"
    );
}

#[tokio::test]
async fn large_backups_go_up_in_parts_and_come_back_over_a_bad_connection() {
    let rig = Rig::new().await;
    rig.connect().await;
    let id = rig.backup().await;
    let path = rig.path(&id).await;
    // An unencrypted dump from an old version, large enough for several parts.
    let plain: Vec<u8> = (0..18 << 20).map(|i: u32| (i % 251) as u8).collect();
    std::fs::write(&path, &plain).unwrap();
    sqlx::query("UPDATE backups SET size_bytes = ?")
        .bind(plain.len() as i64)
        .execute(&rig.state.db)
        .await
        .unwrap();
    rig.sync().await;
    assert_eq!(rig.offsite(&id).await.as_deref(), Some("stored"));
    assert!(rig.fake.lock().unwrap().uploads.is_empty());

    std::fs::remove_file(&path).unwrap();
    rig.fake.lock().unwrap().cut_downloads = (2, 5 << 20);
    offsite::ensure_local(&rig.state, &id, &path).await.unwrap();
    assert_eq!(rig.fake.lock().unwrap().cut_downloads.0, 0);
    let mut back = Vec::new();
    let mut reader = backups::open_decrypted(rig.state.vault.clone(), &path)
        .await
        .unwrap();
    tokio::io::AsyncReadExt::read_to_end(&mut reader, &mut back)
        .await
        .unwrap();
    assert!(back == plain);
}

#[tokio::test]
async fn an_upload_cut_off_by_a_restart_is_aborted_and_done_again() {
    let rig = Rig::new().await;
    rig.connect().await;
    let id = rig.backup().await;
    sqlx::query("UPDATE backups SET offsite_status = 'uploading', offsite_key = 'k', offsite_upload_id = 'up9'")
        .execute(&rig.state.db)
        .await
        .unwrap();
    let worker = tokio::spawn(offsite::worker(rig.state.clone()));
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while rig.offsite(&id).await.as_deref() != Some("stored") {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    assert_eq!(rig.fake.lock().unwrap().aborted, 1);
}

#[tokio::test]
async fn the_api_shows_state_and_guards_secrets() {
    let rig = Rig::new().await;
    let id = rig.backup().await;
    sqlx::raw_sql(
        "INSERT INTO users (id, email, name, password_hash) VALUES ('u', 'u@example.test', 'U', 'x');
         INSERT INTO memberships (org_id, user_id, role) VALUES ('org1', 'u', 'owner');",
    )
    .execute(&rig.state.db)
    .await
    .unwrap();
    for (token, kind) in [("hoplet_device", "device"), ("hoplet_api", "api")] {
        sqlx::query("INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind) VALUES (?, 'org1', 'u', 't', ?, ?, 'owner', ?)")
            .bind(kind).bind(crate::crypto::hash_token(token)).bind(token).bind(kind)
            .execute(&rig.state.db).await.unwrap();
    }
    let (base, _srv) =
        crate::state::test_support::serve(crate::routes::app(rig.state.clone())).await;
    let http = reqwest::Client::new();
    let url = format!("{base}/api/v1/backup-storage");
    let list = || async {
        let res = http
            .get(format!("{base}/api/v1/databases/db1/backups"))
            .bearer_auth("hoplet_api")
            .send()
            .await
            .unwrap();
        res.json::<Vec<Backup>>().await.unwrap()
    };
    assert!(
        list().await[0].offsite.is_none(),
        "nothing to report without storage"
    );

    let body = rig.request("", None);
    let res = http
        .put(&url)
        .bearer_auth("hoplet_api")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        403,
        "agents and API tokens cannot connect storage"
    );
    let res = http
        .put(&url)
        .bearer_auth("hoplet_device")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(
        list().await[0].offsite.as_ref().unwrap().status,
        OffsiteStatus::Pending
    );
    rig.sync().await;
    assert_eq!(
        list().await[0].offsite.as_ref().unwrap().status,
        OffsiteStatus::Stored
    );

    let text = http
        .get(&url)
        .bearer_auth("hoplet_api")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        !text.contains("secret") && !text.contains("hoplet_rk_") && !text.contains("AKIAEXAMPLE"),
        "{text}"
    );
    let key = format!("{url}/recovery-key");
    assert_eq!(
        http.post(&key)
            .bearer_auth("hoplet_api")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        http.post(&key)
            .bearer_auth("hoplet_device")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );

    // Download and restore both survive losing the local file.
    std::fs::remove_file(rig.path(&id).await).unwrap();
    let res = http
        .get(format!("{base}/api/v1/backups/{id}/download"))
        .bearer_auth("hoplet_api")
        .send()
        .await
        .unwrap();
    assert_eq!(res.bytes().await.unwrap(), "dump");
    let res = http
        .post(format!("{base}/api/v1/backups/{id}/restore"))
        .bearer_auth("hoplet_api")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    assert_eq!(
        rig.engine.lock().unwrap().restored.as_deref(),
        Some(&b"dump"[..])
    );

    let res = http
        .delete(format!("{base}/api/v1/backups/{id}"))
        .bearer_auth("hoplet_api")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    rig.sync().await;
    assert!(rig.copies().is_empty());
}
