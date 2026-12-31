//! Release B: remote stateless services, on their own stream so the release A
//! build frames stay exactly as they are.
//!
//! Release mutations are fenced. Terminal frames are session-bound and never
//! replayed. Mounts name container paths only, never host paths.

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    frame::{ProtocolError, ProtocolRange, RegistryCredential},
    job::{is_image_digest, is_repository, is_safe_id},
};

/// WebSocket path of the runtime stream on the agent listener.
pub const RUNTIME_STREAM_PATH: &str = "/agent/v1/runtime";
/// Every route name ends in this. The gateway certificate covers `*.` of it.
pub const GATEWAY_DOMAIN: &str = "gateway.hoplet.internal";
/// Most secret and plain environment bytes in one release.
pub const MAX_ENV_BYTES: usize = 64 * 1024;
/// Most log lines and bytes in one reply.
pub const MAX_LOG_TAIL: u32 = 500;
pub const MAX_LOG_BYTES: usize = 64 * 1024;

/// The TLS server name the edge uses to reach one release through the gateway.
pub fn route_name(service_id: &str, release_id: &str) -> String {
    format!("r-{}.{GATEWAY_DOMAIN}", release_key(service_id, release_id))
}

/// Stable, short and unambiguous name for a release on a host.
pub fn release_key(service_id: &str, release_id: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(service_id.as_bytes());
    hash.update([0]);
    hash.update(release_id.as_bytes());
    hex::encode(&hash.finalize()[..16])
}

/// A secret value. Never printed; keep it out of anything durable.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// An image that cannot move: there is no tag field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageRef {
    pub repository: String,
    /// Manifest digest, `sha256:...`.
    pub digest: String,
}

impl ImageRef {
    pub fn reference(&self) -> String {
        format!("{}@{}", self.repository, self.digest)
    }
}

/// Which release a command is about, and how new the controller's decision is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseTarget {
    pub service_id: String,
    pub release_id: String,
    /// Raised by the controller for every new decision about the service,
    /// rollbacks included. A host refuses anything lower than it has seen.
    pub generation: u64,
}

/// The fixed definition of a release. A changed definition is a new release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseSpec {
    pub image: ImageRef,
    /// `linux/amd64` or `linux/arm64`.
    pub platform: String,
    /// Port the process listens on inside the container.
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrypoint: Option<Vec<String>>,
    /// Non-secret environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Changes whenever any secret value does; the values are never hashed.
    pub secrets_revision: String,
    /// Requires the release_command_v1 capability. Never sent to older agents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_command: Option<Secret>,
    /// Container destinations only. The agent derives every volume name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volumes: Vec<String>,
    pub memory_mb: u32,
    /// 1000 is one CPU.
    pub cpu_millis: u32,
}

pub fn valid_volume_paths(paths: &[String]) -> bool {
    paths.len() <= 8
        && paths.iter().enumerate().all(|(index, path)| {
            path.starts_with('/')
                && path.len() <= 255
                && !path.ends_with(".sock")
                && path
                    .split('/')
                    .skip(1)
                    .all(|s| !matches!(s, "" | "." | ".."))
                && path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/-_.@+".contains(&b))
                && ![
                    "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/proc", "/run", "/sbin",
                    "/sys", "/usr", "/var/run",
                ]
                .iter()
                .any(|root| path == *root || path.starts_with(&format!("{root}/")))
                && paths[..index].iter().all(|p| {
                    p != path
                        && !p.starts_with(&format!("{path}/"))
                        && !path.starts_with(&format!("{p}/"))
                })
        })
}

impl ReleaseSpec {
    pub fn hash(&self) -> String {
        let json = serde_json::to_vec(self).expect("spec serializes");
        hex::encode(Sha256::digest(json))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
// Commands are decoded and consumed one at a time.
#[allow(clippy::large_enum_variant)]
pub enum RuntimeAction {
    /// Pull the image and create the container without starting it.
    Prepare {
        target: ReleaseTarget,
        spec: ReleaseSpec,
        /// Held in memory for the create call only.
        #[serde(default)]
        secrets: BTreeMap<String, Secret>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential: Option<RegistryCredential>,
    },
    Start {
        target: ReleaseTarget,
    },
    Stop {
        target: ReleaseTarget,
    },
    Restart {
        target: ReleaseTarget,
    },
    Remove {
        target: ReleaseTarget,
    },
    /// Let the gateway accept the release's route name.
    Expose {
        target: ReleaseTarget,
    },
    Unexpose {
        target: ReleaseTarget,
    },
    /// HTTP GET on the release's loopback port.
    Probe {
        target: ReleaseTarget,
        path: String,
        timeout_ms: u32,
    },
    /// What is on the host, for one service or all of them.
    Inspect {
        #[serde(default)]
        service_id: Option<String>,
    },
    Logs {
        service_id: String,
        release_id: String,
        tail: u32,
    },
    Terminal {
        service_id: String,
        release_id: String,
        session: String,
        open: bool,
        close: bool,
        size: Option<(u16, u16)>,
        input_hex: Secret,
    },
    Stats {
        service_id: String,
        release_id: String,
    },
}

impl RuntimeAction {
    /// The target of an operation that changes the host, and so is fenced.
    pub fn mutation(&self) -> Option<&ReleaseTarget> {
        match self {
            Self::Prepare { target, .. }
            | Self::Start { target }
            | Self::Stop { target }
            | Self::Restart { target }
            | Self::Remove { target }
            | Self::Expose { target }
            | Self::Unexpose { target } => Some(target),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeCommand {
    /// Echoed in the reply.
    pub request_id: String,
    pub machine_id: String,
    pub action: RuntimeAction,
}

fn is_env_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl RuntimeCommand {
    /// Structural checks both sides apply. Returns the offending field.
    pub fn validate(&self) -> Result<(), &'static str> {
        let check = |ok: bool, field| if ok { Ok(()) } else { Err(field) };
        let ids = |service: &str, release: &str| {
            check(is_safe_id(service), "service_id")?;
            check(is_safe_id(release), "release_id")
        };
        check(is_safe_id(&self.request_id), "request_id")?;
        check(is_safe_id(&self.machine_id), "machine_id")?;
        if let Some(t) = self.action.mutation() {
            ids(&t.service_id, &t.release_id)?;
        }
        match &self.action {
            RuntimeAction::Prepare { spec, secrets, .. } => {
                check(
                    is_repository(&spec.image.repository) && is_image_digest(&spec.image.digest),
                    "image",
                )?;
                check(
                    matches!(spec.platform.as_str(), "linux/amd64" | "linux/arm64"),
                    "platform",
                )?;
                check(spec.port != 0, "port")?;
                check(is_safe_id(&spec.secrets_revision), "secrets_revision")?;
                check(spec.memory_mb >= 16, "memory_mb")?;
                check(spec.cpu_millis >= 10, "cpu_millis")?;
                let plain = spec.env.iter().map(|(k, v)| (k, v.as_str()));
                let secret = secrets.iter().map(|(k, v)| (k, v.expose()));
                let mut bytes = 0;
                for (name, value) in plain.chain(secret) {
                    check(is_env_name(name) && !value.contains('\0'), "env")?;
                    bytes += name.len() + value.len();
                }
                check(bytes <= MAX_ENV_BYTES, "env")?;
                check(secrets.keys().all(|k| !spec.env.contains_key(k)), "secrets")?;
                check(valid_volume_paths(&spec.volumes), "volumes")?;
                if let Some(command) = &spec.release_command {
                    let text = command.expose();
                    check(
                        !text.trim().is_empty() && text.len() <= 16384 && !text.contains('\0'),
                        "release_command",
                    )?;
                }
                let args = spec.command.iter().chain(&spec.entrypoint).flatten();
                check(
                    args.map(|a| a.len() + 1).sum::<usize>() <= 16 * 1024,
                    "command",
                )
            }
            RuntimeAction::Probe {
                target,
                path,
                timeout_ms,
            } => {
                ids(&target.service_id, &target.release_id)?;
                check(
                    path.starts_with('/')
                        && path.len() <= 512
                        && path.bytes().all(|b| b.is_ascii_graphic()),
                    "path",
                )?;
                check((1..=60_000).contains(timeout_ms), "timeout_ms")
            }
            RuntimeAction::Inspect { service_id } => {
                check(service_id.as_deref().is_none_or(is_safe_id), "service_id")
            }
            RuntimeAction::Logs {
                service_id,
                release_id,
                tail,
            } => {
                ids(service_id, release_id)?;
                check((1..=MAX_LOG_TAIL).contains(tail), "tail")
            }
            RuntimeAction::Terminal {
                service_id,
                release_id,
                session,
                open,
                close,
                size,
                input_hex,
            } => {
                ids(service_id, release_id)?;
                check(is_safe_id(session) && !(*open && *close), "session")?;
                check(
                    size.is_none_or(|(cols, rows)| {
                        (20..=500).contains(&cols) && (5..=200).contains(&rows)
                    }),
                    "size",
                )?;
                let data = input_hex.expose();
                check(
                    data.len() <= 131072
                        && data.len().is_multiple_of(2)
                        && data.bytes().all(|b| b.is_ascii_hexdigit()),
                    "input",
                )
            }
            RuntimeAction::Stats {
                service_id,
                release_id,
            } => ids(service_id, release_id),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerState {
    Created,
    Running,
    Restarting,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedRelease {
    pub service_id: String,
    pub release_id: String,
    /// Generation that prepared it.
    pub generation: u64,
    pub spec_hash: String,
    /// `repository@sha256:...`.
    pub image: String,
    pub state: ContainerState,
    /// The image's own health check, if it has one.
    pub health: Option<String>,
    #[serde(default)]
    pub oom_killed: bool,
    pub exit_code: Option<i64>,
    pub exposed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseStats {
    pub cpu_total_ns: u64,
    pub system_cpu_ns: u64,
    pub memory_bytes: u64,
    pub memory_limit_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuntimeReply {
    Release(ObservedRelease),
    Removed,
    Exposed {
        route_name: String,
    },
    Unexposed,
    Probe {
        status: u16,
    },
    Inventory {
        releases: Vec<ObservedRelease>,
        truncated: bool,
    },
    Logs {
        lines: Vec<String>,
        truncated: bool,
    },
    Terminal {
        output_hex: Secret,
        closed: bool,
    },
    Stats(ReleaseStats),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeErrorCode {
    Invalid,
    WrongMachine,
    WrongPlatform,
    /// A newer generation of this service has been seen.
    Superseded,
    /// Same release ID with a different definition.
    PayloadChanged,
    NotFound,
    /// Something Hoplet did not create is in the way.
    Conflict,
    Busy,
    /// Over this host's limits.
    Limit,
    Registry,
    Engine,
    /// The probe got no answer.
    Unreachable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeError {
    pub code: RuntimeErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RuntimeOutcome {
    Ok { reply: RuntimeReply },
    Error { error: RuntimeError },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayAdvert {
    /// Private `ip:port` the edge connects to. The controller must approve it.
    pub address: String,
    /// The only certificate the edge should trust for that address.
    pub certificate_pem: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeHello {
    /// Must match the identity in the client certificate.
    pub machine_id: String,
    pub agent_version: String,
    pub protocol: ProtocolRange,
    pub platform: String,
    pub gateway: GatewayAdvert,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuntimeAgentFrame {
    Hello(RuntimeHello),
    Done {
        request_id: String,
        outcome: RuntimeOutcome,
    },
    Heartbeat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeWelcome {
    pub protocol: u16,
    pub heartbeat_interval_ms: u64,
    /// SHA-256 (hex) of the DER client certificate the edge proxy presents to
    /// the gateway. `None` closes the gateway to everyone.
    pub edge_certificate_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuntimeControllerFrame {
    Welcome(RuntimeWelcome),
    Command(Box<RuntimeCommand>),
    Error(ProtocolError),
}
