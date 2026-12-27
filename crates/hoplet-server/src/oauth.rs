//! OAuth 2.1 authorization server logic: clients, CIMD fetching, PKCE, codes, and tokens.

use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hoplet_api::Role;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use url::{Url, form_urlencoded};

use crate::{
    auth::TOKEN_PREFIX,
    crypto,
    state::{AppState, new_id, now, ts},
};

pub const SCOPE_READ: &str = "mcp:read";
pub const SCOPE_WRITE: &str = "mcp:write";
pub const SCOPE_ADMIN: &str = "mcp:admin";

pub const MAX_DYNAMIC_CLIENTS: i64 = 500;
pub const MAX_CONNECTIONS_PER_USER_ORG: i64 = 32;
pub const MAX_REDIRECT_URIS: usize = 10;
pub const MAX_REDIRECT_URI_LEN: usize = 2048;
pub const MAX_CLIENT_NAME_CHARS: usize = 80;
pub const MAX_STATE_LEN: usize = 4096;

pub const REQUEST_TTL_SECS: i64 = 10 * 60;
pub const CODE_TTL_SECS: i64 = 2 * 60;
pub const ACCESS_TOKEN_TTL_SECS: i64 = 60 * 60;
pub const REFRESH_TOKEN_TTL_DAYS: i64 = 60;
pub const REFRESH_GRACE_SECS: i64 = 60;

pub const CIMD_MIN_TTL_SECS: i64 = 5 * 60;
pub const CIMD_MAX_TTL_SECS: i64 = 24 * 60 * 60;
pub const CIMD_DEFAULT_TTL_SECS: i64 = 60 * 60;
pub const CIMD_STALE_FALLBACK_SECS: i64 = 24 * 60 * 60;
pub const CIMD_MAX_BYTES: usize = 64 * 1024;
pub const CIMD_TIMEOUT: Duration = Duration::from_secs(5);

const BLOCKED_REDIRECT_SCHEMES: &[&str] = &[
    "http",
    "https",
    "javascript",
    "data",
    "file",
    "blob",
    "about",
    "vbscript",
    "ftp",
    "ws",
    "wss",
    "view-source",
    "filesystem",
];

const QUERY_SECRET_KEYS: &[&str] = &[
    "token",
    "access_token",
    "refresh_token",
    "secret",
    "client_secret",
    "password",
    "passwd",
    "pwd",
    "key",
    "api_key",
    "apikey",
    "auth",
    "authorization",
    "sig",
    "signature",
    "credential",
    "credentials",
];

#[derive(Debug, Clone)]
pub struct OauthClient {
    pub client_id: String,
    pub name: String,
    pub redirect_uris: Vec<String>,
    pub auth_method: String,
    pub secret_hash: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegisterRequest {
    pub redirect_uris: Vec<String>,
    pub client_name: Option<String>,
    pub token_endpoint_auth_method: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegisterResponse {
    pub client_id: String,
    pub client_id_issued_at: i64,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub token_endpoint_auth_method: String,
    pub grant_types: Vec<&'static str>,
    pub response_types: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret_expires_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: &'static str,
    pub expires_in: i64,
    pub refresh_token: String,
    pub scope: &'static str,
}

#[derive(Debug)]
pub enum RegisterError {
    InvalidClientMetadata(&'static str),
    TooManyClients,
    Internal(anyhow::Error),
}

#[derive(Debug, Clone)]
pub enum TokenError {
    InvalidGrant(&'static str),
    InvalidScope(&'static str),
    InvalidTarget(&'static str),
    Internal(String),
}

/// Pure representation of a validated Client ID Metadata Document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCimd {
    pub client_id: String,
    pub name: String,
    pub redirect_uris: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CimdDocument {
    client_id: Option<String>,
    client_name: Option<String>,
    redirect_uris: Option<Vec<String>>,
    token_endpoint_auth_method: Option<String>,
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

/// Removes control characters, trims, and caps client names to 80 characters.
pub fn sanitize_client_name(raw: Option<&str>) -> String {
    let cleaned: String = raw
        .unwrap_or("")
        .chars()
        // Bidirectional overrides could make the name read as something else.
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_CLIENT_NAME_CHARS)
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.is_empty() {
        "MCP client".to_string()
    } else {
        cleaned
    }
}

fn is_valid_custom_scheme(scheme: &str) -> bool {
    let mut bytes = scheme.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'+' | b'.' | b'-')
        })
}

fn split_authority(raw: &str, after_scheme_slashes: usize) -> (&str, &str) {
    let rest = &raw[after_scheme_slashes..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    (&rest[..end], &rest[end..])
}

/// Splits an authority string (already known to contain no userinfo) into `(host, port)`.
fn parse_raw_host_port(authority: &str) -> Option<(&str, Option<&str>)> {
    if authority.is_empty() {
        return None;
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let (addr, tail) = rest.split_once(']')?;
        let host = &authority[..addr.len() + 2];
        if tail.is_empty() {
            Some((host, None))
        } else {
            let port = tail.strip_prefix(':')?;
            if port.is_empty()
                || !port.bytes().all(|b| b.is_ascii_digit())
                || port.parse::<u16>().is_err()
            {
                return None;
            }
            Some((host, Some(port)))
        }
    } else if let Some((host, port)) = authority.split_once(':') {
        if host.is_empty()
            || port.is_empty()
            || !port.bytes().all(|b| b.is_ascii_digit())
            || port.parse::<u16>().is_err()
        {
            return None;
        }
        Some((host, Some(port)))
    } else {
        Some((authority, None))
    }
}

fn is_exact_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

/// Validates an OAuth redirect URI according to Hoplet's strict allowlist.
pub fn validate_redirect_uri(raw: &str) -> Result<(), &'static str> {
    if raw.is_empty() || raw.len() > MAX_REDIRECT_URI_LEN {
        return Err("redirect_uri length is invalid");
    }
    if raw
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\' || c == '#')
    {
        return Err("redirect_uri contains forbidden characters");
    }
    let Some((scheme, _)) = raw.split_once(':') else {
        return Err("redirect_uri is missing a scheme");
    };
    if !is_valid_custom_scheme(scheme) {
        return Err("redirect_uri scheme is invalid");
    }
    if scheme == "https" {
        if !raw.starts_with("https://") {
            return Err("https redirect_uri must use //");
        }
        let (authority, _) = split_authority(raw, "https://".len());
        if authority.contains('@') {
            return Err("redirect_uri must not contain userinfo");
        }
        let parsed = Url::parse(raw).map_err(|_| "redirect_uri is not a valid URL")?;
        if parsed.fragment().is_some()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.host_str().is_none_or(str::is_empty)
        {
            return Err("https redirect_uri is invalid");
        }
        return Ok(());
    }
    if scheme == "http" {
        if !raw.starts_with("http://") {
            return Err("http redirect_uri must use //");
        }
        let (authority, _) = split_authority(raw, "http://".len());
        if authority.contains('@') {
            return Err("redirect_uri must not contain userinfo");
        }
        // Check the raw host before url::Url normalizes shorthand IPs like 127.1.
        let (host, _) =
            parse_raw_host_port(authority).ok_or("http redirect_uri has an invalid host")?;
        if !is_exact_loopback_host(host) {
            return Err("http redirect_uri is only allowed for loopback hosts");
        }
        let parsed = Url::parse(raw).map_err(|_| "redirect_uri is not a valid URL")?;
        if parsed.fragment().is_some()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            return Err("http redirect_uri is invalid");
        }
        return Ok(());
    }
    if BLOCKED_REDIRECT_SCHEMES.contains(&scheme) {
        return Err("redirect_uri scheme is not allowed");
    }
    if let Some(after_slashes) = raw.strip_prefix(&format!("{scheme}://")) {
        let end = after_slashes
            .find(['/', '?', '#'])
            .unwrap_or(after_slashes.len());
        if after_slashes[..end].contains('@') {
            return Err("redirect_uri must not contain userinfo");
        }
    }
    let parsed = Url::parse(raw).map_err(|_| "redirect_uri is not a valid URL")?;
    if parsed.fragment().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("redirect_uri is invalid");
    }
    Ok(())
}

/// True for `http://localhost`, `http://127.0.0.1`, or `http://[::1]` redirect URIs.
pub fn is_loopback_redirect(uri: &str) -> bool {
    let Some(_) = uri.strip_prefix("http://") else {
        return false;
    };
    let (authority, _) = split_authority(uri, "http://".len());
    if authority.contains('@') {
        return false;
    }
    parse_raw_host_port(authority).is_some_and(|(host, _)| is_exact_loopback_host(host))
}

fn loopback_match_key(uri: &str) -> Option<(String, &str)> {
    if !uri.starts_with("http://") || validate_redirect_uri(uri).is_err() {
        return None;
    }
    let (authority, rest) = split_authority(uri, "http://".len());
    let (host, _) = parse_raw_host_port(authority)?;
    if !is_exact_loopback_host(host) {
        return None;
    }
    Some((host.to_ascii_lowercase(), rest))
}

/// Matches a requested redirect URI against a registered URI.
/// Exact match everywhere except http loopback URIs, where the port is ignored (RFC 8252).
pub fn redirect_uri_matches(registered: &str, requested: &str) -> bool {
    if validate_redirect_uri(requested).is_err() {
        return false;
    }
    if registered == requested {
        return true;
    }
    if let (Some(a), Some(b)) = (
        loopback_match_key(registered),
        loopback_match_key(requested),
    ) {
        return a == b;
    }
    false
}

/// Display host for a redirect URI: hostname without port for http/https, or `<scheme>://` for native apps.
pub fn client_host(redirect_uri: &str) -> String {
    if redirect_uri.starts_with("https://") {
        // Parsed rather than sliced so lookalike Unicode hosts show as punycode.
        if let Some(host) = Url::parse(redirect_uri)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
        {
            return host;
        }
    } else if let Some(rest) = redirect_uri.strip_prefix("http://") {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        if let Some((host, _)) = parse_raw_host_port(&rest[..end]) {
            return host.to_ascii_lowercase();
        }
    }
    if let Some((scheme, _)) = redirect_uri.split_once(':') {
        return format!("{scheme}://");
    }
    redirect_uri.to_string()
}

/// True when both `client_id` and `redirect_uri` are `https://` URLs with the exact same host.
pub fn redirect_host_matches_client_id(client_id: &str, redirect_uri: &str) -> bool {
    let (Ok(cid), Ok(red)) = (Url::parse(client_id), Url::parse(redirect_uri)) else {
        return false;
    };
    if cid.scheme() != "https" || red.scheme() != "https" {
        return false;
    }
    match (cid.host_str(), red.host_str()) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => false,
    }
}

/// Maps requested OAuth scopes to a suggested role (unknown scopes ignored).
/// Defaults to `Viewer`; capped at `Developer` unless `mcp:admin` is explicitly requested.
pub fn scopes_to_requested_role(scope_param: Option<&str>) -> Role {
    let mut role = Role::Viewer;
    let Some(raw) = scope_param else {
        return role;
    };
    for s in raw.split_ascii_whitespace() {
        match s {
            SCOPE_ADMIN => role = role.max(Role::Admin),
            SCOPE_WRITE => role = role.max(Role::Developer),
            _ => {}
        }
    }
    role
}

/// Returns all scopes covered by the live role.
pub fn role_to_scopes(role: Role) -> &'static str {
    match role {
        Role::Viewer => "mcp:read",
        Role::Developer => "mcp:read mcp:write",
        Role::Admin | Role::Owner => "mcp:read mcp:write mcp:admin",
    }
}

/// Checks whether a refresh `scope` parameter stays within the connection's live role.
pub fn scope_within_role(scope_param: &str, role: Role) -> bool {
    let mut saw_any = false;
    for s in scope_param.split_ascii_whitespace() {
        saw_any = true;
        let allowed = match s {
            SCOPE_READ => true,
            SCOPE_WRITE => role >= Role::Developer,
            SCOPE_ADMIN => role >= Role::Admin,
            _ => false,
        };
        if !allowed {
            return false;
        }
    }
    saw_any
}

/// Validates RFC 7636 PKCE `code_challenge` or `code_verifier` (43..=128 unreserved chars).
pub fn validate_pkce_value(s: &str) -> bool {
    let len = s.len();
    (43..=128).contains(&len)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// Constant-time verification of a PKCE S256 verifier against the stored challenge.
pub fn verify_pkce_s256(verifier: &str, stored_challenge: &str) -> bool {
    if !validate_pkce_value(verifier) || !validate_pkce_value(stored_challenge) {
        return false;
    }
    let digest = Sha256::digest(verifier.as_bytes());
    let computed = URL_SAFE_NO_PAD.encode(digest);
    crypto::constant_time_eq(&computed, stored_challenge)
}

fn canonicalize_resource(raw: &str) -> Option<String> {
    if raw.is_empty()
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\' || c == '#' || c == '?')
    {
        return None;
    }
    let (scheme, _) = raw.split_once("://")?;
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return None;
    }
    let (authority, path) = split_authority(raw, scheme.len() + 3);
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let (host, port) = parse_raw_host_port(authority)?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let host_lower = host.to_ascii_lowercase();
    match port {
        Some(p) => Some(format!("{scheme_lower}://{host_lower}:{p}{path}")),
        None => Some(format!("{scheme_lower}://{host_lower}{path}")),
    }
}

/// Accepts `base` or `base + "/mcp"` (ignoring scheme/host case and one trailing slash)
/// and returns the canonical `base + "/mcp"`.
pub fn normalize_resource(raw: &str, base: &str) -> Option<String> {
    let canonical_base = canonicalize_resource(base)?;
    let canonical_mcp = format!("{canonical_base}/mcp");
    let candidate = canonicalize_resource(raw)?;
    if candidate == canonical_mcp || candidate == canonical_base {
        Some(format!("{base}/mcp"))
    } else {
        None
    }
}

/// Appends URL-encoded query parameters to a redirect URI that may already have a query.
pub fn append_query(redirect_uri: &str, params: &[(&str, &str)]) -> String {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    for (k, v) in params {
        ser.append_pair(k, v);
    }
    let encoded = ser.finish();
    let sep = if redirect_uri.contains('?') { '&' } else { '?' };
    format!("{redirect_uri}{sep}{encoded}")
}

// ------------------------------------------------------------------ CIMD

fn is_dot_segment(seg: &str) -> bool {
    let decoded = seg.replace("%2e", ".").replace("%2E", ".");
    decoded == "." || decoded == ".."
}

/// Validates a Client ID Metadata Document URL before any DNS lookup or HTTP fetch.
pub fn validate_cimd_url(raw: &str) -> Result<(Url, String, u16), &'static str> {
    if raw.is_empty() || raw.len() > MAX_REDIRECT_URI_LEN {
        return Err("client_id URL length is invalid");
    }
    if raw
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\' || c == '#')
    {
        return Err("client_id URL contains forbidden characters");
    }
    if !raw.starts_with("https://") {
        return Err("client_id metadata URL must use https://");
    }
    let (authority, rest) = split_authority(raw, "https://".len());
    if authority.contains('@') {
        return Err("client_id metadata URL must not contain userinfo");
    }
    let (_, raw_port) =
        parse_raw_host_port(authority).ok_or("client_id metadata URL has an invalid host")?;
    if let Some(p) = raw_port
        && p != "443"
    {
        return Err("client_id metadata URL must use port 443");
    }
    let path_raw = rest.split('?').next().unwrap_or(rest);
    if path_raw.is_empty() || path_raw == "/" {
        return Err("client_id metadata URL must have a non-root path");
    }
    if path_raw.split('/').any(is_dot_segment) {
        return Err("client_id metadata URL must not contain dot segments");
    }
    let parsed = Url::parse(raw).map_err(|_| "client_id metadata URL is invalid")?;
    if parsed.scheme() != "https" || parsed.path().is_empty() || parsed.path() == "/" {
        return Err("client_id metadata URL must use https with a path");
    }
    if parsed.port_or_known_default() != Some(443) {
        return Err("client_id metadata URL must use port 443");
    }
    for (k, _) in parsed.query_pairs() {
        let lower = k.to_ascii_lowercase();
        if QUERY_SECRET_KEYS.contains(&lower.as_str()) {
            return Err("client_id metadata URL must not carry credentials in its query");
        }
    }
    // The normalized host (lowercase, punycode) is the one reqwest looks up, so it
    // has to be the one we resolve and pin.
    let dns_host = parsed
        .host_str()
        .unwrap_or_default()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    Ok((parsed, dns_host, 443))
}

/// Parses and validates a Client ID Metadata Document JSON payload.
pub fn parse_cimd_document(
    expected_client_id: &str,
    body: &[u8],
) -> Result<ParsedCimd, &'static str> {
    let doc: CimdDocument =
        serde_json::from_slice(body).map_err(|_| "client metadata document is not valid JSON")?;
    if doc.client_id.as_deref() != Some(expected_client_id) {
        return Err("client_id in metadata document does not match URL");
    }
    let uris = doc
        .redirect_uris
        .ok_or("client metadata document is missing redirect_uris")?;
    if uris.is_empty() || uris.len() > MAX_REDIRECT_URIS {
        return Err("client metadata document redirect_uris count is invalid");
    }
    for u in &uris {
        validate_redirect_uri(u)?;
    }
    let method_ok = matches!(
        doc.token_endpoint_auth_method.as_deref(),
        None | Some("none")
    );
    let supported_ok = doc
        .token_endpoint_auth_methods_supported
        .as_deref()
        .is_some_and(|list| list.iter().any(|m| m == "none"));
    if !method_ok && !supported_ok {
        return Err("client metadata document must allow public auth method 'none'");
    }
    Ok(ParsedCimd {
        client_id: expected_client_id.to_string(),
        name: sanitize_client_name(doc.client_name.as_deref()),
        redirect_uris: uris,
    })
}

/// Parses `Cache-Control: max-age=...` and clamps it to 5 minutes .. 24 hours (default 1 hour).
pub fn parse_cache_control_max_age(header_val: Option<&str>) -> i64 {
    let Some(raw) = header_val else {
        return CIMD_DEFAULT_TTL_SECS;
    };
    for part in raw.split(',') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=')
            && k.trim().eq_ignore_ascii_case("max-age")
        {
            let v = v.trim().trim_matches('"');
            if let Ok(secs) = v.parse::<i64>() {
                return secs.clamp(CIMD_MIN_TTL_SECS, CIMD_MAX_TTL_SECS);
            }
        }
    }
    CIMD_DEFAULT_TTL_SECS
}

async fn fetch_cimd(raw_url: &str) -> Result<(ParsedCimd, i64), &'static str> {
    let (parsed_url, dns_host, port) = validate_cimd_url(raw_url)?;
    // Resolve once and pin those exact addresses to prevent DNS rebinding.
    let addrs = crate::access::resolve_and_validate_host(&dns_host, port, false)
        .await
        .map_err(|_| "client_id metadata host could not be resolved safely")?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(CIMD_TIMEOUT)
        .resolve_to_addrs(&dns_host, &addrs)
        .user_agent(concat!("hoplet/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "failed to build metadata HTTP client")?;
    let mut resp = client
        .get(parsed_url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| "failed to fetch client metadata document")?;
    if resp.status() != reqwest::StatusCode::OK {
        return Err("client metadata document returned non-200 status");
    }
    if let Some(len) = resp.content_length()
        && len > CIMD_MAX_BYTES as u64
    {
        return Err("client metadata document exceeds 64 KiB");
    }
    let ttl = parse_cache_control_max_age(
        resp.headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
    );
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| "failed while reading client metadata document")?
    {
        if buf.len().saturating_add(chunk.len()) > CIMD_MAX_BYTES {
            return Err("client metadata document exceeds 64 KiB");
        }
        buf.extend_from_slice(&chunk);
    }
    let parsed = parse_cimd_document(raw_url, &buf)?;
    Ok((parsed, ttl))
}

fn client_from_row(r: &sqlx::sqlite::SqliteRow) -> OauthClient {
    let raw_uris: String = r.get("redirect_uris");
    let redirect_uris: Vec<String> = serde_json::from_str(&raw_uris).unwrap_or_default();
    OauthClient {
        client_id: r.get("client_id"),
        name: r.get("name"),
        redirect_uris,
        auth_method: r.get("auth_method"),
        secret_hash: r.get("secret_hash"),
    }
}

/// Resolves an OAuth client: `https://` client_ids are fetched as CIMD and cached;
/// all others are looked up in `oauth_clients` as dynamic clients.
pub async fn resolve_client(
    db: &sqlx::SqlitePool,
    client_id: &str,
) -> Result<OauthClient, &'static str> {
    if client_id.starts_with("https://") {
        let current = now();
        let cached = sqlx::query(
            "SELECT client_id, source, name, redirect_uris, auth_method, secret_hash, metadata_expires_at
             FROM oauth_clients WHERE client_id = ? AND source = 'metadata'",
        )
        .bind(client_id)
        .fetch_optional(db)
        .await
        .map_err(|_| "database error loading client metadata")?;

        if let Some(row) = &cached {
            let exp: Option<String> = row.get("metadata_expires_at");
            if exp.as_deref().is_some_and(|e| e > current.as_str()) {
                return Ok(client_from_row(row));
            }
        }
        match fetch_cimd(client_id).await {
            Ok((doc, ttl_secs)) => {
                let uris_json =
                    serde_json::to_string(&doc.redirect_uris).map_err(|_| "invalid uris")?;
                let expires_at =
                    ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(ttl_secs));
                sqlx::query(
                    "INSERT INTO oauth_clients (client_id, source, name, redirect_uris, auth_method, secret_hash, metadata_expires_at, created_at)
                     VALUES (?, 'metadata', ?, ?, 'none', NULL, ?, ?)
                     ON CONFLICT(client_id) DO UPDATE SET
                       name = excluded.name,
                       redirect_uris = excluded.redirect_uris,
                       auth_method = 'none',
                       secret_hash = NULL,
                       metadata_expires_at = excluded.metadata_expires_at",
                )
                .bind(&doc.client_id)
                .bind(&doc.name)
                .bind(&uris_json)
                .bind(&expires_at)
                .bind(&current)
                .execute(db)
                .await
                .map_err(|_| "database error caching client metadata")?;
                return Ok(OauthClient {
                    client_id: doc.client_id,
                    name: doc.name,
                    redirect_uris: doc.redirect_uris,
                    auth_method: "none".to_string(),
                    secret_hash: None,
                });
            }
            Err(err) => {
                // Keep serving a recently expired metadata row if the upstream is temporarily down.
                if let Some(row) = cached {
                    let stale_floor = ts(time::OffsetDateTime::now_utc()
                        - time::Duration::seconds(CIMD_STALE_FALLBACK_SECS));
                    let exp: Option<String> = row.get("metadata_expires_at");
                    if exp.as_deref().is_some_and(|e| e >= stale_floor.as_str()) {
                        return Ok(client_from_row(&row));
                    }
                }
                return Err(err);
            }
        }
    }
    let row = sqlx::query(
        "SELECT client_id, source, name, redirect_uris, auth_method, secret_hash
         FROM oauth_clients WHERE client_id = ? AND source = 'dynamic'",
    )
    .bind(client_id)
    .fetch_optional(db)
    .await
    .map_err(|_| "database error loading client")?
    .ok_or("unknown client_id")?;
    Ok(client_from_row(&row))
}

/// Registers a dynamic OAuth client (RFC 7591).
pub async fn register_dynamic_client(
    db: &sqlx::SqlitePool,
    req: RegisterRequest,
) -> Result<RegisterResponse, RegisterError> {
    if req.redirect_uris.is_empty() || req.redirect_uris.len() > MAX_REDIRECT_URIS {
        return Err(RegisterError::InvalidClientMetadata(
            "redirect_uris must contain between 1 and 10 URIs",
        ));
    }
    for u in &req.redirect_uris {
        validate_redirect_uri(u).map_err(RegisterError::InvalidClientMetadata)?;
    }
    let auth_method = match req.token_endpoint_auth_method.as_deref() {
        None => "client_secret_basic",
        Some("none") => "none",
        Some("client_secret_post") => "client_secret_post",
        Some("client_secret_basic") => "client_secret_basic",
        Some(_) => {
            return Err(RegisterError::InvalidClientMetadata(
                "unsupported token_endpoint_auth_method",
            ));
        }
    };
    let client_name = sanitize_client_name(req.client_name.as_deref());
    let uris_json =
        serde_json::to_string(&req.redirect_uris).map_err(|e| RegisterError::Internal(e.into()))?;
    let client_id = format!("hoplet_c_{}", crypto::random_token(24));
    let (client_secret, secret_hash, expires_at) = if auth_method == "none" {
        (None, None, None)
    } else {
        let secret = crypto::random_token(32);
        let hash = crypto::hash_token(&secret);
        (Some(secret), Some(hash), Some(0))
    };
    let created_at = now();
    let issued_at = time::OffsetDateTime::now_utc().unix_timestamp();
    let stale_unused_cutoff = ts(time::OffsetDateTime::now_utc() - time::Duration::days(1));

    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| RegisterError::Internal(e.into()))?;
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM oauth_clients WHERE source = 'dynamic'")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| RegisterError::Internal(e.into()))?;
    if count >= MAX_DYNAMIC_CLIENTS {
        sqlx::query(
            "DELETE FROM oauth_clients
             WHERE source = 'dynamic' AND last_used_at IS NULL AND created_at < ?",
        )
        .bind(&stale_unused_cutoff)
        .execute(&mut *tx)
        .await
        .map_err(|e| RegisterError::Internal(e.into()))?;
        let remaining: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM oauth_clients WHERE source = 'dynamic'")
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| RegisterError::Internal(e.into()))?;
        if remaining >= MAX_DYNAMIC_CLIENTS {
            return Err(RegisterError::TooManyClients);
        }
    }
    sqlx::query(
        "INSERT INTO oauth_clients (client_id, source, name, redirect_uris, auth_method, secret_hash, created_at)
         VALUES (?, 'dynamic', ?, ?, ?, ?, ?)",
    )
    .bind(&client_id)
    .bind(&client_name)
    .bind(&uris_json)
    .bind(auth_method)
    .bind(&secret_hash)
    .bind(&created_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| RegisterError::Internal(e.into()))?;
    tx.commit()
        .await
        .map_err(|e| RegisterError::Internal(e.into()))?;

    Ok(RegisterResponse {
        client_id,
        client_id_issued_at: issued_at,
        client_name,
        redirect_uris: req.redirect_uris,
        token_endpoint_auth_method: auth_method.to_string(),
        grant_types: vec!["authorization_code", "refresh_token"],
        response_types: vec!["code"],
        client_secret,
        client_secret_expires_at: expires_at,
    })
}

/// Verifies client credentials against the registered `auth_method` and secret hash.
/// Only looks at stored clients: anyone can call the token endpoint, so it must not
/// trigger metadata fetches, and refreshes must keep working when a client's site is down.
pub async fn authenticate_client(
    db: &sqlx::SqlitePool,
    client_id: &str,
    method: &str,
    secret: Option<&str>,
) -> Result<OauthClient, &'static str> {
    let row = sqlx::query(
        "SELECT client_id, name, redirect_uris, auth_method, secret_hash
         FROM oauth_clients WHERE client_id = ?",
    )
    .bind(client_id)
    .fetch_optional(db)
    .await
    .map_err(|_| "database error loading client")?
    .ok_or("unknown client_id")?;
    let client = client_from_row(&row);
    // Clients often register one secret method and use the other; both prove the same secret.
    if (client.auth_method == "none") != (method == "none") {
        return Err("client authentication method mismatch");
    }
    if method != "none" {
        let Some(sent) = secret.filter(|s| !s.is_empty()) else {
            return Err("missing client secret");
        };
        let Some(stored_hash) = client.secret_hash.as_deref() else {
            return Err("client has no secret configured");
        };
        if !crypto::constant_time_eq(&crypto::hash_token(sent), stored_hash) {
            return Err("invalid client secret");
        }
    }
    Ok(client)
}

/// Exchanges a single-use authorization code for an access/refresh token pair.
#[allow(clippy::too_many_arguments)]
pub async fn exchange_authorization_code(
    state: &AppState,
    client: &OauthClient,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    resource_param: Option<&str>,
    base: &str,
    ip: Option<&str>,
) -> Result<TokenResponse, TokenError> {
    let current = now();
    let code_hash = crypto::hash_token(code);
    let mut tx = state
        .db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| TokenError::Internal(e.to_string()))?;

    let consumed = sqlx::query(
        "UPDATE oauth_codes SET used_at = ?
         WHERE code_hash = ? AND client_id = ? AND used_at IS NULL
         RETURNING org_id, user_id, redirect_uri, code_challenge, resource, role, expires_at,
                   scope_policy",
    )
    .bind(&current)
    .bind(&code_hash)
    .bind(&client.client_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;

    let Some(row) = consumed else {
        // Detect replay of a previously exchanged code owned by this client and revoke its connection.
        let prior: Option<Option<String>> = sqlx::query_scalar(
            "SELECT token_id FROM oauth_codes
             WHERE code_hash = ? AND client_id = ? AND used_at IS NOT NULL",
        )
        .bind(&code_hash)
        .bind(&client.client_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| TokenError::Internal(e.to_string()))?;
        if let Some(Some(token_id)) = prior {
            sqlx::query("DELETE FROM api_tokens WHERE id = ? AND kind = 'oauth'")
                .bind(&token_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| TokenError::Internal(e.to_string()))?;
            tx.commit()
                .await
                .map_err(|e| TokenError::Internal(e.to_string()))?;
            state.events.notify_token_revoked(&token_id);
        }
        return Err(TokenError::InvalidGrant(
            "authorization code is invalid or already used",
        ));
    };

    let expires_at: String = row.get("expires_at");
    if expires_at <= current {
        tx.commit()
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
        return Err(TokenError::InvalidGrant("authorization code expired"));
    }
    let stored_redirect: String = row.get("redirect_uri");
    if stored_redirect != redirect_uri {
        tx.commit()
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
        return Err(TokenError::InvalidGrant("redirect_uri mismatch"));
    }
    let code_challenge: String = row.get("code_challenge");
    if !verify_pkce_s256(code_verifier, &code_challenge) {
        tx.commit()
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
        return Err(TokenError::InvalidGrant("invalid code_verifier"));
    }
    let stored_resource: String = row.get("resource");
    if let Some(raw_res) = resource_param.filter(|r| !r.is_empty()) {
        let Some(norm) = normalize_resource(raw_res, base) else {
            tx.commit()
                .await
                .map_err(|e| TokenError::Internal(e.to_string()))?;
            return Err(TokenError::InvalidTarget("invalid resource"));
        };
        if norm != stored_resource {
            tx.commit()
                .await
                .map_err(|e| TokenError::Internal(e.to_string()))?;
            return Err(TokenError::InvalidTarget("resource mismatch"));
        }
    }

    let org_id: String = row.get("org_id");
    let user_id: String = row.get("user_id");
    let granted_role =
        Role::parse(row.get("role")).ok_or(TokenError::InvalidGrant("invalid role"))?;

    let member: Option<(String, i64)> = sqlx::query_as(
        "SELECT m.role, u.must_change_password
         FROM users u
         JOIN memberships m ON m.org_id = ? AND m.user_id = u.id
         WHERE u.id = ? AND u.disabled = 0",
    )
    .bind(&org_id)
    .bind(&user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;
    let Some((member_role_str, must_change_password)) = member else {
        tx.commit()
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
        return Err(TokenError::InvalidGrant("user is no longer active"));
    };
    if must_change_password != 0 {
        tx.commit()
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
        return Err(TokenError::InvalidGrant(
            "user must change password before connecting",
        ));
    }
    let member_role =
        Role::parse(&member_role_str).ok_or(TokenError::InvalidGrant("invalid member role"))?;
    let live_role = granted_role.min(member_role).min(Role::Admin);

    let scope_policy: Option<String> = row.get("scope_policy");
    let policy_expires_at = match &scope_policy {
        Some(json) => {
            serde_json::from_str::<hoplet_api::McpScopePolicy>(json)
                .map_err(|e| TokenError::Internal(e.to_string()))?
                .expires_at
        }
        None => None,
    };
    if policy_expires_at.as_ref().is_some_and(|e| *e <= current) {
        return Err(TokenError::InvalidGrant("connection has already expired"));
    }

    let token_id = new_id();
    let placeholder_hash = format!("oauth:{token_id}");
    let host = client_host(&stored_redirect);
    sqlx::query(
        "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind, last_ip, last_used_at, created_at, expires_at)
         VALUES (?, ?, ?, ?, ?, 'hoplet_mcp', ?, 'oauth', ?, ?, ?, ?)",
    )
    .bind(&token_id)
    .bind(&org_id)
    .bind(&user_id)
    .bind(&client.name)
    .bind(&placeholder_hash)
    .bind(live_role.as_str())
    .bind(ip)
    .bind(&current)
    .bind(&current)
    .bind(&policy_expires_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;

    sqlx::query(
        "INSERT INTO oauth_connections (token_id, client_id, client_host, resource, scope_policy)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&token_id)
    .bind(&client.client_id)
    .bind(&host)
    .bind(&stored_resource)
    .bind(&scope_policy)
    .execute(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;

    let access_token = format!("{TOKEN_PREFIX}{}", crypto::random_token(32));
    let refresh_token = format!("{TOKEN_PREFIX}{}", crypto::random_token(32));
    let access_exp =
        ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(ACCESS_TOKEN_TTL_SECS));
    let refresh_exp =
        ts(time::OffsetDateTime::now_utc() + time::Duration::days(REFRESH_TOKEN_TTL_DAYS));

    sqlx::query(
        "INSERT INTO oauth_tokens (token_hash, token_id, kind, expires_at, created_at)
         VALUES (?, ?, 'access', ?, ?), (?, ?, 'refresh', ?, ?)",
    )
    .bind(crypto::hash_token(&access_token))
    .bind(&token_id)
    .bind(&access_exp)
    .bind(&current)
    .bind(crypto::hash_token(&refresh_token))
    .bind(&token_id)
    .bind(&refresh_exp)
    .bind(&current)
    .execute(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;

    sqlx::query("UPDATE oauth_codes SET token_id = ? WHERE code_hash = ?")
        .bind(&token_id)
        .bind(&code_hash)
        .execute(&mut *tx)
        .await
        .map_err(|e| TokenError::Internal(e.to_string()))?;

    sqlx::query("UPDATE oauth_clients SET last_used_at = ? WHERE client_id = ?")
        .bind(&current)
        .bind(&client.client_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| TokenError::Internal(e.to_string()))?;

    // Evict least-recently-used connections beyond the per-user/org cap (never the new one).
    let evicted: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM api_tokens
         WHERE org_id = ? AND user_id = ? AND kind = 'oauth' AND id != ?
         ORDER BY COALESCE(last_used_at, created_at) DESC, created_at DESC, id DESC
         LIMIT -1 OFFSET ?",
    )
    .bind(&org_id)
    .bind(&user_id)
    .bind(&token_id)
    .bind(MAX_CONNECTIONS_PER_USER_ORG - 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;
    for id in &evicted {
        sqlx::query("DELETE FROM api_tokens WHERE id = ? AND kind = 'oauth'")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
    }

    tx.commit()
        .await
        .map_err(|e| TokenError::Internal(e.to_string()))?;
    for id in evicted {
        state.events.notify_token_revoked(&id);
    }

    Ok(TokenResponse {
        access_token,
        token_type: "Bearer",
        expires_in: ACCESS_TOKEN_TTL_SECS,
        refresh_token,
        scope: role_to_scopes(live_role),
    })
}

/// Rotates a refresh token. Replays within 60 s of rotation are allowed for parallel clients;
/// later replays revoke the whole connection.
pub async fn exchange_refresh_token(
    state: &AppState,
    client: &OauthClient,
    refresh_token: &str,
    scope_param: Option<&str>,
    resource_param: Option<&str>,
    base: &str,
    ip: Option<&str>,
) -> Result<TokenResponse, TokenError> {
    let current = now();
    let rt_hash = crypto::hash_token(refresh_token);
    let mut tx = state
        .db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| TokenError::Internal(e.to_string()))?;

    let row = sqlx::query(
        "SELECT ot.token_id, ot.expires_at, ot.used_at,
                c.client_id, c.resource,
                t.role AS token_role,
                m.role AS member_role,
                u.disabled, u.must_change_password
         FROM oauth_tokens ot
         JOIN oauth_connections c ON c.token_id = ot.token_id
         JOIN api_tokens t ON t.id = ot.token_id AND t.kind = 'oauth'
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN memberships m ON m.org_id = t.org_id AND m.user_id = t.user_id
         WHERE ot.token_hash = ? AND ot.kind = 'refresh'
           AND (t.expires_at IS NULL OR t.expires_at > ?)",
    )
    .bind(&rt_hash)
    .bind(&current)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;

    let Some(row) = row else {
        return Err(TokenError::InvalidGrant("invalid refresh token"));
    };
    let row_client_id: String = row.get("client_id");
    if row_client_id != client.client_id {
        return Err(TokenError::InvalidGrant("invalid refresh token"));
    }
    let token_id: String = row.get("token_id");
    let expires_at: String = row.get("expires_at");
    if expires_at <= current {
        return Err(TokenError::InvalidGrant("refresh token expired"));
    }
    let stored_resource: String = row.get("resource");
    if let Some(raw_res) = resource_param.filter(|r| !r.is_empty()) {
        let Some(norm) = normalize_resource(raw_res, base) else {
            return Err(TokenError::InvalidTarget("invalid resource"));
        };
        if norm != stored_resource {
            return Err(TokenError::InvalidTarget("resource mismatch"));
        }
    }

    let used_at: Option<String> = row.get("used_at");
    if let Some(used_str) = used_at {
        let elapsed_secs = hoplet_api::parse_timestamp(&used_str)
            .map(|dt| {
                (time::OffsetDateTime::now_utc() - dt.to_offset(time::UtcOffset::UTC))
                    .whole_seconds()
            })
            .unwrap_or(i64::MAX);
        if elapsed_secs > REFRESH_GRACE_SECS {
            sqlx::query("DELETE FROM api_tokens WHERE id = ? AND kind = 'oauth'")
                .bind(&token_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| TokenError::Internal(e.to_string()))?;
            tx.commit()
                .await
                .map_err(|e| TokenError::Internal(e.to_string()))?;
            state.events.notify_token_revoked(&token_id);
            return Err(TokenError::InvalidGrant("refresh token reuse detected"));
        }
    } else {
        sqlx::query("UPDATE oauth_tokens SET used_at = ? WHERE token_hash = ? AND used_at IS NULL")
            .bind(&current)
            .bind(&rt_hash)
            .execute(&mut *tx)
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
    }

    let disabled: Option<i64> = row.get("disabled");
    let must_change_password: Option<i64> = row.get("must_change_password");
    let member_role_str: Option<String> = row.get("member_role");
    let Some(member_role_str) = member_role_str.filter(|_| disabled == Some(0)) else {
        sqlx::query("DELETE FROM api_tokens WHERE id = ? AND kind = 'oauth'")
            .bind(&token_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
        tx.commit()
            .await
            .map_err(|e| TokenError::Internal(e.to_string()))?;
        state.events.notify_token_revoked(&token_id);
        return Err(TokenError::InvalidGrant("user is no longer active"));
    };
    if must_change_password != Some(0) {
        return Err(TokenError::InvalidGrant(
            "user must change password before continuing",
        ));
    }
    let token_role =
        Role::parse(row.get("token_role")).ok_or(TokenError::InvalidGrant("invalid role"))?;
    let member_role =
        Role::parse(&member_role_str).ok_or(TokenError::InvalidGrant("invalid member role"))?;
    let live_role = token_role.min(member_role).min(Role::Admin);

    if let Some(scope) = scope_param.filter(|s| !s.trim().is_empty())
        && !scope_within_role(scope, live_role)
    {
        return Err(TokenError::InvalidScope(
            "requested scope exceeds granted role",
        ));
    }

    let new_access = format!("{TOKEN_PREFIX}{}", crypto::random_token(32));
    let new_refresh = format!("{TOKEN_PREFIX}{}", crypto::random_token(32));
    let access_exp =
        ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(ACCESS_TOKEN_TTL_SECS));
    let refresh_exp =
        ts(time::OffsetDateTime::now_utc() + time::Duration::days(REFRESH_TOKEN_TTL_DAYS));

    sqlx::query(
        "INSERT INTO oauth_tokens (token_hash, token_id, kind, expires_at, created_at)
         VALUES (?, ?, 'access', ?, ?), (?, ?, 'refresh', ?, ?)",
    )
    .bind(crypto::hash_token(&new_access))
    .bind(&token_id)
    .bind(&access_exp)
    .bind(&current)
    .bind(crypto::hash_token(&new_refresh))
    .bind(&token_id)
    .bind(&refresh_exp)
    .bind(&current)
    .execute(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;

    sqlx::query("UPDATE oauth_clients SET last_used_at = ? WHERE client_id = ?")
        .bind(&current)
        .bind(&client.client_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| TokenError::Internal(e.to_string()))?;

    sqlx::query(
        "UPDATE api_tokens SET last_used_at = ?, last_ip = COALESCE(?, last_ip) WHERE id = ?",
    )
    .bind(&current)
    .bind(ip)
    .bind(&token_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| TokenError::Internal(e.to_string()))?;

    tx.commit()
        .await
        .map_err(|e| TokenError::Internal(e.to_string()))?;

    Ok(TokenResponse {
        access_token: new_access,
        token_type: "Bearer",
        expires_in: ACCESS_TOKEN_TTL_SECS,
        refresh_token: new_refresh,
        scope: role_to_scopes(live_role),
    })
}

/// Revokes the whole connection if `token` (access or refresh) belongs to `client`.
pub async fn revoke_token(state: &AppState, client: &OauthClient, token: &str) {
    let token_hash = crypto::hash_token(token);
    let token_id: Option<String> = sqlx::query_scalar(
        "SELECT c.token_id
         FROM oauth_tokens ot
         JOIN oauth_connections c ON c.token_id = ot.token_id
         WHERE ot.token_hash = ? AND c.client_id = ?",
    )
    .bind(&token_hash)
    .bind(&client.client_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    if let Some(id) = token_id
        && sqlx::query("DELETE FROM api_tokens WHERE id = ? AND kind = 'oauth'")
            .bind(&id)
            .execute(&state.db)
            .await
            .is_ok()
    {
        state.events.notify_token_revoked(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_normalized_before_pinning_and_display() {
        let (url, dns_host, _) =
            validate_cimd_url("https://\u{441}hatgpt.com/client.json").unwrap();
        assert_eq!(Some(dns_host.as_str()), url.host_str());
        assert!(dns_host.starts_with("xn--"));
        let (_, dns_host, _) = validate_cimd_url("https://EXAMPLE.com/client.json").unwrap();
        assert_eq!(dns_host, "example.com");
        assert!(client_host("https://\u{441}hatgpt.com/cb").starts_with("xn--"));
        assert_eq!(client_host("https://ChatGPT.com:8443/cb"), "chatgpt.com");
        assert_eq!(sanitize_client_name(Some("Chat\u{202e}GPT")), "ChatGPT");
    }

    #[tokio::test]
    async fn token_endpoint_never_fetches_unknown_metadata_clients() {
        let (_dir, state, _) = crate::state::test_support::test_state().await;
        let err = authenticate_client(&state.db, "https://unknown.example/c.json", "none", None)
            .await
            .unwrap_err();
        assert_eq!(err, "unknown client_id");
    }

    #[test]
    fn redirect_uri_rules() {
        for ok in [
            "https://claude.ai/api/mcp/auth_callback",
            "https://chatgpt.com/connector_platform_oauth_redirect",
            "https://example.com:8443/cb?a=1",
            "http://localhost/callback",
            "http://localhost:54321/callback",
            "http://127.0.0.1:8080/cb",
            "http://[::1]:8080/cb",
            "http://[::1]/cb",
            "cursor://anysphere.cursor-retrieval/oauth/callback",
            "com.example.app:/oauth2redirect",
            "vscode://vscode.mcp/callback",
        ] {
            assert!(validate_redirect_uri(ok).is_ok(), "should accept {ok}");
        }
        for bad in [
            "",
            "http://example.com/cb",
            "http://127.0.0.2/cb",
            "http://127.1/cb",
            "http://0.0.0.0/cb",
            "http://foo.localhost/cb",
            "http://[::2]/cb",
            "https://example.com/cb#frag",
            "https://user:pass@example.com/cb",
            "https://@example.com/cb",
            "https://example.com/cb\\evil",
            "https://example.com/cb with space",
            "https://example.com/cb\n",
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///etc/passwd",
            "blob:https://example.com/id",
            "about:blank",
            "vbscript:msgbox(1)",
            "ftp://example.com/a",
            "ws://localhost/cb",
            "wss://example.com/cb",
            "view-source:https://example.com",
            "filesystem:https://example.com/a",
            "CURSOR://upper",
            "1abc://digit",
            &format!("https://example.com/{}", "a".repeat(2050)),
        ] {
            assert!(validate_redirect_uri(bad).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn redirect_matching_ignores_only_loopback_port() {
        assert!(redirect_uri_matches(
            "http://localhost/callback",
            "http://localhost:54321/callback"
        ));
        assert!(redirect_uri_matches(
            "http://127.0.0.1:8080/cb?x=1",
            "http://127.0.0.1:9999/cb?x=1"
        ));
        assert!(redirect_uri_matches(
            "http://[::1]/cb",
            "http://[::1]:1234/cb"
        ));
        assert!(!redirect_uri_matches(
            "http://localhost/callback",
            "http://127.0.0.1:54321/callback"
        ));
        assert!(!redirect_uri_matches(
            "http://localhost/callback",
            "http://localhost:54321/other"
        ));
        assert!(!redirect_uri_matches(
            "http://localhost/callback",
            "http://localhost:54321/callback?extra=1"
        ));
        assert!(redirect_uri_matches(
            "https://example.com/cb",
            "https://example.com/cb"
        ));
        assert!(!redirect_uri_matches(
            "https://example.com/cb",
            "https://example.com:8443/cb"
        ));
        assert!(redirect_uri_matches("cursor://app/cb", "cursor://app/cb"));
        assert!(!redirect_uri_matches("cursor://app/cb", "cursor://app/cb2"));
    }

    #[test]
    fn cimd_url_and_document_parsing() {
        assert!(validate_cimd_url("https://claude.ai/oauth/mcp-oauth-client-metadata").is_ok());
        assert!(validate_cimd_url("https://chatgpt.com/oauth/client.json").is_ok());
        assert!(validate_cimd_url("https://chatgpt.com:443/oauth/client.json").is_ok());

        for bad in [
            "http://chatgpt.com/oauth/client.json",
            "https://chatgpt.com/",
            "https://chatgpt.com",
            "https://chatgpt.com:8443/oauth/client.json",
            "https://user@chatgpt.com/oauth/client.json",
            "https://chatgpt.com/oauth/../admin",
            "https://chatgpt.com/oauth/%2e%2e/admin",
            "https://chatgpt.com/oauth/client.json#frag",
            "https://chatgpt.com/oauth/client.json?token=abc",
            "https://chatgpt.com/oauth/client.json?api_key=abc",
        ] {
            assert!(validate_cimd_url(bad).is_err(), "should reject {bad}");
        }

        let chatgpt = br#"{
            "client_id": "https://chatgpt.com/oauth/client.json",
            "client_name": "ChatGPT",
            "redirect_uris": ["https://chatgpt.com/connector_platform_oauth_redirect"],
            "token_endpoint_auth_method": "private_key_jwt",
            "token_endpoint_auth_methods_supported": ["none", "private_key_jwt"]
        }"#;
        let parsed = parse_cimd_document("https://chatgpt.com/oauth/client.json", chatgpt).unwrap();
        assert_eq!(parsed.name, "ChatGPT");
        assert_eq!(parsed.redirect_uris.len(), 1);

        let claude = br#"{
            "client_id": "https://claude.ai/oauth/mcp-oauth-client-metadata",
            "client_name": "Claude\nAI",
            "redirect_uris": ["https://claude.ai/api/mcp/auth_callback"],
            "token_endpoint_auth_method": "none"
        }"#;
        let parsed =
            parse_cimd_document("https://claude.ai/oauth/mcp-oauth-client-metadata", claude)
                .unwrap();
        assert_eq!(parsed.name, "ClaudeAI");

        let mismatched = br#"{
            "client_id": "https://evil.example/client.json",
            "redirect_uris": ["https://evil.example/cb"]
        }"#;
        assert!(parse_cimd_document("https://chatgpt.com/oauth/client.json", mismatched).is_err());

        let confidential_only = br#"{
            "client_id": "https://example.com/client.json",
            "redirect_uris": ["https://example.com/cb"],
            "token_endpoint_auth_method": "private_key_jwt"
        }"#;
        assert!(parse_cimd_document("https://example.com/client.json", confidential_only).is_err());
    }

    #[test]
    fn cache_control_scopes_and_resource_helpers() {
        assert_eq!(parse_cache_control_max_age(None), CIMD_DEFAULT_TTL_SECS);
        assert_eq!(parse_cache_control_max_age(Some("public, max-age=10")), 300);
        assert_eq!(parse_cache_control_max_age(Some("max-age=999999")), 86400);
        assert_eq!(parse_cache_control_max_age(Some("max-age=\"1800\"")), 1800);

        assert_eq!(scopes_to_requested_role(None), Role::Viewer);
        assert_eq!(scopes_to_requested_role(Some("unknown foo")), Role::Viewer);
        assert_eq!(scopes_to_requested_role(Some("mcp:read")), Role::Viewer);
        assert_eq!(
            scopes_to_requested_role(Some("mcp:read mcp:write")),
            Role::Developer
        );
        assert_eq!(
            scopes_to_requested_role(Some("mcp:read mcp:admin")),
            Role::Admin
        );

        assert!(scope_within_role("mcp:read", Role::Viewer));
        assert!(!scope_within_role("mcp:write", Role::Viewer));
        assert!(scope_within_role("mcp:read mcp:write", Role::Developer));
        assert!(!scope_within_role("mcp:admin", Role::Developer));
        assert!(scope_within_role(
            "mcp:read mcp:write mcp:admin",
            Role::Admin
        ));

        assert_eq!(
            normalize_resource(
                "HTTPS://HOPLET.EXAMPLE.COM/mcp/",
                "https://hoplet.example.com"
            )
            .as_deref(),
            Some("https://hoplet.example.com/mcp")
        );
        assert_eq!(
            normalize_resource("https://hoplet.example.com/", "https://hoplet.example.com")
                .as_deref(),
            Some("https://hoplet.example.com/mcp")
        );
        assert!(
            normalize_resource(
                "https://other.example.com/mcp",
                "https://hoplet.example.com"
            )
            .is_none()
        );
        assert_eq!(
            append_query(
                "https://example.com/cb?a=1",
                &[("code", "x+y"), ("iss", "https://h")]
            ),
            "https://example.com/cb?a=1&code=x%2By&iss=https%3A%2F%2Fh"
        );
    }

    #[test]
    fn client_host_and_verified() {
        assert_eq!(client_host("https://ChatGPT.com:443/cb"), "chatgpt.com");
        assert_eq!(client_host("http://localhost:51234/cb"), "localhost");
        assert_eq!(client_host("cursor://app/cb"), "cursor://");
        assert!(is_loopback_redirect("http://127.0.0.1:9000/cb"));
        assert!(!is_loopback_redirect("https://127.0.0.1:9000/cb"));
        assert!(redirect_host_matches_client_id(
            "https://claude.ai/oauth/mcp-oauth-client-metadata",
            "https://claude.ai/api/mcp/auth_callback"
        ));
        assert!(!redirect_host_matches_client_id(
            "https://claude.ai/oauth/mcp-oauth-client-metadata",
            "https://evil.example/cb"
        ));
    }
}
