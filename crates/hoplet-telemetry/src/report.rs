use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::schema::{self, COUNT_BANDS, DURATION_BANDS, SIZE_BANDS, Source};

/// One day of one server, CLI or Desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub schema: u32,
    pub source: Source,
    /// Random, made for this report only, never written to disk.
    pub report_id: String,
    pub props: BTreeMap<String, String>,
    pub counts: BTreeMap<String, u32>,
}

/// Most a single counter can say.
const MAX_COUNT: u32 = 1_000;
const MAX_ERRORS: usize = 20;
const MAX_COUNTERS: usize = 400;

pub struct ReportBuilder {
    source: Source,
    props: BTreeMap<String, String>,
    counts: BTreeMap<String, u32>,
}

impl ReportBuilder {
    pub fn new(source: Source, version: &str) -> Self {
        let known = |v: &'static str, all: &[&str]| if all.contains(&v) { v } else { "other" };
        let mut b = Self {
            source,
            props: BTreeMap::new(),
            counts: BTreeMap::new(),
        };
        b.set("version", version);
        b.set(
            "os",
            known(std::env::consts::OS, &["linux", "macos", "windows"]),
        );
        b.set(
            "arch",
            known(std::env::consts::ARCH, &["x86_64", "aarch64"]),
        );
        b
    }

    /// Sets a value. One the schema does not allow is dropped.
    pub fn set(&mut self, key: &str, value: impl AsRef<str>) {
        let value = value.as_ref();
        if schema::allows_prop(self.source, key, value) {
            self.props.insert(key.into(), value.into());
        }
    }

    pub fn set_bool(&mut self, key: &str, value: bool) {
        self.set(key, if value { "yes" } else { "no" });
    }

    pub fn add(&mut self, group: &str, name: &str, n: i64) {
        self.add_key(format!("{group}/{name}"), u32::try_from(n).unwrap_or(0));
    }

    pub fn add_all(&mut self, counts: &BTreeMap<String, u32>) {
        for (key, n) in counts {
            self.add_key(key.clone(), *n);
        }
    }

    fn add_key(&mut self, key: String, n: u32) {
        if n > 0 && schema::find_group(self.source, &key).is_some() {
            let v = self.counts.entry(key).or_default();
            *v = v.saturating_add(n).min(MAX_COUNT);
        }
    }

    pub fn build(self) -> Report {
        let is_error = |key: &str| schema::find_group(self.source, key).is_some_and(|g| g.error);
        // The most frequent win when there are too many.
        let mut all: Vec<_> = self.counts.into_iter().collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let (errors, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(k, _)| is_error(k));
        Report {
            schema: 1,
            source: self.source,
            report_id: uuid::Uuid::new_v4().simple().to_string(),
            props: self.props,
            counts: errors
                .into_iter()
                .take(MAX_ERRORS)
                .chain(rest.into_iter().take(MAX_COUNTERS))
                .collect(),
        }
    }
}

pub fn count_band(n: i64) -> &'static str {
    COUNT_BANDS[match n {
        ..=0 => 0,
        1 => 1,
        2..=5 => 2,
        6..=20 => 3,
        21..=50 => 4,
        _ => 5,
    }]
}

pub fn duration_band(d: std::time::Duration) -> &'static str {
    const LIMITS_MS: [u128; 7] = [100, 500, 2_000, 10_000, 30_000, 120_000, 600_000];
    let ms = d.as_millis();
    DURATION_BANDS[LIMITS_MS.iter().take_while(|l| ms >= **l).count()]
}

pub fn size_band(bytes: u64) -> &'static str {
    const LIMITS_GB: [u64; 9] = [1, 2, 4, 8, 16, 32, 64, 256, 1024];
    let gb = bytes >> 30;
    SIZE_BANDS[LIMITS_GB.iter().take_while(|l| gb >= **l).count()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn bands() {
        assert_eq!(count_band(0), "0");
        assert_eq!(count_band(5), "2-5");
        assert_eq!(count_band(51), "50+");
        assert_eq!(duration_band(Duration::from_millis(99)), "<100ms");
        assert_eq!(duration_band(Duration::from_secs(601)), "10m+");
        assert_eq!(size_band(1 << 29), "<1GB");
        assert_eq!(size_band(5 << 30), "<8GB");
        assert_eq!(size_band(2 << 40), "1TB+");
    }

    #[test]
    fn unlisted_values_never_enter_a_report() {
        let mut b = ReportBuilder::new(Source::Server, "1.2.3");
        b.set("engine", "my-secret-engine");
        b.set("hostname", "box");
        b.set("servers", "1"); // Desktop only
        b.add("apps.framework", "acme-internal", 1);
        b.add("command", "deploy", 1); // CLI only
        b.add("action.dashboard", "me@example.com", 1);
        b.add("deploy.result", "failed", 5_000);
        let r = b.build();
        assert_eq!(r.props.len(), 3, "{:?}", r.props);
        assert_eq!(
            r.counts,
            BTreeMap::from([("deploy.result/failed".into(), 1_000)])
        );
    }

    #[test]
    fn errors_are_capped_and_ids_differ() {
        let build = || {
            let mut b = ReportBuilder::new(Source::Server, "1.2.3");
            for i in 1..=50 {
                b.add("error.log", &format!("hoplet_server::x:{i}"), i);
            }
            b.build()
        };
        let (a, b) = (build(), build());
        assert_eq!(a.counts.len(), MAX_ERRORS);
        assert!(a.counts.contains_key("error.log/hoplet_server::x:50"));
        assert_ne!(a.report_id, b.report_id);
    }
}
