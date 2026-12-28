#![allow(dead_code)]
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use hoplet_agent::{
    config::Config,
    runner::{Agent, Executor, JobError, LogSink, SessionCursor},
};
use hoplet_agent_protocol::*;
use tokio::sync::Semaphore;

/// Succeeds once a permit is added to `gate`.
pub struct Gated {
    pub gate: Semaphore,
    pub runs: AtomicUsize,
}

impl Gated {
    pub fn new(permits: usize) -> Arc<Self> {
        Arc::new(Self {
            gate: Semaphore::new(permits),
            runs: AtomicUsize::new(0),
        })
    }
}

pub fn digest() -> String {
    format!("sha256:{}", "1".repeat(64))
}

#[async_trait]
impl Executor for Gated {
    async fn execute(
        &self,
        job: &JobSpec,
        _: Option<RegistryCredential>,
        log: &LogSink,
    ) -> Result<Artifact, JobError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        log.line(LogStream::Build, "building");
        self.gate.acquire().await.unwrap().forget();
        Ok(Artifact {
            repository: job.build.repository.clone(),
            digest: digest(),
            platform: job.build.platform.clone(),
            source_commit: job.build.source_commit.clone(),
            job_id: job.job_id.clone(),
        })
    }

    async fn engine(&self) -> Option<String> {
        Some("fake".into())
    }
}

pub fn config(state_dir: &Path, slots: u32) -> Config {
    serde_json::from_value(serde_json::json!({
        "controller_url": "https://localhost:1",
        "machine_id": "m1",
        "ca_file": "unused",
        "cert_file": "unused",
        "key_file": "unused",
        "state_dir": state_dir,
        "slots": slots,
        "min_free_disk_bytes": 0,
    }))
    .unwrap()
}

pub fn payload() -> BuildPayload {
    BuildPayload {
        project_id: "p1".into(),
        source_commit: "abcdef1".into(),
        archive_sha256: "a".repeat(64),
        archive_bytes: 10,
        dockerfile: "Dockerfile".into(),
        platform: Agent::platform(),
        repository: "localhost:5000/p1/web".into(),
        build_args: Default::default(),
        limits: BuildLimits {
            memory_mb: 512,
            cpu_millis: 1000,
            timeout_ms: 600_000,
            max_source_bytes: 1 << 20,
        },
    }
}

pub fn spec(job_id: &str, build: BuildPayload) -> JobSpec {
    JobSpec {
        job_id: job_id.into(),
        deployment_id: format!("dep-{job_id}"),
        operation: Operation::Build,
        machine_id: "m1".into(),
        generation: 1,
        attempt: 1,
        payload_hash: build.hash(),
        build,
    }
}

pub fn offer(job: JobSpec) -> Offer {
    Offer {
        job,
        credential: None,
    }
}

pub async fn result_of(agent: &Arc<Agent>, job_id: &str) -> JobResult {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let frames = agent.pending(&mut SessionCursor::default());
            for frame in frames {
                if let AgentFrame::Result {
                    job_id: id, result, ..
                } = frame
                    && id == job_id
                {
                    return result;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("job finishes")
}

pub fn rejected(frame: Option<AgentFrame>) -> Option<RejectCode> {
    match frame {
        Some(AgentFrame::Reject { code, .. }) => Some(code),
        None => None,
        other => panic!("unexpected {other:?}"),
    }
}
