//! OAuth 2.1 protocol endpoints (metadata, DCR, authorize, token, revoke).
//!
//! These routes are intentionally excluded from the OpenAPI document and merged
//! directly in `routes::app` under `access::guard` and the standard 2 MB limit.

use std::{collections::HashMap, net::SocketAddr};

use axum::{
    Json, Router,
    extract::{ConnectInfo, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;
use hoplet_api::ServerMode;
use serde_json::json;
use url::form_urlencoded;

use crate::{
    auth, crypto,
    oauth::{self, RegisterError, RegisterRequest, TokenError},
    remote_mcp,
    state::{AppState, ts},
};

const REGISTER_RATE_MAX: i64 = 30;
const AUTHORIZE_RATE_MAX: i64 = 60;
const ERROR_HTML_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'";

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/.well-known/oauth-protected-resource",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_server_metadata),
        )
        .route("/oauth/register", post(register))
        .route("/oauth/authorize", get(authorize))
        .route("/oauth/token", post(token))
        .route("/oauth/revoke", post(revoke))
}

fn no_store(mut res: Response) -> Response {
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

fn metadata_json(body: serde_json::Value) -> Response {
    let mut res = (StatusCode::OK, Json(body)).into_response();
    res.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    no_store(res)
}

fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    no_store(
        (
            status,
            Json(json!({
                "error": error,
                "error_description": description,
            })),
        )
            .into_response(),
    )
}

fn peer_ip(addr: SocketAddr) -> Option<std::net::IpAddr> {
    Some(addr.ip())
}

fn client_ip_str(headers: &HeaderMap, addr: SocketAddr) -> String {
    auth::real_ip(headers, addr.ip()).to_string()
}

/// Gate shared by every OAuth protocol endpoint: disabled, headless, or missing public base → 404.
async fn require_base(
    state: &AppState,
    headers: &HeaderMap,
    addr: SocketAddr,
) -> Result<String, Response> {
    if state.config.mode == ServerMode::Headless {
        return Err(oauth_error(
            StatusCode::NOT_FOUND,
            "not_found",
            "Remote MCP is not available on headless servers",
        ));
    }
    let enabled = remote_mcp::is_enabled(&state.db).await.unwrap_or(false);
    if !enabled {
        return Err(oauth_error(
            StatusCode::NOT_FOUND,
            "not_found",
            "Remote MCP is not enabled",
        ));
    }
    remote_mcp::public_base(state, headers, peer_ip(addr))
        .await
        .ok_or_else(|| {
            oauth_error(
                StatusCode::NOT_FOUND,
                "not_found",
                "Remote MCP requires an HTTPS dashboard domain",
            )
        })
}

async fn protected_resource_metadata(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Response {
    let base = match require_base(&state, &headers, addr).await {
        Ok(b) => b,
        Err(res) => return res,
    };
    metadata_json(json!({
        "resource": format!("{base}/mcp"),
        "authorization_servers": [base],
        "scopes_supported": [oauth::SCOPE_READ],
        "bearer_methods_supported": ["header"],
        "resource_name": "Hoplet",
    }))
}

async fn authorization_server_metadata(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Response {
    let base = match require_base(&state, &headers, addr).await {
        Ok(b) => b,
        Err(res) => return res,
    };
    metadata_json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "registration_endpoint": format!("{base}/oauth/register"),
        "revocation_endpoint": format!("{base}/oauth/revoke"),
        "scopes_supported": [oauth::SCOPE_READ, oauth::SCOPE_WRITE, oauth::SCOPE_ADMIN],
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "token_endpoint_auth_methods_supported": [
            "none",
            "client_secret_post",
            "client_secret_basic"
        ],
        "code_challenge_methods_supported": ["S256"],
        "authorization_response_iss_parameter_supported": true,
        "client_id_metadata_document_supported": true,
    }))
}

async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Response {
    if let Err(res) = require_base(&state, &headers, addr).await {
        return res;
    }
    let ip = client_ip_str(&headers, addr);
    let rate_key = format!("oauth:register:{ip}");
    if auth::check_rate(&state, &rate_key, REGISTER_RATE_MAX)
        .await
        .is_err()
    {
        return oauth_error(
            StatusCode::TOO_MANY_REQUESTS,
            "temporarily_unavailable",
            "Too many client registration requests",
        );
    }
    let _ = auth::record_failure(&state, &rate_key).await;

    let req: RegisterRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(_) => {
            return oauth_error(
                StatusCode::BAD_REQUEST,
                "invalid_client_metadata",
                "Invalid JSON registration request",
            );
        }
    };
    match oauth::register_dynamic_client(&state.db, req).await {
        Ok(resp) => no_store((StatusCode::CREATED, Json(resp)).into_response()),
        Err(RegisterError::InvalidClientMetadata(msg)) => {
            oauth_error(StatusCode::BAD_REQUEST, "invalid_client_metadata", msg)
        }
        Err(RegisterError::TooManyClients) => oauth_error(
            StatusCode::TOO_MANY_REQUESTS,
            "temporarily_unavailable",
            "Maximum number of registered clients reached",
        ),
        Err(RegisterError::Internal(e)) => {
            tracing::error!(error = ?e, "oauth client registration failed");
            oauth_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "Failed to register client",
            )
        }
    }
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn html_error_page(status: StatusCode, message: &str) -> Response {
    let escaped = escape_html(message);
    let body = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>Authorization Error</title>\
         <style>body{{font-family:system-ui,sans-serif;background:#141414;color:#eee;\
         display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;padding:24px}}\
         main{{max-width:440px;background:#1e1e1e;border:1px solid #2e2e2e;border-radius:12px;padding:24px}}\
         h1{{font-size:18px;margin:0 0 8px}}p{{font-size:14px;color:#b8b8b8;margin:0;line-height:1.5}}</style>\
         </head><body><main><h1>Authorization request rejected</h1><p>{escaped}</p></main></body></html>"
    );
    let mut res = (status, body).into_response();
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    res.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(ERROR_HTML_CSP),
    );
    no_store(res)
}

fn parse_unique_pairs(raw: &[u8]) -> Result<HashMap<String, String>, &'static str> {
    let mut map = HashMap::new();
    for (k, v) in form_urlencoded::parse(raw) {
        if map.insert(k.into_owned(), v.into_owned()).is_some() {
            return Err("Duplicate parameter");
        }
    }
    Ok(map)
}

fn redirect_with_error(
    redirect_uri: &str,
    error: &str,
    description: &str,
    state: Option<&str>,
    iss: &str,
) -> Response {
    let mut params = vec![("error", error), ("error_description", description)];
    if let Some(s) = state {
        params.push(("state", s));
    }
    params.push(("iss", iss));
    let target = oauth::append_query(redirect_uri, &params);
    let Ok(loc) = HeaderValue::from_str(&target) else {
        return html_error_page(StatusCode::BAD_REQUEST, "Invalid redirect URI");
    };
    let mut res = StatusCode::SEE_OTHER.into_response();
    res.headers_mut().insert(header::LOCATION, loc);
    no_store(res)
}

async fn authorize(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
) -> Response {
    let base = match require_base(&state, &headers, addr).await {
        Ok(b) => b,
        Err(res) => return res,
    };
    let ip = client_ip_str(&headers, addr);
    let rate_key = format!("oauth:authorize:{ip}");
    if auth::check_rate(&state, &rate_key, AUTHORIZE_RATE_MAX)
        .await
        .is_err()
    {
        return html_error_page(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many authorization requests. Try again later.",
        );
    }
    let _ = auth::record_failure(&state, &rate_key).await;

    let params = match parse_unique_pairs(uri.query().unwrap_or("").as_bytes()) {
        Ok(p) => p,
        Err(_) => {
            return html_error_page(
                StatusCode::BAD_REQUEST,
                "Duplicate query parameters are not allowed.",
            );
        }
    };

    let Some(client_id) = params.get("client_id").filter(|s| !s.is_empty()) else {
        return html_error_page(StatusCode::BAD_REQUEST, "Missing client_id parameter.");
    };
    let client = match oauth::resolve_client(&state.db, client_id).await {
        Ok(c) => c,
        Err(msg) => return html_error_page(StatusCode::BAD_REQUEST, msg),
    };

    let Some(redirect_uri) = params.get("redirect_uri").filter(|s| !s.is_empty()) else {
        return html_error_page(StatusCode::BAD_REQUEST, "Missing redirect_uri parameter.");
    };
    if oauth::validate_redirect_uri(redirect_uri).is_err()
        || !client
            .redirect_uris
            .iter()
            .any(|reg| oauth::redirect_uri_matches(reg, redirect_uri))
    {
        return html_error_page(
            StatusCode::BAD_REQUEST,
            "The redirect_uri is not registered for this client.",
        );
    }

    // Past this point, both client_id and redirect_uri are valid, so errors redirect back.
    let raw_state = params.get("state").map(String::as_str);
    if let Some(s) = raw_state
        && s.len() > oauth::MAX_STATE_LEN
    {
        return redirect_with_error(
            redirect_uri,
            "invalid_request",
            "state exceeds maximum length",
            None,
            &base,
        );
    }

    if params.get("response_type").map(String::as_str) != Some("code") {
        return redirect_with_error(
            redirect_uri,
            "unsupported_response_type",
            "Only response_type=code is supported",
            raw_state,
            &base,
        );
    }

    // Missing code_challenge_method means "plain" per RFC 7636, which we refuse.
    if params.get("code_challenge_method").map(String::as_str) != Some("S256") {
        return redirect_with_error(
            redirect_uri,
            "invalid_request",
            "code_challenge_method must be S256",
            raw_state,
            &base,
        );
    }
    let Some(code_challenge) = params
        .get("code_challenge")
        .filter(|c| oauth::validate_pkce_value(c))
    else {
        return redirect_with_error(
            redirect_uri,
            "invalid_request",
            "Missing or invalid code_challenge",
            raw_state,
            &base,
        );
    };

    let resource = match params.get("resource").filter(|r| !r.is_empty()) {
        None => format!("{base}/mcp"),
        Some(raw_res) => match oauth::normalize_resource(raw_res, &base) {
            Some(canonical) => canonical,
            None => {
                return redirect_with_error(
                    redirect_uri,
                    "invalid_target",
                    "Requested resource does not match this server",
                    raw_state,
                    &base,
                );
            }
        },
    };

    let requested_role = oauth::scopes_to_requested_role(params.get("scope").map(String::as_str));
    let req_id = crypto::random_token(32);
    let expires_at =
        ts(time::OffsetDateTime::now_utc() + time::Duration::seconds(oauth::REQUEST_TTL_SECS));

    if let Err(e) = sqlx::query(
        "INSERT INTO oauth_requests (id_hash, client_id, redirect_uri, state, code_challenge, resource, issuer, requested_role, expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(crypto::hash_token(&req_id))
    .bind(&client.client_id)
    .bind(redirect_uri)
    .bind(raw_state)
    .bind(code_challenge)
    .bind(&resource)
    .bind(&base)
    .bind(requested_role.as_str())
    .bind(&expires_at)
    .execute(&state.db)
    .await
    {
        tracing::error!(error = ?e, "storing oauth authorization request");
        return redirect_with_error(
            redirect_uri,
            "server_error",
            "Could not create authorization request",
            raw_state,
            &base,
        );
    }

    let location = format!("/connect?request={req_id}");
    let mut res = StatusCode::SEE_OTHER.into_response();
    if let Ok(val) = HeaderValue::from_str(&location) {
        res.headers_mut().insert(header::LOCATION, val);
    }
    no_store(res)
}

fn is_form_urlencoded(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| {
            ct.split(';').next().is_some_and(|mime| {
                mime.trim()
                    .eq_ignore_ascii_case("application/x-www-form-urlencoded")
            })
        })
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decodes RFC 6749 §2.3.1 `application/x-www-form-urlencoded` Basic auth credentials.
fn form_percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return None;
                }
                let hi = hex_val(bytes[i + 1])?;
                let lo = hex_val(bytes[i + 2])?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn parse_basic_auth(headers: &HeaderMap) -> Result<Option<(String, String)>, &'static str> {
    let Some(header_val) = headers.get(header::AUTHORIZATION) else {
        return Ok(None);
    };
    let s = header_val
        .to_str()
        .map_err(|_| "invalid authorization header")?;
    let Some(encoded) = s
        .strip_prefix("Basic ")
        .or_else(|| s.strip_prefix("basic "))
    else {
        return Err("unsupported authorization scheme");
    };
    let decoded_bytes = STANDARD
        .decode(encoded.trim())
        .map_err(|_| "invalid basic auth encoding")?;
    let decoded = String::from_utf8(decoded_bytes).map_err(|_| "invalid basic auth UTF-8")?;
    let Some((raw_id, raw_secret)) = decoded.split_once(':') else {
        return Err("invalid basic auth format");
    };
    let client_id = form_percent_decode(raw_id).ok_or("invalid client_id encoding")?;
    let client_secret = form_percent_decode(raw_secret).ok_or("invalid client_secret encoding")?;
    if client_id.is_empty() {
        return Err("missing client_id");
    }
    Ok(Some((client_id, client_secret)))
}

async fn authenticate_from_request(
    state: &AppState,
    headers: &HeaderMap,
    form: &HashMap<String, String>,
) -> Result<oauth::OauthClient, Response> {
    let basic = match parse_basic_auth(headers) {
        Ok(b) => b,
        Err(msg) => {
            let mut res = oauth_error(StatusCode::UNAUTHORIZED, "invalid_client", msg);
            res.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Basic realm=\"hoplet\""),
            );
            return Err(res);
        }
    };
    let used_basic = basic.is_some();
    let form_id = form.get("client_id").filter(|s| !s.is_empty());
    let form_secret = form.get("client_secret").map(String::as_str);

    if used_basic && form_secret.is_some() {
        return Err(oauth_error(
            StatusCode::UNAUTHORIZED,
            "invalid_client",
            "Multiple client authentication methods provided",
        ));
    }

    let (client_id, method, secret) = if let Some((id, sec)) = basic {
        if let Some(fid) = form_id
            && fid != &id
        {
            return Err(oauth_error(
                StatusCode::UNAUTHORIZED,
                "invalid_client",
                "client_id mismatch",
            ));
        }
        (id, "client_secret_basic", Some(sec))
    } else if let Some(sec) = form_secret {
        let Some(fid) = form_id else {
            return Err(oauth_error(
                StatusCode::UNAUTHORIZED,
                "invalid_client",
                "Missing client_id",
            ));
        };
        (fid.clone(), "client_secret_post", Some(sec.to_string()))
    } else {
        let Some(fid) = form_id else {
            return Err(oauth_error(
                StatusCode::UNAUTHORIZED,
                "invalid_client",
                "Missing client_id",
            ));
        };
        (fid.clone(), "none", None)
    };

    oauth::authenticate_client(&state.db, &client_id, method, secret.as_deref())
        .await
        .map_err(|msg| {
            let mut res = oauth_error(StatusCode::UNAUTHORIZED, "invalid_client", msg);
            if used_basic {
                res.headers_mut().insert(
                    header::WWW_AUTHENTICATE,
                    HeaderValue::from_static("Basic realm=\"hoplet\""),
                );
            }
            res
        })
}

async fn token(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Response {
    let base = match require_base(&state, &headers, addr).await {
        Ok(b) => b,
        Err(res) => return res,
    };
    if !is_form_urlencoded(&headers) {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Content-Type must be application/x-www-form-urlencoded",
        );
    }
    let form = match parse_unique_pairs(&body) {
        Ok(f) => f,
        Err(_) => {
            return oauth_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "Duplicate form parameters are not allowed",
            );
        }
    };
    let client = match authenticate_from_request(&state, &headers, &form).await {
        Ok(c) => c,
        Err(res) => return res,
    };
    let ip = Some(auth::real_ip(&headers, addr.ip()).to_string());
    let grant_type = form.get("grant_type").map(String::as_str).unwrap_or("");
    let result = match grant_type {
        "authorization_code" => {
            let (Some(code), Some(redirect_uri), Some(code_verifier)) = (
                form.get("code").filter(|s| !s.is_empty()),
                form.get("redirect_uri").filter(|s| !s.is_empty()),
                form.get("code_verifier").filter(|s| !s.is_empty()),
            ) else {
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Missing code, redirect_uri, or code_verifier",
                );
            };
            oauth::exchange_authorization_code(
                &state,
                &client,
                code,
                redirect_uri,
                code_verifier,
                form.get("resource").map(String::as_str),
                &base,
                ip.as_deref(),
            )
            .await
        }
        "refresh_token" => {
            let Some(rt) = form.get("refresh_token").filter(|s| !s.is_empty()) else {
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Missing refresh_token",
                );
            };
            oauth::exchange_refresh_token(
                &state,
                &client,
                rt,
                form.get("scope").map(String::as_str),
                form.get("resource").map(String::as_str),
                &base,
                ip.as_deref(),
            )
            .await
        }
        _ => {
            return oauth_error(
                StatusCode::BAD_REQUEST,
                "unsupported_grant_type",
                "Only authorization_code and refresh_token are supported",
            );
        }
    };

    match result {
        Ok(tok) => no_store((StatusCode::OK, Json(tok)).into_response()),
        Err(TokenError::InvalidGrant(msg)) => {
            oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", msg)
        }
        Err(TokenError::InvalidScope(msg)) => {
            oauth_error(StatusCode::BAD_REQUEST, "invalid_scope", msg)
        }
        Err(TokenError::InvalidTarget(msg)) => {
            oauth_error(StatusCode::BAD_REQUEST, "invalid_target", msg)
        }
        Err(TokenError::Internal(msg)) => {
            tracing::error!(error = %msg, "oauth token exchange failed");
            oauth_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "Could not issue token",
            )
        }
    }
}

async fn revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Response {
    if let Err(res) = require_base(&state, &headers, addr).await {
        return res;
    }
    if !is_form_urlencoded(&headers) {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Content-Type must be application/x-www-form-urlencoded",
        );
    }
    let form = match parse_unique_pairs(&body) {
        Ok(f) => f,
        Err(_) => {
            return oauth_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "Duplicate form parameters are not allowed",
            );
        }
    };
    let client = match authenticate_from_request(&state, &headers, &form).await {
        Ok(c) => c,
        Err(res) => return res,
    };
    if let Some(tok) = form.get("token").filter(|s| !s.is_empty()) {
        oauth::revoke_token(&state, &client, tok).await;
    }
    no_store((StatusCode::OK, Json(json!({}))).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use hoplet_api::{Access, RemoteMcpIssue, Role, TlsMode};
    use sha2::{Digest, Sha256};

    use crate::{
        proxy, routes,
        state::{Config, now, test_support},
    };

    fn pkce_pair(verifier: &str) -> (String, String) {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        (verifier.to_string(), challenge)
    }

    fn form_body(pairs: &[(&str, &str)]) -> String {
        let mut ser = form_urlencoded::Serializer::new(String::new());
        for (k, v) in pairs {
            ser.append_pair(k, v);
        }
        ser.finish()
    }

    async fn post_form(
        client: &reqwest::Client,
        url: String,
        basic: Option<&str>,
        pairs: &[(&str, &str)],
    ) -> reqwest::Response {
        let mut req = client
            .post(url)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(form_body(pairs));
        if let Some(b) = basic {
            req = req.header(header::AUTHORIZATION, format!("Basic {b}"));
        }
        req.send().await.unwrap()
    }

    fn http_client() -> reqwest::Client {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
    }

    async fn full_state() -> (
        tempfile::TempDir,
        AppState,
        String,
        tokio::task::JoinHandle<()>,
    ) {
        let (dir, mut state, _) = test_support::test_state().await;
        state.config = Arc::new(Config {
            mode: ServerMode::Full,
            ..(*state.config).clone()
        });
        remote_mcp::set_enabled(&state.db, true).await.unwrap();
        let (url, task) = test_support::serve(routes::app(state.clone())).await;
        (dir, state, url, task)
    }

    async fn create_session(state: &AppState, user_id: &str, org_id: &str) -> (String, String) {
        let (cookie, csrf) = auth::create_session(state, user_id, org_id, None, None, false)
            .await
            .unwrap();
        (format!("{}={}", cookie.name(), cookie.value()), csrf)
    }

    fn extract_query_param(location: &str, key: &str) -> Option<String> {
        let q = location.split_once('?')?.1;
        form_urlencoded::parse(q.as_bytes())
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    }

    async fn approve_via_api(
        client: &reqwest::Client,
        base: &str,
        cookie: &str,
        csrf: &str,
        req_id: &str,
        role: &str,
    ) -> reqwest::Response {
        client
            .post(format!("{base}/api/v1/oauth/requests/{req_id}/approve"))
            .header(header::COOKIE, cookie)
            .header(auth::CSRF_HEADER, csrf)
            .json(&json!({ "role": role }))
            .send()
            .await
            .unwrap()
    }

    async fn register_client(
        client: &reqwest::Client,
        base: &str,
        body: serde_json::Value,
    ) -> serde_json::Value {
        let resp = client
            .post(format!("{base}/oauth/register"))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        resp.json().await.unwrap()
    }

    async fn authorize_to_req_id(
        client: &reqwest::Client,
        base: &str,
        client_id: &str,
        redirect_uri: &str,
        challenge: &str,
        scope: &str,
        state_val: &str,
    ) -> String {
        let mut q = form_urlencoded::Serializer::new(String::new());
        q.append_pair("client_id", client_id);
        q.append_pair("redirect_uri", redirect_uri);
        q.append_pair("response_type", "code");
        q.append_pair("code_challenge", challenge);
        q.append_pair("code_challenge_method", "S256");
        q.append_pair("scope", scope);
        q.append_pair("state", state_val);
        let resp = client
            .get(format!("{base}/oauth/authorize?{}", q.finish()))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::SEE_OTHER);
        let loc = resp
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(loc.starts_with("/connect?request="), "got {loc}");
        extract_query_param(loc, "request").unwrap()
    }

    #[tokio::test]
    async fn full_dcr_flow_pkce_replay_refresh_and_revoke() {
        let (_dir, state, base, task) = full_state().await;
        let client = http_client();
        let (cookie, csrf) = create_session(&state, "owner", "org").await;

        // Metadata endpoints advertise canonical base URLs and CORS.
        let prm = client
            .get(format!("{base}/.well-known/oauth-protected-resource"))
            .send()
            .await
            .unwrap();
        assert_eq!(prm.status(), StatusCode::OK);
        assert_eq!(
            prm.headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|v| v.to_str().ok()),
            Some("*")
        );
        let prm_json: serde_json::Value = prm.json().await.unwrap();
        assert_eq!(prm_json["resource"], format!("{base}/mcp"));

        let asm: serde_json::Value = client
            .get(format!("{base}/.well-known/oauth-authorization-server"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(asm["issuer"], base);
        assert_eq!(asm["client_id_metadata_document_supported"], true);
        assert_eq!(asm["authorization_response_iss_parameter_supported"], true);

        // Register a confidential client (omitted auth method defaults to client_secret_basic).
        let reg = register_client(
            &client,
            &base,
            json!({
                "client_name": "Claude Code",
                "redirect_uris": ["http://localhost/callback"],
            }),
        )
        .await;
        let cid = reg["client_id"].as_str().unwrap().to_string();
        let csec = reg["client_secret"].as_str().unwrap().to_string();
        assert_eq!(reg["token_endpoint_auth_method"], "client_secret_basic");
        assert_eq!(reg["client_secret_expires_at"], 0);

        // Loopback port mismatch is allowed per RFC 8252.
        let (verifier, challenge) = pkce_pair("abcdefghijklmnopqrstuvwxyz0123456789-._~ABCD");
        let redirect_uri = "http://localhost:54321/callback";
        let req_id = authorize_to_req_id(
            &client,
            &base,
            &cid,
            redirect_uri,
            &challenge,
            "mcp:read mcp:write",
            "st123",
        )
        .await;

        // API/device tokens cannot read or approve consent requests.
        let dev_get = client
            .get(format!("{base}/api/v1/oauth/requests/{req_id}"))
            .bearer_auth(test_support::TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(dev_get.status(), StatusCode::FORBIDDEN);

        // Browser session can inspect consent request.
        let consent: serde_json::Value = client
            .get(format!("{base}/api/v1/oauth/requests/{req_id}"))
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(consent["client_name"], "Claude Code");
        assert_eq!(consent["client_host"], "localhost");
        assert_eq!(consent["verified"], false);
        assert_eq!(consent["local"], true);
        assert_eq!(consent["suggested_role"], "developer");
        assert_eq!(consent["max_role"], "admin");

        // Owner role cannot be granted.
        let owner_try = approve_via_api(&client, &base, &cookie, &csrf, &req_id, "owner").await;
        assert_eq!(owner_try.status(), StatusCode::FORBIDDEN);

        // Approve as developer.
        let approve_json: serde_json::Value =
            approve_via_api(&client, &base, &cookie, &csrf, &req_id, "developer")
                .await
                .json()
                .await
                .unwrap();
        let redirect_to = approve_json["redirect_to"].as_str().unwrap();
        let code = extract_query_param(redirect_to, "code").unwrap();
        assert_eq!(
            extract_query_param(redirect_to, "state").as_deref(),
            Some("st123")
        );
        assert_eq!(
            extract_query_param(redirect_to, "iss").as_deref(),
            Some(base.as_str())
        );

        // Wrong secret fails with 401 invalid_client.
        let basic_wrong = STANDARD.encode(format!("{cid}:wrong"));
        let bad_auth = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_wrong),
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("code_verifier", &verifier),
            ],
        )
        .await;
        assert_eq!(bad_auth.status(), StatusCode::UNAUTHORIZED);

        // Valid Basic auth exchanges the code.
        let basic_ok = STANDARD.encode(format!("{cid}:{csec}"));
        let tok_resp = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("code_verifier", &verifier),
            ],
        )
        .await;
        assert_eq!(tok_resp.status(), StatusCode::OK);
        let tok: serde_json::Value = tok_resp.json().await.unwrap();
        let access1 = tok["access_token"].as_str().unwrap().to_string();
        let refresh1 = tok["refresh_token"].as_str().unwrap().to_string();
        assert_eq!(tok["scope"], "mcp:read mcp:write");
        assert_eq!(tok["expires_in"], 3600);

        // Access token is refused on REST without internal header, accepted WITH it.
        let me_denied = client
            .get(format!("{base}/api/v1/auth/me"))
            .bearer_auth(&access1)
            .send()
            .await
            .unwrap();
        assert_eq!(me_denied.status(), StatusCode::UNAUTHORIZED);

        let me_ok = client
            .get(format!("{base}/api/v1/auth/me"))
            .bearer_auth(&access1)
            .header(remote_mcp::INTERNAL_HEADER, remote_mcp::internal_secret())
            .send()
            .await
            .unwrap();
        assert_eq!(me_ok.status(), StatusCode::OK);

        // /api/v1/tokens and /devices never list OAuth rows; DELETE /api/v1/tokens/{id} returns 404.
        let conns: Vec<serde_json::Value> = client
            .get(format!("{base}/api/v1/mcp/connections"))
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(conns.len(), 1);
        let conn_id = conns[0]["id"].as_str().unwrap().to_string();

        let tokens_list: Vec<serde_json::Value> = client
            .get(format!("{base}/api/v1/tokens"))
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(tokens_list.is_empty());

        let del_via_tokens = client
            .delete(format!("{base}/api/v1/tokens/{conn_id}"))
            .header(header::COOKIE, &cookie)
            .header(auth::CSRF_HEADER, &csrf)
            .send()
            .await
            .unwrap();
        assert_eq!(del_via_tokens.status(), StatusCode::NOT_FOUND);

        // mcp_principal accepts oauth for matching resource, rejects mismatched resource and device tokens.
        let mut h_oauth = HeaderMap::new();
        h_oauth.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {access1}")).unwrap(),
        );
        assert!(
            auth::mcp_principal(&state, &h_oauth, None, &format!("{base}/mcp"))
                .await
                .is_ok()
        );
        assert!(
            auth::mcp_principal(&state, &h_oauth, None, "https://other.example/mcp")
                .await
                .is_err()
        );

        let mut h_dev = HeaderMap::new();
        h_dev.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", test_support::TOKEN)).unwrap(),
        );
        let dev_err = auth::mcp_principal(&state, &h_dev, None, &format!("{base}/mcp"))
            .await
            .unwrap_err();
        assert!(matches!(dev_err, crate::error::ApiError::Forbidden(_)));

        // Refresh rotation + 60 s grace window.
        let r1 = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh1.as_str()),
                ("scope", "mcp:read"),
            ],
        )
        .await;
        assert_eq!(r1.status(), StatusCode::OK);

        // Too-wide scope on refresh is rejected with invalid_scope.
        let too_wide = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh1.as_str()),
                ("scope", "mcp:admin"),
            ],
        )
        .await;
        assert_eq!(too_wide.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            too_wide.json::<serde_json::Value>().await.unwrap()["error"],
            "invalid_scope"
        );

        // Within 60 s grace window, reusing refresh1 still succeeds.
        let r1_grace = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh1.as_str()),
            ],
        )
        .await;
        assert_eq!(r1_grace.status(), StatusCode::OK);

        // Late reuse (>60 s after rotation) revokes the whole connection.
        let old_ts = ts(time::OffsetDateTime::now_utc() - time::Duration::seconds(120));
        sqlx::query("UPDATE oauth_tokens SET used_at = ? WHERE token_hash = ?")
            .bind(&old_ts)
            .bind(crypto::hash_token(&refresh1))
            .execute(&state.db)
            .await
            .unwrap();
        let r1_late = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh1.as_str()),
            ],
        )
        .await;
        assert_eq!(r1_late.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            r1_late.json::<serde_json::Value>().await.unwrap()["error"],
            "invalid_grant"
        );
        let remaining: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM api_tokens WHERE kind = 'oauth'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(remaining, 0);

        // Code replay revokes the connection it produced.
        let (v2, c2) = pkce_pair("0123456789abcdefghijklmnopqrstuvwxyz-._~WXYZ");
        let req2 =
            authorize_to_req_id(&client, &base, &cid, redirect_uri, &c2, "mcp:read", "s2").await;
        let red2 = approve_via_api(&client, &base, &cookie, &csrf, &req2, "viewer")
            .await
            .json::<serde_json::Value>()
            .await
            .unwrap();
        let code2 = extract_query_param(red2["redirect_to"].as_str().unwrap(), "code").unwrap();
        let t2 = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "authorization_code"),
                ("code", &code2),
                ("redirect_uri", redirect_uri),
                ("code_verifier", &v2),
            ],
        )
        .await;
        assert_eq!(t2.status(), StatusCode::OK);
        let replay = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "authorization_code"),
                ("code", &code2),
                ("redirect_uri", redirect_uri),
                ("code_verifier", &v2),
            ],
        )
        .await;
        assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
        let after_replay: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM api_tokens WHERE kind = 'oauth'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(after_replay, 0);

        // PKCE failure consumes the code and returns invalid_grant.
        let (_v3, c3) = pkce_pair("ZZZZZZZZZZ0123456789abcdefghijklmnopqrstuvwxyz");
        let req3 =
            authorize_to_req_id(&client, &base, &cid, redirect_uri, &c3, "mcp:read", "s3").await;
        let red3 = approve_via_api(&client, &base, &cookie, &csrf, &req3, "viewer")
            .await
            .json::<serde_json::Value>()
            .await
            .unwrap();
        let code3 = extract_query_param(red3["redirect_to"].as_str().unwrap(), "code").unwrap();
        let bad_pkce = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "authorization_code"),
                ("code", &code3),
                ("redirect_uri", redirect_uri),
                (
                    "code_verifier",
                    "WRONG_VERIFIER_0123456789abcdefghijklmnopqrstuvwxyz",
                ),
            ],
        )
        .await;
        assert_eq!(bad_pkce.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            bad_pkce.json::<serde_json::Value>().await.unwrap()["error"],
            "invalid_grant"
        );

        // Revoke endpoint deletes connection and returns 200 even for unknown tokens.
        let (v4, c4) = pkce_pair("YYYYYYYYYY0123456789abcdefghijklmnopqrstuvwxyz");
        let req4 =
            authorize_to_req_id(&client, &base, &cid, redirect_uri, &c4, "mcp:read", "s4").await;
        let red4 = approve_via_api(&client, &base, &cookie, &csrf, &req4, "viewer")
            .await
            .json::<serde_json::Value>()
            .await
            .unwrap();
        let code4 = extract_query_param(red4["redirect_to"].as_str().unwrap(), "code").unwrap();
        let t4: serde_json::Value = post_form(
            &client,
            format!("{base}/oauth/token"),
            Some(&basic_ok),
            &[
                ("grant_type", "authorization_code"),
                ("code", &code4),
                ("redirect_uri", redirect_uri),
                ("code_verifier", &v4),
            ],
        )
        .await
        .json()
        .await
        .unwrap();
        let rev = post_form(
            &client,
            format!("{base}/oauth/revoke"),
            Some(&basic_ok),
            &[("token", t4["access_token"].as_str().unwrap())],
        )
        .await;
        assert_eq!(rev.status(), StatusCode::OK);
        let after_rev: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM api_tokens WHERE kind = 'oauth'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(after_rev, 0);

        let rev_unknown = post_form(
            &client,
            format!("{base}/oauth/revoke"),
            Some(&basic_ok),
            &[("token", "hoplet_does_not_exist")],
        )
        .await;
        assert_eq!(rev_unknown.status(), StatusCode::OK);

        task.abort();
    }

    #[tokio::test]
    async fn cimd_client_and_resource_mismatch_and_role_demotion_and_member_removal() {
        let (_dir, state, base, task) = full_state().await;
        let client = http_client();

        // Add a second member (developer) so we can test demotion and removal.
        sqlx::query(
            "INSERT INTO users (id, email, name, password_hash) VALUES ('dev', 'dev@example.test', 'Dev', 'unused')",
        )
        .execute(&state.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO memberships (org_id, user_id, role) VALUES ('org', 'dev', 'developer')",
        )
        .execute(&state.db)
        .await
        .unwrap();
        let (dev_cookie, dev_csrf) = create_session(&state, "dev", "org").await;

        // Insert a cached CIMD client directly into oauth_clients.
        let cimd_id = "https://claude.ai/oauth/mcp-oauth-client-metadata";
        let cimd_redirect = "https://claude.ai/api/mcp/auth_callback";
        let future = ts(time::OffsetDateTime::now_utc() + time::Duration::hours(2));
        sqlx::query(
            "INSERT INTO oauth_clients (client_id, source, name, redirect_uris, auth_method, metadata_expires_at, created_at)
             VALUES (?, 'metadata', 'Claude', ?, 'none', ?, ?)",
        )
        .bind(cimd_id)
        .bind(serde_json::to_string(&vec![cimd_redirect]).unwrap())
        .bind(&future)
        .bind(now())
        .execute(&state.db)
        .await
        .unwrap();

        // Resource mismatch redirects with invalid_target.
        let (verifier, challenge) = pkce_pair("MMMMMMMMMM0123456789abcdefghijklmnopqrstuvwxyz");
        let mut q_bad = form_urlencoded::Serializer::new(String::new());
        q_bad.append_pair("client_id", cimd_id);
        q_bad.append_pair("redirect_uri", cimd_redirect);
        q_bad.append_pair("response_type", "code");
        q_bad.append_pair("code_challenge", &challenge);
        q_bad.append_pair("code_challenge_method", "S256");
        q_bad.append_pair("resource", "https://evil.example/mcp");
        q_bad.append_pair("state", "rs1");
        let res_bad = client
            .get(format!("{base}/oauth/authorize?{}", q_bad.finish()))
            .send()
            .await
            .unwrap();
        assert_eq!(res_bad.status(), StatusCode::SEE_OTHER);
        let loc = res_bad
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap();
        assert_eq!(
            extract_query_param(loc, "error").as_deref(),
            Some("invalid_target")
        );

        // Valid CIMD authorize shows verified=true and caps max_role to caller's role (developer).
        let req_id = authorize_to_req_id(
            &client,
            &base,
            cimd_id,
            cimd_redirect,
            &challenge,
            "mcp:read mcp:admin",
            "cs1",
        )
        .await;
        let consent: serde_json::Value = client
            .get(format!("{base}/api/v1/oauth/requests/{req_id}"))
            .header(header::COOKIE, &dev_cookie)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(consent["verified"], true);
        assert_eq!(consent["local"], false);
        assert_eq!(consent["client_host"], "claude.ai");
        assert_eq!(consent["suggested_role"], "developer");
        assert_eq!(consent["max_role"], "developer");

        // Developer cannot approve as admin.
        let too_high =
            approve_via_api(&client, &base, &dev_cookie, &dev_csrf, &req_id, "admin").await;
        assert_eq!(too_high.status(), StatusCode::FORBIDDEN);

        let approve_json: serde_json::Value =
            approve_via_api(&client, &base, &dev_cookie, &dev_csrf, &req_id, "developer")
                .await
                .json()
                .await
                .unwrap();
        let code =
            extract_query_param(approve_json["redirect_to"].as_str().unwrap(), "code").unwrap();

        let tok: serde_json::Value = post_form(
            &client,
            format!("{base}/oauth/token"),
            None,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", cimd_id),
                ("code", &code),
                ("redirect_uri", cimd_redirect),
                ("code_verifier", &verifier),
            ],
        )
        .await
        .json()
        .await
        .unwrap();
        let access = tok["access_token"].as_str().unwrap();

        // Demote member to viewer → effective role immediately becomes viewer.
        sqlx::query(
            "UPDATE memberships SET role = 'viewer' WHERE org_id = 'org' AND user_id = 'dev'",
        )
        .execute(&state.db)
        .await
        .unwrap();
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {access}")).unwrap(),
        );
        let principal = auth::mcp_principal(&state, &h, None, &format!("{base}/mcp"))
            .await
            .unwrap();
        assert_eq!(principal.role, Role::Viewer);

        // Removing membership kills the connection immediately.
        sqlx::query("DELETE FROM memberships WHERE org_id = 'org' AND user_id = 'dev'")
            .execute(&state.db)
            .await
            .unwrap();
        assert!(
            auth::mcp_principal(&state, &h, None, &format!("{base}/mcp"))
                .await
                .is_err()
        );

        task.abort();
    }

    #[tokio::test]
    async fn disabled_headless_and_forged_headers_behavior() {
        // Disabled returns 404 everywhere.
        let (_dir, mut state, _) = test_support::test_state().await;
        state.config = Arc::new(Config {
            mode: ServerMode::Full,
            ..(*state.config).clone()
        });
        let (base, task) = test_support::serve(routes::app(state.clone())).await;
        let client = http_client();
        for p in [
            "/.well-known/oauth-protected-resource",
            "/.well-known/oauth-authorization-server",
            "/oauth/authorize",
        ] {
            let resp = client.get(format!("{base}{p}")).send().await.unwrap();
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{p}");
        }
        task.abort();

        // Headless returns 404 even when enabled.
        let (_dir2, hstate, _) = test_support::test_state().await;
        remote_mcp::set_enabled(&hstate.db, true).await.unwrap();
        let (hbase, htask) = test_support::serve(routes::app(hstate.clone())).await;
        let resp = client
            .get(format!("{hbase}/.well-known/oauth-authorization-server"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        htask.abort();

        // Forged Host / X-Forwarded headers never change the issuer.
        let (_dir3, mut fstate, _) = test_support::test_state().await;
        fstate.config = Arc::new(Config {
            mode: ServerMode::Full,
            ..(*fstate.config).clone()
        });
        remote_mcp::set_enabled(&fstate.db, true).await.unwrap();
        proxy::store_dashboard_domain(&fstate.db, Some("hoplet.example.com"), TlsMode::Auto)
            .await
            .unwrap();
        let (fbase, ftask) = test_support::serve(routes::app(fstate.clone())).await;
        let resp: serde_json::Value = client
            .get(format!("{fbase}/.well-known/oauth-authorization-server"))
            .header(header::HOST, "evil.example.com")
            .header("x-forwarded-host", "evil.example.com")
            .header("x-forwarded-for", "203.0.113.5")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resp["issuer"], "https://hoplet.example.com");
        ftask.abort();
    }

    #[tokio::test]
    async fn status_issue_priority_and_pruning() {
        let (_dir, mut state, _) = test_support::test_state().await;
        state.config = Arc::new(Config {
            mode: ServerMode::Headless,
            ..(*state.config).clone()
        });
        state.access.set(Access::Public);

        let st = remote_mcp::status(&state).await.unwrap();
        assert_eq!(st.issue, Some(RemoteMcpIssue::NoDomain));
        assert!(st.url.is_none());

        proxy::store_dashboard_domain(&state.db, Some("hoplet.example.com"), TlsMode::Off)
            .await
            .unwrap();
        let st = remote_mcp::status(&state).await.unwrap();
        assert_eq!(st.issue, Some(RemoteMcpIssue::NoHttps));
        assert!(st.url.is_none());

        proxy::store_dashboard_domain(&state.db, Some("hoplet.example.com"), TlsMode::Internal)
            .await
            .unwrap();
        state.access.set(Access::Lan);
        let st = remote_mcp::status(&state).await.unwrap();
        assert_eq!(st.issue, Some(RemoteMcpIssue::NotPublic));
        assert_eq!(st.url.as_deref(), Some("https://hoplet.example.com/mcp"));

        state.access.set(Access::Public);
        let st = remote_mcp::status(&state).await.unwrap();
        assert_eq!(st.issue, Some(RemoteMcpIssue::PrivateCertificate));

        proxy::store_dashboard_domain(&state.db, Some("hoplet.example.com"), TlsMode::Auto)
            .await
            .unwrap();
        let st = remote_mcp::status(&state).await.unwrap();
        assert_eq!(st.issue, Some(RemoteMcpIssue::Headless));

        state.config = Arc::new(Config {
            mode: ServerMode::Full,
            ..(*state.config).clone()
        });
        let st = remote_mcp::status(&state).await.unwrap();
        assert_eq!(st.issue, None);

        // Verify prune_expired cleans dead oauth rows while keeping recently rotated refresh tokens.
        let past = ts(time::OffsetDateTime::now_utc() - time::Duration::hours(2));
        let recent = ts(time::OffsetDateTime::now_utc() - time::Duration::minutes(5));
        sqlx::query(
            "INSERT INTO oauth_clients (client_id, source, name, redirect_uris, auth_method, created_at)
             VALUES ('c1', 'dynamic', 'Test', '[\"https://example.com/cb\"]', 'none', ?)",
        )
        .bind(&past)
        .execute(&state.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind, created_at)
             VALUES ('dead', 'org', 'owner', 'Dead', 'oauth:dead', 'hoplet_mcp', 'viewer', 'oauth', ?),
                    ('alive', 'org', 'owner', 'Alive', 'oauth:alive', 'hoplet_mcp', 'viewer', 'oauth', ?)",
        )
        .bind(&past)
        .bind(&past)
        .execute(&state.db)
        .await
        .unwrap();
        let future = ts(time::OffsetDateTime::now_utc() + time::Duration::days(10));
        sqlx::query(
            "INSERT INTO oauth_tokens (token_hash, token_id, kind, expires_at, used_at, created_at)
             VALUES ('dead_tok', 'dead', 'access', ?, NULL, ?),
                    ('recent_used', 'alive', 'refresh', ?, ?, ?),
                    ('live_refresh', 'alive', 'refresh', ?, NULL, ?)",
        )
        .bind(&past)
        .bind(&past)
        .bind(&past)
        .bind(&recent)
        .bind(&past)
        .bind(&future)
        .bind(&past)
        .execute(&state.db)
        .await
        .unwrap();

        auth::prune_expired(&state.db).await;

        let dead_exists: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM api_tokens WHERE id = 'dead'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(dead_exists, 0);
        let recent_kept: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM oauth_tokens WHERE token_hash = 'recent_used'",
        )
        .fetch_one(&state.db)
        .await
        .unwrap();
        assert_eq!(recent_kept, 1);
    }
}
