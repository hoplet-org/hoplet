//! Bounded `GET` transport pinned to one approved endpoint.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use reqwest::{StatusCode, header};
use serde_json::Value;
use url::{Host, Url};

const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_REQUESTS: usize = 5000;
const ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, Copy)]
pub(super) enum Failure {
    Auth,
    Forbidden,
    NotFound,
    RateLimited,
    Redirect,
    Unavailable,
    TooLarge,
    Invalid,
    Limit,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Auth => "the source rejected the token (invalid or expired)",
            Self::Forbidden => "the token is not allowed to read this",
            Self::NotFound => "the source does not offer this endpoint",
            Self::RateLimited => "the source is rate limiting requests",
            Self::Redirect => "the source redirected the request; use its final address",
            Self::Unavailable => "the source could not be reached over a verified connection",
            Self::TooLarge => "the source response is too large",
            Self::Invalid => "the source response was not recognised",
            Self::Limit => "the request limit was reached",
        })
    }
}

impl std::error::Error for Failure {}

pub(super) struct Api {
    client: reqwest::Client,
    base: Url,
    prefix: &'static [&'static str],
    requests: AtomicUsize,
}

impl Api {
    pub async fn connect(platform: &str, url: &str, token: &str) -> anyhow::Result<Self> {
        let mut base = parse_endpoint(url)?;
        let host = base.host().expect("checked by parse_endpoint");
        let port = base.port_or_known_default().unwrap_or(443);
        let (name, addresses): (Option<String>, Vec<SocketAddr>) = match host {
            Host::Ipv4(ip) => (None, vec![(ip, port).into()]),
            Host::Ipv6(ip) => (None, vec![(ip, port).into()]),
            Host::Domain(name) => {
                let found = tokio::time::timeout(
                    Duration::from_secs(10),
                    tokio::net::lookup_host((name, port)),
                )
                .await
                .map_err(|_| Failure::Unavailable)?
                .map_err(|_| anyhow::anyhow!("the source host name does not resolve"))?
                .collect();
                (Some(name.to_string()), found)
            }
        };
        check_addresses(base.scheme(), &addresses)?;

        let (header_name, value, prefix): (_, _, &'static [&'static str]) = if platform == "coolify"
        {
            (
                header::AUTHORIZATION,
                format!("Bearer {}", token.trim()),
                &["api", "v1"],
            )
        } else {
            (
                header::HeaderName::from_static("x-api-key"),
                token.trim().to_string(),
                &["api"],
            )
        };
        anyhow::ensure!(!token.trim().is_empty(), "a source API token is required");
        let mut value = header::HeaderValue::from_str(&value)
            .map_err(|_| anyhow::anyhow!("the token contains characters a header cannot carry"))?;
        value.set_sensitive(true);
        let mut headers = header::HeaderMap::new();
        headers.insert(header_name, value);
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static("application/json"),
        );

        let mut builder = reqwest::Client::builder()
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30));
        if let Some(name) = name {
            // Pin the checked addresses so a later DNS answer cannot move the token.
            builder = builder.resolve_to_addrs(&name, &addresses);
        }

        // Accept a pasted API base as well as the dashboard address.
        let mut segments: Vec<String> = base
            .path_segments()
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if segments.ends_with(&["api".into(), "v1".into()]) {
            segments.truncate(segments.len() - 2);
        } else if segments.ends_with(&["api".into()]) {
            segments.pop();
        }
        base.set_path(&segments.join("/"));

        Ok(Self {
            client: builder
                .build()
                .map_err(|_| anyhow::anyhow!("could not set up a verified HTTP client"))?,
            base,
            prefix,
            requests: AtomicUsize::new(0),
        })
    }

    pub fn instance(&self) -> String {
        self.base.as_str().trim_end_matches('/').to_string()
    }

    pub async fn get_json(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Value, Failure> {
        let body = self.get(path, query).await?;
        // The parser error would quote the body, so it is dropped.
        serde_json::from_slice(&body).map_err(|_| Failure::Invalid)
    }

    pub async fn get(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Vec<u8>, Failure> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| Failure::Invalid)?
            .pop_if_empty()
            .extend(self.prefix)
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let mut attempt = 1;
        loop {
            if self.requests.fetch_add(1, Ordering::Relaxed) >= MAX_REQUESTS {
                return Err(Failure::Limit);
            }
            let (failure, wait) = match self.client.get(url.clone()).send().await {
                Err(_) => (Failure::Unavailable, None),
                Ok(response) => match response.status() {
                    status if status.is_success() => return read(response).await,
                    status if status.is_redirection() => return Err(Failure::Redirect),
                    StatusCode::UNAUTHORIZED => return Err(Failure::Auth),
                    StatusCode::FORBIDDEN => return Err(Failure::Forbidden),
                    StatusCode::NOT_FOUND => return Err(Failure::NotFound),
                    StatusCode::TOO_MANY_REQUESTS => (Failure::RateLimited, retry_after(&response)),
                    status if status.is_server_error() => {
                        (Failure::Unavailable, retry_after(&response))
                    }
                    _ => return Err(Failure::Invalid),
                },
            };
            if attempt == ATTEMPTS {
                return Err(failure);
            }
            tokio::time::sleep(wait.unwrap_or(Duration::from_millis(250 * u64::from(attempt))))
                .await;
            attempt += 1;
        }
    }
}

fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    let seconds: u64 = response
        .headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .parse()
        .ok()?;
    Some(Duration::from_secs(seconds.min(10)))
}

async fn read(mut response: reqwest::Response) -> Result<Vec<u8>, Failure> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Unavailable)? {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(Failure::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub(super) fn parse_endpoint(raw: &str) -> anyhow::Result<Url> {
    // Parser errors are not echoed: a pasted URL can carry a password.
    let url = Url::parse(raw.trim())
        .map_err(|_| anyhow::anyhow!("the source address is not a valid URL"))?;
    anyhow::ensure!(
        url.username().is_empty() && url.password().is_none(),
        "the source address must not contain credentials"
    );
    anyhow::ensure!(
        url.query().is_none() && url.fragment().is_none(),
        "the source address must not contain a query or fragment"
    );
    anyhow::ensure!(
        matches!(url.scheme(), "https" | "http"),
        "the source address must use https"
    );
    let host = url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("the source address needs a host"))?
        .trim_end_matches('.');
    anyhow::ensure!(
        !matches!(
            host,
            "metadata" | "metadata.google.internal" | "instance-data"
        ),
        "cloud metadata addresses are not allowed"
    );
    Ok(url)
}

/// Private networks are allowed because the operator names the address.
/// Metadata and link-local destinations never are.
pub(super) fn check_addresses(scheme: &str, addresses: &[SocketAddr]) -> anyhow::Result<()> {
    anyhow::ensure!(
        !addresses.is_empty(),
        "the source host name does not resolve"
    );
    for address in addresses {
        let ip = address.ip().to_canonical();
        let refused = ip.is_unspecified()
            || ip.is_multicast()
            || match ip {
                IpAddr::V4(v4) => {
                    v4.is_link_local()
                        || v4.is_broadcast()
                        || [
                            Ipv4Addr::new(100, 100, 100, 200),
                            Ipv4Addr::new(192, 0, 0, 192),
                            Ipv4Addr::new(168, 63, 129, 16),
                        ]
                        .contains(&v4)
                }
                IpAddr::V6(v6) => {
                    v6.is_unicast_link_local()
                        || v6 == Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254)
                }
            };
        anyhow::ensure!(
            !refused,
            "cloud metadata and link-local addresses are not allowed"
        );
        anyhow::ensure!(
            scheme == "https" || ip.is_loopback(),
            "use https; plain http is accepted only on loopback, for example through an SSH tunnel"
        );
    }
    Ok(())
}
