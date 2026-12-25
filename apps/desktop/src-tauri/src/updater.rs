//! Desktop self-update.
//!
//! GitHub's latest release says what is newest. That release's `latest.json` manifest says which
//! file to install. The file must carry a signature from the Hoplet update key for exactly that
//! version (`plugins.updater` in `tauri.conf.json`), or it is never installed.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State, ipc::Channel, utils::config::BundleType};
use tauri_plugin_updater::{Update, UpdaterExt};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::sync::Mutex;

use crate::commands::{DesktopState, parse_semver};

const RELEASES_URL: &str = "https://github.com/hoplet-org/hoplet/releases";
/// Overridable at build time only, to rehearse an update against a local server.
const LATEST_RELEASE_API: &str = match option_env!("HOPLET_DESKTOP_RELEASE_API") {
    Some(url) => url,
    None => "https://api.github.com/repos/hoplet-org/hoplet/releases/latest",
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    /// Absent when nothing has been released yet, or the check failed.
    pub latest_version: Option<String>,
    pub update_available: bool,
    /// This copy can replace itself. Otherwise the user downloads the release.
    pub can_install: bool,
    /// The update is downloaded and verified, waiting for a restart.
    pub downloaded: bool,
    pub release_url: String,
    pub published_at: Option<String>,
    pub checked_at: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

struct PendingUpdate {
    update: Update,
    bytes: Option<Vec<u8>>,
}

/// The update found by the last check. Locked for the length of a download or install.
#[derive(Default)]
pub struct DesktopUpdater {
    pending: Mutex<Option<PendingUpdate>>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: Option<String>,
    published_at: Option<String>,
}

/// `None` when the repository has no published release.
async fn latest_release() -> Result<Option<GhRelease>, String> {
    let http = reqwest::Client::builder()
        .user_agent(concat!("hoplet-desktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = http
        .get(LATEST_RELEASE_API)
        .header("accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Could not reach GitHub: {}", e.without_url()))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {}", resp.status().as_u16()));
    }
    resp.json()
        .await
        .map(Some)
        .map_err(|_| "GitHub sent a release Hoplet could not read".to_owned())
}

fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_semver(latest), parse_semver(current)), (Some(l), Some(c)) if l > c)
}

/// Whether this package type can replace itself without asking for an administrator password.
/// `.deb` and `.rpm` belong to the system package manager, and `None` is a build from source.
fn replaces_itself(bundle: Option<BundleType>) -> bool {
    matches!(
        bundle,
        Some(BundleType::AppImage | BundleType::Nsis | BundleType::Msi | BundleType::App)
    )
}

/// Looks up the signed file for `version`. `None` when this copy cannot install it.
async fn installable_update(app: &AppHandle, version: &str) -> Option<Update> {
    if !replaces_itself(tauri::utils::platform::bundle_type()) {
        return None;
    }
    let updater = app
        .updater_builder()
        // No total timeout: downloads may be slow, but must not hang.
        .configure_client(|c| {
            c.connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(30))
        })
        .build()
        .map_err(|e| tracing::warn!("updater unavailable: {e}"))
        .ok()?;
    match updater.check().await {
        Ok(Some(update)) if update.version == version => Some(update),
        Ok(_) => {
            tracing::warn!("the update manifest does not match release {version}");
            None
        }
        Err(e) => {
            tracing::warn!("no installable update for {version}: {e}");
            None
        }
    }
}

#[tauri::command]
pub async fn check_desktop_updates(
    app: AppHandle,
    updater: State<'_, DesktopUpdater>,
) -> Result<UpdateCheckResult, String> {
    let mut result = UpdateCheckResult {
        current_version: app.package_info().version.to_string(),
        latest_version: None,
        update_available: false,
        can_install: false,
        downloaded: false,
        release_url: RELEASES_URL.to_owned(),
        published_at: None,
        checked_at: OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|e| e.to_string())?,
        error: None,
    };
    let release = match latest_release().await {
        Ok(Some(release)) => release,
        Ok(None) => return Ok(result),
        Err(e) => {
            result.error = Some(e);
            return Ok(result);
        }
    };
    let latest = release.tag_name.trim_start_matches('v').to_owned();
    result.update_available = is_newer(&latest, &result.current_version);
    result.published_at = release.published_at;
    if let Some(url) = release.html_url {
        result.release_url = url;
    }

    if result.update_available {
        let mut pending = updater
            .pending
            .try_lock()
            .map_err(|_| "An update is already in progress".to_owned())?;
        // Keep a finished download of the same version.
        if !pending
            .as_ref()
            .is_some_and(|p| p.bytes.is_some() && p.update.version == latest)
        {
            *pending = installable_update(&app, &latest)
                .await
                .map(|update| PendingUpdate {
                    update,
                    bytes: None,
                });
        }
        result.can_install = pending.is_some();
        result.downloaded = pending.as_ref().is_some_and(|p| p.bytes.is_some());
    }
    result.latest_version = Some(latest);
    Ok(result)
}

/// Downloads and verifies the update found by the last check. Nothing is installed yet.
#[tauri::command]
pub async fn download_desktop_update(
    updater: State<'_, DesktopUpdater>,
    on_progress: Channel<UpdateProgress>,
) -> Result<(), String> {
    let mut guard = updater
        .pending
        .try_lock()
        .map_err(|_| "An update is already in progress".to_owned())?;
    let pending = guard.as_mut().ok_or("Check for updates first")?;
    if pending.bytes.is_some() {
        return Ok(());
    }
    let mut downloaded = 0_u64;
    let mut last_step = None;
    let bytes = pending
        .update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                // One message per percent, or per MiB when the size is unknown.
                let step = match total {
                    Some(t) if t > 0 => downloaded * 100 / t,
                    _ => downloaded >> 20,
                };
                if last_step != Some(step) {
                    last_step = Some(step);
                    let _ = on_progress.send(UpdateProgress { downloaded, total });
                }
            },
            || {},
        )
        .await
        .map_err(|e| {
            tracing::warn!("update download failed: {e}");
            match e {
                tauri_plugin_updater::Error::Reqwest(_)
                | tauri_plugin_updater::Error::Network(_) => {
                    "The download was interrupted. Check your connection and try again.".to_owned()
                }
                tauri_plugin_updater::Error::Io(_) => format!("Could not save the update: {e}"),
                _ => format!("The update failed its security check, so it was discarded: {e}"),
            }
        })?;
    pending.bytes = Some(bytes);
    Ok(())
}

/// Installs the downloaded update and restarts. On Windows the installer does the restart.
#[tauri::command]
pub async fn install_desktop_update(
    app: AppHandle,
    updater: State<'_, DesktopUpdater>,
    state: State<'_, DesktopState>,
) -> Result<(), String> {
    let mut guard = updater
        .pending
        .try_lock()
        .map_err(|_| "An update is already in progress".to_owned())?;
    // Restarting would kill them halfway.
    if !state.local_builds.lock().await.is_empty() {
        return Err("A local build is still running. Restart when it finishes.".into());
    }
    let pending = guard.as_mut().ok_or("Check for updates first")?;
    let update = pending.update.clone();
    let bytes = pending.bytes.take().ok_or("Download the update first")?;
    let (bytes, installed) = tokio::task::spawn_blocking(move || {
        let installed = update.install(&bytes);
        (bytes, installed)
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Err(e) = installed {
        // Keep the download, so trying again does not fetch it again.
        pending.bytes = Some(bytes);
        tracing::warn!("update install failed: {e}");
        return Err(format!("Could not install the update: {e}"));
    }
    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_an_update() {
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("1.0.0", "1.0.0-beta.2"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("nightly", "0.1.0"));
    }

    #[test]
    fn system_packages_and_source_builds_do_not_replace_themselves() {
        assert!(replaces_itself(Some(BundleType::AppImage)));
        assert!(replaces_itself(Some(BundleType::Nsis)));
        assert!(replaces_itself(Some(BundleType::App)));
        assert!(!replaces_itself(Some(BundleType::Deb)));
        assert!(!replaces_itself(Some(BundleType::Rpm)));
        assert!(!replaces_itself(None));
    }

    #[test]
    fn update_config_only_trusts_signed_https_releases() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &conf["plugins"]["updater"];
        assert_eq!(updater["requireSignedVersion"], true);
        assert!(updater.get("allowDowngrades").is_none());
        assert!(updater.get("dangerousInsecureTransportProtocol").is_none());
        for endpoint in updater["endpoints"].as_array().unwrap() {
            assert!(
                endpoint
                    .as_str()
                    .unwrap()
                    .starts_with("https://github.com/hoplet-org/hoplet/releases/")
            );
        }
        use base64::Engine;
        let key = base64::engine::general_purpose::STANDARD
            .decode(updater["pubkey"].as_str().unwrap())
            .unwrap();
        assert!(
            String::from_utf8(key)
                .unwrap()
                .contains("minisign public key")
        );
    }
}
