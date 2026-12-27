//! `hoplet mcp remote policy <show|set>`: the scope policy of a connected app.
//!
//! The wire types are `hoplet_api::McpScopePolicy` and `UpdateMcpConnectionRequest`.
//! Every value is parsed through the same serde names the server uses, so a typo
//! fails here with the list of valid choices instead of reaching the server.

use std::io::Read;

use clap::Subcommand;
use hoplet_api::{
    McpActionRule, McpApprovalRules, McpCapability, McpConnection, McpEnvironment, McpPolicyPreset,
    McpScopePolicy, Project,
};

use super::parse_wire;
use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::output::{OutputOpts, label, parse_duration_secs, print_structured};

const PRESETS: &str = "observer, preview_sandbox, project_developer, custom";
const ENVIRONMENTS: &str = "preview, staging, production";
const RULES: &str = "block, require_approval, allow";
const CAPABILITIES: &str = "apps:read, apps:deploy, apps:restart, previews:manage, logs:read, \
env:read_keys, env:write, databases:read, databases:backup, databases:mutate, storage:manage, \
system:read";

#[derive(Subcommand)]
// `Set` carries every policy flag; boxing it would only shift the size cost to a heap allocation.
#[allow(clippy::large_enum_variant)]
pub enum PolicyCommand {
    /// Show a connected app's scope policy (`-o json` for the raw policy).
    Show {
        /// Connection id or unique name.
        connection: String,
    },
    /// Change a connected app's scope policy. Takes effect on its next request.
    ///
    /// Only the options you pass change. Non-custom presets set capabilities,
    /// environments and approvals on the server, so pair those flags with
    /// `--preset custom`. Use `--file` to send a complete policy as JSON.
    Set {
        /// Connection id or unique name.
        connection: String,
        /// Starting point: observer, preview_sandbox, project_developer, or custom.
        #[arg(long, value_name = "PRESET")]
        preset: Option<String>,
        /// Limit to these projects (name or id). Repeat for several.
        #[arg(long = "project", value_name = "PROJECT")]
        projects: Vec<String>,
        /// Allow every project (removes any project limit).
        #[arg(long, conflicts_with = "projects")]
        all_projects: bool,
        /// Environments in scope: preview, staging, production. Comma-separated or repeated.
        #[arg(long = "env", value_name = "ENV", value_delimiter = ',')]
        environments: Vec<String>,
        /// Capabilities, such as `apps:read,previews:manage`. Comma-separated or repeated.
        #[arg(long = "capability", value_name = "CAPABILITY", value_delimiter = ',')]
        capabilities: Vec<String>,
        /// Approval rule for destructive changes: block, require_approval, or allow.
        #[arg(long, value_name = "RULE")]
        destructive: Option<String>,
        /// Approval rule for production deploys: block, require_approval, or allow.
        #[arg(long, value_name = "RULE")]
        prod_deploy: Option<String>,
        /// Approval rule for raising a RAM limit: block, require_approval, or allow.
        #[arg(long, value_name = "RULE")]
        ram_increase: Option<String>,
        /// Largest RAM limit, in MB, of a preview this connection creates.
        #[arg(long, value_name = "MB")]
        preview_ram_mb: Option<u32>,
        /// Most previews this connection may have at once.
        #[arg(long, value_name = "N")]
        max_previews: Option<u32>,
        /// Stop the connection after this long from now (for example 7d, 30d), or `never`.
        #[arg(long, value_name = "DURATION")]
        expires: Option<String>,
        /// Read the whole policy as JSON from this file (`-` for stdin). Cannot be combined with other policy options.
        #[arg(long, value_name = "FILE")]
        file: Option<String>,
    },
}

pub async fn run(api: &Client, action: PolicyCommand, out: OutputOpts) -> CliResult<()> {
    match action {
        PolicyCommand::Show { connection } => {
            let conn = resolve(api, &connection).await?;
            if out.is_structured() {
                return print_structured(&conn.scope_policy, out.format);
            }
            print_policy_table(&conn);
            Ok(())
        }
        PolicyCommand::Set {
            connection,
            preset,
            projects,
            all_projects,
            environments,
            capabilities,
            destructive,
            prod_deploy,
            ram_increase,
            preview_ram_mb,
            max_previews,
            expires,
            file,
        } => {
            let conn = resolve(api, &connection).await?;
            let edit = PolicyEdit {
                preset,
                projects,
                all_projects,
                environments,
                capabilities,
                destructive,
                prod_deploy,
                ram_increase,
                preview_ram_mb,
                max_previews,
                expires,
            };
            let policy = match file {
                Some(path) => {
                    if !edit.is_empty() {
                        return Err(CliError::message(
                            "--file replaces the whole policy; drop the other policy options",
                        ));
                    }
                    let raw = read_input(&path)?;
                    serde_json::from_str::<McpScopePolicy>(&raw).map_err(|e| {
                        CliError::message(format!("`{path}` is not a valid scope policy: {e}"))
                    })?
                }
                None => apply_edit(api, conn.scope_policy.clone(), edit).await?,
            };
            let updated = api.update_mcp_access(&conn.id, conn.role, policy).await?;
            if out.is_structured() {
                return print_structured(&updated.scope_policy, out.format);
            }
            if out.is_name() {
                println!("{}", updated.id);
                return Ok(());
            }
            println!(
                "Updated policy for {} ({})",
                updated.name, updated.client_host
            );
            print_policy_table(&updated);
            Ok(())
        }
    }
}

async fn resolve(api: &Client, wanted: &str) -> CliResult<McpConnection> {
    let connections = api.list_mcp_connections().await?;
    super::mcp::resolve_connection(connections, wanted)
}

/// Read a flag value that may be a file path or `-` for stdin.
fn read_input(path: &str) -> CliResult<String> {
    if path == "-" {
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf)?;
        return Ok(buf);
    }
    Ok(std::fs::read_to_string(path)?)
}

/// The raw flag values from `policy set`, before they are checked against the policy.
struct PolicyEdit {
    preset: Option<String>,
    projects: Vec<String>,
    all_projects: bool,
    environments: Vec<String>,
    capabilities: Vec<String>,
    destructive: Option<String>,
    prod_deploy: Option<String>,
    ram_increase: Option<String>,
    preview_ram_mb: Option<u32>,
    max_previews: Option<u32>,
    expires: Option<String>,
}

impl PolicyEdit {
    fn touches_fixed_sections(&self) -> bool {
        !self.environments.is_empty()
            || !self.capabilities.is_empty()
            || self.destructive.is_some()
            || self.prod_deploy.is_some()
            || self.ram_increase.is_some()
    }

    fn is_empty(&self) -> bool {
        self.preset.is_none()
            && self.projects.is_empty()
            && !self.all_projects
            && !self.touches_fixed_sections()
            && self.preview_ram_mb.is_none()
            && self.max_previews.is_none()
            && self.expires.is_none()
    }
}

async fn apply_edit(
    api: &Client,
    base: Option<McpScopePolicy>,
    edit: PolicyEdit,
) -> CliResult<McpScopePolicy> {
    if edit.is_empty() {
        return Err(CliError::message(
            "nothing to change; pass at least one policy option or --file",
        ));
    }
    let mut policy = base.unwrap_or_else(|| McpScopePolicy {
        preset: McpPolicyPreset::Custom,
        project_ids: None,
        environments: Vec::new(),
        capabilities: Vec::new(),
        approvals: McpApprovalRules::default(),
        preview_ram_limit_mb: None,
        max_previews: None,
        expires_at: None,
    });

    if let Some(raw) = edit.preset.as_deref() {
        policy.preset = parse_wire::<McpPolicyPreset>("preset", raw, PRESETS)?;
    }
    if policy.preset != McpPolicyPreset::Custom && edit.touches_fixed_sections() {
        return Err(CliError::message(
            "this preset sets capabilities, environments and approval rules itself; \
             pass --preset custom to choose them, or drop those flags",
        ));
    }

    if edit.all_projects {
        policy.project_ids = None;
    } else if !edit.projects.is_empty() {
        let projects = api.list_projects().await?;
        let ids = edit
            .projects
            .iter()
            .map(|raw| resolve_project(&projects, raw).map(|p| p.id.clone()))
            .collect::<CliResult<Vec<_>>>()?;
        policy.project_ids = Some(ids);
    }

    if !edit.environments.is_empty() {
        policy.environments = edit
            .environments
            .iter()
            .map(|raw| parse_wire::<McpEnvironment>("environment", raw, ENVIRONMENTS))
            .collect::<CliResult<_>>()?;
    }
    if !edit.capabilities.is_empty() {
        policy.capabilities = edit
            .capabilities
            .iter()
            .map(|raw| parse_wire::<McpCapability>("capability", raw, CAPABILITIES))
            .collect::<CliResult<_>>()?;
    }
    if let Some(raw) = &edit.destructive {
        policy.approvals.destructive = parse_wire::<McpActionRule>("rule", raw, RULES)?;
    }
    if let Some(raw) = &edit.prod_deploy {
        policy.approvals.prod_deploy = parse_wire::<McpActionRule>("rule", raw, RULES)?;
    }
    if let Some(raw) = &edit.ram_increase {
        policy.approvals.ram_increase = parse_wire::<McpActionRule>("rule", raw, RULES)?;
    }
    if let Some(mb) = edit.preview_ram_mb {
        if mb == 0 {
            return Err(CliError::message("--preview-ram-mb must be greater than 0"));
        }
        policy.preview_ram_limit_mb = Some(mb);
    }
    if let Some(n) = edit.max_previews {
        if n == 0 {
            return Err(CliError::message("--max-previews must be at least 1"));
        }
        policy.max_previews = Some(n);
    }
    if let Some(raw) = edit.expires.as_deref() {
        policy.expires_at = if raw.trim().eq_ignore_ascii_case("never") {
            None
        } else {
            let secs = parse_duration_secs(raw)?.as_secs();
            let at = time::OffsetDateTime::now_utc() + time::Duration::seconds(secs as i64);
            Some(
                at.format(&time::format_description::well_known::Rfc3339)
                    .map_err(|e| CliError::message(format!("cannot format expiry: {e}")))?,
            )
        };
    }
    Ok(policy)
}

fn resolve_project<'a>(projects: &'a [Project], raw: &str) -> CliResult<&'a Project> {
    let needle = raw.trim();
    projects
        .iter()
        .find(|p| {
            p.id == needle
                || p.name.eq_ignore_ascii_case(needle)
                || p.slug.eq_ignore_ascii_case(needle)
        })
        .ok_or_else(|| {
            CliError::not_found(format!(
                "no project matching `{needle}`. List them with: hoplet projects ls"
            ))
        })
}

fn print_policy_table(conn: &McpConnection) {
    let Some(policy) = &conn.scope_policy else {
        println!("Access      role only ({})", label(&conn.role));
        println!("Policy      none; the role alone limits this app");
        return;
    };
    let projects = match &policy.project_ids {
        None => "all".to_string(),
        Some(ids) if ids.is_empty() => "none".to_string(),
        Some(ids) => ids.join(", "),
    };
    let environments = join_labels(&policy.environments);
    let capabilities = join_labels(&policy.capabilities);
    let rules = &policy.approvals;
    println!("Preset        {}", label(&policy.preset));
    println!("Projects      {projects}");
    println!(
        "Environments  {}",
        if environments.is_empty() {
            "-".into()
        } else {
            environments
        }
    );
    println!(
        "Capabilities  {}",
        if capabilities.is_empty() {
            "-".into()
        } else {
            capabilities
        }
    );
    println!("Destructive   {}", label(&rules.destructive));
    println!("Prod deploy   {}", label(&rules.prod_deploy));
    println!("RAM increase  {}", label(&rules.ram_increase));
    println!(
        "Preview RAM   {}",
        policy
            .preview_ram_limit_mb
            .map(|mb| format!("{mb} MB"))
            .unwrap_or_else(|| "no limit".into())
    );
    println!(
        "Max previews  {}",
        policy
            .max_previews
            .map(|n| n.to_string())
            .unwrap_or_else(|| "no limit".into())
    );
    println!(
        "Expires       {}",
        policy.expires_at.as_deref().unwrap_or("never")
    );
}

fn join_labels<T: serde::Serialize>(values: &[T]) -> String {
    values.iter().map(label).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_names_accept_hyphens_and_reject_unknowns() {
        let preset: McpPolicyPreset = parse_wire("preset", "preview-sandbox", PRESETS).unwrap();
        assert_eq!(preset, McpPolicyPreset::PreviewSandbox);
        let cap: McpCapability = parse_wire("capability", "previews:manage", CAPABILITIES).unwrap();
        assert_eq!(cap, McpCapability::PreviewsManage);
        let rule: McpActionRule = parse_wire("rule", "require-approval", RULES).unwrap();
        assert_eq!(rule, McpActionRule::RequireApproval);

        let err = parse_wire::<McpCapability>("capability", "apps:delete", CAPABILITIES)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("apps:delete") && err.contains("apps:read"),
            "{err}"
        );
        assert!(parse_wire::<McpEnvironment>("environment", "dev", ENVIRONMENTS).is_err());
    }
}
