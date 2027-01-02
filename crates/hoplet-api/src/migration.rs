//! Wire types for durable migration runs (`/api/v1/migrations`).
//!
//! A plan carries identifiers and allowlisted app settings only. Unknown fields
//! are refused, so inspection payloads, environment variables and commands
//! cannot be stored with a run.

use serde::{Deserialize, Serialize};

use crate::BuildType;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MigrationRunState {
    Draft,
    Planned,
    Preparing,
    Prepared,
    Switching,
    Verifying,
    Active,
    Finalized,
    Paused,
    Failed,
    RollingBack,
    RolledBack,
    ReconciliationRequired,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MigrationPhase {
    Prepare,
    Verify,
    Cutover,
    PostVerify,
    Rollback,
    Finalize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MigrationDisposition {
    Migrate,
    Retain,
    Exclude,
    Blocked,
    AwaitingInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MigrationLockKind {
    Project,
    Mount,
    Service,
    Route,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MigrationStepStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Ambiguous,
}

/// The revision of a target project the plan was compiled against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrationTargetRevision {
    pub project_id: String,
    pub revision: i64,
}

/// A source resource, identified by (source instance, server, environment, kind, native ID).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrationResourceRef {
    pub server_id: String,
    pub environment: String,
    pub kind: String,
    pub native_id: String,
    pub disposition: MigrationDisposition,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrationLockRef {
    pub kind: MigrationLockKind,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrationPlanStep {
    /// Unique within the plan.
    pub key: String,
    pub phase: MigrationPhase,
    /// Names the server executor that performs the step.
    pub action: String,
}

/// Where an app draft gets its code or image. Credentials are never part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum MigrationAppSource {
    /// An HTTPS repository address.
    Git {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    Image {
        image: String,
    },
}

/// One app to create, undeployed and unrouted, by the `app_draft` step
/// `step_key`. Settings without a field here are not carried over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrationAppDraft {
    pub step_key: String,
    /// A target project holding no other apps or databases.
    pub project_id: String,
    /// With `environment` and `native_id`, names an `application` resource.
    pub server_id: String,
    pub environment: String,
    pub native_id: String,
    /// Service name: lowercase letters, digits and hyphens.
    pub name: String,
    pub source: MigrationAppSource,
    pub port: u16,
    /// `auto`, `dockerfile` or `railpack`, for Git sources only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_type: Option<BuildType>,
    /// Repository-relative path, for `dockerfile` builds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_path: Option<String>,
    /// Reviewed HTTP host on the dedicated migration ingress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrationPlan {
    pub source_fingerprint: String,
    pub targets: Vec<MigrationTargetRevision>,
    pub resources: Vec<MigrationResourceRef>,
    /// Project locks for `targets` are added by the server.
    pub locks: Vec<MigrationLockRef>,
    /// Ordered. Every phase needs at least one step.
    pub steps: Vec<MigrationPlanStep>,
    /// Free disk the server must have before each step.
    pub required_bytes: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<MigrationAppDraft>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CreateMigrationRequest {
    pub name: String,
    pub source_instance: String,
    /// Repeating a key returns the run it already created.
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SubmitMigrationPlanRequest {
    pub version: i64,
    pub plan: MigrationPlan,
}

/// Body of prepare, verify, cutover, rollback and finalize.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrationActionRequest {
    /// Confirm the run by ID after checking data readiness and the maintenance window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_cutover: Option<String>,
    pub version: i64,
    /// The plan being approved. Target revisions are part of the digest.
    pub plan_digest: String,
    pub idempotency_key: String,
}

/// Body of cancel and reconcile.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrationVersionRequest {
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MigrationRun {
    pub id: String,
    pub name: String,
    pub source_instance: String,
    pub state: MigrationRunState,
    /// The phase last started.
    pub phase: Option<MigrationPhase>,
    /// Send back with every change.
    pub version: i64,
    pub plan_digest: Option<String>,
    pub verified: bool,
    /// A server task is working on the run.
    pub busy: bool,
    pub cancel_requested: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// What an executor observed. Never a raw response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MigrationCheckpoint {
    pub observed_ref: Option<String>,
    pub observed_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MigrationStep {
    pub key: String,
    pub phase: MigrationPhase,
    pub action: String,
    pub status: MigrationStepStatus,
    /// Why the step failed.
    pub code: Option<String>,
    pub checkpoint: Option<MigrationCheckpoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MigrationRunDetail {
    pub run: MigrationRun,
    pub plan: Option<MigrationPlan>,
    pub steps: Vec<MigrationStep>,
}

/// One entry of a run's event stream. `id` only ever increases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MigrationEvent {
    pub id: i64,
    pub run_id: String,
    pub kind: String,
    pub state: MigrationRunState,
    pub step_key: Option<String>,
    pub code: Option<String>,
    pub at: String,
}
