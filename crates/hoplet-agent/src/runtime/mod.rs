//! Release B: runs remote stateless services. Engine labels are the record of
//! what exists; this host durably keeps only the generation fences, the exposed
//! routes and the gateway identity. Secrets are never written by the agent.

mod engine;
pub mod gateway;
pub mod stream;

use std::{
    collections::{BTreeMap, HashMap},
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use hoplet_agent_protocol::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::watch;

pub use engine::{Container, ContainerPlan, DockerEngine, Engine};

use crate::{
    journal::{atomic_write, create_private_dir},
    runner::Agent,
};

const NAME_PREFIX: &str = "hoplet-run-";
/// Most releases reported in one inventory, which keeps it inside a frame.
const MAX_INVENTORY: usize = 200;

pub(crate) const MACHINE: &str = "hoplet.agent.machine";
pub(crate) const SERVICE: &str = "hoplet.agent.service";
pub(crate) const RELEASE: &str = "hoplet.agent.release";
pub(crate) const GENERATION: &str = "hoplet.agent.generation";
pub(crate) const SPEC: &str = "hoplet.agent.spec";
pub(crate) const IMAGE: &str = "hoplet.agent.image";
pub(crate) const PORT: &str = "hoplet.agent.port";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GatewayConfig {
    /// Private address the edge connects to.
    pub listen: SocketAddr,
    /// Edge addresses. Everything else is dropped before TLS.
    pub allowed_peers: Vec<IpAddr>,
}

/// The host's own limits, checked again whatever the controller asked for.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeConfig {
    pub gateway: GatewayConfig,
    /// Engine socket. `None` is `/var/run/docker.sock`.
    #[serde(default)]
    pub socket: Option<String>,
    #[serde(default = "memory")]
    pub max_memory_mb: u32,
    #[serde(default = "cpu")]
    pub max_cpu_millis: u32,
    #[serde(default = "releases")]
    pub max_releases: usize,
    #[serde(default = "pull_timeout")]
    pub pull_timeout_ms: u64,
}

fn memory() -> u32 {
    4096
}
fn cpu() -> u32 {
    4000
}
fn releases() -> usize {
    50
}
fn pull_timeout() -> u64 {
    15 * 60 * 1000
}

/// Private, carrier-grade NAT (Tailscale and friends), unique local or loopback.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_loopback() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
    }
}

impl RuntimeConfig {
    pub fn validate(&self) -> Result<()> {
        if !is_private(self.gateway.listen.ip()) {
            bail!("runtime.gateway.listen must be a private address, not a public or wildcard one");
        }
        if self.gateway.allowed_peers.is_empty() {
            bail!("runtime.gateway.allowed_peers must list the edge address");
        }
        if self.max_releases == 0 || self.max_releases > MAX_INVENTORY {
            bail!("runtime.max_releases must be between 1 and {MAX_INVENTORY}");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Route {
    service_id: String,
    release_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Ingress {
    edge_certificate_sha256: Option<String>,
    /// By route name.
    routes: BTreeMap<String, Route>,
}

pub struct Runtime {
    machine_id: String,
    config: RuntimeConfig,
    engine: Arc<dyn Engine>,
    dir: PathBuf,
    /// Highest generation seen per service.
    fences: Mutex<BTreeMap<String, u64>>,
    // Serialize capacity checks and creation across unrelated services.
    admission: tokio::sync::Mutex<()>,
    /// One command at a time per service.
    services: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    ingress: Mutex<Ingress>,
    /// Changes of the pinned edge certificate, which end open connections.
    edge: watch::Sender<Option<String>>,
}

type Reply = Result<RuntimeReply, RuntimeError>;

fn refuse(code: RuntimeErrorCode, message: impl Into<String>) -> RuntimeError {
    RuntimeError {
        code,
        message: message.into(),
    }
}

fn engine_error(error: anyhow::Error) -> RuntimeError {
    let message: String = format!("{error:#}").chars().take(1000).collect();
    refuse(RuntimeErrorCode::Engine, message)
}

fn not_found() -> RuntimeError {
    refuse(
        RuntimeErrorCode::NotFound,
        "no such release on this machine",
    )
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Missing is empty; corrupt is an error, so a fence is never forgotten.
fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match std::fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    atomic_write(path, &serde_json::to_vec(value)?)
}

fn name_of(service_id: &str, release_id: &str) -> String {
    format!("{NAME_PREFIX}{}", release_key(service_id, release_id))
}

impl Runtime {
    pub fn open(
        machine_id: &str,
        config: RuntimeConfig,
        state_dir: &Path,
        engine: Arc<dyn Engine>,
    ) -> Result<Arc<Self>> {
        config.validate()?;
        let dir = state_dir.join("runtime");
        create_private_dir(&dir)?;
        let fences = load(&dir.join("fences.json"))?;
        let ingress: Ingress = load(&dir.join("ingress.json"))?;
        let edge = watch::Sender::new(ingress.edge_certificate_sha256.clone());
        Ok(Arc::new(Self {
            machine_id: machine_id.to_string(),
            config,
            engine,
            dir,
            fences: Mutex::new(fences),
            admission: tokio::sync::Mutex::new(()),
            services: Mutex::default(),
            ingress: Mutex::new(ingress),
            edge,
        }))
    }

    fn change_ingress(&self, change: impl FnOnce(&mut Ingress)) -> std::io::Result<()> {
        let mut ingress = lock(&self.ingress);
        let mut next = ingress.clone();
        change(&mut next);
        save(&self.dir.join("ingress.json"), &next)?;
        *ingress = next;
        Ok(())
    }

    /// Name the only client the gateway admits.
    pub fn set_edge(&self, sha256: Option<String>) -> std::io::Result<()> {
        let sha256 = sha256.map(|s| s.to_ascii_lowercase());
        self.change_ingress(|i| i.edge_certificate_sha256 = sha256.clone())?;
        self.edge.send_if_modified(|current| {
            let changed = *current != sha256;
            *current = sha256;
            changed
        });
        Ok(())
    }

    pub(crate) fn edge(&self) -> watch::Receiver<Option<String>> {
        self.edge.subscribe()
    }

    /// The loopback port behind a route name, if it is exposed and running.
    pub(crate) async fn upstream(&self, route: &str) -> Option<u16> {
        let route = lock(&self.ingress).routes.get(route).cloned()?;
        let container = self
            .owned(&route.service_id, &route.release_id)
            .await
            .ok()??;
        (container.state == ContainerState::Running)
            .then_some(container.port)
            .flatten()
    }

    /// The release's container. Anything under its name that this agent did not
    /// create is a conflict and is left alone.
    async fn owned(
        &self,
        service_id: &str,
        release_id: &str,
    ) -> Result<Option<Container>, RuntimeError> {
        let found = self
            .engine
            .find(&name_of(service_id, release_id))
            .await
            .map_err(engine_error)?;
        let is = |c: &Container, label: &str, value: &str| {
            c.labels.get(label).is_some_and(|v| v == value)
        };
        match found {
            Some(c)
                if is(&c, MACHINE, &self.machine_id)
                    && is(&c, SERVICE, service_id)
                    && is(&c, RELEASE, release_id) =>
            {
                Ok(Some(c))
            }
            Some(_) => Err(refuse(
                RuntimeErrorCode::Conflict,
                "a container Hoplet did not create has this release's name",
            )),
            None => Ok(None),
        }
    }

    async fn required(&self, target: &ReleaseTarget) -> Result<Container, RuntimeError> {
        self.owned(&target.service_id, &target.release_id)
            .await?
            .ok_or_else(not_found)
    }

    fn observe(&self, c: &Container) -> Option<ObservedRelease> {
        let label = |name: &str| c.labels.get(name).cloned();
        if label(MACHINE)? != self.machine_id {
            return None;
        }
        let (service_id, release_id) = (label(SERVICE)?, label(RELEASE)?);
        let exposed = lock(&self.ingress)
            .routes
            .contains_key(&route_name(&service_id, &release_id));
        Some(ObservedRelease {
            service_id,
            release_id,
            generation: label(GENERATION)?.parse().ok()?,
            spec_hash: label(SPEC)?,
            image: label(IMAGE)?,
            state: c.state,
            health: c.health.clone(),
            oom_killed: c.oom_killed,
            exit_code: c.exit_code,
            exposed,
        })
    }

    async fn observed(&self, target: &ReleaseTarget) -> Reply {
        let container = self.required(target).await?;
        self.observe(&container)
            .map(RuntimeReply::Release)
            .ok_or_else(|| refuse(RuntimeErrorCode::Engine, "container labels are incomplete"))
    }

    /// Raise the service's fence to this generation, refusing an older one.
    fn fence(&self, target: &ReleaseTarget) -> Result<(), RuntimeError> {
        let mut fences = lock(&self.fences);
        let seen = fences.get(&target.service_id).copied();
        if seen.is_some_and(|g| target.generation < g) {
            return Err(refuse(
                RuntimeErrorCode::Superseded,
                "a newer generation exists",
            ));
        }
        if seen != Some(target.generation) {
            let mut next = fences.clone();
            next.insert(target.service_id.clone(), target.generation);
            // Durable before the engine is touched.
            save(&self.dir.join("fences.json"), &next)
                .map_err(|e| engine_error(anyhow::Error::from(e).context("saving the fence")))?;
            *fences = next;
        }
        Ok(())
    }

    /// Run one command. Each is safe to repeat.
    pub async fn handle(self: &Arc<Self>, command: RuntimeCommand) -> Reply {
        command
            .validate()
            .map_err(|field| refuse(RuntimeErrorCode::Invalid, format!("invalid {field}")))?;
        if command.machine_id != self.machine_id {
            return Err(refuse(
                RuntimeErrorCode::WrongMachine,
                "sent to another machine",
            ));
        }
        let _turn = match command.action.mutation() {
            Some(target) => {
                // Raised on arrival, so queued older work is refused too.
                self.fence(target)?;
                let turn = lock(&self.services)
                    .entry(target.service_id.clone())
                    .or_default()
                    .clone();
                let turn = turn.lock_owned().await;
                self.fence(target)?;
                Some(turn)
            }
            None => None,
        };
        self.act(command.action).await
    }

    async fn act(&self, action: RuntimeAction) -> Reply {
        match action {
            RuntimeAction::Prepare {
                target,
                spec,
                secrets,
                credential,
            } => {
                self.prepare(&target, &spec, &secrets, credential.as_ref())
                    .await
            }
            RuntimeAction::Start { target } => {
                let c = self.required(&target).await?;
                self.engine.start(&c.name).await.map_err(engine_error)?;
                self.observed(&target).await
            }
            RuntimeAction::Stop { target } => {
                let c = self.required(&target).await?;
                self.engine.stop(&c.name).await.map_err(engine_error)?;
                self.observed(&target).await
            }
            RuntimeAction::Restart { target } => {
                let c = self.required(&target).await?;
                self.engine.restart(&c.name).await.map_err(engine_error)?;
                self.observed(&target).await
            }
            RuntimeAction::Remove { target } => {
                let found = self.owned(&target.service_id, &target.release_id).await?;
                self.unexpose(&target)?;
                if let Some(c) = found {
                    self.engine.remove(&c.name).await.map_err(engine_error)?;
                }
                Ok(RuntimeReply::Removed)
            }
            RuntimeAction::Expose { target } => {
                self.required(&target).await?;
                let route_name = route_name(&target.service_id, &target.release_id);
                let route = Route {
                    service_id: target.service_id,
                    release_id: target.release_id,
                };
                self.change_ingress(|i| {
                    i.routes.insert(route_name.clone(), route);
                })
                .map_err(|e| engine_error(e.into()))?;
                Ok(RuntimeReply::Exposed { route_name })
            }
            RuntimeAction::Unexpose { target } => {
                self.unexpose(&target)?;
                Ok(RuntimeReply::Unexposed)
            }
            RuntimeAction::Probe {
                target,
                path,
                timeout_ms,
            } => self.probe(&target, &path, timeout_ms).await,
            RuntimeAction::Inspect { service_id } => self.inventory(service_id.as_deref()).await,
            RuntimeAction::Logs {
                service_id,
                release_id,
                tail,
            } => {
                let c = self
                    .owned(&service_id, &release_id)
                    .await?
                    .ok_or_else(not_found)?;
                let lines = self
                    .engine
                    .logs(&c.name, tail)
                    .await
                    .map_err(engine_error)?;
                Ok(bounded_logs(lines))
            }
            action @ RuntimeAction::Terminal { .. } => {
                let RuntimeAction::Terminal {
                    service_id,
                    release_id,
                    ..
                } = &action
                else {
                    unreachable!()
                };
                let c = self
                    .owned(service_id, release_id)
                    .await?
                    .ok_or_else(not_found)?;
                if c.state != ContainerState::Running
                    || !self.observe(&c).is_some_and(|r| r.exposed)
                {
                    return Err(not_found());
                }
                self.engine
                    .terminal(&c.name, action)
                    .await
                    .map_err(|_| refuse(RuntimeErrorCode::Invalid, "terminal unavailable"))
            }
            RuntimeAction::Stats {
                service_id,
                release_id,
            } => {
                let c = self
                    .owned(&service_id, &release_id)
                    .await?
                    .ok_or_else(not_found)?;
                let stats = self.engine.stats(&c.name).await.map_err(engine_error)?;
                Ok(RuntimeReply::Stats(stats))
            }
        }
    }

    fn unexpose(&self, target: &ReleaseTarget) -> Result<(), RuntimeError> {
        let name = route_name(&target.service_id, &target.release_id);
        self.change_ingress(|i| {
            i.routes.remove(&name);
        })
        .map_err(|e| engine_error(e.into()))
    }

    async fn prepare(
        &self,
        target: &ReleaseTarget,
        spec: &ReleaseSpec,
        secrets: &BTreeMap<String, Secret>,
        credential: Option<&RegistryCredential>,
    ) -> Reply {
        if spec.memory_mb > self.config.max_memory_mb
            || spec.cpu_millis > self.config.max_cpu_millis
        {
            return Err(refuse(
                RuntimeErrorCode::Limit,
                "asks for more memory or CPU than this machine allows",
            ));
        }
        let platform = Agent::platform();
        let wrong_platform = || {
            refuse(
                RuntimeErrorCode::WrongPlatform,
                "the image is for another platform",
            )
        };
        if spec.platform != platform {
            return Err(wrong_platform());
        }
        let hash = spec.hash();
        if let Some(existing) = self.owned(&target.service_id, &target.release_id).await? {
            if existing.labels.get(SPEC) != Some(&hash) {
                return Err(refuse(
                    RuntimeErrorCode::PayloadChanged,
                    "release ID reused with a new definition",
                ));
            }
            return self.observed(target).await;
        }
        // Serialize capacity checks through creation. A queued request may
        // have been superseded while waiting, so check its fence again.
        let _admission = self.admission.lock().await;
        self.fence(target)?;
        let owned = self.engine.list().await.map_err(engine_error)?;
        if !spec.volumes.is_empty()
            && owned.iter().any(|c| {
                c.labels.get(MACHINE) == Some(&self.machine_id)
                    && c.labels.get(SERVICE) == Some(&target.service_id)
            })
        {
            return Err(refuse(
                RuntimeErrorCode::Conflict,
                "stop and evacuate the previous release before attaching persistent volumes",
            ));
        }
        if owned.iter().filter_map(|c| self.observe(c)).count() >= self.config.max_releases {
            return Err(refuse(
                RuntimeErrorCode::Limit,
                "this machine holds as many releases as it allows",
            ));
        }
        let image = spec.image.reference();
        if let Some(c) = credential
            && spec.image.repository.split('/').next() != Some(c.registry.as_str())
        {
            return Err(refuse(
                RuntimeErrorCode::Registry,
                "the credential is for another registry",
            ));
        }
        // Engine messages can echo what they were given.
        let redact = |mut error: RuntimeError| {
            let password = credential.map(|c| c.password.as_str());
            let values = secrets.values().map(Secret::expose).chain(password);
            for value in values.filter(|v| !v.is_empty()) {
                error.message = error.message.replace(value, "***");
            }
            error
        };
        let pulled = tokio::time::timeout(
            Duration::from_millis(self.config.pull_timeout_ms),
            self.engine.pull(&image, credential),
        )
        .await
        .map_err(|_| refuse(RuntimeErrorCode::Registry, "the image pull timed out"))?
        .map_err(|e| {
            let mut error = redact(engine_error(e));
            error.code = RuntimeErrorCode::Registry;
            error
        })?;
        if pulled != platform {
            return Err(wrong_platform());
        }
        let labels = BTreeMap::from(
            [
                (MACHINE, self.machine_id.clone()),
                (SERVICE, target.service_id.clone()),
                (RELEASE, target.release_id.clone()),
                (GENERATION, target.generation.to_string()),
                (SPEC, hash),
                (IMAGE, image.clone()),
                (PORT, spec.port.to_string()),
            ]
            .map(|(k, v)| (k.to_string(), v)),
        );
        let plain = spec.env.iter().map(|(k, v)| (k.clone(), v.clone()));
        let secret = secrets
            .iter()
            .map(|(k, v)| (k.clone(), v.expose().to_string()));
        let plan = ContainerPlan {
            one_shot: false,
            volumes: spec
                .volumes
                .iter()
                .map(|path| {
                    let scope = release_key(&self.machine_id, &target.service_id);
                    (
                        format!("hoplet-data-{}", release_key(&scope, path)),
                        path.clone(),
                    )
                })
                .collect(),
            name: name_of(&target.service_id, &target.release_id),
            network: format!("{NAME_PREFIX}{}", release_key(&target.service_id, "")),
            image,
            labels,
            env: plain.chain(secret).collect(),
            command: spec.command.clone(),
            entrypoint: spec.entrypoint.clone(),
            port: spec.port,
            memory_mb: spec.memory_mb,
            cpu_millis: spec.cpu_millis,
        };
        if let Some(command) = &spec.release_command {
            // Use the same fenced identity so ordinary abort/reconciliation also
            // finds a job interrupted by disconnect or process death.
            let marker = self.dir.join(format!(
                "release-{}",
                release_key(&target.service_id, &target.release_id)
            ));
            if marker.try_exists().map_err(|e| engine_error(e.into()))? {
                return Err(refuse(
                    RuntimeErrorCode::Invalid,
                    "release command already attempted",
                ));
            }
            atomic_write(&marker, b"attempted").map_err(|e| engine_error(e.into()))?;
            let mut job = plan.clone();
            job.one_shot = true;
            job.entrypoint = Some(vec!["/bin/sh".into(), "-c".into()]);
            job.command = Some(vec![command.expose().into()]);
            job.labels.insert(SPEC.into(), "release-command".into());
            self.engine
                .create(&job)
                .await
                .map_err(|_| refuse(RuntimeErrorCode::Invalid, "cannot create release job"))?;
            let run = async {
                self.engine.start(&job.name).await?;
                loop {
                    let c = self
                        .engine
                        .find(&job.name)
                        .await?
                        .context("release job disappeared")?;
                    if c.state == ContainerState::Stopped {
                        return anyhow::Ok(c.exit_code == Some(0) && !c.oom_killed);
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            };
            let outcome = tokio::time::timeout(Duration::from_secs(300), run).await;
            self.engine.remove(&job.name).await.map_err(engine_error)?;
            if !matches!(outcome, Ok(Ok(true))) {
                return Err(refuse(
                    RuntimeErrorCode::Invalid,
                    "release command failed or timed out",
                ));
            }
            self.fence(target)?;
        }
        self.engine
            .create(&plan)
            .await
            .map_err(|e| redact(engine_error(e)))?;
        self.observed(target).await
    }

    async fn probe(&self, target: &ReleaseTarget, path: &str, timeout_ms: u32) -> Reply {
        let unreachable = |m: &str| refuse(RuntimeErrorCode::Unreachable, m);
        let c = self.required(target).await?;
        let port = (c.state == ContainerState::Running)
            .then_some(c.port)
            .flatten()
            .ok_or_else(|| unreachable("the release is not running"))?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Duration::from_millis(timeout_ms.into()))
            .build()
            .map_err(|e| engine_error(e.into()))?;
        let response = client
            .get(format!("http://127.0.0.1:{port}{path}"))
            .send()
            .await
            .map_err(|_| unreachable("the release did not answer"))?;
        Ok(RuntimeReply::Probe {
            status: response.status().as_u16(),
        })
    }

    async fn inventory(&self, service_id: Option<&str>) -> Reply {
        let containers = self.engine.list().await.map_err(engine_error)?;
        let mut releases: Vec<_> = containers
            .iter()
            .filter_map(|c| self.observe(c))
            .filter(|r| service_id.is_none_or(|s| r.service_id == s))
            .collect();
        releases
            .sort_by(|a, b| (&a.service_id, &a.release_id).cmp(&(&b.service_id, &b.release_id)));
        let truncated = releases.len() > MAX_INVENTORY;
        releases.truncate(MAX_INVENTORY);
        Ok(RuntimeReply::Inventory {
            releases,
            truncated,
        })
    }
}

/// Keep the newest lines that fit a frame once JSON escaped.
fn bounded_logs(mut lines: Vec<String>) -> RuntimeReply {
    let mut truncated = false;
    let mut bytes = 0;
    let mut kept = Vec::new();
    while let Some(mut line) = lines.pop() {
        if line.len() > MAX_LOG_LINE {
            line.truncate(line.floor_char_boundary(MAX_LOG_LINE));
            truncated = true;
        }
        bytes += serde_json::to_string(&line).map_or(0, |json| json.len());
        if bytes > MAX_LOG_BYTES || kept.len() == MAX_LOG_TAIL as usize {
            truncated = true;
            break;
        }
        kept.push(line);
    }
    kept.reverse();
    RuntimeReply::Logs {
        lines: kept,
        truncated,
    }
}
