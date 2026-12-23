//! `hoplet link [app]` — write or inspect a repo-local `hoplet.toml`.

use clap::Args;
use serde_json::json;

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::link::{self, HopletLink};
use crate::ops;
use crate::output::{OutputOpts, print_structured};

#[derive(Args)]
pub struct LinkArgs {
    /// App name, `project/app`, or id to link this directory to. Omit to show the current link.
    pub app: Option<String>,
    /// Overwrite an existing declarative v2 `hoplet.toml` file (warning: replaces multi-service topology).
    #[arg(long)]
    pub force: bool,
}

pub async fn run(
    api: &Client,
    args: LinkArgs,
    active_context: Option<String>,
    out: OutputOpts,
) -> CliResult<()> {
    let Some(wanted) = args.app else {
        let Some((path, existing)) = link::discover()? else {
            return Err(CliError::not_found(
                "this directory is not linked to an app. Run: hoplet link <app>",
            ));
        };
        if out.is_structured() {
            return print_structured(
                &json!({
                    "path": path.display().to_string(),
                    "link": existing,
                    "services": existing.v2_services,
                }),
                out.format,
            );
        }
        if existing.v2_services.len() > 1 {
            if out.is_name() {
                for svc in &existing.v2_services {
                    println!("{svc}");
                }
                return Ok(());
            }
            println!(
                "Linked to declarative v2 project ({}) with services: {} ({})",
                existing.project.as_deref().unwrap_or("unnamed"),
                existing.v2_services.join(", "),
                path.display()
            );
            return Ok(());
        }
        if out.is_name() {
            println!("{}", existing.app_ref());
            return Ok(());
        }
        println!("Linked to {} ({})", existing.app_ref(), path.display());
        return Ok(());
    };

    let cwd = std::env::current_dir()?;
    let target_file = link::spec_file_in(&cwd);
    if !args.force && link::is_v2_toml_file(&target_file) {
        return Err(CliError::message(format!(
            "{} is a declarative v2 hoplet.toml (with [project]/[services]). \
             Refusing to overwrite it with a single-app v1 link. \
             Edit hoplet.toml directly, sync with `hoplet pull`, or pass --force to replace it.",
            target_file.display()
        )));
    }

    let app = ops::apps::resolve_app(api, &wanted).await?;
    let link = HopletLink {
        app: app.slug.clone(),
        project: Some(app.project_name.clone()),
        context: active_context,
        server: Some(api.base().to_string()),
        ..Default::default()
    };
    let path = link::save(&cwd, &link)?;

    if out.is_structured() {
        return print_structured(
            &json!({
                "path": path.display().to_string(),
                "app": app,
                "link": link,
            }),
            out.format,
        );
    }
    if out.is_name() {
        println!("{}/{}", app.project_name, app.name);
        return Ok(());
    }
    println!(
        "Linked {} to {}/{}",
        path.display(),
        app.project_name,
        app.name
    );
    Ok(())
}
