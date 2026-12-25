//! Counts which commands run, for the reports described in `hoplet_telemetry`. Command and flag
//! names come from the CLI's own definition; the values given to them are never read.

use std::{
    io::IsTerminal,
    process::{Command, Stdio},
    time::Instant,
};

use clap::{ArgMatches, parser::ValueSource};
use hoplet_telemetry::{
    DOCS_URL, NOTICE, ReportBuilder, Source, Store, count, duration_band, set_collecting,
    take_counts,
};

use crate::error::CliResult;

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn store() -> CliResult<Store> {
    let path = crate::config::path()?;
    Ok(Store::new(
        path.parent().unwrap_or(std::path::Path::new(".")),
    ))
}

/// What keeps telemetry off here, whatever was chosen. Nobody reads a notice in CI.
pub fn blocked_by() -> Option<&'static str> {
    hoplet_telemetry::disabled_by_env().or_else(|| {
        std::env::var("CI")
            .is_ok_and(|v| !matches!(v.as_str(), "" | "0" | "false"))
            .then_some("CI")
    })
}

/// One run of the CLI.
pub struct Usage {
    store: Option<Store>,
    command: String,
    started: Instant,
}

impl Usage {
    pub fn start(matches: &ArgMatches) -> Self {
        let (command, flags) = describe(matches);
        // `hoplet telemetry` itself is never counted, so asking about it leaves no trace.
        let store = (hoplet_telemetry::endpoint().is_some()
            && blocked_by().is_none()
            && !command.starts_with("telemetry"))
        .then(|| store().ok())
        .flatten();
        let usage = Self {
            store,
            command,
            started: Instant::now(),
        };
        if let Some(store) = &usage.store
            && store.should_collect()
        {
            set_collecting(true);
            if let Ok(path) = crate::config::path()
                && let Some(dir) = path.parent()
            {
                hoplet_telemetry::install_panic_hook(dir.to_owned());
                hoplet_telemetry::take_crashes(dir);
            }
            count("command", &usage.command);
            for flag in &flags {
                count("flag", flag);
            }
            let to_terminal = std::io::stdout().is_terminal();
            count(
                "terminal",
                if to_terminal { "interactive" } else { "piped" },
            );
            // Saved now, because `logs` and `exec` usually end with Ctrl-C.
            save();
        }
        usage
    }

    pub fn finish(self, exit_code: Option<i32>, quiet: bool) {
        let Some(store) = self.store else { return };
        if hoplet_telemetry::collecting() {
            count("command.time", duration_band(self.started.elapsed()));
            if let Some(code) = exit_code {
                count("command.failed", &format!("{}.{code}", self.command));
            }
            save();
            if store.is_due() {
                send_in_background();
            }
        } else if !quiet && std::io::stderr().is_terminal() && store.status().notice_due {
            eprintln!("\n{NOTICE}\nTurn off: hoplet telemetry off  ·  What's sent: {DOCS_URL}");
            let _ = store.notice_shown();
        }
    }
}

/// Writes counts to disk.
pub fn save() {
    if hoplet_telemetry::collecting()
        && let Ok(store) = store()
    {
        let _ = store.record(VERSION, take_counts());
    }
}

/// Sends from another process, so the command never waits for the network.
fn send_in_background() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe)
            .args(["telemetry", "flush"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

pub fn report(store: &Store) -> (ReportBuilder, std::collections::BTreeMap<String, u32>) {
    let mut builder = ReportBuilder::new(Source::Cli, VERSION);
    let counted = store.fill(&mut builder);
    (builder, counted)
}

pub async fn flush(store: &Store) {
    let Some(url) = hoplet_telemetry::endpoint() else {
        return;
    };
    if blocked_by().is_some() || !store.claim() {
        return;
    }
    let (builder, counted) = report(store);
    if hoplet_telemetry::send(&url, &builder.build()).await {
        let _ = store.sent(&counted);
    }
}

/// A headless server has no dashboard to show its notice on, so the CLI shows it.
pub async fn show_server_notice(api: &crate::api::Client) {
    if !std::io::stderr().is_terminal() {
        return;
    }
    // Older servers and people who aren't admins get an error here, and no notice.
    if api.telemetry().await.is_ok_and(|t| t.notice_due) {
        eprintln!(
            "This server sends anonymous usage counts and error codes to help improve Hoplet.\n\
             Turn off: set HOPLET_TELEMETRY=off in /etc/hoplet/hoplet.env  ·  What's sent: {DOCS_URL}\n"
        );
        let _ = api.telemetry_notice_shown().await;
    }
}

/// `apps.ls` and the names of the flags given.
fn describe(matches: &ArgMatches) -> (String, Vec<String>) {
    let mut path = Vec::new();
    let mut flags = Vec::new();
    let mut at = Some(matches);
    while let Some(m) = at {
        for id in m.ids() {
            // Values from the environment or a default are not something the person typed.
            if m.value_source(id.as_str()) == Some(ValueSource::CommandLine) {
                flags.push(id.as_str().to_owned());
            }
        }
        at = m.subcommand().map(|(name, sub)| {
            path.push(name.to_owned());
            sub
        });
    }
    flags.sort();
    flags.dedup();
    (path.join("."), flags)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn values_are_left_out() {
        let m = crate::Cli::command()
            .try_get_matches_from([
                "hoplet",
                "--server",
                "https://secret.example.com",
                "env",
                "set",
                "acme/api",
                "TOKEN=hunter2",
            ])
            .unwrap();
        let (command, flags) = describe(&m);
        assert_eq!(command, "env.set");
        assert!(flags.contains(&"server".to_owned()), "{flags:?}");
        let all = format!("{command} {flags:?}");
        for secret in ["secret", "acme", "TOKEN", "hunter2"] {
            assert!(!all.contains(secret), "{all}");
        }
    }
}
