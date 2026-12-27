//! Human approval of pending plans. Only a person decides: a signed-in browser or
//! paired device, or a Slack, Discord or webhook message that a person set up.
//! API tokens, OAuth tokens and MCP clients have no path to [`decide`].

use hmac::{Hmac, KeyInit, Mac};
use hoplet_api::{
    ApprovalDecision, ApprovalDecisionKind, ApprovalPlatform, ApprovalRequest, ApprovalRequester,
    ApprovalSource, ApprovalStatus, ApproverMapping, BudgetReport, Role, ServerMode, SpecChange,
    TlsMode, TokenKind,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};

use crate::{
    alerts,
    auth::{self, AuditEvent, AuditToken, Auth, MinRole, Via},
    crypto,
    error::{ApiError, ApiResult},
    proxy,
    state::{AppState, now},
};

const MAX_REASON_CHARS: usize = 500;
const MAX_SUMMARY_CHARS: usize = 1500;

const REQUEST_SQL: &str = "SELECT sp.id, sp.project_id, p.name AS project_name, sp.approval_status,
        sp.origin, sp.ops_json, sp.rebuild_services_json, sp.destructive_ops_json, sp.validation_json, sp.budget_json,
        sp.rendered_diff, sp.created_at, sp.expires_at, sp.applied_at,
        EXISTS (SELECT 1 FROM restore_approvals ra WHERE ra.plan_id = sp.id) AS is_restore,
        (SELECT claimed_at FROM restore_approvals ra WHERE ra.plan_id = sp.id) AS restore_claimed_at,
        COALESCE(pa.requester_name, u.email, 'Unknown') AS requester_name, u.email AS user_email,
        pa.decision, pa.source, pa.actor, pa.reason, pa.decided_at,
        (SELECT MAX(b.finished_at) FROM backups b JOIN databases d ON d.id = b.database_id
          WHERE d.project_id = sp.project_id AND b.status = 'ok'
            AND d.id = COALESCE((SELECT ra.database_id FROM restore_approvals ra
                                  WHERE ra.plan_id = sp.id), d.id)) AS last_backup_at,
        (SELECT MAX(b.finished_at) FROM backups b JOIN databases d ON d.id = b.database_id
          WHERE d.project_id = sp.project_id AND b.status = 'ok'
            AND d.id = COALESCE((SELECT ra.database_id FROM restore_approvals ra
                                  WHERE ra.plan_id = sp.id), d.id)
            AND b.offsite_status = 'stored') AS last_offsite_backup_at
   FROM spec_plans sp
   JOIN projects p ON p.id = sp.project_id
   LEFT JOIN users u ON u.id = sp.created_by
   LEFT JOIN plan_approvals pa ON pa.plan_id = sp.id
  WHERE p.org_id = ? AND sp.requires_approval = 1";

/// The human making a decision.
pub struct Actor {
    pub org_id: String,
    pub user_id: String,
    pub email: String,
    pub source: ApprovalSource,
    pub ip: Option<String>,
    /// The paired device used, for the audit log.
    pub token: Option<(String, String, TokenKind)>,
}

impl Actor {
    /// Refuses anything that is not a browser session or a paired device.
    pub fn from_auth<R: MinRole>(auth: &Auth<R>) -> ApiResult<Self> {
        let source = match (auth.via, auth.token_kind) {
            (Via::Session, _) => ApprovalSource::Web,
            (Via::ApiToken, Some(TokenKind::Device)) => ApprovalSource::Desktop,
            _ => {
                return Err(ApiError::Forbidden(
                    "approvals are made by a person in the dashboard or Hoplet Desktop",
                ));
            }
        };
        Ok(Self {
            org_id: auth.org_id.clone(),
            user_id: auth.user_id.clone(),
            email: auth.email.clone(),
            source,
            ip: auth.ip.clone(),
            token: auth
                .token_id
                .clone()
                .zip(auth.token_name.clone())
                .zip(auth.token_kind)
                .map(|((id, name), kind)| (id, name, kind)),
        })
    }
}

/// The wire name of a unit enum, such as `"desktop"`.
pub fn wire<T: Serialize>(value: T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(s)) => s,
        _ => String::new(),
    }
}

pub fn from_wire<T: DeserializeOwned>(value: String) -> Option<T> {
    serde_json::from_value(Value::String(value)).ok()
}

fn clean_reason(reason: Option<&str>) -> Option<String> {
    let text: String = reason?
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_REASON_CHARS)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn dashboard_base(domain: Option<hoplet_api::DashboardDomain>) -> Option<String> {
    let domain = domain.filter(|d| !d.host.is_empty())?;
    let scheme = if domain.tls_mode == TlsMode::Off {
        "http"
    } else {
        "https"
    };
    Some(format!("{scheme}://{}", domain.host))
}

/// Public URL of this server, when it has a dashboard domain.
pub async fn public_url(state: &AppState) -> Option<String> {
    dashboard_base(proxy::dashboard_domain(&state.db).await.ok().flatten())
}

/// Link to the decision card. Headless servers have no page to link to.
pub async fn approval_url(state: &AppState, plan_id: &str) -> Option<String> {
    if state.config.mode == ServerMode::Headless {
        return None;
    }
    let path = format!("/approvals/{plan_id}");
    Some(match public_url(state).await {
        Some(base) => format!("{base}{path}"),
        None => path,
    })
}

fn json_column<T: DeserializeOwned>(row: &SqliteRow, column: &str) -> ApiResult<T> {
    serde_json::from_str(&row.get::<String, _>(column)).map_err(|e| ApiError::Internal(e.into()))
}

fn card(row: &SqliteRow, approval_url: Option<String>) -> ApiResult<ApprovalRequest> {
    let plan_id: String = row.get("id");
    let project_name: String = row.get("project_name");
    let changes: Vec<SpecChange> = json_column(row, "ops_json")?;
    let destructive_ops: Vec<String> = json_column(row, "destructive_ops_json")?;
    let issues: Vec<hoplet_api::PlanValidationIssue> = json_column(row, "validation_json")?;
    let budget: BudgetReport = json_column(row, "budget_json")?;
    let expires_at: String = row.get("expires_at");
    let approval_status: String = row.get("approval_status");
    let status = if row.get::<Option<String>, _>("applied_at").is_some() {
        ApprovalStatus::Applied
    } else if row.get::<Option<String>, _>("restore_claimed_at").is_some() {
        ApprovalStatus::Consumed
    } else if approval_status == "rejected" {
        ApprovalStatus::Rejected
    } else if expires_at <= now() {
        ApprovalStatus::Expired
    } else if approval_status == "approved" {
        ApprovalStatus::Approved
    } else {
        ApprovalStatus::Pending
    };
    let requester_name: String = row.get("requester_name");
    let rebuild: Vec<String> = json_column(row, "rebuild_services_json")?;
    let restore: bool = row.get("is_restore");
    let mut summary = if restore {
        format!(
            "{requester_name} wants to {} in `{project_name}`. Current data is overwritten.",
            destructive_ops.join(", ")
        )
    } else if changes.is_empty() && !rebuild.is_empty() {
        format!(
            "{requester_name} wants to redeploy {} in `{project_name}`.",
            rebuild.join(", ")
        )
    } else {
        format!(
            "{requester_name} wants to apply a plan on `{project_name}`: {}.",
            hoplet_config::diff::summarize_changes(&changes).trim_end_matches('.')
        )
    };
    if !restore && !destructive_ops.is_empty() {
        summary.push_str(&format!(" Destructive: {}.", destructive_ops.join(", ")));
    }
    let summary = summary.chars().take(MAX_SUMMARY_CHARS).collect();
    let decision = match (
        row.get::<Option<String>, _>("decision").and_then(from_wire),
        row.get::<Option<String>, _>("source").and_then(from_wire),
    ) {
        (Some(decision), Some(source)) => Some(ApprovalDecision {
            decision,
            source,
            actor: row.get::<Option<String>, _>("actor").unwrap_or_default(),
            reason: row.get("reason"),
            decided_at: row
                .get::<Option<String>, _>("decided_at")
                .unwrap_or_default(),
        }),
        _ => None,
    };
    Ok(ApprovalRequest {
        approval_url,
        plan_id,
        project_id: row.get("project_id"),
        project_name,
        status,
        requester: ApprovalRequester {
            name: requester_name,
            origin: row.get("origin"),
            user_email: row.get("user_email"),
        },
        summary,
        changes,
        destructive_ops,
        warnings: issues
            .into_iter()
            .filter(|i| i.severity != "error")
            .map(|i| format!("{}: {}", i.path, i.message))
            .collect(),
        budget,
        rendered_diff: row.get("rendered_diff"),
        last_backup_at: row.get("last_backup_at"),
        last_offsite_backup_at: row.get("last_offsite_backup_at"),
        created_at: row.get("created_at"),
        expires_at,
        decision,
    })
}

pub async fn get(state: &AppState, org_id: &str, plan_id: &str) -> ApiResult<ApprovalRequest> {
    get_on(
        &state.db,
        org_id,
        plan_id,
        approval_url(state, plan_id).await,
    )
    .await
}

async fn get_on<'e>(
    db: impl sqlx::Executor<'e, Database = sqlx::Sqlite>,
    org_id: &str,
    plan_id: &str,
    url: Option<String>,
) -> ApiResult<ApprovalRequest> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!("{REQUEST_SQL} AND sp.id = ?")))
        .bind(org_id)
        .bind(plan_id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound("approval request"))?;
    card(&row, url)
}

pub async fn pending(state: &AppState, org_id: &str) -> ApiResult<Vec<ApprovalRequest>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{REQUEST_SQL} AND sp.approval_status = 'pending' AND sp.applied_at IS NULL
           AND sp.expires_at > ? ORDER BY sp.created_at DESC LIMIT 50"
    )))
    .bind(org_id)
    .bind(now())
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(card(row, approval_url(state, row.get("id")).await)?);
    }
    Ok(out)
}

/// Records who asked, then tells open dashboards and approval channels.
pub async fn request<R: MinRole>(state: &AppState, auth: &Auth<R>, plan_id: &str) -> ApiResult<()> {
    let url = approval_url(state, plan_id).await;
    let mut tx = state.db.begin().await?;
    let card = prepare_request(&mut tx, auth, plan_id, url).await?;
    tx.commit().await?;
    announce_request(state, &auth.org_id, card);
    Ok(())
}

pub(crate) async fn prepare_request<R: MinRole>(
    db: &mut SqliteConnection,
    auth: &Auth<R>,
    plan_id: &str,
    url: Option<String>,
) -> ApiResult<ApprovalRequest> {
    let name: String = auth
        .token_name
        .as_deref()
        .unwrap_or(&auth.email)
        .chars()
        .filter(|c| !c.is_control() && !"`*_[]<>|".contains(*c))
        .take(80)
        .collect();
    sqlx::query(
        "INSERT INTO plan_approvals (plan_id, requester_name) VALUES (?, ?)
         ON CONFLICT(plan_id) DO UPDATE SET requester_name = excluded.requester_name",
    )
    .bind(plan_id)
    .bind(name)
    .execute(&mut *db)
    .await?;
    get_on(db, &auth.org_id, plan_id, url).await
}

pub(crate) fn announce_request(state: &AppState, org_id: &str, card: ApprovalRequest) {
    let plan_id = &card.plan_id;
    crate::webhooks::emit(
        state,
        org_id,
        crate::webhooks::Event::plan_approval(&card.project_id, plan_id, card.approval_url.clone()),
    );
    state.events.publish_plan(
        org_id,
        "plan.approval_requested",
        format!("Approval requested by {}", card.requester.name),
        Some(card.summary.clone()),
        plan_id,
        "pending",
    );
    let state = state.clone();
    let org_id = org_id.to_owned();
    tokio::spawn(async move {
        if let Err(e) = notify_channels(&state, &org_id, &card).await {
            tracing::warn!("sending approval request: {e:#}");
        }
    });
}

/// Approves or rejects a pending plan, once.
pub async fn decide(
    state: &AppState,
    actor: &Actor,
    project_id: &str,
    plan_id: &str,
    decision: ApprovalDecisionKind,
    reason: Option<&str>,
) -> ApiResult<()> {
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    decide_in(&mut tx, actor, project_id, plan_id, decision, reason).await?;
    tx.commit().await?;
    announce(state, actor, plan_id, decision);
    Ok(())
}

/// Role check, status, reason and audit inside the caller's write transaction,
/// so nobody sees a decision without the rest of it.
async fn decide_in(
    db: &mut SqliteConnection,
    actor: &Actor,
    project_id: &str,
    plan_id: &str,
    decision: ApprovalDecisionKind,
    reason: Option<&str>,
) -> ApiResult<()> {
    let status = status_of(decision);
    let now_ts = now();
    let changed = sqlx::query(
        "UPDATE spec_plans
            SET approval_status = ?, approved_by = ?, approved_at = ?
          WHERE id = ? AND project_id = ? AND applied_at IS NULL
            AND approval_status = 'pending' AND expires_at > ?
            AND project_id IN (SELECT id FROM projects WHERE org_id = ?)",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(&now_ts)
    .bind(plan_id)
    .bind(project_id)
    .bind(&now_ts)
    .bind(&actor.org_id)
    .execute(&mut *db)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(why_undecidable(db, actor, project_id, plan_id, &now_ts).await?);
    }
    record_in(db, actor, project_id, plan_id, decision, reason).await
}

fn status_of(decision: ApprovalDecisionKind) -> &'static str {
    match decision {
        ApprovalDecisionKind::Approve => "approved",
        ApprovalDecisionKind::Reject => "rejected",
    }
}

fn action_of(decision: ApprovalDecisionKind) -> &'static str {
    match decision {
        ApprovalDecisionKind::Approve => "spec.plan_approve",
        ApprovalDecisionKind::Reject => "spec.plan_reject",
    }
}

async fn why_undecidable(
    db: &mut SqliteConnection,
    actor: &Actor,
    project_id: &str,
    plan_id: &str,
    now_ts: &str,
) -> ApiResult<ApiError> {
    let row = sqlx::query(
        "SELECT sp.approval_status, sp.expires_at, sp.applied_at
           FROM spec_plans sp JOIN projects p ON p.id = sp.project_id
          WHERE sp.id = ? AND sp.project_id = ? AND p.org_id = ?",
    )
    .bind(plan_id)
    .bind(project_id)
    .bind(&actor.org_id)
    .fetch_optional(db)
    .await?;
    Ok(match row {
        None => ApiError::NotFound("spec plan"),
        Some(r) if r.get::<Option<String>, _>("applied_at").is_some() => {
            ApiError::Conflict("this plan has already been applied".into())
        }
        Some(r) if r.get::<String, _>("expires_at").as_str() <= now_ts => {
            ApiError::Conflict("this plan has expired (TTL 15m); re-plan before deciding".into())
        }
        Some(r) => ApiError::Conflict(format!(
            "cannot decide plan: current status is `{}` (expected `pending`)",
            r.get::<String, _>("approval_status")
        )),
    })
}

/// History and audit for a decision being written to `spec_plans` in the same
/// transaction. Fails, rolling it back, when the actor is no longer an admin.
/// Call [`announce`] after the commit.
pub async fn record_in(
    db: &mut SqliteConnection,
    actor: &Actor,
    project_id: &str,
    plan_id: &str,
    decision: ApprovalDecisionKind,
    reason: Option<&str>,
) -> ApiResult<()> {
    if admin_email(&mut *db, &actor.org_id, &actor.user_id)
        .await?
        .is_none()
    {
        return Err(ApiError::Forbidden(
            "the approver is no longer an admin of this server",
        ));
    }
    let reason = clean_reason(reason);
    let source = wire(actor.source);
    sqlx::query(
        "INSERT INTO plan_approvals (plan_id, requester_name, decision, source, actor, reason, decided_at)
         VALUES (?, 'Unknown', ?, ?, ?, ?, ?)
         ON CONFLICT(plan_id) DO UPDATE SET decision = excluded.decision, source = excluded.source,
           actor = excluded.actor, reason = excluded.reason, decided_at = excluded.decided_at",
    )
    .bind(plan_id)
    .bind(wire(decision))
    .bind(&source)
    .bind(&actor.email)
    .bind(&reason)
    .bind(now())
    .execute(&mut *db)
    .await?;
    let mut detail = format!("{project_id} via {source}");
    if let Some(r) = &reason {
        detail.push_str(&format!(": {r}"));
    }
    let token = actor.token.as_ref().map(|(id, name, kind)| AuditToken {
        id,
        name,
        kind: *kind,
    });
    auth::insert_audit(
        db,
        &AuditEvent {
            org_id: Some(&actor.org_id),
            user_id: Some(&actor.user_id),
            actor: &actor.email,
            action: action_of(decision),
            target: Some(plan_id),
            detail: Some(&detail),
            ip: actor.ip.as_deref(),
        },
        token.as_ref(),
    )
    .await
}

/// Live event and telemetry count for a committed decision.
pub fn announce(state: &AppState, actor: &Actor, plan_id: &str, decision: ApprovalDecisionKind) {
    crate::telemetry::action(action_of(decision), actor.token.as_ref().map(|t| t.2));
    let title = match decision {
        ApprovalDecisionKind::Approve => "Plan approved",
        ApprovalDecisionKind::Reject => "Plan rejected",
    };
    state.events.publish_plan(
        &actor.org_id,
        "plan.approval_decided",
        title.to_owned(),
        Some(format!("{} via {}", actor.email, wire(actor.source))),
        plan_id,
        status_of(decision),
    );
}

// ------------------------------------------------------------ Channel messages

/// A channel a person enabled for approvals.
pub struct Channel {
    pub id: String,
    pub org_id: String,
    pub platform: ApprovalPlatform,
    pub url_enc: String,
    pub signing_secret_enc: String,
    pub verification_key_enc: Option<String>,
    /// Fresh on every save, so it also identifies this version of the settings.
    pub token_key_enc: String,
    pub approvers: Vec<ApproverMapping>,
    pub configured_by: String,
}

const CHANNEL_SQL: &str = "SELECT c.id, c.org_id, c.url_enc, c.signing_secret, a.platform,
        a.verification_key_enc, a.token_key_enc, a.approvers_json, a.configured_by
   FROM approval_channels a
   JOIN alert_channels c ON c.id = a.channel_id AND c.url_enc = a.url_enc
  WHERE c.enabled = 1";

fn channel_from_row(row: &SqliteRow) -> ApiResult<Channel> {
    Ok(Channel {
        id: row.get("id"),
        org_id: row.get("org_id"),
        platform: from_wire(row.get("platform"))
            .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("unknown approval platform")))?,
        url_enc: row.get("url_enc"),
        signing_secret_enc: row.get("signing_secret"),
        verification_key_enc: row.get("verification_key_enc"),
        token_key_enc: row.get("token_key_enc"),
        approvers: json_column(row, "approvers_json")?,
        configured_by: row.get("configured_by"),
    })
}

pub async fn channel(state: &AppState, channel_id: &str) -> ApiResult<Option<Channel>> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!("{CHANNEL_SQL} AND c.id = ?")))
        .bind(channel_id)
        .fetch_optional(&state.db)
        .await?;
    row.as_ref().map(channel_from_row).transpose()
}

fn mac(key: &str, nonce: &str, plan_id: &str, channel_id: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC takes any key");
    mac.update(format!("{nonce}|{plan_id}|{channel_id}").as_bytes());
    hex::encode(&mac.finalize().into_bytes()[..16])
}

/// A short token (Discord caps button ids at 100 characters).
async fn issue_token(
    state: &AppState,
    channel: &Channel,
    card: &ApprovalRequest,
) -> ApiResult<Option<String>> {
    let nonce = crypto::random_token(16);
    let key = state.vault.decrypt(&channel.token_key_enc)?;
    let issued = sqlx::query(
        "INSERT INTO approval_tokens (token_hash, plan_id, channel_id, expires_at)
         SELECT ?, ?, channel_id, ? FROM approval_channels
          WHERE channel_id = ? AND token_key_enc = ?",
    )
    .bind(crypto::hash_token(&nonce))
    .bind(&card.plan_id)
    .bind(&card.expires_at)
    .bind(&channel.id)
    .bind(&channel.token_key_enc)
    .execute(&state.db)
    .await?
    .rows_affected();
    if issued == 0 {
        return Ok(None);
    }
    let tag = mac(&key, &nonce, &card.plan_id, &channel.id);
    Ok(Some(format!("{nonce}.{tag}")))
}

/// A token that verified but has not been spent.
pub struct Token {
    hash: String,
    pub plan_id: String,
    pub project_id: String,
    pub channel: Channel,
}

/// Checks a token's signature, expiry and use without spending it.
pub async fn verify_token(state: &AppState, token: &str) -> ApiResult<Token> {
    let (nonce, tag) = token.split_once('.').ok_or(ApiError::Unauthorized)?;
    let hash = crypto::hash_token(nonce);
    let row = sqlx::query(
        "SELECT t.plan_id, t.channel_id, sp.project_id
           FROM approval_tokens t JOIN spec_plans sp ON sp.id = t.plan_id
          WHERE t.token_hash = ? AND t.used_at IS NULL AND t.expires_at > ?",
    )
    .bind(&hash)
    .bind(now())
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::Unauthorized)?;
    let plan_id: String = row.get("plan_id");
    let channel = channel(state, &row.get::<String, _>("channel_id"))
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let key = state.vault.decrypt(&channel.token_key_enc)?;
    if !crypto::constant_time_eq(tag, &mac(&key, nonce, &plan_id, &channel.id)) {
        return Err(ApiError::Unauthorized);
    }
    Ok(Token {
        hash,
        plan_id,
        project_id: row.get("project_id"),
        channel,
    })
}

/// Spends `token` and decides as `user_id`, who must still be an admin here.
pub async fn decide_with_token(
    state: &AppState,
    token: Token,
    user_id: &str,
    source: ApprovalSource,
    decision: ApprovalDecisionKind,
    reason: Option<&str>,
    ip: Option<String>,
) -> ApiResult<String> {
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    // The channel may have been replaced, disabled or removed since the token was checked.
    let current: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT 1 FROM ({CHANNEL_SQL} AND c.id = ? AND a.token_key_enc = ?)"
    )))
    .bind(&token.channel.id)
    .bind(&token.channel.token_key_enc)
    .fetch_optional(&mut *tx)
    .await?;
    if current.is_none() {
        return Err(ApiError::Unauthorized);
    }
    let spent = sqlx::query(
        "UPDATE approval_tokens SET used_at = ?
          WHERE token_hash = ? AND used_at IS NULL AND expires_at > ?",
    )
    .bind(now())
    .bind(&token.hash)
    .bind(now())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if spent != 1 {
        return Err(ApiError::Unauthorized);
    }
    let email = admin_email(&mut *tx, &token.channel.org_id, user_id)
        .await?
        .ok_or(ApiError::Forbidden(
            "the approver is no longer an admin of this server",
        ))?;
    let actor = Actor {
        org_id: token.channel.org_id,
        user_id: user_id.to_owned(),
        email: email.clone(),
        source,
        ip,
        token: None,
    };
    decide_in(
        &mut tx,
        &actor,
        &token.project_id,
        &token.plan_id,
        decision,
        reason,
    )
    .await?;
    tx.commit().await?;
    announce(state, &actor, &token.plan_id, decision);
    Ok(email)
}

/// The email of `user_id` when they may approve plans in `org_id`.
pub async fn admin_email<'e>(
    db: impl sqlx::Executor<'e, Database = sqlx::Sqlite>,
    org_id: &str,
    user_id: &str,
) -> ApiResult<Option<String>> {
    let row = sqlx::query(
        "SELECT u.email, m.role FROM users u
           JOIN memberships m ON m.user_id = u.id AND m.org_id = ?
          WHERE u.id = ? AND u.disabled = 0 AND u.must_change_password = 0",
    )
    .bind(org_id)
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let role = auth::parse_role(row.get("role"))?;
    Ok((role >= Role::Admin).then(|| row.get("email")))
}

fn slack_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

async fn message(
    state: &AppState,
    channel: &Channel,
    card: &ApprovalRequest,
    token: &str,
) -> Value {
    // Chat clients only accept absolute links.
    let link = card
        .approval_url
        .as_deref()
        .filter(|u| u.starts_with("http"));
    let text = format!("{} Expires {}.", card.summary, card.expires_at);
    match channel.platform {
        ApprovalPlatform::Slack => {
            let button = |label: &str, action: &str, style: &str| {
                json!({ "type": "button", "action_id": action, "style": style, "value": token,
                        "text": { "type": "plain_text", "text": label } })
            };
            let mut elements = vec![
                button("Approve", "hoplet_approve", "primary"),
                button("Reject", "hoplet_reject", "danger"),
            ];
            if let Some(url) = link {
                elements.push(
                    json!({ "type": "button", "action_id": "hoplet_view", "url": url,
                    "text": { "type": "plain_text", "text": "View full diff" } }),
                );
            }
            json!({
                "text": slack_text(&text),
                "blocks": [
                    { "type": "section", "text": { "type": "plain_text", "text": text } },
                    { "type": "actions", "elements": elements },
                ],
            })
        }
        ApprovalPlatform::Discord => {
            let mut buttons = vec![
                json!({ "type": 2, "style": 3, "label": "Approve", "custom_id": format!("a:{token}") }),
                json!({ "type": 2, "style": 4, "label": "Reject", "custom_id": format!("r:{token}") }),
            ];
            if let Some(url) = link {
                buttons
                    .push(json!({ "type": 2, "style": 5, "label": "View full diff", "url": url }));
            }
            json!({
                "content": text,
                "allowed_mentions": { "parse": [] },
                "components": [{ "type": 1, "components": buttons }],
            })
        }
        ApprovalPlatform::Webhook => {
            let callback = public_url(state)
                .await
                .map(|base| format!("{base}{}", callback_path(&card.plan_id)));
            json!({
                "event": "plan.approval_requested",
                "plan_id": card.plan_id,
                "project": card.project_name,
                "requester": card.requester.name,
                "summary": card.summary,
                "destructive_ops": card.destructive_ops,
                "expires_at": card.expires_at,
                "approval_url": card.approval_url,
                "callback_path": callback_path(&card.plan_id),
                "callback_url": callback,
                "token": token,
                "text": text,
                "content": text,
            })
        }
    }
}

fn callback_path(plan_id: &str) -> String {
    format!("/api/v1/approvals/{plan_id}/callback")
}

async fn notify_channels(state: &AppState, org_id: &str, card: &ApprovalRequest) -> ApiResult<()> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{CHANNEL_SQL} AND c.org_id = ?"
    )))
    .bind(org_id)
    .fetch_all(&state.db)
    .await?;
    for row in &rows {
        let channel = channel_from_row(row)?;
        let Some(token) = issue_token(state, &channel, card).await? else {
            continue;
        };
        let body = message(state, &channel, card, &token).await;
        let outcome = send(state, &channel, &body).await;
        alerts::record(state, &channel.id, outcome.as_ref().err()).await;
    }
    Ok(())
}

async fn send(state: &AppState, channel: &Channel, body: &Value) -> anyhow::Result<()> {
    let mut url = state.vault.decrypt(&channel.url_enc)?;
    if channel.platform == ApprovalPlatform::Discord {
        let mut parsed = reqwest::Url::parse(&url)?;
        parsed
            .query_pairs_mut()
            .append_pair("with_components", "true");
        url = parsed.into();
    }
    let secret = state.vault.decrypt(&channel.signing_secret_enc)?;
    alerts::post(
        state,
        &url,
        "plan.approval_requested",
        &secret,
        serde_json::to_vec(body)?,
    )
    .await
}
