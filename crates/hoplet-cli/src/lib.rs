//! `hoplet`: operate a Hoplet server from the terminal.
//!
//! The CLI is a thin client over the same HTTP API the dashboard uses. Both
//! interactive subcommands and `hoplet mcp` share [`api`] and [`ops`].

pub use hoplet_mcp::{api, error};
pub mod commands;
pub mod config;
pub mod link;
pub mod mcp;
pub mod ops;
pub mod output;
pub mod telemetry;

use clap::Parser;

use api::Client;
use commands::Command;
use config::{Config, ResolveOptions};
use error::CliResult;
use mcp::ClientSource;
use output::{OutputFormat, OutputOpts};

#[derive(Parser)]
#[command(
    name = "hoplet",
    version,
    about = "Operate a Hoplet server from the terminal"
)]
pub struct Cli {
    /// Use this saved context instead of the current one.
    #[arg(long, global = true, env = "HOPLET_CONTEXT")]
    pub context: Option<String>,
    /// Target this server URL directly (pair with HOPLET_TOKEN for stateless CI use).
    #[arg(long, global = true, env = "HOPLET_URL")]
    pub server: Option<String>,
    /// Allow plain http:// to a server that is not on this machine.
    #[arg(long, global = true, env = "HOPLET_INSECURE")]
    pub insecure: bool,
    /// Print JSON instead of tables (shorthand for `-o json`).
    #[arg(long, global = true)]
    pub json: bool,
    /// Output format: table, json, yaml, or name.
    #[arg(short = 'o', long = "output", global = true, value_enum)]
    pub output: Option<OutputFormat>,
    /// Do not truncate table columns to terminal width.
    #[arg(long, global = true)]
    pub wide: bool,
    /// Skip interactive confirmation prompts for destructive operations.
    #[arg(short = 'y', long = "yes", global = true)]
    pub yes: bool,
    /// Log HTTP requests and timing to stderr.
    #[arg(short = 'v', long = "verbose", alias = "debug", global = true)]
    pub verbose: bool,
    #[command(subcommand)]
    pub command: Command,
}

impl Cli {
    pub fn output_opts(&self) -> OutputOpts {
        let format = if self.json {
            OutputFormat::Json
        } else {
            self.output.unwrap_or(OutputFormat::Table)
        };
        OutputOpts {
            format,
            wide: self.wide,
            yes: self.yes,
        }
    }
}

pub async fn run(cli: Cli) -> CliResult<()> {
    let out = cli.output_opts();
    let verbose = cli.verbose;

    match cli.command {
        // The journal lives on a server; the rest of `migrate` works without one.
        Command::Migrate(action) if !matches!(action, commands::migrate::Action::Journal(_)) => {
            commands::migrate::run(action, out).await
        }
        Command::Completions(args) => {
            commands::completions::run(args);
            Ok(())
        }
        Command::Telemetry(args) => commands::telemetry::run(args, out).await,
        Command::Config(args) => commands::spec::run_config(args, out),
        Command::Export(args) => commands::spec::run_export(args, out),
        Command::Cache(args) => commands::spec::run_cache(args, out),
        Command::Init(args) if args.from.is_none() => {
            commands::spec::run_init(None, args, out).await
        }
        Command::Mcp(args) if args.command.is_none() => {
            let token = std::env::var("HOPLET_TOKEN").ok();
            mcp::serve(ClientSource {
                context: cli.context,
                server: cli.server,
                token,
                insecure: cli.insecure,
            })
            .await
        }
        Command::Setup(args) => {
            let mut config = Config::load()?;
            commands::setup::run(&mut config, args, cli.insecure, verbose, out).await
        }
        Command::Login(args) => {
            let mut config = Config::load()?;
            commands::auth::run_login(&mut config, args, cli.insecure, verbose, out).await
        }
        Command::Logout(args) => {
            let mut config = Config::load()?;
            commands::auth::run_logout(&mut config, args, cli.context.as_deref(), verbose, out)
                .await
        }
        Command::Context(args) => {
            let mut config = Config::load()?;
            commands::context::run(&mut config, args, out)
        }
        command => {
            let config = Config::load()?;
            let env_token = std::env::var("HOPLET_TOKEN").ok();
            let node_override = match &command {
                Command::Up(a) => a.node.as_deref(),
                Command::Adopt(a) => a.node.as_deref(),
                Command::Snapshot(a) => a.node.as_deref(),
                _ => None,
            };
            let (resolved_context, resolved_server) = resolve_node_override(
                &config,
                node_override,
                cli.context.as_deref(),
                cli.server.as_deref(),
            );
            let ctx = config.resolve_with(&ResolveOptions {
                context: resolved_context,
                server: resolved_server,
                token: env_token.as_deref(),
                insecure: cli.insecure,
            })?;
            let api = Client::with_options(ctx, verbose, !out.is_structured())?;
            match command {
                Command::Migrate(commands::migrate::Action::Journal(action)) => {
                    commands::migrate_journal::run(&api, action, out).await
                }
                Command::Status => commands::status::run(&api, out).await,
                Command::Network(args) => commands::network::run(&api, args, out).await,
                Command::Projects(args) => commands::projects::run(&api, args, out).await,
                Command::Apps(args) => commands::apps::run(&api, args, out).await,
                Command::Deploy(args) => commands::deploy::run_deploy(&api, args, out).await,
                Command::Up(args) => commands::up::run(&api, args, out).await,
                Command::Adopt(args) => commands::adopt::run(&api, args, out).await,
                Command::Catalog(args) => commands::catalog::run(&api, args, out).await,
                Command::Start(args) => commands::deploy::run_start(&api, args, out).await,
                Command::Restart(args) => commands::deploy::run_restart(&api, args, out).await,
                Command::Rollback(args) => commands::deploy::run_rollback(&api, args, out).await,
                Command::Stop(args) => commands::deploy::run_stop(&api, args, out).await,
                Command::Wake(args) => commands::deploy::run_wake(&api, args, out).await,
                Command::Deployments(args) => commands::deployments::run(&api, args, out).await,
                Command::Logs(args) => commands::logs::run(&api, args, out).await,
                Command::Exec(args) => commands::exec::run(&api, args).await,
                Command::Env(args) => commands::env::run(&api, args, out).await,
                Command::Domains(args) => commands::domains::run(&api, args, out).await,
                Command::Db(args) => commands::databases::run(&api, args, out).await,
                Command::Backup(args) => commands::backup::run(&api, args, out).await,
                Command::Storage(args) => commands::storage::run(&api, args, out).await,
                Command::Snapshot(args) => commands::snapshot::run(&api, args, out).await,
                Command::Metrics(args) => commands::metrics::run_metrics(&api, args, out).await,
                Command::Top(args) => commands::metrics::run_top(&api, args, out).await,
                Command::Tokens(args) => commands::tokens::run(&api, args, out).await,
                Command::Devices(args) => commands::devices::run(&api, args, out).await,
                Command::Machine(args) => commands::machines::run(&api, args, out).await,
                Command::Members(args) => commands::members::run(&api, args, out).await,
                Command::Audit(args) => commands::audit::run(&api, args, out).await,
                Command::Alerts(args) => commands::alerts::run(&api, args, out).await,
                Command::Automations(args) => commands::automations::run(&api, args, out).await,
                Command::Approvals(args) => commands::approvals::run(&api, args, out).await,
                Command::Webhook(args) => commands::webhook::run(&api, args, out).await,
                Command::Github(args) => commands::github::run(&api, args, out).await,
                Command::Link(args) => {
                    let active_context = cli.context.or(config.current);
                    commands::link::run(&api, args, active_context, out).await
                }
                Command::Init(args) => commands::spec::run_init(Some(&api), args, out).await,
                Command::Plan(args) => commands::spec::run_plan(&api, args, out).await,
                Command::Apply(args) => commands::spec::run_apply(&api, args, out).await,
                Command::Pull(args) => commands::spec::run_pull(&api, args, out).await,
                Command::Drift(args) => commands::spec::run_drift(&api, args, out).await,
                Command::Plans(args) => commands::spec::run_plans(&api, args, out).await,
                Command::Revisions(args) => commands::spec::run_revisions(&api, args, out).await,
                Command::Secrets(args) => commands::spec::run_secrets(&api, args, out).await,
                Command::Previews(args) => commands::spec::run_previews(&api, args, out).await,
                Command::Open(args) => commands::open::run(&api, args, out).await,
                Command::Mcp(args) => match args.command {
                    Some(commands::mcp::McpCommand::Remote(remote)) => {
                        commands::mcp::run_remote(&api, remote, out).await
                    }
                    None => unreachable!(),
                },
                Command::Setup(_)
                | Command::Login(_)
                | Command::Logout(_)
                | Command::Migrate(_)
                | Command::Context(_)
                | Command::Completions(_)
                | Command::Telemetry(_)
                | Command::Config(_)
                | Command::Export(_)
                | Command::Cache(_) => unreachable!(),
            }
        }
    }
}

/// Resolves `--node <vm>` as either a saved context name or a direct server URL.
pub fn resolve_node_override<'a>(
    config: &Config,
    node: Option<&'a str>,
    cli_context: Option<&'a str>,
    cli_server: Option<&'a str>,
) -> (Option<&'a str>, Option<&'a str>) {
    let Some(n) = node.map(str::trim).filter(|s| !s.is_empty()) else {
        return (cli_context, cli_server);
    };
    if config.contexts.contains_key(n) {
        (Some(n), None)
    } else if n.contains("://") || n.contains('.') || n.contains(':') {
        (None, Some(n))
    } else {
        // Treat unknown bare names as context names so Config::resolve reports a crisp context error.
        (Some(n), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_without_conflicts() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
