//! Wire types for machine inventory and enrollment (`/api/v1/machines`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MachineRole {
    Build,
    /// Host stateless services. Needs the controller's edge identity.
    Run,
}

/// Administrative state, tracked separately from connectivity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MachineLifecycle {
    /// Invited, not enrolled yet.
    Pending,
    Ready,
    /// No new work is placed here; existing workloads keep running.
    Draining,
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MachineConnectivity {
    Offline,
    /// Connected, waiting for its first inventory.
    Connecting,
    Ready,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct Machine {
    pub id: String,
    pub name: String,
    /// The controller's own host.
    pub local: bool,
    pub lifecycle: MachineLifecycle,
    pub connectivity: MachineConnectivity,
    pub roles: Vec<MachineRole>,
    /// The fields below are the last values the agent reported.
    pub agent_version: Option<String>,
    pub platform: Option<String>,
    pub engine: Option<String>,
    pub protocol: Option<u16>,
    pub cpus: Option<u32>,
    pub memory_bytes: Option<u64>,
    pub free_disk_bytes: Option<u64>,
    pub slots: Option<u32>,
    pub available_slots: Option<u32>,
    pub last_seen_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum GatewayStatus {
    /// The machine has not connected as a runtime yet.
    Unreported,
    /// Waiting for an operator to approve it.
    Pending,
    /// The edge may use it.
    Approved,
    /// The machine advertises something other than what was approved.
    Changed,
}

/// Where the edge reaches a machine's gateway and the certificate it trusts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct GatewayEndpoint {
    /// Private `ip:port`.
    pub address: String,
    /// SHA-256 of the certificate's DER, lowercase hex.
    pub certificate_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MachineGateway {
    pub status: GatewayStatus,
    pub advertised: Option<GatewayEndpoint>,
    pub approved: Option<GatewayEndpoint>,
}

/// A project allowed to use a machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MachineProject {
    pub id: String,
    pub name: String,
    pub slug: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct CreateMachineRequest {
    /// Unique handle: letters, digits, `-`, `_` and `.`.
    pub name: String,
    /// Defaults to `["build"]`.
    #[serde(default)]
    pub roles: Vec<MachineRole>,
}

/// Returned once. The invitation is not stored and cannot be read again.
#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MachineInvitation {
    pub machine: Machine,
    /// Secret input for `hoplet-agent join`.
    pub invitation: String,
    pub expires_at: String,
    pub controller_url: String,
}

impl std::fmt::Debug for MachineInvitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MachineInvitation")
            .field("machine", &self.machine)
            .finish_non_exhaustive()
    }
}
