//! Backups of managed databases: each engine's own dump tool runs inside the
//! database container and its output streams to a file under the data
//! directory. Nothing is interpolated into a shell: commands are argv lists
//! and passwords travel in the exec environment.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use hoplet_api::DatabaseEngine;
use sqlx::Row;
use tokio::{
    fs,
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, BufWriter},
};

use crate::{
    crypto::{BACKUP_CHUNK_SIZE, BACKUP_MAGIC, Vault},
    runtime::ExecOutcome,
    state::{AppState, new_id, now},
};

/// The commands that dump and restore one engine.
struct Tooling {
    dump: Vec<String>,
    /// `None` when the engine has no in-place restore yet.
    restore: Option<Vec<String>>,
    env: Vec<String>,
    extension: &'static str,
}

fn tooling(engine: DatabaseEngine, user: &str, password: &str, db: &str) -> Tooling {
    let argv = |parts: &[&str]| parts.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
    match engine {
        // The official image trusts connections over the local socket.
        DatabaseEngine::Postgres => Tooling {
            dump: argv(&[
                "pg_dump",
                "--username",
                user,
                "--dbname",
                db,
                "--format=custom",
                "--no-owner",
            ]),
            restore: Some(argv(&[
                "pg_restore",
                "--username",
                user,
                "--dbname",
                db,
                "--clean",
                "--if-exists",
                "--no-owner",
                "--single-transaction",
            ])),
            env: Vec::new(),
            extension: "dump",
        },
        DatabaseEngine::Mysql | DatabaseEngine::Mariadb => {
            let (dump, client) = if engine == DatabaseEngine::Mariadb {
                ("mariadb-dump", "mariadb")
            } else {
                ("mysqldump", "mysql")
            };
            Tooling {
                dump: argv(&[
                    dump,
                    "--user",
                    user,
                    "--single-transaction",
                    "--routines",
                    "--triggers",
                    "--no-tablespaces",
                    db,
                ]),
                restore: Some(argv(&[client, "--user", user, db])),
                env: vec![format!("MYSQL_PWD={password}")],
                extension: "sql",
            }
        }
        // The mongo tools only take credentials as flags, so the URI travels
        // in the exec environment and a fixed script expands it. Nothing the
        // user controls is ever part of the script.
        DatabaseEngine::Mongodb => Tooling {
            dump: argv(&[
                "sh",
                "-c",
                r#"exec mongodump --uri "$HOPLET_MONGO_URI" --archive --quiet"#,
            ]),
            restore: Some(argv(&[
                "sh",
                "-c",
                r#"exec mongorestore --uri "$HOPLET_MONGO_URI" --archive --drop --quiet"#,
            ])),
            env: vec![format!(
                "HOPLET_MONGO_URI={}",
                crate::databases::engine_spec(DatabaseEngine::Mongodb).url(
                    user,
                    password,
                    "127.0.0.1",
                    27017,
                    db
                )
            )],
            extension: "archive",
        },
        DatabaseEngine::Redis => Tooling {
            dump: argv(&["redis-cli", "--rdb", "-"]),
            restore: None,
            env: vec![format!("REDISCLI_AUTH={password}")],
            extension: "rdb",
        },
    }
}

pub fn restorable(engine: DatabaseEngine) -> bool {
    engine != DatabaseEngine::Redis
}

pub fn dir(state: &AppState, database_id: &str) -> PathBuf {
    state.config.data_dir.join("backups").join(database_id)
}

/// The running container and decrypted credentials of a database.
struct Target {
    container_id: String,
    engine: DatabaseEngine,
    username: String,
    password: String,
    db_name: String,
}

async fn target(state: &AppState, database_id: &str) -> Result<Target> {
    let r = sqlx::query(
        "SELECT engine, status, container_id, username, password_enc, db_name
           FROM databases WHERE id = ?",
    )
    .bind(database_id)
    .fetch_one(&state.db)
    .await
    .context("loading the database")?;
    let status: String = r.get("status");
    let container_id: Option<String> = r.get("container_id");
    let (Some(container_id), "running") = (container_id, status.as_str()) else {
        bail!("the database is not running. Start it first");
    };
    let engine: String = r.get("engine");
    Ok(Target {
        container_id,
        engine: DatabaseEngine::parse(&engine).context("unknown engine")?,
        username: r.get("username"),
        password: state.vault.decrypt(&r.get::<String, _>("password_enc"))?,
        db_name: r.get("db_name"),
    })
}

fn failure(what: &str, outcome: &ExecOutcome) -> anyhow::Error {
    let code = outcome
        .exit_code
        .map_or_else(|| "no exit code".to_owned(), |c| format!("exit code {c}"));
    if outcome.stderr.is_empty() {
        anyhow::anyhow!("{what} failed ({code})")
    } else {
        anyhow::anyhow!("{what} failed ({code}): {}", outcome.stderr)
    }
}

/// Claim a `running` backup row for a database. `None` when it is stopped or busy.
/// The checks and the insert run as one statement, so two callers cannot start two
/// dumps or race with a restore or delete.
pub async fn begin(
    state: &AppState,
    org_id: &str,
    database_id: &str,
    scheduled: bool,
) -> sqlx::Result<Option<String>> {
    let backup_id = new_id();
    let inserted = sqlx::query(
        "INSERT INTO backups (id, org_id, database_id, scheduled, created_at)
         SELECT ?, ?, ?, ?, ?
          WHERE NOT EXISTS (SELECT 1 FROM backups WHERE database_id = ? AND status = 'running')
            AND EXISTS (SELECT 1 FROM databases WHERE id = ? AND status = 'running' AND busy_op IS NULL)",
    )
    .bind(&backup_id)
    .bind(org_id)
    .bind(database_id)
    .bind(scheduled)
    .bind(now())
    .bind(database_id)
    .bind(database_id)
    .execute(&state.db)
    .await?
    .rows_affected();
    Ok((inserted > 0).then_some(backup_id))
}

/// How often the scheduler looks for databases that are due.
const SCHEDULE_TICK: std::time::Duration = std::time::Duration::from_secs(60);
/// A failed scheduled backup is tried again after this long, not on every tick.
const SCHEDULE_RETRY_SECS: i64 = 3600;

/// Take the backups that `hoplet.toml` schedules with `backups = { schedule, keep }`.
pub async fn scheduler(state: AppState) {
    loop {
        tokio::time::sleep(SCHEDULE_TICK).await;
        if let Err(e) = run_due(&state).await {
            tracing::warn!(error = %format!("{e:#}"), "checking scheduled backups");
        }
    }
}

/// One pass over every running database. Backups run one after another so a small
/// server never dumps several databases at once.
pub(crate) async fn run_due(state: &AppState) -> Result<()> {
    let projects: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT project_id FROM databases WHERE status = 'running' ORDER BY project_id",
    )
    .fetch_all(&state.db)
    .await?;
    for project_id in projects {
        let spec = match crate::spec_service::load_head_spec_optional(state, &project_id).await {
            Ok(Some(spec)) => spec,
            Ok(None) => continue,
            Err(e) => {
                tracing::warn!(project = %project_id, error = %format!("{e:#}"), "reading backup schedules");
                continue;
            }
        };
        for (name, db) in &spec.databases {
            let Some(plan) = &db.backups else { continue };
            if let Err(e) = run_if_due(state, &project_id, name, plan).await {
                tracing::warn!(project = %project_id, database = %name, error = %format!("{e:#}"), "scheduled backup");
            }
        }
    }
    Ok(())
}

async fn run_if_due(
    state: &AppState,
    project_id: &str,
    name: &str,
    plan: &hoplet_api::DatabaseBackupSpec,
) -> Result<()> {
    let interval = i64::try_from(hoplet_config::parse_backup_schedule(&plan.schedule)?)?;
    let found: Option<(String, String)> = sqlx::query_as(
        "SELECT id, org_id FROM databases WHERE project_id = ? AND name = ? AND status = 'running'",
    )
    .bind(project_id)
    .bind(name)
    .fetch_optional(&state.db)
    .await?;
    let Some((database_id, org_id)) = found else {
        return Ok(());
    };
    let last: Option<(String, String)> = sqlx::query_as(
        "SELECT status, created_at FROM backups
          WHERE database_id = ? AND scheduled = 1 ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(&database_id)
    .fetch_optional(&state.db)
    .await?;
    if let Some((status, created_at)) = last {
        let wait = if status == "failed" {
            interval.min(SCHEDULE_RETRY_SECS)
        } else {
            interval
        };
        let at =
            hoplet_api::parse_timestamp(&created_at).context("reading the last backup time")?;
        if time::OffsetDateTime::now_utc() - at < time::Duration::seconds(wait) {
            return Ok(());
        }
    }
    // The low-disk alert already covers this; the backup stays due until there is room.
    if let Err(e) = crate::deploy::ensure_disk_space(state).await {
        tracing::debug!(database = %name, error = %format!("{e:#}"), "scheduled backup waits for disk space");
        return Ok(());
    }
    let Some(backup_id) = begin(state, &org_id, &database_id, true).await? else {
        return Ok(());
    };
    run(state.clone(), backup_id, database_id.clone()).await;
    prune_scheduled(state, &database_id, plan.keep.max(1)).await
}

/// Delete scheduled backups older than the newest `keep` good ones. Backups people
/// took themselves are never touched.
async fn prune_scheduled(state: &AppState, database_id: &str, keep: u32) -> Result<()> {
    let old: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT id, path FROM backups
          WHERE database_id = ? AND scheduled = 1 AND status != 'running'
            AND created_at < (SELECT created_at FROM backups
                               WHERE database_id = ? AND scheduled = 1 AND status = 'ok'
                               ORDER BY created_at DESC, id DESC LIMIT 1 OFFSET ?)",
    )
    .bind(database_id)
    .bind(database_id)
    .bind(i64::from(keep) - 1)
    .fetch_all(&state.db)
    .await?;
    for (id, path) in old {
        // Rows go first: a restore that starts now fails cleanly instead of half way.
        let mut tx = state.db.begin().await?;
        crate::offsite::forget(&mut tx, &id).await?;
        let deleted = sqlx::query(
            "DELETE FROM backups WHERE id = ?
                AND NOT EXISTS (SELECT 1 FROM databases WHERE id = ? AND busy_op = 'restoring')",
        )
        .bind(&id)
        .bind(database_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if deleted == 0 {
            continue; // Rolls back, so the off-site copy stays too.
        }
        tx.commit().await?;
        if let Some(path) = path
            && let Err(e) = fs::remove_file(&path).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%path, error = %e, "removing an old scheduled backup");
        }
    }
    Ok(())
}

/// Take the dump for a `running` backup row. Runs in its own task and records
/// the outcome on the row.
pub async fn run(state: AppState, backup_id: String, database_id: String) {
    let result = dump(&state, &backup_id, &database_id).await;
    let saved = match &result {
        Ok((path, size)) => {
            sqlx::query(
                "UPDATE backups SET status = 'ok', path = ?, size_bytes = ?, finished_at = ?
                  WHERE id = ?",
            )
            .bind(path.to_string_lossy().as_ref())
            .bind(*size)
            .bind(now())
            .bind(&backup_id)
            .execute(&state.db)
            .await
        }
        Err(e) => {
            tracing::warn!(backup = %backup_id, error = %format!("{e:#}"), "backup failed");
            let db: Option<(String, String)> =
                sqlx::query_as("SELECT org_id, name FROM databases WHERE id = ?")
                    .bind(&database_id)
                    .fetch_optional(&state.db)
                    .await
                    .ok()
                    .flatten();
            if let Some((org_id, name)) = db {
                crate::webhooks::emit(
                    &state,
                    &org_id,
                    crate::webhooks::Event::backup_failed(Some(&database_id)),
                );
                crate::alerts::notify(
                    &state,
                    &org_id,
                    crate::alerts::Alert {
                        event: hoplet_api::AlertEvent::BackupFailed,
                        title: format!("Backing up {name} failed"),
                        detail: format!("{e:#}"),
                        target: Some(database_id.clone()),
                    },
                );
            }
            sqlx::query(
                "UPDATE backups SET status = 'failed', error = ?, finished_at = ? WHERE id = ?",
            )
            .bind(format!("{e:#}"))
            .bind(now())
            .bind(&backup_id)
            .execute(&state.db)
            .await
        }
    };
    if let Err(e) = saved {
        tracing::error!(backup = %backup_id, error = %e, "could not record backup state");
    }
    state.caches.offsite_wake.notify_one();
}

/// Bytes an encrypted stream takes for `plain` bytes of dump.
pub fn encrypted_len(plain: u64) -> u64 {
    let chunk = BACKUP_CHUNK_SIZE as u64;
    HEADER_LEN + plain + (plain / chunk + 1) * CHUNK_OVERHEAD
}

/// The inverse of [`encrypted_len`]: how large the dump inside an encrypted stream is.
pub fn plaintext_len(encrypted: u64) -> u64 {
    let chunk = BACKUP_CHUNK_SIZE as u64 + CHUNK_OVERHEAD;
    let body = encrypted.saturating_sub(HEADER_LEN);
    body.saturating_sub((body / chunk + 1) * CHUNK_OVERHEAD)
}

/// Magic plus the 16-byte stream base.
const HEADER_LEN: u64 = 24;
/// Per chunk: `[u32 ct_len][u8 is_final]` plus the 16-byte Poly1305 tag.
const CHUNK_OVERHEAD: u64 = 5 + 16;

/// Encrypt `reader` into `dest` using Hoplet's chunked XChaCha20-Poly1305 format
/// (`HOPBK1\0\0` || 16-byte stream base || sequence of `[u32 ct_len][u8 is_final][ct]`).
/// Returns total plaintext bytes written.
pub async fn encrypt_into(
    vault: &Vault,
    mut reader: impl AsyncRead + Unpin,
    dest: &mut (impl AsyncWrite + Unpin),
) -> Result<u64> {
    let mut base = [0u8; 16];
    rand::fill(&mut base[..]);
    let mut header = [0u8; 24];
    header[..8].copy_from_slice(BACKUP_MAGIC);
    header[8..].copy_from_slice(&base);
    dest.write_all(&header).await?;

    let mut total: u64 = 0;
    let mut chunk_index: u64 = 0;
    let mut buf = vec![0u8; BACKUP_CHUNK_SIZE];
    let mut frame = Vec::with_capacity(5 + BACKUP_CHUNK_SIZE + 16);
    loop {
        let mut filled = 0;
        while filled < buf.len() {
            let n = reader.read(&mut buf[filled..]).await?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        let is_final = filled < buf.len();
        let ct = vault.encrypt_chunk(&base, chunk_index, is_final, &buf[..filled])?;
        let ct_len = u32::try_from(ct.len()).context("backup chunk too large")?;
        frame.clear();
        frame.extend_from_slice(&ct_len.to_le_bytes());
        frame.push(u8::from(is_final));
        frame.extend_from_slice(&ct);
        dest.write_all(&frame).await?;
        total = total.saturating_add(filled as u64);
        chunk_index += 1;
        if is_final {
            break;
        }
    }
    dest.flush().await?;
    Ok(total)
}

async fn write_encrypted_stream(
    vault: &Vault,
    reader: impl AsyncRead + Unpin,
    dest: fs::File,
) -> Result<u64> {
    let mut dest = BufWriter::with_capacity(256 * 1024, dest);
    let total = encrypt_into(vault, reader, &mut dest).await?;
    dest.into_inner().sync_all().await?;
    Ok(total)
}

/// Whether a stream without the encrypted header may pass through as it is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Legacy {
    /// Dumps written before backups were encrypted.
    Allow,
    Refuse,
}

/// Decrypt a whole `HOPBK1` stream into `writer`. Fails if any part is missing or altered,
/// possibly after some of it was already written.
pub async fn decrypt_into(
    vault: &Vault,
    mut reader: impl AsyncRead + Unpin,
    writer: &mut (impl AsyncWrite + Unpin),
    legacy: Legacy,
) -> Result<u64> {
    let mut header = Vec::with_capacity(8);
    (&mut reader)
        .take(8)
        .read_to_end(&mut header)
        .await
        .context("reading the backup header")?;
    if header != BACKUP_MAGIC {
        if legacy == Legacy::Refuse {
            bail!("this is not an encrypted Hoplet backup");
        }
        writer.write_all(&header).await?;
        let rest = tokio::io::copy(&mut reader, writer).await?;
        writer.shutdown().await?;
        return Ok(header.len() as u64 + rest);
    }
    const CUT: &str = "the backup is cut short";
    let mut base = [0u8; 16];
    reader.read_exact(&mut base).await.context(CUT)?;
    let mut total = 0u64;
    let mut chunk_index: u64 = 0;
    let mut ct = Vec::with_capacity(BACKUP_CHUNK_SIZE + 16);
    loop {
        let mut frame = [0u8; 5];
        reader.read_exact(&mut frame).await.context(CUT)?;
        let ct_len = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
        // 64 KiB of data plus the 16-byte Poly1305 tag.
        if ct_len > BACKUP_CHUNK_SIZE + 64 {
            bail!("the backup is damaged");
        }
        let is_final = frame[4] != 0;
        ct.resize(ct_len, 0);
        reader.read_exact(&mut ct).await.context(CUT)?;
        let pt = vault
            .decrypt_chunk(&base, chunk_index, is_final, &ct)
            .context("the backup is damaged, or was encrypted with another key")?;
        writer.write_all(&pt).await?;
        total += pt.len() as u64;
        chunk_index += 1;
        if is_final {
            writer.shutdown().await?;
            return Ok(total);
        }
    }
}

/// Opens a backup file for reading, transparently decrypting `HOPBK1\0\0`
/// chunked AEAD files while remaining backward-compatible with legacy plaintext dumps.
/// A damaged file ends early; call [`verify`] first when that matters.
pub async fn open_decrypted(vault: Vault, path: &Path) -> Result<tokio::io::DuplexStream> {
    let file = fs::File::open(path).await.context("opening the backup")?;
    let file = BufReader::with_capacity(256 * 1024, file);
    let (mut writer, reader) = tokio::io::duplex(BACKUP_CHUNK_SIZE * 2);
    tokio::spawn(async move {
        if let Err(e) = decrypt_into(&vault, file, &mut writer, Legacy::Allow).await {
            tracing::error!(error = %format!("{e:#}"), "reading a backup");
        }
    });
    Ok(reader)
}

/// Read a backup file to its end and check every chunk.
pub async fn verify(vault: &Vault, path: &Path) -> Result<()> {
    let file = fs::File::open(path).await.context("opening the backup")?;
    let file = BufReader::with_capacity(256 * 1024, file);
    decrypt_into(vault, file, &mut tokio::io::sink(), Legacy::Allow)
        .await
        .map(drop)
}

async fn dump(state: &AppState, backup_id: &str, database_id: &str) -> Result<(PathBuf, i64)> {
    let t = target(state, database_id).await?;
    let tools = tooling(t.engine, &t.username, &t.password, &t.db_name);
    let dir = dir(state, database_id);
    create_private_dir(&dir).await?;
    let path = dir.join(format!("{backup_id}.{}", tools.extension));
    let file = create_private_file(&path).await?;

    let (pipe_writer, pipe_reader) = tokio::io::duplex(BACKUP_CHUNK_SIZE * 2);
    let vault = state.vault.clone();
    let enc_task =
        tokio::spawn(async move { write_encrypted_stream(&vault, pipe_reader, file).await });

    let outcome = state
        .runtime
        .exec(
            &t.container_id,
            tools.dump,
            tools.env,
            None,
            Box::pin(pipe_writer),
        )
        .await;
    let enc_result = enc_task.await.context("encrypting backup stream")?;
    let outcome = match outcome {
        Ok(o) if o.success() => o,
        Ok(o) => {
            fs::remove_file(&path).await.ok();
            return Err(failure("the dump", &o));
        }
        Err(e) => {
            fs::remove_file(&path).await.ok();
            return Err(e);
        }
    };
    drop(outcome);
    let plaintext_size = match enc_result {
        Ok(sz) => sz,
        Err(e) => {
            fs::remove_file(&path).await.ok();
            return Err(e);
        }
    };
    if plaintext_size == 0 {
        fs::remove_file(&path).await.ok();
        bail!("the dump came back empty");
    }
    Ok((path, i64::try_from(plaintext_size).unwrap_or(i64::MAX)))
}

/// Apply a backup dump into its database (`pg_restore --clean` for PostgreSQL,
/// SQL replay for MySQL/MariaDB, or `mongorestore --drop` for MongoDB).
/// Overwrites objects included in the dump; objects created after the backup can remain.
pub async fn restore(state: &AppState, database_id: &str, path: &Path) -> Result<()> {
    let t = target(state, database_id).await?;
    let tools = tooling(t.engine, &t.username, &t.password, &t.db_name);
    let Some(cmd) = tools.restore else {
        bail!("this engine cannot be restored in place yet");
    };
    let reader = open_decrypted(state.vault.clone(), path).await?;
    let outcome = state
        .runtime
        .exec(
            &t.container_id,
            cmd,
            tools.env,
            Some(Box::pin(reader)),
            Box::pin(tokio::io::sink()),
        )
        .await?;
    if !outcome.success() {
        return Err(failure("the restore", &outcome));
    }
    Ok(())
}

/// Dump a running managed database directly into a plaintext file on disk for
/// inclusion inside a portable server snapshot archive. Returns `(extension, bytes_written)`.
pub async fn dump_plaintext_to_file(
    state: &AppState,
    database_id: &str,
    dest_dir: &Path,
    filename_stem: &str,
) -> Result<(PathBuf, &'static str, u64)> {
    let t = target(state, database_id).await?;
    let tools = tooling(t.engine, &t.username, &t.password, &t.db_name);
    let path = dest_dir.join(format!("{filename_stem}.{}", tools.extension));
    let file = create_private_file(&path).await?;
    let outcome = state
        .runtime
        .exec(&t.container_id, tools.dump, tools.env, None, Box::pin(file))
        .await;
    let outcome = match outcome {
        Ok(o) if o.success() => o,
        Ok(o) => {
            fs::remove_file(&path).await.ok();
            return Err(failure("the dump", &o));
        }
        Err(e) => {
            fs::remove_file(&path).await.ok();
            return Err(e);
        }
    };
    drop(outcome);
    let meta = fs::metadata(&path)
        .await
        .context("reading snapshot database dump size")?;
    if meta.len() == 0 {
        fs::remove_file(&path).await.ok();
        bail!("the dump came back empty");
    }
    Ok((path, tools.extension, meta.len()))
}

/// Forget every backup file of a database. The rows go with the database.
/// Off-site copies stay: they are what is left if this was a mistake.
pub async fn remove_all(state: &AppState, database_id: &str) {
    let dir = dir(state, database_id);
    if let Err(e) = fs::remove_dir_all(&dir).await
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(dir = %dir.display(), error = %e, "could not remove backups");
    }
}

/// Backups caught mid-dump by a restart never finish on their own.
pub async fn recover(state: &AppState) -> Result<()> {
    sqlx::query(
        "UPDATE backups SET status = 'failed', finished_at = ?,
                error = 'Hoplet restarted during this backup. Take it again.'
          WHERE status = 'running'",
    )
    .bind(now())
    .execute(&state.db)
    .await?;
    Ok(())
}

pub async fn create_private_dir(dir: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder
        .create(dir)
        .await
        .with_context(|| format!("creating {}", dir.display()))
}

pub async fn create_private_file(path: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    options
        .open(path)
        .await
        .with_context(|| format!("creating {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_stay_off_the_command_line() {
        for engine in [
            DatabaseEngine::Postgres,
            DatabaseEngine::Mysql,
            DatabaseEngine::Mariadb,
            DatabaseEngine::Redis,
            DatabaseEngine::Mongodb,
        ] {
            let t = tooling(engine, "app", "hunter2", "app");
            let argv = t.dump.iter().chain(t.restore.iter().flatten());
            assert!(
                argv.into_iter().all(|a| !a.contains("hunter2")),
                "{engine:?}"
            );
            assert_eq!(t.restore.is_some(), restorable(engine));
        }
    }

    #[test]
    fn sizes_convert_both_ways() {
        let chunk = BACKUP_CHUNK_SIZE as u64;
        for n in [0, 1, chunk - 1, chunk, chunk + 1, 7 * chunk, 7 * chunk + 9] {
            assert_eq!(plaintext_len(encrypted_len(n)), n, "{n}");
        }
    }

    #[tokio::test]
    async fn encrypted_backup_round_trip_and_tamper_detection() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::ephemeral();
        // Payload spanning multiple 64 KiB chunks.
        let mut plain = vec![0u8; BACKUP_CHUNK_SIZE * 2 + 1234];
        for (i, b) in plain.iter_mut().enumerate() {
            *b = (i % 251) as u8;
        }
        plain[100..112].copy_from_slice(b"SUPER_SECRET");

        let enc_path = dir.path().join("backup.dump");
        let file = create_private_file(&enc_path).await.unwrap();
        let written = write_encrypted_stream(&vault, plain.as_slice(), file)
            .await
            .unwrap();
        assert_eq!(written, plain.len() as u64);

        let on_disk = std::fs::read(&enc_path).unwrap();
        assert!(on_disk.starts_with(BACKUP_MAGIC));
        assert!(
            !on_disk.windows(12).any(|w| w == b"SUPER_SECRET"),
            "plaintext must not appear on disk"
        );

        let mut reader = open_decrypted(vault.clone(), &enc_path).await.unwrap();
        let mut recovered = Vec::new();
        reader.read_to_end(&mut recovered).await.unwrap();
        assert_eq!(recovered, plain);

        // Tampering with ciphertext causes decryption to fail (truncated/empty stream).
        let mut tampered = on_disk.clone();
        *tampered.last_mut().unwrap() ^= 0xff;
        let bad_path = dir.path().join("tampered.dump");
        std::fs::write(&bad_path, &tampered).unwrap();
        let mut reader = open_decrypted(vault.clone(), &bad_path).await.unwrap();
        let mut bad_out = Vec::new();
        reader.read_to_end(&mut bad_out).await.unwrap();
        assert_ne!(bad_out, plain);

        assert!(verify(&vault, &enc_path).await.is_ok());
        assert!(verify(&vault, &bad_path).await.is_err());
        std::fs::write(&bad_path, &on_disk[..on_disk.len() - 40]).unwrap();
        assert!(verify(&vault, &bad_path).await.is_err(), "cut short");
        assert_eq!(encrypted_len(plain.len() as u64), on_disk.len() as u64);

        // Legacy unencrypted dumps remain readable.
        let legacy_path = dir.path().join("legacy.sql");
        std::fs::write(&legacy_path, b"CREATE TABLE t(x INT);").unwrap();
        let mut reader = open_decrypted(vault, &legacy_path).await.unwrap();
        let mut legacy_out = Vec::new();
        reader.read_to_end(&mut legacy_out).await.unwrap();
        assert_eq!(legacy_out, b"CREATE TABLE t(x INT);");
    }
}
