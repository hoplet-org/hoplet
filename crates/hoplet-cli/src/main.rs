//! Binary entrypoint for `hoplet`.

use clap::Parser;
use hoplet_cli::{Cli, run};

fn main() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("could not start the async runtime")
        .block_on(start());
}

async fn start() {
    let cli = Cli::parse();
    if let Err(err) = run(cli).await {
        if err.is_detached() {
            eprintln!("{err}");
        } else {
            eprintln!("hoplet: {err}");
        }
        std::process::exit(err.exit_code());
    }
}
