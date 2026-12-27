//! `hoplet mcp` (stdio server) and `hoplet mcp remote <…>` management commands.

use clap::{Args, Subcommand, ValueEnum};
use hoplet_api::{McpConnection, RemoteMcpIssue, RemoteMcpStatus, Role};
use serde_json::json;

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::output::{
    OutputOpts, confirm, label, print_names, print_structured, relative_time, short, style_status,
    table,
};

const UNSUPPORTED_MSG: &str = "this server does not support remote MCP yet; update it";

#[derive(Args)]
pub struct McpArgs {
    #[command(subcommand)]
    pub command: Option<McpCommand>,
}

#[derive(Subcommand)]
pub enum McpCommand {
    /// Manage remote MCP access for ChatGPT, Gemini, Claude, and HTTP clients.
    Remote(RemoteArgs),
}

#[derive(Args)]
pub struct RemoteArgs {
    #[command(subcommand)]
    pub command: RemoteCommand,
}

#[derive(Subcommand)]
pub enum RemoteCommand {
    /// Show whether remote MCP is enabled, its URL, and any blocking issue.
    Status,
    /// Enable remote MCP (`/mcp`) and OAuth sign-in on this server.
    Enable,
    /// Disable remote MCP (`/mcp`) and OAuth sign-in on this server.
    Disable,
    /// List apps connected to remote MCP on your behalf.
    Connections,
    /// Change the access level of a connected app.
    Access {
        /// Connection id or unique name.
        connection: String,
        /// Access level (`viewer`, `developer`, or `admin`).
        #[arg(value_enum)]
        role: ConnectionRoleArg,
    },
    /// Show or change a connected app's scope policy (`policy show`, `policy set`).
    Policy {
        #[command(subcommand)]
        action: super::mcp_policy::PolicyCommand,
    },
    /// Disconnect an app and revoke all of its tokens.
    Revoke {
        /// Connection id or unique name.
        connection: String,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ConnectionRoleArg {
    Viewer,
    Developer,
    Admin,
}

impl From<ConnectionRoleArg> for Role {
    fn from(v: ConnectionRoleArg) -> Self {
        match v {
            ConnectionRoleArg::Viewer => Role::Viewer,
            ConnectionRoleArg::Developer => Role::Developer,
            ConnectionRoleArg::Admin => Role::Admin,
        }
    }
}

fn map_unsupported(err: CliError) -> CliError {
    match err {
        CliError::NotFound(_) => CliError::not_found(UNSUPPORTED_MSG),
        other => other,
    }
}

fn issue_copy(issue: RemoteMcpIssue) -> (&'static str, &'static str) {
    match issue {
        RemoteMcpIssue::NoDomain => (
            "No dashboard domain is set, so cloud apps such as ChatGPT cannot connect.",
            "Set a dashboard domain: hoplet network domain <host> --tls auto",
        ),
        RemoteMcpIssue::NoHttps => (
            "The dashboard domain uses plain HTTP, so cloud apps such as ChatGPT cannot connect.",
            "Turn on TLS for the dashboard domain: hoplet network domain <host> --tls auto",
        ),
        RemoteMcpIssue::NotPublic => (
            "Dashboard access is limited to LAN, tailnet, or this machine, so cloud apps such as ChatGPT cannot reach it.",
            "Set dashboard access to public for cloud apps: hoplet network access public",
        ),
        RemoteMcpIssue::PrivateCertificate => (
            "Cloud apps such as ChatGPT do not trust this certificate.",
            "Use automatic TLS: hoplet network domain <host> --tls auto",
        ),
        RemoteMcpIssue::Headless => (
            "Headless servers need the dashboard to approve connections.",
            "Use an API token instead.",
        ),
    }
}

fn print_status(status: &RemoteMcpStatus, out: OutputOpts) -> CliResult<()> {
    if out.is_structured() {
        return print_structured(status, out.format);
    }
    if out.is_name() {
        if status.enabled {
            println!("{}", status.url.as_deref().unwrap_or("enabled"));
        } else {
            println!("disabled");
        }
        return Ok(());
    }
    let state = if status.enabled {
        style_status("enabled")
    } else {
        style_status("disabled")
    };
    println!("Remote MCP  {state}");
    println!("URL         {}", status.url.as_deref().unwrap_or("-"));
    if let Some(issue) = status.issue {
        let (problem, fix) = issue_copy(issue);
        println!("Issue       {problem}");
        println!("Fix         {fix}");
    }
    Ok(())
}

pub(super) fn resolve_connection(
    connections: Vec<McpConnection>,
    raw: &str,
) -> CliResult<McpConnection> {
    let needle = raw.trim();
    if let Some(exact) = connections.iter().find(|c| c.id == needle) {
        return Ok(exact.clone());
    }
    let matches: Vec<_> = connections
        .into_iter()
        .filter(|c| {
            c.name.eq_ignore_ascii_case(needle) || (needle.len() >= 4 && c.id.ends_with(needle))
        })
        .collect();
    match matches.len() {
        0 => Err(CliError::not_found(format!(
            "no connected app matching `{needle}`. List them with: hoplet mcp remote connections"
        ))),
        1 => Ok(matches.into_iter().next().unwrap()),
        _ => Err(CliError::message(format!(
            "`{needle}` matches multiple connected apps; pass the full id"
        ))),
    }
}

pub async fn run_remote(api: &Client, args: RemoteArgs, out: OutputOpts) -> CliResult<()> {
    match args.command {
        RemoteCommand::Status => {
            let status = api.remote_mcp_status().await.map_err(map_unsupported)?;
            print_status(&status, out)?;
        }
        RemoteCommand::Enable => {
            let status = api.set_remote_mcp(true).await.map_err(map_unsupported)?;
            if out.is_structured() {
                return print_structured(&status, out.format);
            }
            if out.is_name() {
                println!("{}", status.url.as_deref().unwrap_or("enabled"));
                return Ok(());
            }
            println!("Remote MCP {}.", style_status("enabled"));
            if let Some(url) = &status.url {
                println!("URL: {url}");
                if let Some(issue) = status.issue {
                    let (problem, fix) = issue_copy(issue);
                    println!("Issue: {problem}");
                    println!("Fix: {fix}");
                } else {
                    println!(
                        "Next: paste this URL into ChatGPT, Gemini, or Claude, or run: claude mcp add --transport http hoplet {url}"
                    );
                }
            } else if let Some(issue) = status.issue {
                let (problem, fix) = issue_copy(issue);
                println!("Issue: {problem}");
                println!("Fix: {fix}");
            }
        }
        RemoteCommand::Disable => {
            if !out.yes {
                let connections = api.list_mcp_connections().await.map_err(map_unsupported)?;
                if !connections.is_empty() {
                    let noun = if connections.len() == 1 {
                        "connected app"
                    } else {
                        "connected apps"
                    };
                    confirm(
                        &format!(
                            "Disable remote MCP? {} {noun} will stop working until you turn it back on.",
                            connections.len()
                        ),
                        out.yes,
                    )?;
                }
            }
            let status = api.set_remote_mcp(false).await.map_err(map_unsupported)?;
            if out.is_structured() {
                return print_structured(&status, out.format);
            }
            if out.is_name() {
                println!("disabled");
                return Ok(());
            }
            println!("Remote MCP {}.", style_status("disabled"));
        }
        RemoteCommand::Connections => {
            let connections = api.list_mcp_connections().await.map_err(map_unsupported)?;
            if out.is_structured() {
                return print_structured(&connections, out.format);
            }
            if out.is_name() {
                let ids: Vec<String> = connections.iter().map(|c| c.id.clone()).collect();
                print_names(&ids);
                return Ok(());
            }
            let rows = connections
                .iter()
                .map(|c| {
                    vec![
                        c.name.clone(),
                        c.client_host.clone(),
                        label(&c.role),
                        c.last_used_at
                            .as_deref()
                            .map(relative_time)
                            .unwrap_or_else(|| "never".into()),
                        if out.wide { c.id.clone() } else { short(&c.id) },
                    ]
                })
                .collect();
            table(
                &["NAME", "HOST", "ACCESS", "LAST USED", "ID"],
                rows,
                Some("No connected apps yet."),
                out.wide,
            );
        }
        RemoteCommand::Access { connection, role } => {
            let connections = api.list_mcp_connections().await.map_err(map_unsupported)?;
            let target = resolve_connection(connections, &connection)?;
            let updated = api.update_mcp_connection(&target.id, role.into()).await?;
            if out.is_structured() {
                return print_structured(&updated, out.format);
            }
            if out.is_name() {
                println!("{}", updated.id);
                return Ok(());
            }
            println!(
                "Updated {} ({}) to {}",
                updated.name,
                updated.client_host,
                label(&updated.role)
            );
        }
        RemoteCommand::Policy { action } => {
            super::mcp_policy::run(api, action, out).await?;
        }
        RemoteCommand::Revoke { connection } => {
            let connections = api.list_mcp_connections().await.map_err(map_unsupported)?;
            let target = resolve_connection(connections, &connection)?;
            confirm(
                &format!("Disconnect {} ({})?", target.name, target.client_host),
                out.yes,
            )?;
            api.revoke_mcp_connection(&target.id).await?;
            if out.is_structured() {
                return print_structured(
                    &json!({
                        "revoked": target.id,
                        "name": target.name,
                        "client_host": target.client_host,
                    }),
                    out.format,
                );
            }
            if out.is_name() {
                println!("{}", target.id);
                return Ok(());
            }
            println!("Disconnected {} ({})", target.name, short(&target.id));
        }
    }
    Ok(())
}
