//! Hoplet Desktop's own anonymous usage reports. `hoplet_telemetry::schema` lists every field.
//! Paired servers send their own, under their own setting.

use std::{path::PathBuf, sync::Arc, time::Duration};

use hoplet_telemetry::{ReportBuilder, Source, Store, count_band};
use serde::Serialize;
use tauri::State;
use tokio::sync::RwLock;

use crate::{commands::DesktopState, registry::ServerRegistry};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const FLUSH: Duration = Duration::from_secs(60);

/// The same shape as the server's `TelemetryInfo`, so both settings screens share a component.
#[derive(Debug, Serialize)]
pub struct TelemetryInfo {
    available: bool,
    enabled: bool,
    locked_by: Option<&'static str>,
    notice_due: bool,
    sends_from: Option<String>,
    last_sent: Option<String>,
}

fn dir() -> PathBuf {
    let servers = ServerRegistry::default_path();
    servers.parent().map(PathBuf::from).unwrap_or_default()
}

fn store() -> Store {
    Store::new(&dir())
}

fn info() -> TelemetryInfo {
    let s = store().status();
    let text = |t: Option<time::OffsetDateTime>| {
        t.and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
    };
    TelemetryInfo {
        available: s.available,
        enabled: s.enabled,
        locked_by: s.locked_by,
        notice_due: s.notice_due,
        sends_from: text(s.sends_from),
        last_sent: text(s.last_sent),
    }
}

/// Call before anything else can fail.
pub fn init() {
    if hoplet_telemetry::endpoint().is_none() {
        return;
    }
    hoplet_telemetry::set_collecting(store().should_collect());
    hoplet_telemetry::install_panic_hook(dir());
    hoplet_telemetry::take_crashes(&dir());
}

pub async fn worker(registry: Arc<RwLock<ServerRegistry>>) {
    let Some(url) = hoplet_telemetry::endpoint() else {
        return;
    };
    let store = store();
    let mut tick = tokio::time::interval(FLUSH);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        save(&store);
        if store.claim() {
            let (report, counted) = describe(&store, &registry).await;
            if store.status().enabled && hoplet_telemetry::send(&url, &report.build()).await {
                let _ = store.sent(&counted);
            }
        }
    }
}

/// Writes counts to disk.
fn save(store: &Store) {
    if hoplet_telemetry::collecting() {
        let _ = store.record(VERSION, hoplet_telemetry::take_counts());
    }
}

async fn describe(
    store: &Store,
    registry: &RwLock<ServerRegistry>,
) -> (ReportBuilder, std::collections::BTreeMap<String, u32>) {
    let mut r = ReportBuilder::new(Source::Desktop, VERSION);
    r.set(
        "servers",
        count_band(registry.read().await.list().len() as i64),
    );
    r.set("package", package());
    let counted = store.fill(&mut r);
    (r, counted)
}

fn package() -> &'static str {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    match bundle_type() {
        Some(BundleType::AppImage) => "appimage",
        Some(BundleType::Deb) => "deb",
        Some(BundleType::Rpm) => "rpm",
        Some(BundleType::Dmg) => "dmg",
        Some(BundleType::App) => "app",
        Some(BundleType::Nsis) => "nsis",
        Some(BundleType::Msi) => "msi",
        _ => "other",
    }
}

#[tauri::command]
pub fn get_telemetry() -> TelemetryInfo {
    info()
}

#[tauri::command]
pub fn set_telemetry(enabled: bool) -> Result<TelemetryInfo, String> {
    let store = store();
    store.set_enabled(enabled).map_err(|e| e.to_string())?;
    hoplet_telemetry::set_collecting(store.should_collect());
    Ok(info())
}

#[tauri::command]
pub fn telemetry_notice_shown() -> Result<TelemetryInfo, String> {
    let store = store();
    if store.status().notice_due {
        store.notice_shown().map_err(|e| e.to_string())?;
        hoplet_telemetry::set_collecting(store.should_collect());
    }
    Ok(info())
}

/// The report that would be sent now.
#[tauri::command]
pub async fn preview_telemetry(
    state: State<'_, DesktopState>,
) -> Result<hoplet_telemetry::Report, String> {
    let store = store();
    save(&store);
    Ok(describe(&store, &state.registry).await.0.build())
}

/// Counts something only the UI knows about. Refuses anything else.
#[tauri::command]
pub fn telemetry_count(group: String, name: String) {
    if matches!(group.as_str(), "view" | "error.ui" | "error.command") {
        hoplet_telemetry::count(&group, &name);
    }
}
