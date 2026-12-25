//! Remote MCP settings, public base URL derivation, internal bypass header, and pruning.

use std::{net::IpAddr, sync::LazyLock};

use axum::http::{HeaderMap, header};
use hoplet_api::{Access, RemoteMcpIssue, RemoteMcpStatus, ServerMode, TlsMode};

use crate::{
    crypto,
    error::ApiResult,
    proxy,
    state::{AppState, now, ts},
};

pub const SETTING: &str = "remote_mcp_enabled";
pub const INTERNAL_HEADER: &str = "x-hoplet-mcp-internal";
pub const MCP_PATH: &str = "/mcp";

static INTERNAL_SECRET: LazyLock<String> = LazyLock::new(|| crypto::random_token(32));

/// Process-wide secret attached to loopback REST calls made by `/mcp` tool execution.
pub fn internal_secret() -> &'static str {
    INTERNAL_SECRET.as_str()
}

/// True when the request carries the exact per-process internal MCP header.
pub fn has_internal_header(headers: &HeaderMap) -> bool {
    headers
        .get(INTERNAL_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| crypto::constant_time_eq(v, internal_secret()))
}

pub async fn is_enabled(db: &sqlx::SqlitePool) -> sqlx::Result<bool> {
    let v: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(SETTING)
        .fetch_optional(db)
        .await?;
    Ok(matches!(v.as_deref(), Some("1" | "true")))
}

pub async fn set_enabled(db: &sqlx::SqlitePool, enabled: bool) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value,
           updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(SETTING)
    .bind(if enabled { "1" } else { "0" })
    .execute(db)
    .await?;
    Ok(())
}

/// Validates a `Host` header for the direct-loopback development base URL.
/// Only `localhost`, `127.0.0.1`, or `[::1]` (with an optional numeric port) are accepted.
fn loopback_host_header(headers: &HeaderMap) -> Option<&str> {
    let mut all = headers.get_all(header::HOST).iter();
    let val = all.next()?.to_str().ok()?;
    if all.next().is_some() {
        return None;
    }
    if val.is_empty() || val.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (host, port) = if let Some(rest) = val.strip_prefix('[') {
        let (addr, tail) = rest.split_once(']')?;
        if addr != "::1" {
            return None;
        }
        if tail.is_empty() {
            ("[::1]", None)
        } else {
            ("[::1]", Some(tail.strip_prefix(':')?))
        }
    } else if let Some((h, p)) = val.split_once(':') {
        (h, Some(p))
    } else {
        (val, None)
    };
    if let Some(p) = port
        && (p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) || p.parse::<u16>().is_err())
    {
        return None;
    }
    if host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]" {
        Some(val)
    } else {
        None
    }
}

/// Derives the canonical public base URL for OAuth issuer/resource metadata.
///
/// Direct loopback requests without forwarding headers may use `http://<loopback host>`
/// for local development. Everything else uses the configured HTTPS dashboard domain.
pub async fn public_base(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<IpAddr>,
) -> Option<String> {
    let direct_loopback = peer.is_some_and(|p| p.is_loopback())
        && !headers.contains_key("x-forwarded-for")
        && !headers.contains_key("x-forwarded-host");
    if direct_loopback && let Some(host) = loopback_host_header(headers) {
        return Some(format!("http://{host}"));
    }
    let domain = proxy::dashboard_domain(&state.db).await.ok().flatten()?;
    if domain.tls_mode == TlsMode::Off || domain.host.is_empty() {
        return None;
    }
    Some(format!("https://{}", domain.host))
}

/// Returns the user-facing remote MCP status derived from the dashboard domain.
pub async fn status(state: &AppState) -> ApiResult<RemoteMcpStatus> {
    let enabled = is_enabled(&state.db).await?;
    let domain = proxy::dashboard_domain(&state.db).await?;
    let Some(domain) = domain else {
        return Ok(RemoteMcpStatus {
            enabled,
            url: None,
            issue: Some(RemoteMcpIssue::NoDomain),
        });
    };
    if domain.tls_mode == TlsMode::Off {
        return Ok(RemoteMcpStatus {
            enabled,
            url: None,
            issue: Some(RemoteMcpIssue::NoHttps),
        });
    }
    let url = Some(format!("https://{}{MCP_PATH}", domain.host));
    let issue = if state.access.get() != Access::Public {
        Some(RemoteMcpIssue::NotPublic)
    } else if matches!(domain.tls_mode, TlsMode::Internal | TlsMode::Tailscale) {
        Some(RemoteMcpIssue::PrivateCertificate)
    } else if state.config.mode == ServerMode::Headless {
        Some(RemoteMcpIssue::Headless)
    } else {
        None
    };
    Ok(RemoteMcpStatus {
        enabled,
        url,
        issue,
    })
}

/// Removes expired OAuth state while preserving recently rotated refresh tokens
/// long enough for reuse detection.
pub async fn prune_expired(db: &sqlx::SqlitePool) {
    let current = now();
    let hour_ago = ts(time::OffsetDateTime::now_utc() - time::Duration::hours(1));
    if let Err(e) = sqlx::query("DELETE FROM oauth_requests WHERE expires_at <= ?")
        .bind(&current)
        .execute(db)
        .await
    {
        tracing::warn!("pruning expired oauth requests: {e}");
    }
    if let Err(e) = sqlx::query("DELETE FROM oauth_codes WHERE expires_at <= ?")
        .bind(&hour_ago)
        .execute(db)
        .await
    {
        tracing::warn!("pruning expired oauth codes: {e}");
    }
    if let Err(e) = sqlx::query(
        "DELETE FROM oauth_tokens WHERE expires_at <= ? AND (used_at IS NULL OR used_at <= ?)",
    )
    .bind(&current)
    .bind(&hour_ago)
    .execute(db)
    .await
    {
        tracing::warn!("pruning expired oauth tokens: {e}");
    }
    // Metadata documents are only a cache; drop the ones nobody finished connecting with.
    let day_ago = ts(time::OffsetDateTime::now_utc() - time::Duration::days(1));
    if let Err(e) = sqlx::query(
        "DELETE FROM oauth_clients
         WHERE source = 'metadata' AND last_used_at IS NULL AND created_at <= ?",
    )
    .bind(&day_ago)
    .execute(db)
    .await
    {
        tracing::warn!("pruning unused oauth clients: {e}");
    }
    if let Err(e) = sqlx::query(
        "DELETE FROM api_tokens
         WHERE kind = 'oauth'
           AND NOT EXISTS (
             SELECT 1 FROM oauth_tokens ot
             WHERE ot.token_id = api_tokens.id AND ot.expires_at > ?
           )",
    )
    .bind(&current)
    .execute(db)
    .await
    {
        tracing::warn!("pruning dead oauth connections: {e}");
    }
}
