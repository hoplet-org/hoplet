//! The reverse proxy boundary.
//!
//! Hoplet owns the proxy's whole configuration: every change rebuilds it from
//! the database and loads it in one request, so the proxy can never drift
//! from what the dashboard shows. Caddy applies a load without dropping
//! connections.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result};
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream};
use hoplet_api::{Access, DashboardDomain, StaticRedirect, TlsMode};
use serde_json::{Value, json};
use sqlx::Row;

use crate::{access, machines::edge, state::AppState};

/// Returned when Caddy's admin API explicitly rejects a `/load` payload with a non-2xx HTTP status.
#[derive(Debug)]
pub struct ProxyRejected {
    pub status: u16,
    pub message: String,
}

impl std::fmt::Display for ProxyRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the proxy rejected the configuration ({}): {}",
            self.status, self.message
        )
    }
}

impl std::error::Error for ProxyRejected {}

/// Where Caddy routes traffic for one hostname.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteTarget {
    /// Standard reverse proxy to a running container's loopback port (`127.0.0.1:<port>`).
    Upstream(u16),
    /// Reverse proxy to an explicit `host:port` dial address (e.g. Compose service loopback or bridge IP).
    UpstreamAddr(String),
    /// A `host:port` upstream of a running sleep-enabled server. Only these
    /// requests reach the idle tracker's access log.
    TrackedUpstream(String),
    /// Static site served directly by Caddy (`0 MB` idle RAM, no container).
    StaticSite {
        root: PathBuf,
        spa: bool,
        headers: BTreeMap<String, BTreeMap<String, String>>,
        redirects: Vec<StaticRedirect>,
    },
    /// Sleeping app routed to hoplet-server's single-flight wake activator (`/__hoplet/wake/<app_id>`).
    WakeActivator {
        app_id: String,
        activator_port: u16,
        container_port: Option<u16>,
    },
    /// A release on a remote machine, through its gateway over mutual TLS.
    Gateway(Box<edge::Upstream>),
    TrackedGateway(Box<edge::Upstream>),
    /// Hoplet's own dashboard/API upstream (strips internal wake headers from external clients).
    Dashboard(u16),
}

/// One hostname (and optional path prefix) routed to an app container, compose service, static release, or wake activator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub host: String,
    pub tls: TlsMode,
    /// Loopback port of the app's live container (used when `target` is `Upstream`).
    pub upstream_port: u16,
    pub access: Access,
    /// A listener port of its own; None uses the standard ports.
    pub port: Option<u16>,
    /// URL path prefix (default `"/"`, e.g. `"/api"`).
    pub path: String,
    /// Strip the matched `path` prefix before forwarding to the upstream.
    pub strip_path: bool,
    /// Optional internal path prefix prepended when forwarding upstream.
    pub internal_path: Option<String>,
    /// Optional rich target (defaults to `Upstream(upstream_port)` when `None`).
    pub target: Option<RouteTarget>,
    /// Use Caddy's on-demand certificate issuance for an auto-TLS preview hostname.
    pub on_demand_tls: bool,
}

#[async_trait]
pub trait Proxy: Send + Sync {
    /// Only a proxy with a reversible, whole-config load can participate.
    async fn snapshot(&self) -> Result<Value> {
        anyhow::bail!("proxy snapshot unavailable")
    }

    async fn restore(&self, _config: &Value) -> Result<()> {
        anyhow::bail!("proxy restore unavailable")
    }

    /// Whether the proxy answers on its admin endpoint.
    async fn ready(&self) -> bool;

    /// Replace the proxy's routes with exactly `routes`, plus the
    /// dashboard on `dashboard` (or on every address over plain HTTP).
    async fn apply(
        &self,
        routes: &[Route],
        dashboard: Option<&DashboardDomain>,
        blocked_cidrs: &[String],
    ) -> Result<()>;
    /// The proxy's own (HTTP, HTTPS) ports, which domains may not claim.
    fn ports(&self) -> (u16, u16);
    fn local_upstreams(&self) -> bool {
        false
    }
    /// The proxy's admin API port, if known, which domains may not claim.
    fn admin_port(&self) -> Option<u16> {
        None
    }
}

#[derive(Debug, Clone)]
pub struct CaddyOptions {
    /// Admin endpoint, e.g. `http://127.0.0.1:2019`.
    pub admin: url::Url,
    pub http_port: u16,
    pub https_port: u16,
    /// Loopback port Hoplet itself listens on, so the proxy can serve the
    /// dashboard. None leaves the dashboard off the proxy.
    pub dashboard_port: Option<u16>,
    /// Current dashboard access mode; when `Access::Local`, Caddy publishes no
    /// route for the Hoplet API/dashboard while keeping app domains intact.
    pub dashboard_access: Option<access::DashboardAccess>,
    /// Loopback port Hoplet's API listens on for internal `/api/v1/internal/tls/ask`
    /// and `/__hoplet/wake/{app_id}` callbacks.
    pub internal_port: Option<u16>,
    /// Optional loopback TCP address for Caddy JSON access logs (scale-to-zero idle tracker).
    pub access_log_addr: Option<std::net::SocketAddr>,
    /// Per-boot secret injected by Caddy on `/__hoplet/wake/*` routes so Hoplet verifies local wake calls.
    pub wake_secret: Option<String>,
}

pub struct CaddyProxy {
    opts: CaddyOptions,
    http: reqwest::Client,
}

impl CaddyProxy {
    pub fn new(opts: CaddyOptions) -> Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(2))
            .build()
            .context("building proxy client")?;
        Ok(Self { opts, http })
    }

    fn endpoint(&self, path: &str) -> Result<url::Url> {
        self.opts
            .admin
            .join(path)
            .context("building proxy admin URL")
    }
}

#[async_trait]
impl Proxy for CaddyProxy {
    async fn snapshot(&self) -> Result<Value> {
        let config: Value = self
            .http
            .get(self.endpoint("/config/")?)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        anyhow::ensure!(
            config.is_object(),
            "start Caddy with an explicit baseline configuration"
        );
        Ok(config)
    }

    async fn restore(&self, config: &Value) -> Result<()> {
        let response = self
            .http
            .post(self.endpoint("/load")?)
            .json(config)
            .send()
            .await?;
        anyhow::ensure!(response.status().is_success(), "proxy refused rollback");
        Ok(())
    }

    fn ports(&self) -> (u16, u16) {
        (self.opts.http_port, self.opts.https_port)
    }

    fn local_upstreams(&self) -> bool {
        matches!(
            self.opts.admin.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]")
        )
    }

    fn admin_port(&self) -> Option<u16> {
        self.opts.admin.port_or_known_default().or(Some(2019))
    }

    async fn ready(&self) -> bool {
        let Ok(url) = self.endpoint("/config/") else {
            return false;
        };
        matches!(self.http.get(url).send().await, Ok(r) if r.status().is_success())
    }

    async fn apply(
        &self,
        routes: &[Route],
        dashboard: Option<&DashboardDomain>,
        blocked_cidrs: &[String],
    ) -> Result<()> {
        let config = caddy_config_with_blocked(&self.opts, routes, dashboard, blocked_cidrs);
        let res = self
            .http
            .post(self.endpoint("/load")?)
            .json(&config)
            .send()
            .await
            .context("the proxy admin endpoint is not reachable")?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            let body = res.text().await.unwrap_or_default();
            return Err(ProxyRejected {
                status,
                message: body.trim().to_owned(),
            }
            .into());
        }
        Ok(())
    }
}

/// The complete Caddy configuration for `routes`.
///
/// Each listener port gets one server. HTTPS hosts (`auto`, `internal`,
/// `tailscale`) on the standard ports share `hoplet_https`; plain hosts (`off`)
/// share `hoplet_http`; a domain with a port of its own gets `hoplet_port_<n>`.
/// Caddy adds its own HTTP-to-HTTPS redirects for the standard HTTPS hosts.
///
/// A LAN or tailnet domain matches on the connecting address as well, and
/// anyone else gets a 403 for that name instead of falling through.
///
/// The dashboard is served on its own domain when one is set. Otherwise it
/// answers on the HTTP port for any name no app has claimed, so a fresh
/// server is reachable at `http://<its address>`. Hoplet enforces its own
/// dashboard access rules, so its route never filters by address.
#[cfg(test)]
pub fn caddy_config(
    opts: &CaddyOptions,
    routes: &[Route],
    dashboard: Option<&DashboardDomain>,
) -> Value {
    caddy_config_with_blocked(opts, routes, dashboard, &[])
}

pub fn caddy_config_with_blocked(
    opts: &CaddyOptions,
    routes: &[Route],
    dashboard: Option<&DashboardDomain>,
    blocked_cidrs: &[String],
) -> Value {
    let mut all: Vec<Route> = routes.to_vec();
    let mut fallback = None;
    let is_local_only = opts
        .dashboard_access
        .as_ref()
        .is_some_and(|a| a.get() == Access::Local);
    if !is_local_only && let Some(port) = opts.dashboard_port {
        match dashboard {
            Some(d) => all.push(Route {
                host: d.host.clone(),
                tls: d.tls_mode,
                upstream_port: port,
                access: Access::Public,
                port: None,
                path: "/".into(),
                strip_path: false,
                internal_path: None,
                target: Some(RouteTarget::Dashboard(port)),
                on_demand_tls: false,
            }),
            None => fallback = Some(port),
        }
    }
    // Sort more specific (longer) paths BEFORE root `/` on the same host so Caddy
    // evaluates e.g. `/api/v2` -> `/api` -> `/` in the right order.
    all.sort_by(|a, b| {
        let a_root = a.path.is_empty() || a.path == "/";
        let b_root = b.path.is_empty() || b.path == "/";
        a.host
            .cmp(&b.host)
            .then_with(|| a_root.cmp(&b_root))
            .then_with(|| b.path.len().cmp(&a.path.len()))
            .then_with(|| a.path.cmp(&b.path))
    });
    let routes = all.as_slice();
    let mut servers: BTreeMap<String, (u16, bool, Vec<(bool, Value)>)> = BTreeMap::new();
    for r in routes {
        let secure = r.tls != TlsMode::Off;
        let (name, port) = match r.port {
            Some(p) => (format!("hoplet_port_{p}"), p),
            None if secure => ("hoplet_https".to_owned(), opts.https_port),
            None => ("hoplet_http".to_owned(), opts.http_port),
        };
        let entry = servers.entry(name).or_insert((port, secure, Vec::new()));
        let handle = build_route_handlers(r, opts);
        let tracked = matches!(
            r.target,
            Some(RouteTarget::TrackedUpstream(_) | RouteTarget::TrackedGateway(_))
        );
        let path_patterns = path_matchers(&r.path);
        let ranges = access::ranges(r.access);
        if ranges.is_empty() {
            let mut m = json!({ "host": [r.host] });
            if let Some(pats) = &path_patterns {
                m["path"] = json!(pats);
            }
            entry.2.push((
                tracked,
                json!({
                    "match": [m],
                    "handle": handle,
                    "terminal": true,
                }),
            ));
        } else {
            let mut allow_match = json!({
                "host": [r.host],
                "remote_ip": { "ranges": ranges },
            });
            if let Some(pats) = &path_patterns {
                allow_match["path"] = json!(pats);
            }
            // Container engine bridge subnets fall inside RFC1918 (172.16/12,
            // 10/8); exclude them so a compromised container cannot reach
            // LAN/tailnet-only apps on another project through host Caddy.
            if !blocked_cidrs.is_empty() {
                allow_match["not"] = json!([{ "remote_ip": { "ranges": blocked_cidrs } }]);
            }
            entry.2.push((
                tracked,
                json!({
                    "match": [allow_match],
                    "handle": handle,
                    "terminal": true,
                }),
            ));
            let mut deny_match = json!({ "host": [r.host] });
            if let Some(pats) = &path_patterns {
                deny_match["path"] = json!(pats);
            }
            entry.2.push((
                false,
                json!({
                    "match": [deny_match],
                    "handle": [{
                        "handler": "static_response",
                        "status_code": 403,
                        "body": "This address is not allowed to reach this app.\n",
                        "close": true,
                    }],
                    "terminal": true,
                }),
            ));
        }
    }
    if let Some(port) = fallback {
        // Names served over HTTPS keep Caddy's redirect to HTTPS, so the
        // catch-all leaves them alone.
        let mut secure: Vec<&str> = routes
            .iter()
            .filter(|r| r.port.is_none() && r.tls != TlsMode::Off)
            .map(|r| r.host.as_str())
            .collect();
        secure.sort_unstable();
        secure.dedup();
        let mut route = json!({
            "handle": [{
                "handler": "reverse_proxy",
                "upstreams": [{ "dial": format!("127.0.0.1:{port}") }],
                "headers": {
                    "request": {
                        "delete": ["X-Hoplet-Wake-Secret", "X-Hoplet-Container-Port"],
                    }
                }
            }],
            "terminal": true,
        });
        if !secure.is_empty() {
            route["match"] = json!([{ "not": [{ "host": secure }] }]);
        }
        servers
            .entry("hoplet_http".to_owned())
            .or_insert((opts.http_port, false, Vec::new()))
            .2
            .push((false, route));
    }
    let mut any_tracked = false;
    let servers: serde_json::Map<String, Value> = servers
        .into_iter()
        .map(|(name, (port, secure, routes))| {
            let log = opts.access_log_addr.is_some() && routes.iter().any(|(tracked, _)| *tracked);
            any_tracked |= log;
            let routes: Vec<Value> = routes
                .into_iter()
                .map(|(tracked, mut route)| {
                    if log
                        && !tracked
                        && let Some(handle) = route["handle"].as_array_mut()
                    {
                        handle.insert(0, json!({ "handler": "vars", "log_skip": true }));
                    }
                    route
                })
                .collect();
            let mut server = json!({ "listen": [format!(":{port}")], "routes": routes });
            if log {
                server["logs"] = json!({ "default_logger_name": "hoplet_access" });
            }
            // A plain server on a port other than the HTTP port would
            // otherwise be given certificates.
            if !secure && port != opts.http_port {
                server["automatic_https"] = json!({ "disable": true });
            }
            (name, server)
        })
        .collect();

    let hosts = |mode: TlsMode| -> Vec<&str> {
        let mut h: Vec<&str> = routes
            .iter()
            .filter(|r| r.tls == mode && !r.on_demand_tls)
            .map(|r| r.host.as_str())
            .collect();
        h.sort_unstable();
        h.dedup();
        h
    };
    let mut policies = Vec::new();
    let internal = hosts(TlsMode::Internal);
    if !internal.is_empty() {
        policies.push(json!({ "subjects": internal, "issuers": [{ "module": "internal" }] }));
    }
    let tailscale = hosts(TlsMode::Tailscale);
    if !tailscale.is_empty() {
        policies.push(json!({
            "subjects": tailscale,
            "get_certificate": [{ "via": "tailscale" }],
        }));
    }
    let on_demand_hosts: Vec<&str> = routes
        .iter()
        .filter(|r| r.on_demand_tls && r.tls == TlsMode::Auto)
        .map(|r| r.host.as_str())
        .collect();
    if !on_demand_hosts.is_empty() {
        policies.push(json!({
            "subjects": on_demand_hosts,
            "on_demand": true,
        }));
    }

    let mut apps = serde_json::Map::new();
    apps.insert(
        "http".into(),
        json!({ "http_port": opts.http_port, "https_port": opts.https_port, "servers": servers }),
    );
    if !policies.is_empty() {
        let mut automation = json!({ "policies": policies });
        if !on_demand_hosts.is_empty()
            && let Some(ask_port) = opts.internal_port.or(opts.dashboard_port)
        {
            automation["on_demand"] = json!({
                "permission": {
                    "module": "http",
                    "endpoint": format!("http://127.0.0.1:{ask_port}/api/v1/internal/tls/ask"),
                }
            });
        }
        apps.insert("tls".into(), json!({ "automation": automation }));
    }

    // Loading a config replaces the admin settings too, so restate the
    // address Hoplet reaches the proxy on or the next load would lose it.
    let admin_listen = format!(
        "{}:{}",
        opts.admin.host_str().unwrap_or("127.0.0.1"),
        opts.admin.port_or_known_default().unwrap_or(2019)
    );
    let mut root = json!({ "admin": { "listen": admin_listen }, "apps": apps });
    if let Some(addr) = opts.access_log_addr
        && any_tracked
    {
        root["logging"] = json!({
            "logs": {
                "hoplet_access": {
                    "writer": {
                        "output": "net",
                        "address": format!("tcp/{addr}"),
                        "soft_start": true,
                    },
                    "encoder": { "format": "json" },
                    "include": ["http.log.access"],
                }
            }
        });
    }
    root
}

fn path_matchers(path: &str) -> Option<Vec<String>> {
    let p = path.trim().trim_end_matches('/');
    if p.is_empty() || p == "/" {
        return None;
    }
    Some(vec![p.to_string(), format!("{p}/*")])
}

fn prepend_path_rewrites(r: &Route, mut handlers: Vec<Value>) -> Value {
    let mut prefix_handlers = Vec::new();
    let p = r.path.trim().trim_end_matches('/');
    if r.strip_path && !p.is_empty() && p != "/" {
        prefix_handlers.push(json!({
            "handler": "rewrite",
            "strip_path_prefix": p,
        }));
    }
    if let Some(internal) = r
        .internal_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "/")
    {
        let clean = internal.trim_end_matches('/');
        prefix_handlers.push(json!({
            "handler": "rewrite",
            "uri": format!("{clean}{{http.request.uri}}"),
        }));
    }
    prefix_handlers.append(&mut handlers);
    Value::Array(prefix_handlers)
}

fn build_route_handlers(r: &Route, opts: &CaddyOptions) -> Value {
    match r.target.as_ref() {
        Some(RouteTarget::StaticSite {
            root,
            spa,
            headers,
            redirects,
        }) => {
            let root_str = root.display().to_string();
            let mut subroutes: Vec<Value> = Vec::new();
            for redir in redirects {
                subroutes.push(json!({
                    "match": [{ "path": [redir.from] }],
                    "handle": [{
                        "handler": "static_response",
                        "status_code": redir.status,
                        "headers": { "Location": [redir.to] },
                    }],
                    "terminal": true,
                }));
            }
            // Immutable caching for hashed bundles.
            subroutes.push(json!({
                "match": [{ "path": ["/assets/*", "/_next/static/*"] }],
                "handle": [{
                    "handler": "headers",
                    "response": { "set": { "Cache-Control": ["public, max-age=31536000, immutable"] } }
                }],
            }));
            // No-cache for HTML documents.
            subroutes.push(json!({
                "match": [{ "path": ["*.html", "/"] }],
                "handle": [{
                    "handler": "headers",
                    "response": { "set": { "Cache-Control": ["no-cache"] } }
                }],
            }));
            // Custom user headers from hoplet.toml.
            for (path_pat, hmap) in headers {
                let mut set_map = serde_json::Map::new();
                for (k, v) in hmap {
                    set_map.insert(k.clone(), json!([v]));
                }
                subroutes.push(json!({
                    "match": [{ "path": [path_pat] }],
                    "handle": [{
                        "handler": "headers",
                        "response": { "set": set_map }
                    }],
                }));
            }
            if *spa {
                subroutes.push(json!({
                    "match": [{
                        "file": {
                            "root": root_str,
                            "try_files": ["{http.request.uri.path}", "{http.request.uri.path}/", "/index.html"]
                        }
                    }],
                    "handle": [{
                        "handler": "rewrite",
                        "uri": "{http.matchers.file.relative}"
                    }],
                }));
            }
            subroutes.push(json!({
                "handle": [{
                    "handler": "file_server",
                    "root": root_str,
                    "precompressed": { "zstd": {}, "br": {}, "gzip": {} }
                }]
            }));
            prepend_path_rewrites(
                r,
                vec![json!({
                    "handler": "subroute",
                    "routes": subroutes,
                })],
            )
        }
        Some(RouteTarget::WakeActivator {
            app_id,
            activator_port,
            container_port,
        }) => {
            let mut set_headers = serde_json::Map::new();
            if let Some(secret) = opts.wake_secret.as_deref() {
                set_headers.insert("X-Hoplet-Wake-Secret".into(), json!([secret]));
            }
            if let Some(cport) = container_port {
                set_headers.insert("X-Hoplet-Container-Port".into(), json!([cport.to_string()]));
            }
            let mut proxy_handler = json!({
                "handler": "reverse_proxy",
                "upstreams": [{ "dial": format!("127.0.0.1:{activator_port}") }],
            });
            if !set_headers.is_empty() {
                proxy_handler["headers"] = json!({
                    "request": { "set": set_headers }
                });
            }
            prepend_path_rewrites(
                r,
                vec![
                    json!({
                        "handler": "rewrite",
                        "uri": format!("/__hoplet/wake/{app_id}{{http.request.uri}}"),
                    }),
                    proxy_handler,
                ],
            )
        }
        Some(RouteTarget::Dashboard(port)) => Value::Array(vec![json!({
            "handler": "reverse_proxy",
            "upstreams": [{ "dial": format!("127.0.0.1:{port}") }],
            "headers": {
                "request": {
                    "delete": ["X-Hoplet-Wake-Secret", "X-Hoplet-Container-Port"],
                }
            }
        })]),
        Some(RouteTarget::Gateway(g) | RouteTarget::TrackedGateway(g)) => prepend_path_rewrites(
            r,
            vec![json!({
                "handler": "reverse_proxy",
                "upstreams": [{ "dial": g.address.to_string() }],
                // Caddy would otherwise send the gateway address as Host.
                "headers": { "request": { "set": { "Host": ["{http.request.hostport}"] } } },
                "transport": {
                    "protocol": "http",
                    "versions": ["1.1"],
                    "tls": {
                        "server_name": g.server_name,
                        "ca": { "provider": "inline", "trusted_ca_certs": [STANDARD.encode(&g.trusted)] },
                        "client_certificate_file": g.client_certificate,
                        "client_certificate_key_file": g.client_key,
                    },
                },
            })],
        ),
        Some(RouteTarget::UpstreamAddr(addr) | RouteTarget::TrackedUpstream(addr)) => {
            prepend_path_rewrites(
                r,
                vec![json!({
                    "handler": "reverse_proxy",
                    "upstreams": [{ "dial": addr }],
                })],
            )
        }
        Some(RouteTarget::Upstream(p)) => prepend_path_rewrites(
            r,
            vec![json!({
                "handler": "reverse_proxy",
                "upstreams": [{ "dial": format!("127.0.0.1:{p}") }],
            })],
        ),
        None => prepend_path_rewrites(
            r,
            vec![json!({
                "handler": "reverse_proxy",
                "upstreams": [{ "dial": format!("127.0.0.1:{}", r.upstream_port) }],
            })],
        ),
    }
}

/// The dashboard's own hostname, if the owner has set one.
pub async fn dashboard_domain(db: &sqlx::SqlitePool) -> sqlx::Result<Option<DashboardDomain>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, value FROM settings WHERE key IN ('dashboard_domain', 'dashboard_tls')",
    )
    .fetch_all(db)
    .await?;
    let get = |k: &str| {
        rows.iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.as_str())
    };
    Ok(get("dashboard_domain").map(|host| DashboardDomain {
        host: host.to_owned(),
        tls_mode: parse_tls(get("dashboard_tls").unwrap_or("auto")),
    }))
}

/// Sets (or with None, clears) the dashboard's own hostname.
pub async fn store_dashboard_domain(
    db: &sqlx::SqlitePool,
    host: Option<&str>,
    tls: TlsMode,
) -> sqlx::Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM settings WHERE key IN ('dashboard_domain', 'dashboard_tls')")
        .execute(&mut *tx)
        .await?;
    if let Some(host) = host {
        let tls = match tls {
            TlsMode::Auto => "auto",
            TlsMode::Internal => "internal",
            TlsMode::Tailscale => "tailscale",
            TlsMode::Off => "off",
        };
        sqlx::query("INSERT INTO settings (key, value) VALUES ('dashboard_domain', ?), ('dashboard_tls', ?)")
            .bind(host)
            .bind(tls)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

pub fn parse_tls(s: &str) -> TlsMode {
    match s {
        "auto" => TlsMode::Auto,
        "internal" => TlsMode::Internal,
        "tailscale" => TlsMode::Tailscale,
        _ => TlsMode::Off,
    }
}

/// `staged` keeps a `--migration` install from touching any proxy; `active` once
/// routing has been handed over. No row means a regular install.
const ROUTING_KEY: &str = "migration_routing";
/// The routes a staged server would publish: host to (path, app id).
const STAGED_ROUTES_KEY: &str = "migration_staged_routes";

/// Holds routing back, unless it was already activated on this server.
pub async fn stage_routing(db: &sqlx::SqlitePool) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, 'staged') ON CONFLICT (key) DO NOTHING",
    )
    .bind(ROUTING_KEY)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn routing_staged(db: &sqlx::SqlitePool) -> sqlx::Result<bool> {
    let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(ROUTING_KEY)
        .fetch_optional(db)
        .await?;
    Ok(value.as_deref() == Some("staged"))
}

/// Publishes staged routes. The cutover step calls this once the proxy is ready to
/// own the server's ports; a rejected configuration leaves routing staged.
#[cfg_attr(not(test), allow(dead_code))]
pub async fn activate_routing(state: &AppState) -> Result<()> {
    sync_inner(state, true, None).await
}

async fn set_routing(db: &sqlx::SqlitePool, value: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE settings SET value = ? WHERE key = ?")
        .bind(value)
        .bind(ROUTING_KEY)
        .execute(db)
        .await?;
    Ok(())
}

/// Rebuild the proxy's routes from the database and load them.
pub async fn sync(state: &AppState) -> Result<()> {
    sync_inner(state, false, None).await
}

/// Keep the first baseline across retries, including a crash after Caddy accepted /load.
pub async fn switch_migration(state: &AppState, run: &str) -> Result<()> {
    sync_inner(state, true, Some(run)).await
}

pub async fn restore_migration(state: &AppState, run: &str) -> Result<()> {
    let _refresh = state.caches.proxy_refresh.lock().await;
    let key = format!("migration_proxy:{run}");
    let saved: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(&key)
        .fetch_optional(&state.db)
        .await?;
    if let Some(saved) = saved {
        let config = serde_json::from_str(&state.vault.decrypt(&saved)?)?;
        // Never let the supervisor republish the target during a restore retry.
        set_routing(&state.db, "staged").await?;
        state.proxy.restore(&config).await?;
        state.idle.update_host_map(HashMap::new());
        state.caches.record_proxy_sync_ok(HashMap::new());
        sqlx::query("DELETE FROM settings WHERE key = ?")
            .bind(key)
            .execute(&state.db)
            .await?;
    }
    Ok(())
}

async fn sync_inner(state: &AppState, activate: bool, migration: Option<&str>) -> Result<()> {
    // Serialize the snapshot and apply together so an older refresh cannot undo a cutover.
    let _refresh = state.caches.proxy_refresh.lock().await;
    // During a redeploy the current deployment still serves traffic until cutover.
    // Sleeping apps need activation and Compose resolves services outside this snapshot.
    let rows = sqlx::query(
        "SELECT d.host, d.tls_mode, d.access, d.port, d.path, d.strip_path, d.internal_path,
                d.container_port, d.service_name,
                a.id AS app_id, a.build_type, a.port AS app_port, a.service_kind, a.sleeping,
                a.sleep_after_secs, a.project_id, a.preview_connection_id, dep.id AS active_dep,
                a.static_root, a.static_config_json, a.parent_app_id,
                dep.container_id, dep.host_port,
                remote.server_id AS remote_server, remote.route_name
           FROM domains d
           JOIN apps a ON a.id = d.app_id
           LEFT JOIN deployments dep ON dep.id = a.current_deployment_id
           LEFT JOIN machine_releases remote ON remote.app_id = a.id AND remote.state = 'active'
          WHERE a.status = 'running'
             OR (a.status = 'deploying' AND remote.app_id IS NOT NULL)
             OR (a.status = 'deploying' AND dep.status = 'running'
                 AND a.sleeping = 0 AND a.build_type != 'compose')
          ORDER BY d.host, d.path",
    )
    .fetch_all(&state.db)
    .await
    .context("reading routes")?;

    // Resolve once per application even when many domains share the same port.
    let mut direct = HashMap::new();
    let mut applied_routes = HashMap::<String, u32>::new();
    let mut tracked_hosts: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut host_map: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut routes: Vec<Route> = Vec::new();
    for r in &rows {
        let host: String = r.get("host");
        let app_id: String = r.get("app_id");
        let tls = parse_tls(r.get::<String, _>("tls_mode").as_str());
        let access = access::parse(r.get("access"));
        let port = match r.get::<Option<i64>, _>("port") {
            Some(p) => Some(match u16::try_from(p) {
                Ok(v) => v,
                Err(_) => continue,
            }),
            None => None,
        };
        let path: String = r.try_get("path").unwrap_or_else(|_| "/".into());
        let strip_path = r.try_get::<i64, _>("strip_path").unwrap_or(0) != 0;
        let internal_path: Option<String> = r.try_get("internal_path").ok().flatten();
        let domain_cport = r
            .try_get::<Option<i64>, _>("container_port")
            .ok()
            .flatten()
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0);
        let service_name: Option<String> = r
            .try_get::<Option<String>, _>("service_name")
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let app_port = u16::try_from(r.get::<i64, _>("app_port")).unwrap_or(80);
        let service_kind: String = r.get("service_kind");
        let sleeping = r.get::<i64, _>("sleeping") != 0;
        let is_preview = r.get::<Option<String>, _>("parent_app_id").is_some();
        let on_demand_tls = is_preview && tls == TlsMode::Auto;

        host_map
            .entry(host.to_ascii_lowercase())
            .or_default()
            .push((path.clone(), app_id.clone()));
        let track = !sleeping
            && service_kind == "server"
            && r.get::<String, _>("build_type") != "compose"
            && r.get::<Option<i64>, _>("sleep_after_secs")
                .is_some_and(|s| s > 0);
        let upstream = |addr: String, plain: RouteTarget| {
            if track {
                RouteTarget::TrackedUpstream(addr)
            } else {
                plain
            }
        };
        let mut tracked_entry =
            track.then(|| (host.to_ascii_lowercase(), path.clone(), app_id.clone()));
        let mut publish = || {
            if let Some((host, path, app_id)) = tracked_entry.take() {
                tracked_hosts.entry(host).or_default().push((path, app_id));
            }
        };

        // An active remote release replaces anything this host still has. If it
        // cannot be reached the host gets no route, never the stale local one.
        if sleeping
            && let Some(machine) = r.get::<Option<String>, _>("remote_server")
            && edge::route(state, &machine, r.get("route_name")).is_err()
        {
            continue;
        }
        if !sleeping && let Some(machine) = r.get::<Option<String>, _>("remote_server") {
            let target = edge::route(state, &machine, r.get("route_name"));
            match target {
                Ok(target) => {
                    publish();
                    *applied_routes.entry(app_id.clone()).or_default() += 1;
                    routes.push(Route {
                        host,
                        tls,
                        upstream_port: 0,
                        access,
                        port,
                        path,
                        strip_path,
                        internal_path,
                        target: Some(if track {
                            RouteTarget::TrackedGateway(Box::new(target))
                        } else {
                            RouteTarget::Gateway(Box::new(target))
                        }),
                        on_demand_tls,
                    });
                }
                Err(e) => {
                    tracing::warn!(app = %app_id, machine, "remote release not routed: {e:#}")
                }
            }
            continue;
        }

        if service_kind == "static" {
            let Some(root) = r.get::<Option<String>, _>("static_root") else {
                continue;
            };
            let cfg: hoplet_api::StaticSiteSpec = r
                .get::<Option<String>, _>("static_config_json")
                .and_then(|j| serde_json::from_str(&j).ok())
                .unwrap_or_default();
            *applied_routes.entry(app_id.clone()).or_default() += 1;
            routes.push(Route {
                host,
                tls,
                upstream_port: 0,
                access,
                port,
                path,
                strip_path,
                internal_path,
                target: Some(RouteTarget::StaticSite {
                    root: PathBuf::from(root),
                    spa: cfg.spa,
                    headers: cfg.headers,
                    redirects: cfg.redirects,
                }),
                on_demand_tls,
            });
            continue;
        }

        if sleeping {
            *applied_routes.entry(app_id.clone()).or_default() += 1;
            routes.push(Route {
                host,
                tls,
                upstream_port: state.config.listen_port,
                access,
                port,
                path,
                strip_path,
                internal_path,
                target: Some(RouteTarget::WakeActivator {
                    app_id,
                    activator_port: state.config.listen_port,
                    container_port: domain_cport,
                }),
                on_demand_tls,
            });
            continue;
        }

        // Multi-service Compose routing or explicit per-domain target container port.
        let custom_target = service_name.is_some() || domain_cport.is_some_and(|cp| cp != app_port);
        if custom_target {
            let target_port = domain_cport.unwrap_or(app_port);
            let target_cid = if let Some(svc) = service_name.as_deref() {
                crate::compose::resolve_service_container(state, &app_id, svc)
                    .await
                    .ok()
                    .flatten()
            } else {
                r.get::<Option<String>, _>("container_id")
            };
            if let Some(cid) = target_cid {
                if let Ok(Some(hp)) = state.runtime.published_port_once(&cid, target_port).await {
                    *applied_routes.entry(app_id.clone()).or_default() += 1;
                    publish();
                    routes.push(Route {
                        host,
                        tls,
                        upstream_port: hp,
                        access,
                        port,
                        path,
                        strip_path,
                        internal_path,
                        target: Some(upstream(
                            format!("127.0.0.1:{hp}"),
                            RouteTarget::Upstream(hp),
                        )),
                        on_demand_tls,
                    });
                    continue;
                }
                if let Ok(Some(ip)) = state.runtime.container_bridge_ip(&cid).await {
                    *applied_routes.entry(app_id.clone()).or_default() += 1;
                    publish();
                    routes.push(Route {
                        host,
                        tls,
                        upstream_port: target_port,
                        access,
                        port,
                        path,
                        strip_path,
                        internal_path,
                        target: Some(upstream(
                            format!("{ip}:{target_port}"),
                            RouteTarget::UpstreamAddr(format!("{ip}:{target_port}")),
                        )),
                        on_demand_tls,
                    });
                    continue;
                }
            }
            if service_name.is_some() {
                // Explicitly targeted compose service is not running right now.
                continue;
            }
        }

        let Some(hp) = r
            .get::<Option<i64>, _>("host_port")
            .and_then(|p| u16::try_from(p).ok())
        else {
            continue;
        };
        *applied_routes.entry(app_id.clone()).or_default() += 1;
        if !custom_target
            && state.runtime.direct_enabled(&app_id)
            && state.proxy.local_upstreams()
            && service_kind == "server"
            && r.get::<String, _>("build_type") != "compose"
            && r.get::<Option<String>, _>("preview_connection_id")
                .is_none()
            && let Some(cid) = r.get::<Option<String>, _>("container_id")
        {
            let net = crate::deploy::project_network(r.get("project_id"));
            let dep: String = r.get("active_dep");
            let (_, _, _, _, _, indexes) = direct
                .entry(app_id.clone())
                .or_insert_with(|| (cid, dep, net, app_port, hp, Vec::new()));
            indexes.push(routes.len());
        }
        publish();
        routes.push(Route {
            host,
            tls,
            upstream_port: hp,
            access,
            port,
            path,
            strip_path,
            internal_path,
            target: Some(upstream(
                format!("127.0.0.1:{hp}"),
                RouteTarget::Upstream(hp),
            )),
            on_demand_tls,
        });
    }
    // Bound both engine concurrency and total time under the refresh lock.
    // Routes start on loopback, so failure or timeout leaves a working destination.
    let resolve = async {
        let mut pending = stream::iter(direct)
            .map(|(app, (cid, dep, net, port, hp, indexes))| async move {
                let ip = state
                    .runtime
                    .direct_ip(&cid, &app, &dep, &net, port, hp)
                    .await;
                (ip, port, indexes)
            })
            .buffer_unordered(8);
        while let Some((ip, port, indexes)) = pending.next().await {
            if let Some(ip) = ip {
                for index in indexes {
                    let target = &mut routes[index].target;
                    let addr = format!("{ip}:{port}");
                    *target = Some(if matches!(target, Some(RouteTarget::TrackedUpstream(_))) {
                        RouteTarget::TrackedUpstream(addr)
                    } else {
                        RouteTarget::UpstreamAddr(addr)
                    });
                }
            }
        }
    };
    if tokio::time::timeout(Duration::from_secs(2), resolve)
        .await
        .is_err()
    {
        tracing::warn!("direct route checks timed out, using loopback for remaining apps");
    }
    if let Ok(db_access) = access::load(&state.db).await {
        let prev = state.access.get();
        if db_access != prev {
            tracing::info!(
                from = prev.as_str(),
                to = db_access.as_str(),
                "reloaded dashboard access mode from database"
            );
            state.access.set(db_access);
        }
    }
    if !activate
        && routing_staged(&state.db)
            .await
            .context("reading the migration routing state")?
    {
        let intents: BTreeMap<_, _> = host_map.into_iter().collect();
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        )
        .bind(STAGED_ROUTES_KEY)
        .bind(serde_json::to_string(&intents)?)
        .execute(&state.db)
        .await
        .context("storing staged routes")?;
        state.caches.record_proxy_sync_ok(HashMap::new());
        return Ok(());
    }
    if let Some(run) = migration {
        let key = format!("migration_proxy:{run}");
        let saved: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM settings WHERE key = ?)")
            .bind(&key)
            .fetch_one(&state.db)
            .await?;
        if !saved {
            anyhow::ensure!(routing_staged(&state.db).await?, "ingress already active");
            let config = state.proxy.snapshot().await?;
            let encrypted = state.vault.encrypt(&serde_json::to_string(&config)?)?;
            sqlx::query("INSERT INTO settings (key,value) VALUES (?,?)")
                .bind(key)
                .bind(encrypted)
                .execute(&state.db)
                .await?;
        }
        // Compare the actual snapshot with reviewed hosts and checkpointed
        // IDs, never with another unfiltered read of the current domains.
        let plan = crate::migration::journal::plan(&state.db, run)
            .await
            .map_err(|_| anyhow::anyhow!("cannot read the reviewed plan"))?
            .context("missing migration plan")?;
        let ids: Vec<(String, String)> = sqlx::query_as(
            "SELECT step_key, observed_ref FROM migration_checkpoints
             WHERE run_id = ? AND observed_ref IS NOT NULL",
        )
        .bind(run)
        .fetch_all(&state.db)
        .await?;
        let ids: HashMap<_, _> = ids.into_iter().collect();
        anyhow::ensure!(
            !plan.apps.is_empty()
                && plan.apps.len() == routes.len()
                && plan.apps.iter().all(|app| {
                    let Some(host) = app.route_host.as_ref() else {
                        return false;
                    };
                    host_map.get(host).is_some_and(|entries| {
                        entries.len() == 1
                            && entries[0].0 == "/"
                            && Some(&entries[0].1) == ids.get(&app.step_key)
                    })
                }),
            "migration route set changed"
        );
    }
    let dashboard = dashboard_domain(&state.db)
        .await
        .context("reading the dashboard domain")?;
    anyhow::ensure!(
        migration.is_none() || dashboard.is_none(),
        "unexpected dashboard route"
    );
    let blocked = match state.access.fresh_blocked_bridges(Duration::from_secs(30)) {
        Some(cached) => cached,
        None => {
            let fresh = tokio::task::spawn_blocking(access::container_bridge_cidrs)
                .await
                .unwrap_or_default();
            state.access.set_blocked_bridges(fresh.clone());
            fresh
        }
    };
    match state
        .proxy
        .apply(&routes, dashboard.as_ref(), &blocked)
        .await
    {
        Ok(()) => {
            if activate {
                set_routing(&state.db, "active").await?;
            }
            state.idle.update_host_map(tracked_hosts);
            state.caches.record_proxy_sync_ok(applied_routes);
            Ok(())
        }
        Err(e) => {
            state.idle.tracking_failed();
            state.caches.record_proxy_sync_err(format!("{e:#}"));
            Err(e)
        }
    }
}

/// Keeps the proxy in step with the database: once at startup (Caddy may
/// have restarted with an empty config) and then every minute, which also
/// repairs a proxy restarted while Hoplet kept running. Caddy skips a load
/// identical to its current config.
pub async fn supervisor(state: AppState) {
    let mut last_ok = None;
    loop {
        let ok = match sync(&state).await {
            Ok(()) => true,
            Err(e) => {
                if last_ok != Some(false) {
                    tracing::warn!("proxy not updated: {e:#}");
                }
                false
            }
        };
        if ok && last_ok == Some(false) {
            tracing::info!("proxy configuration restored");
        }
        last_ok = Some(ok);
        tokio::time::sleep(Duration::from_secs(if ok { 60 } else { 5 })).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> CaddyOptions {
        CaddyOptions {
            admin: "http://127.0.0.1:2019".parse().unwrap(),
            http_port: 80,
            https_port: 443,
            dashboard_port: None,
            dashboard_access: None,
            internal_port: None,
            access_log_addr: None,
            wake_secret: None,
        }
    }

    #[test]
    fn access_log_addr_uses_loopback_tcp_with_soft_start() {
        let addr: std::net::SocketAddr = "127.0.0.1:41234".parse().unwrap();
        let o = CaddyOptions {
            access_log_addr: Some(addr),
            ..opts()
        };
        let c = caddy_config(&o, &[tracked("app.example.com", TlsMode::Auto)], None);
        assert_eq!(
            c["logging"]["logs"]["hoplet_access"]["writer"]["address"],
            json!("tcp/127.0.0.1:41234")
        );
        assert_eq!(
            c["logging"]["logs"]["hoplet_access"]["writer"]["soft_start"],
            json!(true)
        );
        assert_eq!(
            c["apps"]["http"]["servers"]["hoplet_https"]["logs"]["default_logger_name"],
            json!("hoplet_access")
        );
    }

    #[test]
    fn no_tracked_routes_means_no_access_logs() {
        let o = CaddyOptions {
            access_log_addr: Some("127.0.0.1:41234".parse().unwrap()),
            dashboard_port: Some(7460),
            ..opts()
        };
        let c = caddy_config(&o, &[r("app.example.com", TlsMode::Auto, 32001)], None);
        assert!(c.get("logging").is_none());
        for server in c["apps"]["http"]["servers"].as_object().unwrap().values() {
            assert!(server.get("logs").is_none());
        }
        assert!(!c.to_string().contains("log_skip"));
    }

    #[test]
    fn mixed_servers_skip_logs_for_untracked_handlers_and_denials() {
        let o = CaddyOptions {
            access_log_addr: Some("127.0.0.1:41234".parse().unwrap()),
            dashboard_port: Some(7460),
            ..opts()
        };
        let lan = Route {
            access: Access::Lan,
            ..tracked("lan.example.com", TlsMode::Off)
        };
        let c = caddy_config(
            &o,
            &[lan, r("plain.example.com", TlsMode::Auto, 32002)],
            None,
        );
        let servers = &c["apps"]["http"]["servers"];
        // HTTPS has no tracked route: no logs, nothing to skip.
        assert!(servers["hoplet_https"].get("logs").is_none());
        assert!(!servers["hoplet_https"].to_string().contains("log_skip"));
        // HTTP holds the tracked allow route, its denial and the dashboard fallback.
        let http = servers["hoplet_http"]["routes"].as_array().unwrap();
        assert_eq!(http.len(), 3);
        assert_eq!(http[0]["handle"][0]["handler"], "reverse_proxy");
        for route in &http[1..] {
            assert_eq!(
                route["handle"][0],
                json!({ "handler": "vars", "log_skip": true })
            );
        }
    }

    #[test]
    fn local_access_omits_dashboard_route_but_keeps_apps() {
        let access = access::DashboardAccess::default();
        access.set(Access::Local);
        let o = CaddyOptions {
            dashboard_port: Some(7460),
            dashboard_access: Some(access),
            ..opts()
        };
        let d = DashboardDomain {
            host: "hoplet.example.com".into(),
            tls_mode: TlsMode::Auto,
        };
        let c = caddy_config(&o, &[r("app.example.com", TlsMode::Auto, 32001)], Some(&d));
        let https = c["apps"]["http"]["servers"]["hoplet_https"]["routes"]
            .as_array()
            .unwrap();
        assert_eq!(https.len(), 1);
        assert_eq!(https[0]["match"][0]["host"], json!(["app.example.com"]));
        assert!(c["apps"]["http"]["servers"].get("hoplet_http").is_none());
    }

    #[test]
    fn dashboard_falls_back_to_http_without_a_domain() {
        let o = CaddyOptions {
            dashboard_port: Some(7460),
            ..opts()
        };
        let c = caddy_config(
            &o,
            &[
                r("a.example.com", TlsMode::Auto, 32001),
                r("p.lan", TlsMode::Off, 32003),
            ],
            None,
        );
        let http = &c["apps"]["http"]["servers"]["hoplet_http"]["routes"];
        let last = http.as_array().unwrap().last().unwrap();
        assert_eq!(last["handle"][0]["upstreams"][0]["dial"], "127.0.0.1:7460");
        // The HTTPS name keeps Caddy's redirect; the plain app matched first.
        assert_eq!(last["match"][0]["not"][0]["host"], json!(["a.example.com"]));
        assert_eq!(http[0]["match"][0]["host"], json!(["p.lan"]));
    }

    #[test]
    fn dashboard_domain_gets_its_own_https_route() {
        let o = CaddyOptions {
            dashboard_port: Some(7460),
            ..opts()
        };
        let d = DashboardDomain {
            host: "hoplet.example.com".into(),
            tls_mode: TlsMode::Auto,
        };
        let c = caddy_config(&o, &[], Some(&d));
        let https = &c["apps"]["http"]["servers"]["hoplet_https"]["routes"];
        assert_eq!(https[0]["match"][0]["host"], json!(["hoplet.example.com"]));
        assert_eq!(
            https[0]["handle"][0]["upstreams"][0]["dial"],
            "127.0.0.1:7460"
        );
        assert!(c["apps"]["http"]["servers"].get("hoplet_http").is_none());
    }

    #[test]
    fn dashboard_internal_tls_works_on_bare_ip() {
        let o = CaddyOptions {
            dashboard_port: Some(7460),
            ..opts()
        };
        let d = DashboardDomain {
            host: "203.0.113.10".into(),
            tls_mode: TlsMode::Internal,
        };
        let c = caddy_config(&o, &[], Some(&d));
        let https = &c["apps"]["http"]["servers"]["hoplet_https"]["routes"];
        assert_eq!(https[0]["match"][0]["host"], json!(["203.0.113.10"]));
        assert_eq!(
            https[0]["handle"][0]["upstreams"][0]["dial"],
            "127.0.0.1:7460"
        );
        assert_eq!(
            c["apps"]["tls"]["automation"]["policies"][0]["subjects"],
            json!(["203.0.113.10"])
        );
        assert_eq!(
            c["apps"]["tls"]["automation"]["policies"][0]["issuers"][0]["module"],
            "internal"
        );
    }

    fn r(host: &str, tls: TlsMode, port: u16) -> Route {
        Route {
            host: host.into(),
            tls,
            upstream_port: port,
            access: Access::Public,
            port: None,
            path: "/".into(),
            strip_path: false,
            internal_path: None,
            target: None,
            on_demand_tls: false,
        }
    }

    fn tracked(host: &str, tls: TlsMode) -> Route {
        Route {
            target: Some(RouteTarget::TrackedUpstream("127.0.0.1:32001".into())),
            ..r(host, tls, 32001)
        }
    }

    #[test]
    fn empty_config_keeps_admin_and_has_no_servers() {
        let c = caddy_config(&opts(), &[], None);
        assert_eq!(c["admin"]["listen"], "127.0.0.1:2019");
        assert_eq!(c["apps"]["http"]["servers"], json!({}));
        assert!(c["apps"].get("tls").is_none());
    }

    #[test]
    fn modes_land_on_the_right_server() {
        let c = caddy_config(
            &opts(),
            &[
                r("a.example.com", TlsMode::Auto, 32001),
                r("b.lan", TlsMode::Internal, 32002),
                r("c.internal", TlsMode::Off, 32003),
            ],
            None,
        );
        let https = &c["apps"]["http"]["servers"]["hoplet_https"];
        assert_eq!(https["listen"], json!([":443"]));
        assert_eq!(https["routes"].as_array().unwrap().len(), 2);
        assert_eq!(
            https["routes"][0]["handle"][0]["upstreams"][0]["dial"],
            "127.0.0.1:32001"
        );
        let http = &c["apps"]["http"]["servers"]["hoplet_http"];
        assert_eq!(http["listen"], json!([":80"]));
        assert_eq!(http["routes"][0]["match"][0]["host"], json!(["c.internal"]));
        // Only the internal host is pinned to the local authority.
        assert_eq!(
            c["apps"]["tls"]["automation"]["policies"][0]["subjects"],
            json!(["b.lan"])
        );
    }

    #[tokio::test]
    async fn refresh_during_redeploy_keeps_only_the_live_upstream() {
        let (_dir, state, proxy) = crate::state::test_support::test_state().await;
        sqlx::raw_sql(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, webhook_secret, status)
               VALUES ('web', 'org', 'project', 'Web', 'web', 'image', '', 'deploying');
             INSERT INTO domains (id, org_id, app_id, host, tls_mode)
               VALUES ('domain', 'org', 'web', 'web.test', 'off');
             INSERT INTO deployments (id, org_id, app_id, status, host_port) VALUES
               ('live', 'org', 'web', 'running', 32001),
               ('next', 'org', 'web', 'deploying', 32002);",
        )
        .execute(&state.db)
        .await
        .unwrap();

        for (current, expected) in [
            (None, None),
            (Some("live"), Some(32001)),
            (Some("next"), None),
        ] {
            sqlx::query("UPDATE apps SET current_deployment_id = ? WHERE id = 'web'")
                .bind(current)
                .execute(&state.db)
                .await
                .unwrap();
            sync(&state).await.unwrap();
            let routes = proxy.0.lock().unwrap();
            assert_eq!(routes.len(), usize::from(expected.is_some()));
            assert_eq!(routes.first().map(|route| route.upstream_port), expected);
        }
    }

    #[tokio::test]
    async fn preview_tls_policies_follow_each_domain_mode() {
        let (_dir, state, proxy) = crate::state::test_support::test_state().await;
        sqlx::raw_sql(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, webhook_secret)
               VALUES ('app', 'org', 'project', 'App', 'app', 'local', '');
             INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, webhook_secret,
                               parent_app_id, service_kind, status, static_root)
               VALUES ('preview', 'org', 'project', 'App--pr-1', 'app--pr-1', 'local', '',
                       'app', 'static', 'running', '/tmp');
             INSERT INTO domains (id, org_id, app_id, host, tls_mode) VALUES
               ('auto', 'org', 'preview', 'auto.example.test', 'auto'),
               ('internal', 'org', 'preview', 'internal.example.test', 'internal'),
               ('tailscale', 'org', 'preview', 'preview.example.ts.net', 'tailscale'),
               ('off', 'org', 'preview', 'off.example.test', 'off');",
        )
        .execute(&state.db)
        .await
        .unwrap();
        sync(&state).await.unwrap();
        let routes = proxy.0.lock().unwrap();
        assert_eq!(routes.len(), 4);
        for route in routes.iter() {
            assert_eq!(route.on_demand_tls, route.tls == TlsMode::Auto);
        }
        let c = caddy_config(&opts(), &routes, None);
        let policies = &c["apps"]["tls"]["automation"]["policies"];
        assert_eq!(policies[0]["subjects"], json!(["internal.example.test"]));
        assert_eq!(policies[0]["issuers"][0]["module"], "internal");
        assert_eq!(policies[1]["subjects"], json!(["preview.example.ts.net"]));
        assert_eq!(policies[1]["get_certificate"][0]["via"], "tailscale");
        assert_eq!(policies[2]["subjects"], json!(["auto.example.test"]));
        assert_eq!(policies[2]["on_demand"], true);
        let servers = &c["apps"]["http"]["servers"];
        assert_eq!(
            servers["hoplet_https"]["routes"].as_array().unwrap().len(),
            3
        );
        assert_eq!(
            servers["hoplet_http"]["routes"][0]["match"][0]["host"],
            json!(["off.example.test"])
        );
    }

    #[test]
    fn restricted_and_tailscale_routes() {
        let lan = Route {
            access: Access::Lan,
            ..r("nas.lan", TlsMode::Internal, 32010)
        };
        let ts_a = Route {
            access: Access::Tailscale,
            port: Some(8443),
            ..r("box.tail1.ts.net", TlsMode::Tailscale, 32011)
        };
        let ts_b = Route {
            access: Access::Tailscale,
            port: Some(8444),
            ..r("box.tail1.ts.net", TlsMode::Tailscale, 32012)
        };
        let plain = Route {
            port: Some(9000),
            ..r("x.internal", TlsMode::Off, 32013)
        };
        let c = caddy_config(&opts(), &[lan, ts_a, ts_b, plain], None);
        let servers = &c["apps"]["http"]["servers"];
        let https = &servers["hoplet_https"]["routes"];
        // Allow from LAN ranges, then refuse everyone else for that name.
        assert_eq!(https[0]["match"][0]["remote_ip"]["ranges"][0], "10.0.0.0/8");
        assert_eq!(https[1]["handle"][0]["status_code"], 403);
        assert_eq!(servers["hoplet_port_8443"]["listen"], json!([":8443"]));
        assert_eq!(
            servers["hoplet_port_8444"]["routes"][0]["handle"][0]["upstreams"][0]["dial"],
            "127.0.0.1:32012"
        );
        assert_eq!(
            servers["hoplet_port_8443"]["routes"][0]["match"][0]["remote_ip"]["ranges"][0],
            "100.64.0.0/10"
        );
        assert_eq!(
            servers["hoplet_port_9000"]["automatic_https"]["disable"],
            true
        );
        assert!(servers["hoplet_https"].get("automatic_https").is_none());
        let policies = &c["apps"]["tls"]["automation"]["policies"];
        assert_eq!(policies[1]["subjects"], json!(["box.tail1.ts.net"]));
        assert_eq!(policies[1]["get_certificate"][0]["via"], "tailscale");
    }

    #[test]
    fn blocked_bridge_cidrs_added_to_restricted_routes() {
        let lan = Route {
            access: Access::Lan,
            ..r("nas.lan", TlsMode::Internal, 32010)
        };
        let blocked = vec!["172.18.0.0/16".to_string(), "10.89.0.0/24".to_string()];
        let c = caddy_config_with_blocked(&opts(), &[lan], None, &blocked);
        let https = &c["apps"]["http"]["servers"]["hoplet_https"]["routes"];
        assert_eq!(
            https[0]["match"][0]["not"][0]["remote_ip"]["ranges"],
            json!(["172.18.0.0/16", "10.89.0.0/24"])
        );
    }

    #[test]
    fn path_strip_and_specificity_ordering_for_compose_routes() {
        let root_web = r("app.example.com", TlsMode::Auto, 20001);
        let api_strip = Route {
            path: "/api".into(),
            strip_path: true,
            target: Some(RouteTarget::UpstreamAddr("172.20.0.5:8080".into())),
            ..r("app.example.com", TlsMode::Auto, 8080)
        };
        let api_v2 = Route {
            path: "/api/v2".into(),
            strip_path: true,
            internal_path: Some("/v2".into()),
            ..r("app.example.com", TlsMode::Auto, 20002)
        };
        let c = caddy_config(&opts(), &[root_web, api_strip, api_v2], None);
        let https = c["apps"]["http"]["servers"]["hoplet_https"]["routes"]
            .as_array()
            .unwrap();
        assert_eq!(https.len(), 3);
        // Most specific path first: /api/v2, then /api, then /
        assert_eq!(
            https[0]["match"][0]["path"],
            json!(["/api/v2", "/api/v2/*"])
        );
        assert_eq!(https[0]["handle"][0]["strip_path_prefix"], "/api/v2");
        assert_eq!(https[0]["handle"][1]["uri"], "/v2{http.request.uri}");
        assert_eq!(
            https[0]["handle"][2]["upstreams"][0]["dial"],
            "127.0.0.1:20002"
        );

        assert_eq!(https[1]["match"][0]["path"], json!(["/api", "/api/*"]));
        assert_eq!(https[1]["handle"][0]["strip_path_prefix"], "/api");
        assert_eq!(
            https[1]["handle"][1]["upstreams"][0]["dial"],
            "172.20.0.5:8080"
        );

        assert!(https[2]["match"][0].get("path").is_none());
        assert_eq!(
            https[2]["handle"][0]["upstreams"][0]["dial"],
            "127.0.0.1:20001"
        );
    }

    #[test]
    fn wake_activator_preserves_path_rewrites_and_injects_secret_while_dashboard_strips_it() {
        let o = CaddyOptions {
            dashboard_port: Some(7460),
            wake_secret: Some("boot-secret-xyz".into()),
            ..opts()
        };
        let wake_route = Route {
            path: "/api".into(),
            strip_path: true,
            internal_path: Some("/v1".into()),
            target: Some(RouteTarget::WakeActivator {
                app_id: "app-123".into(),
                activator_port: 7460,
                container_port: Some(8080),
            }),
            ..r("sleep.example.com", TlsMode::Auto, 7460)
        };
        let dash = DashboardDomain {
            host: "dash.example.com".into(),
            tls_mode: TlsMode::Auto,
        };
        let c = caddy_config(&o, &[wake_route], Some(&dash));
        let https = c["apps"]["http"]["servers"]["hoplet_https"]["routes"]
            .as_array()
            .unwrap();
        // Dashboard route deletes internal wake headers from external clients.
        let dash_route = https
            .iter()
            .find(|r| r["match"][0]["host"] == json!(["dash.example.com"]))
            .unwrap();
        assert_eq!(
            dash_route["handle"][0]["headers"]["request"]["delete"],
            json!(["X-Hoplet-Wake-Secret", "X-Hoplet-Container-Port"])
        );
        // Sleeping route runs strip_path -> internal_path -> /__hoplet/wake rewrite -> reverse_proxy with secret header.
        let sleep_route = https
            .iter()
            .find(|r| r["match"][0]["host"] == json!(["sleep.example.com"]))
            .unwrap();
        let handles = sleep_route["handle"].as_array().unwrap();
        assert_eq!(handles.len(), 4);
        assert_eq!(handles[0]["strip_path_prefix"], "/api");
        assert_eq!(handles[1]["uri"], "/v1{http.request.uri}");
        assert_eq!(
            handles[2]["uri"],
            "/__hoplet/wake/app-123{http.request.uri}"
        );
        assert_eq!(
            handles[3]["headers"]["request"]["set"]["X-Hoplet-Wake-Secret"],
            json!(["boot-secret-xyz"])
        );
        assert_eq!(
            handles[3]["headers"]["request"]["set"]["X-Hoplet-Container-Port"],
            json!(["8080"])
        );
    }

    #[tokio::test]
    async fn proxy_sync_tracks_sync_status_and_multi_path_host_map() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };

        struct ToggleProxy(Arc<AtomicBool>);
        #[async_trait]
        impl Proxy for ToggleProxy {
            async fn ready(&self) -> bool {
                true
            }
            async fn apply(
                &self,
                _: &[Route],
                _: Option<&DashboardDomain>,
                _: &[String],
            ) -> Result<()> {
                if self.0.load(Ordering::Relaxed) {
                    Ok(())
                } else {
                    Err(ProxyRejected {
                        status: 400,
                        message: "bad caddy config".into(),
                    }
                    .into())
                }
            }
            fn ports(&self) -> (u16, u16) {
                (80, 443)
            }
        }

        let (_dir, mut state, _) = crate::state::test_support::test_state().await;
        let ok_flag = Arc::new(AtomicBool::new(false));
        state.proxy = Arc::new(ToggleProxy(ok_flag.clone()));
        sqlx::raw_sql(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, status, sleep_after_secs, current_deployment_id, webhook_secret)
             VALUES
               ('app-root', 'org', 'project', 'Root', 'root', 'local', 'running', 300, 'dep-root', ''),
               ('app-api', 'org', 'project', 'Api', 'api', 'local', 'running', 300, 'dep-api', '');
             INSERT INTO deployments (id, org_id, app_id, status, trigger, container_id, host_port)
             VALUES
               ('dep-root', 'org', 'app-root', 'running', 'manual', 'cid-root', 21001),
               ('dep-api', 'org', 'app-api', 'running', 'manual', 'cid-api', 21002);
             INSERT INTO domains (id, org_id, app_id, host, tls_mode, path) VALUES
               ('d-root', 'org', 'app-root', 'shared.example.test', 'auto', '/'),
               ('d-api', 'org', 'app-api', 'shared.example.test', 'auto', '/api');",
        )
        .execute(&state.db)
        .await
        .unwrap();

        assert!(sync(&state).await.is_err());
        // A rejected config publishes no host map.
        state.idle.record_host_hit("shared.example.test", "/api");
        assert!(state.idle.idle_for("app-api").is_none());
        let st = state.caches.proxy_sync_status();
        assert_eq!(st.last_sync_ok, Some(false));
        assert!(
            st.last_sync_error
                .as_deref()
                .unwrap_or("")
                .contains("bad caddy config")
        );

        ok_flag.store(true, Ordering::Relaxed);
        sync(&state).await.unwrap();
        let st = state.caches.proxy_sync_status();
        assert_eq!(st.last_sync_ok, Some(true));
        assert_eq!(st.applied_routes["app-root"], 1);
        assert_eq!(st.applied_routes["app-api"], 1);
        assert!(st.last_sync_error.is_none());

        // Multi-path idle tracking hits the most specific app on shared.example.test.
        state
            .idle
            .record_host_hit("shared.example.test", "/api/v1/users?limit=10");
        assert!(state.idle.idle_for("app-api").is_some());
        assert!(state.idle.idle_for("app-root").is_none());

        state
            .idle
            .record_host_hit("shared.example.test", "/dashboard");
        assert!(state.idle.idle_for("app-root").is_some());
    }

    #[tokio::test]
    async fn migration_staging_publishes_nothing_until_activated() {
        use std::sync::{Arc, Mutex};

        #[derive(Default)]
        struct Recording {
            applied: Mutex<Vec<usize>>,
            reject: std::sync::atomic::AtomicBool,
        }
        #[async_trait]
        impl Proxy for Recording {
            async fn ready(&self) -> bool {
                true
            }
            async fn apply(
                &self,
                routes: &[Route],
                _: Option<&DashboardDomain>,
                _: &[String],
            ) -> Result<()> {
                if self.reject.load(std::sync::atomic::Ordering::Relaxed) {
                    anyhow::bail!("port 80 is taken");
                }
                self.applied.lock().unwrap().push(routes.len());
                Ok(())
            }
            fn ports(&self) -> (u16, u16) {
                (80, 443)
            }
        }

        let (_dir, mut state, _) = crate::state::test_support::test_state().await;
        let recording = Arc::new(Recording::default());
        state.proxy = recording.clone();
        sqlx::raw_sql(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, status, service_kind, static_root, webhook_secret)
             VALUES ('app', 'org', 'project', 'Web', 'web', 'local', 'running', 'static', '/tmp', '');
             INSERT INTO domains (id, org_id, app_id, host, tls_mode, path)
             VALUES ('d', 'org', 'app', 'site.example.test', 'auto', '/');",
        )
        .execute(&state.db)
        .await
        .unwrap();

        stage_routing(&state.db).await.unwrap();
        sync(&state).await.unwrap();
        assert!(recording.applied.lock().unwrap().is_empty());
        assert!(state.caches.proxy_sync_status().applied_routes.is_empty());
        let intents: String =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = 'migration_staged_routes'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert!(intents.contains("site.example.test"), "{intents}");

        // A failed activation stays staged.
        recording
            .reject
            .store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(activate_routing(&state).await.is_err());
        assert!(routing_staged(&state.db).await.unwrap());

        recording
            .reject
            .store(false, std::sync::atomic::Ordering::Relaxed);
        activate_routing(&state).await.unwrap();
        assert_eq!(*recording.applied.lock().unwrap(), vec![1]);

        // Restarts and upgrades stage again; an activated server stays live.
        stage_routing(&state.db).await.unwrap();
        assert!(!routing_staged(&state.db).await.unwrap());
    }
}
