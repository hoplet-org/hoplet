//! `hoplet catalog`: browse and deploy curated one-click apps from the server catalog.

use std::collections::BTreeMap;

use clap::{Args, Subcommand};
use hoplet_api::{CreateAppRequest, SetEnvVarRequest, SourceKind};
use serde_json::json;

use crate::{
    api::Client,
    error::{CliError, CliResult},
    ops,
    output::{OutputFormat, OutputOpts, print_names, print_structured, table},
};

#[derive(Args)]
pub struct CatalogArgs {
    #[command(subcommand)]
    pub action: CatalogCommand,
}

#[derive(Subcommand)]
pub enum CatalogCommand {
    /// List curated one-click app templates.
    #[command(alias = "list")]
    Ls {
        /// Filter by category (e.g. Productivity, Monitoring, Media).
        #[arg(long)]
        category: Option<String>,
        /// Filter by search term across id, name, description, category, or image.
        #[arg(long)]
        search: Option<String>,
    },
    /// Create and deploy an app from a catalog template.
    Deploy {
        /// Catalog template id (e.g. `uptime-kuma`, `gotify`, `vaultwarden`).
        template: String,
        /// Target Hoplet project (name, slug, or id).
        #[arg(long)]
        project: String,
        /// Override app name (defaults to template id).
        #[arg(long)]
        name: Option<String>,
        /// Override memory limit in MB (defaults to template memory).
        #[arg(long, value_name = "MB")]
        memory: Option<u32>,
        /// Override or supply template environment variables (`KEY=VALUE`, repeatable).
        #[arg(long = "env", value_name = "KEY=VALUE")]
        env: Vec<String>,
    },
}

pub async fn run(api: &Client, args: CatalogArgs, out: OutputOpts) -> CliResult<()> {
    match args.action {
        CatalogCommand::Ls { category, search } => {
            let mut templates = api.list_catalog().await?;
            if let Some(cat) = category.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                templates.retain(|t| t.category.eq_ignore_ascii_case(cat));
            }
            if let Some(q) = search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let needle = q.to_ascii_lowercase();
                templates.retain(|t| {
                    t.id.to_ascii_lowercase().contains(&needle)
                        || t.name.to_ascii_lowercase().contains(&needle)
                        || t.description.to_ascii_lowercase().contains(&needle)
                        || t.category.to_ascii_lowercase().contains(&needle)
                        || t.image.to_ascii_lowercase().contains(&needle)
                        || (!t.services.is_empty()
                            && format!("compose {}", t.services.join(" "))
                                .to_ascii_lowercase()
                                .contains(&needle))
                });
            }
            if out.format == OutputFormat::Name {
                let ids: Vec<String> = templates.iter().map(|t| t.id.clone()).collect();
                print_names(&ids);
                return Ok(());
            }
            if out.is_structured() {
                return print_structured(&templates, out.format);
            }
            let rows = templates
                .iter()
                .map(|t| {
                    let storage = if !t.services.is_empty() {
                        format!("Compose · {} services", t.services.len())
                    } else if t.volumes.is_empty() {
                        "stateless".into()
                    } else {
                        t.volumes.join(", ")
                    };
                    vec![
                        t.id.clone(),
                        t.name.clone(),
                        t.category.clone(),
                        format!("{} MB", t.memory_mb),
                        t.image.clone(),
                        storage,
                    ]
                })
                .collect();
            table(
                &["ID", "NAME", "CATEGORY", "MEMORY", "IMAGE", "STORAGE"],
                rows,
                Some("No catalog templates matched."),
                out.wide,
            );
            Ok(())
        }
        CatalogCommand::Deploy {
            template,
            project,
            name,
            memory,
            env,
        } => {
            let templates = api.list_catalog().await?;
            let tpl = templates
                .into_iter()
                .find(|t| t.id.eq_ignore_ascii_case(template.trim()))
                .ok_or_else(|| {
                    CliError::not_found(format!(
                        "no catalog template `{}` (run `hoplet catalog ls` to see available templates)",
                        template.trim()
                    ))
                })?;
            if !tpl.services.is_empty() && memory.is_some_and(|mb| mb != tpl.memory_mb) {
                return Err(CliError::message(
                    "Compose templates define per-service memory limits. Omit --memory.",
                ));
            }
            let proj = ops::projects::resolve_project(api, &project).await?;

            let mut overrides = BTreeMap::new();
            for pair in &env {
                let Some((k, v)) = pair.split_once('=') else {
                    return Err(CliError::message(format!(
                        "invalid --env value `{pair}`: expected KEY=VALUE"
                    )));
                };
                overrides.insert(k.trim().to_string(), v.to_string());
            }

            let mut env_vars = Vec::new();
            let mut generated_secrets: Vec<(String, String)> = Vec::new();
            for var in &tpl.variables {
                if var.public_url {
                    let origin = overrides.get(&var.key).map(String::as_str).unwrap_or("");
                    let host = origin.strip_prefix("https://").unwrap_or("");
                    if reqwest::Url::parse(origin).is_err()
                        || host.is_empty()
                        || host.contains(['/', '?', '#', '@'])
                        || host.contains(char::is_whitespace)
                    {
                        return Err(CliError::message(format!(
                            "pass --env {}=https://app.example.com and attach that domain after deployment",
                            var.key
                        )));
                    }
                }
                if let Some(supplied) = overrides.remove(&var.key).filter(|v| !v.trim().is_empty())
                {
                    if var.key == "SB_USER"
                        && !supplied
                            .split_once(':')
                            .is_some_and(|(u, p)| !u.is_empty() && !p.is_empty())
                    {
                        return Err(CliError::message("SB_USER must be username:password"));
                    }
                    if matches!(
                        (tpl.id.as_str(), var.key.as_str()),
                        ("umami", "DB_PASSWORD") | ("paperless-ngx", "REDIS_PASSWORD")
                    ) && !supplied
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._~-".contains(&c))
                    {
                        return Err(CliError::message(format!(
                            "use URL-safe characters in {} or omit it to generate a password",
                            var.key
                        )));
                    }
                    env_vars.push(SetEnvVarRequest {
                        key: var.key.clone(),
                        value: supplied,
                        is_secret: var.secret || var.generate.is_some(),
                    });
                } else if var.generate.as_deref() == Some("password") {
                    let secret = hoplet_client::seal::random_catalog_key()
                        .map_err(|e| CliError::message(format!("generating secret: {e:#}")))?;
                    generated_secrets.push((var.key.clone(), secret.clone()));
                    env_vars.push(SetEnvVarRequest {
                        key: var.key.clone(),
                        value: secret,
                        is_secret: true,
                    });
                } else if let Some(default_val) = &var.value {
                    env_vars.push(SetEnvVarRequest {
                        key: var.key.clone(),
                        value: default_val.clone(),
                        is_secret: var.secret,
                    });
                } else if var.required {
                    return Err(CliError::message(format!(
                        "template `{}` requires environment variable `{}`; pass --env {}=<value>",
                        tpl.id, var.key, var.key
                    )));
                }
            }
            if tpl.id == "nextcloud" {
                let host = env_vars
                    .iter()
                    .find(|v| v.key == "OVERWRITECLIURL")
                    .and_then(|v| reqwest::Url::parse(&v.value).ok())
                    .and_then(|url| url.host_str().map(str::to_owned))
                    .ok_or_else(|| CliError::message("Nextcloud requires a public HTTPS URL"))?;
                env_vars.push(SetEnvVarRequest {
                    key: "NEXTCLOUD_TRUSTED_DOMAINS".into(),
                    value: host,
                    is_secret: false,
                });
            }
            for (k, v) in overrides {
                if !tpl.services.is_empty() {
                    return Err(CliError::message(format!(
                        "unknown stack variable {k}. See hoplet catalog ls --search {} --json",
                        tpl.id
                    )));
                }
                env_vars.push(SetEnvVarRequest {
                    key: k,
                    value: v,
                    is_secret: false,
                });
            }

            let app_name = name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&tpl.id)
                .to_string();

            let stack = !tpl.services.is_empty();
            let created = api
                .create_app(&CreateAppRequest {
                    project_id: proj.id,
                    name: app_name,
                    source_kind: if stack {
                        SourceKind::Local
                    } else {
                        SourceKind::Image
                    },
                    build_type: stack.then_some(hoplet_api::BuildType::Compose),
                    image: (!stack).then(|| tpl.image.clone()),
                    git_url: None,
                    git_branch: None,
                    dockerfile_path: None,
                    compose_path: stack.then(|| format!("hoplet-catalog-{}.yml", tpl.id)),
                    compose_service: stack.then(|| "web".into()),
                    port: tpl.port,
                    memory_mb: Some(memory.unwrap_or(tpl.memory_mb)),
                    cpu_millis: None,
                    health_path: tpl.health_path.clone(),
                    health_grace_secs: stack.then_some(180),
                    volumes: if stack { vec![] } else { tpl.volumes.clone() },
                    env: env_vars,
                    auto_deploy: Some(false),
                    framework: None,
                    service_kind: None,
                    static_site: None,
                    build_cmd: None,
                    start_cmd: None,
                    release_cmd: None,
                    from_service: None,
                    memory_high_mb: None,
                    sleep_after_secs: None,
                    build_env: BTreeMap::new(),
                    runtime: None,
                })
                .await?;

            let deploy_res = api.deploy_app(&created.id).await;
            if out.is_structured() {
                return print_structured(
                    &json!({
                        "app": created,
                        "setup": tpl.setup,
                        "services": tpl.services,
                        "deployment": deploy_res.as_ref().ok(),
                        "deploy_error": deploy_res.as_ref().err().map(|e| e.to_string()),
                        "generated_secrets": generated_secrets.into_iter().map(|(k, v)| json!({ "key": k, "value": v })).collect::<Vec<_>>(),
                    }),
                    out.format,
                );
            }

            match deploy_res {
                Ok(dep) => {
                    println!(
                        "Created `{}` from `{}` and started deployment {}",
                        created.name, tpl.name, dep.id
                    );
                }
                Err(e) => {
                    eprintln!(
                        "Warning: created `{}` from `{}`, but initial deploy failed to start: {e}",
                        created.name, tpl.name
                    );
                }
            }
            if let Some(setup) = &tpl.setup {
                println!("{setup}");
            }
            if !generated_secrets.is_empty() {
                println!("Generated secrets (saved encrypted in Hoplet):");
                for (k, v) in generated_secrets {
                    println!("  {k}={v}");
                }
            }
            Ok(())
        }
    }
}
