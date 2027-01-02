#![allow(dead_code)]
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{Arc, Mutex},
};

use anyhow::{Result, bail};
use async_trait::async_trait;
use hoplet_agent::{
    runner::Agent,
    runtime::{Container, ContainerPlan, Engine, Runtime, RuntimeConfig},
};
use hoplet_agent_protocol::*;

/// An in-memory engine host.
#[derive(Default)]
pub struct FakeEngine {
    pub containers: Mutex<HashMap<String, Container>>,
    pub plans: Mutex<Vec<ContainerPlan>>,
    pub calls: Mutex<Vec<String>>,
    /// Loopback port a started container publishes.
    pub port: Mutex<Option<u16>>,
    pub image_platform: Mutex<Option<String>>,
    pub fail_create: Mutex<Option<String>>,
    pub release_exit: Mutex<Option<i64>>,
}

impl FakeEngine {
    fn set(&self, name: &str, state: ContainerState) -> Result<()> {
        self.calls.lock().unwrap().push(format!("{state:?} {name}"));
        let port = *self.port.lock().unwrap();
        match self.containers.lock().unwrap().get_mut(name) {
            Some(c) => {
                c.state = state;
                c.port = (state == ContainerState::Running).then_some(port).flatten();
                Ok(())
            }
            None => bail!("no such container"),
        }
    }
}

#[async_trait]
impl Engine for FakeEngine {
    async fn pull(&self, image: &str, _: Option<&RegistryCredential>) -> Result<String> {
        self.calls.lock().unwrap().push(format!("pull {image}"));
        let platform = self.image_platform.lock().unwrap().clone();
        Ok(platform.unwrap_or_else(Agent::platform))
    }

    async fn list(&self) -> Result<Vec<Container>> {
        Ok(self.containers.lock().unwrap().values().cloned().collect())
    }

    async fn find(&self, name: &str) -> Result<Option<Container>> {
        Ok(self.containers.lock().unwrap().get(name).cloned())
    }

    async fn create(&self, plan: &ContainerPlan) -> Result<()> {
        if let Some(message) = self.fail_create.lock().unwrap().clone() {
            bail!(message);
        }
        self.plans.lock().unwrap().push(plan.clone());
        self.containers.lock().unwrap().insert(
            plan.name.clone(),
            Container {
                name: plan.name.clone(),
                labels: plan.labels.clone(),
                state: ContainerState::Created,
                health: None,
                oom_killed: false,
                exit_code: None,
                port: None,
            },
        );
        Ok(())
    }

    async fn start(&self, name: &str) -> Result<()> {
        self.set(name, ContainerState::Running)?;
        if let Some(code) = *self.release_exit.lock().unwrap() {
            let mut containers = self.containers.lock().unwrap();
            let c = containers.get_mut(name).unwrap();
            c.state = ContainerState::Stopped;
            c.exit_code = Some(code);
        }
        Ok(())
    }

    async fn stop(&self, name: &str) -> Result<()> {
        self.set(name, ContainerState::Stopped)
    }

    async fn restart(&self, name: &str) -> Result<()> {
        self.set(name, ContainerState::Running)
    }

    async fn remove(&self, name: &str) -> Result<()> {
        self.calls.lock().unwrap().push(format!("remove {name}"));
        self.containers.lock().unwrap().remove(name);
        Ok(())
    }

    async fn logs(&self, _: &str, tail: u32) -> Result<Vec<String>> {
        Ok((0..tail)
            .map(|i| format!("{i} {}", "x".repeat(1000)))
            .collect())
    }

    async fn stats(&self, _: &str) -> Result<ReleaseStats> {
        Ok(ReleaseStats {
            cpu_total_ns: 1,
            system_cpu_ns: 2,
            memory_bytes: 3,
            memory_limit_bytes: 4,
        })
    }
}

pub fn config() -> RuntimeConfig {
    serde_json::from_value(serde_json::json!({
        "gateway": { "listen": "127.0.0.1:0", "allowed_peers": ["127.0.0.1"] },
        "max_memory_mb": 1024,
    }))
    .unwrap()
}

pub fn open(dir: &Path, engine: Arc<FakeEngine>) -> Arc<Runtime> {
    Runtime::open("m1", config(), dir, engine).unwrap()
}

pub fn target(release: &str, generation: u64) -> ReleaseTarget {
    ReleaseTarget {
        service_id: "svc".into(),
        release_id: release.into(),
        generation,
    }
}

pub fn spec() -> ReleaseSpec {
    ReleaseSpec {
        image: ImageRef {
            repository: "localhost:5000/p1/web".into(),
            digest: format!("sha256:{}", "a".repeat(64)),
        },
        platform: Agent::platform(),
        port: 8080,
        command: None,
        entrypoint: None,
        env: BTreeMap::from([("MODE".to_string(), "prod".to_string())]),
        release_command: None,
        volumes: Vec::new(),
        secrets_revision: "r1".into(),
        memory_mb: 256,
        cpu_millis: 500,
    }
}

pub const SECRET: &str = "hunter2-very-secret";

pub fn prepare_spec(release: &str, generation: u64, spec: ReleaseSpec) -> RuntimeAction {
    RuntimeAction::Prepare {
        target: target(release, generation),
        spec,
        secrets: BTreeMap::from([("TOKEN".to_string(), Secret::new(SECRET))]),
        credential: None,
    }
}

pub fn prepare(release: &str, generation: u64) -> RuntimeAction {
    prepare_spec(release, generation, spec())
}

pub async fn run(
    runtime: &Arc<Runtime>,
    action: RuntimeAction,
) -> Result<RuntimeReply, RuntimeError> {
    runtime
        .handle(RuntimeCommand {
            request_id: "req".into(),
            machine_id: "m1".into(),
            action,
        })
        .await
}

pub async fn code(runtime: &Arc<Runtime>, action: RuntimeAction) -> RuntimeErrorCode {
    run(runtime, action).await.expect_err("refused").code
}
