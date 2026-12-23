//! Binary entrypoint for `hoplet`.

use clap::Parser;
use rig_cli::{Cli, run};

/// Settings that had a `RIG_` name before the rename.
const RENAMED_SETTINGS: [&str; 6] = [
    "CONFIG",
    "CONTEXT",
    "INSECURE",
    "SNAPSHOT_PASSPHRASE",
    "TOKEN",
    "URL",
];

/// Keeps scripts and CI jobs that still set `RIG_*` working. `HOPLET_*` wins.
fn adopt_old_settings() {
    for name in RENAMED_SETTINGS {
        let current = format!("HOPLET_{name}");
        if std::env::var_os(&current).is_none()
            && let Some(value) = std::env::var_os(format!("RIG_{name}"))
        {
            // SAFETY: called first in `main`, before any other thread exists.
            unsafe { std::env::set_var(current, value) };
        }
    }
}

fn main() {
    adopt_old_settings();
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
