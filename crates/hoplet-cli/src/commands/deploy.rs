//! `hoplet deploy`, `hoplet start`, `hoplet restart`, `hoplet rollback`, and `hoplet stop`.

use std::io::{IsTerminal, Write};
use std::time::{Duration, Instant};

use clap::Args;
use hoplet_api::{App, AppStatus, Deployment, LogLine};
use indicatif::{ProgressBar, ProgressStyle};
use serde_json::json;

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::link;
use crate::ops;
use crate::ops::apps::ResolveSource;
use crate::ops::up::{UpOptions, execute_up};
use crate::output::{
    OutputOpts, confirm, domain_url, format_duration, parse_duration_secs, print_log,
    print_structured, short,
};

#[derive(Args)]
pub struct DeployArgs {
    /// App name or id (`project/app` if ambiguous). Defaults to `hoplet.toml` or Git `origin`.
    pub app: Option<String>,
    /// Build the local working directory locally (Docker/Podman/Railpack) and upload only changed layers.
    #[arg(long, alias = "local", conflicts_with = "remote_build")]
    pub local_build: bool,
    /// Upload local working directory changes as a zstd delta and build on the server.
    #[arg(long, conflicts_with = "local_build")]
    pub remote_build: bool,
    /// Deploy as an ephemeral preview (defaults to current Git branch name when omitted).
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    pub preview: Option<String>,
    /// Git branch to deploy for a `--preview` environment (defaults to current local branch).
    #[arg(long)]
    pub branch: Option<String>,
    /// Skip `.hoplet/cache.json` no-op check when using `--local-build` or `--remote-build`.
    #[arg(long)]
    pub force: bool,
    /// Return as soon as the deployment is queued.
    #[arg(long)]
    pub no_follow: bool,
    /// If a deployment is already in progress, attach to its log stream automatically.
    #[arg(long)]
    pub attach: bool,
    /// Confirm the app reports healthy (`running`) after the deployment completes.
    #[arg(long)]
    pub wait_healthy: bool,
    /// Abort waiting after this duration (e.g. `10m`, `300s`).
    #[arg(long)]
    pub timeout: Option<String>,
}

#[derive(Args)]
pub struct StartArgs {
    /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
    pub app: Option<String>,
    /// Return as soon as the start deployment is queued.
    #[arg(long)]
    pub no_follow: bool,
    /// Confirm the app reports healthy (`running`) after starting.
    #[arg(long)]
    pub wait_healthy: bool,
    /// Abort waiting after this duration (e.g. `5m`, `120s`).
    #[arg(long)]
    pub timeout: Option<String>,
}

#[derive(Args)]
pub struct RestartArgs {
    /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
    pub app: Option<String>,
    /// Return as soon as the restart deployment is queued.
    #[arg(long)]
    pub no_follow: bool,
    /// Confirm the app reports healthy (`running`) after restarting.
    #[arg(long)]
    pub wait_healthy: bool,
    /// Abort waiting after this duration (e.g. `5m`, `120s`).
    #[arg(long)]
    pub timeout: Option<String>,
}

#[derive(Args)]
pub struct RollbackArgs {
    /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
    pub app: Option<String>,
    /// Deployment id (or at least 4 characters of its prefix/suffix). Defaults to the previous live one.
    pub deployment: Option<String>,
    /// Return as soon as the rollback is queued.
    #[arg(long)]
    pub no_follow: bool,
    /// Confirm the app reports healthy (`running`) after rolling back.
    #[arg(long)]
    pub wait_healthy: bool,
    /// Abort waiting after this duration (e.g. `5m`, `120s`).
    #[arg(long)]
    pub timeout: Option<String>,
}

#[derive(Args)]
pub struct StopArgs {
    /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
    pub app: Option<String>,
}

#[derive(Args)]
pub struct WakeArgs {
    /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
    pub app: Option<String>,
}

pub(crate) struct FollowOptions {
    pub(crate) no_follow: bool,
    pub(crate) wait_healthy: bool,
    pub(crate) timeout: Option<Duration>,
    pub(crate) verb: &'static str,
}

pub async fn run_deploy(api: &Client, args: DeployArgs, out: OutputOpts) -> CliResult<()> {
    let timeout = args
        .timeout
        .as_deref()
        .map(parse_duration_secs)
        .transpose()?;
    let structured = out.is_structured() || out.is_name();
    let resolved = ops::apps::resolve_app_or_linked_detailed(api, args.app.as_deref()).await?;
    let app = resolved.app;

    if !structured && let ResolveSource::GitOrigin { .. } = &resolved.via {
        eprintln!(
            "→ Matched app {}/{} via git origin",
            app.project_name, app.name
        );
    }

    let catalog_stack = app.build_type == hoplet_api::BuildType::Compose
        && app.compose_path.starts_with("hoplet-catalog-")
        && app.compose_path.ends_with(".yml");
    let deploy_from_local_tree = args.local_build
        || args.remote_build
        || (app.source_kind == hoplet_api::SourceKind::Local && !catalog_stack);

    // Preview deployment path (works for both remote Git and local build/upload).
    if let Some(preview_arg) = args.preview {
        let cwd = std::env::current_dir().ok();
        let current_branch = cwd.as_deref().and_then(link::read_current_branch);
        let git_branch = args
            .branch
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or(current_branch);
        let preview_name = if preview_arg.trim().is_empty() {
            git_branch.clone().unwrap_or_else(|| "preview".into())
        } else {
            preview_arg.trim().to_owned()
        };

        let prev = api
            .create_app_preview(
                &app.id,
                &hoplet_api::CreatePreviewRequest {
                    preview_name: preview_name.clone(),
                    git_branch,
                    image_ref: None,
                    source_dir: None,
                    pr_number: None,
                    defer_deploy: deploy_from_local_tree,
                    ..Default::default()
                },
            )
            .await?;

        if !deploy_from_local_tree {
            if out.is_structured() {
                return out.print_value(&prev);
            }
            println!(
                "✔ Preview   {}  {}",
                prev.preview_name,
                prev.url
                    .as_deref()
                    .unwrap_or("(no preview domain configured in [previews])")
            );
            return Ok(());
        }

        if !structured {
            eprintln!(
                "→ Preview   {}  {}",
                prev.preview_name,
                prev.url
                    .as_deref()
                    .unwrap_or("(building & uploading local checkout)")
            );
        }
        let preview_app = api.get_app(&prev.id).await?;
        let summary = execute_up(
            api,
            &UpOptions {
                target_app: Some(preview_app),
                local_build: args.local_build,
                remote_build: args.remote_build,
                force: args.force,
                ..Default::default()
            },
            |msg| {
                if !structured {
                    eprintln!("  {msg}");
                }
            },
        )
        .await?;
        if summary.mode == "noop" {
            if out.is_structured() {
                return out.print_value(&summary);
            }
            println!(
                "✔ Nothing to deploy (working tree unchanged since last deploy; pass --force to override)"
            );
            return Ok(());
        }
        return after_enqueue(
            api,
            &summary.app,
            summary.deployment,
            FollowOptions {
                no_follow: args.no_follow,
                wait_healthy: args.wait_healthy,
                timeout,
                verb: "Deploying preview",
            },
            out,
        )
        .await;
    }

    // Direct local working-tree build/upload onto the resolved existing app (never creates a new app).
    if deploy_from_local_tree {
        let summary = execute_up(
            api,
            &UpOptions {
                target_app: Some(app),
                local_build: args.local_build,
                remote_build: args.remote_build,
                force: args.force,
                ..Default::default()
            },
            |msg| {
                if !structured {
                    eprintln!("  {msg}");
                }
            },
        )
        .await?;
        if summary.mode == "noop" {
            if out.is_structured() {
                return out.print_value(&summary);
            }
            println!(
                "✔ Nothing to deploy (working tree unchanged since last deploy; pass --force to override)"
            );
            return Ok(());
        }
        return after_enqueue(
            api,
            &summary.app,
            summary.deployment,
            FollowOptions {
                no_follow: args.no_follow,
                wait_healthy: args.wait_healthy,
                timeout,
                verb: "Deploying",
            },
            out,
        )
        .await;
    }

    // Remote Git deploy: warn if the local checkout has uncommitted edits or unpushed commits.
    if !structured
        && app.source_kind == hoplet_api::SourceKind::Git
        && let Ok(cwd) = std::env::current_dir()
        && let Some(origin) = link::read_origin_url(&cwd)
        && link::normalize_git_url(&origin)
            == app.git_url.as_deref().and_then(link::normalize_git_url)
        && let Some((dirty, ahead)) = link::inspect_git_dirty(&cwd)
        && (dirty > 0 || ahead > 0)
    {
        let mut parts = Vec::new();
        if dirty > 0 {
            parts.push(format!(
                "{dirty} uncommitted file{}",
                if dirty == 1 { "" } else { "s" }
            ));
        }
        if ahead > 0 {
            parts.push(format!(
                "{ahead} unpushed commit{}",
                if ahead == 1 { "" } else { "s" }
            ));
        }
        eprintln!(
            "! Warning: {} in this checkout will NOT be included in a remote Git deploy.",
            parts.join(" and ")
        );
        eprintln!(
            "  Tip: push first, or run `hoplet deploy --local-build` (or `--remote-build`) to deploy your local working copy."
        );
    }

    let dep = match api.deploy_app(&app.id).await {
        Ok(dep) => dep,
        Err(CliError::Conflict(msg)) => {
            if let Some(active) = find_active_deployment(api, &app.id).await? {
                if args.attach {
                    if !out.is_structured() {
                        eprintln!(
                            "Attaching to in-progress deployment {} for {}",
                            short(&active.id),
                            app.name
                        );
                    }
                    active
                } else if !out.is_structured() && std::io::stdin().is_terminal() {
                    eprint!(
                        "A deployment ({}) is already in progress for {}. Attach to its logs? [Y/n]: ",
                        short(&active.id),
                        app.name
                    );
                    std::io::stderr().flush().ok();
                    let mut answer = String::new();
                    std::io::stdin().read_line(&mut answer)?;
                    let a = answer.trim().to_ascii_lowercase();
                    if a.is_empty() || a == "y" || a == "yes" {
                        active
                    } else {
                        return Err(CliError::conflict(format!(
                            "{msg}. Follow it with: hoplet deployments logs {}",
                            active.id
                        )));
                    }
                } else {
                    return Err(CliError::conflict(format!(
                        "{msg}. Pass --attach or follow it with: hoplet deployments logs {}",
                        active.id
                    )));
                }
            } else {
                return Err(CliError::conflict(msg));
            }
        }
        Err(e) => return Err(e),
    };
    after_enqueue(
        api,
        &app,
        dep,
        FollowOptions {
            no_follow: args.no_follow,
            wait_healthy: args.wait_healthy,
            timeout,
            verb: "Deploying",
        },
        out,
    )
    .await
}

pub async fn run_start(api: &Client, args: StartArgs, out: OutputOpts) -> CliResult<()> {
    let timeout = args
        .timeout
        .as_deref()
        .map(parse_duration_secs)
        .transpose()?;
    let app = ops::apps::resolve_app_or_linked(api, args.app.as_deref()).await?;
    let dep = api.start_app(&app.id).await?;
    after_enqueue(
        api,
        &app,
        dep,
        FollowOptions {
            no_follow: args.no_follow,
            wait_healthy: args.wait_healthy,
            timeout,
            verb: "Starting",
        },
        out,
    )
    .await
}

pub async fn run_restart(api: &Client, args: RestartArgs, out: OutputOpts) -> CliResult<()> {
    let timeout = args
        .timeout
        .as_deref()
        .map(parse_duration_secs)
        .transpose()?;
    let app = ops::apps::resolve_app_or_linked(api, args.app.as_deref()).await?;
    let dep = api.restart_app(&app.id).await?;
    after_enqueue(
        api,
        &app,
        dep,
        FollowOptions {
            no_follow: args.no_follow,
            wait_healthy: args.wait_healthy,
            timeout,
            verb: "Restarting",
        },
        out,
    )
    .await
}

pub async fn run_rollback(api: &Client, args: RollbackArgs, out: OutputOpts) -> CliResult<()> {
    let timeout = args
        .timeout
        .as_deref()
        .map(parse_duration_secs)
        .transpose()?;
    let app = ops::apps::resolve_app_or_linked(api, args.app.as_deref()).await?;
    let dep = ops::deployments::enqueue_rollback(api, &app, args.deployment.as_deref()).await?;
    after_enqueue(
        api,
        &app,
        dep,
        FollowOptions {
            no_follow: args.no_follow,
            wait_healthy: args.wait_healthy,
            timeout,
            verb: "Rolling back",
        },
        out,
    )
    .await
}

pub async fn run_stop(api: &Client, args: StopArgs, out: OutputOpts) -> CliResult<()> {
    let app = ops::apps::resolve_app_or_linked(api, args.app.as_deref()).await?;
    confirm(
        &format!(
            "Stop {}/{}? Its container will be removed until started again.",
            app.project_name, app.name
        ),
        out.yes,
    )?;
    let stopped = api.stop_app(&app.id).await?;
    if out.is_structured() {
        return print_structured(&stopped, out.format);
    }
    if out.is_name() {
        println!("{}", app.name);
        return Ok(());
    }
    println!("Stopped {}", app.name);
    Ok(())
}

pub async fn run_wake(api: &Client, args: WakeArgs, out: OutputOpts) -> CliResult<()> {
    let app = ops::apps::resolve_app_or_linked(api, args.app.as_deref()).await?;
    let resp = api.wake_app(&app.id).await?;
    if out.is_structured() {
        return print_structured(&resp, out.format);
    }
    if out.is_name() {
        println!("{}", app.name);
        return Ok(());
    }
    println!("Woke {}", app.name);
    Ok(())
}

async fn find_active_deployment(api: &Client, app_id: &str) -> CliResult<Option<Deployment>> {
    let deps = api.list_deployments(app_id).await?;
    Ok(deps.into_iter().find(|d| !d.status.is_finished()))
}

pub(crate) async fn after_enqueue(
    api: &Client,
    app: &App,
    dep: Deployment,
    opts: FollowOptions,
    out: OutputOpts,
) -> CliResult<()> {
    if opts.no_follow {
        if out.is_structured() {
            return print_structured(&dep, out.format);
        }
        if out.is_name() {
            println!("{}", dep.id);
            return Ok(());
        }
        println!("Queued deployment {} for {}", short(&dep.id), app.name);
        return Ok(());
    }

    let started = Instant::now();
    let structured = out.is_structured() || out.is_name();
    let spinner = if !structured && std::io::stderr().is_terminal() {
        let pb = ProgressBar::new_spinner();
        pb.set_style(
            ProgressStyle::with_template("{spinner:.cyan} {msg} ({elapsed})")
                .unwrap_or_else(|_| ProgressStyle::default_spinner()),
        );
        pb.set_message(format!("{} {} ({})", opts.verb, app.name, short(&dep.id)));
        pb.enable_steady_tick(Duration::from_millis(100));
        Some(pb)
    } else {
        if !structured {
            eprintln!("{} {} ({})", opts.verb, app.name, short(&dep.id));
        }
        None
    };

    let follow_fut = ops::deployments::follow_deployment(api, &dep.id, |data| {
        if structured {
            return;
        }
        if let Some(pb) = &spinner {
            if let Ok(line) = serde_json::from_str::<LogLine>(data) {
                if line.stream == "build" {
                    pb.set_message(format!("Building {} ({})", app.name, short(&dep.id)));
                } else if line.stream == "deploy" {
                    pb.set_message(format!("Deploying {} ({})", app.name, short(&dep.id)));
                }
                pb.suspend(|| print_log(data, false));
            } else {
                pb.suspend(|| print_log(data, false));
            }
        } else {
            print_log(data, false);
        }
    });

    let timed_follow = async {
        match opts.timeout {
            Some(limit) => tokio::time::timeout(limit, follow_fut).await.map_err(|_| {
                CliError::network(format!(
                    "timed out after {} waiting for deployment {}",
                    format_duration(limit),
                    short(&dep.id)
                ))
            })?,
            None => follow_fut.await,
        }
    };

    let outcome = tokio::select! {
        res = timed_follow => {
            if let Some(pb) = &spinner {
                pb.finish_and_clear();
            }
            res?
        }
        _ = tokio::signal::ctrl_c() => {
            if let Some(pb) = &spinner {
                pb.finish_and_clear();
            }
            return Err(CliError::detached(format!(
                "\nDetached. Deployment {} continues on the server. Follow it with: hoplet deployments logs {}",
                short(&dep.id),
                dep.id
            )));
        }
    };

    let elapsed = started.elapsed();

    match outcome.status.as_deref() {
        Some("running") => {
            let mut domains = outcome.domains;
            if opts.wait_healthy {
                let remaining = opts
                    .timeout
                    .map(|t| t.saturating_sub(elapsed).max(Duration::from_secs(5)))
                    .unwrap_or(Duration::from_secs(60));
                let healthy_app = wait_app_healthy(api, &app.id, &dep.id, remaining).await?;
                if domains.is_empty() {
                    domains = healthy_app.domains;
                }
            } else if domains.is_empty()
                && let Ok(fresh) = api.get_app(&app.id).await
            {
                domains = fresh.domains;
            }

            if out.is_structured() {
                let final_dep = api.get_deployment(&dep.id).await.unwrap_or(dep);
                return print_structured(
                    &json!({
                        "deployment": final_dep,
                        "status": "running",
                        "domains": domains,
                        "duration_ms": elapsed.as_millis() as u64,
                    }),
                    out.format,
                );
            }
            if out.is_name() {
                println!("{}", dep.id);
                return Ok(());
            }
            let dur = format_duration(elapsed);
            match domains.first() {
                Some(domain) => println!("Live at {} ({dur})", domain_url(domain, false)),
                None => println!("Live ({dur}). Add a domain to reach it from outside the server"),
            }
            Ok(())
        }
        None | Some("") => Err(CliError::network(format!(
            "the log stream ended before the deployment finished. Check: hoplet deployments show {}",
            dep.id
        ))),
        Some(other) => {
            if out.is_structured() {
                let final_dep = api.get_deployment(&dep.id).await.unwrap_or(dep);
                let _ = print_structured(
                    &json!({
                        "deployment": final_dep,
                        "status": other,
                        "duration_ms": elapsed.as_millis() as u64,
                    }),
                    out.format,
                );
            }
            Err(CliError::deploy_failed(format!(
                "deployment {other} after {}",
                format_duration(elapsed)
            )))
        }
    }
}

async fn wait_app_healthy(
    api: &Client,
    app_id: &str,
    deployment_id: &str,
    timeout: Duration,
) -> CliResult<App> {
    let deadline = Instant::now() + timeout;
    loop {
        let app = api.get_app(app_id).await?;
        if app.status == AppStatus::Running
            && (app.current_deployment_id.as_deref() == Some(deployment_id)
                || app.current_deployment_id.is_some())
        {
            return Ok(app);
        }
        if app.status == AppStatus::Failed {
            return Err(CliError::deploy_failed(format!(
                "{} entered failed state after deploy",
                app.name
            )));
        }
        if Instant::now() >= deadline {
            return Err(CliError::network(format!(
                "timed out waiting for {} to report healthy",
                app.name
            )));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}
