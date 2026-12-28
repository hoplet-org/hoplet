//! Frames, version negotiation and size bounds.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::job::{JobResult, JobSpec, RejectCode};

/// Protocol major spoken by this build.
pub const PROTOCOL_MAJOR: u16 = 1;
/// Largest frame either side sends or accepts.
pub const MAX_FRAME_BYTES: usize = 256 * 1024;
/// Largest build log line carried in a frame.
pub const MAX_LOG_LINE: usize = 4096;
/// Most log lines in one `Progress` frame. Even fully JSON-escaped they fit.
pub const MAX_LOG_BATCH: usize = 8;
/// WebSocket path the agent connects to on the agent listener.
pub const STREAM_PATH: &str = "/agent/v1/stream";

/// Path of a job's source archive on the agent listener.
pub fn source_path(job_id: &str) -> String {
    format!("/agent/v1/jobs/{job_id}/source")
}

/// Inclusive range of protocol majors a peer speaks. Minor changes only add
/// optional fields, so they are not negotiated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolRange {
    pub min: u16,
    pub max: u16,
}

impl ProtocolRange {
    pub const CURRENT: Self = Self {
        min: PROTOCOL_MAJOR,
        max: PROTOCOL_MAJOR,
    };

    /// Highest major both sides speak.
    pub fn negotiate(self, other: Self) -> Option<u16> {
        let major = self.max.min(other.max);
        (major >= self.min.max(other.min)).then_some(major)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Run Dockerfile builds and push the image.
    Build,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// Must match the identity in the client certificate.
    pub machine_id: String,
    pub agent_version: String,
    pub protocol: ProtocolRange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    /// What the agent can do. The controller intersects this with its grants.
    pub capabilities: Vec<Capability>,
    /// Engine name and version, or `None` when the engine is unreachable.
    pub engine: Option<String>,
    pub os: String,
    pub arch: String,
    pub cpus: u32,
    pub memory_bytes: u64,
    pub free_disk_bytes: u64,
    pub slots: u32,
    pub available_slots: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heartbeat {
    pub free_disk_bytes: u64,
    pub available_slots: u32,
    /// Jobs still being worked on; the controller renews their leases.
    pub active_jobs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    /// Per-job, starting at 1 with no holes on the agent side.
    pub seq: u64,
    pub stream: LogStream,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStream {
    Build,
    Stdout,
    Stderr,
}

/// Short-lived push credential for one job's repository. Never journaled.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryCredential {
    /// Registry host as it appears in the repository, e.g. `registry.example.com:5000`.
    pub registry: String,
    pub username: String,
    pub password: String,
}

impl fmt::Debug for RegistryCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegistryCredential")
            .field("registry", &self.registry)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentFrame {
    Hello(Hello),
    Inventory(Inventory),
    Heartbeat(Heartbeat),
    /// The job is journaled and will run (or already did).
    Accept {
        job_id: String,
    },
    /// The job was not journaled.
    Reject {
        job_id: String,
        code: RejectCode,
        message: String,
    },
    Progress {
        job_id: String,
        /// Sequences below `lines[0].seq` that were asked for but are gone.
        gap: bool,
        lines: Vec<LogLine>,
    },
    Result {
        job_id: String,
        attempt: u32,
        generation: u64,
        result: JobResult,
    },
    Error(ProtocolError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol: u16,
    pub heartbeat_interval_ms: u64,
    /// Next log sequence the controller wants, per unfinished or unacked job.
    #[serde(default)]
    pub log_cursors: Vec<LogCursor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogCursor {
    pub job_id: String,
    pub next_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub job: JobSpec,
    /// Beside the job, not inside it, so it is never persisted or hashed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<RegistryCredential>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
// Frames are decoded and consumed one at a time, so the size gap costs nothing.
#[allow(clippy::large_enum_variant)]
pub enum ControllerFrame {
    Welcome(Welcome),
    Offer(Offer),
    Cancel {
        job_id: String,
    },
    /// The result is durably recorded; the agent may forget to resend it.
    Ack {
        job_id: String,
    },
    Error(ProtocolError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    UnsupportedVersion,
    StaleSession,
    IdentityMismatch,
    Revoked,
    BadFrame,
}

/// What travels on the wire. `epoch` is 0 only in `Hello`. The envelope of
/// `Welcome` assigns it: strictly increasing per machine, across controller
/// restarts. Frames must not declare their own `epoch` field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope<T> {
    pub epoch: u64,
    #[serde(flatten)]
    pub frame: T,
}

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("frame is larger than {MAX_FRAME_BYTES} bytes")]
    TooLarge,
    /// Includes frame types from a newer minor, which receivers may skip.
    #[error("invalid frame: {0}")]
    Invalid(#[from] serde_json::Error),
}

pub fn encode<T: Serialize>(epoch: u64, frame: &T) -> Result<String, FrameError> {
    let text = serde_json::to_string(&Envelope { epoch, frame })?;
    if text.len() > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge);
    }
    Ok(text)
}

pub fn decode<T: for<'de> Deserialize<'de>>(text: &str) -> Result<Envelope<T>, FrameError> {
    if text.len() > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge);
    }
    Ok(serde_json::from_str(text)?)
}
