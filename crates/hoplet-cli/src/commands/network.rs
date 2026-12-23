//! `hoplet network` — inspect and manage server addresses, dashboard domain, and access mode.

use clap::{Args, Subcommand};
use hoplet_api::{Access, DashboardAccessRequest, DashboardDomainRequest, NetworkInfo, TlsMode};

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::output::{OutputOpts, print_structured};

#[derive(Args)]
pub struct NetworkArgs {
    #[command(subcommand)]
    pub action: Option<NetworkAction>,
}

#[derive(Subcommand)]
pub enum NetworkAction {
    /// Show server addresses, Tailscale state, dashboard domain, and access mode (default).
    Show,
    /// Set who may reach the dashboard and API (`public`, `lan`, `tailscale`, or `local`).
    Access {
        #[arg(value_parser = ["public", "lan", "tailscale", "local"])]
        mode: String,
    },
    /// Set or clear the dashboard's custom domain and HTTPS mode.
    Domain {
        /// Hostname or IP (e.g. hoplet.example.com). Omit with `--clear`.
        #[arg(required_unless_present = "clear")]
        host: Option<String>,
        /// HTTPS mode: auto, internal, tailscale, or off.
        #[arg(long, default_value = "auto", value_parser = ["auto", "internal", "tailscale", "off"])]
        tls: String,
        /// Clear the custom dashboard domain and revert to plain HTTP.
        #[arg(long, conflicts_with = "host")]
        clear: bool,
    },
}

fn parse_access(s: &str) -> CliResult<Access> {
    match s {
        "public" => Ok(Access::Public),
        "lan" => Ok(Access::Lan),
        "tailscale" => Ok(Access::Tailscale),
        "local" => Ok(Access::Local),
        other => Err(CliError::message(format!("invalid access mode '{other}'"))),
    }
}

fn parse_tls(s: &str) -> CliResult<TlsMode> {
    match s {
        "auto" => Ok(TlsMode::Auto),
        "internal" => Ok(TlsMode::Internal),
        "tailscale" => Ok(TlsMode::Tailscale),
        "off" => Ok(TlsMode::Off),
        other => Err(CliError::message(format!("invalid TLS mode '{other}'"))),
    }
}

fn tls_label(t: TlsMode) -> &'static str {
    match t {
        TlsMode::Auto => "auto",
        TlsMode::Internal => "internal",
        TlsMode::Tailscale => "tailscale",
        TlsMode::Off => "off",
    }
}

fn print_network(info: &NetworkInfo, out: OutputOpts) -> CliResult<()> {
    if out.is_structured() {
        return print_structured(info, out.format);
    }
    if out.is_name() {
        if let Some(d) = &info.dashboard_domain {
            println!("{}", d.host);
        } else if let Some(ip) = &info.public_ip {
            println!("{ip}");
        }
        return Ok(());
    }
    println!(
        "Public IP  {}",
        info.public_ip.as_deref().unwrap_or("Not detected")
    );
    if info.lan_addresses.is_empty() {
        println!("LAN        None found");
    } else {
        println!("LAN        {}", info.lan_addresses.join(", "));
    }
    match &info.tailscale {
        Some(ts) => {
            let mut parts = Vec::new();
            if let Some(dns) = &ts.dns_name {
                parts.push(dns.clone());
            }
            parts.extend(ts.addresses.iter().cloned());
            println!("Tailscale  {}", parts.join(", "));
        }
        None => println!("Tailscale  Not running"),
    }
    println!(
        "Your IP    {}",
        info.your_address.as_deref().unwrap_or("unknown")
    );
    println!("Access     {}", info.dashboard_access.as_str());
    match &info.dashboard_domain {
        Some(d) => {
            let scheme = if d.tls_mode == TlsMode::Off {
                "http"
            } else {
                "https"
            };
            println!(
                "Domain     {scheme}://{} (TLS: {})",
                d.host,
                tls_label(d.tls_mode)
            );
        }
        None => println!("Domain     None (plain HTTP on server addresses)"),
    }
    Ok(())
}

pub async fn run(api: &Client, args: NetworkArgs, out: OutputOpts) -> CliResult<()> {
    match args.action.unwrap_or(NetworkAction::Show) {
        NetworkAction::Show => {
            let info = api.network().await?;
            print_network(&info, out)
        }
        NetworkAction::Access { mode } => {
            let access = parse_access(&mode)?;
            let info = api
                .set_dashboard_access(&DashboardAccessRequest { access })
                .await?;
            print_network(&info, out)
        }
        NetworkAction::Domain { host, tls, clear } => {
            let tls_mode = parse_tls(&tls)?;
            let info = api
                .set_dashboard_domain(&DashboardDomainRequest {
                    host: if clear { None } else { host },
                    tls_mode: Some(tls_mode),
                })
                .await?;
            print_network(&info, out)
        }
    }
}
