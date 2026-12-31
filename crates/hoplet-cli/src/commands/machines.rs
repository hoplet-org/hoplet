//! `hoplet machine [list|show|add|invite|drain|resume|revoke|grants|grant|ungrant]`.

use clap::{Args, Subcommand, ValueEnum};
use hoplet_api::{
    CreateMachineRequest, Machine, MachineInvitation, MachineProject, MachineRole, Project,
};

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::output::{
    OutputOpts, bytes, confirm, label, print_structured, relative_time, short, style_status, table,
};

#[derive(Args)]
pub struct MachinesArgs {
    #[command(subcommand)]
    pub command: Option<MachinesCommand>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum MachineRoleArg {
    /// Run builds for this workspace.
    Build,
    /// Host HTTP services through a private gateway.
    Run,
}

impl From<MachineRoleArg> for MachineRole {
    fn from(v: MachineRoleArg) -> Self {
        match v {
            MachineRoleArg::Build => MachineRole::Build,
            MachineRoleArg::Run => MachineRole::Run,
        }
    }
}

#[derive(Subcommand)]
pub enum MachinesCommand {
    /// Inspect the advertised and approved private gateway.
    Gateway { machine: String },
    /// Trust a gateway after verifying its address and certificate on the host.
    ApproveGateway {
        machine: String,
        address: String,
        certificate_sha256: String,
    },
    /// Withdraw trust from a gateway. This can interrupt live traffic.
    WithdrawGateway { machine: String },
    /// List machines.
    #[command(visible_alias = "ls")]
    List,
    /// Show one machine and what its agent last reported.
    Show {
        /// Machine name or id.
        machine: String,
    },
    /// Add a machine and print its one-time invitation (owner).
    Add {
        /// Unique handle: letters, digits, `-`, `_` and `.`.
        name: String,
        /// What the machine may do. Repeatable; defaults to `build`.
        #[arg(long = "role", value_enum)]
        roles: Vec<MachineRoleArg>,
    },
    /// Print a new one-time invitation for a pending or expired machine (owner).
    Invite {
        /// Machine name or id.
        machine: String,
    },
    /// Stop placing new work on a machine (owner).
    Drain {
        /// Machine name or id.
        machine: String,
    },
    /// Place work on a drained machine again (owner).
    Resume {
        /// Machine name or id.
        machine: String,
    },
    /// Permanently reject a machine's identity (owner).
    Revoke {
        /// Machine name or id.
        machine: String,
    },
    /// List the projects allowed to use a machine.
    Grants {
        /// Machine name or id.
        machine: String,
    },
    /// Allow a project to use a machine (owner).
    Grant {
        /// Machine name or id.
        machine: String,
        /// Project id, slug or name.
        project: String,
    },
    /// Stop a project using a machine and cancel its jobs there (owner).
    Ungrant {
        /// Machine name or id.
        machine: String,
        /// Project id, slug or name.
        project: String,
    },
}

pub async fn run(api: &Client, args: MachinesArgs, out: OutputOpts) -> CliResult<()> {
    let api = api.inner();
    match args.command.unwrap_or(MachinesCommand::List) {
        MachinesCommand::Gateway { machine } => {
            let target = resolve(api, &machine).await?;
            let gateway = api.machine_gateway(&target.id).await?;
            if out.is_structured() {
                return print_structured(&gateway, out.format);
            }
            if out.is_name() {
                println!("{}", label(&gateway.status));
            } else {
                println!("Status: {}", label(&gateway.status));
                for (kind, endpoint) in [
                    ("Advertised", gateway.advertised),
                    ("Approved", gateway.approved),
                ] {
                    if let Some(endpoint) = endpoint {
                        println!(
                            "{kind}: {}  SHA-256 {}",
                            clean(&endpoint.address),
                            clean(&endpoint.certificate_sha256)
                        );
                    }
                }
            }
        }
        MachinesCommand::ApproveGateway {
            machine,
            address,
            certificate_sha256,
        } => {
            let target = resolve(api, &machine).await?;
            confirm(
                &format!(
                    "Trust {} for {} with certificate SHA-256 {}?",
                    clean(&address),
                    clean(&target.name),
                    clean(&certificate_sha256)
                ),
                out.yes,
            )?;
            let endpoint = hoplet_api::GatewayEndpoint {
                address,
                certificate_sha256,
            };
            let gateway = api.approve_machine_gateway(&target.id, &endpoint).await?;
            if out.is_structured() {
                return print_structured(&gateway, out.format);
            }
            println!("{}", label(&gateway.status));
        }
        MachinesCommand::WithdrawGateway { machine } => {
            let target = resolve(api, &machine).await?;
            confirm(
                &format!(
                    "Withdraw gateway trust for {}? This can interrupt live traffic.",
                    clean(&target.name)
                ),
                out.yes,
            )?;
            api.withdraw_machine_gateway(&target.id).await?;
            print_changed("Withdrew gateway trust for", &target, out)?;
        }
        MachinesCommand::List => {
            let machines = api.list_machines().await?;
            if out.is_structured() {
                return print_structured(&machines, out.format);
            }
            if out.is_name() {
                for m in &machines {
                    println!("{}", clean(&m.name));
                }
                return Ok(());
            }
            let rows = machines
                .iter()
                .map(|m| {
                    vec![
                        short(&m.id),
                        clean(&m.name),
                        style_status(&label(&m.lifecycle)),
                        style_status(&label(&m.connectivity)),
                        roles(m),
                        reported(&m.platform),
                        last_seen(m),
                    ]
                })
                .collect();
            table(
                &[
                    "ID",
                    "NAME",
                    "STATE",
                    "CONNECTION",
                    "ROLES",
                    "PLATFORM",
                    "LAST SEEN",
                ],
                rows,
                Some("No machines yet. Add one with: hoplet machine add <name>"),
                out.wide,
            );
        }
        MachinesCommand::Show { machine } => {
            let id = resolve(api, &machine).await?.id;
            print_machine(&api.get_machine(&id).await?, out)?;
        }
        MachinesCommand::Add { name, roles } => {
            let invitation = api
                .create_machine(&CreateMachineRequest {
                    name,
                    roles: roles.into_iter().map(Into::into).collect(),
                })
                .await?;
            print_invitation(&invitation, out)?;
        }
        MachinesCommand::Invite { machine } => {
            let id = resolve(api, &machine).await?.id;
            print_invitation(&api.invite_machine(&id).await?, out)?;
        }
        MachinesCommand::Drain { machine } => {
            let id = resolve(api, &machine).await?.id;
            print_changed("Draining", &api.drain_machine(&id).await?, out)?;
        }
        MachinesCommand::Resume { machine } => {
            let id = resolve(api, &machine).await?.id;
            print_changed("Resumed", &api.resume_machine(&id).await?, out)?;
        }
        MachinesCommand::Revoke { machine } => {
            let target = resolve(api, &machine).await?;
            confirm(
                &format!(
                    "Revoke machine {} ({})? It can never reconnect with this identity.",
                    clean(&target.name),
                    short(&target.id)
                ),
                out.yes,
            )?;
            print_changed("Revoked", &api.revoke_machine(&target.id).await?, out)?;
        }
        MachinesCommand::Grants { machine } => {
            let id = resolve(api, &machine).await?.id;
            print_grants(&api.list_machine_projects(&id).await?, out)?;
        }
        MachinesCommand::Grant { machine, project } => {
            let target = resolve(api, &machine).await?;
            let project = resolve_project(api, &project).await?;
            api.grant_machine_project(&target.id, &project.id).await?;
            print_grant_change(&target, &project, true, out)?;
        }
        MachinesCommand::Ungrant { machine, project } => {
            let target = resolve(api, &machine).await?;
            let project = resolve_project(api, &project).await?;
            confirm(
                &format!(
                    "Stop project {} using machine {}? Its unfinished jobs there are canceled.",
                    clean(&project.name),
                    clean(&target.name)
                ),
                out.yes,
            )?;
            api.ungrant_machine_project(&target.id, &project.id).await?;
            print_grant_change(&target, &project, false, out)?;
        }
    }
    Ok(())
}

/// Matches an exact id first, then an exact name.
async fn resolve(api: &hoplet_client::Client, wanted: &str) -> CliResult<Machine> {
    let wanted = wanted.trim();
    let mut machines = api.list_machines().await?;
    let found = machines
        .iter()
        .position(|m| m.id == wanted)
        .or_else(|| machines.iter().position(|m| m.name == wanted));
    match found {
        Some(at) => Ok(machines.swap_remove(at)),
        None => Err(CliError::not_found(format!(
            "no machine matching `{wanted}`. List them with: hoplet machine list"
        ))),
    }
}

/// Matches an exact id first, then a slug or name.
async fn resolve_project(api: &hoplet_client::Client, wanted: &str) -> CliResult<Project> {
    let wanted = wanted.trim();
    let mut projects = api.list_projects().await?;
    let found = projects.iter().position(|p| p.id == wanted).or_else(|| {
        projects
            .iter()
            .position(|p| p.slug == wanted || p.name == wanted)
    });
    match found {
        Some(at) => Ok(projects.swap_remove(at)),
        None => Err(CliError::not_found(format!(
            "no project matching `{wanted}`. List them with: hoplet project list"
        ))),
    }
}

fn print_grants(projects: &[MachineProject], out: OutputOpts) -> CliResult<()> {
    if out.is_structured() {
        return print_structured(&projects, out.format);
    }
    if out.is_name() {
        for p in projects {
            println!("{}", clean(&p.slug));
        }
        return Ok(());
    }
    let rows = projects
        .iter()
        .map(|p| vec![short(&p.id), clean(&p.slug), clean(&p.name)])
        .collect();
    table(
        &["ID", "SLUG", "NAME"],
        rows,
        Some("No projects can use this machine. Add one with: hoplet machine grant"),
        out.wide,
    );
    Ok(())
}

fn print_grant_change(
    machine: &Machine,
    project: &Project,
    granted: bool,
    out: OutputOpts,
) -> CliResult<()> {
    if out.is_structured() {
        let body = serde_json::json!({
            "machine_id": machine.id,
            "project_id": project.id,
            "granted": granted,
        });
        return print_structured(&body, out.format);
    }
    if out.is_name() {
        println!("{}", clean(&project.slug));
        return Ok(());
    }
    let can = if granted { "can now" } else { "can no longer" };
    println!(
        "Project {} {can} use machine {}.",
        clean(&project.name),
        clean(&machine.name)
    );
    Ok(())
}

/// Agents report some of these strings, so control characters are escaped.
fn clean(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let escaped = c.is_control().then(|| c.escape_default());
            let plain = escaped.is_none().then_some(c);
            escaped.into_iter().flatten().chain(plain)
        })
        .collect()
}

fn reported(value: &Option<String>) -> String {
    value.as_deref().map(clean).unwrap_or_else(|| "-".into())
}

fn roles(m: &Machine) -> String {
    m.roles.iter().map(label).collect::<Vec<_>>().join(",")
}

fn last_seen(m: &Machine) -> String {
    m.last_seen_at
        .as_deref()
        .map(relative_time)
        .unwrap_or_else(|| "never".into())
}

fn print_machine(m: &Machine, out: OutputOpts) -> CliResult<()> {
    if out.is_structured() {
        return print_structured(m, out.format);
    }
    if out.is_name() {
        println!("{}", clean(&m.name));
        return Ok(());
    }
    let count = |n: Option<u32>| n.map_or_else(|| "-".into(), |n| n.to_string());
    let size = |n: Option<u64>| n.map_or_else(|| "-".into(), bytes);
    let slots = match (m.available_slots, m.slots) {
        (Some(free), Some(total)) => format!("{free} of {total} free"),
        _ => "-".into(),
    };
    for (key, value) in [
        ("Name", clean(&m.name)),
        ("ID", m.id.clone()),
        ("State", style_status(&label(&m.lifecycle))),
        ("Connection", style_status(&label(&m.connectivity))),
        ("Roles", roles(m)),
        ("Controller host", if m.local { "yes" } else { "no" }.into()),
        ("Agent", reported(&m.agent_version)),
        ("Platform", reported(&m.platform)),
        ("Engine", reported(&m.engine)),
        ("CPUs", count(m.cpus)),
        ("Memory", size(m.memory_bytes)),
        ("Free disk", size(m.free_disk_bytes)),
        ("Build slots", slots),
        ("Last seen", last_seen(m)),
    ] {
        println!("{key:<16} {value}");
    }
    Ok(())
}

fn print_changed(done: &str, m: &Machine, out: OutputOpts) -> CliResult<()> {
    if out.is_structured() || out.is_name() {
        return print_machine(m, out);
    }
    println!(
        "{done} machine {} ({}). State: {}",
        clean(&m.name),
        short(&m.id),
        label(&m.lifecycle)
    );
    Ok(())
}

/// The only place the invitation is written. `-o name` prints it alone, for
/// piping into `hoplet-agent join`.
fn print_invitation(body: &MachineInvitation, out: OutputOpts) -> CliResult<()> {
    if out.is_structured() {
        return print_structured(body, out.format);
    }
    if out.is_name() {
        println!("{}", body.invitation);
        return Ok(());
    }
    println!(
        "Machine {} ({}) is waiting to join.",
        clean(&body.machine.name),
        body.machine.id
    );
    println!(
        "\nInvitation (shown once, single use):\n\n    {}\n",
        body.invitation
    );
    println!("Expires: {}", body.expires_at);
    println!("On the machine, run this and paste the invitation when asked:");
    let runtime = if body.machine.roles.contains(&MachineRole::Run) {
        println!(
            "Set GATEWAY to this machine's private IP:port and EDGE_PEER to the controller IP."
        );
        r#" --runtime --gateway "${GATEWAY:?}" --edge-peer "${EDGE_PEER:?}""#
    } else {
        ""
    };
    println!(
        "    sudo hoplet-agent join --controller {}{runtime}",
        clean(&body.controller_url)
    );
    if !runtime.is_empty() {
        println!(
            "After starting the agent, compare its logged gateway address and SHA-256 before approving."
        );
    }
    Ok(())
}
