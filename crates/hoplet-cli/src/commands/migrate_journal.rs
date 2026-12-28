//! `hoplet migrate [list|status|events|apps]`: the server's migration journal
//! and private app drafts.

mod apps;
mod stage_files;

use clap::Subcommand;
use hoplet_api::{MigrationEvent, MigrationRunDetail};

use crate::api::Client;
use crate::error::CliResult;
use crate::output::{OutputFormat, OutputOpts, label, relative_time, style_status, table};

#[derive(Subcommand, Debug)]
pub enum JournalAction {
    /// List the server's migration runs (admin).
    #[command(visible_alias = "ls")]
    List,
    /// Show a run and its steps (admin).
    Status {
        /// Run id from `hoplet migrate list`.
        run: String,
    },
    /// Follow a run's events until it is finalized, cancelled or rolled back (admin).
    Events {
        /// Run id from `hoplet migrate list`.
        run: String,
        /// Only events after this event id.
        #[arg(long, value_name = "ID")]
        after: Option<i64>,
    },
    /// Preview, create or remove private app drafts from a reviewed file.
    #[command(subcommand)]
    Apps(apps::AppsAction),
    /// Copy a directory into a run's private staging (Linux, owner device token).
    StageFiles(stage_files::StageFilesArgs),
}

pub async fn run(api: &Client, action: JournalAction, out: OutputOpts) -> CliResult<()> {
    let client = api.inner();
    match action {
        JournalAction::Apps(action) => apps::run(client, action, out).await?,
        JournalAction::StageFiles(args) => stage_files::run(api, args, out).await?,
        JournalAction::List => {
            let runs = client.list_migrations().await?;
            if out.is_structured() {
                return out.print_value(&runs);
            }
            if out.is_name() {
                for r in &runs {
                    println!("{}", clean(&r.id));
                }
                return Ok(());
            }
            let rows = runs
                .iter()
                .map(|r| {
                    vec![
                        clean(&r.id),
                        clean(&r.name),
                        style_status(&label(&r.state)),
                        r.phase.map(|p| label(&p)).unwrap_or_default(),
                        clean(&r.source_instance),
                        relative_time(&r.updated_at),
                    ]
                })
                .collect();
            table(
                &["ID", "NAME", "STATE", "PHASE", "SOURCE", "UPDATED"],
                rows,
                Some("No migrations."),
                out.wide,
            );
        }
        JournalAction::Status { run } => {
            let detail = client.get_migration(&run).await?;
            if out.is_structured() {
                return out.print_value(&detail);
            }
            if out.is_name() {
                println!("{}", clean(&detail.run.id));
                return Ok(());
            }
            print_detail(&detail, out);
        }
        JournalAction::Events { run, after } => {
            let mut failed = None;
            client
                .migration_events(&run, after, |event| {
                    if let Err(err) = print_event(&event, out) {
                        failed.get_or_insert(err);
                    }
                })
                .await?;
            if let Some(err) = failed {
                return Err(err);
            }
        }
    }
    Ok(())
}

fn print_detail(detail: &MigrationRunDetail, out: OutputOpts) {
    let run = &detail.run;
    let mut state = style_status(&label(&run.state));
    if run.busy {
        state.push_str(" (working)");
    }
    if run.cancel_requested {
        state.push_str(" (cancel requested)");
    }
    println!("Name:     {}", clean(&run.name));
    println!("ID:       {}", clean(&run.id));
    println!("Source:   {}", clean(&run.source_instance));
    println!("State:    {state}");
    if let Some(phase) = run.phase {
        println!("Phase:    {}", label(&phase));
    }
    println!("Verified: {}", if run.verified { "yes" } else { "no" });
    if let Some(digest) = &run.plan_digest {
        println!("Plan:     {}", clean(digest));
    }
    println!("Version:  {}", run.version);
    println!("Updated:  {}", relative_time(&run.updated_at));
    if detail.steps.is_empty() {
        return;
    }
    println!();
    let rows = detail
        .steps
        .iter()
        .map(|s| {
            vec![
                clean(&s.key),
                label(&s.phase),
                clean(&s.action),
                style_status(&label(&s.status)),
                clean(s.code.as_deref().unwrap_or("")),
            ]
        })
        .collect();
    table(
        &["STEP", "PHASE", "ACTION", "STATUS", "CODE"],
        rows,
        None,
        out.wide,
    );
}

/// One event at a time: JSON is one object per line.
fn print_event(event: &MigrationEvent, out: OutputOpts) -> CliResult<()> {
    match out.format {
        OutputFormat::Json => println!("{}", serde_json::to_string(event)?),
        OutputFormat::Yaml => {
            println!("---");
            out.print_value(event)?;
        }
        OutputFormat::Name => println!("{}", event.id),
        OutputFormat::Table => println!(
            "{}  {}  {}  {}  {}  {}",
            event.id,
            clean(&event.at),
            clean(&event.kind),
            label(&event.state),
            clean(event.step_key.as_deref().unwrap_or("")),
            clean(event.code.as_deref().unwrap_or(""))
        ),
    }
    Ok(())
}

/// Server text must not reach the terminal as control codes.
fn clean(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let escaped = c.is_control().then(|| c.escape_default());
            let plain = escaped.is_none().then_some(c);
            escaped.into_iter().flatten().chain(plain)
        })
        .collect()
}
