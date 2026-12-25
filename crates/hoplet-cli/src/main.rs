//! Binary entrypoint for `hoplet`.

use clap::{CommandFactory, FromArgMatches};
use hoplet_cli::{Cli, run, telemetry};

fn main() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("could not start the async runtime")
        .block_on(start());
}

async fn start() {
    let matches = Cli::command().get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    let quiet = cli.output_opts().is_structured();
    let usage = telemetry::Usage::start(&matches);
    let result = run(cli).await;
    usage.finish(result.as_ref().err().map(|e| e.exit_code()), quiet);
    if let Err(err) = result {
        if err.is_detached() {
            eprintln!("{err}");
        } else {
            eprintln!("hoplet: {err}");
        }
        std::process::exit(err.exit_code());
    }
}
