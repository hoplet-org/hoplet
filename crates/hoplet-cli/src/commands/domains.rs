//! `hoplet domains ls|add|rm`.

use clap::{Args, Subcommand, ValueEnum};
use hoplet_api::{Access, AddDomainRequest, TlsMode};
use serde_json::json;

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::ops;
use crate::output::{
    OutputOpts, confirm, domain_url, label, print_names, print_structured, relative_time, table,
};

#[derive(Args)]
pub struct DomainsArgs {
    #[command(subcommand)]
    pub command: DomainsCommand,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum TlsArg {
    Auto,
    Internal,
    Off,
    Tailscale,
}

impl From<TlsArg> for TlsMode {
    fn from(v: TlsArg) -> Self {
        match v {
            TlsArg::Auto => TlsMode::Auto,
            TlsArg::Internal => TlsMode::Internal,
            TlsArg::Off => TlsMode::Off,
            TlsArg::Tailscale => TlsMode::Tailscale,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum AccessArg {
    Public,
    Lan,
    Tailscale,
    Local,
}

impl From<AccessArg> for Access {
    fn from(v: AccessArg) -> Self {
        match v {
            AccessArg::Public => Access::Public,
            AccessArg::Lan => Access::Lan,
            AccessArg::Tailscale => Access::Tailscale,
            AccessArg::Local => Access::Local,
        }
    }
}

#[derive(Subcommand)]
pub enum DomainsCommand {
    /// List domains attached to an app.
    Ls {
        /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
        app: Option<String>,
    },
    /// Attach a domain to an app.
    Add {
        /// App name, `project/app`, or id.
        app: String,
        /// Hostname to route (e.g. `app.example.com`).
        host: String,
        /// TLS certificate mode.
        #[arg(long, value_enum, default_value_t = TlsArg::Auto)]
        tls: TlsArg,
        /// Who may reach this domain.
        #[arg(long, value_enum, default_value_t = AccessArg::Public)]
        access: AccessArg,
        /// Optional custom listener port (1024–65535).
        #[arg(long)]
        port: Option<u16>,
        /// URL path prefix to match (default `/`, e.g. `/api`).
        #[arg(long, default_value = "/")]
        path: String,
        /// Strip the matched path prefix before forwarding upstream.
        #[arg(long)]
        strip_path: bool,
        /// Optional internal path prefix to prepend after stripping.
        #[arg(long)]
        internal_path: Option<String>,
        /// Container port to forward traffic to (defaults to app port).
        #[arg(long)]
        container_port: Option<u16>,
        /// Docker Compose service name to route this domain to.
        #[arg(long)]
        service: Option<String>,
    },
    /// Remove a domain from an app (by hostname or domain id).
    Rm {
        /// App name, `project/app`, or id.
        app: String,
        /// Domain hostname or id.
        domain: String,
        /// Disambiguate when multiple routes share a hostname by listener port.
        #[arg(long)]
        port: Option<u16>,
        /// Disambiguate when multiple routes share a hostname by path prefix (e.g. `/api`).
        #[arg(long)]
        path: Option<String>,
    },
}

fn format_domain_display(d: &hoplet_api::Domain) -> String {
    let base = match d.port {
        Some(p) => format!("{}:{p}", domain_url(&d.host, d.tls_mode == TlsMode::Off)),
        None => domain_url(&d.host, d.tls_mode == TlsMode::Off),
    };
    if d.path != "/" && !d.path.is_empty() {
        format!("{base}{}", d.path)
    } else {
        base
    }
}

pub async fn run(api: &Client, args: DomainsArgs, out: OutputOpts) -> CliResult<()> {
    match args.command {
        DomainsCommand::Ls { app } => {
            let app = ops::apps::resolve_app_or_linked(api, app.as_deref()).await?;
            let domains = api.list_domains(&app.id).await?;
            if out.is_structured() {
                return print_structured(&domains, out.format);
            }
            if out.is_name() {
                let names: Vec<String> = domains.iter().map(|d| d.host.clone()).collect();
                print_names(&names);
                return Ok(());
            }
            let rows = domains
                .iter()
                .map(|d| {
                    let base = match d.port {
                        Some(p) => {
                            format!("{}:{p}", domain_url(&d.host, d.tls_mode == TlsMode::Off))
                        }
                        None => domain_url(&d.host, d.tls_mode == TlsMode::Off),
                    };
                    let host_display = if d.path != "/" && !d.path.is_empty() {
                        format!("{base}{}", d.path)
                    } else {
                        base
                    };
                    let target_port = d.container_port.unwrap_or(app.port);
                    let target = match d.service_name.as_deref() {
                        Some(svc) => format!("{svc}:{target_port}"),
                        None => format!(":{target_port}"),
                    };
                    vec![
                        host_display,
                        target,
                        if d.strip_path {
                            "strip".into()
                        } else {
                            "—".into()
                        },
                        label(&d.tls_mode),
                        label(&d.access),
                        relative_time(&d.created_at),
                        d.id.clone(),
                    ]
                })
                .collect();
            table(
                &["URL", "TARGET", "PATH", "TLS", "ACCESS", "CREATED", "ID"],
                rows,
                Some(&format!(
                    "No domains on {}. Add one with: hoplet domains add {} <host>",
                    app.name, app.name
                )),
                out.wide,
            );
        }
        DomainsCommand::Add {
            app,
            host,
            tls,
            access,
            port,
            path,
            strip_path,
            internal_path,
            container_port,
            service,
        } => {
            let app = ops::apps::resolve_app(api, &app).await?;
            let created = api
                .add_domain(
                    &app.id,
                    &AddDomainRequest {
                        host,
                        tls_mode: tls.into(),
                        access: access.into(),
                        port,
                        path: Some(path),
                        strip_path,
                        internal_path,
                        container_port,
                        service_name: service,
                    },
                )
                .await?;
            if out.is_structured() {
                return print_structured(&created, out.format);
            }
            if out.is_name() {
                println!("{}", created.host);
                return Ok(());
            }
            println!("Added {} to {}", format_domain_display(&created), app.name);
            if let Some(warn) = &created.proxy_warning {
                eprintln!("Warning: {warn}");
            }
        }
        DomainsCommand::Rm {
            app,
            domain,
            port,
            path,
        } => {
            let app = ops::apps::resolve_app(api, &app).await?;
            let domains = api.list_domains(&app.id).await?;
            let target = if let Some(exact) = domains.iter().find(|d| d.id == domain) {
                exact.clone()
            } else {
                let norm_path = path.as_deref().map(|p| {
                    let trimmed = p.trim().trim_end_matches('/');
                    if trimmed.is_empty() || trimmed == "/" {
                        "/".to_string()
                    } else if trimmed.starts_with('/') {
                        trimmed.to_string()
                    } else {
                        format!("/{trimmed}")
                    }
                });
                let matches: Vec<_> = domains
                    .into_iter()
                    .filter(|d| {
                        d.host.eq_ignore_ascii_case(&domain)
                            && port.is_none_or(|p| d.port == Some(p))
                            && norm_path.as_deref().is_none_or(|p| d.path == p)
                    })
                    .collect();
                match matches.len() {
                    0 => {
                        return Err(CliError::not_found(format!(
                            "no domain `{domain}` on {}",
                            app.name
                        )));
                    }
                    1 => matches.into_iter().next().unwrap(),
                    _ => {
                        let choices: Vec<String> = matches
                            .iter()
                            .map(|d| format!("  {} ({})", d.id, format_domain_display(d)))
                            .collect();
                        return Err(CliError::message(format!(
                            "multiple routes match `{domain}` on {}; pass the domain id or --port/--path:\n{}",
                            app.name,
                            choices.join("\n")
                        )));
                    }
                }
            };
            let display = format_domain_display(&target);
            confirm(
                &format!("Remove domain {display} from {}?", app.name),
                out.yes,
            )?;
            api.delete_domain(&app.id, &target.id).await?;
            if out.is_structured() {
                return print_structured(
                    &json!({
                        "app": app.name,
                        "deleted": target.host,
                        "id": target.id,
                    }),
                    out.format,
                );
            }
            if out.is_name() {
                println!("{}", target.host);
                return Ok(());
            }
            println!("Removed {display} from {}", app.name);
        }
    }
    Ok(())
}
