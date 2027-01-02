//! Job model, validation and the controller-side result rules.

use std::{collections::BTreeMap, path::Component};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Build,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobSpec {
    pub job_id: String,
    pub deployment_id: String,
    pub operation: Operation,
    /// Target machine.
    pub machine_id: String,
    /// Raised when the controller supersedes this deployment's work.
    pub generation: u64,
    /// `(deployment_id, operation, attempt)` is unique.
    pub attempt: u32,
    pub build: BuildPayload,
    /// [`BuildPayload::hash`] of `build`.
    pub payload_hash: String,
}

/// A Dockerfile build. Carries no secrets; `build_args` must be non-secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildPayload {
    /// Cache isolation boundary.
    pub project_id: String,
    /// Commit the controller resolved once and archived.
    pub source_commit: String,
    pub archive_sha256: String,
    pub archive_bytes: u64,
    /// Relative to the archive root.
    pub dockerfile: String,
    /// `linux/amd64` or `linux/arm64`; must be the builder's own.
    pub platform: String,
    /// Push repository without tag or digest, e.g. `registry.example.com/p1/web`.
    pub repository: String,
    #[serde(default)]
    pub build_args: BTreeMap<String, String>,
    pub limits: BuildLimits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildLimits {
    pub memory_mb: u32,
    /// 1000 is one CPU.
    pub cpu_millis: u32,
    /// Measured by the agent from acceptance, so clock skew does not matter.
    pub timeout_ms: u64,
    /// Largest unpacked source tree.
    pub max_source_bytes: u64,
}

impl BuildPayload {
    /// SHA-256 of the canonical JSON (fixed field order, sorted maps).
    pub fn hash(&self) -> String {
        let json = serde_json::to_vec(self).expect("payload serializes");
        hex::encode(Sha256::digest(json))
    }
}

/// Safe as a file name, image tag component and URL segment.
pub fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn is_hex(value: &str, len: std::ops::RangeInclusive<usize>) -> bool {
    len.contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn is_image_digest(value: &str) -> bool {
    value
        .strip_prefix("sha256:")
        .is_some_and(|h| is_hex(h, 64..=64))
}

/// `host[:port]/path`, with an explicit registry host and no tag or digest.
pub fn is_repository(value: &str) -> bool {
    let Some((host, path)) = value.split_once('/') else {
        return false;
    };
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    let explicit_host = name == "localhost" || name.contains('.') || port.is_some();
    value.len() <= 255
        && explicit_host
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
        && port.is_none_or(|p| p.parse::<u16>().is_ok())
        && path.split('/').all(|part| {
            part.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                && part.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
                })
        })
}

fn is_relative_file(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && !path.chars().any(char::is_control)
        && std::path::Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

impl JobSpec {
    /// Structural checks both sides apply before using any field.
    pub fn validate(&self) -> Result<(), &'static str> {
        let b = &self.build;
        let checks = [
            (is_safe_id(&self.job_id), "job_id"),
            (is_safe_id(&self.deployment_id), "deployment_id"),
            (is_safe_id(&self.machine_id), "machine_id"),
            (is_safe_id(&b.project_id), "project_id"),
            (is_hex(&b.source_commit, 7..=64), "source_commit"),
            (is_hex(&b.archive_sha256, 64..=64), "archive_sha256"),
            (b.archive_bytes > 0, "archive_bytes"),
            (is_relative_file(&b.dockerfile), "dockerfile"),
            (
                matches!(b.platform.as_str(), "linux/amd64" | "linux/arm64"),
                "platform",
            ),
            (is_repository(&b.repository), "repository"),
            (
                b.build_args.len() <= 128
                    && b.build_args.iter().all(|(k, v)| {
                        !k.is_empty()
                            && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                            && v.len() <= 8192
                    }),
                "build_args",
            ),
            (b.limits.memory_mb >= 128, "memory_mb"),
            (b.limits.cpu_millis >= 100, "cpu_millis"),
            (b.limits.timeout_ms > 0, "timeout_ms"),
            (b.limits.max_source_bytes > 0, "max_source_bytes"),
            (self.payload_hash == b.hash(), "payload_hash"),
        ];
        match checks.iter().find(|(ok, _)| !ok) {
            Some((_, field)) => Err(field),
            None => Ok(()),
        }
    }

    /// Tag isolated to this attempt, so a late push never overwrites another.
    pub fn image_tag(&self) -> String {
        format!("{}-a{}", self.job_id, self.attempt)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectCode {
    Invalid,
    WrongMachine,
    WrongPlatform,
    /// Same job ID (or deployment, operation and attempt) with a different body.
    PayloadChanged,
    /// A newer generation of this deployment has been seen.
    Superseded,
    NoSlot,
    LowDisk,
    /// The agent could not persist the job.
    Journal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    pub repository: String,
    /// Manifest digest. The controller verifies it against the registry.
    pub digest: String,
    pub platform: String,
    pub source_commit: String,
    pub job_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    /// Source archive could not be fetched or did not verify.
    Source,
    Build,
    /// Push or registry authentication failed.
    Registry,
    Timeout,
    /// The agent stopped mid-job. The outcome is unknown and a new attempt is safe.
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum JobResult {
    Succeeded { artifact: Artifact },
    Failed { code: FailureCode, message: String },
    Canceled,
}

/// Controller-side job state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Assigned,
    Running,
    /// The outcome is uncertain: lost session or expired lease.
    Reconciling,
    Succeeded,
    Failed,
    Canceled,
}

impl JobState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Canceled)
    }

    pub fn can_become(self, next: Self) -> bool {
        use JobState::*;
        match self {
            Queued => matches!(next, Assigned | Failed | Canceled),
            Assigned => matches!(
                next,
                Queued | Running | Reconciling | Succeeded | Failed | Canceled
            ),
            Running => matches!(next, Reconciling | Succeeded | Failed | Canceled),
            Reconciling => matches!(next, Running | Succeeded | Failed | Canceled),
            Succeeded | Failed | Canceled => false,
        }
    }
}

/// What the controller does with an incoming `Result`. It sends `Ack` in every
/// case, but only `Apply` may change the job or promote an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    Apply(JobState),
    /// Already recorded; the earlier `Ack` was lost.
    Duplicate,
    /// Canceled, or from an older attempt or generation.
    Superseded,
}

/// The controller's current view of the job row a result names.
#[derive(Debug, Clone, Copy)]
pub struct JobView {
    pub state: JobState,
    pub attempt: u32,
    pub generation: u64,
}

pub fn judge_result(
    job: JobView,
    attempt: u32,
    generation: u64,
    result: &JobResult,
) -> Disposition {
    if attempt != job.attempt || generation != job.generation {
        return Disposition::Superseded;
    }
    let next = match result {
        JobResult::Succeeded { .. } => JobState::Succeeded,
        JobResult::Failed { .. } => JobState::Failed,
        JobResult::Canceled => JobState::Canceled,
    };
    if job.state.can_become(next) {
        Disposition::Apply(next)
    } else if job.state == next {
        Disposition::Duplicate
    } else {
        Disposition::Superseded
    }
}
