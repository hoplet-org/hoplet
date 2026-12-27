//! `hoplet up`: deploy a local project directory or pre-compiled Linux binary without Git.

use std::path::PathBuf;

use clap::Args;

use crate::{
    api::Client,
    commands::deploy::{FollowOptions, after_enqueue},
    error::CliResult,
    ops::up::{UpOptions, execute_up},
    output::{OutputOpts, parse_duration_secs},
};

#[derive(Args)]
pub struct UpArgs {
    /// Local directory or pre-compiled Linux binary to deploy (defaults to `.`).
    pub path: Option<PathBuf>,
    /// Target Hoplet server/VM (saved context name or server URL).
    #[arg(long, value_name = "VM")]
    pub node: Option<String>,
    /// Target app name, `project/app`, or id. Defaults to `hoplet.toml` or folder/binary name.
    #[arg(long)]
    pub app: Option<String>,
    /// Project name, slug, or id (used when creating a new local app on first `hoplet up`).
    #[arg(long)]
    pub project: Option<String>,
    /// Deploy a pre-compiled Linux ELF binary directly with zero Dockerfile required.
    #[arg(long, value_name = "PATH")]
    pub binary: Option<PathBuf>,
    /// Stream a minimal zstd delta tarball and build on the server instead of building locally.
    #[arg(long)]
    pub remote_build: bool,
    /// Force building the container image locally (supports Dockerfile & local Railpack builds).
    #[arg(long, conflicts_with = "remote_build")]
    pub local_build: bool,
    /// Deploy as an ephemeral preview (defaults to current git branch name when no value is given).
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    pub preview: Option<String>,
    /// Force deploy even when `.hoplet/cache.json` indicates no files or spec changed.
    #[arg(long)]
    pub force: bool,
    /// Container port the app listens on.
    #[arg(long)]
    pub port: Option<u16>,
    /// Dockerfile or Containerfile path relative to the directory root.
    #[arg(long)]
    pub dockerfile: Option<String>,
    /// HTTP health check path (e.g. `/health`).
    #[arg(long)]
    pub health_path: Option<String>,
    /// Optional base image override for direct binary deploys (defaults to scratch/distroless).
    #[arg(long)]
    pub base_image: Option<String>,
    /// Optional command-line arguments passed to the binary in direct binary mode (repeatable).
    #[arg(long = "arg", value_name = "ARG")]
    pub binary_args: Vec<String>,
    /// Return as soon as the deployment is queued.
    #[arg(long)]
    pub no_follow: bool,
    /// Confirm the app reports healthy (`running`) after deployment completes.
    #[arg(long)]
    pub wait_healthy: bool,
    /// Abort waiting after this duration (e.g. `10m`, `300s`).
    #[arg(long)]
    pub timeout: Option<String>,
}

pub async fn run(api: &Client, args: UpArgs, out: OutputOpts) -> CliResult<()> {
    let timeout = args
        .timeout
        .as_deref()
        .map(parse_duration_secs)
        .transpose()?;
    let structured = out.is_structured() || out.is_name();

    if let Some(preview_arg) = args.preview {
        let cwd = std::env::current_dir().ok();
        let current_branch = cwd
            .as_deref()
            .and_then(crate::link::read_current_branch)
            .or_else(current_git_branch);
        let preview_name = if preview_arg.trim().is_empty() {
            current_branch.clone().unwrap_or_else(|| "preview".into())
        } else {
            preview_arg
        };
        let resolved =
            crate::ops::apps::resolve_app_or_linked_detailed(api, args.app.as_deref()).await?;
        let app = resolved.app;
        let prev = api
            .create_app_preview(
                &app.id,
                &hoplet_api::CreatePreviewRequest {
                    preview_name: preview_name.clone(),
                    git_branch: current_branch,
                    image_ref: None,
                    source_dir: None,
                    pr_number: None,
                    defer_deploy: true,
                    ..Default::default()
                },
            )
            .await?;
        if !structured {
            eprintln!(
                "→ Preview   {}  {}",
                prev.preview_name,
                prev.url
                    .as_deref()
                    .unwrap_or("(no preview domain configured in [previews])")
            );
        }
        let preview_app = api.get_app(&prev.id).await?;
        let summary = execute_up(
            api,
            &UpOptions {
                path: args.path,
                binary: args.binary,
                app: None,
                target_app: Some(preview_app),
                project: args.project,
                remote_build: args.remote_build,
                local_build: args.local_build,
                force: args.force,
                port: args.port,
                dockerfile: args.dockerfile,
                health_path: args.health_path,
                base_image: args.base_image,
                binary_args: args.binary_args,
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
                "✔ Nothing to deploy for preview {} (working tree and hoplet.toml unchanged since last deploy; pass --force to override)",
                prev.preview_name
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

    let summary = execute_up(
        api,
        &UpOptions {
            path: args.path,
            binary: args.binary,
            app: args.app,
            target_app: None,
            project: args.project,
            remote_build: args.remote_build,
            local_build: args.local_build,
            force: args.force,
            port: args.port,
            dockerfile: args.dockerfile,
            health_path: args.health_path,
            base_image: args.base_image,
            binary_args: args.binary_args,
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
            out.print_value(&summary)?;
        } else {
            println!(
                "✔ Nothing to deploy (working tree and hoplet.toml unchanged since last deploy; pass --force to override)"
            );
        }
        return Ok(());
    }

    after_enqueue(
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
    .await
}

fn current_git_branch() -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty() && s != "HEAD").then_some(s)
}
