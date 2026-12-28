//! The container engine, reduced to what a stateless release needs.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use bollard::{
    API_DEFAULT_VERSION, Docker,
    auth::DockerCredentials,
    errors::Error as EngineError,
    models::{
        ContainerCreateBody, ContainerStateStatusEnum, HostConfig, HostConfigLogConfig,
        NetworkCreateRequest, PortBinding, RestartPolicy, RestartPolicyNameEnum,
    },
    query_parameters::{
        CreateContainerOptionsBuilder, CreateImageOptionsBuilder, ListContainersOptionsBuilder,
        LogsOptionsBuilder, RemoveContainerOptionsBuilder, StatsOptionsBuilder,
    },
};
use futures_util::StreamExt;
use hoplet_agent_protocol::{ContainerState, MAX_LOG_LINE, RegistryCredential, ReleaseStats};

use super::{NAME_PREFIX, PORT, RELEASE};

/// Longer than any pull the runtime allows; it applies its own timeout.
const API_TIMEOUT_SECS: u64 = 60 * 60;

#[derive(Debug, Clone)]
pub struct Container {
    pub name: String,
    pub labels: BTreeMap<String, String>,
    pub state: ContainerState,
    pub health: Option<String>,
    pub exit_code: Option<i64>,
    /// Loopback port publishing the release's port, while running.
    pub port: Option<u16>,
}

/// Everything a release container gets. There is deliberately no field for
/// mounts, privileges, devices, host networking or published addresses.
#[derive(Clone)]
pub struct ContainerPlan {
    pub name: String,
    pub network: String,
    /// `repository@sha256:...`.
    pub image: String,
    pub labels: BTreeMap<String, String>,
    pub env: Vec<(String, String)>,
    pub command: Option<Vec<String>>,
    pub entrypoint: Option<Vec<String>>,
    pub port: u16,
    pub memory_mb: u32,
    pub cpu_millis: u32,
}

/// Leaves out the environment and arguments, which can hold secrets.
impl fmt::Debug for ContainerPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContainerPlan")
            .field("name", &self.name)
            .field("image", &self.image)
            .finish_non_exhaustive()
    }
}

#[async_trait]
pub trait Engine: Send + Sync + 'static {
    /// Pull by digest and return the image's `os/arch`.
    async fn pull(&self, image: &str, credential: Option<&RegistryCredential>) -> Result<String>;
    /// Release containers on this host, whoever created them.
    async fn list(&self) -> Result<Vec<Container>>;
    async fn find(&self, name: &str) -> Result<Option<Container>>;
    async fn create(&self, plan: &ContainerPlan) -> Result<()>;
    async fn start(&self, name: &str) -> Result<()>;
    async fn stop(&self, name: &str) -> Result<()>;
    async fn restart(&self, name: &str) -> Result<()>;
    async fn remove(&self, name: &str) -> Result<()>;
    async fn logs(&self, name: &str, tail: u32) -> Result<Vec<String>>;
    async fn stats(&self, name: &str) -> Result<ReleaseStats>;
}

pub struct DockerEngine {
    api: Docker,
}

fn status(error: &EngineError) -> Option<u16> {
    match error {
        EngineError::DockerResponseServerError { status_code, .. } => Some(*status_code),
        _ => None,
    }
}

/// "Already started" and "already stopped" are success.
fn unchanged(result: Result<(), EngineError>) -> Result<(), EngineError> {
    match result {
        Err(e) if status(&e) == Some(304) => Ok(()),
        other => other,
    }
}

impl DockerEngine {
    pub fn connect(socket: Option<&str>) -> Result<Self> {
        let path = socket.unwrap_or("/var/run/docker.sock");
        let path = path.trim_start_matches("unix://");
        let api = Docker::connect_with_unix(path, API_TIMEOUT_SECS, API_DEFAULT_VERSION)
            .with_context(|| format!("connecting to engine socket {path}"))?;
        Ok(Self { api })
    }

    async fn network_of(&self, name: &str) -> Option<String> {
        let info = self.api.inspect_container(name, None).await.ok()?;
        info.host_config?.network_mode
    }
}

#[async_trait]
impl Engine for DockerEngine {
    async fn pull(&self, image: &str, credential: Option<&RegistryCredential>) -> Result<String> {
        let auth = credential.map(|c| DockerCredentials {
            username: Some(c.username.clone()),
            password: Some(c.password.clone()),
            serveraddress: Some(c.registry.clone()),
            ..Default::default()
        });
        let options = CreateImageOptionsBuilder::default()
            .from_image(image)
            .build();
        let mut progress = self.api.create_image(Some(options), None, auth);
        while let Some(step) = progress.next().await {
            step.context("pulling the image")?;
        }
        let info = self
            .api
            .inspect_image(image)
            .await
            .context("inspecting the pulled image")?;
        match (info.os, info.architecture) {
            (Some(os), Some(arch)) => Ok(format!("{os}/{arch}")),
            _ => bail!("the image does not say which platform it is for"),
        }
    }

    async fn list(&self) -> Result<Vec<Container>> {
        let filters = HashMap::from([("label".to_string(), vec![RELEASE.to_string()])]);
        let options = ListContainersOptionsBuilder::default()
            .all(true)
            .filters(&filters)
            .build();
        let listed = self.api.list_containers(Some(options)).await?;
        let mut containers = Vec::new();
        for name in listed
            .into_iter()
            .filter_map(|c| c.names?.into_iter().next())
        {
            let name = name.trim_start_matches('/');
            if name.starts_with(NAME_PREFIX)
                && let Some(container) = self.find(name).await?
            {
                containers.push(container);
            }
        }
        Ok(containers)
    }

    async fn find(&self, name: &str) -> Result<Option<Container>> {
        let info = match self.api.inspect_container(name, None).await {
            Ok(info) => info,
            Err(e) if status(&e) == Some(404) => return Ok(None),
            Err(e) => return Err(e).context("inspecting the container"),
        };
        let labels: BTreeMap<String, String> = info
            .config
            .and_then(|c| c.labels)
            .unwrap_or_default()
            .into_iter()
            .collect();
        let engine_state = info.state.unwrap_or_default();
        let state = match engine_state.status {
            Some(ContainerStateStatusEnum::RUNNING) => ContainerState::Running,
            Some(ContainerStateStatusEnum::RESTARTING) => ContainerState::Restarting,
            Some(ContainerStateStatusEnum::CREATED) => ContainerState::Created,
            _ => ContainerState::Stopped,
        };
        let key = labels.get(PORT).map(|p| format!("{p}/tcp"));
        let port = key.and_then(|key| {
            let bindings = info.network_settings?.ports?.remove(&key)??;
            bindings
                .into_iter()
                .find(|b| b.host_ip.as_deref() == Some("127.0.0.1"))?
                .host_port?
                .parse()
                .ok()
        });
        Ok(Some(Container {
            name: name.to_string(),
            state,
            health: engine_state
                .health
                .and_then(|h| h.status)
                .map(|s| s.to_string())
                .filter(|s| s != "none" && !s.is_empty()),
            exit_code: (state == ContainerState::Stopped)
                .then_some(engine_state.exit_code)
                .flatten(),
            port,
            labels,
        }))
    }

    async fn create(&self, plan: &ContainerPlan) -> Result<()> {
        // A bridge per service keeps services from reaching each other.
        let network = NetworkCreateRequest {
            name: plan.network.clone(),
            driver: Some("bridge".into()),
            ..Default::default()
        };
        if let Err(e) = self.api.create_network(network).await
            && status(&e) != Some(409)
        {
            return Err(e).context("creating the service network");
        }
        let port = format!("{}/tcp", plan.port);
        let memory = i64::from(plan.memory_mb) * 1024 * 1024;
        let host = HostConfig {
            network_mode: Some(plan.network.clone()),
            // Loopback only: the gateway is the single way in. The engine picks
            // the port, which is looked up on each connection.
            port_bindings: Some(HashMap::from([(
                port.clone(),
                Some(vec![PortBinding {
                    host_ip: Some("127.0.0.1".into()),
                    host_port: Some(String::new()),
                }]),
            )])),
            restart_policy: Some(RestartPolicy {
                name: Some(RestartPolicyNameEnum::UNLESS_STOPPED),
                maximum_retry_count: None,
            }),
            memory: Some(memory),
            memory_swap: Some(memory),
            nano_cpus: Some(i64::from(plan.cpu_millis) * 1_000_000),
            pids_limit: Some(512),
            cap_drop: Some(
                ["NET_RAW", "MKNOD", "AUDIT_WRITE"]
                    .map(String::from)
                    .to_vec(),
            ),
            security_opt: Some(vec!["no-new-privileges".into()]),
            log_config: Some(HostConfigLogConfig {
                typ: Some("json-file".into()),
                config: Some(HashMap::from([
                    ("max-size".into(), "10m".into()),
                    ("max-file".into(), "3".into()),
                ])),
            }),
            ..Default::default()
        };
        let body = ContainerCreateBody {
            image: Some(plan.image.clone()),
            env: Some(plan.env.iter().map(|(k, v)| format!("{k}={v}")).collect()),
            labels: Some(plan.labels.clone().into_iter().collect()),
            cmd: plan.command.clone(),
            entrypoint: plan.entrypoint.clone(),
            exposed_ports: Some(vec![port]),
            host_config: Some(host),
            ..Default::default()
        };
        let options = CreateContainerOptionsBuilder::default()
            .name(&plan.name)
            .build();
        self.api
            .create_container(Some(options), body)
            .await
            .context("creating the container")?;
        Ok(())
    }

    async fn start(&self, name: &str) -> Result<()> {
        unchanged(self.api.start_container(name, None).await).context("starting the container")
    }

    async fn stop(&self, name: &str) -> Result<()> {
        unchanged(self.api.stop_container(name, None).await).context("stopping the container")
    }

    async fn restart(&self, name: &str) -> Result<()> {
        self.api
            .restart_container(name, None)
            .await
            .context("restarting the container")
    }

    async fn remove(&self, name: &str) -> Result<()> {
        let network = self.network_of(name).await;
        // Let it shut down cleanly first; the forced removal covers the rest.
        let _ = self.api.stop_container(name, None).await;
        let options = RemoveContainerOptionsBuilder::default().force(true).build();
        match self.api.remove_container(name, Some(options)).await {
            Ok(()) => {}
            Err(e) if status(&e) == Some(404) => {}
            Err(e) => return Err(anyhow!(e).context("removing the container")),
        }
        // Refused while another release of the service is still attached.
        if let Some(network) = network.filter(|n| n.starts_with(NAME_PREFIX)) {
            let _ = self.api.remove_network(&network).await;
        }
        Ok(())
    }

    async fn logs(&self, name: &str, tail: u32) -> Result<Vec<String>> {
        let options = LogsOptionsBuilder::default()
            .stdout(true)
            .stderr(true)
            .tail(&tail.to_string())
            .build();
        let mut stream = self.api.logs(name, Some(options));
        let mut lines = std::collections::VecDeque::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("reading logs")?;
            for line in String::from_utf8_lossy(chunk.as_ref()).lines() {
                let end = line.floor_char_boundary(MAX_LOG_LINE);
                lines.push_back(line[..end].to_string());
                if lines.len() > tail as usize {
                    lines.pop_front();
                }
            }
        }
        Ok(lines.into())
    }

    async fn stats(&self, name: &str) -> Result<ReleaseStats> {
        let options = StatsOptionsBuilder::default()
            .stream(false)
            .one_shot(true)
            .build();
        let stats = self
            .api
            .stats(name, Some(options))
            .next()
            .await
            .context("the engine sent no statistics")??;
        let cpu = stats.cpu_stats.unwrap_or_default();
        let memory = stats.memory_stats.unwrap_or_default();
        Ok(ReleaseStats {
            cpu_total_ns: cpu.cpu_usage.and_then(|u| u.total_usage).unwrap_or(0),
            system_cpu_ns: cpu.system_cpu_usage.unwrap_or(0),
            memory_bytes: memory.usage.unwrap_or(0),
            memory_limit_bytes: memory.limit.unwrap_or(0),
        })
    }
}
