//! The agent's job logic, independent of the transport.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::Result;
use async_trait::async_trait;
use hoplet_agent_protocol::*;
use tokio::{sync::Notify, task::AbortHandle};

use crate::{config::Config, journal::Journal};

/// Progress frames produced per call, which with the flush interval caps the
/// log rate.
const MAX_PROGRESS_PER_FLUSH: usize = 32;

#[derive(Debug)]
pub struct JobError {
    pub code: FailureCode,
    pub message: String,
}

impl JobError {
    pub fn new(code: FailureCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Does a job's work. Dropping the `execute` future must stop it.
#[async_trait]
pub trait Executor: Send + Sync + 'static {
    async fn execute(
        &self,
        job: &JobSpec,
        credential: Option<RegistryCredential>,
        log: &LogSink,
    ) -> Result<Artifact, JobError>;

    /// Stop engine work left by a previous process.
    async fn cleanup_orphans(&self) {}

    /// Engine name and version, or `None` when unreachable.
    async fn engine(&self) -> Option<String>;
}

pub struct LogSink {
    agent: Arc<Agent>,
    job_id: String,
}

impl LogSink {
    pub fn line(&self, stream: LogStream, text: &str) {
        self.agent
            .lock()
            .journal
            .append_log(&self.job_id, stream, text);
    }
}

/// What the current connection has already sent. A new one resends everything
/// the controller has not acknowledged.
#[derive(Default)]
pub struct SessionCursor {
    accepted: HashSet<String>,
    results: HashSet<String>,
    log_next: HashMap<String, u64>,
}

impl SessionCursor {
    pub fn resume(cursors: &[LogCursor]) -> Self {
        Self {
            log_next: cursors
                .iter()
                .map(|c| (c.job_id.clone(), c.next_seq.max(1)))
                .collect(),
            ..Self::default()
        }
    }

    /// Answer a repeated offer by announcing the job again.
    fn forget(&mut self, job_id: &str) {
        self.accepted.remove(job_id);
        self.results.remove(job_id);
    }
}

struct State {
    journal: Journal,
    running: HashMap<String, AbortHandle>,
}

pub struct Agent {
    pub config: Config,
    executor: Arc<dyn Executor>,
    state: Mutex<State>,
    /// Signaled when a job finishes, so the transport can flush early.
    pub finished: Notify,
}

impl Agent {
    /// Open the journal and settle whatever a previous process left unfinished.
    pub async fn open(config: Config, executor: Arc<dyn Executor>) -> Result<Arc<Self>> {
        let mut journal = Journal::open(&config.state_dir)?;
        executor.cleanup_orphans().await;
        let unfinished: Vec<String> = journal.active().map(|e| e.spec.job_id.clone()).collect();
        for job_id in unfinished {
            journal.update(&job_id, |e| {
                e.result = Some(if e.cancel_requested {
                    JobResult::Canceled
                } else {
                    JobResult::Failed {
                        code: FailureCode::Interrupted,
                        message: "the agent stopped while this job was running".into(),
                    }
                });
            })?;
        }
        Ok(Arc::new(Self {
            config,
            executor,
            state: Mutex::new(State {
                journal,
                running: HashMap::new(),
            }),
            finished: Notify::new(),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn arch() -> &'static str {
        match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => other,
        }
    }

    pub fn platform() -> String {
        format!("linux/{}", Self::arch())
    }

    fn free_disk(&self) -> u64 {
        let dir = std::fs::canonicalize(&self.config.state_dir)
            .unwrap_or_else(|_| self.config.state_dir.clone());
        // Unknown filesystems are not refused; the build itself would fail.
        let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
            return u64::MAX;
        };
        disks
            .iter()
            .filter(|d| dir.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())
            .map_or(u64::MAX, |d| d.available_space())
    }

    fn available_slots(&self, state: &State) -> u32 {
        let used = state.journal.active().count() as u32;
        self.config.slots.saturating_sub(used)
    }

    pub async fn inventory(&self) -> Inventory {
        let engine = self.executor.engine().await;
        let memory_bytes = sysinfo::System::new().map_or(0, |mut system| {
            system.refresh_memory();
            system.total_memory()
        });
        Inventory {
            capabilities: engine.iter().map(|_| Capability::Build).collect(),
            engine,
            os: std::env::consts::OS.into(),
            arch: Self::arch().into(),
            cpus: std::thread::available_parallelism().map_or(1, |n| n.get() as u32),
            memory_bytes,
            free_disk_bytes: self.free_disk(),
            slots: self.config.slots,
            available_slots: self.available_slots(&self.lock()),
        }
    }

    pub fn heartbeat(&self) -> Heartbeat {
        let free_disk_bytes = self.free_disk();
        let state = self.lock();
        Heartbeat {
            free_disk_bytes,
            available_slots: self.available_slots(&state),
            active_jobs: state
                .journal
                .active()
                .map(|e| e.spec.job_id.clone())
                .collect(),
        }
    }

    /// Journal and start an offered job. Returns a frame only to reject it;
    /// `pending` announces acceptance and results.
    pub fn offer(self: &Arc<Self>, offer: Offer, cursor: &mut SessionCursor) -> Option<AgentFrame> {
        let Offer { job, credential } = offer;
        let job_id = job.job_id.clone();
        let reject = |code, message: &str| {
            Some(AgentFrame::Reject {
                job_id: job_id.clone(),
                code,
                message: message.to_string(),
            })
        };
        if let Err(field) = job.validate() {
            return reject(RejectCode::Invalid, &format!("invalid {field}"));
        }
        if job.machine_id != self.config.machine_id {
            return reject(RejectCode::WrongMachine, "offered to another machine");
        }
        let free_disk = self.free_disk();

        // One lock across the checks and the write, so offers cannot share a slot.
        let mut state = self.lock();
        if let Some(known) = state.journal.get(&job_id) {
            if known.spec != job {
                return reject(RejectCode::PayloadChanged, "job ID reused with a new body");
            }
            cursor.forget(&job_id);
            // Offered again after an ack: the controller lost its record.
            if known.acked {
                let _ = state.journal.update(&job_id, |e| e.acked = false);
            }
            return None;
        }
        let same_work =
            |s: &JobSpec| s.deployment_id == job.deployment_id && s.operation == job.operation;
        if state
            .journal
            .entries()
            .any(|e| same_work(&e.spec) && e.spec.attempt == job.attempt)
        {
            return reject(RejectCode::PayloadChanged, "attempt already used");
        }
        if state
            .journal
            .entries()
            .any(|e| same_work(&e.spec) && e.spec.generation > job.generation)
        {
            return reject(RejectCode::Superseded, "a newer generation exists");
        }
        let canceled = state.journal.is_tombstoned(&job_id);
        if !canceled {
            if job.build.platform != Self::platform() {
                return reject(RejectCode::WrongPlatform, "builder has another platform");
            }
            if self.available_slots(&state) == 0 {
                return reject(RejectCode::NoSlot, "no free slot");
            }
            if free_disk < self.config.min_free_disk_bytes {
                return reject(RejectCode::LowDisk, "free disk is below the reserve");
            }
        }
        if let Err(e) = state.journal.accept(job.clone()) {
            tracing::error!(%job_id, "could not journal job: {e}");
            return reject(RejectCode::Journal, "could not persist the job");
        }
        if canceled {
            let _ = state
                .journal
                .update(&job_id, |e| e.result = Some(JobResult::Canceled));
            return None;
        }
        // Spawned under the lock so `cancel` always finds the handle.
        let agent = self.clone();
        let task = tokio::spawn(async move { agent.run_job(job, credential).await });
        state.running.insert(job_id, task.abort_handle());
        None
    }

    async fn run_job(self: Arc<Self>, job: JobSpec, credential: Option<RegistryCredential>) {
        let log = LogSink {
            agent: self.clone(),
            job_id: job.job_id.clone(),
        };
        let limit = job.build.limits.timeout_ms.min(self.config.max_timeout_ms);
        let executed = tokio::time::timeout(
            Duration::from_millis(limit),
            self.executor.execute(&job, credential, &log),
        )
        .await;
        let result = match executed {
            Ok(Ok(artifact)) => JobResult::Succeeded { artifact },
            Ok(Err(e)) => JobResult::Failed {
                code: e.code,
                message: e.message.chars().take(1000).collect(),
            },
            Err(_) => JobResult::Failed {
                code: FailureCode::Timeout,
                message: "the build exceeded its time limit".into(),
            },
        };
        self.finish(&job.job_id, result);
    }

    /// Record the first outcome of a job; later ones are ignored.
    fn finish(&self, job_id: &str, result: JobResult) {
        let mut state = self.lock();
        state.running.remove(job_id);
        if state
            .journal
            .get(job_id)
            .is_some_and(|e| e.result.is_none())
            && let Err(e) = state.journal.update(job_id, |e| e.result = Some(result))
        {
            tracing::error!(%job_id, "could not journal result: {e}");
        }
        drop(state);
        self.finished.notify_one();
    }

    /// Stop a job. A job that already finished keeps its result; the controller
    /// discards it. An unknown job is remembered so a late offer never runs.
    pub fn cancel(&self, job_id: &str) {
        if !is_safe_id(job_id) {
            return;
        }
        let mut state = self.lock();
        let saved = match state.journal.get(job_id) {
            None => state.journal.tombstone(job_id),
            Some(e) if e.result.is_some() => return,
            Some(_) => state.journal.update(job_id, |e| e.cancel_requested = true),
        };
        if let Err(e) = saved {
            tracing::error!(%job_id, "could not journal cancel: {e}");
        }
        let task = state.running.remove(job_id);
        drop(state);
        if let Some(task) = task {
            task.abort();
            self.finish(job_id, JobResult::Canceled);
        }
    }

    pub fn ack(&self, job_id: &str) {
        if let Err(e) = self.lock().journal.ack(job_id) {
            tracing::error!(%job_id, "could not journal ack: {e}");
        }
    }

    /// Frames this connection has not sent yet. Bounded per call; what is left
    /// stays in the journal, so a slow controller cannot grow memory.
    pub fn pending(&self, cursor: &mut SessionCursor) -> Vec<AgentFrame> {
        let state = self.lock();
        let mut entries: Vec<_> = state.journal.entries().filter(|e| !e.acked).collect();
        entries.sort_by_key(|e| e.order);
        let mut frames = Vec::new();
        let mut batches = 0;
        for entry in entries {
            let id = &entry.spec.job_id;
            if cursor.accepted.insert(id.clone()) {
                frames.push(AgentFrame::Accept { job_id: id.clone() });
            }
            let next = cursor.log_next.entry(id.clone()).or_insert(1);
            let mut drained = false;
            while batches < MAX_PROGRESS_PER_FLUSH {
                let (gap, lines) = state.journal.log_from(id, *next, MAX_LOG_BATCH);
                let Some(last) = lines.last() else {
                    drained = true;
                    break;
                };
                *next = last.seq + 1;
                batches += 1;
                frames.push(AgentFrame::Progress {
                    job_id: id.clone(),
                    gap,
                    lines,
                });
            }
            // The result follows the whole log.
            if drained
                && let Some(result) = &entry.result
                && cursor.results.insert(id.clone())
            {
                frames.push(AgentFrame::Result {
                    job_id: id.clone(),
                    attempt: entry.spec.attempt,
                    generation: entry.spec.generation,
                    result: result.clone(),
                });
            }
        }
        frames
    }
}
