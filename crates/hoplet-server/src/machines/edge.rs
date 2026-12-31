//! The edge side of a machine's private gateway (`hoplet-agent`'s
//! `runtime::gateway`): TLS to the advertised address, the release's route name
//! as the server name, the advertised certificate as the only trust root and
//! the edge's own certificate as the client identity. Which gateway a machine
//! has is [`runtime_session::gateway`]'s answer: the operator-approved advert,
//! kept while the agent is offline.

use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use hoplet_agent_protocol::{GATEWAY_DOMAIN, GatewayAdvert};
use rustls::pki_types::{CertificateDer, pem::PemObject};

use super::runtime_session::{self, EdgeFiles};
use crate::state::AppState;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Everything needed to reach one release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    pub address: SocketAddr,
    pub server_name: String,
    /// The gateway certificate, DER.
    pub trusted: CertificateDer<'static>,
    /// PEM paths, read by this process and by the proxy.
    pub client_certificate: PathBuf,
    pub client_key: PathBuf,
}

/// The same ranges an agent agrees to listen on.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_loopback() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// Checks an advert, a route and the edge identity before any of them reaches
/// the proxy, which would reject every route over one bad file.
fn upstream(advert: &GatewayAdvert, files: &EdgeFiles, route_name: &str) -> Result<Upstream> {
    let label = route_name
        .strip_suffix(GATEWAY_DOMAIN)
        .and_then(|l| l.strip_suffix('.'));
    ensure!(
        label.is_some_and(|l| !l.is_empty()
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')),
        "{route_name:?} is not a gateway route name"
    );
    let address: SocketAddr = advert
        .address
        .parse()
        .context("the gateway address is not ip:port")?;
    ensure!(
        address.port() != 0 && is_private(address.ip()),
        "the gateway address {address} is not private"
    );
    let trusted = CertificateDer::from_pem_slice(advert.certificate_pem.as_bytes())
        .context("the gateway certificate is not valid PEM")?;
    files.fingerprint()?;
    Ok(Upstream {
        address,
        server_name: route_name.to_owned(),
        trusted,
        client_certificate: files.certificate.clone(),
        client_key: files.key.clone(),
    })
}

/// Where the proxy reaches `route_name` on a machine. Works without the agent's
/// control stream, so losing it does not take releases off the air.
pub fn route(state: &AppState, machine_id: &str, route_name: &str) -> Result<Upstream> {
    let advert = runtime_session::gateway(state, machine_id)?;
    let files = state
        .caches
        .machines
        .runtime
        .edge()
        .context("remote hosting is off")?;
    upstream(&advert, files, route_name)
}

/// Loads what [`route`] needs when the agent listener is not being started, so a
/// one-off proxy sync keeps the remote routes.
pub async fn load(state: &AppState) -> Result<()> {
    state
        .caches
        .machines
        .runtime
        .configure_edge(&state.config.data_dir, false)?;
    runtime_session::load_gateways(state).await
}

/// The same pinned mTLS transport serves health checks and held wake requests.
pub(crate) async fn client(target: &Upstream) -> Result<reqwest::Client> {
    let mut identity = tokio::fs::read(&target.client_certificate).await?;
    identity.push(b'\n');
    identity.extend(tokio::fs::read(&target.client_key).await?);
    let client = reqwest::Client::builder()
        .tls_certs_only([reqwest::Certificate::from_der(&target.trusted)?])
        .identity(reqwest::Identity::from_pem(&identity)?)
        .resolve(&target.server_name, target.address)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .http1_only()
        .timeout(PROBE_TIMEOUT)
        .build()?;
    Ok(client)
}

async fn request(target: &Upstream, path: &str) -> Result<()> {
    ensure!(path.starts_with('/'), "the probe path must start with /");
    let client = client(target).await?;
    let url = format!(
        "https://{}:{}{path}",
        target.server_name,
        target.address.port()
    );
    let response = client
        .get(url)
        .send()
        .await
        .context("the release is not reachable through its gateway")?;
    ensure!(
        !response.status().is_server_error(),
        "gateway probe returned HTTP {}",
        response.status()
    );
    Ok(())
}

/// Checks that `path` on a release answers through its machine's gateway,
/// before traffic is moved to it.
pub async fn probe(state: &AppState, machine_id: &str, route_name: &str, path: &str) -> Result<()> {
    request(&route(state, machine_id, route_name)?, path).await
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;
