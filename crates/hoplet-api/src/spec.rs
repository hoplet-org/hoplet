//! Wire types for zero-config source detection, `hoplet.toml` v2 project specs,
//! three-way sync, plan/apply transactions, RAM budgets, vault secrets, and previews.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{BuildType, DatabaseEngine};

// --------------------------------------------------------------- Detection

/// Whether a service runs a long-lived container or is served statically by Caddy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum ServiceKind {
    #[default]
    Server,
    Static,
}

impl ServiceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ServiceKind::Server => "server",
            ServiceKind::Static => "static",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "server" => ServiceKind::Server,
            "static" => ServiceKind::Static,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
    Pip,
    Poetry,
    Uv,
    Cargo,
    Go,
    Composer,
}

impl PackageManager {
    pub fn as_str(self) -> &'static str {
        match self {
            PackageManager::Npm => "npm",
            PackageManager::Pnpm => "pnpm",
            PackageManager::Yarn => "yarn",
            PackageManager::Bun => "bun",
            PackageManager::Pip => "pip",
            PackageManager::Poetry => "poetry",
            PackageManager::Uv => "uv",
            PackageManager::Cargo => "cargo",
            PackageManager::Go => "go",
            PackageManager::Composer => "composer",
        }
    }

    pub fn run_prefix(self) -> &'static str {
        match self {
            PackageManager::Npm => "npm run",
            PackageManager::Pnpm => "pnpm",
            PackageManager::Yarn => "yarn",
            PackageManager::Bun => "bun run",
            _ => "",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum DetectConfidence {
    #[default]
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct HealthDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default)]
    pub grace_secs: u32,
}

impl Default for HealthDefaults {
    fn default() -> Self {
        Self {
            path: Some("/".into()),
            grace_secs: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DetectHint {
    pub code: String,
    pub message: String,
    /// `"info"`, `"warning"`, or `"error"`.
    pub severity: String,
}

/// Output of `hoplet_config::detect` (client-side or via `POST /api/v1/detect`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DetectReport {
    /// Stable framework identifier written into `hoplet.toml`, e.g. `"nextjs"`, `"vite"`, `"django"`.
    pub framework_id: String,
    /// Human-readable framework label, e.g. `"Next.js 15"`, `"Vite"`, `"FastAPI"`.
    pub framework_label: String,
    /// Detected runtime and version, e.g. `"node@22"`, `"python@3.12"`.
    pub runtime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_manager: Option<PackageManager>,
    pub kind: ServiceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_cmd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_cmd: Option<String>,
    /// Suggested release command (e.g. Django migrations or Prisma migrate deploy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_cmd: Option<String>,
    pub port: u16,
    pub health: HealthDefaults,
    /// Output directory for static builds (`dist`, `build`, `out`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_output: Option<String>,
    /// Whether SPA fallback (`try_files {path} /index.html`) should be enabled.
    #[serde(default)]
    pub spa: bool,
    /// Public build-time env var prefixes (`NEXT_PUBLIC_`, `VITE_`, `PUBLIC_`, `REACT_APP_`).
    #[serde(default)]
    pub build_env_prefixes: Vec<String>,
    /// Actionable hints (e.g., enabling `output: 'standalone'` in Next.js).
    #[serde(default)]
    pub hints: Vec<DetectHint>,
    pub confidence: DetectConfidence,
    /// Specific reason when detection is uncertain or missing a start command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Whether a Dockerfile or Containerfile is already present.
    #[serde(default)]
    pub has_dockerfile: bool,
    /// Whether a Docker Compose file (`docker-compose.yml`, `compose.yaml`, etc.) is present.
    #[serde(default)]
    pub has_compose: bool,
    /// Detected compose file name when `has_compose` is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_file: Option<String>,
    /// Suggested build type based on repository contents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_build_type: Option<BuildType>,
}

/// Request body for server-side manifest detection (`POST /api/v1/detect`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DetectFilesRequest {
    /// Map of relative file path (e.g. `"package.json"`, `"next.config.ts"`) to UTF-8 text content.
    pub files: BTreeMap<String, String>,
}

// ------------------------------------------------------ hoplet.toml v2 Spec

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct MemorySpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct HealthSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grace_secs: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct StaticRedirect {
    pub from: String,
    pub to: String,
    #[serde(default = "default_redirect_status")]
    pub status: u16,
}

fn default_redirect_status() -> u16 {
    301
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct StaticSiteSpec {
    pub output: String,
    #[serde(default)]
    pub spa: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redirects: Vec<StaticRedirect>,
}

/// Validated allowlist of portable container runtime options (`[services.<x>.runtime]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct RuntimeOptionsSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shm_size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ulimits: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cap_add: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tmpfs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_timeout_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init: Option<bool>,
}

impl RuntimeOptionsSpec {
    pub fn is_empty(&self) -> bool {
        self.shm_size_bytes.is_none()
            && self.ulimits.is_empty()
            && self.cap_add.is_empty()
            && self.read_only.is_none()
            && self.tmpfs.is_empty()
            && self.user.is_none()
            && self.stop_signal.is_none()
            && self.stop_timeout_secs.is_none()
            && self.init.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ServiceSourceSpec {
    Local {
        path: String,
    },
    Git {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    Image {
        image: String,
    },
}

/// Machine handles a service is pinned to. Omitted means this server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PlacementSpec {
    /// Machine that builds the image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// Machine that runs the service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

impl PlacementSpec {
    pub fn is_empty(&self) -> bool {
        self.build.is_none() && self.run.is_none()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ServiceSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ServiceSourceSpec>,
    /// Reuse another service's image (e.g. worker sharing `api`'s built image).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ServiceKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_type: Option<BuildType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_service: Option<String>,
    /// `"auto"`, `"local"`, or `"remote"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_where: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<HealthSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemorySpec>,
    /// CPU cores (e.g. `0.5` = 500 millicores).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volumes: Vec<String>,
    /// Idle timeout in seconds before scale-to-zero stops the container.
    /// `None` inherits default; `Some(0)` explicitly disables sleeping (`"off"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleep_after_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_site: Option<StaticSiteSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<RuntimeOptionsSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<PlacementSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DatabaseBackupSpec {
    pub schedule: String,
    pub keep: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DatabaseSpec {
    pub engine: DatabaseEngine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemorySpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backups: Option<DatabaseBackupSpec>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct PreviewsSpec {
    pub domain: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_mode: Option<crate::TlsMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<crate::Access>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<String>,
    #[serde(default)]
    pub auto: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleep_after_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemorySpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ProjectMetaSpec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DefaultsSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemorySpec>,
    /// Idle timeout in seconds (`Some(0)` = `"off"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleep_after_secs: Option<u64>,
    /// `"auto"`, `"local"`, or `"remote"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_where: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SyncSpec {
    #[serde(default = "default_true_spec")]
    pub annotate: bool,
}

fn default_true_spec() -> bool {
    true
}

impl Default for SyncSpec {
    fn default() -> Self {
        Self { annotate: true }
    }
}

/// Canonical `hoplet.toml` v2 project topology specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ProjectSpec {
    #[serde(default = "default_spec_version")]
    pub version: u32,
    pub project: ProjectMetaSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defaults: Option<DefaultsSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncSpec>,
    #[serde(default)]
    pub services: BTreeMap<String, ServiceSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub databases: BTreeMap<String, DatabaseSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previews: Option<PreviewsSpec>,
}

fn default_spec_version() -> u32 {
    2
}

impl Default for ProjectSpec {
    fn default() -> Self {
        Self {
            version: 2,
            project: ProjectMetaSpec::default(),
            defaults: None,
            sync: None,
            services: BTreeMap::new(),
            databases: BTreeMap::new(),
            previews: None,
        }
    }
}

// ----------------------------------------- Spec Revisions, Diff, Plan, Apply

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecChange {
    pub path: String,
    /// `"add"`, `"change"`, or `"remove"`.
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecPatchOp {
    pub path: String,
    /// `None` removes the field.
    #[serde(default)]
    pub value: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecHead {
    pub project_id: String,
    pub revision: i64,
    pub hash: String,
    #[serde(default)]
    pub service_hashes: BTreeMap<String, String>,
    pub spec: ProjectSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecRevisionSummary {
    pub id: String,
    pub project_id: String,
    pub revision: i64,
    pub hash: String,
    /// `cli`, `desktop`, `web`, `mcp`, `adopt`, `api`, or `migration`.
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    pub summary: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecRevisionDetail {
    pub summary: SpecRevisionSummary,
    pub spec: ProjectSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum BudgetSeverity {
    Ok,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct BudgetItem {
    /// `"service"` or `"database"`.
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    pub memory_high_bytes: u64,
    pub memory_max_bytes: u64,
    #[serde(default)]
    pub sleeping: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct BudgetReport {
    pub host_total_bytes: u64,
    pub system_reserve_bytes: u64,
    pub databases_bytes: u64,
    pub server_overhead_bytes: u64,
    pub available_bytes: u64,
    pub guaranteed_high_bytes: u64,
    pub worst_case_max_bytes: u64,
    pub overcommit_ratio: f64,
    pub max_overcommit_ratio: f64,
    pub status: BudgetSeverity,
    pub memory_high_supported: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub items: Vec<BudgetItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct PlanValidationIssue {
    /// `"error"` or `"warning"`.
    pub severity: String,
    pub path: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_hint: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecPlanRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<ProjectSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toml: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<Vec<SpecPatchOp>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Optional list of service names whose source tree changed locally (for plan summary).
    #[serde(default)]
    pub changed_sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecPlan {
    pub id: String,
    pub project_id: String,
    pub base_revision: i64,
    pub head_revision: i64,
    pub target_revision: i64,
    pub spec_hash: String,
    pub spec: ProjectSpec,
    #[serde(default)]
    pub changes: Vec<SpecChange>,
    #[serde(default)]
    pub rebuild_services: Vec<String>,
    pub budget: BudgetReport,
    #[serde(default)]
    pub validation_issues: Vec<PlanValidationIssue>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub errors: Vec<String>,
    pub requires_approval: bool,
    #[serde(default)]
    pub destructive_ops: Vec<String>,
    /// `"not_required"`, `"pending"`, `"approved"`, or `"rejected"`.
    pub approval_status: String,
    pub rendered_diff: String,
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    pub created_at: String,
    pub expires_at: String,
    /// Set when the plan needs approval: where a person can decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ConflictOrigin {
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub revision: i64,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct AutoMergedField {
    pub path: String,
    /// `"local"` or `"remote"`.
    pub from: String,
    pub change: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct FieldConflict {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_origin: Option<ConflictOrigin>,
}

/// Structured conflict payload shared by CLI `--json`, Desktop, web, and MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecConflict {
    pub kind: String,
    pub project: String,
    pub base_revision: i64,
    pub head_revision: i64,
    pub local_hash: String,
    #[serde(default)]
    pub auto_merged: Vec<AutoMergedField>,
    #[serde(default)]
    pub conflicts: Vec<FieldConflict>,
    #[serde(default)]
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecMergeRequest {
    pub base_revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<ProjectSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toml: Option<String>,
    /// `"keep_local"`, `"take_remote"`, or `"per_field"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    /// Per-field choices (`"local"` | `"remote"`) when `strategy == "per_field"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<BTreeMap<String, String>>,
    /// Optional explicit edited field values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<BTreeMap<String, Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecMergeResponse {
    /// `"merged"` or `"conflict"`.
    pub status: String,
    pub head_revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_spec: Option<ProjectSpec>,
    #[serde(default)]
    pub auto_merged: Vec<AutoMergedField>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<SpecConflict>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ApproveAndApplyRequest {
    #[serde(default)]
    pub acknowledge_warnings: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecApplyRequest {
    pub plan_id: String,
    pub expected_head: i64,
    #[serde(default)]
    pub acknowledge_warnings: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct SpecApplyResult {
    /// `"applied"`, `"pending_approval"`, or `"failed"`.
    pub status: String,
    pub plan_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec_hash: Option<String>,
    #[serde(default)]
    pub deployment_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_phase: Option<String>,
    /// Set with `pending_approval`: where a person can decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct RuntimeDriftItem {
    pub service: String,
    /// `"container_missing"`, `"container_stopped"`, `"port_mismatch"`, `"static_missing"`, `"secrets_rotated"`.
    pub kind: String,
    pub expected: String,
    pub actual: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DriftReport {
    pub project_id: String,
    pub head_revision: i64,
    pub head_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<i64>,
    #[serde(default)]
    pub local_drift: Vec<SpecChange>,
    #[serde(default)]
    pub remote_drift: Vec<SpecChange>,
    #[serde(default)]
    pub runtime_drift: Vec<RuntimeDriftItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<SpecConflict>,
    pub in_sync: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct McpPolicySetting {
    /// `"allow"`, `"approval"`, or `"deny"`.
    pub mcp_apply: String,
}

/// Whether this server sends anonymous usage reports.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct TelemetryInfo {
    /// False in builds that cannot send reports.
    pub available: bool,
    pub enabled: bool,
    /// The environment variable that keeps it off, if one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked_by: Option<String>,
    /// The notice has not been shown on this server yet.
    pub notice_due: bool,
    /// No report is sent before this time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sends_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct UpdateTelemetryRequest {
    pub enabled: bool,
}

/// The report that would be sent now, exactly as it would be sent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct TelemetryPreview {
    pub report: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct TelemetryViewRequest {
    /// The dashboard screen's own name, such as `apps.logs`. Never an address.
    pub view: String,
}

// ------------------------------------------------------------ Vault Secrets

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ProjectSecretMeta {
    pub path: String,
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    pub updated_at: String,
    #[serde(default)]
    pub referenced_by: Vec<String>,
    #[serde(default)]
    pub needs_restart: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct PutSecretRequest {
    /// Plaintext secret value (when sealed transport is not used).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Base64-encoded X25519 + XChaCha20-Poly1305 sealed box encrypted to `/api/v1/meta.sealed_box_public_key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed_box: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct RevealedSecret {
    pub path: String,
    pub value: String,
    pub version: i64,
}

// ----------------------------------------------------------------- Previews

/// Normalize a branch or preview name into a single DNS label component.
pub fn sanitize_preview_name(raw: &str) -> String {
    let mut name = String::with_capacity(raw.len().min(40));
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c.to_ascii_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
        if name.len() == 40 {
            break;
        }
    }
    if name.is_empty() {
        "item".into()
    } else {
        name.trim_end_matches('-').to_owned()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct PreviewInfo {
    pub id: String,
    pub parent_app_id: String,
    pub parent_app_name: String,
    pub project_id: String,
    pub preview_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
    pub status: crate::AppStatus,
    #[serde(default)]
    pub sleeping: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_request_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleep_after_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// Lifetime last asked for, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u64>,
    /// The connection or API token that created this preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by_connection_id: Option<String>,
    /// Its name, for the client badge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by_client: Option<String>,
    /// Throwaway database that lives and dies with this preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ephemeral_db_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_engine: Option<crate::DatabaseEngine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_status: Option<crate::DatabaseStatus>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct CreatePreviewRequest {
    pub preview_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
    /// When true, create/update the preview app record without enqueueing a deployment
    /// immediately (used by local folder/image deploys that upload right after).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub defer_deploy: bool,
    /// Seconds until the preview is destroyed (60 to 2592000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u64>,
    /// Stop the preview after this many idle seconds. It wakes on the next request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleep_after_idle_secs: Option<u64>,
    /// Start an empty database that only this preview uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<crate::DatabaseEngine>,
    /// RAM limit of the preview, in MB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ExtendPreviewRequest {
    /// Keep the preview for at least this many seconds from now.
    pub ttl_seconds: u64,
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    #[test]
    fn preview_names_keep_the_server_slug_rules() {
        assert_eq!(
            sanitize_preview_name(" /Feat/Å Login___42-- "),
            "feat-login-42"
        );
        assert_eq!(sanitize_preview_name("ß--"), "item");
        let prefix = "a".repeat(39);
        assert_eq!(sanitize_preview_name(&format!("{prefix}/beta")), prefix);
        assert_eq!(sanitize_preview_name(&"A".repeat(41)), "a".repeat(40));
    }

    #[test]
    fn old_preview_payloads_round_trip_without_new_fields() {
        let legacy = serde_json::json!({
            "id": "preview", "parent_app_id": "a", "parent_app_name": "web", "project_id": "p",
            "preview_name": "pr-42", "status": "idle", "sleeping": false, "domains": [],
            "created_at": "now", "updated_at": "now"
        });
        let mut info: PreviewInfo = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(serde_json::to_value(&info).unwrap(), legacy);
        info.git_branch = Some("feature/branch".into());
        info.pr_number = Some(42);
        let updated = serde_json::to_value(info).unwrap();
        assert_eq!(updated["git_branch"], "feature/branch");
        assert_eq!(updated["pr_number"], 42);
    }
}
