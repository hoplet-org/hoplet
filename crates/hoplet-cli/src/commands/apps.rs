//! `hoplet apps [ls|show|create|set|rm]`.

use clap::{Args, Subcommand};
use hoplet_api::{CreateAppRequest, SetEnvVarRequest, SourceKind, UpdateAppRequest};
use serde_json::json;

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::ops;
use crate::output::{
    OutputOpts, confirm, domain_url, label, parse_duration_secs, print_names, print_structured,
    short, style_status, table,
};

fn parse_sleep_after(raw: &str) -> CliResult<u64> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if matches!(trimmed.as_str(), "0" | "off" | "never" | "none" | "false") {
        return Ok(0);
    }
    Ok(parse_duration_secs(&trimmed)?.as_secs())
}

#[derive(Args)]
pub struct AppsArgs {
    /// Only apps in this project (name or id).
    #[arg(long)]
    pub project: Option<String>,
    /// Include ephemeral preview apps.
    #[arg(long)]
    pub include_previews: bool,
    #[command(subcommand)]
    pub command: Option<AppsCommand>,
}

#[derive(Subcommand)]
pub enum AppsCommand {
    /// List apps.
    Ls {
        /// Only apps in this project (name or id).
        #[arg(long)]
        project: Option<String>,
        /// Include ephemeral preview apps.
        #[arg(long)]
        include_previews: bool,
    },
    /// Show full configuration, status, and domains for one app.
    Show {
        /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
        app: Option<String>,
    },
    /// Create a new app from a prebuilt container image or a Git repository.
    Create {
        /// App name.
        name: String,
        /// Project name, slug, or id.
        #[arg(long)]
        project: String,
        /// Prebuilt container image (e.g. `nginx:alpine`). Mutually exclusive with `--git`.
        #[arg(long, conflicts_with = "git")]
        image: Option<String>,
        /// Git repository URL (`https://` or `ssh://`). Mutually exclusive with `--image`.
        #[arg(long, conflicts_with = "image")]
        git: Option<String>,
        /// Git branch to deploy (defaults to repo default branch).
        #[arg(long)]
        branch: Option<String>,
        /// Enable deploy-on-push for Git apps.
        #[arg(long)]
        auto_deploy: bool,
        /// Dockerfile path relative to repo root.
        #[arg(long)]
        dockerfile: Option<String>,
        /// Build strategy: `auto`, `dockerfile`, `railpack`, `spa`, or `compose`.
        #[arg(long)]
        build_type: Option<String>,
        /// Docker Compose file path relative to repo root (for `--build-type compose`).
        #[arg(long = "compose-file")]
        compose_path: Option<String>,
        /// Ingress service name inside the compose file (optional; auto-detected if omitted).
        #[arg(long)]
        compose_service: Option<String>,
        /// Build command override (for Railpack or Static / SPA builds).
        #[arg(long)]
        build_cmd: Option<String>,
        /// Start command override (for Railpack builds).
        #[arg(long)]
        start_cmd: Option<String>,
        /// One-off release command run before switching traffic (e.g. database migrations).
        #[arg(long)]
        release_cmd: Option<String>,
        /// Static / SPA output directory (e.g. `dist`, `build`, `out`).
        #[arg(long)]
        output_dir: Option<String>,
        /// Disable SPA fallback (`/index.html`) for multi-page static sites.
        #[arg(long)]
        no_spa: bool,
        /// Container port the app listens on.
        #[arg(long, default_value_t = 80)]
        port: u16,
        /// Memory limit in MB (default 512).
        #[arg(long)]
        memory: Option<u32>,
        /// CPU limit in millicores (e.g. 500 = 0.5 CPU).
        #[arg(long)]
        cpu: Option<u32>,
        /// HTTP health check path (e.g. `/health`).
        #[arg(long)]
        health: Option<String>,
        /// Scale to zero after idle duration (e.g. `5m`, `10m`, `1h`, or `off`).
        #[arg(long)]
        sleep_after: Option<String>,
        /// Persistent volume mount paths inside the container (repeatable).
        #[arg(long = "volume")]
        volumes: Vec<String>,
        /// Initial environment variables (`KEY=VALUE`, repeatable; stored as secrets).
        #[arg(long = "env", value_name = "KEY=VALUE")]
        env: Vec<String>,
    },
    /// Update an app's settings (takes effect on the next deploy).
    Set {
        /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
        app: Option<String>,
        /// Rename the app.
        #[arg(long)]
        name: Option<String>,
        /// Change container image (image apps).
        #[arg(long)]
        image: Option<String>,
        /// Change Git repository URL (git apps).
        #[arg(long)]
        git: Option<String>,
        /// Change Git branch (empty string resets to repo default).
        #[arg(long)]
        branch: Option<String>,
        /// Change Dockerfile path.
        #[arg(long)]
        dockerfile: Option<String>,
        /// Change build strategy: `auto`, `dockerfile`, `railpack`, `spa`, or `compose`.
        #[arg(long)]
        build_type: Option<String>,
        /// Change Docker Compose file path.
        #[arg(long = "compose-file")]
        compose_path: Option<String>,
        /// Change compose ingress service name (empty string resets to auto-detect).
        #[arg(long)]
        compose_service: Option<String>,
        /// Change build command override (empty string resets to auto).
        #[arg(long)]
        build_cmd: Option<String>,
        /// Change start command override (empty string resets to auto).
        #[arg(long)]
        start_cmd: Option<String>,
        /// Change release command run before traffic switch (empty string clears).
        #[arg(long)]
        release_cmd: Option<String>,
        /// Change Static / SPA output directory (e.g. `dist`, `build`, `out`).
        #[arg(long)]
        output_dir: Option<String>,
        /// Disable SPA fallback (`/index.html`) for multi-page static sites.
        #[arg(long)]
        no_spa: bool,
        /// Change container port.
        #[arg(long)]
        port: Option<u16>,
        /// Change memory limit in MB (0 goes back to the 512 MB default).
        #[arg(long)]
        memory: Option<u32>,
        /// Change CPU limit in millicores (0 removes limit).
        #[arg(long)]
        cpu: Option<u32>,
        /// Change health check path (empty string switches to TCP check).
        #[arg(long)]
        health: Option<String>,
        /// Enable or disable deploy-on-push for Git apps.
        #[arg(long)]
        auto_deploy: Option<bool>,
        /// Scale to zero after idle duration (e.g. `5m`, `10m`, `1h`, or `off` to disable).
        #[arg(long)]
        sleep_after: Option<String>,
        /// Replace persistent volume mount paths inside the container (repeatable).
        #[arg(long = "volume")]
        volumes: Option<Vec<String>>,
    },
    /// Delete an app, its containers, volumes, variables, and domains.
    Rm {
        /// App name, `project/app`, or id. Defaults to `hoplet.toml`.
        app: Option<String>,
    },
}

pub async fn run(api: &Client, args: AppsArgs, out: OutputOpts) -> CliResult<()> {
    match args.command {
        None => list(api, args.project.as_deref(), args.include_previews, out).await,
        Some(AppsCommand::Ls {
            project,
            include_previews,
        }) => {
            list(
                api,
                project.as_deref().or(args.project.as_deref()),
                include_previews || args.include_previews,
                out,
            )
            .await
        }
        Some(AppsCommand::Show { app }) => show(api, app.as_deref(), out).await,
        Some(AppsCommand::Create {
            name,
            project,
            image,
            git,
            branch,
            auto_deploy,
            dockerfile,
            build_type,
            compose_path,
            compose_service,
            build_cmd,
            start_cmd,
            release_cmd,
            output_dir,
            no_spa,
            port,
            memory,
            cpu,
            health,
            sleep_after,
            volumes,
            env,
        }) => {
            let sleep_after_secs = sleep_after.as_deref().map(parse_sleep_after).transpose()?;
            let source_kind = match (&image, &git) {
                (Some(_), None) => SourceKind::Image,
                (None, Some(_)) => SourceKind::Git,
                _ => {
                    return Err(CliError::message(
                        "specify either --image <ref> or --git <url>",
                    ));
                }
            };
            let parsed_build_type = match build_type.as_deref() {
                Some(raw) => Some(hoplet_api::BuildType::parse(&raw.to_ascii_lowercase()).ok_or_else(
                    || {
                        CliError::message(format!(
                            "invalid --build-type `{raw}` (expected auto, dockerfile, railpack, spa, or compose)"
                        ))
                    },
                )?),
                None => None,
            };
            let is_spa =
                parsed_build_type == Some(hoplet_api::BuildType::Spa) || output_dir.is_some();
            let static_site = is_spa.then(|| hoplet_api::StaticSiteSpec {
                output: output_dir.unwrap_or_else(|| "dist".into()),
                spa: !no_spa,
                headers: std::collections::BTreeMap::new(),
                redirects: Vec::new(),
            });
            let env_pairs = ops::env::parse_pairs(&env)?;
            let proj = ops::projects::resolve_project(api, &project).await?;
            let req = CreateAppRequest {
                project_id: proj.id,
                name,
                source_kind,
                build_type: parsed_build_type,
                image,
                git_url: git,
                git_branch: branch,
                auto_deploy: auto_deploy.then_some(true),
                dockerfile_path: dockerfile,
                compose_path,
                compose_service,
                port,
                memory_mb: memory,
                cpu_millis: cpu,
                health_path: health,
                volumes,
                env: env_pairs
                    .into_iter()
                    .map(|(key, value)| SetEnvVarRequest {
                        key,
                        value,
                        is_secret: true,
                    })
                    .collect(),
                framework: None,
                service_kind: is_spa.then_some(hoplet_api::ServiceKind::Static),
                build_cmd,
                start_cmd,
                release_cmd,
                from_service: None,
                memory_high_mb: None,
                sleep_after_secs,
                static_site,
                build_env: std::collections::BTreeMap::new(),
                runtime: None,
                health_grace_secs: None,
            };
            let created = api.create_app(&req).await?;
            if out.is_structured() {
                return print_structured(&created, out.format);
            }
            if out.is_name() {
                println!("{}/{}", created.project_name, created.name);
                return Ok(());
            }
            println!(
                "Created app {}/{} ({})",
                created.project_name, created.name, created.id
            );
            println!(
                "Deploy it with: hoplet deploy {}/{}",
                created.project_name, created.name
            );
            Ok(())
        }
        Some(AppsCommand::Set {
            app,
            name,
            image,
            git,
            branch,
            dockerfile,
            build_type,
            compose_path,
            compose_service,
            build_cmd,
            start_cmd,
            release_cmd,
            output_dir,
            no_spa,
            port,
            memory,
            cpu,
            health,
            auto_deploy,
            sleep_after,
            volumes,
        }) => {
            let sleep_after_secs = sleep_after.as_deref().map(parse_sleep_after).transpose()?;
            let deploy_time_changed = name.is_some()
                || image.is_some()
                || git.is_some()
                || branch.is_some()
                || dockerfile.is_some()
                || build_type.is_some()
                || compose_path.is_some()
                || compose_service.is_some()
                || build_cmd.is_some()
                || start_cmd.is_some()
                || release_cmd.is_some()
                || output_dir.is_some()
                || no_spa
                || port.is_some()
                || memory.is_some()
                || cpu.is_some()
                || health.is_some()
                || volumes.is_some();
            let any_flag =
                deploy_time_changed || auto_deploy.is_some() || sleep_after_secs.is_some();
            if !any_flag {
                return Err(CliError::message(
                    "pass at least one flag to update (run `hoplet apps set --help` to see options)",
                ));
            }
            let existing = ops::apps::resolve_app_or_linked(api, app.as_deref()).await?;
            let parsed_build_type = match build_type.as_deref() {
                Some(raw) => Some(hoplet_api::BuildType::parse(&raw.to_ascii_lowercase()).ok_or_else(
                    || {
                        CliError::message(format!(
                            "invalid --build-type `{raw}` (expected auto, dockerfile, railpack, spa, or compose)"
                        ))
                    },
                )?),
                None => None,
            };
            let static_site = if output_dir.is_some() || no_spa {
                let mut spec = existing
                    .static_site
                    .clone()
                    .unwrap_or(hoplet_api::StaticSiteSpec {
                        output: "dist".into(),
                        spa: true,
                        headers: std::collections::BTreeMap::new(),
                        redirects: Vec::new(),
                    });
                if let Some(dir) = output_dir {
                    spec.output = dir;
                }
                if no_spa {
                    spec.spa = false;
                }
                Some(spec)
            } else {
                None
            };
            let req = UpdateAppRequest {
                name,
                build_type: parsed_build_type,
                image,
                git_url: git,
                git_branch: branch,
                dockerfile_path: dockerfile,
                compose_path,
                compose_service,
                build_cmd,
                start_cmd,
                release_cmd,
                static_site,
                port,
                memory_mb: memory,
                cpu_millis: cpu,
                health_path: health,
                auto_deploy,
                sleep_after_secs,
                volumes,
                ..Default::default()
            };
            let updated = api.update_app(&existing.id, &req).await?;
            if out.is_structured() {
                return print_structured(&updated, out.format);
            }
            if out.is_name() {
                println!("{}/{}", updated.project_name, updated.name);
                return Ok(());
            }
            println!("Updated {}/{}", updated.project_name, updated.name);
            if deploy_time_changed {
                println!(
                    "Changes apply on the next deploy: hoplet deploy {}",
                    updated.name
                );
            } else {
                if let Some(enabled) = auto_deploy {
                    println!(
                        "Auto-deploy {} (takes effect immediately).",
                        if enabled { "enabled" } else { "disabled" }
                    );
                }
                if let Some(secs) = sleep_after_secs {
                    if secs == 0 {
                        println!("Idle sleep disabled (takes effect immediately).");
                    } else {
                        println!("Idle sleep set to {secs}s (takes effect immediately).");
                    }
                }
            }
            Ok(())
        }
        Some(AppsCommand::Rm { app }) => {
            let existing = ops::apps::resolve_app_or_linked(api, app.as_deref()).await?;
            confirm(
                &format!(
                    "Delete app {}/{} and all of its containers, volumes, and domains?",
                    existing.project_name, existing.name
                ),
                out.yes,
            )?;
            api.delete_app(&existing.id).await?;
            if out.is_structured() {
                return print_structured(
                    &json!({
                        "deleted": format!("{}/{}", existing.project_name, existing.name),
                        "id": existing.id,
                    }),
                    out.format,
                );
            }
            if out.is_name() {
                println!("{}/{}", existing.project_name, existing.name);
                return Ok(());
            }
            println!("Deleted {}/{}", existing.project_name, existing.name);
            Ok(())
        }
    }
}

async fn list(
    api: &Client,
    project: Option<&str>,
    include_previews: bool,
    out: OutputOpts,
) -> CliResult<()> {
    let mut apps = ops::apps::list_apps(api, project).await?;
    if !include_previews {
        apps.retain(|a| a.parent_app_id.is_none());
    }
    if out.is_structured() {
        return print_structured(&apps, out.format);
    }
    if out.is_name() {
        let names: Vec<String> = apps
            .iter()
            .map(|a| format!("{}/{}", a.project_name, a.name))
            .collect();
        print_names(&names);
        return Ok(());
    }
    let rows = apps
        .iter()
        .map(|a| {
            let source = match a.source_kind {
                SourceKind::Local => "Local upload (hoplet up)".to_string(),
                _ => a
                    .image
                    .clone()
                    .or_else(|| a.git_url.clone())
                    .unwrap_or_default(),
            };
            let url = a
                .primary_url
                .clone()
                .or_else(|| a.domains.first().map(|d| domain_url(d, false)))
                .unwrap_or_default();
            let status_label = if a.sleeping {
                "sleeping".to_string()
            } else {
                label(&a.status)
            };
            vec![
                format!("{}/{}", a.project_name, a.name),
                style_status(&status_label),
                source,
                url,
            ]
        })
        .collect();
    table(
        &["APP", "STATUS", "SOURCE", "URL"],
        rows,
        Some("No apps found."),
        out.wide,
    );
    Ok(())
}

async fn show(api: &Client, wanted: Option<&str>, out: OutputOpts) -> CliResult<()> {
    let app = ops::apps::resolve_app_or_linked(api, wanted).await?;
    let app = api.get_app(&app.id).await?;
    if out.is_structured() {
        return print_structured(&app, out.format);
    }
    if out.is_name() {
        println!("{}/{}", app.project_name, app.name);
        return Ok(());
    }
    println!("{}/{} ({})", app.project_name, app.name, app.id);
    let status_label = if app.sleeping {
        "sleeping".to_string()
    } else {
        label(&app.status)
    };
    println!("Status      {}", style_status(&status_label));
    let source_display = match app.source_kind {
        SourceKind::Local => "Local upload (hoplet up)".to_string(),
        _ => label(&app.source_kind),
    };
    println!("Source      {source_display}");
    if let Some(image) = &app.image {
        println!("Image       {image}");
    }
    if app.source_kind != SourceKind::Image {
        println!("Build type  {}", app.build_type.as_str());
    }
    if let Some(git_url) = &app.git_url {
        let branch = app.git_branch.as_deref().unwrap_or("(default)");
        println!("Git         {git_url} ({branch})");
        match app.build_type {
            hoplet_api::BuildType::Compose => {
                println!("Compose     {}", app.compose_path);
                if let Some(svc) = &app.compose_service {
                    println!("Service     {svc}");
                }
            }
            hoplet_api::BuildType::Spa => {
                if let Some(st) = &app.static_site {
                    println!(
                        "Static out  {} (SPA fallback: {})",
                        st.output,
                        if st.spa { "on" } else { "off" }
                    );
                }
            }
            hoplet_api::BuildType::Railpack => {}
            hoplet_api::BuildType::Dockerfile | hoplet_api::BuildType::Auto => {
                println!("Dockerfile  {}", app.dockerfile_path);
            }
        }
        println!("Auto-deploy {}", if app.auto_deploy { "on" } else { "off" });
    }
    if let Some(build_cmd) = &app.build_cmd {
        println!("Build cmd   {build_cmd}");
    }
    if let Some(start_cmd) = &app.start_cmd {
        println!("Start cmd   {start_cmd}");
    }
    if let Some(release_cmd) = &app.release_cmd {
        println!("Release cmd {release_cmd}");
    }
    println!("Port        {}", app.port);
    if let Some(hp) = app.host_port {
        println!("Loopback    http://127.0.0.1:{hp}");
    }
    match app.memory_mb {
        Some(mem) => println!("Memory      {mem} MB"),
        None if app.build_type == hoplet_api::BuildType::Spa => {}
        None => println!("Memory      512 MB (default)"),
    }
    if let Some(cpu) = app.cpu_millis {
        println!("CPU         {cpu}m");
    }
    if let Some(health) = &app.health_path {
        println!("Health      {health}");
    }
    if let Some(secs) = app.sleep_after_secs.filter(|&s| s > 0) {
        println!("Idle sleep  {secs}s");
    }
    if let Some(dep_id) = &app.current_deployment_id {
        println!("Deployment  {} ({dep_id})", short(dep_id));
    }
    if !app.domains.is_empty() {
        let urls: Vec<String> = app
            .domains
            .iter()
            .enumerate()
            .map(|(idx, d)| {
                if idx == 0 {
                    app.primary_url
                        .clone()
                        .unwrap_or_else(|| domain_url(d, false))
                } else {
                    domain_url(d, false)
                }
            })
            .collect();
        println!("Domains     {}", urls.join(", "));
    }
    if !app.volumes.is_empty() {
        println!("Volumes     {}", app.volumes.join(", "));
    }
    if let Some(crash) = &app.last_crash {
        println!(
            "Last crash  {} ({} restarts): {}",
            crash.at, crash.restarts, crash.reason
        );
    }
    Ok(())
}
