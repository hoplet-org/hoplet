//! Wire types for human approval of pending plans: the decision card shown in
//! Web and Desktop, the decision itself, and the Slack, Discord and webhook
//! channels that can carry one.

use serde::{Deserialize, Serialize};

use crate::{BudgetReport, SpecChange};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecisionKind {
    Approve,
    Reject,
}

/// The restore has not started. After approval, retry the same backup with
/// the returned plan_id as approval_id using the same connection.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct PendingRestore {
    pub status: String,
    pub plan_id: String,
    pub approval_url: Option<String>,
    pub backup_id: String,
}

/// Where a decision was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalSource {
    Web,
    Desktop,
    Slack,
    Discord,
    Webhook,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Rejected,
    Expired,
    Applied,
    /// A restore started and consumed this approval. It cannot be reused.
    Consumed,
}

/// Who asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ApprovalRequester {
    /// AI client or token name, or the user's email for dashboard plans.
    pub name: String,
    /// `web`, `desktop`, `api` or `mcp`.
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_email: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ApprovalDecision {
    pub decision: ApprovalDecisionKind,
    pub source: ApprovalSource,
    /// Email of the human who decided.
    pub actor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub decided_at: String,
}

/// Everything a decision card needs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ApprovalRequest {
    pub plan_id: String,
    pub project_id: String,
    pub project_name: String,
    pub status: ApprovalStatus,
    pub requester: ApprovalRequester,
    /// One plain-English sentence, such as "Claude wants to apply a plan on `shop`: ...".
    pub summary: String,
    #[serde(default)]
    pub changes: Vec<SpecChange>,
    /// Anything that deletes data or a service.
    #[serde(default)]
    pub destructive_ops: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub budget: BudgetReport,
    pub rendered_diff: String,
    /// Latest successful database backup in the project.
    #[serde(default)]
    pub last_backup_at: Option<String>,
    /// Latest of those that was also copied to off-site storage.
    #[serde(default)]
    pub last_offsite_backup_at: Option<String>,
    pub created_at: String,
    pub expires_at: String,
    /// Link to this card. `null` on headless servers.
    #[serde(default)]
    pub approval_url: Option<String>,
    #[serde(default)]
    pub decision: Option<ApprovalDecision>,
}

/// A decision made by a signed-in person in Web or Desktop.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DecideApprovalRequest {
    pub decision: ApprovalDecisionKind,
    /// Returned to the waiting agent. At most 500 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A decision made by a webhook consumer holding a single-use approval token.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ApprovalCallbackRequest {
    pub token: String,
    pub decision: ApprovalDecisionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalPlatform {
    Slack,
    Discord,
    Webhook,
}

/// Links a Slack or Discord user to the Hoplet admin they are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ApproverMapping {
    /// Slack member ID (`U…`) or Discord user ID.
    pub external_id: String,
    pub user_id: String,
}

/// Approval buttons on one alert channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct ApprovalChannelConfig {
    pub channel_id: String,
    pub platform: ApprovalPlatform,
    #[serde(default)]
    pub approvers: Vec<ApproverMapping>,
    /// URL to enter as the Slack or Discord interactivity endpoint. For plain
    /// webhooks each message carries its own `callback_url` instead.
    #[serde(default)]
    pub callback_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct UpdateApprovalChannelRequest {
    pub platform: ApprovalPlatform,
    /// Slack signing secret. Required for Slack; write-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slack_signing_secret: Option<String>,
    /// Discord application public key (hex). Required for Discord.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord_public_key: Option<String>,
    /// Required for Slack and Discord. A plain webhook acts as the admin who
    /// saved this setting.
    #[serde(default)]
    pub approvers: Vec<ApproverMapping>,
}
