//! Scheduled backups and the data in volumes nobody named.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

use anyhow::{Result, bail};
use hoplet_api::{DatabaseBackupSpec, DatabaseEngine, DatabaseSpec, ProjectSpec};

use crate::{
    backups, deploy,
    runtime::{
        BuildSpec, ByteReader, ByteWriter, ContainerSpec, ContainerState, EngineInfo, ExecOutcome,
        Health, InspectedContainer, InspectedMount, LogOptions, LogSink, LogStream, PlanSpec,
        Runtime, Shell, Started, Usage,
    },
    state::{AppState, now, ts},
};

#[derive(Default)]
pub(crate) struct Engine {
    image_volumes: Vec<String>,
    /// Mounts of the app's running container: `(volume, path)`.
    mounts: Vec<(String, String)>,
    dumps: usize,
    /// What the last restore fed the engine.
    pub(crate) restored: Option<Vec<u8>>,
    dump_fails: bool,
    removed_volumes: Vec<String>,
}

struct MockRuntime(Arc<Mutex<Engine>>);

#[async_trait::async_trait]
impl Runtime for MockRuntime {
    async fn info(&self) -> Result<EngineInfo> {
        bail!("unused")
    }
    async fn pull(&self, _: &str, _: &LogSink) -> Result<()> {
        bail!("unused")
    }
    async fn build(&self, _: BuildSpec, _: &LogSink) -> Result<()> {
        bail!("unused")
    }
    async fn build_plan(&self, _: PlanSpec, _: &LogSink) -> Result<()> {
        bail!("unused")
    }
    async fn run(&self, _: &ContainerSpec) -> Result<Started> {
        bail!("unused")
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
    async fn image_volumes(&self, _: &str) -> Result<Vec<String>> {
        Ok(self.0.lock().unwrap().image_volumes.clone())
    }
    async fn inspect_container_full(&self, id: &str) -> Result<Option<InspectedContainer>> {
        let mounts = self.0.lock().unwrap().mounts.clone();
        Ok(Some(InspectedContainer {
            id: id.into(),
            name: "web".into(),
            state: "running".into(),
            image: "img".into(),
            image_digest: None,
            image_id: None,
            labels: HashMap::new(),
            env: Vec::new(),
            ports: Vec::new(),
            mounts: mounts
                .into_iter()
                .map(|(source, destination)| InspectedMount {
                    kind: "volume".into(),
                    source,
                    destination,
                    read_only: false,
                })
                .collect(),
            networks: Vec::new(),
            restart_policy: None,
            memory_mb: None,
            cpu_millis: None,
            command: None,
            entrypoint: None,
            created_at: None,
        }))
    }
    fn logs_with(&self, _: &str, _: LogOptions) -> LogStream {
        Box::pin(futures_util::stream::empty())
    }
    async fn list_by_label(&self, _: &str, _: &str) -> Result<Vec<String>> {
        Ok(vec!["old".into()])
    }
    async fn remove_volume(&self, name: &str) -> Result<()> {
        self.0.lock().unwrap().removed_volumes.push(name.into());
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
        _: Vec<String>,
        _: Vec<String>,
        input: Option<ByteReader>,
        mut out: ByteWriter,
    ) -> Result<ExecOutcome> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        if let Some(mut input) = input {
            let mut data = Vec::new();
            input.read_to_end(&mut data).await?;
            self.0.lock().unwrap().restored = Some(data);
            return Ok(ExecOutcome {
                exit_code: Some(0),
                stderr: String::new(),
            });
        }
        let fails = {
            let mut engine = self.0.lock().unwrap();
            engine.dumps += 1;
            engine.dump_fails
        };
        if fails {
            bail!("the engine went away");
        }
        out.write_all(b"dump").await?;
        out.shutdown().await?;
        Ok(ExecOutcome {
            exit_code: Some(0),
            stderr: String::new(),
        })
    }
}

struct NoProxy;

#[async_trait::async_trait]
impl crate::proxy::Proxy for NoProxy {
    async fn ready(&self) -> bool {
        true
    }
    async fn apply(
        &self,
        _: &[crate::proxy::Route],
        _: Option<&hoplet_api::DashboardDomain>,
        _: &[String],
    ) -> Result<()> {
        Ok(())
    }
    fn ports(&self) -> (u16, u16) {
        (80, 443)
    }
}

pub(crate) async fn server(dir: &Path) -> (AppState, Arc<Mutex<Engine>>) {
    let db = crate::state::open_db(&format!("sqlite://{}", dir.join("hoplet.db").display()))
        .await
        .unwrap();
    let engine = Arc::new(Mutex::new(Engine::default()));
    let state = AppState {
        db,
        vault: crate::crypto::Vault::open(dir).unwrap(),
        config: Arc::new(crate::state::Config {
            data_dir: dir.to_path_buf(),
            secure_cookies: false,
            github_api: "http://127.0.0.1".into(),
            github_web: "http://127.0.0.1".into(),
            poll_interval: 0,
            allow_private_alerts: false,
            allow_private_git: false,
            allow_local_storage: false,
            enable_api_docs: false,
            mode: hoplet_api::ServerMode::Full,
            listen_port: 7460,
        }),
        runtime: Arc::new(MockRuntime(engine.clone())),
        proxy: Arc::new(NoProxy),
        deploys: Arc::new(deploy::Deployer::new().unwrap()),
        access: crate::access::DashboardAccess::default(),
        caches: Arc::new(crate::state::RuntimeCaches::default()),
        events: Arc::new(crate::events::EventBus::new()),
        idle: Arc::new(crate::activator::IdleTracker::default()),
    };
    for sql in [
        "INSERT INTO organizations (id, name, slug) VALUES ('org1', 'Acme', 'acme')",
        "INSERT INTO projects (id, org_id, name, slug) VALUES ('p1', 'org1', 'Alpha', 'alpha')",
        "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, image, webhook_secret)
         VALUES ('app1', 'org1', 'p1', 'Web', 'web', 'image', 'img', 'sec')",
    ] {
        sqlx::query(sql).execute(&state.db).await.unwrap();
    }
    (state, engine)
}

fn log() -> LogSink {
    // Nobody listens, so lines are dropped.
    LogSink::new(tokio::sync::mpsc::channel(1).0)
}

#[tokio::test]
async fn unnamed_volume_data_follows_the_app_across_deploys() {
    let dir = tempfile::tempdir().unwrap();
    let (state, engine) = server(dir.path()).await;
    let unnamed = "ab".repeat(32);
    {
        let mut e = engine.lock().unwrap();
        e.image_volumes = vec!["/data/".into(), "/cache".into()];
        e.mounts = vec![(unnamed.clone(), "/data".into())];
    }

    let first = deploy::resolve_volumes(&state, "app1", "img", &log())
        .await
        .unwrap();
    let source = |mounts: &[crate::runtime::VolumeMount], path: &str| {
        mounts
            .iter()
            .find(|m| m.target == path)
            .unwrap()
            .source
            .clone()
    };
    assert_eq!(
        source(&first, "/data"),
        unnamed,
        "existing data must be reattached"
    );
    assert!(source(&first, "/cache").starts_with("hoplet-app-"));

    // A stopped app has no container to read mounts from. The names are remembered.
    engine.lock().unwrap().mounts.clear();
    let second = deploy::resolve_volumes(&state, "app1", "img", &log())
        .await
        .unwrap();
    assert_eq!(first, second);

    // Configuring the path in settings keeps the data instead of starting empty.
    sqlx::query("INSERT INTO app_volumes (id, app_id, name, mount_path, created_at) VALUES ('v1', 'app1', 'hoplet-app-new', '/data', ?)")
        .bind(now())
        .execute(&state.db)
        .await
        .unwrap();
    let third = deploy::resolve_volumes(&state, "app1", "img", &log())
        .await
        .unwrap();
    assert_eq!(third.len(), 2);
    assert_eq!(source(&third, "/data"), unnamed);

    // Deleting the app removes both.
    deploy::remove_app_volumes(&state, "app1").await.unwrap();
    let mut removed = engine.lock().unwrap().removed_volumes.clone();
    removed.sort();
    let mut expected = vec![unnamed, source(&first, "/cache")];
    expected.sort();
    assert_eq!(removed, expected);
}

#[tokio::test]
async fn adopted_mounts_are_used_as_they_are_and_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (state, engine) = server(dir.path()).await;
    let unnamed = "cd".repeat(32);
    engine.lock().unwrap().image_volumes = vec!["/data".into()];
    sqlx::query("INSERT INTO app_volumes (id, app_id, name, mount_path, owned, created_at) VALUES ('v1', 'app1', ?, '/data', 0, ?)")
        .bind(&unnamed)
        .bind(now())
        .execute(&state.db)
        .await
        .unwrap();
    let mounts = deploy::resolve_volumes(&state, "app1", "img", &log())
        .await
        .unwrap();
    assert_eq!(mounts.len(), 1);
    assert_eq!(mounts[0].source, unnamed);
    deploy::remove_app_volumes(&state, "app1").await.unwrap();
    assert!(engine.lock().unwrap().removed_volumes.is_empty());
}

pub(crate) async fn schedule(state: &AppState, schedule: &str, keep: u32) {
    let password = state.vault.encrypt("pw").unwrap();
    sqlx::query(
        "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, status, username,
                                password_enc, db_name, volume, container_id, host_port, created_at)
         VALUES ('db1', 'org1', 'p1', 'main', 'main', 'postgres', '17', 'running', 'u', ?, 'd', 'vol', 'c1', 20001, ?)",
    )
    .bind(password)
    .bind(now())
    .execute(&state.db)
    .await
    .unwrap();
    let mut spec = ProjectSpec {
        version: 2,
        ..Default::default()
    };
    spec.databases.insert(
        "main".into(),
        DatabaseSpec {
            engine: DatabaseEngine::Postgres,
            version: None,
            memory: None,
            backups: Some(DatabaseBackupSpec {
                schedule: schedule.into(),
                keep,
            }),
        },
    );
    sqlx::query(
        "INSERT INTO spec_revisions (id, project_id, revision, hash, spec_json, origin, summary, created_at)
         VALUES ('r1', 'p1', 1, 'h', ?, 'cli', 's', ?)",
    )
    .bind(serde_json::to_string(&spec).unwrap())
    .bind(now())
    .execute(&state.db)
    .await
    .unwrap();
}

async fn age_backups(state: &AppState, hours: i64) {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT id, created_at FROM backups")
        .fetch_all(&state.db)
        .await
        .unwrap();
    for (id, at) in rows {
        let at =
            chrono::DateTime::parse_from_rfc3339(&at).unwrap() - chrono::Duration::hours(hours);
        sqlx::query("UPDATE backups SET created_at = ? WHERE id = ?")
            .bind(ts(at.with_timezone(&chrono::Utc)))
            .bind(id)
            .execute(&state.db)
            .await
            .unwrap();
    }
}

async fn count(state: &AppState, filter: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM backups WHERE {filter}"
    )))
    .fetch_one(&state.db)
    .await
    .unwrap()
}

#[tokio::test]
async fn schedule_runs_when_due_and_prunes_only_its_own_backups() {
    let dir = tempfile::tempdir().unwrap();
    let (state, engine) = server(dir.path()).await;
    schedule(&state, "daily", 2).await;
    let manual = backups::begin(&state, "org1", "db1", false)
        .await
        .unwrap()
        .unwrap();
    backups::run(state.clone(), manual, "db1".into()).await;

    backups::run_due(&state).await.unwrap();
    assert_eq!(count(&state, "scheduled = 1 AND status = 'ok'").await, 1);
    backups::run_due(&state).await.unwrap();
    assert_eq!(engine.lock().unwrap().dumps, 2, "not due again yet");

    for _ in 0..3 {
        age_backups(&state, 25).await;
        backups::run_due(&state).await.unwrap();
    }
    assert_eq!(count(&state, "scheduled = 1").await, 2);
    assert_eq!(
        count(&state, "scheduled = 0").await,
        1,
        "manual backups stay"
    );
    let files = std::fs::read_dir(dir.path().join("backups/db1"))
        .unwrap()
        .count();
    assert_eq!(files, 3, "pruned files are gone from disk");
}

#[tokio::test]
async fn failed_schedule_retries_hourly_and_keeps_the_last_good_backup() {
    let dir = tempfile::tempdir().unwrap();
    let (state, engine) = server(dir.path()).await;
    schedule(&state, "daily", 1).await;
    backups::run_due(&state).await.unwrap();
    engine.lock().unwrap().dump_fails = true;
    age_backups(&state, 25).await;
    backups::run_due(&state).await.unwrap();
    backups::run_due(&state).await.unwrap();
    assert_eq!(engine.lock().unwrap().dumps, 2, "no retry on every tick");
    age_backups(&state, 2).await;
    backups::run_due(&state).await.unwrap();
    assert_eq!(engine.lock().unwrap().dumps, 3);
    assert_eq!(count(&state, "status = 'ok'").await, 1);
}

#[tokio::test]
async fn stopped_databases_are_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (state, engine) = server(dir.path()).await;
    schedule(&state, "hourly", 3).await;
    sqlx::query("UPDATE databases SET status = 'stopped'")
        .execute(&state.db)
        .await
        .unwrap();
    backups::run_due(&state).await.unwrap();
    assert_eq!(engine.lock().unwrap().dumps, 0);
}
