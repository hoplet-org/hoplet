//! `hoplet.toml` v2 workflow commands:
//! `init`, `plan`, `apply`, `pull`, `drift`, `secrets`, `previews`, `config`, `export`, `cache`.

use std::{
    collections::BTreeMap,
    io::{IsTerminal, Read},
    path::{Path, PathBuf},
};

use clap::{Args, Subcommand};
use hoplet_api::{
    BudgetSeverity, CreateProjectRequest, ProjectMetaSpec, ProjectSpec, SpecApplyRequest,
    SpecConflict, SpecMergeRequest, SpecPlanRequest,
};

use crate::{
    api::Client,
    error::{CliError, CliResult},
    link::{
        LocalSyncState, atomic_write_toml, ensure_hoplet_gitignored, find_from, load_state,
        save_state, spec_file_in,
    },
    ops,
    output::{OutputOpts, parse_duration_secs},
};

// ------------------------------------------------------------------ hoplet init

#[derive(Args)]
pub struct InitArgs {
    /// Pull an existing project or app from the server into a new `hoplet.toml`.
    #[arg(long)]
    pub from: Option<String>,
    /// Project name (defaults to directory name).
    #[arg(long)]
    pub project: Option<String>,
    /// Service name (defaults to `web` or directory name).
    #[arg(long)]
    pub service: Option<String>,
    /// Overwrite an existing `hoplet.toml`.
    #[arg(long)]
    pub force: bool,
}

pub async fn run_init(api: Option<&Client>, args: InitArgs, out: OutputOpts) -> CliResult<()> {
    let cwd = std::env::current_dir()?;
    let target = spec_file_in(&cwd);
    if target.exists() && !args.force {
        return Err(CliError::conflict(
            "hoplet.toml already exists (use --force to overwrite or `hoplet config migrate` for v1 files)",
        ));
    }

    if let Some(from_ref) = args.from.as_deref() {
        let api =
            api.ok_or_else(|| CliError::auth("sign in first (`hoplet login`) to use --from"))?;
        let projects = api.list_projects().await?;
        let project = projects
            .into_iter()
            .find(|p| {
                p.id == from_ref
                    || p.slug.eq_ignore_ascii_case(from_ref)
                    || p.name.eq_ignore_ascii_case(from_ref)
            })
            .ok_or_else(|| CliError::not_found(format!("project `{from_ref}` not found")))?;
        let head = api.get_project_spec(&project.id).await?;
        let text = head
            .source_text
            .clone()
            .unwrap_or_else(|| hoplet_config::render_v2(&head.spec));
        atomic_write_toml(&target, &text, None)?;
        let added_ig = ensure_hoplet_gitignored(&cwd)?;
        save_state(
            &cwd,
            &LocalSyncState {
                server: api.base().to_string(),
                project_id: project.id,
                base_revision: head.revision,
                base_hash: head.hash.clone(),
                services: BTreeMap::new(),
            },
        )?;
        if out.is_structured() {
            out.print_value(&head)?;
        } else {
            println!("◆ Pulled    {} (rev {})", project.name, head.revision);
            println!(
                "◆ Wrote     hoplet.toml{}",
                if added_ig {
                    "  · added .hoplet/ to .gitignore"
                } else {
                    ""
                }
            );
        }
        return Ok(());
    }

    let report = hoplet_config::detect_dir(&cwd);
    let dir_name = cwd
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("app")
        .to_string();
    let project_name = args.project.unwrap_or_else(|| dir_name.clone());
    let service_name = args.service.unwrap_or_else(|| "web".into());

    let svc = hoplet_config::report_to_service_spec(&report, ".");
    let mut services = BTreeMap::new();
    services.insert(service_name.clone(), svc);
    let spec = ProjectSpec {
        version: 2,
        project: ProjectMetaSpec {
            name: project_name,
            server: None,
            node: None,
        },
        services,
        ..Default::default()
    };
    let text = hoplet_config::render_v2(&spec);
    atomic_write_toml(&target, &text, None)?;
    let added_ig = ensure_hoplet_gitignored(&cwd)?;

    if out.is_structured() {
        out.print_value(&serde_json::json!({
            "path": target,
            "detected": report,
            "spec": spec,
        }))?;
    } else {
        let pm = report
            .package_manager
            .map(|p| format!(" · {}", p.as_str()))
            .unwrap_or_default();
        let port_str = if report.kind == hoplet_api::ServiceKind::Static {
            format!(
                "static ({})",
                report.static_output.as_deref().unwrap_or("dist")
            )
        } else {
            format!("server · port {}", report.port)
        };
        println!("◆ Detected  {}{pm} · {port_str}", report.framework_label);
        for hint in &report.hints {
            println!("◆ Hint      {}", hint.message);
        }
        if let Some(reason) = &report.reason {
            println!("⚠ Note      {reason}");
        }
        println!(
            "◆ Wrote     hoplet.toml (service `{service_name}`)  {}",
            if added_ig {
                "· added .hoplet/ to .gitignore"
            } else {
                ""
            }
        );
    }
    Ok(())
}

// ------------------------------------------------------------------ hoplet plan

#[derive(Args)]
pub struct PlanArgs {
    /// Move any detected plaintext secrets in `hoplet.toml` into the project vault and rewrite to `vault:` refs.
    #[arg(long)]
    pub fix: bool,
    /// Exit with code 11 when the plan has pending changes (for CI gating).
    #[arg(long)]
    pub detailed_exitcode: bool,
}

pub async fn run_plan(api: &Client, args: PlanArgs, out: OutputOpts) -> CliResult<()> {
    let (toml_path, project_dir, mut toml_text) = load_local_toml()?;
    let mtime = std::fs::metadata(&toml_path)
        .ok()
        .and_then(|m| m.modified().ok());
    let mut parsed =
        hoplet_config::parse_toml(&toml_text).map_err(|e| CliError::message(e.to_string()))?;

    let project_id =
        resolve_existing_project_id(api, &project_dir, &parsed.spec.project.name).await?;

    // `--fix`: seal plaintext secrets into vault and rewrite hoplet.toml in place via toml_edit.
    if args.fix {
        let scope = parsed
            .spec
            .project
            .server
            .as_deref()
            .filter(|s| !s.contains("://") && !s.contains('/'))
            .unwrap_or("prod")
            .to_string();
        let mut patches = Vec::new();
        for (svc_name, svc) in &parsed.spec.services {
            for (k, v) in &svc.env {
                if hoplet_config::classify_secret_env(k, v).is_some() {
                    let vault_path = format!("{scope}/{}", k.to_ascii_lowercase());
                    api.put_project_secret(&project_id, &vault_path, v).await?;
                    let vault_ref = format!("vault:{vault_path}");
                    if !out.is_structured() {
                        eprintln!("◆ Vault     moved {svc_name}.env.{k} → {vault_ref}");
                    }
                    patches.push(hoplet_api::SpecChange {
                        path: format!("services.{svc_name}.env.{k}"),
                        op: "change".into(),
                        old: Some(serde_json::json!(v)),
                        new: Some(serde_json::json!(vault_ref)),
                    });
                }
            }
        }
        if !patches.is_empty() {
            toml_text = hoplet_config::patch_toml(&toml_text, &patches, None)
                .map_err(|e| CliError::message(e.to_string()))?;
            atomic_write_toml(&toml_path, &toml_text, mtime)?;
            parsed = hoplet_config::parse_toml(&toml_text)
                .map_err(|e| CliError::message(e.to_string()))?;
        }
    }

    let state = load_state(&project_dir);
    let base_rev = resolve_base_revision(api, &project_id, state.as_ref(), &parsed.spec).await;

    let plan_res = api
        .plan_project_spec_raw(
            &project_id,
            &SpecPlanRequest {
                spec: Some(parsed.spec.clone()),
                toml: None,
                patch: None,
                base_revision: base_rev,
                origin: Some("cli".into()),
                changed_sources: Vec::new(),
            },
        )
        .await;

    let plan = match plan_res {
        Ok(p) => p,
        Err(hoplet_client::ClientError::SpecConflict(conflict)) => {
            if out.is_structured() || !std::io::stdin().is_terminal() {
                let json = serde_json::to_string_pretty(&conflict)?;
                return Err(CliError::SpecConflict(json));
            }
            let merged =
                resolve_conflict_interactive(api, &project_id, &conflict, &parsed.spec).await?;
            let head = api.get_project_spec(&project_id).await?;
            api.plan_project_spec(
                &project_id,
                &SpecPlanRequest {
                    spec: Some(merged),
                    toml: None,
                    patch: None,
                    base_revision: Some(head.revision),
                    origin: Some("cli".into()),
                    changed_sources: Vec::new(),
                },
            )
            .await?
        }
        Err(e) => return Err(e.into()),
    };

    if out.is_structured() {
        out.print_value(&plan)?;
    } else {
        print_plan_human(&parsed.spec.project.name, &plan);
    }

    if plan.budget.status == BudgetSeverity::Error {
        return Err(CliError::BudgetError(plan.budget.errors.join("; ")));
    }
    if !plan.errors.is_empty() {
        return Err(CliError::message(plan.errors.join("; ")));
    }
    if args.detailed_exitcode && (!plan.changes.is_empty() || !plan.rebuild_services.is_empty()) {
        return Err(CliError::PlanHasChanges(String::new()));
    }
    Ok(())
}

// ------------------------------------------------------------------ hoplet apply

#[derive(Args)]
pub struct ApplyArgs {
    /// Apply an already-created plan by id instead of re-planning.
    #[arg(long)]
    pub plan: Option<String>,
    /// Acknowledge RAM overcommit warnings.
    #[arg(long)]
    pub acknowledge_warnings: bool,
}

pub async fn run_apply(api: &Client, args: ApplyArgs, out: OutputOpts) -> CliResult<()> {
    let (_toml_path, project_dir, toml_text) = load_local_toml()?;
    let parsed =
        hoplet_config::parse_toml(&toml_text).map_err(|e| CliError::message(e.to_string()))?;
    let project_id =
        resolve_or_create_project_id(api, &project_dir, &parsed.spec.project.name).await?;
    let state = load_state(&project_dir);
    let base_rev = resolve_base_revision(api, &project_id, state.as_ref(), &parsed.spec).await;

    let (plan_id, expected_head, plan_opt) = if let Some(pid) = args.plan {
        let head = api.get_project_spec(&project_id).await?;
        (pid, head.revision, None)
    } else {
        let plan_res = api
            .plan_project_spec_raw(
                &project_id,
                &SpecPlanRequest {
                    spec: Some(parsed.spec.clone()),
                    toml: None,
                    patch: None,
                    base_revision: base_rev,
                    origin: Some("cli".into()),
                    changed_sources: Vec::new(),
                },
            )
            .await;
        let plan = match plan_res {
            Ok(p) => p,
            Err(hoplet_client::ClientError::SpecConflict(conflict)) => {
                if out.is_structured() || !std::io::stdin().is_terminal() {
                    return Err(CliError::SpecConflict(serde_json::to_string_pretty(
                        &conflict,
                    )?));
                }
                let merged =
                    resolve_conflict_interactive(api, &project_id, &conflict, &parsed.spec).await?;
                let head = api.get_project_spec(&project_id).await?;
                api.plan_project_spec(
                    &project_id,
                    &SpecPlanRequest {
                        spec: Some(merged),
                        toml: None,
                        patch: None,
                        base_revision: Some(head.revision),
                        origin: Some("cli".into()),
                        changed_sources: Vec::new(),
                    },
                )
                .await?
            }
            Err(e) => return Err(e.into()),
        };
        if !out.is_structured() {
            print_plan_human(&parsed.spec.project.name, &plan);
        }
        if plan.budget.status == BudgetSeverity::Error {
            return Err(CliError::BudgetError(plan.budget.errors.join("; ")));
        }
        if !plan.errors.is_empty() {
            return Err(CliError::message(plan.errors.join("; ")));
        }
        if plan.changes.is_empty() && plan.rebuild_services.is_empty() {
            if !out.is_structured() {
                println!("✔ Already in sync (rev {}).", plan.head_revision);
            }
            return Ok(());
        }
        if !out.yes && !out.is_structured() && std::io::stdin().is_terminal() {
            let ok = cliclack::confirm(format!(
                "Apply revision {} → {} to {}?",
                plan.head_revision, plan.target_revision, parsed.spec.project.name
            ))
            .initial_value(true)
            .interact()?;
            if !ok {
                return Ok(());
            }
        }
        (plan.id.clone(), plan.head_revision, Some(plan))
    };

    let ack = args.acknowledge_warnings || out.yes;
    let res = api
        .apply_project_spec(
            &project_id,
            &SpecApplyRequest {
                plan_id,
                expected_head,
                acknowledge_warnings: ack,
            },
        )
        .await?;

    if res.status == "applied"
        && let (Some(rev), Some(hash)) = (res.revision, res.spec_hash.clone())
    {
        save_state(
            &project_dir,
            &LocalSyncState {
                server: api.base().to_string(),
                project_id,
                base_revision: rev,
                base_hash: hash,
                services: state.map(|s| s.services).unwrap_or_default(),
            },
        )?;
    }

    if out.is_structured() {
        out.print_value(&res)?;
    } else if res.status == "pending_approval" {
        println!(
            "◆ Pending   plan {} requires human approval in Hoplet Desktop or the web dashboard.",
            res.plan_id
        );
    } else {
        let rev = res.revision.unwrap_or(expected_head);
        let deps = if res.deployment_ids.is_empty() {
            String::new()
        } else {
            format!(" · {} deployment(s) queued", res.deployment_ids.len())
        };
        println!("✔ Applied   rev {rev}{deps}");
        if let Some(msg) = &res.message {
            println!("  ◆ {msg}");
        }
        let _ = plan_opt;
    }
    Ok(())
}

// ------------------------------------------------------------------ hoplet pull

#[derive(Args)]
pub struct PullArgs {
    /// Preview the format-preserving patch without modifying `hoplet.toml`.
    #[arg(long)]
    pub dry_run: bool,
}

pub async fn run_pull(api: &Client, args: PullArgs, out: OutputOpts) -> CliResult<()> {
    let (toml_path, project_dir, toml_text) = load_local_toml()?;
    let mtime = std::fs::metadata(&toml_path)
        .ok()
        .and_then(|m| m.modified().ok());
    let parsed =
        hoplet_config::parse_toml(&toml_text).map_err(|e| CliError::message(e.to_string()))?;
    let project_id =
        resolve_or_create_project_id(api, &project_dir, &parsed.spec.project.name).await?;

    let state = load_state(&project_dir);
    let base_rev = resolve_base_revision(api, &project_id, state.as_ref(), &parsed.spec)
        .await
        .unwrap_or(0);

    let head = api.get_project_spec(&project_id).await?;
    let merged = api
        .merge_project_spec(
            &project_id,
            &SpecMergeRequest {
                base_revision: base_rev,
                spec: Some(parsed.spec.clone()),
                toml: None,
                strategy: None,
                fields: None,
                overrides: None,
            },
        )
        .await?;

    let target_spec = match merged.status.as_str() {
        "merged" => merged.merged_spec.unwrap_or_else(|| head.spec.clone()),
        _ => {
            let conflict = merged
                .conflict
                .ok_or_else(|| CliError::conflict("spec merge conflict"))?;
            if out.is_structured() || !std::io::stdin().is_terminal() {
                return Err(CliError::SpecConflict(serde_json::to_string_pretty(
                    &conflict,
                )?));
            }
            resolve_conflict_interactive(api, &project_id, &conflict, &parsed.spec).await?
        }
    };

    let changes = hoplet_config::diff(&parsed.spec, &target_spec);
    if changes.is_empty() {
        if !args.dry_run {
            save_state(
                &project_dir,
                &LocalSyncState {
                    server: api.base().to_string(),
                    project_id,
                    base_revision: head.revision,
                    base_hash: head.hash.clone(),
                    services: state.map(|s| s.services).unwrap_or_default(),
                },
            )?;
        }
        if out.is_structured() {
            out.print_value(
                &serde_json::json!({ "status": "in_sync", "revision": head.revision }),
            )?;
        } else {
            println!(
                "✔ hoplet.toml is already up to date (rev {}).",
                head.revision
            );
        }
        return Ok(());
    }

    let patched = hoplet_config::patch_toml(&toml_text, &changes, Some("server"))
        .map_err(|e| CliError::message(e.to_string()))?;

    if args.dry_run {
        if out.is_structured() {
            out.print_value(&serde_json::json!({
                "dry_run": true,
                "revision": head.revision,
                "changes": changes,
                "patched_toml": patched,
            }))?;
        } else {
            println!("{}", hoplet_config::render_diff(&changes));
        }
        return Ok(());
    }

    atomic_write_toml(&toml_path, &patched, mtime)?;
    save_state(
        &project_dir,
        &LocalSyncState {
            server: api.base().to_string(),
            project_id,
            base_revision: head.revision,
            base_hash: head.hash,
            services: state.map(|s| s.services).unwrap_or_default(),
        },
    )?;

    if out.is_structured() {
        out.print_value(&serde_json::json!({
            "status": "pulled",
            "revision": head.revision,
            "changes": changes,
        }))?;
    } else {
        println!("{}", hoplet_config::render_diff(&changes));
        println!("✔ Patched   hoplet.toml to rev {}", head.revision);
    }
    Ok(())
}

// ------------------------------------------------------------------ hoplet drift

#[derive(Args)]
pub struct DriftArgs {}

pub async fn run_drift(api: &Client, _args: DriftArgs, out: OutputOpts) -> CliResult<()> {
    let (_toml_path, project_dir, toml_text) = load_local_toml()?;
    let parsed =
        hoplet_config::parse_toml(&toml_text).map_err(|e| CliError::message(e.to_string()))?;
    let project_id =
        resolve_existing_project_id(api, &project_dir, &parsed.spec.project.name).await?;
    let state = load_state(&project_dir);
    let base_rev = resolve_base_revision(api, &project_id, state.as_ref(), &parsed.spec).await;

    let mut report = api.get_project_drift(&project_id, base_rev).await?;
    let head = api.get_project_spec(&project_id).await?;
    report.local_drift = hoplet_config::diff(&head.spec, &parsed.spec);
    report.in_sync = report.local_drift.is_empty()
        && report.remote_drift.is_empty()
        && report.runtime_drift.is_empty();

    if out.is_structured() {
        out.print_value(&report)?;
        return Ok(());
    }
    println!(
        "Drift — {} (head rev {}, base rev {})",
        parsed.spec.project.name,
        report.head_revision,
        report
            .base_revision
            .map(|r| r.to_string())
            .unwrap_or_else(|| "none".into())
    );
    if report.in_sync {
        println!("  ✔ In sync (no local, remote, or runtime drift)");
        return Ok(());
    }
    if !report.local_drift.is_empty() {
        println!("\nLocal drift (hoplet.toml vs server head):");
        println!("{}", hoplet_config::render_diff(&report.local_drift));
    }
    if !report.remote_drift.is_empty() {
        println!("\nRemote drift (server head since base):");
        println!("{}", hoplet_config::render_diff(&report.remote_drift));
    }
    if !report.runtime_drift.is_empty() {
        println!("\nRuntime drift (live containers vs server head):");
        for item in &report.runtime_drift {
            println!(
                "  ! {:<16} {} (expected {}, actual {})",
                item.service, item.kind, item.expected, item.actual
            );
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ hoplet secrets

#[derive(Args)]
pub struct SecretsArgs {
    #[command(subcommand)]
    pub action: SecretsCommand,
}

#[derive(Subcommand)]
pub enum SecretsCommand {
    /// Set or rotate a vault secret (reads value from stdin or a hidden prompt, never argv).
    Set {
        /// Secret path, e.g. `prod/stripe_key`.
        path: String,
        /// Project name or id (defaults to `hoplet.toml`).
        #[arg(long)]
        project: Option<String>,
    },
    /// List vault secret paths and versions in a project.
    Ls {
        #[arg(long)]
        project: Option<String>,
    },
    /// Remove a vault secret.
    Rm {
        path: String,
        #[arg(long)]
        project: Option<String>,
    },
}

pub async fn run_secrets(api: &Client, args: SecretsArgs, out: OutputOpts) -> CliResult<()> {
    match args.action {
        SecretsCommand::Set { path, project } => {
            let project_id = resolve_project_for_subcmd(api, project.as_deref()).await?;
            let value = if !std::io::stdin().is_terminal() {
                let mut buf = String::new();
                std::io::stdin().read_to_string(&mut buf)?;
                buf.trim_end_matches(['\r', '\n']).to_string()
            } else {
                cliclack::password(format!("Enter value for vault:{path}"))
                    .mask('•')
                    .interact()?
            };
            if value.is_empty() {
                return Err(CliError::message("secret value cannot be empty"));
            }
            let meta = api.put_project_secret(&project_id, &path, &value).await?;
            if out.is_structured() {
                out.print_value(&meta)?;
            } else {
                println!(
                    "✔ Stored    vault:{} (v{}){}",
                    meta.path,
                    meta.version,
                    if meta.needs_restart {
                        " · referencing services marked for restart"
                    } else {
                        ""
                    }
                );
            }
            Ok(())
        }
        SecretsCommand::Ls { project } => {
            let project_id = resolve_project_for_subcmd(api, project.as_deref()).await?;
            let list = api.list_project_secrets(&project_id).await?;
            if out.is_structured() {
                out.print_value(&list)?;
            } else if list.is_empty() {
                println!("No vault secrets stored for this project.");
            } else {
                println!(
                    "{:<32}  {:<5}  {:<24}  {}",
                    "PATH", "VER", "REFERENCED BY", "STATUS"
                );
                for s in list {
                    let refs = if s.referenced_by.is_empty() {
                        "-".into()
                    } else {
                        s.referenced_by.join(", ")
                    };
                    let st = if s.needs_restart {
                        "restart needed"
                    } else {
                        "active"
                    };
                    println!("{:<32}  v{:<4}  {:<24}  {st}", s.path, s.version, refs);
                }
            }
            Ok(())
        }
        SecretsCommand::Rm { path, project } => {
            let project_id = resolve_project_for_subcmd(api, project.as_deref()).await?;
            api.delete_project_secret(&project_id, &path).await?;
            if !out.is_structured() {
                println!("✔ Removed   vault:{path}");
            }
            Ok(())
        }
    }
}

// ------------------------------------------------------------------ hoplet previews

#[derive(Args)]
pub struct PreviewsArgs {
    #[command(subcommand)]
    pub action: PreviewsCommand,
}

#[derive(Subcommand)]
pub enum PreviewsCommand {
    /// List active previews for an app.
    Ls { app: Option<String> },
    /// Create a preview deployment from a git branch or pull request.
    Create {
        /// Preview name (sanitized to a DNS label, e.g. `feat-login`).
        name: String,
        /// Parent app (defaults to the linked app).
        #[arg(long)]
        app: Option<String>,
        /// Git branch to deploy.
        #[arg(long, conflicts_with = "pr")]
        branch: Option<String>,
        /// Pull request number to deploy (from the app's GitHub repository).
        #[arg(long, conflicts_with = "branch")]
        pr: Option<u64>,
        /// Destroy the preview after this long, such as 2h or 1d (60s to 30d).
        #[arg(long, value_name = "DURATION")]
        ttl: Option<String>,
        /// Stop the preview after this long without requests; it wakes on the next one.
        #[arg(long, value_name = "DURATION")]
        sleep_after_idle: Option<String>,
        /// Start an empty database that only this preview uses: postgres, mysql, mariadb, redis, or mongodb.
        #[arg(long, value_name = "ENGINE")]
        database: Option<String>,
        /// RAM limit of the preview, in MB.
        #[arg(long, value_name = "MB")]
        memory_mb: Option<u32>,
    },
    /// Push a preview's expiry out so it lives at least this long from now.
    Extend {
        /// Preview name.
        name: String,
        /// Parent app (defaults to the linked app).
        #[arg(long)]
        app: Option<String>,
        /// New lifetime from now, such as 2h or 1d (60s to 30d).
        #[arg(long, value_name = "DURATION")]
        ttl: String,
    },
    /// Open a preview URL in the browser.
    Open {
        name: String,
        #[arg(long)]
        app: Option<String>,
    },
    /// Delete a preview deployment.
    Rm {
        name: String,
        #[arg(long)]
        app: Option<String>,
    },
}

/// Preview lifetimes the server accepts: 60 seconds to 30 days.
fn preview_ttl_secs(raw: &str) -> CliResult<u64> {
    let secs = parse_duration_secs(raw)?.as_secs();
    if !(60..=2_592_000).contains(&secs) {
        return Err(CliError::message(format!(
            "preview lifetime `{raw}` must be between 1m and 30d"
        )));
    }
    Ok(secs)
}

pub async fn run_previews(api: &Client, args: PreviewsArgs, out: OutputOpts) -> CliResult<()> {
    match args.action {
        PreviewsCommand::Ls { app } => {
            let app_ref = resolve_app_ref(app.as_deref())?;
            let resolved = ops::apps::resolve_app(api, &app_ref).await?;
            let list = api.list_app_previews(&resolved.id).await?;
            if out.is_structured() {
                out.print_value(&list)?;
            } else if list.is_empty() {
                println!("No active previews for {}.", resolved.name);
            } else {
                println!(
                    "{:<22}  {:<12}  {:<42}  {}",
                    "PREVIEW", "STATE", "URL", "EXPIRES"
                );
                for p in list {
                    let state = if p.sleeping {
                        "💤 sleeping".to_string()
                    } else {
                        format!("{:?}", p.status).to_lowercase()
                    };
                    println!(
                        "{:<22}  {:<12}  {:<42}  {}",
                        p.preview_name,
                        state,
                        p.url.as_deref().unwrap_or("-"),
                        p.expires_at.as_deref().unwrap_or("-")
                    );
                }
            }
            Ok(())
        }
        PreviewsCommand::Create {
            name,
            app,
            branch,
            pr,
            ttl,
            sleep_after_idle,
            database,
            memory_mb,
        } => {
            let app_ref = resolve_app_ref(app.as_deref())?;
            let resolved = ops::apps::resolve_app(api, &app_ref).await?;
            let req = hoplet_api::CreatePreviewRequest {
                preview_name: hoplet_api::spec::sanitize_preview_name(&name),
                git_branch: branch,
                image_ref: None,
                source_dir: None,
                pr_number: pr,
                defer_deploy: false,
                ttl_seconds: ttl.as_deref().map(preview_ttl_secs).transpose()?,
                sleep_after_idle_secs: sleep_after_idle
                    .as_deref()
                    .map(|raw| parse_duration_secs(raw).map(|d| d.as_secs()))
                    .transpose()?,
                database: database
                    .as_deref()
                    .map(|raw| {
                        crate::commands::parse_wire::<hoplet_api::DatabaseEngine>(
                            "database engine",
                            raw,
                            "postgres, mysql, mariadb, redis, mongodb",
                        )
                    })
                    .transpose()?,
                memory_mb,
            };
            let created = api.create_app_preview(&resolved.id, &req).await?;
            if out.is_structured() {
                return out.print_value(&created);
            }
            if out.is_name() {
                println!("{}", created.preview_name);
                return Ok(());
            }
            println!(
                "✔ Created preview {} for {}",
                created.preview_name, created.parent_app_name
            );
            match created.url.as_deref() {
                Some(url) => println!("  URL: {url}"),
                None => {
                    println!("  URL: not yet (deploy is queued; check with: hoplet previews ls)")
                }
            }
            if let Some(expires) = created.expires_at.as_deref() {
                println!("  Expires: {expires}");
            }
            Ok(())
        }
        PreviewsCommand::Extend { name, app, ttl } => {
            let app_ref = resolve_app_ref(app.as_deref())?;
            let resolved = ops::apps::resolve_app(api, &app_ref).await?;
            let list = api.list_app_previews(&resolved.id).await?;
            let normalized = hoplet_api::spec::sanitize_preview_name(&name);
            let prev = list
                .into_iter()
                .find(|p| p.preview_name == normalized || p.preview_name == name)
                .ok_or_else(|| CliError::not_found(format!("preview `{name}` not found")))?;
            let updated = api
                .extend_preview(&prev.id, preview_ttl_secs(&ttl)?)
                .await?;
            if out.is_structured() {
                return out.print_value(&updated);
            }
            println!(
                "✔ Extended preview {} until {}",
                updated.preview_name,
                updated.expires_at.as_deref().unwrap_or("-")
            );
            Ok(())
        }
        PreviewsCommand::Open { name, app } => {
            let app_ref = resolve_app_ref(app.as_deref())?;
            let resolved = ops::apps::resolve_app(api, &app_ref).await?;
            let list = api.list_app_previews(&resolved.id).await?;
            let normalized = hoplet_api::spec::sanitize_preview_name(&name);
            let prev = list
                .into_iter()
                .find(|p| p.preview_name == normalized || p.preview_name == name)
                .ok_or_else(|| CliError::not_found(format!("preview `{name}` not found")))?;
            let url = prev
                .url
                .ok_or_else(|| CliError::message("this preview has no domain configured"))?;
            println!("{url}");
            let _ = super::open::open_in_browser(&url);
            Ok(())
        }
        PreviewsCommand::Rm { name, app } => {
            let app_ref = resolve_app_ref(app.as_deref())?;
            let resolved = ops::apps::resolve_app(api, &app_ref).await?;
            api.delete_app_preview(&resolved.id, &name).await?;
            if !out.is_structured() {
                println!("✔ Removed   preview {name}");
            }
            Ok(())
        }
    }
}

// ------------------------------------------------------------------ hoplet config

#[derive(Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub action: ConfigCommand,
}

#[derive(Subcommand)]
pub enum ConfigCommand {
    /// Migrate a legacy v1 `hoplet.toml` to v2, preserving comments.
    Migrate {
        /// Write migrated TOML back to `hoplet.toml` (without `--write`, prints preview to stdout).
        #[arg(long)]
        write: bool,
    },
    /// Validate `hoplet.toml` locally (schema, refs, plaintext secret guard, runtime allowlist).
    Validate,
    /// Print the JSON Schema for `hoplet.toml` v2 (for Taplo / VS Code completion).
    Schema,
}

pub fn run_config(args: ConfigArgs, out: OutputOpts) -> CliResult<()> {
    match args.action {
        ConfigCommand::Schema => {
            println!(
                "{}",
                serde_json::to_string_pretty(&hoplet_config::json_schema_v2())?
            );
            Ok(())
        }
        ConfigCommand::Validate => {
            let (path, _dir, text) = load_local_toml()?;
            let parsed =
                hoplet_config::parse_toml(&text).map_err(|e| CliError::message(e.to_string()))?;
            let issues = hoplet_config::validate(&parsed.spec);
            if out.is_structured() {
                out.print_value(&serde_json::json!({
                    "path": path,
                    "version": parsed.format_version,
                    "hash": hoplet_config::spec_hash(&parsed.spec),
                    "issues": issues,
                }))?;
            } else if issues.is_empty() {
                println!(
                    "✔ {} is valid (v{}, hash {}). Build and startup were not tested.",
                    path.display(),
                    parsed.format_version,
                    &hoplet_config::spec_hash(&parsed.spec)[..19]
                );
            } else {
                for iss in &issues {
                    let sym = if iss.severity == "error" {
                        "✗"
                    } else {
                        "⚠"
                    };
                    println!("  {sym} {}: {}", iss.path, iss.message);
                    if let Some(fix) = &iss.fix_hint {
                        println!("      hint: {fix}");
                    }
                }
            }
            if issues.iter().any(|i| i.severity == "error") {
                return Err(CliError::message("hoplet.toml validation failed"));
            }
            Ok(())
        }
        ConfigCommand::Migrate { write } => {
            let (path, _dir, text) = load_local_toml()?;
            let mtime = std::fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok());
            let migrated = hoplet_config::migrate_v1_to_v2(&text)
                .map_err(|e| CliError::message(e.to_string()))?;
            if write {
                atomic_write_toml(&path, &migrated, mtime)?;
                println!("✔ Migrated  {} to hoplet.toml v2", path.display());
            } else {
                print!("{migrated}");
            }
            Ok(())
        }
    }
}

// ------------------------------------------------------------------ hoplet export

#[derive(Args)]
pub struct ExportArgs {
    #[command(subcommand)]
    pub action: ExportCommand,
}

#[derive(Subcommand)]
pub enum ExportCommand {
    /// Render systemd Podman Quadlet (`.container`, `.network`, `.volume`) unit files from `hoplet.toml`.
    Quadlet {
        /// Optional single service name to export.
        service: Option<String>,
        /// Directory to write unit files into (prints to stdout when omitted).
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

pub fn run_export(args: ExportArgs, out: OutputOpts) -> CliResult<()> {
    match args.action {
        ExportCommand::Quadlet {
            service,
            out: out_dir,
        } => {
            let (_path, _dir, text) = load_local_toml()?;
            let parsed =
                hoplet_config::parse_toml(&text).map_err(|e| CliError::message(e.to_string()))?;
            let units = hoplet_config::export_quadlet(&parsed.spec, service.as_deref())
                .map_err(|e| CliError::message(e.to_string()))?;
            if let Some(dir) = out_dir {
                std::fs::create_dir_all(&dir)?;
                for u in &units {
                    std::fs::write(dir.join(&u.filename), &u.content)?;
                }
                if !out.is_structured() {
                    println!(
                        "✔ Wrote {} Quadlet unit(s) to {}",
                        units.len(),
                        dir.display()
                    );
                }
            } else if out.is_structured() {
                let map: BTreeMap<String, String> =
                    units.into_iter().map(|u| (u.filename, u.content)).collect();
                out.print_value(&map)?;
            } else {
                for u in units {
                    println!("# ===== {} =====", u.filename);
                    println!("{}", u.content);
                }
            }
            Ok(())
        }
    }
}

// ------------------------------------------------------------------ hoplet cache

#[derive(Args)]
pub struct CacheArgs {
    #[command(subcommand)]
    pub action: CacheCommand,
}

#[derive(Subcommand)]
pub enum CacheCommand {
    /// Remove local `.hoplet/cache.json` so the next `hoplet up` forces a fresh build/upload check.
    Prune,
}

pub fn run_cache(args: CacheArgs, out: OutputOpts) -> CliResult<()> {
    match args.action {
        CacheCommand::Prune => {
            let cwd = std::env::current_dir()?;
            let cache_path = cwd.join(".hoplet").join("cache.json");
            let removed = if cache_path.exists() {
                std::fs::remove_file(&cache_path)?;
                true
            } else {
                false
            };
            if out.is_structured() {
                out.print_value(&serde_json::json!({ "pruned": removed }))?;
            } else if removed {
                println!("✔ Pruned local .hoplet/cache.json");
            } else {
                println!("No local .hoplet/cache.json to prune.");
            }
            Ok(())
        }
    }
}

// ------------------------------------------------------------------ helpers

pub fn load_local_toml() -> CliResult<(PathBuf, PathBuf, String)> {
    let cwd = std::env::current_dir()?;
    let path = find_from(&cwd).ok_or_else(|| {
        CliError::not_found(
            "no hoplet.toml found in this directory or parents (run `hoplet init` first)",
        )
    })?;
    let dir = path.parent().unwrap_or(&cwd).to_path_buf();
    let text = std::fs::read_to_string(&path)?;
    Ok((path, dir, text))
}

async fn resolve_project_for_subcmd(api: &Client, explicit: Option<&str>) -> CliResult<String> {
    if let Some(p) = explicit {
        let projects = api.list_projects().await?;
        return projects
            .into_iter()
            .find(|x| x.id == p || x.slug.eq_ignore_ascii_case(p) || x.name.eq_ignore_ascii_case(p))
            .map(|x| x.id)
            .ok_or_else(|| CliError::not_found(format!("project `{p}` not found")));
    }
    let (_p, dir, text) = load_local_toml()?;
    let parsed = hoplet_config::parse_toml(&text).map_err(|e| CliError::message(e.to_string()))?;
    resolve_or_create_project_id(api, &dir, &parsed.spec.project.name).await
}

fn resolve_app_ref(explicit: Option<&str>) -> CliResult<String> {
    if let Some(a) = explicit {
        return Ok(a.to_string());
    }
    let Some((_, link)) = crate::link::discover()? else {
        return Err(CliError::message(
            "pass an app name or run inside a directory with hoplet.toml",
        ));
    };
    Ok(link.app_ref())
}

pub async fn resolve_existing_project_id(
    api: &Client,
    project_dir: &Path,
    project_name: &str,
) -> CliResult<String> {
    if let Some(st) = load_state(project_dir)
        && st.server == api.base()
        && !st.project_id.is_empty()
    {
        return Ok(st.project_id);
    }
    let projects = api.list_projects().await?;
    projects
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(project_name) || p.slug.eq_ignore_ascii_case(project_name))
        .map(|p| p.id)
        .ok_or_else(|| {
            CliError::not_found(format!(
                "project `{project_name}` does not exist on the server yet; run `hoplet apply` or `hoplet projects create {project_name}` first"
            ))
        })
}

pub async fn resolve_or_create_project_id(
    api: &Client,
    project_dir: &Path,
    project_name: &str,
) -> CliResult<String> {
    if let Some(st) = load_state(project_dir)
        && st.server == api.base()
        && !st.project_id.is_empty()
    {
        return Ok(st.project_id);
    }
    let projects = api.list_projects().await?;
    if let Some(found) = projects.into_iter().find(|p| {
        p.name.eq_ignore_ascii_case(project_name) || p.slug.eq_ignore_ascii_case(project_name)
    }) {
        return Ok(found.id);
    }
    let created = api
        .create_project(&CreateProjectRequest {
            name: project_name.to_string(),
            description: String::new(),
        })
        .await?;
    Ok(created.id)
}

pub async fn resolve_base_revision(
    api: &Client,
    project_id: &str,
    state: Option<&LocalSyncState>,
    local_spec: &ProjectSpec,
) -> Option<i64> {
    if let Some(st) = state
        && st.project_id == project_id
        && st.base_revision > 0
    {
        return Some(st.base_revision);
    }
    // Fresh clone: ask server for a revision whose hash matches the committed hoplet.toml hash.
    let hash = hoplet_config::spec_hash(local_spec);
    if let Ok(revs) = api.list_spec_revisions(project_id, None, Some(&hash)).await
        && let Some(first) = revs.first()
    {
        return Some(first.revision);
    }
    None
}

fn print_plan_human(project_name: &str, plan: &hoplet_api::SpecPlan) {
    println!(
        "hoplet plan — {project_name}   revision {} → {}\n",
        plan.head_revision, plan.target_revision
    );
    println!("{}", plan.rendered_diff);
    if !plan.rebuild_services.is_empty() {
        println!("  rebuild: {}", plan.rebuild_services.join(", "));
    }
    println!(
        "\n  RAM budget (host {}, system reserve {})",
        hoplet_config::format_bytes(plan.budget.host_total_bytes),
        hoplet_config::format_bytes(plan.budget.system_reserve_bytes),
    );
    let high_ok = if plan.budget.guaranteed_high_bytes <= plan.budget.available_bytes {
        "✓ fits"
    } else {
        "✗ exceeds available"
    };
    println!(
        "      guaranteed  memory.high Σ  {}   {high_ok}",
        hoplet_config::format_bytes(plan.budget.guaranteed_high_bytes)
    );
    println!(
        "      worst case  memory.max  Σ  {}   ({:.0}% of available; limit {:.0}%)",
        hoplet_config::format_bytes(plan.budget.worst_case_max_bytes),
        plan.budget.overcommit_ratio * 100.0,
        plan.budget.max_overcommit_ratio * 100.0
    );
    for w in &plan.warnings {
        println!("  ⚠ {w}");
    }
    for e in &plan.errors {
        println!("  ✗ {e}");
    }
    if plan.requires_approval {
        println!(
            "  ◆ Note: applying this plan requires human approval ({})",
            plan.approval_status
        );
    }
}

async fn resolve_conflict_interactive(
    api: &Client,
    project_id: &str,
    conflict: &SpecConflict,
    local_spec: &ProjectSpec,
) -> CliResult<ProjectSpec> {
    let mut strategy = "per_field";
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut overrides: BTreeMap<String, serde_json::Value> = BTreeMap::new();

    for c in &conflict.conflicts {
        let origin_str = c
            .remote_origin
            .as_ref()
            .map(|o| format!(" ({} · rev {})", o.origin, o.revision))
            .unwrap_or_default();
        println!(
            "\nConflict  {}\n   base {}   local {}   remote {}{origin_str}",
            c.path,
            format_conflict_value(&c.path, c.base.as_ref()),
            format_conflict_value(&c.path, c.local.as_ref()),
            format_conflict_value(&c.path, c.remote.as_ref()),
        );
        let choice = cliclack::select(format!("Resolve {}", c.path))
            .item("local", "keep local", "")
            .item("remote", "take remote", "")
            .item("edit", "enter custom value", "")
            .item("all_local", "keep local for all conflicts", "")
            .item("all_remote", "take remote for all conflicts", "")
            .interact()?;
        match choice {
            "all_local" => {
                strategy = "keep_local";
                break;
            }
            "all_remote" => {
                strategy = "take_remote";
                break;
            }
            "edit" => {
                let raw: String =
                    cliclack::input(format!("New value for {}", c.path)).interact()?;
                let val = serde_json::from_str(&raw).unwrap_or(serde_json::Value::String(raw));
                overrides.insert(c.path.clone(), val);
            }
            other => {
                fields.insert(c.path.clone(), other.to_string());
            }
        }
    }

    let merged = api
        .merge_project_spec(
            project_id,
            &SpecMergeRequest {
                base_revision: conflict.base_revision,
                spec: Some(local_spec.clone()),
                toml: None,
                strategy: Some(strategy.into()),
                fields: (!fields.is_empty()).then_some(fields),
                overrides: (!overrides.is_empty()).then_some(overrides),
            },
        )
        .await?;
    merged
        .merged_spec
        .ok_or_else(|| CliError::conflict("conflict could not be resolved"))
}

fn format_conflict_value(path: &str, value: Option<&serde_json::Value>) -> String {
    match value {
        None | Some(serde_json::Value::Null) => "<unset>".into(),
        Some(serde_json::Value::Object(_)) => {
            if path.starts_with("services.") && path.matches('.').count() == 1 {
                "<service definition>".into()
            } else if path.starts_with("databases.") && path.matches('.').count() == 1 {
                "<database definition>".into()
            } else {
                serde_json::to_string(value.unwrap()).unwrap_or_else(|_| "<object>".into())
            }
        }
        Some(v) => hoplet_config::diff::format_field_val(path, v),
    }
}

// ------------------------------------------------ hoplet plans / hoplet revisions

#[derive(Args)]
pub struct PlansArgs {
    /// Target project name or id (defaults to `hoplet.toml` in the current directory).
    #[arg(long)]
    pub project: Option<String>,
    #[command(subcommand)]
    pub action: Option<PlansAction>,
}

#[derive(Subcommand)]
pub enum PlansAction {
    /// List pending and active spec plans for the project.
    #[command(alias = "list")]
    Ls,
    /// Approve a pending spec plan (pass `--apply` to atomically approve and apply).
    Approve {
        /// Plan id (e.g. `pln_...`).
        plan_id: String,
        /// Atomically apply the plan after approving it.
        #[arg(long)]
        apply: bool,
        /// Acknowledge RAM overcommit warnings when applying.
        #[arg(long)]
        acknowledge_warnings: bool,
    },
    /// Reject a pending spec plan.
    Reject {
        /// Plan id (e.g. `pln_...`).
        plan_id: String,
    },
}

pub async fn run_plans(api: &Client, args: PlansArgs, out: OutputOpts) -> CliResult<()> {
    let project_id = resolve_existing_project_arg(api, args.project.as_deref()).await?;
    match args.action.unwrap_or(PlansAction::Ls) {
        PlansAction::Ls => {
            let plans = api.list_spec_plans(&project_id).await?;
            if out.is_structured() {
                out.print_value(&plans)?;
                return Ok(());
            }
            if plans.is_empty() {
                println!("No pending or active plans.");
                return Ok(());
            }
            for p in plans {
                let destructive = if p.destructive_ops.is_empty() {
                    String::new()
                } else {
                    format!("  [DESTRUCTIVE: {}]", p.destructive_ops.join(", "))
                };
                println!(
                    "{}  status={}  origin={}  rev {}→{}  changes={}  expires={}{}",
                    p.id,
                    p.approval_status,
                    p.origin,
                    p.head_revision,
                    p.target_revision,
                    p.changes.len(),
                    p.expires_at,
                    destructive
                );
            }
            Ok(())
        }
        PlansAction::Approve {
            plan_id,
            apply,
            acknowledge_warnings,
        } => {
            if apply {
                let res = api
                    .approve_and_apply_spec_plan(
                        &project_id,
                        &plan_id,
                        acknowledge_warnings || out.yes,
                    )
                    .await?;
                if out.is_structured() {
                    out.print_value(&res)?;
                } else {
                    println!(
                        "✔ Approved & applied plan {} (rev {})",
                        res.plan_id,
                        res.revision.unwrap_or(0)
                    );
                    if let Some(msg) = &res.message {
                        println!("  ◆ {msg}");
                    }
                }
            } else {
                let plan = api.approve_spec_plan(&project_id, &plan_id).await?;
                if out.is_structured() {
                    out.print_value(&plan)?;
                } else {
                    println!("✔ Approved plan {} ({})", plan.id, plan.approval_status);
                }
            }
            Ok(())
        }
        PlansAction::Reject { plan_id } => {
            let plan = api.reject_spec_plan(&project_id, &plan_id).await?;
            if out.is_structured() {
                out.print_value(&plan)?;
            } else {
                println!("✔ Rejected plan {} ({})", plan.id, plan.approval_status);
            }
            Ok(())
        }
    }
}

#[derive(Args)]
pub struct RevisionsArgs {
    /// Target project name or id (defaults to `hoplet.toml` in the current directory).
    #[arg(long)]
    pub project: Option<String>,
    #[command(subcommand)]
    pub action: Option<RevisionsAction>,
}

#[derive(Subcommand)]
pub enum RevisionsAction {
    /// List recorded spec revisions.
    #[command(alias = "list")]
    Ls,
    /// Print the rendered `hoplet.toml` for a specific revision.
    Show {
        /// Revision number.
        revision: i64,
    },
    /// Revert the project spec to a previous revision.
    Revert {
        /// Target revision number to restore.
        revision: i64,
        /// Acknowledge RAM overcommit warnings.
        #[arg(long)]
        acknowledge_warnings: bool,
    },
}

pub async fn run_revisions(api: &Client, args: RevisionsArgs, out: OutputOpts) -> CliResult<()> {
    let project_id = resolve_existing_project_arg(api, args.project.as_deref()).await?;
    match args.action.unwrap_or(RevisionsAction::Ls) {
        RevisionsAction::Ls => {
            let revs = api.list_spec_revisions(&project_id, None, None).await?;
            if out.is_structured() {
                out.print_value(&revs)?;
                return Ok(());
            }
            if revs.is_empty() {
                println!("No revisions recorded.");
                return Ok(());
            }
            for r in revs {
                let author = r
                    .author_name
                    .as_deref()
                    .or(r.author_id.as_deref())
                    .unwrap_or("system");
                println!(
                    "rev {:<4}  {:<10}  {:<16}  {}  ({})",
                    r.revision, r.origin, author, r.summary, r.created_at
                );
            }
            Ok(())
        }
        RevisionsAction::Show { revision } => {
            let detail = api.get_spec_revision(&project_id, revision).await?;
            if out.is_structured() {
                out.print_value(&detail)?;
            } else {
                println!(
                    "{}",
                    detail
                        .source_text
                        .unwrap_or_else(|| hoplet_config::render_v2(&detail.spec))
                );
            }
            Ok(())
        }
        RevisionsAction::Revert {
            revision,
            acknowledge_warnings,
        } => {
            let detail = api.get_spec_revision(&project_id, revision).await?;
            let head = api.get_project_spec(&project_id).await?;
            let plan = api
                .plan_project_spec(
                    &project_id,
                    &SpecPlanRequest {
                        spec: Some(detail.spec),
                        toml: None,
                        patch: None,
                        base_revision: Some(head.revision),
                        origin: Some("cli".into()),
                        changed_sources: Vec::new(),
                    },
                )
                .await?;
            if !plan.errors.is_empty() {
                return Err(CliError::message(plan.errors.join("; ")));
            }
            let res = api
                .apply_project_spec(
                    &project_id,
                    &SpecApplyRequest {
                        plan_id: plan.id,
                        expected_head: head.revision,
                        acknowledge_warnings: acknowledge_warnings || out.yes,
                    },
                )
                .await?;
            if out.is_structured() {
                out.print_value(&res)?;
            } else if res.status == "pending_approval" {
                println!(
                    "◆ Pending   revert plan {} requires human approval before applying.",
                    res.plan_id
                );
            } else {
                println!(
                    "✔ Reverted  to rev {revision} (committed as rev {})",
                    res.revision.unwrap_or(head.revision + 1)
                );
            }
            Ok(())
        }
    }
}

async fn resolve_existing_project_arg(api: &Client, explicit: Option<&str>) -> CliResult<String> {
    if let Some(p) = explicit {
        let projects = api.list_projects().await?;
        return projects
            .into_iter()
            .find(|x| x.id == p || x.slug.eq_ignore_ascii_case(p) || x.name.eq_ignore_ascii_case(p))
            .map(|x| x.id)
            .ok_or_else(|| CliError::not_found(format!("project `{p}` not found")));
    }
    let (_p, dir, text) = load_local_toml()?;
    let parsed = hoplet_config::parse_toml(&text).map_err(|e| CliError::message(e.to_string()))?;
    resolve_existing_project_id(api, &dir, &parsed.spec.project.name).await
}
