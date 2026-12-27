//! Outbound event webhooks: wake an agent or a CI workflow when something
//! breaks. Admin only, under `/api/v1/webhooks`.

use serde::{Deserialize, Serialize};

/// Something a webhook can subscribe to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub enum WebhookEvent {
    #[serde(rename = "app.crashed")]
    AppCrashed,
    /// Also reaches `app.crashed` subscribers, as one delivery.
    #[serde(rename = "app.oom_killed")]
    AppOomKilled,
    /// Also reaches `deploy.failed` subscribers, as one delivery.
    #[serde(rename = "app.healthcheck_failed")]
    AppHealthcheckFailed,
    #[serde(rename = "deploy.failed")]
    DeployFailed,
    #[serde(rename = "backup.failed")]
    BackupFailed,
    #[serde(rename = "plan.approval_requested")]
    PlanApprovalRequested,
    #[serde(rename = "disk.threshold_exceeded")]
    DiskThresholdExceeded,
}

impl WebhookEvent {
    pub const ALL: [WebhookEvent; 7] = [
        WebhookEvent::AppCrashed,
        WebhookEvent::AppOomKilled,
        WebhookEvent::AppHealthcheckFailed,
        WebhookEvent::DeployFailed,
        WebhookEvent::BackupFailed,
        WebhookEvent::PlanApprovalRequested,
        WebhookEvent::DiskThresholdExceeded,
    ];

    /// The wire name, such as `app.crashed`.
    pub fn as_str(self) -> &'static str {
        match self {
            WebhookEvent::AppCrashed => "app.crashed",
            WebhookEvent::AppOomKilled => "app.oom_killed",
            WebhookEvent::AppHealthcheckFailed => "app.healthcheck_failed",
            WebhookEvent::DeployFailed => "deploy.failed",
            WebhookEvent::BackupFailed => "backup.failed",
            WebhookEvent::PlanApprovalRequested => "plan.approval_requested",
            WebhookEvent::DiskThresholdExceeded => "disk.threshold_exceeded",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum WebhookKind {
    /// A JSON POST signed with `X-Hoplet-Signature-256`.
    Json,
    /// A GitHub `repository_dispatch` or `workflow_dispatch` through the
    /// organization's GitHub App. The App is created read-only: whoever sets up
    /// such a webhook must first grant it the write permission named on
    /// [`GithubDispatchMode`], and setup screens must say so.
    Github,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum GithubDispatchMode {
    /// Event type `hoplet.<event>`; the payload is `client_payload`.
    /// Needs the App permission "Contents: write".
    RepositoryDispatch,
    /// Runs one workflow with the payload as the JSON string input
    /// `hoplet_event`. Needs the App permission "Actions: write".
    WorkflowDispatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct GithubWebhookTarget {
    pub mode: GithubDispatchMode,
    /// `owner/name`. Unset: the repository the failing app deploys from.
    #[serde(default)]
    pub repository: Option<String>,
    /// Workflow file name, such as `triage.yml`. Required for `workflow_dispatch`.
    #[serde(default)]
    pub workflow: Option<String>,
    /// Branch or tag the workflow runs on. Defaults to `main`.
    #[serde(default, rename = "ref")]
    pub git_ref: Option<String>,
}

/// Which events are wanted. All lists empty means everything; otherwise an
/// event must be about a listed app or project (either list), in a listed
/// environment (when `environments` is set). Server-wide events (disk) are
/// never filtered out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct WebhookFilter {
    #[serde(default)]
    pub project_ids: Vec<String>,
    #[serde(default)]
    pub app_ids: Vec<String>,
    /// `production`, `staging` or `preview`.
    #[serde(default)]
    pub environments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct WebhookHeader {
    pub name: String,
    pub value: String,
}

/// A webhook target. The URL and header values are never returned.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct Webhook {
    pub id: String,
    pub name: String,
    pub kind: WebhookKind,
    /// Host of a `json` webhook's URL.
    pub url_host: Option<String>,
    pub header_names: Vec<String>,
    pub github: Option<GithubWebhookTarget>,
    pub events: Vec<WebhookEvent>,
    pub filter: WebhookFilter,
    /// The same event about the same app is sent at most once per window.
    pub cooldown_seconds: u32,
    pub max_per_hour: u32,
    pub enabled: bool,
    pub last_attempt_at: Option<String>,
    pub last_success_at: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct CreateWebhookRequest {
    pub name: String,
    pub kind: WebhookKind,
    /// Required for `json`.
    #[serde(default)]
    pub url: Option<String>,
    /// Extra headers for `json` requests, such as `Authorization`.
    #[serde(default)]
    pub headers: Vec<WebhookHeader>,
    /// Required for `github`.
    #[serde(default)]
    pub github: Option<GithubWebhookTarget>,
    pub events: Vec<WebhookEvent>,
    #[serde(default)]
    pub filter: WebhookFilter,
    /// 60 to 86400. Defaults to 300.
    #[serde(default)]
    pub cooldown_seconds: Option<u32>,
    /// 1 to 60. Defaults to 12.
    #[serde(default)]
    pub max_per_hour: Option<u32>,
}

/// Fields left out are unchanged. The kind cannot be changed, and a new `url`
/// must keep the same scheme, host and port.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct UpdateWebhookRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// Replaces every custom header.
    #[serde(default)]
    pub headers: Option<Vec<WebhookHeader>>,
    #[serde(default)]
    pub github: Option<GithubWebhookTarget>,
    #[serde(default)]
    pub events: Option<Vec<WebhookEvent>>,
    #[serde(default)]
    pub filter: Option<WebhookFilter>,
    #[serde(default)]
    pub cooldown_seconds: Option<u32>,
    #[serde(default)]
    pub max_per_hour: Option<u32>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct CreatedWebhook {
    pub webhook: Webhook,
    /// HMAC secret of a `json` webhook, shown only here.
    pub signing_secret: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum WebhookDeliveryStatus {
    /// Waiting to be sent or retried.
    Pending,
    Delivered,
    /// Gave up.
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct WebhookDelivery {
    pub id: String,
    pub event_id: String,
    /// A [`WebhookEvent`] wire name, or `webhook.test`.
    pub event_type: String,
    pub status: WebhookDeliveryStatus,
    pub attempts: u32,
    pub response_status: Option<u16>,
    pub error: Option<String>,
    pub next_attempt_at: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct WebhookRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct WebhookCrash {
    pub exit_code: Option<i64>,
    pub oom_killed: bool,
    pub root_cause_hints: Vec<crate::RootCauseHint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct WebhookPlan {
    pub id: String,
    /// Where a signed-in person decides. Absent without a dashboard domain.
    pub approval_url: Option<String>,
}

/// The body a webhook receives. Never contains logs, environment values or
/// raw error output.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct WebhookPayload {
    pub event_id: String,
    /// A [`WebhookEvent`] wire name, or `webhook.test`.
    pub event_type: String,
    pub occurred_at: String,
    pub summary: String,
    pub project: Option<WebhookRef>,
    pub app: Option<WebhookRef>,
    pub database: Option<WebhookRef>,
    pub crash: Option<WebhookCrash>,
    pub incident_id: Option<String>,
    /// `hoplet://apps/{id}/incidents/latest`.
    pub resource_uri: Option<String>,
    /// Remote MCP endpoint, when it is turned on.
    pub mcp_url: Option<String>,
    pub plan: Option<WebhookPlan>,
}
