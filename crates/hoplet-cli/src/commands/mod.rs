//! Top-level CLI subcommand definitions and dispatch.

pub mod adopt;
pub mod alerts;
pub mod approvals;
pub mod apps;
pub mod audit;
pub mod auth;
pub mod automations;
pub mod backup;
pub mod catalog;
pub mod completions;
pub mod context;
pub mod databases;
pub mod deploy;
pub mod deployments;
pub mod devices;
pub mod domains;
pub mod env;
pub mod exec;
pub mod github;
pub mod link;
pub mod logs;
pub mod machines;
pub mod mcp;
pub mod mcp_policy;
pub mod members;
pub mod metrics;
pub mod migrate;
pub mod migrate_journal;
pub mod network;
pub mod open;
pub mod projects;
pub mod setup;
pub mod snapshot;
pub mod spec;
pub mod status;
pub mod storage;
pub mod telemetry;
pub mod tokens;
pub mod up;
pub mod webhook;

use clap::Subcommand;
use serde::de::DeserializeOwned;

/// Accept the wire name (`preview_sandbox`, `apps:read`) and the hyphenated
/// spelling (`preview-sandbox`), and say which values are valid when neither matches.
pub(crate) fn parse_wire<T: DeserializeOwned>(
    kind: &str,
    raw: &str,
    valid: &str,
) -> crate::error::CliResult<T> {
    let normalized = raw.trim().to_ascii_lowercase().replace('-', "_");
    serde_json::from_value(serde_json::Value::String(normalized)).map_err(|_| {
        crate::error::CliError::message(format!("unknown {kind} `{raw}`; expected one of: {valid}"))
    })
}

#[derive(Subcommand)]
pub enum Command {
    /// Initialize a freshly installed (or headless) Hoplet server without a browser.
    Setup(setup::SetupArgs),
    /// Save a server and API token as a context, and switch to it.
    Login(auth::LoginArgs),
    /// Remove a context and its stored token (optionally revoking it on the server).
    Logout(auth::LogoutArgs),
    /// Manage saved server contexts (`use`, `current`, `rename`).
    Context(context::ContextArgs),
    /// Link the current directory to a Hoplet app via `hoplet.toml`.
    Link(link::LinkArgs),
    /// Detect framework/runtime and write a `hoplet.toml` v2 topology file (or pull an existing project with `--from`).
    Init(spec::InitArgs),
    /// Show the planned diff, RAM budget, and validation checks for `hoplet.toml`.
    Plan(spec::PlanArgs),
    /// Apply `hoplet.toml` changes to the server transactionally.
    Apply(spec::ApplyArgs),
    /// Pull server topology changes back into `hoplet.toml` preserving comments and formatting.
    Pull(spec::PullArgs),
    /// Show local, remote, and live runtime drift for this project.
    Drift(spec::DriftArgs),
    /// List, approve, or reject pending spec plans (`ls`, `approve`, `reject`).
    Plans(spec::PlansArgs),
    /// Inspect or revert project spec revisions (`ls`, `show`, `revert`).
    Revisions(spec::RevisionsArgs),
    /// Manage project-scoped `vault:` secrets (`set`, `ls`, `rm`).
    Secrets(spec::SecretsArgs),
    /// Manage ephemeral preview deployments (`ls`, `open`, `rm`).
    Previews(spec::PreviewsArgs),
    /// Validate, migrate (v1 → v2), or print the JSON Schema for `hoplet.toml`.
    Config(spec::ConfigArgs),
    /// Export portable artifacts from `hoplet.toml` (`quadlet`).
    Export(spec::ExportArgs),
    /// Manage local deploy caches (`prune`).
    Cache(spec::CacheArgs),
    /// Open an app's URL (or the Hoplet dashboard) in your browser.
    Open(open::OpenArgs),
    /// Show who you are and how the server is doing.
    Status,
    /// Show or update server addresses, dashboard domain, and access mode.
    Network(network::NetworkArgs),
    /// Manage projects (`ls`, `create`, `rename`, `rm`).
    Projects(projects::ProjectsArgs),
    /// Manage apps (`ls`, `show`, `create`, `set`, `rm`).
    Apps(apps::AppsArgs),
    /// Deploy an app and follow the build log.
    Deploy(deploy::DeployArgs),
    /// Deploy a local directory or pre-compiled Linux binary directly without Git.
    Up(up::UpArgs),
    /// Discover and adopt running Docker/Podman containers into Hoplet with zero downtime.
    Adopt(adopt::AdoptArgs),
    /// Assess and plan a move without changing anything, or follow a server's migration runs.
    #[command(subcommand)]
    Migrate(migrate::Action),
    /// Browse and deploy curated one-click apps (`ls`, `deploy`).
    Catalog(catalog::CatalogArgs),
    /// Start a stopped app.
    Start(deploy::StartArgs),
    /// Restart an app with zero-downtime swap.
    Restart(deploy::RestartArgs),
    /// Roll an app back to an earlier deployment.
    Rollback(deploy::RollbackArgs),
    /// Stop an app.
    Stop(deploy::StopArgs),
    /// Wake a sleeping (scale-to-zero) app.
    Wake(deploy::WakeArgs),
    /// Inspect, stream, or cancel deployments.
    Deployments(deployments::DeploymentsArgs),
    /// Stream or query an app's container logs.
    Logs(logs::LogsArgs),
    /// Open an interactive shell inside a running app container.
    Exec(exec::ExecArgs),
    /// Manage an app's environment variables (`ls`, `set`, `get`, `rm`, `import`, `pull`, `diff`).
    Env(env::EnvArgs),
    /// Manage an app's custom domains (`ls`, `add`, `rm`).
    Domains(domains::DomainsArgs),
    /// Manage databases (`ls`, `engines`, `create`, `show`, `start`, `stop`, `rm`, `url`, `connect`, `import`).
    #[command(alias = "databases")]
    Db(databases::DbArgs),
    /// Manage database backups (`ls`, `create`, `download`, `restore`, `import`, `rm`).
    #[command(alias = "backups")]
    Backup(backup::BackupArgs),
    /// Copy backups off-site to an S3-compatible bucket (`status`, `connect`, `check`, `ls`, `rm`, `key`, `disconnect`).
    Storage(storage::StorageArgs),
    /// Export, inspect, or restore a full portable snapshot of a Hoplet server.
    Snapshot(snapshot::SnapshotArgs),
    /// Show CPU, memory, and network metrics for the server, an app, or a database.
    Metrics(metrics::MetricsArgs),
    /// Live overview of server load, running apps, and databases.
    Top(metrics::TopArgs),
    /// Manage your API tokens (`ls`, `create`, `revoke`).
    Tokens(tokens::TokensArgs),
    /// Manage build machines (`list`, `show`, `add`, `invite`, `drain`, `resume`, `revoke`).
    #[command(visible_alias = "machines")]
    Machine(machines::MachinesArgs),
    /// Pair and manage Hoplet Desktop / mobile devices (`pair`, `ls`, `revoke`).
    Devices(devices::DevicesArgs),
    /// Manage organization members and roles (`ls`, `add`, `role`, `rm`, `reset-password`).
    Members(members::MembersArgs),
    /// View the organization's audit log.
    Audit(audit::AuditArgs),
    /// Manage alert channels (`ls`, `add`, `set`, `rm`, `test`).
    Alerts(alerts::AlertsArgs),
    /// Manage automation webhooks that wake an agent or GitHub workflow (`ls`, `show`, `add`, `set`, `rm`, `test`, `logs`).
    #[command(alias = "automation")]
    Automations(automations::AutomationsArgs),
    /// Approve or reject a pending plan from the terminal, with an optional reason (`show`, `approve`, `reject`).
    Approvals(approvals::ApprovalsArgs),
    /// Inspect or rotate an app's push-to-deploy webhook.
    Webhook(webhook::WebhookArgs),
    /// Inspect the organization's GitHub App and repositories.
    Github(github::GithubArgs),
    /// See or change whether this CLI sends anonymous usage reports (`status`, `on`, `off`, `show`).
    Telemetry(telemetry::TelemetryArgs),
    /// Generate shell completion scripts.
    Completions(completions::CompletionsArgs),
    /// Run a Model Context Protocol server on stdio, or manage remote MCP (`remote`).
    Mcp(mcp::McpArgs),
}
