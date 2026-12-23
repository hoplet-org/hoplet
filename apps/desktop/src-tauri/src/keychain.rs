//! OS Keychain token storage for Hoplet Desktop.
//!
//! Uses Keychain (macOS), Credential Manager (Windows), and Secret Service /
//! libsecret (Linux) via `keyring`. Tokens never enter the webview or JS heap.
//!
//! If no OS secret service is running (e.g. headless Linux CI or minimal WM
//! without gnome-keyring/kwallet), falls back to a `0600` local file inside
//! `<config_dir>/hoplet-desktop/tokens.fallback.json` with a warning logged.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};

const SERVICE_NAME: &str = "in.sauravcodes.hoplet";

pub struct TokenStore {
    fallback_path: PathBuf,
    used_fallback: AtomicBool,
}

impl Default for TokenStore {
    fn default() -> Self {
        Self::new(
            dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("hoplet-desktop")
                .join("tokens.fallback.json"),
        )
    }
}

impl TokenStore {
    pub fn new(fallback_path: PathBuf) -> Self {
        Self {
            fallback_path,
            used_fallback: AtomicBool::new(false),
        }
    }

    /// Reports whether tokens are currently stored in the OS keychain or the
    /// local `0600` plaintext fallback file (plus the fallback path when active).
    pub fn storage_status(&self) -> (&'static str, Option<String>) {
        let fallback_active = self.used_fallback.load(Ordering::Relaxed)
            || (self.fallback_path.exists() && !self.load_fallback().is_empty());
        if fallback_active {
            (
                "file_fallback",
                Some(self.fallback_path.display().to_string()),
            )
        } else {
            ("os_keychain", None)
        }
    }

    fn account(server_id: &str) -> String {
        format!("server:{server_id}")
    }

    pub fn set(&self, server_id: &str, secret: &str) -> Result<()> {
        let account = Self::account(server_id);
        match keyring::Entry::new(SERVICE_NAME, &account).and_then(|e| e.set_password(secret)) {
            Ok(()) => {
                // Clean up any stale fallback entry if keychain is available.
                let _ = self.remove_fallback(server_id);
                if self.load_fallback().is_empty() {
                    self.used_fallback.store(false, Ordering::Relaxed);
                }
                Ok(())
            }
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "OS keychain unavailable; storing device token in 0600 fallback file"
                );
                self.used_fallback.store(true, Ordering::Relaxed);
                self.set_fallback(server_id, secret)
            }
        }
    }

    pub fn get(&self, server_id: &str) -> Result<Option<String>> {
        let account = Self::account(server_id);
        match keyring::Entry::new(SERVICE_NAME, &account).and_then(|e| e.get_password()) {
            Ok(secret) if !secret.is_empty() => return Ok(Some(secret)),
            Ok(_) | Err(keyring::Error::NoEntry) => {}
            Err(err) => {
                tracing::debug!(error = %err, "keychain lookup fell back to local store");
            }
        }
        self.get_fallback(server_id)
    }

    pub fn delete(&self, server_id: &str) -> Result<()> {
        let account = Self::account(server_id);
        if let Ok(entry) = keyring::Entry::new(SERVICE_NAME, &account) {
            let _ = entry.delete_credential();
        }
        let _ = self.remove_fallback(server_id);
        Ok(())
    }

    fn load_fallback(&self) -> HashMap<String, String> {
        let Ok(raw) = std::fs::read_to_string(&self.fallback_path) else {
            return HashMap::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn save_fallback(&self, map: &HashMap<String, String>) -> Result<()> {
        if let Some(parent) = self.fallback_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let tmp = self.fallback_path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string(map)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, &self.fallback_path)?;
        Ok(())
    }

    fn set_fallback(&self, server_id: &str, secret: &str) -> Result<()> {
        let mut map = self.load_fallback();
        map.insert(server_id.to_owned(), secret.to_owned());
        self.save_fallback(&map)
    }

    fn get_fallback(&self, server_id: &str) -> Result<Option<String>> {
        Ok(self.load_fallback().remove(server_id))
    }

    fn remove_fallback(&self, server_id: &str) -> Result<()> {
        if !self.fallback_path.exists() {
            return Ok(());
        }
        let mut map = self.load_fallback();
        if map.remove(server_id).is_some() {
            self.save_fallback(&map)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_status_reports_file_fallback_when_populated() {
        let dir = tempfile::tempdir().unwrap();
        let fallback = dir.path().join("tokens.fallback.json");
        let store = TokenStore::new(fallback.clone());

        assert_eq!(store.storage_status(), ("os_keychain", None));

        store.set_fallback("srv1", "hoplet_secret").unwrap();
        let (backend, path) = store.storage_status();
        assert_eq!(backend, "file_fallback");
        assert_eq!(path, Some(fallback.display().to_string()));

        store.remove_fallback("srv1").unwrap();
        assert_eq!(store.storage_status(), ("os_keychain", None));
    }
}
