//! What one server, CLI or Desktop remembers between runs: the choice, when the notice was shown,
//! and counts not sent yet. A small JSON file next to its other data.

use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{EVERY, NOTICE_VERSION, ReportBuilder, WAIT, count_band};

const FILE: &str = "telemetry.json";
/// Failed attempts are this far apart.
const RETRY: i64 = 3_600;
/// Counts older than this are dropped rather than sent late.
const STALE: i64 = 30 * 86_400;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// The user's choice. `None` until they make one, which means on.
    enabled: Option<bool>,
    notice_version: u32,
    notice_at: Option<i64>,
    attempted_at: Option<i64>,
    sent_at: Option<i64>,
    counting_since: Option<i64>,
    version: String,
    upgraded_from: Option<String>,
    counts: BTreeMap<String, u32>,
}

impl State {
    fn on(&self) -> bool {
        self.enabled != Some(false)
    }

    fn notified(&self) -> bool {
        self.notice_version >= NOTICE_VERSION && self.notice_at.is_some()
    }

    fn sends_from(&self) -> Option<i64> {
        self.notice_at
            .filter(|_| self.notified())
            .map(|at| at + WAIT.whole_seconds())
    }

    fn due(&self, now: i64) -> bool {
        let passed = |at: Option<i64>, wait: i64| at.is_none_or(|at| now - at >= wait || at > now);
        self.on()
            && self.sends_from().is_some_and(|from| now >= from)
            && passed(self.sent_at, EVERY.whole_seconds())
            && passed(self.attempted_at, RETRY)
    }
}

/// What the settings screens show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// This build can send reports at all.
    pub available: bool,
    pub enabled: bool,
    /// The environment variable that forces it off.
    pub locked_by: Option<&'static str>,
    pub notice_due: bool,
    pub sends_from: Option<OffsetDateTime>,
    pub last_sent: Option<OffsetDateTime>,
}

#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE),
        }
    }

    fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }

    fn open(&self) -> std::io::Result<File> {
        std::fs::create_dir_all(self.dir())?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&self.path)
    }

    fn read(&self) -> State {
        std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Changes the file under a lock, so a running command cannot undo a choice made meanwhile.
    fn update<T>(&self, change: impl FnOnce(&mut State) -> T) -> std::io::Result<T> {
        let mut file = self.open()?;
        file.lock()?;
        let mut text = Vec::new();
        file.read_to_end(&mut text)?;
        let before: State = serde_json::from_slice(&text).unwrap_or_default();
        let mut state = before.clone();
        let out = change(&mut state);
        if state != before {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&serde_json::to_vec(&state)?)?;
        }
        Ok(out)
    }

    pub fn status(&self) -> Status {
        self.status_for(crate::endpoint().is_some(), crate::disabled_by_env())
    }

    fn status_for(&self, available: bool, locked_by: Option<&'static str>) -> Status {
        let s = self.read();
        let enabled = available && locked_by.is_none() && s.on();
        let when = |t: Option<i64>| t.and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok());
        Status {
            available,
            enabled,
            locked_by,
            notice_due: enabled && !s.notified(),
            sends_from: when(s.sends_from().filter(|_| enabled)),
            last_sent: when(s.sent_at),
        }
    }

    /// Whether this process should count anything.
    pub fn should_collect(&self) -> bool {
        let s = self.status();
        s.enabled && !s.notice_due
    }

    /// Records that someone could read the notice just now. Starts the wait.
    pub fn notice_shown(&self) -> std::io::Result<()> {
        self.notice_shown_at(now())
    }

    fn notice_shown_at(&self, now: i64) -> std::io::Result<()> {
        self.update(|s| {
            if !s.notified() {
                s.notice_version = NOTICE_VERSION;
                s.notice_at = Some(now);
                s.counting_since = Some(now);
            }
        })
    }

    /// Saves the user's choice. Off forgets everything not sent yet.
    pub fn set_enabled(&self, on: bool) -> std::io::Result<()> {
        self.set_enabled_at(on, now())
    }

    fn set_enabled_at(&self, on: bool, now: i64) -> std::io::Result<()> {
        self.update(|s| {
            s.enabled = Some(on);
            if on {
                // Whoever turned it on has read what it does.
                if !s.notified() {
                    s.notice_version = NOTICE_VERSION;
                    s.notice_at = Some(now);
                }
                s.counting_since.get_or_insert(now);
            } else {
                s.counts.clear();
                s.counting_since = None;
            }
        })?;
        if !on {
            crate::take_crashes(self.dir());
        }
        Ok(())
    }

    /// Adds counts made in memory, and notices an upgrade.
    pub fn record(&self, version: &str, counts: BTreeMap<String, u32>) -> std::io::Result<()> {
        let s = self.read();
        if counts.is_empty() && s.version == version {
            return Ok(());
        }
        self.record_at(version, counts, now())
    }

    fn record_at(
        &self,
        version: &str,
        counts: BTreeMap<String, u32>,
        now: i64,
    ) -> std::io::Result<()> {
        self.update(|s| {
            if !s.on() || !s.notified() {
                return;
            }
            if s.version != version {
                if !s.version.is_empty() {
                    s.upgraded_from = Some(std::mem::take(&mut s.version));
                }
                s.version = version.to_owned();
            }
            if s.counting_since.is_some_and(|since| now - since > STALE) {
                s.counts.clear();
                s.counting_since = None;
            }
            s.counting_since.get_or_insert(now);
            for (key, n) in counts {
                let v = s.counts.entry(key).or_default();
                *v = v.saturating_add(n);
            }
        })
    }

    /// Fills in what this file knows about the next report. Returns the counts it added, to hand
    /// to [`Store::sent`].
    pub fn fill(&self, report: &mut ReportBuilder) -> BTreeMap<String, u32> {
        let s = self.read();
        if let Some(v) = &s.upgraded_from {
            report.set("upgraded_from", v);
        }
        if let Some(since) = s.counting_since {
            report.set(
                "days",
                count_band(((now() - since + 43_200) / 86_400).max(1)),
            );
        }
        report.add_all(&s.counts);
        s.counts
    }

    /// True when a report should be sent now. Claims the attempt, so that of several processes
    /// only one sends.
    pub fn claim(&self) -> bool {
        self.status().enabled && self.claim_at(now())
    }

    /// Whether [`Store::claim`] would succeed, for a process that leaves sending to another.
    pub fn is_due(&self) -> bool {
        self.status().enabled && self.read().due(now())
    }

    fn claim_at(&self, now: i64) -> bool {
        self.read().due(now)
            && self
                .update(|s| {
                    let due = s.due(now);
                    if due {
                        s.attempted_at = Some(now);
                    }
                    due
                })
                .unwrap_or(false)
    }

    /// Takes reported counts off the pile. Counts made since then stay for the next report.
    pub fn sent(&self, reported: &BTreeMap<String, u32>) -> std::io::Result<()> {
        self.sent_at(reported, now())
    }

    fn sent_at(&self, reported: &BTreeMap<String, u32>, now: i64) -> std::io::Result<()> {
        self.update(|s| {
            s.sent_at = Some(now);
            s.upgraded_from = None;
            for (key, n) in reported {
                if let Some(v) = s.counts.get_mut(key) {
                    *v = v.saturating_sub(*n);
                }
            }
            s.counts.retain(|_, n| *n > 0);
            s.counting_since = s.on().then_some(now);
        })
    }
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    const DAY: i64 = 86_400;
    const T: i64 = 1_800_000_000;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        (dir, store)
    }

    fn one() -> BTreeMap<String, u32> {
        BTreeMap::from([("deploy.result/failed".into(), 1)])
    }

    #[test]
    fn nothing_is_kept_or_sent_before_the_notice() {
        let (_d, s) = store();
        s.record_at("1.0.0", one(), T).unwrap();
        assert!(s.read().counts.is_empty());
        assert!(!s.claim_at(T + 100 * DAY));
        assert!(s.status_for(true, None).notice_due);
    }

    #[test]
    fn waits_a_day_after_the_notice_then_sends_daily() {
        let (_d, s) = store();
        s.notice_shown_at(T).unwrap();
        s.notice_shown_at(T + DAY - 1).unwrap(); // seeing it twice does not restart the wait
        assert!(!s.status_for(true, None).notice_due);
        assert!(!s.claim_at(T + DAY - 1));
        assert!(s.claim_at(T + DAY));
        assert!(
            !s.claim_at(T + DAY + 1),
            "a second process must not send too"
        );
        assert!(s.claim_at(T + DAY + RETRY), "a failed attempt is retried");

        s.record_at("1.0.0", one(), T).unwrap();
        let reported = s.fill(&mut ReportBuilder::new(Source::Server, "1.0.0"));
        s.record_at("1.0.0", one(), T).unwrap();
        s.sent_at(&reported, T + DAY + RETRY).unwrap();
        assert_eq!(s.read().counts, one(), "counted while sending, so not lost");
        assert!(!s.claim_at(T + 2 * DAY));
        assert!(s.claim_at(T + 2 * DAY + RETRY));
    }

    #[test]
    fn a_new_notice_restarts_the_wait() {
        let (_d, s) = store();
        s.notice_shown_at(T).unwrap();
        s.update(|s| s.notice_version = NOTICE_VERSION - 1).unwrap();
        assert!(s.status_for(true, None).notice_due);
        assert!(!s.claim_at(T + 9 * DAY));
        s.notice_shown_at(T + 9 * DAY).unwrap();
        assert!(!s.claim_at(T + 9 * DAY + 60));
        assert!(s.claim_at(T + 10 * DAY));
    }

    #[test]
    fn off_forgets_and_stays_off() {
        let (_d, s) = store();
        s.notice_shown_at(T).unwrap();
        s.record_at("1.0.0", one(), T).unwrap();
        assert_eq!(s.read().counts, one());
        s.set_enabled_at(false, T).unwrap();
        s.record_at("1.0.0", one(), T).unwrap();
        assert!(s.read().counts.is_empty());
        assert!(!s.claim_at(T + 9 * DAY));
        let st = s.status_for(true, None);
        assert!(!st.enabled && !st.notice_due && st.sends_from.is_none());
    }

    #[test]
    fn environment_and_build_beat_the_saved_choice() {
        let (_d, s) = store();
        s.set_enabled_at(true, T).unwrap();
        assert!(s.status_for(true, None).enabled);
        assert!(!s.status_for(true, Some("DO_NOT_TRACK")).enabled);
        assert!(!s.status_for(false, None).enabled);
        assert!(!s.status_for(false, None).notice_due);
    }

    #[test]
    fn upgrades_and_stale_counts() {
        let (_d, s) = store();
        s.notice_shown_at(T).unwrap();
        s.record_at("1.0.0", one(), T).unwrap();
        assert_eq!(s.read().upgraded_from, None);
        s.record_at("1.1.0", one(), T).unwrap();
        assert_eq!(s.read().upgraded_from.as_deref(), Some("1.0.0"));
        assert_eq!(s.read().counts["deploy.result/failed"], 2);
        s.record_at("1.1.0", one(), T + STALE + 1).unwrap();
        assert_eq!(s.read().counts, one());
    }

    #[test]
    fn a_damaged_file_means_asking_again() {
        let (d, s) = store();
        std::fs::write(d.path().join(FILE), "{nope").unwrap();
        assert!(s.status_for(true, None).notice_due);
        s.notice_shown_at(T).unwrap();
        assert!(!s.status_for(true, None).notice_due);
    }
}
