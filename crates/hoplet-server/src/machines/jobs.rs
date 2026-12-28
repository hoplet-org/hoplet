//! Durable controller jobs for agents (Machines plan task 4).
//!
//! A `machine_id` is `servers.id` (`machine_state.server_id`). Every change runs
//! in one `BEGIN IMMEDIATE` transaction, so slot reservation, session fencing
//! and result recording cannot race.
//!
//! # Session layer
//!
//! ```text
//! next_offer(db, machine_id, epoch) -> Result<Option<ControllerFrame>>
//! handle_frame(db, machine_id, epoch, frame) -> Result<Option<ControllerFrame>>
//! log_cursors(db, machine_id) -> Result<Vec<LogCursor>>        // for `welcome`
//! source_path(db, machine_id, job_id) -> Result<PathBuf>       // archive route
//! ```
//!
//! - Persist the new epoch in `machine_state.session_epoch` before calling in.
//!   Frames from any other epoch change nothing.
//! - `machine_state.capacity_json` should be the agent's serialized `Inventory`;
//!   its `slots` bounds assignment (1 when absent).
//! - Call `next_offer` until it returns `None`, after inventory and then about
//!   once a second, only while the machine is schedulable. It returns `Offer`
//!   or `Cancel`. It never sets `Offer.credential`: attach a short-lived one to
//!   the returned frame; it is never stored here.
//! - `handle_frame` acts on accept, reject, progress, result and heartbeat, and
//!   ignores hello, inventory and error. Send back whatever it returns.
//!
//! # Deployment layer
//!
//! ```text
//! enqueue(db, NewJob) -> Result<String /* job_id */>
//! cancel(db, job_id) -> Result<bool /* this call canceled it */>
//! wait(db, job_id) -> Result<JobResult>
//! logs(db, job_id, after_seq) -> Result<(bool /* gap */, Vec<LogLine>)>
//! ```
//!
//! A `Succeeded` artifact matches the request but is **not** verified against
//! the registry; do that before promoting it, and keep the source archive until
//! `wait` returns. To retry `Failed { code: Interrupted | Timeout }`, call
//! `enqueue` again with the same deployment (at most [`MAX_ATTEMPTS`]).

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use hoplet_agent_protocol::{
    AgentFrame, BuildPayload, ControllerFrame, Disposition, ErrorCode, FailureCode, JobResult,
    JobSpec, JobState, JobView, LogCursor, LogLine, MAX_LOG_LINE, OFFLINE_AFTER_MS, Offer,
    Operation, ProtocolError, RejectCode, judge_result,
};
use sqlx::{Row, SqliteConnection, SqlitePool, sqlite::SqliteRow};

pub const MAX_ATTEMPTS: u32 = 3;
/// Log lines kept per job.
const LOG_RETENTION: i64 = 2000;
/// Pause before re-offering a job the agent had no room for.
const BACKOFF_MS: i64 = 10_000;
const LEASE_MS: i64 = OFFLINE_AFTER_MS as i64;

#[derive(Debug, Clone)]
pub struct NewJob {
    pub machine_id: String,
    pub deployment_id: String,
    /// Raise it to supersede this deployment's earlier work.
    pub generation: u64,
    /// `build_args` must be non-secret.
    pub build: BuildPayload,
    /// Absolute path of the source archive described by `build`.
    pub source: PathBuf,
    /// From now until the job fails, queued time included.
    pub deadline: Duration,
}

fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_millis() as i64)
}

/// Persist a queued job. Repeating a request whose job is live or succeeded
/// returns that job, so a restarted controller does not build twice.
pub async fn enqueue(db: &SqlitePool, job: NewJob) -> Result<String> {
    ensure!(job.source.is_absolute(), "source path must be absolute");
    let archive = tokio::fs::metadata(&job.source)
        .await
        .context("reading source archive")?;
    ensure!(
        archive.is_file() && archive.len() == job.build.archive_bytes,
        "source archive does not match archive_bytes"
    );
    let source = job.source.to_str().context("source path is not UTF-8")?;
    let generation = i64::try_from(job.generation).context("generation is too large")?;
    let mut spec = JobSpec {
        job_id: uuid::Uuid::now_v7().to_string(),
        deployment_id: job.deployment_id,
        operation: Operation::Build,
        machine_id: job.machine_id,
        generation: job.generation,
        attempt: 1,
        payload_hash: job.build.hash(),
        build: job.build,
    };

    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let org: String = sqlx::query_scalar(
        "SELECT m.org_id FROM machine_state m
         JOIN machine_grants g ON g.org_id = m.org_id AND g.server_id = m.server_id
         WHERE m.server_id = ? AND g.project_id = ? AND m.can_build = 1
           AND m.lifecycle IN ('ready','draining')",
    )
    .bind(&spec.machine_id)
    .bind(&spec.build.project_id)
    .fetch_optional(&mut *tx)
    .await?
    .context("machine cannot build for this project")?;

    let latest = sqlx::query(
        "SELECT job_id, server_id, generation, attempt, payload_hash, state FROM machine_jobs
         WHERE deployment_id = ? AND operation = 'build' ORDER BY attempt DESC LIMIT 1",
    )
    .bind(&spec.deployment_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(row) = latest {
        let previous: i64 = row.get("generation");
        ensure!(generation >= previous, "generation is superseded");
        let state = parse_state(row.get("state"))?;
        if generation == previous
            && !matches!(state, JobState::Failed | JobState::Canceled)
            && row.get::<String, _>("server_id") == spec.machine_id
            && row.get::<String, _>("payload_hash") == spec.payload_hash
        {
            return Ok(row.get("job_id"));
        }
        spec.attempt = u32::try_from(row.get::<i64, _>("attempt"))? + 1;
        ensure!(
            generation > previous || spec.attempt <= MAX_ATTEMPTS,
            "deployment has used all {MAX_ATTEMPTS} build attempts"
        );
        // Whatever is still running for this deployment may no longer win.
        let live: Vec<String> = sqlx::query_scalar(
            "SELECT job_id FROM machine_jobs WHERE deployment_id = ?
             AND state IN ('queued','assigned','running','reconciling')",
        )
        .bind(&spec.deployment_id)
        .fetch_all(&mut *tx)
        .await?;
        for id in live {
            cancel_in(&mut tx, &id).await?;
        }
    }
    spec.validate()
        .map_err(|field| anyhow::anyhow!("invalid job field: {field}"))?;

    let now = now_ms();
    let deadline = now.saturating_add(i64::try_from(job.deadline.as_millis()).unwrap_or(i64::MAX));
    sqlx::query(
        "INSERT INTO machine_jobs(job_id, org_id, server_id, project_id, deployment_id,
             operation, generation, attempt, payload_hash, spec_json, source_path, state,
             deadline_ms, created_at_ms)
         VALUES (?, ?, ?, ?, ?, 'build', ?, ?, ?, ?, ?, 'queued', ?, ?)",
    )
    .bind(&spec.job_id)
    .bind(org)
    .bind(&spec.machine_id)
    .bind(&spec.build.project_id)
    .bind(&spec.deployment_id)
    .bind(generation)
    .bind(spec.attempt)
    .bind(&spec.payload_hash)
    .bind(serde_json::to_string(&spec)?)
    .bind(source)
    .bind(deadline)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(spec.job_id)
}

/// Cancel an unfinished job. It is terminal at once: a late image is superseded.
pub async fn cancel(db: &SqlitePool, job_id: &str) -> Result<bool> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let canceled = cancel_in(&mut tx, job_id).await?;
    tx.commit().await?;
    Ok(canceled)
}

async fn cancel_in(tx: &mut SqliteConnection, job_id: &str) -> Result<bool> {
    let done = sqlx::query(
        "UPDATE machine_jobs SET state = 'canceled', result_json = ?, sent_epoch = NULL
         WHERE job_id = ? AND state IN ('queued','assigned','running','reconciling')",
    )
    .bind(serde_json::to_string(&JobResult::Canceled)?)
    .bind(job_id)
    .execute(tx)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Wait for the recorded outcome. Deadlines apply even with no agent connected.
pub async fn wait(db: &SqlitePool, job_id: &str) -> Result<JobResult> {
    loop {
        let row = sqlx::query("SELECT result_json, deadline_ms FROM machine_jobs WHERE job_id = ?")
            .bind(job_id)
            .fetch_optional(db)
            .await?
            .context("unknown job")?;
        if let Some(result) = row.get::<Option<String>, _>("result_json") {
            return Ok(serde_json::from_str(&result)?);
        }
        if row.get::<i64, _>("deadline_ms") <= now_ms() {
            let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
            expire(&mut tx, now_ms()).await?;
            tx.commit().await?;
            continue;
        }
        // ponytail: polling; add a Notify if build latency ever cares.
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// Retained log lines after `after_seq`, and whether any were ever lost.
pub async fn logs(db: &SqlitePool, job_id: &str, after_seq: u64) -> Result<(bool, Vec<LogLine>)> {
    let gap: bool = sqlx::query_scalar("SELECT log_gap FROM machine_jobs WHERE job_id = ?")
        .bind(job_id)
        .fetch_optional(db)
        .await?
        .context("unknown job")?;
    let rows = sqlx::query(
        "SELECT seq, stream, text FROM machine_job_logs WHERE job_id = ? AND seq > ? ORDER BY seq",
    )
    .bind(job_id)
    .bind(i64::try_from(after_seq).unwrap_or(i64::MAX))
    .fetch_all(db)
    .await?;
    let lines = rows
        .iter()
        .map(|row| {
            Ok(LogLine {
                seq: u64::try_from(row.get::<i64, _>("seq"))?,
                stream: serde_json::from_value(row.get::<String, _>("stream").into())?,
                text: row.get("text"),
            })
        })
        .collect::<Result<_>>()?;
    Ok((gap, lines))
}

/// Where each job the agent still holds should resume its log.
pub async fn log_cursors(db: &SqlitePool, machine_id: &str) -> Result<Vec<LogCursor>> {
    let rows = sqlx::query(
        "SELECT job_id, log_next_seq FROM machine_jobs WHERE server_id = ? AND agent_open = 1",
    )
    .bind(machine_id)
    .fetch_all(db)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(LogCursor {
                job_id: row.get("job_id"),
                next_seq: u64::try_from(row.get::<i64, _>("log_next_seq"))?,
            })
        })
        .collect()
}

/// The archive of a job this machine is currently assigned.
pub async fn source_path(db: &SqlitePool, machine_id: &str, job_id: &str) -> Result<PathBuf> {
    let path: Option<String> = sqlx::query_scalar(
        "SELECT j.source_path FROM machine_jobs j
         JOIN machine_state m ON m.org_id = j.org_id AND m.server_id = j.server_id
         JOIN machine_grants g ON g.org_id = j.org_id AND g.server_id = j.server_id
             AND g.project_id = j.project_id
         WHERE j.job_id = ? AND j.server_id = ? AND m.lifecycle IN ('ready','draining')
           AND j.state IN ('assigned','running','reconciling') AND j.deadline_ms > ?",
    )
    .bind(job_id)
    .bind(machine_id)
    .bind(now_ms())
    .fetch_optional(db)
    .await?;
    match path {
        Some(path) => Ok(Path::new(&path).to_owned()),
        None => bail!("no source for this job and machine"),
    }
}

/// Fail overdue jobs and mark silent ones as uncertain.
async fn expire(tx: &mut SqliteConnection, now: i64) -> Result<()> {
    let timeout = serde_json::to_string(&JobResult::Failed {
        code: FailureCode::Timeout,
        message: "deadline passed".into(),
    })?;
    sqlx::query(
        "UPDATE machine_jobs SET state = 'failed', result_json = ?, sent_epoch = NULL
         WHERE deadline_ms <= ? AND state IN ('queued','assigned','running','reconciling')",
    )
    .bind(timeout)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE machine_jobs SET state = 'reconciling', sent_epoch = NULL
         WHERE lease_expires_ms <= ? AND state IN ('assigned','running')",
    )
    .bind(now)
    .execute(tx)
    .await?;
    Ok(())
}

/// `Some(lifecycle)` when `epoch` is the machine's current session.
async fn fence(tx: &mut SqliteConnection, machine_id: &str, epoch: i64) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT lifecycle FROM machine_state WHERE server_id = ?
         AND (session_epoch = ? OR lifecycle = 'revoked')",
    )
    .bind(machine_id)
    .bind(epoch)
    .fetch_optional(tx)
    .await?)
}

/// The next `Cancel` or `Offer` for this session, reserving a slot if needed.
pub async fn next_offer(
    db: &SqlitePool,
    machine_id: &str,
    epoch: u64,
) -> Result<Option<ControllerFrame>> {
    let epoch = i64::try_from(epoch).context("epoch is too large")?;
    let now = now_ms();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    expire(&mut tx, now).await?;
    let frame = match fence(&mut tx, machine_id, epoch).await?.as_deref() {
        Some("ready" | "draining") => pick(&mut tx, machine_id, epoch, now).await?,
        _ => None,
    };
    tx.commit().await?;
    Ok(frame)
}

async fn pick(
    tx: &mut SqliteConnection,
    machine_id: &str,
    epoch: i64,
    now: i64,
) -> Result<Option<ControllerFrame>> {
    // A new session has not confirmed what the old one was running.
    sqlx::query(
        "UPDATE machine_jobs SET state = 'reconciling'
         WHERE server_id = ? AND state = 'running' AND sent_epoch IS NOT ?",
    )
    .bind(machine_id)
    .bind(epoch)
    .execute(&mut *tx)
    .await?;

    let stopped: Option<String> = sqlx::query_scalar(
        "UPDATE machine_jobs SET sent_epoch = ?1 WHERE job_id = (
             SELECT job_id FROM machine_jobs
             WHERE server_id = ?2 AND agent_open = 1 AND state IN ('canceled','failed')
               AND sent_epoch IS NOT ?1
             ORDER BY created_at_ms LIMIT 1)
         RETURNING job_id",
    )
    .bind(epoch)
    .bind(machine_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(job_id) = stopped {
        return Ok(Some(ControllerFrame::Cancel { job_id }));
    }

    // Jobs already holding a slot first; identical offers are safe to repeat.
    let mut spec: Option<String> = sqlx::query_scalar(
        "UPDATE machine_jobs SET sent_epoch = ?1, agent_open = 1, lease_expires_ms = ?3
         WHERE job_id = (
             SELECT j.job_id FROM machine_jobs j
             JOIN machine_grants g ON g.org_id = j.org_id AND g.server_id = j.server_id
                 AND g.project_id = j.project_id
             WHERE j.server_id = ?2 AND j.state IN ('assigned','reconciling')
               AND j.sent_epoch IS NOT ?1
             ORDER BY j.created_at_ms LIMIT 1)
         RETURNING spec_json",
    )
    .bind(epoch)
    .bind(machine_id)
    .bind(now + LEASE_MS)
    .fetch_optional(&mut *tx)
    .await?;
    if spec.is_none() {
        // A canceled job holds its slot until the agent lets go or it is overdue.
        spec = sqlx::query_scalar(
            "UPDATE machine_jobs SET state = 'assigned', sent_epoch = ?1, agent_open = 1,
                 lease_expires_ms = ?3
             WHERE job_id = (
                 SELECT j.job_id FROM machine_jobs j
                 JOIN machine_state m ON m.org_id = j.org_id AND m.server_id = j.server_id
                 JOIN machine_grants g ON g.org_id = j.org_id AND g.server_id = j.server_id
                     AND g.project_id = j.project_id
                 WHERE j.server_id = ?2 AND j.state = 'queued' AND j.not_before_ms <= ?4
                   AND m.lifecycle = 'ready' AND m.can_build = 1
                   AND (SELECT count(*) FROM machine_jobs a WHERE a.server_id = ?2
                        AND (a.state IN ('assigned','running','reconciling')
                             OR (a.state = 'canceled' AND a.agent_open = 1
                                 AND a.deadline_ms > ?4)))
                       < coalesce(json_extract(m.capacity_json, '$.slots'), 1)
                 ORDER BY j.created_at_ms LIMIT 1)
             RETURNING spec_json",
        )
        .bind(epoch)
        .bind(machine_id)
        .bind(now + LEASE_MS)
        .bind(now)
        .fetch_optional(tx)
        .await?;
    }
    spec.map(|spec| {
        Ok(ControllerFrame::Offer(Offer {
            job: serde_json::from_str(&spec)?,
            credential: None,
        }))
    })
    .transpose()
}

/// Record an agent frame. An `Ack` is returned only after the result is durable.
pub async fn handle_frame(
    db: &SqlitePool,
    machine_id: &str,
    epoch: u64,
    frame: AgentFrame,
) -> Result<Option<ControllerFrame>> {
    let epoch = i64::try_from(epoch).context("epoch is too large")?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let refusal = match fence(&mut tx, machine_id, epoch).await?.as_deref() {
        None => Some((ErrorCode::StaleSession, "session was superseded")),
        Some("revoked") => Some((ErrorCode::Revoked, "machine is revoked")),
        _ => None,
    };
    if let Some((code, message)) = refusal {
        return Ok(Some(ControllerFrame::Error(ProtocolError {
            code,
            message: message.into(),
        })));
    }
    let now = now_ms();
    expire(&mut tx, now).await?;
    let reply = apply(&mut tx, machine_id, epoch, frame, now).await?;
    tx.commit().await?;
    Ok(reply)
}

async fn apply(
    tx: &mut SqliteConnection,
    machine_id: &str,
    epoch: i64,
    frame: AgentFrame,
    now: i64,
) -> Result<Option<ControllerFrame>> {
    match frame {
        AgentFrame::Accept { job_id } => {
            let Some(row) = job_row(tx, machine_id, &job_id).await? else {
                return Ok(None);
            };
            match parse_state(row.get("state"))? {
                JobState::Canceled | JobState::Failed => {
                    return Ok(Some(ControllerFrame::Cancel { job_id }));
                }
                _ => renew(tx, machine_id, &job_id, epoch, now).await?,
            }
        }
        AgentFrame::Heartbeat(beat) => {
            for job_id in beat.active_jobs.iter().take(256) {
                renew(tx, machine_id, job_id, epoch, now).await?;
            }
        }
        AgentFrame::Reject {
            job_id,
            code,
            message,
        } => reject(tx, machine_id, &job_id, code, message, now).await?,
        AgentFrame::Progress { job_id, gap, lines } => {
            let Some(row) = job_row(tx, machine_id, &job_id).await? else {
                return Ok(None);
            };
            if !row.get::<bool, _>("agent_open") {
                return Ok(None);
            }
            let mut next: i64 = row.get("log_next_seq");
            let mut lost = gap;
            for mut line in lines {
                let Ok(seq) = i64::try_from(line.seq) else {
                    continue;
                };
                if seq < next || seq == i64::MAX {
                    continue;
                }
                lost |= seq > next;
                line.text
                    .truncate(line.text.floor_char_boundary(MAX_LOG_LINE));
                let stream = serde_json::to_value(line.stream)?;
                sqlx::query("INSERT INTO machine_job_logs VALUES (?, ?, ?, ?)")
                    .bind(&job_id)
                    .bind(seq)
                    .bind(stream.as_str().context("log stream name")?)
                    .bind(line.text)
                    .execute(&mut *tx)
                    .await?;
                next = seq + 1;
            }
            sqlx::query("DELETE FROM machine_job_logs WHERE job_id = ? AND seq < ?")
                .bind(&job_id)
                .bind(next.saturating_sub(LOG_RETENTION))
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "UPDATE machine_jobs SET log_next_seq = ?, log_gap = log_gap OR ?
                 WHERE job_id = ?",
            )
            .bind(next)
            .bind(lost)
            .bind(&job_id)
            .execute(&mut *tx)
            .await?;
            renew(tx, machine_id, &job_id, epoch, now).await?;
        }
        AgentFrame::Result {
            job_id,
            attempt,
            generation,
            result,
        } => {
            // An unknown job has nothing to record; ack so it is not resent.
            if let Some(row) = job_row(tx, machine_id, &job_id).await? {
                let view = JobView {
                    state: parse_state(row.get("state"))?,
                    attempt: u32::try_from(row.get::<i64, _>("attempt"))?,
                    generation: u64::try_from(row.get::<i64, _>("generation"))?,
                };
                let spec: JobSpec = serde_json::from_str(row.get("spec_json"))?;
                let result = checked(&spec, result);
                if let Disposition::Apply(state) = judge_result(view, attempt, generation, &result)
                {
                    finish(tx, &job_id, state, &result).await?;
                }
                sqlx::query("UPDATE machine_jobs SET agent_open = 0 WHERE job_id = ?")
                    .bind(&job_id)
                    .execute(tx)
                    .await?;
            }
            return Ok(Some(ControllerFrame::Ack { job_id }));
        }
        AgentFrame::Hello(_) | AgentFrame::Inventory(_) | AgentFrame::Error(_) => {}
    }
    Ok(None)
}

async fn job_row(
    tx: &mut SqliteConnection,
    machine_id: &str,
    job_id: &str,
) -> Result<Option<SqliteRow>> {
    Ok(sqlx::query(
        "SELECT state, attempt, generation, spec_json, agent_open, log_next_seq
         FROM machine_jobs WHERE job_id = ? AND server_id = ?",
    )
    .bind(job_id)
    .bind(machine_id)
    .fetch_optional(tx)
    .await?)
}

/// The agent reports it holds the job.
async fn renew(
    tx: &mut SqliteConnection,
    machine_id: &str,
    job_id: &str,
    epoch: i64,
    now: i64,
) -> Result<()> {
    sqlx::query(
        "UPDATE machine_jobs SET state = 'running', sent_epoch = ?, lease_expires_ms = ?
         WHERE job_id = ? AND server_id = ? AND state IN ('assigned','running','reconciling')",
    )
    .bind(epoch)
    .bind(now + LEASE_MS)
    .bind(job_id)
    .bind(machine_id)
    .execute(tx)
    .await?;
    Ok(())
}

async fn reject(
    tx: &mut SqliteConnection,
    machine_id: &str,
    job_id: &str,
    code: RejectCode,
    message: String,
    now: i64,
) -> Result<()> {
    let Some(row) = job_row(tx, machine_id, job_id).await? else {
        return Ok(());
    };
    let state = parse_state(row.get("state"))?;
    if matches!(code, RejectCode::NoSlot | RejectCode::LowDisk) {
        // A reconciling job may already be on the agent; its lease re-offers it.
        if state == JobState::Assigned {
            sqlx::query(
                "UPDATE machine_jobs SET state = 'queued', agent_open = 0, sent_epoch = NULL,
                     lease_expires_ms = NULL, not_before_ms = ? WHERE job_id = ?",
            )
            .bind(now + BACKOFF_MS)
            .bind(job_id)
            .execute(tx)
            .await?;
        }
        return Ok(());
    }
    let result = match code {
        RejectCode::Superseded => JobResult::Canceled,
        _ => JobResult::Failed {
            code: FailureCode::Build,
            message: format!("agent rejected the job ({code:?}): {}", clip(message)),
        },
    };
    let next = match result {
        JobResult::Canceled => JobState::Canceled,
        _ => JobState::Failed,
    };
    if matches!(state, JobState::Assigned | JobState::Reconciling) {
        finish(tx, job_id, next, &result).await?;
    }
    sqlx::query("UPDATE machine_jobs SET agent_open = 0 WHERE job_id = ?")
        .bind(job_id)
        .execute(tx)
        .await?;
    Ok(())
}

/// Refuse an artifact that is not the one asked for.
fn checked(spec: &JobSpec, result: JobResult) -> JobResult {
    match result {
        JobResult::Succeeded { artifact }
            if artifact.job_id != spec.job_id
                || artifact.repository != spec.build.repository
                || artifact.platform != spec.build.platform
                || artifact.source_commit != spec.build.source_commit
                || !hoplet_agent_protocol::is_image_digest(&artifact.digest) =>
        {
            JobResult::Failed {
                code: FailureCode::Build,
                message: "agent reported an artifact that does not match the job".into(),
            }
        }
        JobResult::Failed { code, message } => JobResult::Failed {
            code,
            message: clip(message),
        },
        other => other,
    }
}

fn clip(mut message: String) -> String {
    message.truncate(message.floor_char_boundary(MAX_LOG_LINE));
    message
}

async fn finish(
    tx: &mut SqliteConnection,
    job_id: &str,
    state: JobState,
    result: &JobResult,
) -> Result<()> {
    let state = serde_json::to_value(state)?;
    sqlx::query("UPDATE machine_jobs SET state = ?, result_json = ? WHERE job_id = ?")
        .bind(state.as_str().context("job state name")?)
        .bind(serde_json::to_string(result)?)
        .bind(job_id)
        .execute(tx)
        .await?;
    Ok(())
}

fn parse_state(state: String) -> Result<JobState> {
    Ok(serde_json::from_value(state.into())?)
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use hoplet_agent_protocol::{Artifact, BuildLimits, Heartbeat, LogStream};
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

    use super::*;

    async fn setup() -> (tempfile::TempDir, SqlitePool) {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("db").display());
        let options = SqliteConnectOptions::from_str(&url)
            .unwrap()
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);
        let db = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO organizations(id,name,slug) VALUES ('o','O','o');
             INSERT INTO servers(id,org_id,name) VALUES ('m','o','local');
             INSERT INTO projects(id,org_id,name,slug) VALUES ('p','o','P','p');
             INSERT INTO machine_grants VALUES ('o','m','p');
             UPDATE machine_state SET session_epoch = 1;",
        )
        .execute(&db)
        .await
        .unwrap();
        std::fs::write(dir.path().join("src.tar.zst"), b"src").unwrap();
        (dir, db)
    }

    fn job(dir: &tempfile::TempDir, deployment: &str) -> NewJob {
        NewJob {
            machine_id: "m".into(),
            deployment_id: deployment.into(),
            generation: 1,
            build: BuildPayload {
                project_id: "p".into(),
                source_commit: "abcdef0".into(),
                archive_sha256: "a".repeat(64),
                archive_bytes: 3,
                dockerfile: "Dockerfile".into(),
                platform: "linux/amd64".into(),
                repository: "localhost:5000/p/web".into(),
                build_args: Default::default(),
                limits: BuildLimits {
                    memory_mb: 512,
                    cpu_millis: 1000,
                    timeout_ms: 60_000,
                    max_source_bytes: 1 << 20,
                },
            },
            source: dir.path().join("src.tar.zst"),
            deadline: Duration::from_secs(600),
        }
    }

    async fn offered(db: &SqlitePool, epoch: u64) -> JobSpec {
        match next_offer(db, "m", epoch).await.unwrap() {
            Some(ControllerFrame::Offer(offer)) => offer.job,
            other => panic!("expected an offer, got {other:?}"),
        }
    }

    fn success(spec: &JobSpec) -> AgentFrame {
        AgentFrame::Result {
            job_id: spec.job_id.clone(),
            attempt: spec.attempt,
            generation: spec.generation,
            result: JobResult::Succeeded {
                artifact: Artifact {
                    repository: spec.build.repository.clone(),
                    digest: format!("sha256:{}", "b".repeat(64)),
                    platform: spec.build.platform.clone(),
                    source_commit: spec.build.source_commit.clone(),
                    job_id: spec.job_id.clone(),
                },
            },
        }
    }

    async fn send(db: &SqlitePool, epoch: u64, frame: AgentFrame) -> Option<ControllerFrame> {
        handle_frame(db, "m", epoch, frame).await.unwrap()
    }

    async fn new_session(db: &SqlitePool, epoch: i64) {
        sqlx::query("UPDATE machine_state SET session_epoch = ?")
            .bind(epoch)
            .execute(db)
            .await
            .unwrap();
    }

    async fn state(db: &SqlitePool, id: &str) -> String {
        sqlx::query_scalar("SELECT state FROM machine_jobs WHERE job_id = ?")
            .bind(id)
            .fetch_one(db)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn machines_authority_loss_cancels_inflight() {
        for change in [
            "DELETE FROM machine_grants WHERE server_id = 'm'",
            "UPDATE machine_state SET can_build = 0 WHERE server_id = 'm'",
            "UPDATE machine_state SET lifecycle = 'revoked' WHERE server_id = 'm'",
        ] {
            let (dir, db) = setup().await;
            let id = enqueue(&db, job(&dir, "d")).await.unwrap();
            let spec = offered(&db, 1).await;
            sqlx::query(change).execute(&db).await.unwrap();
            assert!(source_path(&db, "m", &id).await.is_err());
            send(&db, 1, success(&spec)).await;
            assert_eq!(state(&db, &id).await, "canceled");
            assert_eq!(wait(&db, &id).await.unwrap(), JobResult::Canceled);
        }
    }

    #[tokio::test]
    async fn machines_job_replay() {
        let (dir, db) = setup().await;
        let id = enqueue(&db, job(&dir, "d")).await.unwrap();
        assert_eq!(enqueue(&db, job(&dir, "d")).await.unwrap(), id);
        assert!(
            source_path(&db, "m", &id).await.is_err(),
            "not yet assigned"
        );

        let spec = offered(&db, 1).await;
        assert!(next_offer(&db, "m", 1).await.unwrap().is_none());
        assert!(source_path(&db, "m", &id).await.is_ok());
        assert!(source_path(&db, "other", &id).await.is_err());

        // Lost before the accept: the next session gets the identical offer.
        new_session(&db, 2).await;
        assert!(next_offer(&db, "m", 1).await.unwrap().is_none());
        assert_eq!(offered(&db, 2).await, spec);
        assert!(matches!(
            send(&db, 1, success(&spec)).await,
            Some(ControllerFrame::Error(e)) if e.code == ErrorCode::StaleSession
        ));
        assert_eq!(state(&db, &id).await, "assigned");

        // Running, then a new session: reconciling until the agent confirms.
        send(&db, 2, AgentFrame::Accept { job_id: id.clone() }).await;
        assert_eq!(state(&db, &id).await, "running");
        new_session(&db, 3).await;
        assert_eq!(offered(&db, 3).await, spec);
        assert_eq!(state(&db, &id).await, "reconciling");
        let beat = Heartbeat {
            free_disk_bytes: 1,
            available_slots: 0,
            active_jobs: vec![id.clone()],
        };
        send(&db, 3, AgentFrame::Heartbeat(beat)).await;
        assert_eq!(state(&db, &id).await, "running");
    }

    #[tokio::test]
    async fn machines_lost_ack() {
        let (dir, db) = setup().await;
        let id = enqueue(&db, job(&dir, "d")).await.unwrap();
        let spec = offered(&db, 1).await;
        let line = |seq| LogLine {
            seq,
            stream: LogStream::Build,
            text: format!("line {seq}"),
        };
        for lines in [vec![line(1), line(2)], vec![line(2), line(4)]] {
            let progress = AgentFrame::Progress {
                job_id: id.clone(),
                gap: false,
                lines,
            };
            send(&db, 1, progress).await;
        }
        let (gap, lines) = logs(&db, &id, 1).await.unwrap();
        assert!(gap);
        assert_eq!(lines.iter().map(|l| l.seq).collect::<Vec<_>>(), [2, 4]);
        assert_eq!(log_cursors(&db, "m").await.unwrap()[0].next_seq, 5);

        for epoch in [1, 2] {
            new_session(&db, epoch).await;
            assert!(matches!(
                send(&db, epoch as u64, success(&spec)).await,
                Some(ControllerFrame::Ack { .. })
            ));
        }
        assert!(matches!(
            wait(&db, &id).await.unwrap(),
            JobResult::Succeeded { .. }
        ));
        assert!(next_offer(&db, "m", 2).await.unwrap().is_none());
        assert_eq!(enqueue(&db, job(&dir, "d")).await.unwrap(), id);
    }

    #[tokio::test]
    async fn machines_cancel_race() {
        let (dir, db) = setup().await;
        let id = enqueue(&db, job(&dir, "d")).await.unwrap();
        let spec = offered(&db, 1).await;
        let other = enqueue(&db, job(&dir, "e")).await.unwrap();
        assert!(cancel(&db, &id).await.unwrap());
        assert!(!cancel(&db, &id).await.unwrap());
        assert_eq!(wait(&db, &id).await.unwrap(), JobResult::Canceled);
        assert_eq!(
            next_offer(&db, "m", 1).await.unwrap(),
            Some(ControllerFrame::Cancel { job_id: id.clone() })
        );
        // The slot stays held until the agent answers.
        assert!(next_offer(&db, "m", 1).await.unwrap().is_none());
        // The image arrives late: acked, never promoted.
        assert!(matches!(
            send(&db, 1, success(&spec)).await,
            Some(ControllerFrame::Ack { .. })
        ));
        assert_eq!(state(&db, &id).await, "canceled");
        assert_eq!(offered(&db, 1).await.job_id, other);
    }

    #[tokio::test]
    async fn machines_slot_race() {
        let (dir, db) = setup().await;
        for n in 0..6 {
            enqueue(&db, job(&dir, &format!("d{n}"))).await.unwrap();
        }
        sqlx::query(r#"UPDATE machine_state SET capacity_json = '{"slots":2}'"#)
            .execute(&db)
            .await
            .unwrap();
        let tasks: Vec<_> = (0..6)
            .map(|_| {
                let db = db.clone();
                tokio::spawn(async move { next_offer(&db, "m", 1).await.unwrap() })
            })
            .collect();
        let mut offers = 0;
        for task in tasks {
            offers += usize::from(task.await.unwrap().is_some());
        }
        assert_eq!(offers, 2);
    }

    #[tokio::test]
    async fn refusals_retries_and_deadlines() {
        let (dir, db) = setup().await;
        let id = enqueue(&db, job(&dir, "d")).await.unwrap();
        offered(&db, 1).await;
        let reject = |job_id: &str, code| AgentFrame::Reject {
            job_id: job_id.into(),
            code,
            message: "no".into(),
        };
        send(&db, 1, reject(&id, RejectCode::NoSlot)).await;
        assert_eq!(state(&db, &id).await, "queued");
        assert!(next_offer(&db, "m", 1).await.unwrap().is_none(), "backoff");

        // A higher generation cancels the old work.
        let mut newer = job(&dir, "d");
        newer.generation = 2;
        let second = enqueue(&db, newer.clone()).await.unwrap();
        assert_eq!(state(&db, &id).await, "canceled");
        assert!(enqueue(&db, job(&dir, "d")).await.is_err());

        // A wrong artifact is a failure, and attempts are bounded.
        let mut spec = offered(&db, 1).await;
        assert_eq!((spec.job_id.clone(), spec.attempt), (second.clone(), 2));
        spec.build.repository = "localhost:5000/other".into();
        send(&db, 1, success(&spec)).await;
        assert_eq!(state(&db, &second).await, "failed");
        newer.deadline = Duration::ZERO;
        let third = enqueue(&db, newer.clone()).await.unwrap();
        assert!(matches!(
            wait(&db, &third).await.unwrap(),
            JobResult::Failed {
                code: FailureCode::Timeout,
                ..
            }
        ));
        assert!(enqueue(&db, newer).await.is_err(), "attempts used up");
    }

    #[tokio::test]
    async fn expired_leases_and_revocation() {
        let (dir, db) = setup().await;
        let id = enqueue(&db, job(&dir, "d")).await.unwrap();
        let spec = offered(&db, 1).await;
        sqlx::query("UPDATE machine_jobs SET lease_expires_ms = 0")
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(offered(&db, 1).await, spec);
        assert_eq!(state(&db, &id).await, "reconciling");

        sqlx::query("UPDATE machine_state SET lifecycle = 'revoked'")
            .execute(&db)
            .await
            .unwrap();
        assert!(next_offer(&db, "m", 1).await.unwrap().is_none());
        assert!(source_path(&db, "m", &id).await.is_err());
        assert!(matches!(
            send(&db, 1, success(&spec)).await,
            Some(ControllerFrame::Error(e)) if e.code == ErrorCode::Revoked
        ));
        assert!(enqueue(&db, job(&dir, "e")).await.is_err());
    }
}
