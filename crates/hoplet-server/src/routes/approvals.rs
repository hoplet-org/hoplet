//! Human approval of pending plans: the decision card for Web and Desktop, the
//! channel settings, and the signed Slack, Discord and webhook callbacks.
//!
//! The callbacks carry no Hoplet credential. Each proves itself with a
//! single-use token, and Slack and Discord with their request signature too.

use std::net::SocketAddr;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use axum::{
    Json,
    body::Bytes,
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, StatusCode},
};
use hmac::{Hmac, KeyInit, Mac};
use hoplet_api::{
    ApprovalCallbackRequest, ApprovalChannelConfig, ApprovalDecisionKind, ApprovalPlatform,
    ApprovalRequest, ApprovalSource, DecideApprovalRequest, ErrorBody, TokenKind,
    UpdateApprovalChannelRequest,
};
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::Row;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    alerts,
    approvals::{self, Actor, Channel},
    auth::{Admin, Auth, Viewer},
    crypto,
    error::{ApiError, ApiResult},
    state::AppState,
};

/// How old a Slack or Discord request may be.
const MAX_SKEW_SECS: u64 = 300;
const MAX_APPROVERS: usize = 50;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_approvals))
        .routes(routes!(get_approval))
        .routes(routes!(decide_approval))
        .routes(routes!(approval_callback))
        .routes(routes!(slack_interaction))
        .routes(routes!(discord_interaction))
        .routes(routes!(
            get_approval_channel,
            put_approval_channel,
            delete_approval_channel
        ))
}

/// Cross-project, so MCP connections (which may be limited to some) cannot read it.
fn not_oauth(auth: &Auth<Viewer>) -> ApiResult<()> {
    if auth.token_kind == Some(TokenKind::Oauth) {
        return Err(ApiError::Forbidden("approvals are read by people"));
    }
    Ok(())
}

/// Plans waiting for a person.
#[utoipa::path(get, path = "/api/v1/approvals", tag = "approvals",
    responses((status = 200, body = Vec<ApprovalRequest>)))]
async fn list_approvals(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
) -> ApiResult<Json<Vec<ApprovalRequest>>> {
    not_oauth(&auth)?;
    approvals::pending(&state, &auth.org_id).await.map(Json)
}

/// Get a plan’s approval status, changes, and decision history.
#[utoipa::path(get, path = "/api/v1/approvals/{plan_id}", tag = "approvals",
    params(("plan_id" = String, Path)),
    responses((status = 200, body = ApprovalRequest), (status = 404, body = ErrorBody)))]
async fn get_approval(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(plan_id): Path<String>,
) -> ApiResult<Json<ApprovalRequest>> {
    not_oauth(&auth)?;
    approvals::get(&state, &auth.org_id, &plan_id)
        .await
        .map(Json)
}

/// Approve or reject from the dashboard or Hoplet Desktop.
#[utoipa::path(post, path = "/api/v1/approvals/{plan_id}/decide", tag = "approvals",
    params(("plan_id" = String, Path)), request_body = DecideApprovalRequest,
    responses((status = 200, body = ApprovalRequest), (status = 403, body = ErrorBody),
        (status = 409, body = ErrorBody)))]
async fn decide_approval(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(plan_id): Path<String>,
    Json(req): Json<DecideApprovalRequest>,
) -> ApiResult<Json<ApprovalRequest>> {
    let actor = Actor::from_auth(&auth)?;
    let card = approvals::get(&state, &auth.org_id, &plan_id).await?;
    approvals::decide(
        &state,
        &actor,
        &card.project_id,
        &plan_id,
        req.decision,
        req.reason.as_deref(),
    )
    .await?;
    approvals::get(&state, &auth.org_id, &plan_id)
        .await
        .map(Json)
}

/// Decide with the single-use token from a webhook message.
#[utoipa::path(post, path = "/api/v1/approvals/{plan_id}/callback", tag = "approvals",
    params(("plan_id" = String, Path)), request_body = ApprovalCallbackRequest,
    responses((status = 200, body = ApprovalRequest), (status = 401, body = ErrorBody),
        (status = 409, body = ErrorBody)))]
async fn approval_callback(
    State(state): State<AppState>,
    peer: Option<axum::Extension<ConnectInfo<SocketAddr>>>,
    Path(plan_id): Path<String>,
    Json(req): Json<ApprovalCallbackRequest>,
) -> ApiResult<Json<ApprovalRequest>> {
    let token = approvals::verify_token(&state, &req.token).await?;
    if token.plan_id != plan_id || token.channel.platform != ApprovalPlatform::Webhook {
        return Err(ApiError::Unauthorized);
    }
    let (org_id, approver) = (
        token.channel.org_id.clone(),
        token.channel.configured_by.clone(),
    );
    approvals::decide_with_token(
        &state,
        token,
        &approver,
        ApprovalSource::Webhook,
        req.decision,
        req.reason.as_deref(),
        peer.map(|axum::Extension(ConnectInfo(addr))| addr.ip().to_string()),
    )
    .await?;
    approvals::get(&state, &org_id, &plan_id).await.map(Json)
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> ApiResult<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthorized)
}

fn fresh(timestamp: &str) -> ApiResult<()> {
    let sent: i64 = timestamp.parse().map_err(|_| ApiError::Unauthorized)?;
    if time::OffsetDateTime::now_utc()
        .unix_timestamp()
        .abs_diff(sent)
        > MAX_SKEW_SECS
    {
        return Err(ApiError::Unauthorized);
    }
    Ok(())
}

async fn verification(
    state: &AppState,
    channel_id: &str,
    platform: ApprovalPlatform,
) -> ApiResult<(Channel, String)> {
    let channel = approvals::channel(state, channel_id)
        .await?
        .filter(|c| c.platform == platform)
        .ok_or(ApiError::Unauthorized)?;
    let key = channel
        .verification_key_enc
        .as_deref()
        .ok_or(ApiError::Unauthorized)?;
    let key = state.vault.decrypt(key)?;
    Ok((channel, key))
}

/// Spends the button's token for the Hoplet admin mapped to `external_id`.
async fn click(
    state: &AppState,
    channel: &Channel,
    external_id: &str,
    token: &str,
    source: ApprovalSource,
    decision: ApprovalDecisionKind,
) -> ApiResult<String> {
    let user_id = channel
        .approvers
        .iter()
        .find(|a| a.external_id == external_id)
        .map(|a| a.user_id.clone())
        .ok_or(ApiError::Forbidden(
            "you are not set up to approve plans on this server",
        ))?;
    let token = approvals::verify_token(state, token).await?;
    // The approver mapping must come from the same settings as the button.
    if token.channel.id != channel.id || token.channel.token_key_enc != channel.token_key_enc {
        return Err(ApiError::Unauthorized);
    }
    let email =
        approvals::decide_with_token(state, token, &user_id, source, decision, None, None).await?;
    let verb = match decision {
        ApprovalDecisionKind::Approve => "Approved",
        ApprovalDecisionKind::Reject => "Rejected",
    };
    Ok(format!("{verb} by {email}."))
}

/// Slack interactivity endpoint.
#[utoipa::path(post, path = "/api/v1/approvals/slack/{channel_id}", tag = "approvals",
    params(("channel_id" = String, Path)),
    request_body(content = String, content_type = "application/x-www-form-urlencoded"),
    responses((status = 200), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
async fn slack_interaction(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let (channel, secret) = verification(&state, &channel_id, ApprovalPlatform::Slack).await?;
    let timestamp = header(&headers, "x-slack-request-timestamp")?;
    fresh(timestamp)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key");
    mac.update(format!("v0:{timestamp}:").as_bytes());
    mac.update(&body);
    let expected = format!("v0={}", hex::encode(mac.finalize().into_bytes()));
    if !crypto::constant_time_eq(header(&headers, "x-slack-signature")?, &expected) {
        return Err(ApiError::Unauthorized);
    }
    let payload = url::form_urlencoded::parse(&body)
        .find(|(k, _)| k == "payload")
        .and_then(|(_, v)| serde_json::from_str::<Value>(&v).ok())
        .ok_or_else(|| ApiError::validation("missing payload"))?;
    let action = &payload["actions"][0];
    let decision = match action["action_id"].as_str() {
        Some("hoplet_approve") => ApprovalDecisionKind::Approve,
        Some("hoplet_reject") => ApprovalDecisionKind::Reject,
        // The "View full diff" link also reports a click.
        _ => return Ok(Json(json!({}))),
    };
    let message = click(
        &state,
        &channel,
        payload["user"]["id"].as_str().unwrap_or_default(),
        action["value"].as_str().unwrap_or_default(),
        ApprovalSource::Slack,
        decision,
    )
    .await?;
    // Slack ignores the response body, so replace the message through its reply URL.
    if let Some(url) = payload["response_url"]
        .as_str()
        .filter(|u| u.starts_with("https://hooks.slack.com/"))
    {
        let (state, url) = (state.clone(), url.to_owned());
        let body = json!({ "replace_original": true, "text": message }).to_string();
        tokio::spawn(async move {
            if let Err(e) =
                alerts::post(&state, &url, "plan.approval_decided", &secret, body.into()).await
            {
                tracing::warn!("updating the Slack approval message: {e:#}");
            }
        });
    }
    Ok(Json(json!({})))
}

/// Discord interactions endpoint.
#[utoipa::path(post, path = "/api/v1/approvals/discord/{channel_id}", tag = "approvals",
    params(("channel_id" = String, Path)), request_body = serde_json::Value,
    responses((status = 200), (status = 401, body = ErrorBody)))]
async fn discord_interaction(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let (channel, key) = verification(&state, &channel_id, ApprovalPlatform::Discord).await?;
    let timestamp = header(&headers, "x-signature-timestamp")?;
    fresh(timestamp)?;
    let signature = hex::decode(header(&headers, "x-signature-ed25519")?)
        .map_err(|_| ApiError::Unauthorized)?;
    let key = hex::decode(key).map_err(|_| ApiError::Unauthorized)?;
    let mut signed = timestamp.as_bytes().to_vec();
    signed.extend_from_slice(&body);
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&signed, &signature)
        .map_err(|_| ApiError::Unauthorized)?;
    let payload: Value =
        serde_json::from_slice(&body).map_err(|_| ApiError::validation("not JSON"))?;
    if payload["type"] == 1 {
        return Ok(Json(json!({ "type": 1 })));
    }
    let custom_id = payload["data"]["custom_id"].as_str().unwrap_or_default();
    let (decision, token) = match custom_id.split_once(':') {
        Some(("a", t)) => (ApprovalDecisionKind::Approve, t),
        Some(("r", t)) => (ApprovalDecisionKind::Reject, t),
        _ => return Err(ApiError::validation("unknown button")),
    };
    let user = payload["member"]["user"]["id"]
        .as_str()
        .or_else(|| payload["user"]["id"].as_str())
        .unwrap_or_default();
    Ok(Json(
        match click(
            &state,
            &channel,
            user,
            token,
            ApprovalSource::Discord,
            decision,
        )
        .await
        {
            // 7 replaces the message, dropping its buttons.
            Ok(text) => json!({ "type": 7, "data": { "content": text, "components": [] } }),
            Err(e @ ApiError::Internal(_)) => return Err(e),
            // 4 with flag 64 is a reply only the clicker sees.
            Err(e) => json!({ "type": 4, "data": { "content": e.to_string(), "flags": 64 } }),
        },
    ))
}

async fn channel_url(state: &AppState, org_id: &str, id: &str) -> ApiResult<String> {
    sqlx::query_scalar("SELECT url_enc FROM alert_channels WHERE id = ? AND org_id = ?")
        .bind(id)
        .bind(org_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("alert channel not found"))
}

/// Discord drops the buttons of a webhook that no application owns.
async fn require_application_webhook(state: &AppState, url_enc: &str) -> ApiResult<()> {
    let url = state.vault.decrypt(url_enc)?;
    let webhook = alerts::get_json(state, &url)
        .await
        .map_err(|e| ApiError::Validation(format!("could not check the Discord webhook: {e}")))?;
    if webhook["application_id"].as_str().is_none() {
        return Err(ApiError::validation(
            "use a webhook created by your Discord application; others cannot show buttons",
        ));
    }
    Ok(())
}

async fn channel_config(state: &AppState, id: &str) -> ApiResult<ApprovalChannelConfig> {
    let row =
        sqlx::query("SELECT platform, approvers_json FROM approval_channels WHERE channel_id = ?")
            .bind(id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound(
                "approvals are not set up on this channel",
            ))?;
    let platform: ApprovalPlatform = approvals::from_wire(row.get("platform"))
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("unknown approval platform")))?;
    let callback_url = match platform {
        ApprovalPlatform::Webhook => None,
        _ => approvals::public_url(state)
            .await
            .map(|base| format!("{base}/api/v1/approvals/{}/{id}", approvals::wire(platform))),
    };
    Ok(ApprovalChannelConfig {
        channel_id: id.to_owned(),
        platform,
        approvers: serde_json::from_str(&row.get::<String, _>("approvers_json"))
            .map_err(|e| ApiError::Internal(e.into()))?,
        callback_url,
    })
}

/// Read approval settings for an alert channel.
#[utoipa::path(get, path = "/api/v1/alerts/channels/{id}/approvals", tag = "approvals",
    params(("id" = String, Path)),
    responses((status = 200, body = ApprovalChannelConfig), (status = 404, body = ErrorBody)))]
async fn get_approval_channel(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<Json<ApprovalChannelConfig>> {
    auth.require_interactive("manage approval channels from the dashboard or Hoplet Desktop")?;
    channel_url(&state, &auth.org_id, &id).await?;
    channel_config(&state, &id).await.map(Json)
}

/// Let this channel approve and reject plans. Only a person can, since whoever
/// controls the destination can then decide.
#[utoipa::path(put, path = "/api/v1/alerts/channels/{id}/approvals", tag = "approvals",
    params(("id" = String, Path)), request_body = UpdateApprovalChannelRequest,
    responses((status = 200, body = ApprovalChannelConfig), (status = 422, body = ErrorBody)))]
async fn put_approval_channel(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
    Json(req): Json<UpdateApprovalChannelRequest>,
) -> ApiResult<Json<ApprovalChannelConfig>> {
    auth.require_interactive("manage approval channels from the dashboard or Hoplet Desktop")?;
    let url_enc = channel_url(&state, &auth.org_id, &id).await?;
    let key = match req.platform {
        ApprovalPlatform::Slack => Some(
            req.slack_signing_secret
                .as_deref()
                .map(str::trim)
                .filter(|s| (16..=200).contains(&s.len()))
                .ok_or_else(|| ApiError::validation("enter the Slack signing secret"))?,
        ),
        ApprovalPlatform::Discord => Some(
            req.discord_public_key
                .as_deref()
                .map(str::trim)
                .filter(|s| hex::decode(s).is_ok_and(|k| k.len() == 32))
                .ok_or_else(|| ApiError::validation("enter the Discord application public key"))?,
        ),
        ApprovalPlatform::Webhook => None,
    };
    if key.is_some() {
        if req.approvers.is_empty() || req.approvers.len() > MAX_APPROVERS {
            return Err(ApiError::validation(format!(
                "add between 1 and {MAX_APPROVERS} approvers"
            )));
        }
        for approver in &req.approvers {
            if approver.external_id.trim().is_empty()
                || approvals::admin_email(&state.db, &auth.org_id, &approver.user_id)
                    .await?
                    .is_none()
            {
                return Err(ApiError::validation(
                    "each approver needs a chat user ID and an Admin or Owner here",
                ));
            }
        }
    }
    if req.platform == ApprovalPlatform::Discord {
        require_application_webhook(&state, &url_enc).await?;
    }
    let approvers = if key.is_some() {
        req.approvers.as_slice()
    } else {
        &[]
    };
    // Replacing the row also cancels buttons already sent.
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM approval_channels WHERE channel_id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO approval_channels (channel_id, platform, url_enc, verification_key_enc,
            token_key_enc, approvers_json, configured_by)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(approvals::wire(req.platform))
    .bind(url_enc)
    .bind(key.map(|k| state.vault.encrypt(k)).transpose()?)
    .bind(state.vault.encrypt(&crypto::random_token(32))?)
    .bind(serde_json::to_string(approvers).map_err(|e| ApiError::Internal(e.into()))?)
    .bind(&auth.user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    auth.audit(
        &state,
        "alert.channel.approvals_enable",
        Some(&id),
        Some(&approvals::wire(req.platform)),
    )
    .await?;
    channel_config(&state, &id).await.map(Json)
}

/// Disable approval actions and invalidate outstanding buttons for this channel.
#[utoipa::path(delete, path = "/api/v1/alerts/channels/{id}/approvals", tag = "approvals",
    params(("id" = String, Path)), responses((status = 204), (status = 404, body = ErrorBody)))]
async fn delete_approval_channel(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.require_interactive("manage approval channels from the dashboard or Hoplet Desktop")?;
    channel_url(&state, &auth.org_id, &id).await?;
    sqlx::query("DELETE FROM approval_channels WHERE channel_id = ?")
        .bind(&id)
        .execute(&state.db)
        .await?;
    auth.audit(&state, "alert.channel.approvals_disable", Some(&id), None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
#[path = "approvals_tests.rs"]
mod tests;
