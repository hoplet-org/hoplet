//! Import of an external PostgreSQL custom-format dump into a new managed
//! database. The dump is untrusted SQL, so it only ever runs inside that new
//! database's container, as a role that is not a superuser: it cannot run
//! programs, read files or create untrusted extensions. That role is also what
//! apps get, so functions and triggers from the dump never gain more later.
//!
//! The upload is checked and kept encrypted on disk before anything is created.
//! While the database is being made its row holds `busy_op = 'importing'`,
//! which blocks start, stop, backup and delete. A failure or a restart removes
//! the row, container and volume.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result};
use axum::body::Body;
use futures_util::StreamExt;
use hoplet_api::{DatabaseEngine, DatabaseImportValidation};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::{
    backups, databases,
    error::{ApiError, ApiResult},
    routes::auth::slugify,
    runtime::{ByteReader, ExecOutcome},
    state::{AppState, new_id, now},
};

/// The role the official image creates as superuser. Nothing logs in as it
/// after the import, and no app is given its password.
const BOOTSTRAP: &str = "hoplet_bootstrap";
/// Largest dump accepted.
const MAX_DUMP_BYTES: u64 = 20 * 1024 * 1024 * 1024;
/// Free space is checked again each time this much arrives.
const DISK_CHECK_BYTES: u64 = 256 * 1024 * 1024;
const RESTORE_TIMEOUT: Duration = Duration::from_secs(6 * 3600);

/// The database an import will create.
pub struct Target {
    pub slug: String,
    version: &'static str,
    /// Both the app's role and the database name.
    ident: String,
}

impl Target {
    pub fn new(name: &str, version: Option<&str>) -> ApiResult<Self> {
        let spec = databases::engine_spec(DatabaseEngine::Postgres);
        let version = match version {
            None => spec.versions[0],
            Some(v) => spec
                .versions
                .iter()
                .copied()
                .find(|offered| *offered == v)
                .ok_or_else(|| {
                    ApiError::validation(format!(
                        "PostgreSQL {v} is not offered. Choose one of: {}",
                        spec.versions.join(", ")
                    ))
                })?,
        };
        let slug = slugify(name);
        let (ident, _) = databases::identifiers(DatabaseEngine::Postgres, &slug);
        if ident.starts_with("pg_")
            || [BOOTSTRAP, "public", "none", "template0", "template1"].contains(&ident.as_str())
        {
            return Err(ApiError::validation(format!(
                "PostgreSQL reserves the name {ident}. Choose another name"
            )));
        }
        Ok(Self {
            slug,
            version,
            ident,
        })
    }
}

/// An uploaded dump on disk, removed when dropped.
pub struct Spool(PathBuf);

impl Drop for Spool {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.0)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %self.0.display(), error = %e, "removing an uploaded dump");
        }
    }
}

fn spool_dir(state: &AppState) -> PathBuf {
    state.config.data_dir.join("imports")
}

async fn require_space(state: &AppState) -> ApiResult<()> {
    crate::deploy::ensure_disk_space(state)
        .await
        .map_err(|e| ApiError::Unavailable(format!("{e:#}")))
}

/// Stream the upload to an encrypted file, checking that it is a custom-format
/// dump and matches `sha256` when given.
pub async fn receive(state: &AppState, body: Body, sha256: Option<&str>) -> ApiResult<Spool> {
    require_space(state).await?;
    let dir = spool_dir(state);
    backups::create_private_dir(&dir).await?;
    let spool = Spool(dir.join(format!("{}.dump", new_id())));
    let mut file = backups::create_private_file(&spool.0).await?;

    let (mut pipe, reader) = tokio::io::duplex(crate::crypto::BACKUP_CHUNK_SIZE * 2);
    let vault = state.vault.clone();
    let encrypt = tokio::spawn(async move {
        backups::encrypt_into(&vault, reader, &mut file).await?;
        file.sync_all().await?;
        anyhow::Ok(())
    });

    let mut body = body.into_data_stream();
    let mut hash = Sha256::new();
    let mut header = Vec::with_capacity(6);
    let (mut total, mut checked) = (0u64, 0u64);
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|_| ApiError::validation("the upload was cut short"))?;
        total += chunk.len() as u64;
        if total > MAX_DUMP_BYTES {
            return Err(ApiError::validation(format!(
                "the dump is larger than {} GB",
                MAX_DUMP_BYTES >> 30
            )));
        }
        if total - checked >= DISK_CHECK_BYTES {
            checked = total;
            require_space(state).await?;
        }
        header.extend(chunk.iter().take(6 - header.len()));
        hash.update(&chunk);
        if pipe.write_all(&chunk).await.is_err() {
            break; // The writer failed; its error is reported below.
        }
    }
    drop(pipe);
    encrypt
        .await
        .context("saving the upload")?
        .context("saving the upload")?;
    // Magic, then format version 1.x.
    if !header.starts_with(b"PGDMP\x01") {
        return Err(ApiError::validation(
            "this is not a PostgreSQL custom-format dump. Make one with pg_dump --format=custom",
        ));
    }
    if let Some(expected) = sha256
        && !expected.eq_ignore_ascii_case(&hex::encode(hash.finalize()))
    {
        return Err(ApiError::validation(
            "the upload does not match its sha256. Upload it again",
        ));
    }
    Ok(spool)
}

/// Make the row for the new database. One statement, so it can never take an
/// existing name even if another request got there during the upload.
pub async fn claim(
    state: &AppState,
    org_id: &str,
    project_id: &str,
    name: &str,
    target: &Target,
) -> ApiResult<String> {
    let id = new_id();
    let password_enc = state.vault.encrypt(&databases::new_password())?;
    let inserted = sqlx::query(
        "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume, db_name,
                                username, password_enc, status, busy_op, created_at)
         SELECT ?1, ?2, ?3, ?4, ?5, 'postgres', ?6, ?7, ?8, ?9, ?10, 'creating', 'importing', ?11
          WHERE NOT EXISTS (SELECT 1 FROM databases WHERE project_id = ?3 AND (slug = ?5 OR name = ?4))
            AND NOT EXISTS (SELECT 1 FROM apps WHERE project_id = ?3 AND slug = ?5)",
    )
    .bind(&id)
    .bind(org_id)
    .bind(project_id)
    .bind(name)
    .bind(&target.slug)
    .bind(target.version)
    .bind(databases::volume_name(&id))
    .bind(&target.ident)
    .bind(BOOTSTRAP)
    .bind(password_enc)
    .bind(now())
    .execute(&state.db)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(ApiError::Conflict(format!(
            "this project already has an app or database called {name}. Choose another name"
        )));
    }
    Ok(id)
}

/// Start the claimed database, restore into it and check it. On any failure it
/// is removed again.
pub async fn run(
    state: &AppState,
    id: &str,
    target: &Target,
    spool: &Spool,
) -> ApiResult<DatabaseImportValidation> {
    let outcome = restore(state, id, target, &spool.0).await;
    if outcome.is_err() {
        discard(state, id).await;
    }
    outcome
}

/// Remove an unfinished import. If the engine will not, the locked row stays so
/// the next restart tries again.
pub async fn discard(state: &AppState, id: &str) {
    if let Err(e) = try_discard(state, id).await {
        tracing::error!(database = %id, error = %format!("{e:#}"), "could not remove an unfinished import");
        let _ = sqlx::query(
            "UPDATE databases SET status = 'failed',
                    error = 'The import failed and could not be cleaned up. Restart Hoplet to retry.'
              WHERE id = ? AND busy_op = 'importing'",
        )
        .bind(id)
        .execute(&state.db)
        .await;
    }
}

async fn try_discard(state: &AppState, id: &str) -> Result<()> {
    let volume: Option<String> =
        sqlx::query_scalar("SELECT volume FROM databases WHERE id = ? AND busy_op = 'importing'")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let Some(volume) = volume else {
        return Ok(());
    };
    databases::destroy(state, id, &volume).await?;
    sqlx::query("DELETE FROM databases WHERE id = ? AND busy_op = 'importing'")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Clear what a restart interrupted.
pub async fn recover(state: &AppState) -> Result<()> {
    if let Err(e) = tokio::fs::remove_dir_all(spool_dir(state)).await
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %e, "removing uploaded dumps");
    }
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM databases WHERE busy_op = 'importing'")
            .fetch_all(&state.db)
            .await?;
    for id in ids {
        discard(state, &id).await;
    }
    Ok(())
}

async fn exec(
    state: &AppState,
    container: &str,
    cmd: &[&str],
    env: Vec<String>,
    stdin: Option<ByteReader>,
) -> Result<(ExecOutcome, String)> {
    let (writer, mut reader) = tokio::io::duplex(4096);
    // Only the first 4 KB of output matter; the rest is drained.
    let read = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut head = Vec::new();
        (&mut reader).take(4096).read_to_end(&mut head).await?;
        tokio::io::copy(&mut reader, &mut tokio::io::sink()).await?;
        anyhow::Ok(String::from_utf8_lossy(&head).into_owned())
    });
    let cmd = cmd.iter().map(|p| (*p).to_owned()).collect();
    let outcome = state
        .runtime
        .exec(container, cmd, env, stdin, Box::pin(writer))
        .await?;
    Ok((outcome, read.await??))
}

/// The first error line, without the `DETAIL` and `CONTEXT` that quote rows.
fn reason(what: &str, outcome: &ExecOutcome) -> ApiError {
    let line = outcome
        .stderr
        .lines()
        .find(|l| l.contains("error:") || l.contains("ERROR:"))
        .unwrap_or("it gave no error message");
    let line: String = line.chars().take(300).collect();
    ApiError::validation(format!("{what} failed: {line}"))
}

async fn restore(
    state: &AppState,
    id: &str,
    target: &Target,
    dump: &Path,
) -> ApiResult<DatabaseImportValidation> {
    let (container, host_port) = databases::start(state, id)
        .await
        .map_err(|e| ApiError::Unavailable(format!("the new database did not start ({e:#})")))?;
    let ident = target.ident.as_str();
    let password = databases::new_password();

    // Over stdin so the password is never on a command line. `ident` is only
    // letters, digits and underscores.
    let sql = format!(
        "CREATE ROLE \"{ident}\" LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS \
         PASSWORD '{password}';\nALTER DATABASE \"{ident}\" OWNER TO \"{ident}\";\n"
    );
    let psql = [
        "psql",
        "-X",
        "-v",
        "ON_ERROR_STOP=1",
        "--username",
        BOOTSTRAP,
        "--dbname",
        "postgres",
    ];
    let (made, _) = exec(
        state,
        &container,
        &psql,
        Vec::new(),
        Some(Box::pin(std::io::Cursor::new(sql.into_bytes()))),
    )
    .await?;
    if !made.success() {
        return Err(reason("creating the app's role", &made));
    }

    // The official image trusts the local socket, so no password is needed.
    let pg_restore = [
        "pg_restore",
        "--username",
        ident,
        "--dbname",
        ident,
        "--single-transaction",
        "--no-owner",
        "--no-privileges",
        "--no-tablespaces",
        "--no-publications",
        "--no-subscriptions",
        "--no-security-labels",
    ];
    let reader = backups::open_decrypted(state.vault.clone(), dump).await?;
    let (restored, _) = tokio::time::timeout(
        RESTORE_TIMEOUT,
        exec(
            state,
            &container,
            &pg_restore,
            Vec::new(),
            Some(Box::pin(reader)),
        ),
    )
    .await
    .map_err(|_| ApiError::validation("the restore took too long"))??;
    if !restored.success() {
        return Err(reason("the restore", &restored));
    }

    // Log in over the network with the password, as an app will.
    let check = [
        "sh",
        "-c",
        r#"exec psql -X -A -t -v ON_ERROR_STOP=1 -h "$(hostname)" -U "$1" -d "$1" -c "
SELECT count(*) FILTER (WHERE c.relkind IN ('r', 'p')),
       count(*) FILTER (WHERE c.relkind IN ('i', 'I')),
       count(*) FILTER (WHERE c.relkind = 'S'),
       (SELECT count(*) FROM pg_catalog.pg_index WHERE NOT indisvalid)
         + (SELECT count(*) FROM pg_catalog.pg_roles WHERE rolname = current_user AND rolsuper)
  FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')""#,
        "sh",
        ident,
    ];
    let env = vec![format!("PGPASSWORD={password}")];
    let (login, output) = exec(state, &container, &check, env, None).await?;
    if !login.success() {
        return Err(reason("the app login check", &login));
    }
    let counts = output
        .trim()
        .split('|')
        .map(str::parse::<u64>)
        .collect::<std::result::Result<Vec<_>, _>>();
    let Ok(&[tables, indexes, sequences, 0]) = counts.as_deref() else {
        return Err(ApiError::validation(
            "the restored database failed its checks (an invalid index or unsafe role)",
        ));
    };

    let password_enc = state.vault.encrypt(&password)?;
    let saved = sqlx::query(
        "UPDATE databases SET status = 'running', busy_op = NULL, error = NULL, username = ?,
                password_enc = ?, container_id = ?, host_port = ?
          WHERE id = ? AND busy_op = 'importing'",
    )
    .bind(ident)
    .bind(password_enc)
    .bind(&container)
    .bind(i64::from(host_port))
    .bind(id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if saved == 0 {
        return Err(ApiError::Conflict("the import was removed".into()));
    }
    Ok(DatabaseImportValidation {
        tables,
        indexes,
        sequences,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use anyhow::{Result, bail};
    use reqwest::StatusCode;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use crate::{
        runtime::*,
        state::{AppState, test_support::*},
    };

    #[derive(Default)]
    struct Calls {
        /// `(argv, env, stdin)` of every exec.
        execs: Vec<(Vec<String>, Vec<String>, Vec<u8>)>,
        users: Vec<String>,
        removed_volumes: Vec<String>,
        restore_fails: bool,
        malformed_counts: bool,
    }

    struct Fake {
        calls: Arc<Mutex<Calls>>,
        port: u16,
    }

    #[async_trait::async_trait]
    impl Runtime for Fake {
        async fn info(&self) -> Result<EngineInfo> {
            bail!("unused")
        }
        async fn pull(&self, _: &str, _: &LogSink) -> Result<()> {
            Ok(())
        }
        async fn build(&self, _: BuildSpec, _: &LogSink) -> Result<()> {
            bail!("unused")
        }
        async fn build_plan(&self, _: PlanSpec, _: &LogSink) -> Result<()> {
            bail!("unused")
        }
        async fn run(&self, spec: &ContainerSpec) -> Result<Started> {
            let user = spec.env.iter().find(|e| e.0 == "POSTGRES_USER").unwrap();
            self.calls.lock().unwrap().users.push(user.1.clone());
            Ok(Started {
                id: "c1".into(),
                host_port: self.port,
            })
        }
        async fn state(&self, _: &str) -> Result<ContainerState> {
            Ok(ContainerState::Running)
        }
        async fn health(&self, _: &str) -> Result<Option<Health>> {
            Ok(None)
        }
        async fn start(&self, _: &str) -> Result<()> {
            Ok(())
        }
        async fn stop(&self, _: &str, _: u32) -> Result<()> {
            Ok(())
        }
        async fn remove(&self, _: &str) -> Result<()> {
            Ok(())
        }
        fn logs_with(&self, _: &str, _: LogOptions) -> LogStream {
            Box::pin(futures_util::stream::empty())
        }
        async fn list_by_label(&self, _: &str, _: &str) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
        async fn remove_volume(&self, name: &str) -> Result<()> {
            self.calls.lock().unwrap().removed_volumes.push(name.into());
            Ok(())
        }
        async fn remove_network(&self, _: &str) -> Result<()> {
            Ok(())
        }
        async fn shell(&self, _: &str, _: u16, _: u16) -> Result<Shell> {
            bail!("unused")
        }
        async fn image_id(&self, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
        async fn usage(&self, _: &str) -> Result<Option<Usage>> {
            Ok(None)
        }
        async fn resize_shell(&self, _: &str, _: u16, _: u16) -> Result<()> {
            Ok(())
        }
        async fn exec(
            &self,
            _: &str,
            cmd: Vec<String>,
            env: Vec<String>,
            stdin: Option<ByteReader>,
            mut stdout: ByteWriter,
        ) -> Result<ExecOutcome> {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut input = Vec::new();
            if let Some(mut stdin) = stdin {
                stdin.read_to_end(&mut input).await?;
            }
            let restore = cmd[0] == "pg_restore";
            let fails = {
                let mut calls = self.calls.lock().unwrap();
                calls.execs.push((cmd.clone(), env, input));
                restore && calls.restore_fails
            };
            if cmd[0] == "sh" {
                let malformed = self.calls.lock().unwrap().malformed_counts;
                if malformed {
                    stdout.write_all(b"3|oops|4|1|0\n").await?;
                } else {
                    stdout.write_all(b"3|4|1|0\n").await?;
                }
            }
            stdout.shutdown().await.ok();
            Ok(ExecOutcome {
                exit_code: Some(i64::from(fails)),
                stderr: if fails {
                    "pg_restore: error: could not execute query: ERROR: permission denied\nDETAIL: secret-row"
                        .into()
                } else {
                    String::new()
                },
            })
        }
    }

    struct Harness {
        _dir: tempfile::TempDir,
        state: AppState,
        calls: Arc<Mutex<Calls>>,
        base: String,
        _held: tokio::task::JoinHandle<()>,
    }

    async fn harness() -> Harness {
        let (dir, mut state, _) = test_state().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let held = tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                open.push(stream);
            }
        });
        let calls: Arc<Mutex<Calls>> = Default::default();
        state.runtime = Arc::new(Fake {
            calls: calls.clone(),
            port,
        });
        let (base, _) = serve(crate::routes::app(state.clone())).await;
        Harness {
            _dir: dir,
            state,
            calls,
            base,
            _held: held,
        }
    }

    /// A custom-format header followed by more than the 2 MiB JSON limit.
    fn dump() -> Vec<u8> {
        let mut d = b"PGDMP\x01\x0e\x00".to_vec();
        d.resize(3 * 1024 * 1024, 7);
        d
    }

    impl Harness {
        async fn import_as(&self, token: &str, query: &str, body: Vec<u8>) -> (StatusCode, Value) {
            let res = reqwest::Client::new()
                .post(format!("{}/api/v1/databases/import?{query}", self.base))
                .bearer_auth(token)
                .header("content-type", "application/octet-stream")
                .body(body)
                .send()
                .await
                .unwrap();
            let status = res.status();
            (status, res.json().await.unwrap_or(Value::Null))
        }

        async fn import(&self, query: &str, body: Vec<u8>) -> (StatusCode, Value) {
            self.import_as(TOKEN, query, body).await
        }

        async fn rows(&self) -> i64 {
            sqlx::query_scalar("SELECT COUNT(*) FROM databases")
                .fetch_one(&self.state.db)
                .await
                .unwrap()
        }

        fn spooled(&self) -> usize {
            std::fs::read_dir(self.state.config.data_dir.join("imports")).map_or(0, |d| d.count())
        }
    }

    const Q: &str = "project_id=project&name=shop";

    #[tokio::test]
    async fn restores_into_a_new_database_as_an_unprivileged_role() {
        let h = harness().await;
        let body = dump();
        let query = format!("{Q}&sha256={}", hex::encode(Sha256::digest(&body)));
        let (status, made) = h.import(&query, body.clone()).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        assert_eq!(made["database"]["status"], "running");
        assert_eq!(made["database"]["username"], "shop");
        assert_eq!(
            made["validation"],
            json!({"tables": 3, "indexes": 4, "sequences": 1})
        );

        let calls = h.calls.lock().unwrap();
        assert_eq!(calls.users, ["hoplet_bootstrap"]);
        let (role, restore, login) = (&calls.execs[0], &calls.execs[1], &calls.execs[2]);
        let sql = String::from_utf8(role.2.clone()).unwrap();
        for word in ["NOSUPERUSER", "NOCREATEDB", "NOCREATEROLE", "NOREPLICATION"] {
            assert!(sql.contains(word), "{sql}");
        }
        assert_eq!(restore.2, body);
        let argv = restore.0.join(" ");
        assert!(argv.contains("--username shop "), "{argv}");
        for flag in ["--single-transaction", "--no-owner", "--no-privileges"] {
            assert!(argv.contains(flag), "{argv}");
        }
        assert!(!argv.contains("--clean"), "{argv}");
        let password = login.1[0].strip_prefix("PGPASSWORD=").unwrap();
        assert!(
            calls
                .execs
                .iter()
                .all(|e| !e.0.join(" ").contains(password))
        );
        drop(calls);
        assert_eq!(h.spooled(), 0);
        let (enc, busy): (String, Option<String>) =
            sqlx::query_as("SELECT password_enc, busy_op FROM databases")
                .fetch_one(&h.state.db)
                .await
                .unwrap();
        assert!(h.state.vault.decrypt(&enc).is_ok());
        assert_eq!(busy, None);
    }

    #[tokio::test]
    async fn malformed_validation_output_discards_the_import() {
        let h = harness().await;
        h.calls.lock().unwrap().malformed_counts = true;
        let (status, _) = h.import(Q, dump()).await;
        assert!(status.is_client_error());
        assert_eq!(h.rows().await, 0);
        assert_eq!(h.spooled(), 0);
    }

    #[tokio::test]
    async fn a_failed_restore_leaves_nothing_behind() {
        let h = harness().await;
        h.calls.lock().unwrap().restore_fails = true;
        let (status, body) = h.import(Q, dump()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        let message = body.to_string();
        assert!(message.contains("permission denied"), "{message}");
        assert!(!message.contains("secret-row"), "{message}");
        assert_eq!(h.rows().await, 0);
        assert_eq!(h.spooled(), 0);
        assert_eq!(h.calls.lock().unwrap().removed_volumes.len(), 1);
    }

    #[tokio::test]
    async fn bad_uploads_are_refused_before_anything_is_created() {
        let h = harness().await;
        for (query, body) in [
            (Q.to_owned(), b"CREATE TABLE t(x int);".to_vec()),
            (Q.to_owned(), Vec::new()),
            (format!("{Q}&sha256={}", "0".repeat(64)), dump()),
            (format!("{Q}&version=9"), dump()),
            ("project_id=project&name=pg%20main".to_owned(), dump()),
        ] {
            let (status, body) = h.import(&query, body).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query} {body}");
        }
        let (status, _) = h.import("project_id=nope&name=shop", dump()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(h.rows().await, 0);
        assert_eq!(h.spooled(), 0);
        assert!(h.calls.lock().unwrap().users.is_empty());
    }

    #[tokio::test]
    async fn an_existing_database_is_never_overwritten() {
        let h = harness().await;
        assert_eq!(h.import(Q, dump()).await.0, StatusCode::CREATED);
        let execs = h.calls.lock().unwrap().execs.len();
        assert_eq!(h.import(Q, dump()).await.0, StatusCode::CONFLICT);
        assert_eq!(h.rows().await, 1);
        assert_eq!(h.calls.lock().unwrap().execs.len(), execs);
    }

    #[tokio::test]
    async fn api_tokens_and_developers_cannot_import() {
        let h = harness().await;
        for (id, role, kind) in [("api", "owner", "api"), ("dev", "developer", "device")] {
            sqlx::query(
                "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
                 VALUES (?, 'org', 'owner', ?, ?, 'hoplet_x', ?, ?)",
            )
            .bind(id)
            .bind(id)
            .bind(crate::crypto::hash_token(&format!("hoplet_{id}")))
            .bind(role)
            .bind(kind)
            .execute(&h.state.db)
            .await
            .unwrap();
            let (status, _) = h.import_as(&format!("hoplet_{id}"), Q, dump()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{id}");
        }
        assert_eq!(h.rows().await, 0);
    }

    #[tokio::test]
    async fn a_restart_during_an_import_removes_the_half_made_database() {
        let h = harness().await;
        sqlx::query(
            "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                    db_name, username, password_enc, status, busy_op, created_at)
             VALUES ('half', 'org', 'project', 'half', 'half', 'postgres', '17', 'vol-half',
                     'half', 'hoplet_bootstrap', 'enc', 'creating', 'importing', '2026-12-27T00:00:00Z')",
        )
        .execute(&h.state.db)
        .await
        .unwrap();
        let spool = h.state.config.data_dir.join("imports");
        std::fs::create_dir_all(&spool).unwrap();
        std::fs::write(spool.join("half.dump"), b"x").unwrap();

        crate::databases::recover(&h.state).await.unwrap();

        assert_eq!(h.rows().await, 0);
        assert_eq!(h.spooled(), 0);
        assert_eq!(h.calls.lock().unwrap().removed_volumes, ["vol-half"]);
    }

    async fn docker(args: &[&str]) -> Vec<u8> {
        let out = tokio::process::Command::new("docker")
            .args(args)
            .output()
            .await
            .unwrap();
        assert!(
            out.status.success(),
            "docker {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    }

    async fn psql(container: &str, db: &str, sql: &str) -> String {
        let out = docker(&[
            "exec",
            container,
            "psql",
            "-X",
            "-A",
            "-t",
            "-v",
            "ON_ERROR_STOP=1",
            "-U",
            "postgres",
            "-d",
            db,
            "-c",
            sql,
        ])
        .await;
        String::from_utf8(out).unwrap().trim().to_owned()
    }

    async fn source_dump(container: &str, db: &str, sql: &str) -> Vec<u8> {
        psql(container, "postgres", &format!("CREATE DATABASE {db}")).await;
        psql(container, db, sql).await;
        docker(&["exec", container, "pg_dump", "-U", "postgres", "-Fc", db]).await
    }

    /// Real engine, disposable containers only:
    /// `cargo test -p hoplet-server real_postgres_import -- --ignored`
    #[tokio::test]
    #[ignore = "needs Docker; creates and removes containers"]
    async fn real_postgres_import() {
        let (_dir, mut state, _) = test_state().await;
        state.runtime = Arc::new(crate::runtime::docker::DockerRuntime::connect(None).unwrap());
        let (base, _) = serve(crate::routes::app(state.clone())).await;
        let source = format!("hoplet-import-test-{}", crate::state::new_id());
        docker(&[
            "run",
            "-d",
            "--name",
            &source,
            "-e",
            "POSTGRES_PASSWORD=x",
            "postgres:17-alpine",
        ])
        .await;
        for _ in 0..120 {
            let ready = tokio::process::Command::new("docker")
                .args([
                    "exec",
                    &source,
                    "pg_isready",
                    "-h",
                    "127.0.0.1",
                    "-U",
                    "postgres",
                ])
                .output()
                .await
                .unwrap();
            if ready.status.success() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }

        let outcome = tokio::spawn(real_scenarios(state.clone(), base, source.clone())).await;

        // Clean up whatever happened.
        let ids: Vec<(String, String)> = sqlx::query_as("SELECT id, volume FROM databases")
            .fetch_all(&state.db)
            .await
            .unwrap();
        for (id, volume) in ids {
            let _ = crate::databases::destroy(&state, &id, &volume).await;
        }
        let _ = state
            .runtime
            .remove_network(&crate::deploy::project_network("project"))
            .await;
        docker(&["rm", "-f", "-v", &source]).await;
        outcome.unwrap();
    }

    async fn real_scenarios(state: AppState, base: String, source: String) {
        let http = reqwest::Client::new();
        let import = async |name: &str, body: Vec<u8>| -> (StatusCode, Value) {
            let res = http
                .post(format!(
                    "{base}/api/v1/databases/import?project_id=project&name={name}"
                ))
                .bearer_auth(TOKEN)
                .body(body)
                .send()
                .await
                .unwrap();
            (res.status(), res.json().await.unwrap_or(Value::Null))
        };
        let good = source_dump(
            &source,
            "good",
            "CREATE ROLE reporting; CREATE EXTENSION citext;
             CREATE TABLE people (id serial PRIMARY KEY, email citext UNIQUE);
             INSERT INTO people (email) SELECT 'p' || n || '@example.test' FROM generate_series(1, 5000) n;
             CREATE VIEW emails AS SELECT email FROM people;
             CREATE FUNCTION one() RETURNS int LANGUAGE sql AS 'SELECT 1';
             COMMENT ON SCHEMA public IS 'kept';
             GRANT SELECT ON people TO reporting;",
        )
        .await;
        // Evaluated while the index is built, so it runs during the restore.
        let program = source_dump(
            &source,
            "program",
            "CREATE TABLE t (id int); INSERT INTO t VALUES (1);
             CREATE FUNCTION escape(n int) RETURNS int IMMUTABLE LANGUAGE plpgsql AS
                 $$ BEGIN COPY (SELECT 1) TO PROGRAM 'true'; RETURN n; END $$;
             CREATE INDEX ON t (escape(id));",
        )
        .await;
        let untrusted = source_dump(&source, "untrusted", "CREATE EXTENSION file_fdw;").await;

        for (name, body, expected) in [
            ("program", program, "external program"),
            ("untrusted", untrusted, "extension"),
            ("cut", good[..good.len() / 2].to_vec(), "restore failed"),
        ] {
            let (status, body) = import(name, body).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {body}");
            assert!(body.to_string().contains(expected), "{name}: {body}");
        }
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM databases")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(left, 0);

        let (status, made) = import("shop", good).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        assert_eq!(made["validation"]["tables"], 1, "{made}");
        assert_eq!(made["validation"]["indexes"], 2, "{made}");
        assert_eq!(made["validation"]["sequences"], 1, "{made}");
        let id = made["database"]["id"].as_str().unwrap();
        let container: String = sqlx::query_scalar("SELECT container_id FROM databases")
            .fetch_one(&state.db)
            .await
            .unwrap();
        let query = async |sql: &str| {
            let out = docker(&[
                "exec", &container, "psql", "-X", "-A", "-t", "-U", "shop", "-d", "shop", "-c", sql,
            ])
            .await;
            String::from_utf8(out).unwrap().trim().to_owned()
        };
        assert_eq!(query("SELECT count(*) FROM people").await, "5000");
        assert_eq!(query("SELECT nextval('people_id_seq')").await, "5001");
        assert_eq!(
            query("SELECT rolsuper FROM pg_roles WHERE rolname = current_user").await,
            "f"
        );

        // The existing backup and restore work for the unprivileged role.
        let post = async |path: String| {
            let res = http
                .post(format!("{base}{path}"))
                .bearer_auth(TOKEN)
                .send()
                .await
                .unwrap();
            (res.status(), res.json().await.unwrap_or(Value::Null))
        };
        let (status, backup) = post(format!("/api/v1/databases/{id}/backups")).await;
        assert!(status.is_success(), "{backup}");
        let backup = backup["id"].as_str().unwrap();
        let mut result = String::new();
        for _ in 0..120 {
            result = sqlx::query_scalar("SELECT status FROM backups WHERE id = ?")
                .bind(backup)
                .fetch_one(&state.db)
                .await
                .unwrap();
            if result != "running" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        assert_eq!(result, "ok");
        query("DELETE FROM people").await;
        let (status, body) = post(format!("/api/v1/backups/{backup}/restore")).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
        assert_eq!(query("SELECT count(*) FROM people").await, "5000");
    }
}
