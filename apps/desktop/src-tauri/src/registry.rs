//! Persistent multi-server registry for Hoplet Desktop.
//!
//! Stores non-secret server metadata, display order, pinned TLS certificate
//! fingerprints, and read-only cached snapshots in `<config_dir>/hoplet-desktop/servers.json`.
//! Bearer tokens NEVER touch this file — they live exclusively in the OS keychain.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use hoplet_api::{App, Database, Project, ServerMeta, SystemInfo};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerHealth {
    #[default]
    Connecting,
    Online,
    Deploying,
    Degraded,
    Offline,
    Unauthorized,
    TlsMismatch,
}

/// Cached read-only snapshot shown immediately on server switch or when offline.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CachedServerSnapshot {
    pub system: Option<SystemInfo>,
    pub projects: Vec<Project>,
    pub apps: Vec<App>,
    pub databases: Vec<Database>,
    pub cached_at: Option<String>,
}

fn default_reminder_interval_days() -> u32 {
    7
}

/// Per-server periodic snapshot backup reminder configuration & state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupReminder {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_reminder_interval_days")]
    pub interval_days: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_snapshot_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_snapshot_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_snapshot_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_notified_at: Option<String>,
}

impl Default for BackupReminder {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_days: default_reminder_interval_days(),
            last_snapshot_at: None,
            last_snapshot_path: None,
            last_snapshot_bytes: None,
            snoozed_until: None,
            last_notified_at: None,
        }
    }
}

impl BackupReminder {
    /// Returns true if the periodic reminder is enabled, not currently snoozed,
    /// and either no snapshot has been downloaded yet or `interval_days` have elapsed.
    pub fn is_due(&self, now: chrono::DateTime<chrono::Utc>) -> bool {
        if !self.enabled {
            return false;
        }
        if let Some(snoozed) = self
            .snoozed_until
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            && snoozed.with_timezone(&chrono::Utc) > now
        {
            return false;
        }
        let Some(last) = self
            .last_snapshot_at
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        else {
            return true;
        };
        let days = self.interval_days.clamp(1, 365) as i64;
        now >= last.with_timezone(&chrono::Utc) + chrono::Duration::days(days)
    }

    /// Returns the effective next due timestamp accounting for active snooze state.
    /// When enabled and snoozed into the future, returns the later of `snoozed_until`
    /// and the regular cadence date so the UI never displays "Due now" while snoozed.
    pub fn effective_next_due_at(
        &self,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Option<chrono::DateTime<chrono::Utc>> {
        if !self.enabled {
            return None;
        }
        let scheduled = self
            .last_snapshot_at
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|last| {
                let days = self.interval_days.clamp(1, 365) as i64;
                last.with_timezone(&chrono::Utc) + chrono::Duration::days(days)
            })
            .unwrap_or(now);
        if let Some(snoozed) = self
            .snoozed_until
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&chrono::Utc))
            && snoozed > now
        {
            return Some(snoozed.max(scheduled));
        }
        Some(scheduled)
    }

    /// Returns true if a native OS notification should be sent now (throttled to at most once every 12h).
    pub fn should_notify(&self, now: chrono::DateTime<chrono::Utc>) -> bool {
        if !self.is_due(now) {
            return false;
        }
        if let Some(last_n) = self
            .last_notified_at
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            && now < last_n.with_timezone(&chrono::Utc) + chrono::Duration::hours(12)
        {
            return false;
        }
        true
    }
}

/// One paired Hoplet server entry in the left switcher rail.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerEntry {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Optional accent color name or hex for the switcher badge.
    pub accent: String,
    /// User-confirmed SHA-256 leaf TLS cert fingerprint for `lan` / `--tls internal`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_tls_sha256: Option<String>,
    /// User email that paired this device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_email: Option<String>,
    /// Organization name on this server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org_name: Option<String>,
    /// Last known server version/mode/capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<ServerMeta>,
    /// Last known read-only state for instant switch (< 100ms) and offline view.
    #[serde(default)]
    pub cache: CachedServerSnapshot,
    /// Periodic full-server snapshot backup reminder configuration & history.
    #[serde(default)]
    pub backup_reminder: BackupReminder,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RegistryData {
    pub active_server_id: Option<String>,
    pub servers: Vec<ServerEntry>,
}

pub struct ServerRegistry {
    path: PathBuf,
    data: RegistryData,
}

impl ServerRegistry {
    pub fn default_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("hoplet-desktop")
            .join("servers.json")
    }

    pub fn load(path: PathBuf) -> Result<Self> {
        let data = if path.exists() {
            let raw = std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            serde_json::from_str(&raw)
                .with_context(|| format!("parsing server registry {}", path.display()))?
        } else {
            RegistryData::default()
        };
        Ok(Self { path, data })
    }

    /// Loads `path`, or if the existing file is corrupted, backs it up alongside
    /// the original file (`servers.json.corrupt-<ts>.bak`) and starts with an empty
    /// registry while returning a user-facing recovery notice.
    pub fn load_or_recover(path: PathBuf) -> (Self, Option<String>) {
        match Self::load(path.clone()) {
            Ok(reg) => (reg, None),
            Err(err) => {
                let mut notice = format!(
                    "Saved server registry ({}) could not be read and was reset.",
                    path.display()
                );
                if path.exists() {
                    let ts = chrono::Utc::now().timestamp();
                    let mut bak_os = path.as_os_str().to_os_string();
                    bak_os.push(format!(".corrupt-{ts}.bak"));
                    let bak_path = PathBuf::from(bak_os);
                    match std::fs::rename(&path, &bak_path)
                        .or_else(|_| std::fs::copy(&path, &bak_path).map(|_| ()))
                    {
                        Ok(()) => {
                            tracing::warn!(
                                error = %err,
                                backup = %bak_path.display(),
                                "corrupted server registry backed up before resetting"
                            );
                            notice = format!(
                                "Saved server registry was unreadable and backed up to {}. Re-pair your servers or restore from that backup.",
                                bak_path.display()
                            );
                        }
                        Err(bak_err) => {
                            tracing::warn!(
                                error = %err,
                                backup_error = %bak_err,
                                "corrupted server registry could not be backed up"
                            );
                        }
                    }
                } else {
                    tracing::warn!(error = %err, "failed to load server registry; starting fresh");
                }
                (
                    Self {
                        path,
                        data: RegistryData::default(),
                    },
                    Some(notice),
                )
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        let json = serde_json::to_string(&self.data)?;
        Self::write_json_file(&self.path, &json)
    }

    pub fn write_json_file(path: &Path, json: &str) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let tmp = tmp_path(path);
        std::fs::write(&tmp, json).with_context(|| format!("writing {}", tmp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, path).with_context(|| format!("saving {}", path.display()))?;
        Ok(())
    }

    pub fn data(&self) -> &RegistryData {
        &self.data
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self) -> &[ServerEntry] {
        &self.data.servers
    }

    pub fn active_id(&self) -> Option<&str> {
        self.data.active_server_id.as_deref()
    }

    pub fn get(&self, id: &str) -> Option<&ServerEntry> {
        self.data.servers.iter().find(|s| s.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut ServerEntry> {
        self.data.servers.iter_mut().find(|s| s.id == id)
    }

    pub fn add(&mut self, entry: ServerEntry) -> Result<ServerEntry> {
        let id = entry.id.clone();
        self.data.servers.retain(|s| s.id != id);
        self.data.servers.push(entry.clone());
        self.data.active_server_id = Some(id);
        self.save()?;
        Ok(entry)
    }

    pub fn remove(&mut self, id: &str) -> Result<bool> {
        let before = self.data.servers.len();
        self.data.servers.retain(|s| s.id != id);
        let removed = self.data.servers.len() != before;
        if self.data.active_server_id.as_deref() == Some(id) {
            self.data.active_server_id = self.data.servers.first().map(|s| s.id.clone());
        }
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn set_active(&mut self, id: &str) -> Result<bool> {
        if !self.data.servers.iter().any(|s| s.id == id) {
            return Ok(false);
        }
        self.data.active_server_id = Some(id.to_owned());
        self.save()?;
        Ok(true)
    }

    /// Updates `active_server_id` in memory and returns `(path, json)` so callers
    /// can persist to disk off the write lock via `spawn_blocking`.
    pub fn stage_set_active(&mut self, id: &str) -> Result<Option<(PathBuf, String)>> {
        if !self.data.servers.iter().any(|s| s.id == id) {
            return Ok(None);
        }
        self.data.active_server_id = Some(id.to_owned());
        let json = serde_json::to_string(&self.data)?;
        Ok(Some((self.path.clone(), json)))
    }

    /// Reorders servers to match `ordered_ids`, preserving any unknown IDs at the end.
    pub fn reorder(&mut self, ordered_ids: &[String]) -> Result<()> {
        let mut next = Vec::with_capacity(self.data.servers.len());
        for id in ordered_ids {
            if let Some(pos) = self.data.servers.iter().position(|s| &s.id == id) {
                next.push(self.data.servers.remove(pos));
            }
        }
        next.append(&mut self.data.servers);
        self.data.servers = next;
        self.save()?;
        Ok(())
    }

    pub fn update_cache(&mut self, id: &str, cache: CachedServerSnapshot) -> Result<()> {
        if let Some(s) = self.get_mut(id) {
            s.cache = cache;
            self.save()?;
        }
        Ok(())
    }

    /// Updates both cached snapshot and optional metadata in memory and returns
    /// `(path, serialized_json)` so the caller can persist it off the write lock.
    pub fn stage_snapshot_update(
        &mut self,
        id: &str,
        cache: CachedServerSnapshot,
        meta: Option<ServerMeta>,
    ) -> Result<Option<(PathBuf, String)>> {
        if let Some(s) = self.get_mut(id) {
            s.cache = cache;
            if let Some(m) = meta {
                s.meta = Some(m);
            }
            let json = serde_json::to_string(&self.data)?;
            return Ok(Some((self.path.clone(), json)));
        }
        Ok(None)
    }

    pub fn update_meta(&mut self, id: &str, meta: ServerMeta) -> Result<()> {
        if let Some(s) = self.get_mut(id) {
            s.meta = Some(meta);
            self.save()?;
        }
        Ok(())
    }

    pub fn stage_meta_update(
        &mut self,
        id: &str,
        meta: ServerMeta,
    ) -> Result<Option<(PathBuf, String)>> {
        if let Some(s) = self.get_mut(id) {
            s.meta = Some(meta);
            let json = serde_json::to_string(&self.data)?;
            return Ok(Some((self.path.clone(), json)));
        }
        Ok(None)
    }

    pub fn update_tls_pin(
        &mut self,
        id: &str,
        pinned_tls_sha256: Option<String>,
    ) -> Result<Option<ServerEntry>> {
        let Some(s) = self.get_mut(id) else {
            return Ok(None);
        };
        s.pinned_tls_sha256 = pinned_tls_sha256
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty());
        let cloned = s.clone();
        self.save()?;
        Ok(Some(cloned))
    }

    pub fn reauth_server(
        &mut self,
        id: &str,
        pinned_tls_sha256: Option<String>,
        user_email: Option<String>,
        org_name: Option<String>,
    ) -> Result<Option<ServerEntry>> {
        let Some(s) = self.get_mut(id) else {
            return Ok(None);
        };
        if pinned_tls_sha256.is_some() {
            s.pinned_tls_sha256 = pinned_tls_sha256;
        }
        if let Some(email) = user_email.filter(|e| !e.is_empty()) {
            s.user_email = Some(email);
        }
        if let Some(org) = org_name.filter(|o| !o.is_empty()) {
            s.org_name = Some(org);
        }
        let cloned = s.clone();
        self.data.active_server_id = Some(cloned.id.clone());
        self.save()?;
        Ok(Some(cloned))
    }

    pub fn update_server(
        &mut self,
        id: &str,
        name: Option<String>,
        accent: Option<String>,
    ) -> Result<Option<ServerEntry>> {
        let Some(s) = self.get_mut(id) else {
            return Ok(None);
        };
        if let Some(n) = name {
            let trimmed = n.trim();
            if !trimmed.is_empty() {
                s.name = trimmed.to_owned();
            }
        }
        if let Some(a) = accent {
            let trimmed = a.trim();
            if !trimmed.is_empty() {
                s.accent = trimmed.to_owned();
            }
        }
        let cloned = s.clone();
        self.save()?;
        Ok(Some(cloned))
    }

    pub fn update_backup_reminder(
        &mut self,
        id: &str,
        enabled: bool,
        interval_days: u32,
    ) -> Result<Option<BackupReminder>> {
        let Some(s) = self.get_mut(id) else {
            return Ok(None);
        };
        s.backup_reminder.enabled = enabled;
        s.backup_reminder.interval_days = interval_days.clamp(1, 365);
        if !enabled {
            s.backup_reminder.snoozed_until = None;
        }
        let reminder = s.backup_reminder.clone();
        self.save()?;
        Ok(Some(reminder))
    }

    pub fn record_snapshot_download(
        &mut self,
        id: &str,
        path: String,
        bytes: u64,
    ) -> Result<Option<BackupReminder>> {
        let Some(s) = self.get_mut(id) else {
            return Ok(None);
        };
        let ts = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        s.backup_reminder.last_snapshot_at = Some(ts);
        s.backup_reminder.last_snapshot_path = Some(path);
        s.backup_reminder.last_snapshot_bytes = Some(bytes);
        s.backup_reminder.snoozed_until = None;
        s.backup_reminder.last_notified_at = None;
        let reminder = s.backup_reminder.clone();
        self.save()?;
        Ok(Some(reminder))
    }

    pub fn snooze_backup_reminder(
        &mut self,
        id: &str,
        hours: u32,
    ) -> Result<Option<BackupReminder>> {
        let Some(s) = self.get_mut(id) else {
            return Ok(None);
        };
        let until = chrono::Utc::now() + chrono::Duration::hours(hours.clamp(1, 720) as i64);
        s.backup_reminder.snoozed_until =
            Some(until.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        let reminder = s.backup_reminder.clone();
        self.save()?;
        Ok(Some(reminder))
    }

    pub fn mark_reminder_notified(&mut self, id: &str) -> Result<()> {
        if let Some(s) = self.get_mut(id) {
            s.backup_reminder.last_notified_at =
                Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
            self.save()?;
        }
        Ok(())
    }
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, name: &str) -> ServerEntry {
        ServerEntry {
            id: id.into(),
            name: name.into(),
            url: format!("https://{name}.example.com"),
            accent: "emerald".into(),
            pinned_tls_sha256: None,
            user_email: Some("dev@example.com".into()),
            org_name: Some("Acme".into()),
            meta: None,
            cache: CachedServerSnapshot::default(),
            backup_reminder: BackupReminder::default(),
            created_at: "2026-11-24T00:00:00Z".into(),
        }
    }

    #[test]
    fn registry_crud_reorder_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("servers.json");
        let mut reg = ServerRegistry::load(path.clone()).unwrap();
        reg.add(sample("s1", "prod")).unwrap();
        reg.add(sample("s2", "staging")).unwrap();
        reg.add(sample("s3", "homelab")).unwrap();
        assert_eq!(reg.active_id(), Some("s3"));

        reg.reorder(&["s3".into(), "s1".into(), "s2".into()])
            .unwrap();
        let reloaded = ServerRegistry::load(path).unwrap();
        let ids: Vec<&str> = reloaded.list().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["s3", "s1", "s2"]);
    }

    #[test]
    fn backup_reminder_due_and_snooze_logic() {
        let now = chrono::Utc::now();
        let mut rem = BackupReminder::default();
        assert!(!rem.is_due(now));

        rem.enabled = true;
        rem.interval_days = 7;
        assert!(rem.is_due(now));
        assert!(rem.should_notify(now));

        // After snapshot just now, not due.
        rem.last_snapshot_at = Some(now.to_rfc3339());
        assert!(!rem.is_due(now));

        // 8 days ago -> due again.
        rem.last_snapshot_at = Some((now - chrono::Duration::days(8)).to_rfc3339());
        assert!(rem.is_due(now));

        // Snoozed for 24h -> not due.
        let snooze_until = now + chrono::Duration::hours(24);
        rem.snoozed_until = Some(snooze_until.to_rfc3339());
        assert!(!rem.is_due(now));
        assert_eq!(rem.effective_next_due_at(now), Some(snooze_until));

        // First-time reminder (never downloaded) snoozed 24h -> effective due is snooze timestamp, not now.
        let mut first_rem = BackupReminder {
            enabled: true,
            interval_days: 1,
            snoozed_until: Some(snooze_until.to_rfc3339()),
            ..Default::default()
        };
        assert!(!first_rem.is_due(now));
        assert_eq!(first_rem.effective_next_due_at(now), Some(snooze_until));
        first_rem.enabled = false;
        assert_eq!(first_rem.effective_next_due_at(now), None);

        // Snooze expired, but notified 2h ago -> due for UI banner, throttled for OS notification.
        rem.snoozed_until = None;
        rem.last_notified_at = Some((now - chrono::Duration::hours(2)).to_rfc3339());
        assert!(rem.is_due(now));
        assert!(!rem.should_notify(now));
    }

    #[test]
    fn corrupt_registry_is_backed_up_and_not_silently_wiped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("servers.json");
        std::fs::write(&path, "{ corrupt json").unwrap();

        assert!(ServerRegistry::load(path.clone()).is_err());

        let (reg, notice) = ServerRegistry::load_or_recover(path.clone());
        assert!(reg.list().is_empty());
        assert!(notice.as_deref().unwrap_or("").contains("backed up"));
        let backups: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".bak"))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(
            std::fs::read_to_string(backups[0].path()).unwrap(),
            "{ corrupt json"
        );
    }

    #[test]
    fn reauth_and_tls_pin_update_preserve_server_identity_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("servers.json");
        let mut reg = ServerRegistry::load(path.clone()).unwrap();
        let mut s1 = sample("s1", "Prod EU");
        s1.backup_reminder.enabled = true;
        s1.backup_reminder.interval_days = 14;
        reg.add(s1).unwrap();
        reg.add(sample("s2", "Homelab")).unwrap();

        let updated = reg
            .update_tls_pin("s1", Some("AA:BB:CC".into()))
            .unwrap()
            .unwrap();
        assert_eq!(updated.pinned_tls_sha256.as_deref(), Some("AA:BB:CC"));

        let reauthed = reg
            .reauth_server(
                "s1",
                Some("DD:EE:FF".into()),
                Some("new@example.com".into()),
                Some("Acme New".into()),
            )
            .unwrap()
            .unwrap();
        assert_eq!(reauthed.id, "s1");
        assert_eq!(reauthed.name, "Prod EU");
        assert_eq!(reauthed.accent, "emerald");
        assert_eq!(reauthed.pinned_tls_sha256.as_deref(), Some("DD:EE:FF"));
        assert_eq!(reauthed.user_email.as_deref(), Some("new@example.com"));
        assert!(reauthed.backup_reminder.enabled);
        assert_eq!(reauthed.backup_reminder.interval_days, 14);
        assert_eq!(reg.list().len(), 2);
        assert_eq!(reg.list()[0].id, "s1");

        let staged = reg.stage_set_active("s2").unwrap().unwrap();
        ServerRegistry::write_json_file(&staged.0, &staged.1).unwrap();
        let reloaded = ServerRegistry::load(path).unwrap();
        assert_eq!(reloaded.active_id(), Some("s2"));
    }
}
