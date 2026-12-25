//! Errors as places in Hoplet's code. Messages are never read, since they can hold names,
//! addresses and paths.

use std::path::{Path, PathBuf};

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

const CRASH_FILE: &str = "telemetry-crashes";

/// Counts each warning or error Hoplet logs, by module and line.
pub struct ErrorLayer;

impl<S: Subscriber> Layer<S> for ErrorLayer {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let meta = event.metadata();
        if *meta.level() > Level::WARN || !meta.target().starts_with("hoplet") {
            return;
        }
        if let Some(line) = meta.line() {
            crate::count("error.log", &format!("{}:{line}", meta.target()));
        }
    }
}

/// Release builds abort on panic, so the place is written to `dir` and reported after a restart.
pub fn install_panic_hook(dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if crate::collecting()
            && let Some(at) = info.location()
        {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join(CRASH_FILE))
            {
                let _ = writeln!(f, "{}:{}", code_path(at.file()), at.line());
            }
        }
        previous(info);
    }));
}

/// Counts and forgets the crashes written by [`install_panic_hook`].
pub fn take_crashes(dir: &Path) {
    let path = dir.join(CRASH_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    for line in text.lines().take(100) {
        crate::count("error.panic", line);
    }
}

/// A source path without the part that depends on who built it.
fn code_path(file: &str) -> String {
    let file = file.replace('\\', "/");
    for root in ["crates/", "apps/"] {
        if file.starts_with(root) {
            return file;
        }
        if let Some(i) = file.find(&format!("/{root}hoplet")) {
            return file[i + 1..].to_owned();
        }
    }
    // Dependencies: `…/registry/src/index.crates.io-…/tokio-1.0.0/src/x.rs`.
    match file
        .split_once("/registry/src/")
        .and_then(|(_, rest)| rest.split_once('/'))
    {
        Some((_, rest)) => rest.to_owned(),
        None => "other".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_lose_the_home_directory() {
        for (from, to) in [
            (
                "crates/hoplet-server/src/main.rs",
                "crates/hoplet-server/src/main.rs",
            ),
            (
                "/home/ana/rig/crates/hoplet-cli/src/x.rs",
                "crates/hoplet-cli/src/x.rs",
            ),
            (
                "C:\\Users\\ana\\rig\\crates\\hoplet-cli\\src\\x.rs",
                "crates/hoplet-cli/src/x.rs",
            ),
            (
                "/home/ana/.cargo/registry/src/index.crates.io-1/tokio-1.5.0/src/a.rs",
                "tokio-1.5.0/src/a.rs",
            ),
            ("/home/ana/other.rs", "other"),
        ] {
            assert_eq!(code_path(from), to);
        }
    }
}
