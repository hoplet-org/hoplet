//! OS Keychain token storage for Hoplet Desktop.
//!
//! Uses Keychain (macOS), Credential Manager (Windows), and Secret Service /
//! libsecret (Linux) via `keyring`. Tokens never enter the webview or JS heap.
//!
//! If no OS secret service is available (e.g. headless Linux CI or a minimal WM
//! without gnome-keyring/kwallet), tokens are kept in process memory for the
//! current session only and are never written to disk.
//!
//! If a legacy `<config_dir>/hoplet-desktop/tokens.fallback.json` file exists,
//! Desktop never reads from or writes to it and surfaces its path so the user
//! can revoke old device tokens and delete it manually.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, anyhow};

const SERVICE_NAME: &str = "io.github.hoplet-org.hoplet";
pub const BACKEND_OS_KEYCHAIN: &str = "os_keychain";
pub const BACKEND_SESSION_MEMORY: &str = "session_memory";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageStatus {
    pub backend: &'static str,
    pub session_token_count: usize,
    pub legacy_fallback_path: Option<String>,
}

enum BackendGet {
    Found(String),
    Missing,
}

trait SecretBackend: Send + Sync {
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    fn get(&self, account: &str) -> Result<BackendGet, String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

struct KeyringBackend;

impl SecretBackend for KeyringBackend {
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        keyring::Entry::new(SERVICE_NAME, account)
            .and_then(|e| e.set_password(secret))
            .map_err(|e| e.to_string())
    }

    fn get(&self, account: &str) -> Result<BackendGet, String> {
        match keyring::Entry::new(SERVICE_NAME, account).and_then(|e| e.get_password()) {
            Ok(secret) if !secret.is_empty() => Ok(BackendGet::Found(secret)),
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(BackendGet::Missing),
            Err(err) => Err(err.to_string()),
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        match keyring::Entry::new(SERVICE_NAME, account).and_then(|e| e.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.to_string()),
        }
    }
}

pub struct TokenStore {
    backend: Box<dyn SecretBackend>,
    legacy_fallback_path: PathBuf,
    session_tokens: Mutex<HashMap<String, String>>,
    keychain_unavailable: AtomicBool,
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
    pub fn new(legacy_fallback_path: PathBuf) -> Self {
        Self::with_backend(legacy_fallback_path, Box::new(KeyringBackend))
    }

    fn with_backend(legacy_fallback_path: PathBuf, backend: Box<dyn SecretBackend>) -> Self {
        Self {
            backend,
            legacy_fallback_path,
            session_tokens: Mutex::new(HashMap::new()),
            keychain_unavailable: AtomicBool::new(false),
        }
    }

    fn lock_session(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.session_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Checks only filesystem metadata without following symlinks or reading contents.
    fn detect_legacy_fallback_path(&self) -> Option<String> {
        std::fs::symlink_metadata(&self.legacy_fallback_path)
            .ok()
            .map(|_| self.legacy_fallback_path.display().to_string())
    }

    /// Reports the active token storage backend, how many tokens live only in
    /// session memory, and whether a legacy plaintext fallback file is present.
    /// Does not touch the OS keychain or read file contents.
    pub fn storage_status(&self) -> StorageStatus {
        let session_token_count = self.lock_session().len();
        let backend =
            if session_token_count > 0 || self.keychain_unavailable.load(Ordering::Relaxed) {
                BACKEND_SESSION_MEMORY
            } else {
                BACKEND_OS_KEYCHAIN
            };
        StorageStatus {
            backend,
            session_token_count,
            legacy_fallback_path: self.detect_legacy_fallback_path(),
        }
    }

    fn account(server_id: &str) -> String {
        format!("server:{server_id}")
    }

    // If replacement and deletion both fail, an old credential can survive
    // a restart. An empty marker blocks reads until a successful save/delete.
    // Only the server identifier contributes to the filename.
    fn blocked_path(&self, server_id: &str) -> PathBuf {
        use sha2::{Digest, Sha256};
        self.legacy_fallback_path.with_file_name(format!(
            "keychain-{}.blocked",
            hex::encode(Sha256::digest(server_id.as_bytes()))
        ))
    }

    fn block_old_entry(&self, server_id: &str) -> Result<()> {
        let path = self.blocked_path(server_id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match std::fs::File::create_new(path) {
            Ok(file) => file.sync_all()?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    fn clear_block(&self, server_id: &str) -> Result<()> {
        match std::fs::remove_file(self.blocked_path(server_id)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn set(&self, server_id: &str, secret: &str) -> Result<()> {
        let account = Self::account(server_id);
        let mut session = self.lock_session();
        match self.backend.set(&account, secret) {
            Ok(()) => {
                // Drop any session-only copy so a superseded token can never be reused.
                session.remove(server_id);
                self.clear_block(server_id)?;
                if session.is_empty() {
                    self.keychain_unavailable.store(false, Ordering::Relaxed);
                }
                Ok(())
            }
            Err(err) => {
                self.keychain_unavailable.store(true, Ordering::Relaxed);
                // Best-effort clear any older OS keychain entry so a stale credential
                // cannot resurrect if the keychain recovers later.
                if let Err(del_err) = self.backend.delete(&account) {
                    self.block_old_entry(server_id)?;
                    tracing::debug!(
                        error = %del_err,
                        "could not clear previous OS keychain entry while falling back to session memory"
                    );
                }
                session.insert(server_id.to_owned(), secret.to_owned());
                tracing::warn!(
                    error = %err,
                    "OS keychain unavailable; storing device token in session-only memory (cleared on exit)"
                );
                Ok(())
            }
        }
    }

    pub fn get(&self, server_id: &str) -> Result<Option<String>> {
        let account = Self::account(server_id);
        let session = self.lock_session();
        // Prefer session-only tokens because an entry only exists here when the
        // most recent `set` could not write to the OS keychain.
        if let Some(secret) = session.get(server_id) {
            return Ok(Some(secret.clone()));
        }
        match std::fs::symlink_metadata(self.blocked_path(server_id)) {
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        match self.backend.get(&account) {
            Ok(BackendGet::Found(secret)) => {
                if session.is_empty() {
                    self.keychain_unavailable.store(false, Ordering::Relaxed);
                }
                Ok(Some(secret))
            }
            Ok(BackendGet::Missing) => {
                if session.is_empty() {
                    self.keychain_unavailable.store(false, Ordering::Relaxed);
                }
                Ok(None)
            }
            Err(err) => {
                self.keychain_unavailable.store(true, Ordering::Relaxed);
                tracing::warn!(
                    error = %err,
                    "OS keychain unavailable during lookup; legacy plaintext fallback is disabled"
                );
                Err(anyhow!("OS keychain unavailable: {err}"))
            }
        }
    }

    pub fn delete(&self, server_id: &str) -> Result<()> {
        let account = Self::account(server_id);
        let mut session = self.lock_session();
        session.remove(server_id);
        match self.backend.delete(&account) {
            Ok(()) => {
                self.clear_block(server_id)?;
                if session.is_empty() {
                    self.keychain_unavailable.store(false, Ordering::Relaxed);
                }
                Ok(())
            }
            Err(err) => {
                self.keychain_unavailable.store(true, Ordering::Relaxed);
                self.block_old_entry(server_id)?;
                tracing::warn!(
                    error = %err,
                    "failed to delete device token from OS keychain"
                );
                Err(anyhow!("deleting OS keychain token: {err}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    struct MockBackendState {
        available: bool,
        delete_fails_when_unavailable: bool,
        entries: HashMap<String, String>,
    }

    struct MockBackend {
        state: Arc<Mutex<MockBackendState>>,
    }

    impl MockBackend {
        fn new(available: bool) -> (Self, Arc<Mutex<MockBackendState>>) {
            let state = Arc::new(Mutex::new(MockBackendState {
                available,
                delete_fails_when_unavailable: true,
                entries: HashMap::new(),
            }));
            (
                Self {
                    state: Arc::clone(&state),
                },
                state,
            )
        }
    }

    impl SecretBackend for MockBackend {
        fn set(&self, account: &str, secret: &str) -> Result<(), String> {
            let mut s = self.state.lock().unwrap();
            if !s.available {
                return Err("secret service unavailable".into());
            }
            s.entries.insert(account.to_owned(), secret.to_owned());
            Ok(())
        }

        fn get(&self, account: &str) -> Result<BackendGet, String> {
            let s = self.state.lock().unwrap();
            if !s.available {
                return Err("secret service unavailable".into());
            }
            Ok(match s.entries.get(account) {
                Some(v) if !v.is_empty() => BackendGet::Found(v.clone()),
                _ => BackendGet::Missing,
            })
        }

        fn delete(&self, account: &str) -> Result<(), String> {
            let mut s = self.state.lock().unwrap();
            if !s.available && s.delete_fails_when_unavailable {
                return Err("secret service unavailable".into());
            }
            s.entries.remove(account);
            Ok(())
        }
    }

    #[test]
    fn unavailable_keychain_uses_session_memory_and_never_writes_file() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("tokens.fallback.json");
        let (backend, state) = MockBackend::new(false);
        let store = TokenStore::with_backend(legacy.clone(), Box::new(backend));

        assert_eq!(
            store.storage_status(),
            StorageStatus {
                backend: BACKEND_OS_KEYCHAIN,
                session_token_count: 0,
                legacy_fallback_path: None,
            }
        );

        store.set("srv1", "session_secret_1").unwrap();
        assert!(
            !legacy.exists(),
            "must never create plaintext fallback file"
        );
        assert_eq!(
            store.get("srv1").unwrap().as_deref(),
            Some("session_secret_1")
        );
        assert_eq!(
            store.storage_status(),
            StorageStatus {
                backend: BACKEND_SESSION_MEMORY,
                session_token_count: 1,
                legacy_fallback_path: None,
            }
        );

        // Removing clears session memory immediately even if keychain delete fails.
        assert!(store.delete("srv1").is_err());
        assert_eq!(
            store.storage_status(),
            StorageStatus {
                backend: BACKEND_SESSION_MEMORY,
                session_token_count: 0,
                legacy_fallback_path: None,
            }
        );

        // Once keychain recovers, a fresh save switches status back to os_keychain.
        state.lock().unwrap().available = true;
        assert_eq!(store.get("srv1").unwrap(), None);
        store.set("srv2", "keychain_secret_2").unwrap();
        assert_eq!(
            store.get("srv2").unwrap().as_deref(),
            Some("keychain_secret_2")
        );
        assert_eq!(
            store.storage_status(),
            StorageStatus {
                backend: BACKEND_OS_KEYCHAIN,
                session_token_count: 0,
                legacy_fallback_path: None,
            }
        );
    }

    #[test]
    fn reauth_during_keychain_outage_never_reuses_stale_keychain_token() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("tokens.fallback.json");
        let (backend, state) = MockBackend::new(true);
        let store = TokenStore::with_backend(legacy, Box::new(backend));

        // Initial token lives in the OS keychain.
        store.set("srv1", "old_keychain_token").unwrap();
        assert_eq!(
            store.get("srv1").unwrap().as_deref(),
            Some("old_keychain_token")
        );

        // Keychain becomes unavailable and user re-authenticates.
        state.lock().unwrap().available = false;
        store.set("srv1", "new_session_token").unwrap();
        assert_eq!(
            store.get("srv1").unwrap().as_deref(),
            Some("new_session_token")
        );

        // Even if the keychain comes back online later in the same session,
        // the superseded keychain token must NOT override the newer session token.
        state.lock().unwrap().available = true;
        assert_eq!(
            store.get("srv1").unwrap().as_deref(),
            Some("new_session_token")
        );
        assert_eq!(
            store.storage_status().backend,
            BACKEND_SESSION_MEMORY,
            "must remain session_memory while any token lives only in memory"
        );

        // Restart with the old keychain entry still present and no memory cache.
        let restarted = TokenStore::with_backend(
            dir.path().join("tokens.fallback.json"),
            Box::new(MockBackend {
                state: Arc::clone(&state),
            }),
        );
        assert_eq!(restarted.get("srv1").unwrap(), None);
        assert_eq!(
            std::fs::metadata(store.blocked_path("srv1")).unwrap().len(),
            0
        );

        // Re-authenticating after recovery moves the token to keychain and clears session copy.
        store.set("srv1", "recovered_keychain_token").unwrap();
        assert_eq!(
            restarted.get("srv1").unwrap().as_deref(),
            Some("recovered_keychain_token")
        );
        assert_eq!(
            store.get("srv1").unwrap().as_deref(),
            Some("recovered_keychain_token")
        );
        assert_eq!(
            store.storage_status(),
            StorageStatus {
                backend: BACKEND_OS_KEYCHAIN,
                session_token_count: 0,
                legacy_fallback_path: None,
            }
        );
    }

    #[test]
    fn session_memory_status_persists_until_all_session_tokens_are_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("tokens.fallback.json");
        let (backend, state) = MockBackend::new(false);
        let store = TokenStore::with_backend(legacy, Box::new(backend));

        store.set("srv1", "s1").unwrap();
        store.set("srv2", "s2").unwrap();
        assert_eq!(store.storage_status().session_token_count, 2);

        state.lock().unwrap().available = true;
        // Migrating only srv1 must keep session_memory active because srv2 is still in memory.
        store.set("srv1", "k1").unwrap();
        assert_eq!(store.storage_status().backend, BACKEND_SESSION_MEMORY);
        assert_eq!(store.storage_status().session_token_count, 1);

        // Even reading srv1 from keychain must not prematurely clear session_memory.
        assert_eq!(store.get("srv1").unwrap().as_deref(), Some("k1"));
        assert_eq!(store.storage_status().backend, BACKEND_SESSION_MEMORY);

        // Migrating srv2 completes recovery.
        store.set("srv2", "k2").unwrap();
        assert_eq!(store.storage_status().backend, BACKEND_OS_KEYCHAIN);
        assert_eq!(store.storage_status().session_token_count, 0);
    }

    #[test]
    fn legacy_fallback_file_is_detected_for_warning_but_never_read_or_modified() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("tokens.fallback.json");
        let original = r#"{"srv1":"legacy_plaintext_secret"}"#;
        std::fs::write(&legacy, original).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Make contents unreadable so any attempt to open/read fails the test too.
            std::fs::set_permissions(&legacy, std::fs::Permissions::from_mode(0o000)).unwrap();
        }

        let (backend, _) = MockBackend::new(true);
        let store = TokenStore::with_backend(legacy.clone(), Box::new(backend));

        assert_eq!(store.get("srv1").unwrap(), None);
        assert_eq!(
            store.storage_status(),
            StorageStatus {
                backend: BACKEND_OS_KEYCHAIN,
                session_token_count: 0,
                legacy_fallback_path: Some(legacy.display().to_string()),
            }
        );

        // Delete must not modify or remove the legacy file.
        store.delete("srv1").unwrap();
        assert!(std::fs::symlink_metadata(&legacy).is_ok());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&legacy, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&legacy).unwrap(), original);
    }
}
