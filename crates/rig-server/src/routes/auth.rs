//! First-time setup, sign-in, API tokens and the audit log.

use axum::{
    Json,
    extract::{ConnectInfo, Path, Query, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
};
use axum_extra::extract::CookieJar;
use rig_api::{
    ApiToken, AuditEntry, CreateApiTokenRequest, CreatedApiToken, ErrorBody, LoginRequest, Me,
    Organization, PublicBranding, Role, SetupRequest, SetupStatus, TokenKind, User,
};
use serde::Deserialize;
use sqlx::{QueryBuilder, Row, Sqlite};
use std::net::SocketAddr;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{self, Admin, AuditEvent, Auth, MinRole, SESSION_COOKIE, TOKEN_PREFIX, Viewer},
    crypto,
    error::{ApiError, ApiResult},
    setup,
    state::{AppState, new_id, now, ts},
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(setup_status))
        .routes(routes!(complete_setup))
        .routes(routes!(login))
        .routes(routes!(logout))
        .routes(routes!(me))
        .routes(routes!(list_tokens, create_token))
        .routes(routes!(delete_current_token))
        .routes(routes!(delete_token))
        .routes(routes!(list_audit))
}

const MAX_LOGIN_FAILURES_PER_IP: i64 = 20;
const MAX_LOGIN_FAILURES_PER_PAIR: i64 = 8;
const MAX_LOGIN_FAILURES_PER_EMAIL_GLOBAL: i64 = 40;
const MAX_SETUP_FAILURES_PER_IP: i64 = 10;
const MAX_TOKENS_PER_USER: i64 = 25;
const CHALLENGE_TTL_MINS: i64 = 5;

fn peer_ip(headers: &HeaderMap, addr: SocketAddr) -> String {
    auth::real_ip(headers, addr.ip()).to_string()
}

fn user_agent(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
}

pub(crate) fn validate_email(email: &str) -> ApiResult<String> {
    let email = email.trim().to_lowercase();
    let ok = email.len() <= 254
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        })
        && !email.chars().any(char::is_whitespace);
    if ok {
        Ok(email)
    } else {
        Err(ApiError::validation("Enter a valid email address"))
    }
}

pub(crate) fn validate_password(password: &str) -> ApiResult<()> {
    if password.chars().count() < 10 {
        return Err(ApiError::validation(
            "Password must be at least 10 characters",
        ));
    }
    if password.len() > 256 {
        return Err(ApiError::validation("Password must be at most 256 bytes"));
    }
    Ok(())
}

pub fn validate_name(what: &str, name: &str, max: usize) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > max || name.chars().any(char::is_control) {
        return Err(ApiError::Validation(format!(
            "{what} must be 1 to {max} characters"
        )));
    }
    Ok(name.to_string())
}

/// Lowercase letters, digits and single dashes; safe in URLs and container names.
pub fn slugify(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    let out: String = out.chars().take(48).collect();
    if out.is_empty() {
        "item".into()
    } else {
        out.trim_end_matches('-').to_string()
    }
}

/// Whether the instance still needs its first owner account.
#[utoipa::path(get, path = "/api/v1/setup", tag = "auth",
    responses((status = 200, body = SetupStatus)))]
async fn setup_status(State(state): State<AppState>) -> ApiResult<Json<SetupStatus>> {
    let setup_complete = setup::is_complete(&state).await?;
    let branding = if setup_complete {
        sqlx::query(
            "SELECT name, logo_url, accent_color, env_label, env_color
             FROM organizations ORDER BY created_at LIMIT 1",
        )
        .fetch_optional(&state.db)
        .await?
        .map(|row| PublicBranding {
            org_name: row.get("name"),
            logo_url: row.get("logo_url"),
            accent_color: row.get("accent_color"),
            env_label: row.get("env_label"),
            env_color: row.get("env_color"),
        })
    } else {
        None
    };
    Ok(Json(SetupStatus {
        setup_complete,
        version: None,
        branding,
    }))
}

/// Create the first owner and organization using the one-time setup token.
#[utoipa::path(post, path = "/api/v1/setup", tag = "auth", request_body = SetupRequest,
    responses((status = 200, body = Me), (status = 403, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn complete_setup(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(req): Json<SetupRequest>,
) -> ApiResult<(CookieJar, Json<Me>)> {
    auth::check_origin(&state, &headers, Some(addr.ip()))?;
    let ip = peer_ip(&headers, addr);
    let rate_key = format!("setup:{ip}");
    auth::check_rate(&state, &rate_key, MAX_SETUP_FAILURES_PER_IP).await?;

    let email = validate_email(&req.email)?;
    validate_password(&req.password)?;
    let name = validate_name("name", &req.name, 80)?;
    let org_name = validate_name("organization name", &req.org_name, 80)?;

    if setup::is_complete(&state).await? {
        return Err(ApiError::Conflict(
            "Setup has already been completed".into(),
        ));
    }
    if !setup::token_matches(&state, req.token.trim()).await? {
        auth::record_failure(&state, &rate_key).await?;
        return Err(ApiError::Forbidden("Setup token is invalid or has expired"));
    }

    let password = req.password;
    let hash = tokio::task::spawn_blocking(move || crypto::hash_password(&password))
        .await
        .map_err(|e| ApiError::Internal(e.into()))??;

    let (user_id, org_id, server_id) = (new_id(), new_id(), new_id());
    let slug = slugify(&org_name);
    let mut tx = state.db.begin().await?;
    // Consume the token inside the transaction: of two racing requests,
    // exactly one deletes the row and proceeds.
    let consumed = sqlx::query("DELETE FROM settings WHERE key = 'setup_token_hash'")
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if consumed != 1 {
        return Err(ApiError::Conflict(
            "setup has already been completed".into(),
        ));
    }
    sqlx::query("DELETE FROM settings WHERE key = 'setup_token_expires'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO organizations (id, name, slug) VALUES (?, ?, ?)")
        .bind(&org_id)
        .bind(&org_name)
        .bind(&slug)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO users (id, email, name, password_hash) VALUES (?, ?, ?, ?)")
        .bind(&user_id)
        .bind(&email)
        .bind(&name)
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO memberships (org_id, user_id, role) VALUES (?, ?, 'owner')")
        .bind(&org_id)
        .bind(&user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO servers (id, org_id, name, kind) VALUES (?, ?, 'local', 'local')")
        .bind(&server_id)
        .bind(&org_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO settings (key, value) VALUES ('setup_complete', '1')")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    auth::audit(
        &state,
        AuditEvent {
            org_id: Some(&org_id),
            user_id: Some(&user_id),
            actor: &email,
            action: "setup.complete",
            target: None,
            detail: None,
            ip: Some(&ip),
        },
    )
    .await?;
    tracing::info!(%email, "setup complete");

    let (cookie, csrf_token) = auth::create_session(
        &state,
        &user_id,
        &org_id,
        user_agent(&headers),
        Some(&ip),
        auth::is_https(&state, &headers, Some(addr.ip())),
    )
    .await?;
    Ok((
        jar.add(cookie),
        Json(Me {
            user: User {
                id: user_id,
                email,
                name,
                avatar_url: None,
            },
            org: Organization {
                id: org_id,
                name: org_name,
                slug,
                logo_url: None,
                accent_color: "emerald".into(),
                env_label: None,
                env_color: None,
            },
            role: Role::Owner,
            csrf_token,
            must_change_password: false,
        }),
    ))
}

pub(crate) struct VerifiedLogin {
    pub user: User,
    pub org: Organization,
    pub role: Role,
    pub must_change_password: bool,
    pub ip: String,
}

async fn resolve_audit_org_id(state: &AppState, user_id: Option<&str>) -> Option<String> {
    if let Some(uid) = user_id {
        if let Ok(Some(org_id)) = sqlx::query_scalar::<_, String>(
            "SELECT org_id FROM memberships WHERE user_id = ? ORDER BY created_at LIMIT 1",
        )
        .bind(uid)
        .fetch_optional(&state.db)
        .await
        {
            return Some(org_id);
        }
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM organizations")
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    if count == 1 {
        sqlx::query_scalar("SELECT id FROM organizations ORDER BY created_at LIMIT 1")
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
    } else {
        None
    }
}

/// Shared password + TOTP verification used by both browser session login
/// (`/api/v1/auth/login`) and Hoplet Desktop device login (`/api/v1/devices/login`).
pub(crate) async fn verify_login_credentials(
    state: &AppState,
    addr: SocketAddr,
    headers: &HeaderMap,
    req: LoginRequest,
) -> ApiResult<VerifiedLogin> {
    let ip = peer_ip(headers, addr);
    let ua = user_agent(headers).map(|s| s.chars().take(256).collect::<String>());
    let ip_key = format!("login:ip:{ip}");
    auth::check_rate(state, &ip_key, MAX_LOGIN_FAILURES_PER_IP).await?;

    // Step 2 using a server-side 2FA challenge token (no password re-transmission).
    let (user_id, email, name, avatar_url, must_change_password) =
        if let Some(challenge) = req
            .challenge_token
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            let Some(code) = req.code.as_deref().map(str::trim).filter(|c| !c.is_empty()) else {
                return Err(ApiError::Unauthorized);
            };
            let challenge_hash = crypto::hash_token(challenge);
            let prow = sqlx::query(
                "SELECT p.user_id, p.ip, p.user_agent, u.email, u.name, u.avatar_url,
                        u.disabled, u.totp_secret, u.must_change_password, u.temp_password_expires_at
                 FROM pending_2fa p
                 JOIN users u ON u.id = p.user_id
                 WHERE p.token_hash = ? AND p.expires_at > ?",
            )
            .bind(&challenge_hash)
            .bind(now())
            .fetch_optional(&state.db)
            .await?;
            let Some(prow) = prow else {
                auth::record_failure(state, &ip_key).await?;
                return Err(ApiError::ChallengeExpired);
            };
            let bound_ip: Option<String> = prow.get("ip");
            let bound_ua: Option<String> = prow.get("user_agent");
            if prow.get::<i64, _>("disabled") != 0 {
                auth::record_failure(state, &ip_key).await?;
                return Err(ApiError::Unauthorized);
            }
            if bound_ip.as_deref() != Some(ip.as_str()) || bound_ua.as_deref() != ua.as_deref() {
                auth::record_failure(state, &ip_key).await?;
                return Err(ApiError::ChallengeExpired);
            }
            let user_id: String = prow.get("user_id");
            let email: String = prow.get("email");
            let Some(secret) = prow.get::<Option<String>, _>("totp_secret") else {
                return Err(ApiError::Unauthorized);
            };
            let totp_key = format!("totp:user:{user_id}");
            auth::check_rate(state, &totp_key, MAX_LOGIN_FAILURES_PER_PAIR).await?;
            if !super::account::check_code(state, &user_id, &secret, code).await? {
                auth::record_failure(state, &ip_key).await?;
                auth::record_failure(state, &totp_key).await?;
                let audit_org = resolve_audit_org_id(state, Some(&user_id)).await;
                auth::audit(
                    state,
                    AuditEvent {
                        org_id: audit_org.as_deref(),
                        user_id: Some(&user_id),
                        actor: &email,
                        action: "auth.login_failed",
                        target: None,
                        detail: Some("wrong second-factor code"),
                        ip: Some(&ip),
                    },
                )
                .await?;
                return Err(ApiError::Unauthorized);
            }
            let consumed = sqlx::query("DELETE FROM pending_2fa WHERE token_hash = ?")
                .bind(&challenge_hash)
                .execute(&state.db)
                .await?
                .rows_affected();
            if consumed != 1 {
                return Err(ApiError::ChallengeExpired);
            }
            auth::clear_failures(state, &totp_key).await?;
            let must_change = prow.get::<i64, _>("must_change_password") != 0;
            if must_change
                && let Some(exp) = prow.get::<Option<String>, _>("temp_password_expires_at")
                && exp <= now()
            {
                return Err(ApiError::Forbidden(
                    "your temporary password has expired; ask an admin to reset it",
                ));
            }
            (
                user_id,
                email,
                prow.get::<String, _>("name"),
                prow.get::<Option<String>, _>("avatar_url"),
                must_change,
            )
        } else {
            let email = req.email.trim().to_lowercase();
            let pair_key = format!("login:pair:{email}:{ip}");
            let global_email_key = format!("login:email:{email}");
            auth::check_rate(state, &pair_key, MAX_LOGIN_FAILURES_PER_PAIR).await?;
            auth::check_rate(state, &global_email_key, MAX_LOGIN_FAILURES_PER_EMAIL_GLOBAL).await?;

            let row = sqlx::query(
                "SELECT u.id, u.name, u.avatar_url, u.password_hash, u.disabled, u.totp_secret,
                        u.must_change_password, u.temp_password_expires_at
                 FROM users u WHERE u.email = ?",
            )
            .bind(&email)
            .fetch_optional(&state.db)
            .await?;

            let matched_user_id: Option<String> = row.as_ref().map(|r| r.get("id"));
            let (stored, found) = match &row {
                Some(r) if r.get::<i64, _>("disabled") == 0 => {
                    (r.get::<String, _>("password_hash"), true)
                }
                _ => (setup::dummy_hash().to_string(), false),
            };
            let password = req.password;
            let ok =
                tokio::task::spawn_blocking(move || crypto::verify_password(&password, &stored))
                    .await
                    .map_err(|e| ApiError::Internal(e.into()))?;

            let Some(row) = row.filter(|_| ok && found) else {
                auth::record_failure(state, &ip_key).await?;
                auth::record_failure(state, &pair_key).await?;
                auth::record_failure(state, &global_email_key).await?;
                let audit_org = resolve_audit_org_id(state, matched_user_id.as_deref()).await;
                auth::audit(
                    state,
                    AuditEvent {
                        org_id: audit_org.as_deref(),
                        user_id: matched_user_id.as_deref(),
                        actor: &email,
                        action: "auth.login_failed",
                        target: None,
                        detail: None,
                        ip: Some(&ip),
                    },
                )
                .await?;
                return Err(ApiError::Unauthorized);
            };
            let user_id: String = row.get("id");
            let must_change = row.get::<i64, _>("must_change_password") != 0;
            if must_change
                && let Some(exp) = row.get::<Option<String>, _>("temp_password_expires_at")
                && exp <= now()
            {
                return Err(ApiError::Forbidden(
                    "your temporary password has expired; ask an admin to reset it",
                ));
            }

            if let Some(secret) = row.get::<Option<String>, _>("totp_secret") {
                let Some(code) = req.code.as_deref().map(str::trim).filter(|c| !c.is_empty())
                else {
                    let challenge_token = crypto::random_token(32);
                    let expires =
                        ts(chrono::Utc::now() + chrono::Duration::minutes(CHALLENGE_TTL_MINS));
                    sqlx::query(
                        "INSERT INTO pending_2fa (token_hash, user_id, ip, user_agent, expires_at)
                         VALUES (?, ?, ?, ?, ?)",
                    )
                    .bind(crypto::hash_token(&challenge_token))
                    .bind(&user_id)
                    .bind(&ip)
                    .bind(&ua)
                    .bind(&expires)
                    .execute(&state.db)
                    .await?;
                    let audit_org = resolve_audit_org_id(state, Some(&user_id)).await;
                    auth::audit(
                        state,
                        AuditEvent {
                            org_id: audit_org.as_deref(),
                            user_id: Some(&user_id),
                            actor: &email,
                            action: "auth.login_challenge",
                            target: None,
                            detail: Some("password verified, awaiting second factor"),
                            ip: Some(&ip),
                        },
                    )
                    .await?;
                    return Err(ApiError::SecondFactorRequired(Some(challenge_token)));
                };
                let totp_key = format!("totp:user:{user_id}");
                auth::check_rate(state, &totp_key, MAX_LOGIN_FAILURES_PER_PAIR).await?;
                if !super::account::check_code(state, &user_id, &secret, code).await? {
                    auth::record_failure(state, &ip_key).await?;
                    auth::record_failure(state, &totp_key).await?;
                    let audit_org = resolve_audit_org_id(state, Some(&user_id)).await;
                    auth::audit(
                        state,
                        AuditEvent {
                            org_id: audit_org.as_deref(),
                            user_id: Some(&user_id),
                            actor: &email,
                            action: "auth.login_failed",
                            target: None,
                            detail: Some("wrong second-factor code"),
                            ip: Some(&ip),
                        },
                    )
                    .await?;
                    return Err(ApiError::Unauthorized);
                }
                auth::clear_failures(state, &totp_key).await?;
            }
            auth::clear_failures(state, &pair_key).await?;
            (
                user_id,
                email,
                row.get::<String, _>("name"),
                row.get::<Option<String>, _>("avatar_url"),
                must_change,
            )
        };

    let m = sqlx::query(
        "SELECT o.id, o.name, o.slug, o.logo_url, o.accent_color, o.env_label, o.env_color, m.role FROM memberships m
         JOIN organizations o ON o.id = m.org_id
         WHERE m.user_id = ? ORDER BY m.created_at LIMIT 1",
    )
    .bind(&user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::Forbidden(
        "this account does not belong to an organization",
    ))?;
    let org = Organization {
        id: m.get("id"),
        name: m.get("name"),
        slug: m.get("slug"),
        logo_url: m.get("logo_url"),
        accent_color: m.get("accent_color"),
        env_label: m.get("env_label"),
        env_color: m.get("env_color"),
    };
    let role = Role::parse(m.get("role"))
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("bad role")))?;

    sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
        .bind(now())
        .bind(&user_id)
        .execute(&state.db)
        .await?;

    Ok(VerifiedLogin {
        user: User {
            id: user_id,
            email,
            name,
            avatar_url,
        },
        org,
        role,
        must_change_password,
        ip,
    })
}

/// Sign in with email and password. Sets the session cookie.
#[utoipa::path(post, path = "/api/v1/auth/login", tag = "auth", request_body = LoginRequest,
    responses((status = 200, body = Me), (status = 401, body = ErrorBody),
              (status = 429, body = ErrorBody)))]
async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> ApiResult<(CookieJar, Json<Me>)> {
    auth::check_origin(&state, &headers, Some(addr.ip()))?;
    let verified = verify_login_credentials(&state, addr, &headers, req).await?;
    auth::audit(
        &state,
        AuditEvent {
            org_id: Some(&verified.org.id),
            user_id: Some(&verified.user.id),
            actor: &verified.user.email,
            action: "auth.login",
            target: None,
            detail: None,
            ip: Some(&verified.ip),
        },
    )
    .await?;

    let (cookie, csrf_token) = auth::create_session(
        &state,
        &verified.user.id,
        &verified.org.id,
        user_agent(&headers),
        Some(&verified.ip),
        auth::is_https(&state, &headers, Some(addr.ip())),
    )
    .await?;
    Ok((
        jar.add(cookie),
        Json(Me {
            user: verified.user,
            org: verified.org,
            role: verified.role,
            csrf_token,
            must_change_password: verified.must_change_password,
        }),
    ))
}

/// End the current session.
#[utoipa::path(post, path = "/api/v1/auth/logout", tag = "auth",
    responses((status = 204), (status = 401, body = ErrorBody)))]
async fn logout(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
) -> ApiResult<(CookieJar, StatusCode)> {
    if let Some(c) = jar.get(SESSION_COOKIE) {
        auth::delete_session(&state, c.value()).await?;
    }
    auth.audit(&state, "auth.logout", None, None).await?;
    Ok((
        jar.add(auth::clear_session_cookie(auth::is_https(
            &state,
            &headers,
            Some(addr.ip()),
        ))),
        StatusCode::NO_CONTENT,
    ))
}

/// The signed-in user, their organization and role.
#[utoipa::path(get, path = "/api/v1/auth/me", tag = "auth",
    responses((status = 200, body = Me), (status = 401, body = ErrorBody)))]
async fn me(State(state): State<AppState>, auth: Auth<Viewer>) -> ApiResult<Json<Me>> {
    let row = sqlx::query(
        "SELECT u.name AS user_name, u.avatar_url,
                o.name AS org_name, o.slug, o.logo_url, o.accent_color, o.env_label, o.env_color
         FROM users u, organizations o WHERE u.id = ? AND o.id = ?",
    )
    .bind(&auth.user_id)
    .bind(&auth.org_id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(Me {
        user: User {
            id: auth.user_id,
            email: auth.email,
            name: row.get("user_name"),
            avatar_url: row.get("avatar_url"),
        },
        org: Organization {
            id: auth.org_id,
            name: row.get("org_name"),
            slug: row.get("slug"),
            logo_url: row.get("logo_url"),
            accent_color: row.get("accent_color"),
            env_label: row.get("env_label"),
            env_color: row.get("env_color"),
        },
        role: auth.role,
        csrf_token: auth.csrf_token.unwrap_or_default(),
        must_change_password: auth.must_change_password,
    }))
}

fn token_from_row(r: &sqlx::sqlite::SqliteRow, current_token_id: Option<&str>) -> ApiToken {
    let id: String = r.get("id");
    let current = current_token_id == Some(id.as_str());
    ApiToken {
        id,
        name: r.get("name"),
        prefix: r.get("prefix"),
        role: Role::parse(r.get("role")).unwrap_or(Role::Viewer),
        kind: TokenKind::parse(r.get("kind")),
        last_ip: r.get("last_ip"),
        last_used_at: r.get("last_used_at"),
        expires_at: r.get("expires_at"),
        created_at: r.get("created_at"),
        current,
    }
}

/// Your API tokens in this organization.
#[utoipa::path(get, path = "/api/v1/tokens", tag = "tokens",
    responses((status = 200, body = Vec<ApiToken>)))]
async fn list_tokens(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
) -> ApiResult<Json<Vec<ApiToken>>> {
    let rows = sqlx::query(
        "SELECT id, name, prefix, role, kind, last_ip, last_used_at, expires_at, created_at
         FROM api_tokens WHERE org_id = ? AND user_id = ? AND kind = 'api' ORDER BY created_at DESC",
    )
    .bind(&auth.org_id)
    .bind(&auth.user_id)
    .fetch_all(&state.db)
    .await?;
    let current_id = auth.token_id.as_deref();
    Ok(Json(
        rows.iter()
            .map(|r| token_from_row(r, current_id))
            .collect(),
    ))
}

/// Create an API token for the CLI or MCP. The secret is returned once.
/// Requires an interactive browser session so a leaked API token cannot
/// self-mint persistent backdoor tokens.
#[utoipa::path(post, path = "/api/v1/tokens", tag = "tokens", request_body = CreateApiTokenRequest,
    responses((status = 200, body = CreatedApiToken), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn create_token(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Json(req): Json<CreateApiTokenRequest>,
) -> ApiResult<Json<CreatedApiToken>> {
    auth.require_interactive("sign in to the dashboard or Hoplet Desktop to create API tokens")?;
    let name = validate_name("token name", &req.name, 60)?;
    if req.role > auth.role {
        return Err(ApiError::Forbidden(
            "a token cannot have a higher role than your own",
        ));
    }
    let active_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM api_tokens
          WHERE org_id = ? AND user_id = ? AND kind = 'api'
            AND (expires_at IS NULL OR expires_at > ?)",
    )
    .bind(&auth.org_id)
    .bind(&auth.user_id)
    .bind(now())
    .fetch_one(&state.db)
    .await?;
    if active_count >= MAX_TOKENS_PER_USER {
        return Err(ApiError::Validation(format!(
            "you can have at most {MAX_TOKENS_PER_USER} active API tokens; revoke an unused one first"
        )));
    }
    let expires_at = match req.expires_in_days {
        Some(d) if !(1..=3650).contains(&d) => {
            return Err(ApiError::validation(
                "expiry must be between 1 and 3650 days",
            ));
        }
        Some(d) => Some(ts(chrono::Utc::now() + chrono::Duration::days(d.into()))),
        None => None,
    };
    let secret = format!("{TOKEN_PREFIX}{}", crypto::random_token(32));
    let prefix: String = secret.chars().take(TOKEN_PREFIX.len() + 6).collect();
    let (id, created_at) = (new_id(), now());
    sqlx::query(
        "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, expires_at, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id).bind(&auth.org_id).bind(&auth.user_id).bind(&name)
    .bind(crypto::hash_token(&secret)).bind(&prefix).bind(req.role.as_str())
    .bind(&expires_at).bind(&created_at)
    .execute(&state.db)
    .await?;
    auth.audit(&state, "token.create", Some(&name), Some(req.role.as_str()))
        .await?;
    Ok(Json(CreatedApiToken {
        token: ApiToken {
            id,
            name,
            prefix,
            role: req.role,
            kind: TokenKind::Api,
            last_ip: None,
            last_used_at: None,
            expires_at,
            created_at,
            current: false,
        },
        secret,
    }))
}

/// Revoke the bearer token authenticating this request (API or paired device token).
#[utoipa::path(delete, path = "/api/v1/tokens/current", tag = "tokens",
    responses((status = 200, body = ApiToken), (status = 422, body = ErrorBody)))]
async fn delete_current_token(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
) -> ApiResult<Json<ApiToken>> {
    let Some(token_id) = auth.token_id.as_deref() else {
        return Err(ApiError::validation(
            "this endpoint requires a bearer token; use /api/v1/auth/logout for browser sessions",
        ));
    };
    let row = sqlx::query(
        "SELECT id, name, prefix, role, kind, last_ip, last_used_at, expires_at, created_at
         FROM api_tokens WHERE id = ? AND org_id = ? AND user_id = ?",
    )
    .bind(token_id)
    .bind(&auth.org_id)
    .bind(&auth.user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("token"))?;
    let token = token_from_row(&row, Some(token_id));
    sqlx::query("DELETE FROM api_tokens WHERE id = ? AND org_id = ? AND user_id = ?")
        .bind(token_id)
        .bind(&auth.org_id)
        .bind(&auth.user_id)
        .execute(&state.db)
        .await?;
    state.events.notify_token_revoked(token_id);
    let action = match token.kind {
        TokenKind::Device => "device.revoke",
        TokenKind::Api => "token.revoke",
    };
    auth.audit(&state, action, Some(&token.id), None).await?;
    Ok(Json(token))
}

/// Revoke one of your API tokens. An API token may only revoke itself
/// (`hoplet logout --revoke`); revoking other tokens requires a browser session.
#[utoipa::path(delete, path = "/api/v1/tokens/{id}", tag = "tokens",
    params(("id" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn delete_token(
    State(state): State<AppState>,
    auth: Auth<Viewer>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if auth.via == auth::Via::ApiToken
        && auth.token_kind != Some(TokenKind::Device)
        && auth.token_id.as_deref() != Some(id.as_str())
    {
        return Err(ApiError::Forbidden(
            "sign in to the dashboard or Hoplet Desktop to revoke other API tokens",
        ));
    }
    let n = sqlx::query("DELETE FROM api_tokens WHERE id = ? AND org_id = ? AND user_id = ?")
        .bind(&id)
        .bind(&auth.org_id)
        .bind(&auth.user_id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("token"));
    }
    state.events.notify_token_revoked(&id);
    auth.audit(&state, "token.revoke", Some(&id), None).await?;
    Ok(StatusCode::NO_CONTENT)
}

const AUDIT_DEFAULT_LIMIT: u32 = 200;
const AUDIT_MAX_LIMIT: u32 = 200;
const AUDIT_HEADER_HAS_MORE: HeaderName = HeaderName::from_static("x-rig-has-more");
const AUDIT_HEADER_NEXT_CURSOR: HeaderName = HeaderName::from_static("x-rig-next-cursor");

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct AuditListQuery {
    /// Maximum number of entries to return (1–200, default 200).
    limit: Option<u32>,
    /// Cursor from `X-Rig-Next-Cursor` (`<created_at>|<id>`) or an audit entry ID.
    before: Option<String>,
    /// Case-insensitive substring match across action, actor, token name, target, detail, and IP.
    q: Option<String>,
    /// Case-insensitive substring match on action.
    action: Option<String>,
    /// Case-insensitive substring match on actor or token name.
    actor: Option<String>,
    /// Lower time bound (inclusive): RFC 3339, `YYYY-MM-DD`, or relative like `24h`, `7d`.
    since: Option<String>,
    /// Upper time bound (inclusive): RFC 3339 or `YYYY-MM-DD` (end of UTC day).
    until: Option<String>,
}

fn escape_like(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            c => out.push(c),
        }
    }
    out
}

fn parse_relative_duration(raw: &str) -> Option<chrono::Duration> {
    if raw.len() < 2 {
        return None;
    }
    let (digits, unit) = raw.split_at_checked(raw.len() - 1)?;
    let n: i64 = digits.parse().ok()?;
    if n <= 0 {
        return None;
    }
    match unit {
        "s" => chrono::Duration::try_seconds(n),
        "m" => chrono::Duration::try_minutes(n),
        "h" => chrono::Duration::try_hours(n),
        "d" => chrono::Duration::try_days(n),
        _ => None,
    }
}

fn parse_audit_bound(raw: &str, end_of_day: bool, field: &str) -> ApiResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::validation(format!("{field} cannot be empty")));
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let dt = if end_of_day {
            date.and_hms_milli_opt(23, 59, 59, 999)
        } else {
            date.and_hms_milli_opt(0, 0, 0, 0)
        }
        .ok_or_else(|| ApiError::validation(format!("invalid {field} date")))?;
        return Ok(ts(dt.and_utc()));
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Ok(ts(dt.with_timezone(&chrono::Utc)));
    }
    if !end_of_day
        && let Some(dur) = parse_relative_duration(trimmed)
    {
        if let Some(bound) = chrono::Utc::now().checked_sub_signed(dur) {
            return Ok(ts(bound));
        }
    }
    Err(ApiError::validation(format!(
        "invalid `{field}` value; use YYYY-MM-DD, RFC 3339{}",
        if end_of_day {
            ""
        } else {
            ", or a duration like 24h or 7d"
        }
    )))
}

fn parse_composite_cursor(raw: &str) -> ApiResult<Option<(String, String)>> {
    let Some((raw_ts, raw_id)) = raw.split_once('|') else {
        return Ok(None);
    };
    let ts_str = raw_ts.trim();
    let id_str = raw_id.trim();
    if ts_str.is_empty() || id_str.is_empty() {
        return Err(ApiError::validation("invalid `before` cursor"));
    }
    let dt = chrono::DateTime::parse_from_rfc3339(ts_str)
        .map_err(|_| ApiError::validation("invalid `before` cursor timestamp"))?;
    Ok(Some((ts(dt.with_timezone(&chrono::Utc)), id_str.to_string())))
}

/// Paginated, filterable audit log entries for the organization.
/// Returns `X-Rig-Has-More` (`true`/`false`) and `X-Rig-Next-Cursor` headers when more rows exist.
#[utoipa::path(get, path = "/api/v1/audit", tag = "audit",
    params(AuditListQuery),
    responses(
        (status = 200, body = Vec<AuditEntry>, headers(
            ("x-rig-has-more" = String, description = "Whether older matching entries exist (`true` or `false`)"),
            ("x-rig-next-cursor" = String, description = "Cursor to pass as `before` to fetch older entries")
        )),
        (status = 403, body = ErrorBody),
        (status = 422, body = ErrorBody)
    ))]
async fn list_audit(
    State(state): State<AppState>,
    auth: Auth<Admin>,
    Query(q): Query<AuditListQuery>,
) -> ApiResult<(HeaderMap, Json<Vec<AuditEntry>>)> {
    debug_assert!(Admin::ROLE >= Role::Admin);
    let limit = i64::from(
        q.limit
            .unwrap_or(AUDIT_DEFAULT_LIMIT)
            .clamp(1, AUDIT_MAX_LIMIT),
    );
    let since = q
        .since
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| parse_audit_bound(s, false, "since"))
        .transpose()?;
    let until = q
        .until
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| parse_audit_bound(s, true, "until"))
        .transpose()?;
    if let (Some(s), Some(u)) = (&since, &until)
        && s > u
    {
        return Err(ApiError::validation(
            "`since` must be earlier than or equal to `until`",
        ));
    }

    let org_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM organizations")
        .fetch_one(&state.db)
        .await?;
    let include_null_org = org_count == 1;

    let cursor: Option<(String, String)> = match q
        .before
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(raw) => match parse_composite_cursor(raw)? {
            Some(pair) => Some(pair),
            None => {
                let row: Option<String> = if include_null_org {
                    sqlx::query_scalar(
                        "SELECT created_at FROM audit_log
                         WHERE id = ? AND (org_id = ? OR org_id IS NULL)",
                    )
                    .bind(raw)
                    .bind(&auth.org_id)
                    .fetch_optional(&state.db)
                    .await?
                } else {
                    sqlx::query_scalar(
                        "SELECT created_at FROM audit_log WHERE id = ? AND org_id = ?",
                    )
                    .bind(raw)
                    .bind(&auth.org_id)
                    .fetch_optional(&state.db)
                    .await?
                };
                match row {
                    Some(created_at) => Some((created_at, raw.to_string())),
                    None => {
                        let mut headers = HeaderMap::new();
                        headers.insert(AUDIT_HEADER_HAS_MORE, HeaderValue::from_static("false"));
                        return Ok((headers, Json(Vec::new())));
                    }
                }
            }
        },
    };

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, actor, action, target, detail, ip, created_at, token_id, token_name, token_kind
           FROM audit_log WHERE ",
    );
    if include_null_org {
        qb.push("(org_id = ")
            .push_bind(&auth.org_id)
            .push(" OR org_id IS NULL)");
    } else {
        qb.push("org_id = ").push_bind(&auth.org_id);
    }

    if let Some((cursor_ts, cursor_id)) = cursor {
        qb.push(" AND (created_at < ")
            .push_bind(cursor_ts.clone())
            .push(" OR (created_at = ")
            .push_bind(cursor_ts)
            .push(" AND id < ")
            .push_bind(cursor_id)
            .push("))");
    }

    if let Some(action) = q
        .action
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pat = format!("%{}%", escape_like(&action.to_lowercase()));
        qb.push(" AND LOWER(action) LIKE ")
            .push_bind(pat)
            .push(" ESCAPE '\\'");
    }

    if let Some(actor) = q.actor.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", escape_like(&actor.to_lowercase()));
        qb.push(" AND (LOWER(actor) LIKE ")
            .push_bind(pat.clone())
            .push(" ESCAPE '\\' OR LOWER(COALESCE(token_name, '')) LIKE ")
            .push_bind(pat)
            .push(" ESCAPE '\\')");
    }

    if let Some(needle) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", escape_like(&needle.to_lowercase()));
        qb.push(" AND (LOWER(action) LIKE ")
            .push_bind(pat.clone())
            .push(" ESCAPE '\\' OR LOWER(actor) LIKE ")
            .push_bind(pat.clone())
            .push(" ESCAPE '\\' OR LOWER(COALESCE(target, '')) LIKE ")
            .push_bind(pat.clone())
            .push(" ESCAPE '\\' OR LOWER(COALESCE(detail, '')) LIKE ")
            .push_bind(pat.clone())
            .push(" ESCAPE '\\' OR LOWER(COALESCE(token_name, '')) LIKE ")
            .push_bind(pat.clone())
            .push(" ESCAPE '\\' OR LOWER(COALESCE(ip, '')) LIKE ")
            .push_bind(pat)
            .push(" ESCAPE '\\')");
    }

    if let Some(since_ts) = since {
        qb.push(" AND created_at >= ").push_bind(since_ts);
    }

    if let Some(until_ts) = until {
        qb.push(" AND created_at <= ").push_bind(until_ts);
    }

    qb.push(" ORDER BY created_at DESC, id DESC LIMIT ")
        .push_bind(limit + 1);

    let mut rows = qb.build().fetch_all(&state.db).await?;
    let has_more = rows.len() as i64 > limit;
    if has_more {
        rows.truncate(limit as usize);
    }

    let entries: Vec<AuditEntry> = rows
        .iter()
        .map(|r| AuditEntry {
            id: r.get("id"),
            actor: r.get("actor"),
            action: r.get("action"),
            target: r.get("target"),
            detail: r.get("detail"),
            ip: r.get("ip"),
            created_at: r.get("created_at"),
            token_id: r.get("token_id"),
            token_name: r.get("token_name"),
            token_kind: r
                .get::<Option<&str>, _>("token_kind")
                .map(TokenKind::parse),
        })
        .collect();

    let mut headers = HeaderMap::new();
    headers.insert(
        AUDIT_HEADER_HAS_MORE,
        HeaderValue::from_static(if has_more { "true" } else { "false" }),
    );
    if has_more
        && let Some(last) = entries.last()
        && let Ok(val) = HeaderValue::from_str(&format!("{}|{}", last.created_at, last.id))
    {
        headers.insert(AUDIT_HEADER_NEXT_CURSOR, val);
    }

    Ok((headers, Json(entries)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_url_safe() {
        assert_eq!(slugify("My Cool App!"), "my-cool-app");
        assert_eq!(slugify("  --a__b  "), "a-b");
        assert_eq!(slugify("日本"), "item");
        assert!(slugify(&"x".repeat(200)).len() <= 48);
    }

    #[test]
    fn email_and_password_rules() {
        assert_eq!(validate_email(" A@B.co ").unwrap(), "a@b.co");
        for bad in ["", "a", "a@b", "@b.co", "a b@c.co", "a@.co"] {
            assert!(validate_email(bad).is_err(), "{bad}");
        }
        assert!(validate_password("short").is_err());
        assert!(validate_password("long enough pw").is_ok());
    }

    #[test]
    fn parses_audit_bounds_and_cursors() {
        assert_eq!(
            parse_audit_bound("2026-11-22", false, "since").unwrap(),
            "2026-11-22T00:00:00.000Z"
        );
        assert_eq!(
            parse_audit_bound("2026-11-22", true, "until").unwrap(),
            "2026-11-22T23:59:59.999Z"
        );
        assert_eq!(
            parse_audit_bound("2026-11-22T12:34:56Z", false, "since").unwrap(),
            "2026-11-22T12:34:56.000Z"
        );
        assert!(parse_audit_bound("7d", false, "since").is_ok());
        assert!(parse_audit_bound("1日", false, "since").is_err());
        assert!(parse_audit_bound("999999999d", false, "since").is_err());
        assert!(parse_audit_bound("7d", true, "until").is_err());
        assert!(parse_audit_bound("not-a-date", false, "since").is_err());
        assert_eq!(
            parse_composite_cursor("2026-11-22T12:00:00.000Z|aud-1").unwrap(),
            Some(("2026-11-22T12:00:00.000Z".into(), "aud-1".into()))
        );
        assert_eq!(parse_composite_cursor("aud-1").unwrap(), None);
        assert!(parse_composite_cursor("bad-ts|aud-1").is_err());
        assert!(parse_composite_cursor("2026-11-22T12:00:00Z|").is_err());
    }

    #[tokio::test]
    async fn audit_cursor_pagination_filters_and_org_branding_detail() {
        use crate::state::test_support::{TOKEN, serve, test_state};
        let (_dir, state, _proxy) = test_state().await;

        // Seed a viewer user + token to verify authorization stays enforced.
        sqlx::raw_sql(
            "INSERT INTO users (id, email, name, password_hash)
                 VALUES ('viewer', 'viewer@example.test', 'Viewer', 'unused');
             INSERT INTO memberships (org_id, user_id, role) VALUES ('org', 'viewer', 'viewer');",
        )
        .execute(&state.db)
        .await
        .unwrap();
        let viewer_token = "rig_test_viewer";
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES ('tok-viewer', 'org', 'viewer', 'viewer', ?, 'rig_view', 'viewer', 'device')",
        )
        .bind(crate::crypto::hash_token(viewer_token))
        .execute(&state.db)
        .await
        .unwrap();

        // Seed 206 audit entries: an early marker followed by 205 later updates.
        let base_time = chrono::DateTime::parse_from_rfc3339("2026-11-01T00:00:00.000Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        sqlx::query(
            "INSERT INTO audit_log (id, org_id, actor, action, target, detail, ip, created_at)
             VALUES ('aud-marker', 'org', 'owner@example.test', 'org.update', 'M14 History Marker', 'name: Acme -> M14 History Marker', '127.0.0.1', ?)",
        )
        .bind(ts(base_time))
        .execute(&state.db)
        .await
        .unwrap();

        for i in 1..=205i64 {
            let entry_ts = ts(base_time + chrono::Duration::minutes(i));
            sqlx::query(
                "INSERT INTO audit_log (id, org_id, actor, action, target, detail, ip, created_at)
                 VALUES (?, 'org', 'owner@example.test', 'org.update', 'Acme', ?, '127.0.0.1', ?)",
            )
            .bind(format!("aud-{i:04}"))
            .bind(format!("update #{i}"))
            .bind(entry_ts)
            .execute(&state.db)
            .await
            .unwrap();
        }

        let (base, server_task) = serve(crate::routes::app(state.clone())).await;
        let http = reqwest::Client::new();

        // 1. Viewer is forbidden from reading audit log.
        let viewer_res = http
            .get(format!("{base}/api/v1/audit"))
            .bearer_auth(viewer_token)
            .send()
            .await
            .unwrap();
        assert_eq!(viewer_res.status(), StatusCode::FORBIDDEN);

        // 2. Bounded default & clamped limit (500 -> 200) return continuation headers.
        let page1_res = http
            .get(format!("{base}/api/v1/audit?limit=500"))
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(page1_res.status(), StatusCode::OK);
        assert_eq!(
            page1_res
                .headers()
                .get("x-rig-has-more")
                .and_then(|v| v.to_str().ok()),
            Some("true")
        );
        let next_cursor = page1_res
            .headers()
            .get("x-rig-next-cursor")
            .and_then(|v| v.to_str().ok())
            .expect("expected next cursor header")
            .to_string();
        let page1: Vec<AuditEntry> = page1_res.json().await.unwrap();
        assert_eq!(page1.len(), 200);
        assert!(!page1.iter().any(|e| e.id == "aud-marker"));

        // 3. Following X-Rig-Next-Cursor reaches the older 6 entries including the marker.
        let page2_url = url::Url::parse_with_params(
            &format!("{base}/api/v1/audit"),
            &[("limit", "200"), ("before", next_cursor.as_str())],
        )
        .unwrap();
        let page2_res = http
            .get(page2_url)
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(page2_res.status(), StatusCode::OK);
        assert_eq!(
            page2_res
                .headers()
                .get("x-rig-has-more")
                .and_then(|v| v.to_str().ok()),
            Some("false")
        );
        assert!(page2_res.headers().get("x-rig-next-cursor").is_none());
        let page2: Vec<AuditEntry> = page2_res.json().await.unwrap();
        assert_eq!(page2.len(), 6);
        assert_eq!(page2.last().unwrap().id, "aud-marker");

        // Bare entry ID cursor also works cleanly.
        let before_id_url = url::Url::parse_with_params(
            &format!("{base}/api/v1/audit"),
            &[("limit", "5"), ("before", "aud-0002")],
        )
        .unwrap();
        let before_id: Vec<AuditEntry> = http
            .get(before_id_url)
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            before_id.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            vec!["aud-0001", "aud-marker"]
        );

        // 4. Server-side search (`q`) finds the marker even past the latest 200 entries.
        let search_url = url::Url::parse_with_params(
            &format!("{base}/api/v1/audit"),
            &[("q", "M14 History Marker")],
        )
        .unwrap();
        let search_res = http
            .get(search_url)
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(search_res.status(), StatusCode::OK);
        let matched: Vec<AuditEntry> = search_res.json().await.unwrap();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].id, "aud-marker");

        // 5. Server-side date range (`since` / `until`) filters accurately.
        let ranged_url = url::Url::parse_with_params(
            &format!("{base}/api/v1/audit"),
            &[
                ("since", "2026-11-01T00:00:00Z"),
                ("until", "2026-11-01T00:02:00Z"),
            ],
        )
        .unwrap();
        let ranged: Vec<AuditEntry> = http
            .get(ranged_url)
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(ranged.len(), 3);
        assert_eq!(ranged.last().unwrap().id, "aud-marker");

        // Inverted range fails validation.
        let bad_range_url = url::Url::parse_with_params(
            &format!("{base}/api/v1/audit"),
            &[("since", "2026-11-02"), ("until", "2026-11-01")],
        )
        .unwrap();
        let bad_range = http
            .get(bad_range_url)
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(bad_range.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // 6. PATCH /api/v1/org records changed fields and human-readable preset labels.
        let patch_res = http
            .patch(format!("{base}/api/v1/org"))
            .bearer_auth(TOKEN)
            .json(&rig_api::UpdateOrganizationRequest {
                name: Some("M14 Studio".into()),
                logo_url: None,
                accent_color: Some("rose".into()),
                env_label: Some("Staging".into()),
                env_color: Some("gray".into()),
            })
            .send()
            .await
            .unwrap();
        assert_eq!(patch_res.status(), StatusCode::OK);

        let latest_url = url::Url::parse_with_params(
            &format!("{base}/api/v1/audit"),
            &[("action", "org.update"), ("limit", "1")],
        )
        .unwrap();
        let latest: Vec<AuditEntry> = http
            .get(latest_url)
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(latest.len(), 1);
        assert_eq!(latest[0].target.as_deref(), Some("M14 Studio"));
        assert_eq!(
            latest[0].detail.as_deref(),
            Some(
                "name: Acme -> M14 Studio; accent: Emerald -> Rose; environment badge: Staging; environment color: Neutral"
            )
        );

        server_task.abort();
    }
}
