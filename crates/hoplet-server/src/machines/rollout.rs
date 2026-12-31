//! Controller side of remote stateless services (Release B): start a release
//! beside the old one, check it, move traffic, then remove the old one.
//!
//! `machine_releases` is the record of what should run. The edge routes to the
//! `active` row, and [`reconcile`] makes each host match the table. Every
//! decision takes a new generation, so a host refuses commands left over from a
//! cancelled or interrupted rollout.
//!
//! A rollback is an ordinary rollout of an earlier image digest.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use async_trait::async_trait;
use hoplet_agent_protocol::{
    ContainerState, ImageRef, ObservedRelease, RegistryCredential, ReleaseSpec, ReleaseTarget,
    RuntimeAction, RuntimeReply, Secret, is_image_digest, is_repository, route_name,
};
use sqlx::{SqliteConnection, SqlitePool};
use tokio::sync::Mutex;

use crate::{
    proxy,
    runtime::LogSink,
    state::{AppState, now},
};

const HEALTH_TIMEOUT: Duration = Duration::from_secs(90);
const PROBE_TIMEOUT_MS: u32 = 3000;
const PROBE_INTERVAL: Duration = Duration::from_millis(500);
/// Tries through the edge before a healthy release is given up on.
const EDGE_ATTEMPTS: u32 = 10;
const LOG_TAIL: u32 = 40;
const RECONCILE_EVERY: Duration = Duration::from_secs(30);

/// One rollout at a time per app; reconciliation skips busy apps.
type AppLocks = HashMap<(std::path::PathBuf, String), std::sync::Weak<Mutex<()>>>;
static LOCKS: LazyLock<std::sync::Mutex<AppLocks>> = LazyLock::new(Default::default);

fn app_lock(db: &SqlitePool, app_id: &str) -> Arc<Mutex<()>> {
    let mut locks = LOCKS.lock().unwrap_or_else(|p| p.into_inner());
    locks.retain(|_, lock| lock.strong_count() > 0);
    let key = (
        db.connect_options().get_filename().to_owned(),
        app_id.to_owned(),
    );
    if let Some(lock) = locks.get(&key).and_then(std::sync::Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(key, Arc::downgrade(&lock));
    lock
}

/// What a rollout needs from a machine.
#[async_trait]
trait Host: Send + Sync {
    async fn execute(&self, machine_id: &str, action: RuntimeAction) -> Result<RuntimeReply>;
    fn ready(&self, machine_id: &str) -> bool;
    /// Reach the release the way visitors will.
    async fn probe(&self, machine_id: &str, route: &str, path: &str) -> Result<()>;
}

struct Live<'a>(&'a AppState);

#[async_trait]
impl Host for Live<'_> {
    async fn execute(&self, machine_id: &str, action: RuntimeAction) -> Result<RuntimeReply> {
        super::runtime_session::execute(self.0, machine_id, action).await
    }

    fn ready(&self, machine_id: &str) -> bool {
        super::runtime_session::ready(self.0, machine_id)
    }

    async fn probe(&self, machine_id: &str, route: &str, path: &str) -> Result<()> {
        super::edge::probe(self.0, machine_id, route, path).await
    }
}

/// The machine `app_id` runs on. `None` means this controller's own engine.
pub async fn placement(db: &SqlitePool, app_id: &str) -> Result<Option<String>> {
    let row: Option<(String, bool)> = sqlx::query_as(
        "SELECT p.server_id, p.app_id != a.id FROM apps a
         JOIN app_run_placement p ON p.app_id IN (a.id, a.parent_app_id)
         WHERE a.id = ? ORDER BY p.app_id = a.id DESC LIMIT 1",
    )
    .bind(app_id)
    .fetch_optional(db)
    .await
    .context("reading where the app runs")?;
    match row {
        Some((_, true)) => {
            bail!("preview deployments of an app that runs remotely are not supported yet")
        }
        row => Ok(row.map(|(machine, _)| machine)),
    }
}

/// Split `[host/]path[:tag]@sha256:...` into a repository the agent accepts.
/// A tag is dropped: the digest alone says what runs.
pub fn parse_image(image: &str) -> Result<ImageRef> {
    let (name, digest) = image
        .split_once('@')
        .filter(|(_, digest)| is_image_digest(digest))
        .with_context(|| {
            format!(
                "a remote machine only runs images pinned by digest. \
                 Set the image as name@sha256:..., not `{image}`"
            )
        })?;
    let name = match name.rsplit_once(':') {
        Some((repository, tag)) if !tag.contains('/') => repository,
        _ => name,
    };
    let repository = match name.split_once('/') {
        None => format!("docker.io/library/{name}"),
        Some((host, _)) if !(host.contains(['.', ':']) || host == "localhost") => {
            format!("docker.io/{name}")
        }
        _ => name.to_string(),
    };
    ensure!(is_repository(&repository), "invalid image name: {image}");
    Ok(ImageRef {
        repository,
        digest: digest.to_string(),
    })
}

/// Everything about the release that a deployment decides.
pub struct Release {
    pub app_id: String,
    pub deployment_id: String,
    pub image: ImageRef,
    pub port: u16,
    pub release_command: Option<Secret>,
    pub volumes: Vec<String>,
    pub command: Option<Vec<String>>,
    pub entrypoint: Option<Vec<String>>,
    pub env: BTreeMap<String, String>,
    pub secrets: BTreeMap<String, Secret>,
    pub credential: Option<RegistryCredential>,
    pub memory_mb: u32,
    pub cpu_millis: u32,
    pub health_path: Option<String>,
    pub health_grace_secs: u32,
}

/// Run `release` on the app's machine and move traffic to it. On failure the
/// release that was serving keeps serving.
pub async fn deploy(state: &AppState, release: Release, log: &LogSink) -> Result<()> {
    deploy_on(state, &Live(state), release, log).await
}

async fn deploy_on(
    state: &AppState,
    host: &dyn Host,
    release: Release,
    log: &LogSink,
) -> Result<()> {
    let lock = app_lock(&state.db, &release.app_id);
    let _guard = lock.lock().await;
    let db = &state.db;

    let (machine, platform): (String, Option<String>) = sqlx::query_as(
        "SELECT p.server_id, m.platform FROM app_run_placement p
         JOIN apps a ON a.id = p.app_id
         JOIN machine_grants g
           ON g.org_id = a.org_id AND g.server_id = p.server_id AND g.project_id = a.project_id
         JOIN machine_state m ON m.org_id = g.org_id AND m.server_id = g.server_id
         WHERE p.app_id = ? AND m.can_run = 1 AND m.lifecycle = 'ready'",
    )
    .bind(&release.app_id)
    .fetch_optional(db)
    .await?
    .context(
        "this project may no longer run apps on this app's machine. \
         Restore its access or change where the app runs",
    )?;
    ensure!(
        host.ready(&machine),
        "this app's machine is not connected. Bring it back or change where the app runs"
    );
    let platform = platform.context("the machine has not reported its platform yet")?;

    let route = route_name(&release.app_id, &release.deployment_id);
    let reference = release.image.reference();
    let mut tx = db.begin().await?;
    let generation = next_generation(&mut tx, &release.app_id).await?;
    sqlx::query(
        "INSERT INTO machine_releases
             (deployment_id, app_id, server_id, generation, image_ref, route_name, state)
         VALUES (?, ?, ?, ?, ?, ?, 'preparing')",
    )
    .bind(&release.deployment_id)
    .bind(&release.app_id)
    .bind(&machine)
    .bind(generation as i64)
    .bind(&reference)
    .bind(&route)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let target = ReleaseTarget {
        service_id: release.app_id.clone(),
        release_id: release.deployment_id.clone(),
        generation,
    };
    let result = async {
        start(host, &machine, &target, &platform, &release, log).await?;
        check_edge(host, &machine, &target, &route, &release, log).await?;
        switch(state, &machine, &target, &release, log).await
    }
    .await;
    if let Err(e) = result {
        tail(host, &machine, &target, log).await;
        if let Err(cleanup) = abort_locked(db, host, &release.deployment_id).await {
            log.line(
                "deploy",
                format!("The failed release is still on the machine for now: {cleanup:#}"),
            )
            .await;
        }
        return Err(e);
    }

    // Traffic has moved. What is left over is removed now or by `reconcile`.
    if let Err(e) = remove_stale(db, host, &machine, &release.app_id, generation).await {
        log.line(
            "deploy",
            format!("The previous release will be removed later: {e:#}"),
        )
        .await;
    }
    Ok(())
}

/// Create and start the container, then wait until it answers on its host.
async fn start(
    host: &dyn Host,
    machine: &str,
    target: &ReleaseTarget,
    platform: &str,
    release: &Release,
    log: &LogSink,
) -> Result<()> {
    log.enter("start");
    log.line("deploy", "Preparing the release on the remote machine")
        .await;
    let spec = ReleaseSpec {
        image: release.image.clone(),
        platform: platform.to_string(),
        port: release.port,
        command: release.command.clone(),
        release_command: release.release_command.clone(),
        volumes: release.volumes.clone(),
        entrypoint: release.entrypoint.clone(),
        env: release.env.clone(),
        // A release never changes, so its secrets' revision is its own id.
        secrets_revision: release.deployment_id.clone(),
        memory_mb: release.memory_mb,
        cpu_millis: release.cpu_millis,
    };
    host.execute(
        machine,
        RuntimeAction::Prepare {
            target: target.clone(),
            spec,
            secrets: release.secrets.clone(),
            credential: release.credential.clone(),
        },
    )
    .await
    .context("preparing the release")?;
    host.execute(
        machine,
        RuntimeAction::Start {
            target: target.clone(),
        },
    )
    .await
    .context("starting the release")?;

    log.enter("health_check");
    let path = release.health_path.as_deref().unwrap_or("/");
    let timeout = HEALTH_TIMEOUT + Duration::from_secs(release.health_grace_secs.into());
    log.line("deploy", format!("Waiting for GET {path}")).await;
    let begin = Instant::now();
    let (mut passes, mut last) = (0, None);
    loop {
        let reply = host
            .execute(
                machine,
                RuntimeAction::Probe {
                    target: target.clone(),
                    path: path.to_string(),
                    timeout_ms: PROBE_TIMEOUT_MS,
                },
            )
            .await;
        // Without a health path, any HTTP answer shows the process is serving.
        let ok = match reply {
            Ok(RuntimeReply::Probe { status }) => {
                last = Some(status);
                status < 400 || release.health_path.is_none()
            }
            _ => false,
        };
        passes = if ok { passes + 1 } else { 0 };
        if passes >= 2 {
            return Ok(());
        }
        if !ok
            && let Some(found) = observe(host, machine, target).await
            && found.state == ContainerState::Stopped
        {
            bail!(
                "the container exited{} before it became healthy",
                found
                    .exit_code
                    .map(|c| format!(" with code {c}"))
                    .unwrap_or_default()
            );
        }
        if begin.elapsed() > timeout {
            match last {
                Some(status) => bail!("GET {path} returned HTTP {status} (expected 2xx/3xx)"),
                None => bail!(
                    "nothing answered on port {} within {}s. Check that the app serves HTTP on 0.0.0.0",
                    release.port,
                    timeout.as_secs()
                ),
            }
        }
        tokio::time::sleep(PROBE_INTERVAL).await;
    }
}

/// Open the gateway to the release and check the path visitors will take.
async fn check_edge(
    host: &dyn Host,
    machine: &str,
    target: &ReleaseTarget,
    route: &str,
    release: &Release,
    log: &LogSink,
) -> Result<()> {
    log.enter("route");
    let reply = host
        .execute(
            machine,
            RuntimeAction::Expose {
                target: target.clone(),
            },
        )
        .await
        .context("exposing the release")?;
    ensure!(
        matches!(&reply, RuntimeReply::Exposed { route_name } if route_name == route),
        "the machine exposed an unexpected route"
    );
    let path = release.health_path.as_deref().unwrap_or("/");
    let mut attempt = 1;
    loop {
        match host.probe(machine, route, path).await {
            Ok(()) => return Ok(()),
            Err(e) if attempt >= EDGE_ATTEMPTS => {
                return Err(e.context(
                    "the release is healthy on its machine but the proxy cannot reach it",
                ));
            }
            Err(_) => {}
        }
        attempt += 1;
        tokio::time::sleep(PROBE_INTERVAL).await;
    }
}

/// Make the release the live one, and put the old one back if the proxy
/// cannot be updated.
async fn switch(
    state: &AppState,
    machine: &str,
    target: &ReleaseTarget,
    release: &Release,
    log: &LogSink,
) -> Result<()> {
    let db = &state.db;
    let (app, deployment) = (&release.app_id, &release.deployment_id);
    let mut tx = db.begin().await?;
    let previous: Option<String> =
        sqlx::query_scalar("SELECT current_deployment_id FROM apps WHERE id = ?")
            .bind(app)
            .fetch_one(&mut *tx)
            .await?;
    let previous = previous.filter(|p| p != deployment);
    let previous_release: Option<String> = sqlx::query_scalar(
        "UPDATE machine_releases SET state = 'retired'
         WHERE app_id = ? AND state = 'active' RETURNING deployment_id",
    )
    .bind(app)
    .fetch_optional(&mut *tx)
    .await?;
    let promoted = sqlx::query(
        "UPDATE machine_releases SET state = 'active'
         WHERE deployment_id = ?1 AND state = 'preparing'
           AND EXISTS (SELECT 1 FROM app_run_placement
                       WHERE app_id = ?2 AND server_id = ?3 AND generation = ?4)",
    )
    .bind(deployment)
    .bind(app)
    .bind(machine)
    .bind(target.generation as i64)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let finished = sqlx::query(
        "UPDATE deployments SET status = 'running', finished_at = ?
         WHERE id = ? AND status = 'deploying'",
    )
    .bind(now())
    .bind(deployment)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    ensure!(
        promoted == 1 && finished == 1,
        "the deployment was replaced or cancelled before it could go live"
    );
    if let Some(previous) = &previous {
        sqlx::query(
            "UPDATE deployments SET status = 'superseded' WHERE id = ? AND status = 'running'",
        )
        .bind(previous)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE apps SET status = 'running', current_deployment_id = ?, restart_count = 0,
                sleeping = 0, secrets_restart_needed = 0, config_restart_needed = 0,
                last_crash_at = NULL, last_crash_reason = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(deployment)
    .bind(now())
    .bind(app)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let Err(error) = proxy::sync(state).await else {
        log.line("deploy", "Traffic moved to the new release").await;
        return Ok(());
    };
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE machine_releases SET state = 'preparing' WHERE deployment_id = ?")
        .bind(deployment)
        .execute(&mut *tx)
        .await?;
    if let Some(old) = &previous_release {
        sqlx::query("UPDATE machine_releases SET state = 'active' WHERE deployment_id = ?")
            .bind(old)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE deployments SET status = 'deploying' WHERE id = ?")
        .bind(deployment)
        .execute(&mut *tx)
        .await?;
    if let Some(previous) = &previous {
        sqlx::query(
            "UPDATE deployments SET status = 'running' WHERE id = ? AND status = 'superseded'",
        )
        .bind(previous)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE apps SET status = CASE WHEN ? IS NULL THEN 'deploying' ELSE 'running' END, current_deployment_id = ? WHERE id = ?")
        .bind(&previous)
        .bind(&previous)
        .bind(app)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    if let Err(e) = proxy::sync(state).await {
        tracing::warn!(error = %format!("{e:#}"), "proxy not restored after a failed rollout");
    }
    Err(error.context("the proxy could not be updated, so the previous release stays live"))
}

/// Give up on a release that never went live. Does nothing for any other
/// deployment.
pub async fn abort(state: &AppState, deployment_id: &str) -> Result<()> {
    let app: Option<String> =
        sqlx::query_scalar("SELECT app_id FROM machine_releases WHERE deployment_id = ?")
            .bind(deployment_id)
            .fetch_optional(&state.db)
            .await?;
    let Some(app) = app else {
        return Ok(());
    };
    let lock = app_lock(&state.db, &app);
    let _guard = lock.lock().await;
    abort_locked(&state.db, &Live(state), deployment_id).await
}

async fn abort_locked(db: &SqlitePool, host: &dyn Host, deployment_id: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    let row: Option<(String, String)> = sqlx::query_as(
        "UPDATE machine_releases SET state = 'failed'
         WHERE deployment_id = ? AND state = 'preparing' RETURNING app_id, server_id",
    )
    .bind(deployment_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((app, machine)) = row else {
        return Ok(());
    };
    // Fences any command of the abandoned rollout that is still on the way.
    let generation = next_generation(&mut tx, &app).await?;
    tx.commit().await?;
    if !host.ready(&machine) {
        bail!("its machine is not connected");
    }
    remove_release(
        host,
        &machine,
        ReleaseTarget {
            service_id: app,
            release_id: deployment_id.to_string(),
            generation,
        },
    )
    .await
}

/// Keep the release and its gateway binding while asleep. The app lock orders
/// transitions with promotion and reconciliation. A failed wake stays asleep.
pub async fn set_sleeping(
    state: &AppState,
    app: &str,
    deployment: &str,
    sleep: bool,
) -> Result<()> {
    let lock = app_lock(&state.db, app);
    let _guard = lock.lock().await;
    let (machine, route, path, sleeping): (String, String, Option<String>, bool) = sqlx::query_as(
        "SELECT r.server_id,r.route_name,a.health_path,a.sleeping FROM apps a
         JOIN machine_releases r ON r.app_id=a.id AND r.deployment_id=a.current_deployment_id
         WHERE a.id=? AND r.deployment_id=? AND r.state='active' AND a.status='running'",
    )
    .bind(app)
    .bind(deployment)
    .fetch_one(&state.db)
    .await?;
    if sleeping == sleep {
        return Ok(());
    }
    let target = ReleaseTarget {
        service_id: app.into(),
        release_id: deployment.into(),
        generation: latest_generation(&mut *state.db.acquire().await?, app).await?,
    };
    let host = Live(state);
    if sleep {
        host.execute(&machine, RuntimeAction::Stop { target })
            .await?;
    } else {
        super::runtime_session::gateway(state, &machine)?;
        host.execute(&machine, RuntimeAction::Start { target })
            .await?;
        for attempt in 1..=EDGE_ATTEMPTS {
            match host
                .probe(&machine, &route, path.as_deref().unwrap_or("/"))
                .await
            {
                Ok(()) => break,
                Err(e) if attempt == EDGE_ATTEMPTS => return Err(e),
                Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
            }
        }
    }
    let changed = sqlx::query(
        "UPDATE apps SET sleeping=?, last_request_at=?, updated_at=?
         WHERE id=? AND current_deployment_id=? AND status='running'",
    )
    .bind(sleep)
    .bind(state.idle.last_request_at(app).unwrap_or_else(now))
    .bind(now())
    .bind(app)
    .bind(deployment)
    .execute(&state.db)
    .await?;
    ensure!(
        changed.rows_affected() == 1,
        "deployment changed during activation"
    );
    Ok(())
}

/// Take a remote app down, for stop and delete. Does nothing for an app that
/// never ran remotely.
pub async fn remove(state: &AppState, app_id: &str) -> Result<()> {
    remove_on(state, &Live(state), app_id).await
}

async fn remove_on(state: &AppState, host: &dyn Host, app_id: &str) -> Result<()> {
    let lock = app_lock(&state.db, app_id);
    let _guard = lock.lock().await;
    // Never claim evacuation for a revoked host that cannot confirm removal.
    let revoked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM machine_releases r JOIN machine_state m ON m.server_id=r.server_id
         WHERE r.app_id=? AND r.evacuated=0 AND m.lifecycle='revoked')",
    ).bind(app_id).fetch_one(&state.db).await?;
    ensure!(!revoked, "cannot verify evacuation on a revoked machine");
    let machines: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT r.server_id FROM machine_releases r
         JOIN machine_state m ON m.server_id = r.server_id
         WHERE r.app_id = ? AND r.evacuated = 0 AND m.lifecycle != 'revoked'",
    )
    .bind(app_id)
    .fetch_all(&state.db)
    .await?;
    let mut tx = state.db.begin().await?;
    let changed = sqlx::query(
        "UPDATE machine_releases SET state = 'retired'
         WHERE app_id = ? AND state IN ('preparing', 'active')",
    )
    .bind(app_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let generation = if changed > 0 {
        next_generation(&mut tx, app_id).await?
    } else {
        latest_generation(&mut tx, app_id).await?
    };
    tx.commit().await?;
    if changed > 0 {
        proxy::sync(state).await.context("updating the proxy")?;
    }
    for machine in machines {
        ensure!(
            host.ready(&machine),
            "the machine running this app is not connected"
        );
        remove_stale(&state.db, host, &machine, app_id, generation).await?;
        ensure!(
            inventory(host, &machine, Some(app_id)).await?.is_empty(),
            "the machine still reports releases for this app"
        );
        sqlx::query(
            "UPDATE machine_releases SET evacuated = 1
             WHERE app_id = ? AND server_id = ? AND generation <= ?
             AND state IN ('failed', 'retired')",
        )
        .bind(app_id)
        .bind(&machine)
        .bind(generation as i64)
        .execute(&state.db)
        .await?;
    }
    Ok(())
}

/// Mark the remote release retired when an app goes live on this controller.
/// Call inside the transaction that switches it.
pub async fn retire_active(tx: &mut SqliteConnection, app_id: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE machine_releases SET state = 'retired' WHERE app_id = ? AND state = 'active'",
    )
    .bind(app_id)
    .execute(tx)
    .await?;
    Ok(())
}

/// At startup nothing is rolling out, so an unfinished release never will.
/// [`reconcile`] removes it once its machine connects.
pub async fn recover(db: &SqlitePool) -> sqlx::Result<()> {
    sqlx::query("UPDATE machine_releases SET state = 'failed' WHERE state = 'preparing'")
        .execute(db)
        .await?;
    Ok(())
}

/// Keep connected machines matching `machine_releases` until shutdown.
pub async fn reconcile_loop(state: AppState) {
    let mut shutdown = state.deploys.subscribe_shutdown();
    // Releases already reported down, so one outage raises one alert.
    let mut down = std::collections::HashSet::new();
    loop {
        let machines: Vec<String> = sqlx::query_scalar(
            "SELECT server_id FROM machine_releases
                 UNION SELECT server_id FROM machine_removals",
        )
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        for machine in machines {
            match reconcile(&state.db, &Live(&state), &machine).await {
                Ok(seen) => {
                    if let Err(e) = crate::watch::record_remote(&state, seen, &mut down).await {
                        tracing::warn!(%machine, error = %format!("{e:#}"), "recording releases");
                    }
                }
                Err(e) => {
                    tracing::warn!(%machine, error = %format!("{e:#}"), "reconciling releases");
                }
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(RECONCILE_EVERY) => {}
            _ = shutdown.wait_for(|&s| s) => return,
        }
    }
}

/// How a live release was found on its host, before any repair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sighting {
    pub app_id: String,
    pub release_id: String,
    pub condition: Condition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Running,
    Down {
        exit_code: Option<i64>,
        oom_killed: bool,
    },
    Missing,
}

/// Remove releases that lost their place, and bring live ones back up. Only
/// releases recorded here are touched. An app that was stopped is never
/// started again, whatever state its release was left in.
async fn reconcile(db: &SqlitePool, host: &dyn Host, machine: &str) -> Result<Vec<Sighting>> {
    let mut sightings = Vec::new();
    if !host.ready(machine) {
        return Ok(sightings);
    }
    let found = inventory(host, machine, None).await?;
    remove_orphans(db, host, machine, &found).await?;
    let present: std::collections::HashSet<String> =
        found.iter().map(|r| r.release_id.clone()).collect();
    for found in found {
        let lock = app_lock(db, &found.service_id);
        let Ok(_guard) = lock.try_lock() else {
            continue;
        };
        let wanted: Option<String> = sqlx::query_scalar(
            "SELECT CASE WHEN r.state = 'active' AND a.status = 'stopped'
                         THEN 'retired' WHEN r.state='active' AND a.sleeping=1 THEN 'sleeping' ELSE r.state END
             FROM machine_releases r JOIN apps a ON a.id = r.app_id
             WHERE r.deployment_id = ? AND r.app_id = ? AND r.server_id = ?",
        )
        .bind(&found.release_id)
        .bind(&found.service_id)
        .bind(machine)
        .fetch_optional(db)
        .await?;
        let Some(wanted) = wanted else {
            continue;
        };
        let generation = latest_generation(&mut *db.acquire().await?, &found.service_id).await?;
        if wanted == "active" {
            let condition = match found.state {
                ContainerState::Running => Some(Condition::Running),
                ContainerState::Stopped | ContainerState::Restarting => Some(Condition::Down {
                    oom_killed: found.oom_killed,
                    exit_code: found.exit_code,
                }),
                ContainerState::Created => None,
            };
            if let Some(condition) = condition {
                sightings.push(Sighting {
                    app_id: found.service_id.clone(),
                    release_id: found.release_id.clone(),
                    condition,
                });
            }
        }
        let target = ReleaseTarget {
            service_id: found.service_id,
            release_id: found.release_id,
            generation,
        };
        let repair = async {
            match wanted.as_str() {
                "sleeping" if found.state == ContainerState::Running => {
                    host.execute(
                        machine,
                        RuntimeAction::Stop {
                            target: target.clone(),
                        },
                    )
                    .await?;
                }
                "retired" | "failed" => remove_release(host, machine, target.clone()).await?,
                "active" => {
                    if matches!(
                        found.state,
                        ContainerState::Created | ContainerState::Stopped
                    ) {
                        let target = target.clone();
                        host.execute(machine, RuntimeAction::Start { target })
                            .await?;
                    }
                    if !found.exposed {
                        let target = target.clone();
                        host.execute(machine, RuntimeAction::Expose { target })
                            .await?;
                    }
                }
                _ => {}
            }
            anyhow::Ok(())
        };
        if let Err(e) = repair.await {
            tracing::warn!(app = %target.service_id, error = %format!("{e:#}"), "repairing a release");
        }
    }

    // Live releases the host did not list. Asked again under the app's lock,
    // since a rollout may have finished after the first answer.
    let live: Vec<(String, String)> = sqlx::query_as(
        "SELECT app_id, deployment_id FROM machine_releases
         WHERE server_id = ? AND state = 'active'",
    )
    .bind(machine)
    .fetch_all(db)
    .await?;
    for (app_id, release_id) in live {
        if present.contains(&release_id) {
            continue;
        }
        let lock = app_lock(db, &app_id);
        let Ok(_guard) = lock.try_lock() else {
            continue;
        };
        let action = RuntimeAction::Inspect {
            service_id: Some(app_id.clone()),
        };
        if let RuntimeReply::Inventory {
            releases,
            truncated: false,
        } = host.execute(machine, action).await?
            && !releases.iter().any(|r| r.release_id == release_id)
        {
            sightings.push(Sighting {
                app_id,
                release_id,
                condition: Condition::Missing,
            });
        }
    }
    Ok(sightings)
}

/// Take down releases of deleted apps, and forget those already gone.
async fn remove_orphans(
    db: &SqlitePool,
    host: &dyn Host,
    machine: &str,
    found: &[ObservedRelease],
) -> Result<()> {
    let orphans: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT release_id, app_id, generation FROM machine_removals
         WHERE server_id = ?1 AND app_id NOT IN (SELECT id FROM apps)",
    )
    .bind(machine)
    .fetch_all(db)
    .await?;
    for (release_id, service_id, generation) in orphans {
        if found.iter().any(|r| r.release_id == release_id) {
            let target = ReleaseTarget {
                service_id,
                release_id: release_id.clone(),
                generation: generation as u64,
            };
            if let Err(e) = remove_release(host, machine, target).await {
                tracing::warn!(%release_id, error = %format!("{e:#}"), "removing a deleted app's release");
            }
        } else {
            // A cut-off list proves nothing about what is missing from it.
            let action = RuntimeAction::Inspect {
                service_id: Some(service_id),
            };
            if let RuntimeReply::Inventory {
                releases,
                truncated: false,
            } = host.execute(machine, action).await?
                && !releases.iter().any(|r| r.release_id == release_id)
            {
                sqlx::query("DELETE FROM machine_removals WHERE release_id = ?")
                    .bind(&release_id)
                    .execute(db)
                    .await?;
            }
        }
    }
    Ok(())
}

/// A generation above everything any host can have seen for this app.
async fn next_generation(tx: &mut SqliteConnection, app_id: &str) -> Result<u64> {
    let next: Option<i64> = sqlx::query_scalar(
        "UPDATE app_run_placement SET generation = 1 + MAX(generation,
             (SELECT COALESCE(MAX(generation), 0) FROM machine_releases WHERE app_id = ?1))
         WHERE app_id = ?1 RETURNING generation",
    )
    .bind(app_id)
    .fetch_optional(&mut *tx)
    .await?;
    match next {
        Some(next) => Ok(next as u64),
        // The app moved back to this controller: nothing newer can be sent.
        None => latest_generation(tx, app_id).await,
    }
}

async fn latest_generation(tx: &mut SqliteConnection, app_id: &str) -> Result<u64> {
    let latest: i64 = sqlx::query_scalar(
        "SELECT MAX(
             COALESCE((SELECT generation FROM app_run_placement WHERE app_id = ?1), 0),
             COALESCE((SELECT MAX(generation) FROM machine_releases WHERE app_id = ?1), 0))",
    )
    .bind(app_id)
    .fetch_one(tx)
    .await?;
    Ok(latest as u64)
}

async fn inventory(
    host: &dyn Host,
    machine: &str,
    app_id: Option<&str>,
) -> Result<Vec<ObservedRelease>> {
    let service_id = app_id.map(str::to_string);
    match host
        .execute(machine, RuntimeAction::Inspect { service_id })
        .await?
    {
        RuntimeReply::Inventory {
            releases,
            truncated: false,
        } => Ok(releases),
        RuntimeReply::Inventory { .. } => bail!("incomplete machine inventory"),
        _ => Err(anyhow!("the machine sent an unexpected reply")),
    }
}

async fn observe(
    host: &dyn Host,
    machine: &str,
    target: &ReleaseTarget,
) -> Option<ObservedRelease> {
    inventory(host, machine, Some(&target.service_id))
        .await
        .ok()?
        .into_iter()
        .find(|r| r.release_id == target.release_id)
}

/// Remove every release of the app on `machine` that is not the live one.
async fn remove_stale(
    db: &SqlitePool,
    host: &dyn Host,
    machine: &str,
    app_id: &str,
    generation: u64,
) -> Result<()> {
    let active: Option<String> = sqlx::query_scalar(
        "SELECT deployment_id FROM machine_releases
         WHERE app_id = ? AND server_id = ? AND state = 'active'",
    )
    .bind(app_id)
    .bind(machine)
    .fetch_optional(db)
    .await?;
    for found in inventory(host, machine, Some(app_id)).await? {
        if Some(&found.release_id) != active.as_ref() {
            let target = ReleaseTarget {
                service_id: found.service_id,
                release_id: found.release_id,
                generation,
            };
            remove_release(host, machine, target).await?;
        }
    }
    Ok(())
}

async fn remove_release(host: &dyn Host, machine: &str, target: ReleaseTarget) -> Result<()> {
    let unexpose = RuntimeAction::Unexpose {
        target: target.clone(),
    };
    host.execute(machine, unexpose).await?;
    // Lets the process finish what it is doing; removal does not depend on it.
    let stop = RuntimeAction::Stop {
        target: target.clone(),
    };
    let _ = host.execute(machine, stop).await;
    host.execute(machine, RuntimeAction::Remove { target })
        .await?;
    Ok(())
}

async fn tail(host: &dyn Host, machine: &str, target: &ReleaseTarget, log: &LogSink) {
    let action = RuntimeAction::Logs {
        service_id: target.service_id.clone(),
        release_id: target.release_id.clone(),
        tail: LOG_TAIL,
    };
    if let Ok(RuntimeReply::Logs { lines, .. }) = host.execute(machine, action).await {
        for line in lines {
            log.line("app", line).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use tokio::sync::mpsc;

    use super::*;
    use crate::state::test_support::test_state;

    #[derive(Default)]
    struct FakeHost {
        /// release id to (generation, running, exposed)
        releases: StdMutex<BTreeMap<String, (u64, bool, bool)>>,
        seen: StdMutex<u64>,
        offline: bool,
        crashes: bool,
        edge_down: bool,
    }

    impl FakeHost {
        fn ids(&self) -> Vec<String> {
            self.releases.lock().unwrap().keys().cloned().collect()
        }

        fn observed(&self, id: &str, r: &(u64, bool, bool)) -> ObservedRelease {
            ObservedRelease {
                service_id: "a1".into(),
                release_id: id.into(),
                generation: r.0,
                spec_hash: String::new(),
                image: String::new(),
                state: if r.1 {
                    ContainerState::Running
                } else {
                    ContainerState::Stopped
                },
                health: None,
                oom_killed: false,
                exit_code: None,
                exposed: r.2,
            }
        }
    }

    #[async_trait]
    impl Host for FakeHost {
        async fn execute(&self, _: &str, action: RuntimeAction) -> Result<RuntimeReply> {
            if let Some(target) = action.mutation() {
                let mut seen = self.seen.lock().unwrap();
                ensure!(target.generation >= *seen, "superseded");
                *seen = target.generation;
            }
            let mut releases = self.releases.lock().unwrap();
            let set = |releases: &mut BTreeMap<String, (u64, bool, bool)>,
                       id: &str,
                       change: fn(&mut (u64, bool, bool))| {
                releases.get_mut(id).map(change).context("not found")
            };
            Ok(match action {
                RuntimeAction::Prepare { target, .. } => {
                    releases.insert(target.release_id, (target.generation, false, false));
                    RuntimeReply::Removed
                }
                RuntimeAction::Start { target } => {
                    set(&mut releases, &target.release_id, |r| r.1 = true)?;
                    if self.crashes {
                        set(&mut releases, &target.release_id, |r| r.1 = false)?;
                    }
                    RuntimeReply::Removed
                }
                RuntimeAction::Stop { target } => {
                    set(&mut releases, &target.release_id, |r| r.1 = false)?;
                    RuntimeReply::Removed
                }
                RuntimeAction::Expose { target } => {
                    set(&mut releases, &target.release_id, |r| r.2 = true)?;
                    RuntimeReply::Exposed {
                        route_name: route_name(&target.service_id, &target.release_id),
                    }
                }
                RuntimeAction::Unexpose { target } => {
                    let _ = set(&mut releases, &target.release_id, |r| r.2 = false);
                    RuntimeReply::Unexposed
                }
                RuntimeAction::Remove { target } => {
                    releases.remove(&target.release_id);
                    RuntimeReply::Removed
                }
                RuntimeAction::Probe { .. } => RuntimeReply::Probe {
                    status: if self.crashes { 500 } else { 200 },
                },
                RuntimeAction::Inspect { .. } => RuntimeReply::Inventory {
                    releases: releases
                        .iter()
                        .map(|(id, r)| self.observed(id, r))
                        .collect(),
                    truncated: false,
                },
                _ => bail!("unused"),
            })
        }

        fn ready(&self, _: &str) -> bool {
            !self.offline
        }

        async fn probe(&self, _: &str, _: &str, _: &str) -> Result<()> {
            ensure!(!self.edge_down, "no route");
            Ok(())
        }
    }

    async fn setup() -> (tempfile::TempDir, AppState) {
        let (dir, state, _) = test_state().await;
        sqlx::raw_sql(
            "INSERT INTO servers (id, org_id, name, kind) VALUES ('m1', 'org', 'run-1', 'remote');
             INSERT INTO machine_state (org_id, server_id, lifecycle, can_run, platform)
                 VALUES ('org', 'm1', 'ready', 1, 'linux/amd64');
             INSERT INTO machine_grants (org_id, server_id, project_id)
                 VALUES ('org', 'm1', 'project');
             INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, image, webhook_secret)
                 VALUES ('a1', 'org', 'project', 'web', 'web', 'image', 'x', 's');
             INSERT INTO app_run_placement (app_id, server_id) VALUES ('a1', 'm1');",
        )
        .execute(&state.db)
        .await
        .unwrap();
        (dir, state)
    }

    async fn roll_out(state: &AppState, host: &FakeHost, id: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO deployments (id, org_id, app_id, status, trigger, created_at)
             VALUES (?, 'org', 'a1', 'deploying', 'manual', ?)",
        )
        .bind(id)
        .bind(now())
        .execute(&state.db)
        .await?;
        let (tx, _rx) = mpsc::channel(1024);
        let release = Release {
            app_id: "a1".into(),
            deployment_id: id.into(),
            image: parse_image(&format!("nginx@sha256:{}", "a".repeat(64)))?,
            port: 80,
            command: None,
            release_command: None,
            volumes: Vec::new(),
            entrypoint: None,
            env: BTreeMap::new(),
            secrets: BTreeMap::new(),
            credential: None,
            memory_mb: 512,
            cpu_millis: 1000,
            health_path: Some("/".into()),
            health_grace_secs: 0,
        };
        let result = deploy_on(state, host, release, &LogSink::new(tx)).await;
        if result.is_err() {
            sqlx::query("UPDATE deployments SET status = 'failed' WHERE id = ?")
                .bind(id)
                .execute(&state.db)
                .await?;
        }
        result
    }

    async fn releases(state: &AppState) -> Vec<(String, String)> {
        sqlx::query_as("SELECT deployment_id, state FROM machine_releases ORDER BY generation")
            .fetch_all(&state.db)
            .await
            .unwrap()
    }

    async fn live(state: &AppState) -> Option<String> {
        sqlx::query_scalar("SELECT current_deployment_id FROM apps WHERE id = 'a1'")
            .fetch_one(&state.db)
            .await
            .unwrap()
    }

    fn row(id: &str, state: &str) -> (String, String) {
        (id.into(), state.into())
    }

    #[tokio::test]
    async fn a_new_release_replaces_the_old_one_and_can_be_rolled_back() {
        let (_dir, state) = setup().await;
        let host = FakeHost::default();
        for id in ["d1", "d2", "d3"] {
            roll_out(&state, &host, id).await.unwrap();
        }
        assert_eq!(live(&state).await.as_deref(), Some("d3"));
        assert_eq!(host.ids(), ["d3"]);
        assert_eq!(
            releases(&state).await,
            [
                row("d1", "retired"),
                row("d2", "retired"),
                row("d3", "active")
            ]
        );
    }

    #[tokio::test]
    async fn a_failed_release_leaves_the_old_one_serving() {
        let (_dir, state) = setup().await;
        let mut host = FakeHost::default();
        roll_out(&state, &host, "d1").await.unwrap();
        host.edge_down = true;
        let error = roll_out(&state, &host, "d2").await.unwrap_err();
        assert!(format!("{error:#}").contains("cannot reach"), "{error:#}");
        assert_eq!(live(&state).await.as_deref(), Some("d1"));
        assert_eq!(host.ids(), ["d1"]);
        assert_eq!(
            releases(&state).await,
            [row("d1", "active"), row("d2", "failed")]
        );
    }

    #[tokio::test]
    async fn a_release_that_exits_never_goes_live() {
        let (_dir, state) = setup().await;
        let host = FakeHost {
            crashes: true,
            ..Default::default()
        };
        let error = roll_out(&state, &host, "d1").await.unwrap_err();
        assert!(format!("{error:#}").contains("exited"), "{error:#}");
        assert_eq!(live(&state).await, None);
        assert!(host.ids().is_empty());
        assert_eq!(releases(&state).await, [row("d1", "failed")]);
    }

    #[tokio::test]
    async fn an_offline_machine_fails_before_anything_is_recorded() {
        let (_dir, state) = setup().await;
        let host = FakeHost {
            offline: true,
            ..Default::default()
        };
        assert!(roll_out(&state, &host, "d1").await.is_err());
        assert!(releases(&state).await.is_empty());
    }

    #[tokio::test]
    async fn reconcile_repairs_the_live_release_and_removes_interrupted_ones() {
        let (_dir, state) = setup().await;
        let host = FakeHost::default();
        roll_out(&state, &host, "d1").await.unwrap();
        // A crash between preparing d2 and switching to it.
        sqlx::raw_sql(
            "INSERT INTO deployments (id, org_id, app_id, status, trigger, created_at)
                 VALUES ('d2', 'org', 'a1', 'failed', 'manual', '');
             UPDATE app_run_placement SET generation = 2;
             INSERT INTO machine_releases(deployment_id,app_id,server_id,generation,image_ref,route_name,state) VALUES ('d2', 'a1', 'm1', 2, 'i', 'r', 'preparing');",
        )
        .execute(&state.db)
        .await
        .unwrap();
        {
            let mut releases = host.releases.lock().unwrap();
            releases.insert("d2".into(), (2, true, true));
            releases.insert("d1".into(), (1, false, false));
            releases.insert("foreign".into(), (1, true, true));
        }
        recover(&state.db).await.unwrap();
        reconcile(&state.db, &host, "m1").await.unwrap();
        assert_eq!(host.ids(), ["d1", "foreign"]);
        assert_eq!(host.releases.lock().unwrap()["d1"], (1, true, true));
    }

    #[tokio::test]
    async fn removing_an_app_takes_its_releases_down() {
        let (_dir, state) = setup().await;
        let host = FakeHost::default();
        roll_out(&state, &host, "d1").await.unwrap();
        remove_on(&state, &host, "a1").await.unwrap();
        let outstanding: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM machine_releases WHERE app_id='a1' AND evacuated=0",
        )
        .fetch_one(&state.db)
        .await
        .unwrap();
        assert_eq!(outstanding, 0);
        assert!(host.ids().is_empty());
        assert_eq!(releases(&state).await, [row("d1", "retired")]);
    }

    #[test]
    fn images_are_pinned_and_given_a_registry_host() {
        let digest = format!("sha256:{}", "0".repeat(64));
        for (image, repository) in [
            ("nginx", "docker.io/library/nginx"),
            ("nginx:1.27", "docker.io/library/nginx"),
            ("acme/web", "docker.io/acme/web"),
            ("localhost:5000/a/b:v1", "localhost:5000/a/b"),
            ("ghcr.io/acme/web", "ghcr.io/acme/web"),
        ] {
            let parsed = parse_image(&format!("{image}@{digest}")).unwrap();
            assert_eq!(parsed.repository, repository);
        }
        assert!(parse_image("nginx:latest").is_err());
    }

    #[tokio::test]
    async fn reconciliation_respects_sleep_and_evacuation_needs_a_connected_host() {
        let (_dir, state) = setup().await;
        let mut host = FakeHost::default();
        roll_out(&state, &host, "d1").await.unwrap();
        sqlx::query("UPDATE apps SET sleeping=1 WHERE id='a1'")
            .execute(&state.db)
            .await
            .unwrap();
        for _ in 0..2 {
            assert!(reconcile(&state.db, &host, "m1").await.unwrap().is_empty());
            assert!(!host.releases.lock().unwrap()["d1"].1);
        }
        host.offline = true;
        assert!(remove_on(&state, &host, "a1").await.is_err());
        let evacuated: bool =
            sqlx::query_scalar("SELECT evacuated FROM machine_releases WHERE deployment_id='d1'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert!(!evacuated);
    }

    #[tokio::test]
    async fn reconcile_never_restarts_a_stopped_app() {
        let (_dir, state) = setup().await;
        let host = FakeHost::default();
        roll_out(&state, &host, "d1").await.unwrap();
        host.releases.lock().unwrap().get_mut("d1").unwrap().1 = false;
        // Stopped, but interrupted before the release was retired.
        sqlx::query("UPDATE apps SET status = 'stopped', current_deployment_id = NULL")
            .execute(&state.db)
            .await
            .unwrap();
        let seen = reconcile(&state.db, &host, "m1").await.unwrap();
        assert!(seen.is_empty(), "{seen:?}");
        assert!(host.ids().is_empty());
    }

    #[tokio::test]
    async fn a_down_or_missing_release_is_recorded_once() {
        let (_dir, state) = setup().await;
        let host = FakeHost::default();
        roll_out(&state, &host, "d1").await.unwrap();
        let mut down = std::collections::HashSet::new();
        let crashes = || async {
            sqlx::query_as::<_, (String, i64)>("SELECT status, restart_count FROM apps")
                .fetch_one(&state.db)
                .await
                .unwrap()
        };

        for _ in 0..2 {
            host.releases.lock().unwrap().get_mut("d1").unwrap().1 = false;
            let seen = reconcile(&state.db, &host, "m1").await.unwrap();
            assert_eq!(
                seen[0].condition,
                Condition::Down {
                    exit_code: None,
                    oom_killed: false
                }
            );
            // It was started again, and one outage is one crash.
            assert!(host.releases.lock().unwrap()["d1"].1);
            crate::watch::record_remote(&state, seen, &mut down)
                .await
                .unwrap();
        }
        assert_eq!(crashes().await, ("running".into(), 1));

        host.releases.lock().unwrap().clear();
        let seen = reconcile(&state.db, &host, "m1").await.unwrap();
        assert_eq!(seen[0].condition, Condition::Missing);
        crate::watch::record_remote(&state, seen, &mut down)
            .await
            .unwrap();
        assert_eq!(crashes().await, ("failed".into(), 2));
    }

    #[tokio::test]
    async fn a_deleted_apps_release_is_removed_from_its_host() {
        let (_dir, state) = setup().await;
        let host = FakeHost::default();
        roll_out(&state, &host, "d1").await.unwrap();
        sqlx::query("DELETE FROM apps WHERE id = 'a1'")
            .execute(&state.db)
            .await
            .unwrap();
        let pending = || async {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM machine_removals")
                .fetch_one(&state.db)
                .await
                .unwrap()
        };
        assert_eq!(pending().await, 1);
        reconcile(&state.db, &host, "m1").await.unwrap();
        assert!(host.ids().is_empty());
        reconcile(&state.db, &host, "m1").await.unwrap();
        assert_eq!(pending().await, 0);
    }
}
