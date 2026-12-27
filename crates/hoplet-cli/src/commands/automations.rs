//! `hoplet automations [ls|show|add|set|rm|test|logs]`: outbound webhooks that wake an
//! agent or a GitHub workflow when something breaks. Wire types are the `webhooks`
//! contract in `hoplet_api`; they are served under `/api/v1/webhooks` and need an admin.

use clap::{Args, Subcommand};
use hoplet_api::{
    CreateWebhookRequest, CreatedWebhook, GithubDispatchMode, GithubWebhookTarget,
    UpdateWebhookRequest, Webhook, WebhookDelivery, WebhookEvent, WebhookFilter, WebhookHeader,
    WebhookKind,
};

use super::parse_wire;
use crate::api::{Client, segment};
use crate::error::{CliError, CliResult};
use crate::output::{
    OutputOpts, confirm, label, parse_duration_secs, print_names, print_structured, relative_time,
    short, style_status, table,
};

const EVENTS: &str = "app.crashed, app.oom_killed, app.healthcheck_failed, deploy.failed, \
backup.failed, plan.approval_requested, disk.threshold_exceeded";
const ENVIRONMENTS: &str = "production, staging, preview";

#[derive(Args)]
pub struct AutomationsArgs {
    #[command(subcommand)]
    pub command: Option<AutomationsCommand>,
}

#[derive(Subcommand)]
pub enum AutomationsCommand {
    /// List automation webhooks.
    Ls,
    /// Show one automation webhook.
    Show {
        /// Automation id or unique name.
        target: String,
    },
    /// Add an automation: a signed JSON webhook (`--url`) or a GitHub dispatch (`--github`).
    ///
    /// The HMAC signing secret of a JSON webhook is printed once, here. Save it.
    #[command(alias = "create")]
    Add {
        /// Name for this automation (for example `triage-agent`).
        name: String,
        /// HTTPS endpoint that receives signed JSON events.
        #[arg(long, value_name = "URL", conflicts_with = "github")]
        url: Option<String>,
        /// GitHub repository (`owner/name`) to dispatch events to.
        #[arg(long, value_name = "OWNER/NAME")]
        github: Option<String>,
        /// Run this workflow file (such as `triage.yml`) instead of `repository_dispatch`.
        #[arg(long, value_name = "FILE", requires = "github")]
        workflow: Option<String>,
        /// Branch or tag a workflow runs on (default `main`).
        #[arg(long = "ref", value_name = "REF", requires = "workflow")]
        git_ref: Option<String>,
        /// Extra request header for JSON webhooks, as `Name=value`. Repeat for several.
        #[arg(long = "header", value_name = "NAME=VALUE", conflicts_with = "github")]
        headers: Vec<String>,
        /// Events to send: app.crashed, app.oom_killed, app.healthcheck_failed, deploy.failed,
        /// backup.failed, plan.approval_requested, disk.threshold_exceeded. Required.
        #[arg(long, value_name = "EVENTS", value_delimiter = ',', required = true)]
        events: Vec<String>,
        /// Only events about this app (name or id). Repeat for several.
        #[arg(long = "app", value_name = "APP")]
        apps: Vec<String>,
        /// Only events about this project (name or id). Repeat for several.
        #[arg(long = "project", value_name = "PROJECT")]
        projects: Vec<String>,
        /// Only these environments: production, staging, preview. Comma-separated or repeated.
        #[arg(long = "env", value_name = "ENV", value_delimiter = ',')]
        environments: Vec<String>,
        /// Same event about the same app is sent at most this often, such as 5m (60s to 24h).
        #[arg(long, value_name = "DURATION")]
        cooldown: Option<String>,
        /// Most deliveries per hour, 1 to 60.
        #[arg(long, value_name = "N")]
        max_per_hour: Option<u32>,
    },
    /// Change an automation. Only the options you pass change.
    Set {
        /// Automation id or unique name.
        target: String,
        /// New name.
        #[arg(long)]
        name: Option<String>,
        /// New HTTPS endpoint for a JSON webhook.
        #[arg(long, value_name = "URL")]
        url: Option<String>,
        /// Replace the events. Comma-separated.
        #[arg(long, value_name = "EVENTS", value_delimiter = ',')]
        events: Option<Vec<String>>,
        /// Replace the app filter with these apps (name or id). Pass `--app` with no value to clear it.
        #[arg(long = "app", value_name = "APP", num_args = 0..)]
        apps: Option<Vec<String>>,
        /// Replace the project filter with these projects (name or id). `--project` with no value clears it.
        #[arg(long = "project", value_name = "PROJECT", num_args = 0..)]
        projects: Option<Vec<String>>,
        /// Replace the environment filter. Comma-separated. `--env` with no value clears it.
        #[arg(long = "env", value_name = "ENV", value_delimiter = ',', num_args = 0..)]
        environments: Option<Vec<String>>,
        /// Cooldown per app and event, such as 10m.
        #[arg(long, value_name = "DURATION")]
        cooldown: Option<String>,
        /// Most deliveries per hour, 1 to 60.
        #[arg(long, value_name = "N")]
        max_per_hour: Option<u32>,
        /// Resume deliveries.
        #[arg(long, conflicts_with = "disable")]
        enable: bool,
        /// Pause deliveries without deleting the automation.
        #[arg(long, conflicts_with = "enable")]
        disable: bool,
    },
    /// Delete an automation.
    Rm {
        /// Automation id or unique name.
        target: String,
    },
    /// Send a test event now and report the result.
    Test {
        /// Automation id or unique name.
        target: String,
    },
    /// Show recent deliveries, with status and any error.
    Logs {
        /// Automation id or unique name.
        target: String,
        /// How many recent deliveries to show (the server keeps the latest 50).
        #[arg(long, default_value_t = 20, value_name = "N")]
        limit: u32,
    },
}

pub async fn run(api: &Client, args: AutomationsArgs, out: OutputOpts) -> CliResult<()> {
    match args.command.unwrap_or(AutomationsCommand::Ls) {
        AutomationsCommand::Ls => {
            let hooks: Vec<Webhook> = api.get("/api/v1/webhooks").await?;
            if out.is_structured() {
                return print_structured(&hooks, out.format);
            }
            if out.is_name() {
                let names: Vec<String> = hooks.iter().map(|h| h.name.clone()).collect();
                print_names(&names);
                return Ok(());
            }
            let rows = hooks
                .iter()
                .map(|h| {
                    vec![
                        h.name.clone(),
                        label(&h.kind),
                        target_label(h),
                        h.events.iter().map(label).collect::<Vec<_>>().join(","),
                        scope_label(&h.filter),
                        style_status(if h.enabled { "enabled" } else { "disabled" }),
                        last_label(h),
                        if out.wide { h.id.clone() } else { short(&h.id) },
                    ]
                })
                .collect();
            table(
                &[
                    "NAME",
                    "KIND",
                    "TARGET",
                    "EVENTS",
                    "SCOPE",
                    "STATE",
                    "LAST ATTEMPT",
                    "ID",
                ],
                rows,
                Some(
                    "No automations yet. Add one with: hoplet automations add <name> --url <URL> --events app.crashed",
                ),
                out.wide,
            );
        }
        AutomationsCommand::Show { target } => {
            let hook = resolve(api, &target).await?;
            if out.is_structured() {
                return print_structured(&hook, out.format);
            }
            println!("Name        {}", hook.name);
            println!("ID          {}", hook.id);
            println!("Kind        {}", label(&hook.kind));
            println!("Target      {}", target_label(&hook));
            println!("Headers     {}", header_summary(&hook.header_names));
            println!(
                "Events      {}",
                hook.events.iter().map(label).collect::<Vec<_>>().join(", ")
            );
            println!("Scope       {}", scope_label(&hook.filter));
            println!("Cooldown    {}s per app and event", hook.cooldown_seconds);
            println!("Max/hour    {}", hook.max_per_hour);
            println!(
                "State       {}",
                style_status(if hook.enabled { "enabled" } else { "disabled" })
            );
            println!("Last        {}", last_label(&hook));
            if let Some(err) = &hook.last_error {
                println!("Error       {err}");
            }
        }
        AutomationsCommand::Add {
            name,
            url,
            github,
            workflow,
            git_ref,
            headers,
            events,
            apps,
            projects,
            environments,
            cooldown,
            max_per_hour,
        } => {
            let req = CreateWebhookRequest {
                name: name.trim().to_string(),
                kind: if github.is_some() {
                    WebhookKind::Github
                } else {
                    WebhookKind::Json
                },
                url: match (&github, url) {
                    (None, Some(url)) => Some(check_url(&url)?),
                    (None, None) => {
                        return Err(CliError::message(
                            "a JSON automation needs --url https://…; or pass --github owner/name",
                        ));
                    }
                    (Some(_), _) => None,
                },
                headers: headers
                    .iter()
                    .map(|h| parse_header(h))
                    .collect::<CliResult<_>>()?,
                github: match github {
                    Some(repo) => Some(github_target(&repo, workflow, git_ref)?),
                    None => None,
                },
                events: parse_events(&events)?,
                filter: build_filter(api, &apps, &projects, &environments).await?,
                cooldown_seconds: cooldown.as_deref().map(parse_cooldown).transpose()?,
                max_per_hour: max_per_hour.map(check_max_per_hour).transpose()?,
            };
            let created: CreatedWebhook = api.post("/api/v1/webhooks", Some(&req)).await?;
            if out.is_structured() {
                return print_structured(&created, out.format);
            }
            if out.is_name() {
                println!("{}", created.webhook.id);
                return Ok(());
            }
            println!(
                "✔ Added automation {} ({})",
                created.webhook.name,
                short(&created.webhook.id)
            );
            if let Some(secret) = &created.signing_secret {
                println!("Signing secret (shown once; store it now): {secret}");
                println!("Verify deliveries with the X-Hoplet-Signature-256 HMAC-SHA256 header.");
            }
        }
        AutomationsCommand::Set {
            target,
            name,
            url,
            events,
            apps,
            projects,
            environments,
            cooldown,
            max_per_hour,
            enable,
            disable,
        } => {
            let hook = resolve(api, &target).await?;
            let filter_given = apps.is_some() || projects.is_some() || environments.is_some();
            let req = UpdateWebhookRequest {
                name: name.map(|n| n.trim().to_string()),
                url: match url {
                    Some(url) => {
                        if hook.kind != WebhookKind::Json {
                            return Err(CliError::message(
                                "--url only applies to JSON automations",
                            ));
                        }
                        Some(check_url(&url)?)
                    }
                    None => None,
                },
                headers: None,
                github: None,
                events: match events {
                    Some(list) => Some(parse_events(&list)?),
                    None => None,
                },
                filter: if filter_given {
                    Some(
                        build_filter(
                            api,
                            apps.as_deref().unwrap_or_default(),
                            projects.as_deref().unwrap_or_default(),
                            environments.as_deref().unwrap_or_default(),
                        )
                        .await?,
                    )
                } else {
                    None
                },
                cooldown_seconds: cooldown.as_deref().map(parse_cooldown).transpose()?,
                max_per_hour: max_per_hour.map(check_max_per_hour).transpose()?,
                enabled: if enable {
                    Some(true)
                } else if disable {
                    Some(false)
                } else {
                    None
                },
            };
            let updated: Webhook = api
                .patch(&format!("/api/v1/webhooks/{}", segment(&hook.id)), &req)
                .await?;
            if out.is_structured() {
                return print_structured(&updated, out.format);
            }
            println!(
                "✔ Updated automation {} ({})",
                updated.name,
                style_status(if updated.enabled {
                    "enabled"
                } else {
                    "disabled"
                })
            );
        }
        AutomationsCommand::Rm { target } => {
            let hook = resolve(api, &target).await?;
            confirm(&format!("Delete automation {}?", hook.name), out.yes)?;
            api.delete(&format!("/api/v1/webhooks/{}", segment(&hook.id)))
                .await?;
            if out.is_structured() {
                return print_structured(
                    &serde_json::json!({ "deleted": hook.id, "name": hook.name }),
                    out.format,
                );
            }
            println!("✔ Deleted automation {}", hook.name);
        }
        AutomationsCommand::Test { target } => {
            let hook = resolve(api, &target).await?;
            let result: WebhookDelivery = api
                .post::<(), _>(
                    &format!("/api/v1/webhooks/{}/test", segment(&hook.id)),
                    None,
                )
                .await?;
            if out.is_structured() {
                return print_structured(&result, out.format);
            }
            println!(
                "{} test to {}: {} {}",
                hook.name,
                target_label(&hook),
                label(&result.status),
                match (result.response_status, result.error.as_deref()) {
                    (Some(code), _) => format!("(HTTP {code})"),
                    (None, Some(err)) => format!("({err})"),
                    (None, None) => String::new(),
                }
            );
        }
        AutomationsCommand::Logs { target, limit } => {
            let hook = resolve(api, &target).await?;
            // The server returns its latest 50 deliveries, newest first; trim to `--limit` here.
            let deliveries: Vec<WebhookDelivery> = api
                .get::<Vec<WebhookDelivery>>(&format!(
                    "/api/v1/webhooks/{}/deliveries",
                    segment(&hook.id)
                ))
                .await?
                .into_iter()
                .take(limit.max(1) as usize)
                .collect();
            if out.is_structured() {
                return print_structured(&deliveries, out.format);
            }
            let rows = deliveries
                .iter()
                .map(|d| {
                    vec![
                        relative_time(&d.created_at),
                        d.event_type.clone(),
                        label(&d.status),
                        d.attempts.to_string(),
                        d.response_status
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "-".into()),
                        d.error.clone().unwrap_or_default(),
                    ]
                })
                .collect();
            table(
                &["WHEN", "EVENT", "STATUS", "ATTEMPTS", "HTTP", "ERROR"],
                rows,
                Some("No deliveries yet."),
                out.wide,
            );
        }
    }
    Ok(())
}

async fn resolve(api: &Client, wanted: &str) -> CliResult<Webhook> {
    let needle = wanted.trim();
    let hooks: Vec<Webhook> = api.get("/api/v1/webhooks").await?;
    let matches: Vec<Webhook> = hooks
        .into_iter()
        .filter(|h| {
            h.id == needle
                || h.name.eq_ignore_ascii_case(needle)
                || (needle.len() >= 4 && h.id.ends_with(needle))
        })
        .collect();
    match matches.len() {
        0 => Err(CliError::not_found(format!(
            "no automation matching `{needle}`. List them with: hoplet automations ls"
        ))),
        1 => Ok(matches.into_iter().next().expect("one match")),
        _ => Err(CliError::message(format!(
            "`{needle}` matches several automations; pass the full id"
        ))),
    }
}

fn parse_events(raw: &[String]) -> CliResult<Vec<WebhookEvent>> {
    let mut events = Vec::new();
    for part in raw.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let event = parse_wire::<WebhookEvent>("event", part, EVENTS)?;
        if !events.contains(&event) {
            events.push(event);
        }
    }
    if events.is_empty() {
        return Err(CliError::message(format!(
            "choose at least one event: {EVENTS}"
        )));
    }
    Ok(events)
}

fn check_url(raw: &str) -> CliResult<String> {
    let url = raw.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        Ok(url.to_string())
    } else {
        Err(CliError::message(format!(
            "`{url}` is not a URL; it must start with https://"
        )))
    }
}

fn parse_header(raw: &str) -> CliResult<WebhookHeader> {
    let (name, value) = raw
        .split_once('=')
        .ok_or_else(|| CliError::message(format!("header `{raw}` must look like Name=value")))?;
    let name = name.trim();
    if name.is_empty() {
        return Err(CliError::message(format!("header `{raw}` has no name")));
    }
    Ok(WebhookHeader {
        name: name.to_string(),
        value: value.to_string(),
    })
}

fn github_target(
    repo: &str,
    workflow: Option<String>,
    git_ref: Option<String>,
) -> CliResult<GithubWebhookTarget> {
    let repo = repo.trim();
    let valid = repo
        .split_once('/')
        .is_some_and(|(owner, name)| !owner.is_empty() && !name.is_empty() && !name.contains('/'));
    if !valid {
        return Err(CliError::message(format!(
            "`{repo}` is not a repository; use owner/name"
        )));
    }
    let mode = if workflow.is_some() {
        GithubDispatchMode::WorkflowDispatch
    } else {
        GithubDispatchMode::RepositoryDispatch
    };
    Ok(GithubWebhookTarget {
        mode,
        repository: Some(repo.to_string()),
        workflow: workflow.map(|w| w.trim().to_string()),
        git_ref: git_ref.map(|r| r.trim().to_string()),
    })
}

fn parse_cooldown(raw: &str) -> CliResult<u32> {
    let secs = parse_duration_secs(raw)?.as_secs();
    if !(60..=86_400).contains(&secs) {
        return Err(CliError::message(
            "cooldown must be between 1m and 24h (for example 5m)",
        ));
    }
    Ok(secs as u32)
}

fn check_max_per_hour(n: u32) -> CliResult<u32> {
    if (1..=60).contains(&n) {
        Ok(n)
    } else {
        Err(CliError::message("--max-per-hour must be between 1 and 60"))
    }
}

async fn build_filter(
    api: &Client,
    apps: &[String],
    projects: &[String],
    environments: &[String],
) -> CliResult<WebhookFilter> {
    let mut app_ids = Vec::new();
    for raw in apps {
        app_ids.push(crate::ops::apps::resolve_app(api, raw).await?.id);
    }
    let mut project_ids = Vec::new();
    if !projects.is_empty() {
        let list = api.list_projects().await?;
        for raw in projects {
            let needle = raw.trim();
            let project = list
                .iter()
                .find(|p| p.id == needle || p.name.eq_ignore_ascii_case(needle))
                .ok_or_else(|| {
                    CliError::not_found(format!(
                        "no project matching `{needle}`. List them with: hoplet projects ls"
                    ))
                })?;
            project_ids.push(project.id.clone());
        }
    }
    let mut envs = Vec::new();
    for raw in environments {
        let env = raw.trim().to_ascii_lowercase();
        if !matches!(env.as_str(), "production" | "staging" | "preview") {
            return Err(CliError::message(format!(
                "unknown environment `{raw}`; expected one of: {ENVIRONMENTS}"
            )));
        }
        envs.push(env);
    }
    Ok(WebhookFilter {
        project_ids,
        app_ids,
        environments: envs,
    })
}

fn target_label(h: &Webhook) -> String {
    match h.kind {
        WebhookKind::Github => h
            .github
            .as_ref()
            .and_then(|g| g.repository.clone())
            .unwrap_or_else(|| "github".into()),
        WebhookKind::Json => h.url_host.clone().unwrap_or_else(|| "-".into()),
    }
}

fn scope_label(f: &WebhookFilter) -> String {
    let mut parts = Vec::new();
    if !f.app_ids.is_empty() {
        parts.push(format!("{} app(s)", f.app_ids.len()));
    }
    if !f.project_ids.is_empty() {
        parts.push(format!("{} project(s)", f.project_ids.len()));
    }
    if !f.environments.is_empty() {
        parts.push(f.environments.join("/"));
    }
    if parts.is_empty() {
        "all".into()
    } else {
        parts.join(", ")
    }
}

fn header_summary(names: &[String]) -> String {
    if names.is_empty() {
        "none".into()
    } else {
        format!("{} (values hidden)", names.join(", "))
    }
}

fn last_label(h: &Webhook) -> String {
    match (h.last_attempt_at.as_deref(), h.last_error.as_deref()) {
        (Some(ts), Some(err)) => format!("failed {} ({err})", relative_time(ts)),
        (Some(ts), None) => format!("ok {}", relative_time(ts)),
        (None, _) => "never".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_validated_and_deduplicated() {
        let parsed = parse_events(&[
            "app.crashed".into(),
            "app.crashed".into(),
            " deploy.failed ".into(),
        ])
        .unwrap();
        assert_eq!(
            parsed,
            vec![WebhookEvent::AppCrashed, WebhookEvent::DeployFailed]
        );
        let err = parse_events(&["app_crashed".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("app.oom_killed"), "{err}");
    }

    #[test]
    fn github_targets_need_owner_and_name() {
        let t = github_target("acme/api", None, None).unwrap();
        assert_eq!(t.mode, GithubDispatchMode::RepositoryDispatch);
        let w = github_target("acme/api", Some("triage.yml".into()), Some("main".into())).unwrap();
        assert_eq!(w.mode, GithubDispatchMode::WorkflowDispatch);
        assert!(github_target("acme", None, None).is_err());
        assert!(github_target("acme/api/extra", None, None).is_err());
    }

    #[test]
    fn cooldown_and_rate_limits_match_server_bounds() {
        assert_eq!(parse_cooldown("5m").unwrap(), 300);
        assert!(parse_cooldown("30s").is_err());
        assert!(parse_cooldown("2d").is_err());
        assert!(check_max_per_hour(0).is_err());
        assert_eq!(check_max_per_hour(60).unwrap(), 60);
    }

    #[test]
    fn headers_split_on_first_equals_and_urls_need_http_scheme() {
        let h = parse_header("Authorization=Bearer a=b").unwrap();
        assert_eq!(h.name, "Authorization");
        assert_eq!(h.value, "Bearer a=b");
        assert!(parse_header("NoEquals").is_err());
        assert!(parse_header("=value").is_err());
        assert!(check_url("hooks.example.com/x").is_err());
        assert!(check_url("https://hooks.example.com/x").is_ok());
    }
}
