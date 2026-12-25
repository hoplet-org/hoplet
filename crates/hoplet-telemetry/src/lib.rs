//! Anonymous usage and error reports for the Hoplet server, CLI and Desktop.
//!
//! - Only what [`schema`] lists can enter a report. Anything else is dropped here, and again by
//!   the receiving Worker, which checks against a copy of `schema.json`.
//! - A report carries no install ID. Its `report_id` is random, used once and never stored.
//! - Nothing is counted before the notice has been shown, or sent until [`WAIT`] after that.
//! - Builds without `HOPLET_TELEMETRY_URL` set at compile time have nowhere to send to, so
//!   telemetry does not exist in them. Source builds and forks never report.

mod errors;
mod report;
pub mod schema;
mod store;

use std::{
    collections::BTreeMap,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub use errors::{ErrorLayer, install_panic_hook, take_crashes};
pub use report::{Report, ReportBuilder, count_band, duration_band, size_band};
pub use schema::Source;
pub use store::{Status, Store};

/// Raise this when a new kind of data is added: everyone sees the notice again, and nothing is
/// sent until they have had [`WAIT`] to turn it off.
pub const NOTICE_VERSION: u32 = 1;
/// Time between the notice being shown and the first report.
pub const WAIT: time::Duration = time::Duration::hours(24);
/// At most one report per source in this time.
pub const EVERY: time::Duration = time::Duration::hours(24);

pub const NOTICE: &str = "Hoplet sends anonymous usage counts and error codes to help improve it.";
pub const DOCS_URL: &str = "https://hoplet.sauravcodes.in/docs/operations/telemetry/";

/// Where reports go, or `None` in a build that has no telemetry.
pub fn endpoint() -> Option<String> {
    // Read at run time in debug builds only, to try the whole path against a local server.
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("HOPLET_TELEMETRY_URL")
        && !url.is_empty()
    {
        return Some(url);
    }
    option_env!("HOPLET_TELEMETRY_URL")
        .filter(|u| !u.is_empty())
        .map(str::to_owned)
}

/// The environment variable that turns telemetry off, if one does. It beats any saved choice.
pub fn disabled_by_env() -> Option<&'static str> {
    disabled_by(|key| std::env::var(key).ok())
}

fn disabled_by(get: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    let value = |key| get(key).map(|v| v.trim().to_ascii_lowercase());
    if value("HOPLET_TELEMETRY")
        .is_some_and(|v| matches!(v.as_str(), "off" | "0" | "false" | "no" | "disabled"))
    {
        return Some("HOPLET_TELEMETRY");
    }
    if value("DO_NOT_TRACK").is_some_and(|v| !matches!(v.as_str(), "" | "0" | "false")) {
        return Some("DO_NOT_TRACK");
    }
    None
}

static COLLECTING: AtomicBool = AtomicBool::new(false);
static COUNTS: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());

/// Turns [`count`] on or off for this process. Turning it off discards what was counted.
pub fn set_collecting(on: bool) {
    COLLECTING.store(on, Ordering::Relaxed);
    if !on {
        take_counts();
    }
}

pub fn collecting() -> bool {
    COLLECTING.load(Ordering::Relaxed)
}

/// Adds one to a counter. Does nothing while telemetry is off, or if [`schema`] does not list it.
pub fn count(group: &str, name: &str) {
    if !collecting() || !schema::allows_count(group, name) {
        return;
    }
    let mut counts = COUNTS.lock().unwrap_or_else(PoisonError::into_inner);
    let key = format!("{group}/{name}");
    // A bound on memory, far above what a day produces.
    if counts.len() < 2_000 || counts.contains_key(&key) {
        let n = counts.entry(key).or_default();
        *n = n.saturating_add(1);
    }
}

/// Counts in memory since the last call. The caller adds them to its [`Store`].
pub fn take_counts() -> BTreeMap<String, u32> {
    std::mem::take(&mut *COUNTS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Posts one report. `false` means it should be tried again later.
pub async fn send(url: &str, report: &Report) -> bool {
    let client = match reqwest::Client::builder()
        .user_agent("hoplet-telemetry")
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    match client.post(url).json(report).send().await {
        // A rejected report will be rejected again, so it is finished with too.
        Ok(res) => {
            let status = res.status();
            tracing::debug!(%status, "telemetry report");
            status.is_success() || (status.is_client_error() && status.as_u16() != 429)
        }
        Err(e) => {
            tracing::debug!(error = %e, "telemetry report not sent");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> Option<&'static str> {
        disabled_by(|k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| (*v).into())
        })
    }

    #[test]
    fn either_variable_turns_it_off() {
        assert_eq!(env(&[]), None);
        assert_eq!(env(&[("HOPLET_TELEMETRY", "on")]), None);
        assert_eq!(env(&[("DO_NOT_TRACK", "0")]), None);
        for v in ["off", "OFF", "0", "false", " off "] {
            assert_eq!(
                disabled_by(|k| (k == "HOPLET_TELEMETRY").then(|| v.into())),
                Some("HOPLET_TELEMETRY")
            );
        }
        assert_eq!(env(&[("DO_NOT_TRACK", "1")]), Some("DO_NOT_TRACK"));
        assert_eq!(
            env(&[("HOPLET_TELEMETRY", "on"), ("DO_NOT_TRACK", "1")]),
            Some("DO_NOT_TRACK")
        );
    }
}
