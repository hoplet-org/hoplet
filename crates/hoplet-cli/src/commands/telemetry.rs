//! `hoplet telemetry`: this CLI's own anonymous usage reports. A server has its own setting.

use clap::{Args, Subcommand};
use hoplet_telemetry::DOCS_URL;
use serde_json::json;

use crate::error::CliResult;
use crate::output::{OutputFormat, OutputOpts, print_structured};
use crate::telemetry;

#[derive(Args)]
pub struct TelemetryArgs {
    #[command(subcommand)]
    pub command: Option<TelemetryCommand>,
}

#[derive(Subcommand)]
pub enum TelemetryCommand {
    /// Show whether this CLI sends usage reports (default).
    Status,
    /// Send anonymous usage reports from this CLI.
    On,
    /// Stop, and delete anything not sent yet.
    Off,
    /// Print the report that would be sent now.
    Show,
    /// Send a report if one is due.
    #[command(hide = true)]
    Flush,
}

pub async fn run(args: TelemetryArgs, out: OutputOpts) -> CliResult<()> {
    let store = telemetry::store()?;
    match args.command.unwrap_or(TelemetryCommand::Status) {
        TelemetryCommand::Status => {}
        TelemetryCommand::On => {
            store.set_enabled(true)?;
        }
        TelemetryCommand::Off => {
            store.set_enabled(false)?;
            hoplet_telemetry::set_collecting(false);
        }
        TelemetryCommand::Show => {
            let format = if out.is_structured() {
                out.format
            } else {
                OutputFormat::Json
            };
            return print_structured(&telemetry::report(&store).0.build(), format);
        }
        TelemetryCommand::Flush => {
            telemetry::flush(&store).await;
            return Ok(());
        }
    }

    let status = store.status();
    let blocked = telemetry::blocked_by();
    let enabled = status.enabled && blocked.is_none();
    if out.is_structured() {
        return print_structured(
            &json!({ "available": status.available, "enabled": enabled, "blocked_by": blocked }),
            out.format,
        );
    }
    if !status.available {
        println!("Telemetry is not part of this build. Nothing is sent.");
    } else if let Some(var) = blocked {
        println!("Telemetry is off. {var} turns it off.");
    } else if enabled {
        println!("Telemetry is on. What's sent: {DOCS_URL}");
    } else {
        println!("Telemetry is off.");
    }
    Ok(())
}
