//! Local `hoplet.toml` inspection, format-preserving patching, and change watcher for Hoplet Desktop.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hoplet_api::{DetectReport, ProjectSpec, SpecChange};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LocalSyncState {
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub base_revision: i64,
    #[serde(default)]
    pub base_hash: String,
    /// Per-service source hashes written by `hoplet up` / CLI — preserved across Desktop writes.
    #[serde(default)]
    pub services: BTreeMap<String, String>,
    /// Preserve any additional CLI/future fields stored in `.hoplet/state.json`.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalHopletTomlState {
    pub dir: String,
    pub path: String,
    pub exists: bool,
    pub version: Option<u32>,
    pub raw_text: Option<String>,
    pub raw_sha256: Option<String>,
    pub spec: Option<ProjectSpec>,
    pub spec_hash: Option<String>,
    pub parse_error: Option<String>,
    pub validation_errors: Vec<String>,
    pub sync_state: Option<LocalSyncState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalHopletTomlPatchResult {
    pub path: String,
    pub previous_text: String,
    pub next_text: String,
    pub spec_hash: String,
    pub changed: bool,
}

#[derive(Default)]
pub struct HopletTomlWatcher {
    inner: Arc<Mutex<Option<(PathBuf, tokio::task::JoinHandle<()>)>>>,
}

impl HopletTomlWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn watch(&self, app: AppHandle, dir: PathBuf) {
        let mut guard = self.inner.lock().await;
        if let Some((cur, handle)) = guard.as_ref()
            && cur == &dir
            && !handle.is_finished()
        {
            return;
        }
        if let Some((_, prev)) = guard.take() {
            prev.abort();
        }
        let watch_dir = dir.clone();
        let handle = tokio::spawn(async move {
            let mut last_bytes = tokio::fs::read(hoplet_config::spec_file_in(&watch_dir))
                .await
                .ok();
            let mut ticker = tokio::time::interval(Duration::from_secs(2));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                let file_path = hoplet_config::spec_file_in(&watch_dir);
                let now_bytes = tokio::fs::read(&file_path).await.ok();
                if now_bytes != last_bytes {
                    last_bytes = now_bytes;
                    let _ = app.emit(
                        "hoplet://hoplet-toml-changed",
                        serde_json::json!({
                            "dir": watch_dir.display().to_string(),
                            "path": file_path.display().to_string(),
                        }),
                    );
                }
            }
        });
        *guard = Some((dir, handle));
    }
}

pub fn detect_folder(path: &str) -> Result<DetectReport, String> {
    let dir = Path::new(path);
    if !dir.is_dir() {
        return Err(format!("directory does not exist: {path}"));
    }
    Ok(hoplet_config::detect_dir(dir))
}

pub fn read_local_toml(dir_str: &str) -> Result<LocalHopletTomlState, String> {
    let dir = Path::new(dir_str);
    if !dir.is_dir() {
        return Err(format!("directory does not exist: {dir_str}"));
    }
    let path = hoplet_config::spec_file_in(dir);
    let sync_state = load_sync_state(dir);
    if !path.is_file() {
        return Ok(LocalHopletTomlState {
            dir: dir.display().to_string(),
            path: path.display().to_string(),
            exists: false,
            version: None,
            raw_text: None,
            raw_sha256: None,
            spec: None,
            spec_hash: None,
            parse_error: None,
            validation_errors: Vec::new(),
            sync_state,
        });
    }
    let raw =
        std::fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let raw_sha256 = Some(sha256_hex(&raw));
    match hoplet_config::parse_toml(&raw) {
        Ok(parsed) => {
            let hash = hoplet_config::spec_hash(&parsed.spec);
            let validation_errors = hoplet_config::validate(&parsed.spec)
                .into_iter()
                .map(|i| format!("{}: {}", i.path, i.message))
                .collect();
            Ok(LocalHopletTomlState {
                dir: dir.display().to_string(),
                path: path.display().to_string(),
                exists: true,
                version: Some(parsed.spec.version),
                raw_text: Some(raw),
                raw_sha256,
                spec: Some(parsed.spec),
                spec_hash: Some(hash),
                parse_error: None,
                validation_errors,
                sync_state,
            })
        }
        Err(e) => Ok(LocalHopletTomlState {
            dir: dir.display().to_string(),
            path: path.display().to_string(),
            exists: true,
            version: None,
            raw_text: Some(raw),
            raw_sha256,
            spec: None,
            spec_hash: None,
            parse_error: Some(e.to_string()),
            validation_errors: Vec::new(),
            sync_state,
        }),
    }
}

pub fn write_local_toml(
    dir_str: &str,
    content: &str,
    base_revision: Option<i64>,
    base_hash: Option<String>,
    project_id: Option<String>,
    server_url: Option<String>,
    expected_raw_sha256: Option<&str>,
) -> Result<LocalHopletTomlState, String> {
    let dir = Path::new(dir_str);
    if !dir.is_dir() {
        return Err(format!("directory does not exist: {dir_str}"));
    }
    let path = hoplet_config::spec_file_in(dir);
    check_expected_file_hash(&path, expected_raw_sha256)?;
    atomic_write(&path, content)?;
    ensure_hoplet_gitignored(dir);
    if let (Some(rev), Some(hash)) = (base_revision, base_hash) {
        let mut st = load_sync_state(dir).unwrap_or_default();
        st.base_revision = rev;
        st.base_hash = hash;
        if let Some(pid) = project_id {
            st.project_id = pid;
        }
        if let Some(url) = server_url {
            st.server = url;
        }
        save_sync_state(dir, &st)?;
    }
    read_local_toml(dir_str)
}

pub fn patch_local_toml(
    dir_str: &str,
    changes: &[SpecChange],
    base_revision: Option<i64>,
    base_hash: Option<String>,
    project_id: Option<String>,
    server_url: Option<String>,
    expected_raw_sha256: Option<&str>,
) -> Result<LocalHopletTomlPatchResult, String> {
    let dir = Path::new(dir_str);
    let path = hoplet_config::spec_file_in(dir);
    check_expected_file_hash(&path, expected_raw_sha256)?;
    let previous_text = if path.is_file() {
        std::fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?
    } else {
        String::new()
    };
    let next_text = if previous_text.trim().is_empty() {
        // Nothing on disk yet — caller should write full text instead.
        return Err("hoplet.toml does not exist yet in this folder".into());
    } else {
        hoplet_config::patch_toml(&previous_text, changes, Some("desktop"))
            .map_err(|e| e.to_string())?
    };
    let changed = next_text != previous_text;
    if changed {
        // Re-verify disk hash immediately before atomic rename to guard against concurrent writes.
        let before_write_hash = sha256_hex(&previous_text);
        check_expected_file_hash(&path, Some(&before_write_hash))?;
        atomic_write(&path, &next_text)?;
        ensure_hoplet_gitignored(dir);
    }
    let parsed = hoplet_config::parse_toml(&next_text).map_err(|e| e.to_string())?;
    let hash = hoplet_config::spec_hash(&parsed.spec);
    if let Some(rev) = base_revision {
        let mut st = load_sync_state(dir).unwrap_or_default();
        st.base_revision = rev;
        st.base_hash = base_hash.unwrap_or_else(|| hash.clone());
        if let Some(pid) = project_id {
            st.project_id = pid;
        }
        if let Some(url) = server_url {
            st.server = url;
        }
        save_sync_state(dir, &st)?;
    }
    Ok(LocalHopletTomlPatchResult {
        path: path.display().to_string(),
        previous_text,
        next_text,
        spec_hash: hash,
        changed,
    })
}

fn sha256_hex(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    hex::encode(hasher.finalize())
}

fn check_expected_file_hash(path: &Path, expected_sha256: Option<&str>) -> Result<(), String> {
    let Some(expected) = expected_sha256.filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    if !path.is_file() {
        return Ok(());
    }
    let current =
        std::fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    if sha256_hex(&current) != expected {
        return Err(
            "hoplet.toml was modified on disk by another editor or CLI process; reload before writing"
                .into(),
        );
    }
    Ok(())
}

fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, content).map_err(|e| format!("writing {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("renaming {}: {e}", path.display()))?;
    Ok(())
}

fn load_sync_state(dir: &Path) -> Option<LocalSyncState> {
    let raw = std::fs::read_to_string(dir.join(".hoplet").join("state.json")).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_sync_state(dir: &Path, st: &LocalSyncState) -> Result<(), String> {
    let hoplet_dir = dir.join(".hoplet");
    std::fs::create_dir_all(&hoplet_dir).map_err(|e| e.to_string())?;
    let mut payload = serde_json::to_value(st).map_err(|e| e.to_string())?;
    if let Some(obj) = payload.as_object_mut() {
        obj.entry("services")
            .or_insert_with(|| serde_json::to_value(BTreeMap::<String, String>::new()).unwrap());
    }
    let json = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    std::fs::write(hoplet_dir.join("state.json"), json).map_err(|e| e.to_string())
}

fn ensure_hoplet_gitignored(dir: &Path) {
    let gi = dir.join(".gitignore");
    let existing = std::fs::read_to_string(&gi).unwrap_or_default();
    if existing.lines().any(|l| {
        let t = l.trim();
        t == ".hoplet/" || t == ".hoplet" || t == "/.hoplet/" || t == "/.hoplet"
    }) {
        return;
    }
    let mut next = existing;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str(".hoplet/\n");
    let _ = std::fs::write(&gi, next);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_cli_services_and_rejects_stale_disk_hash() {
        let dir = tempfile::tempdir().unwrap();
        let toml_path = dir.path().join("hoplet.toml");
        let initial = "version = 2\n[project]\nname = \"demo\"\n[services.web]\nimage = \"nginx:alpine\"\nport = 80\n";
        std::fs::write(&toml_path, initial).unwrap();

        let hoplet_dir = dir.path().join(".hoplet");
        std::fs::create_dir_all(&hoplet_dir).unwrap();
        std::fs::write(
            hoplet_dir.join("state.json"),
            r#"{"server":"https://hoplet.test","project_id":"p1","base_revision":1,"base_hash":"h1","services":{"web":"sha256:abc"},"custom_flag":true}"#,
        )
        .unwrap();

        let state = read_local_toml(dir.path().to_str().unwrap()).unwrap();
        let orig_sha = state.raw_sha256.clone().unwrap();

        // Simulate external concurrent edit before patch_local_toml.
        std::fs::write(&toml_path, initial.replace("port = 80", "port = 8080")).unwrap();
        let err = patch_local_toml(
            dir.path().to_str().unwrap(),
            &[SpecChange {
                path: "services.web.port".into(),
                op: "change".into(),
                old: Some(serde_json::json!(80)),
                new: Some(serde_json::json!(9090)),
            }],
            Some(2),
            None,
            Some("p1".into()),
            Some("https://hoplet.test".into()),
            Some(&orig_sha),
        )
        .unwrap_err();
        assert!(err.contains("modified on disk"), "unexpected error: {err}");

        // With fresh hash, patch succeeds and preserves CLI `services` + `custom_flag`.
        let fresh_state = read_local_toml(dir.path().to_str().unwrap()).unwrap();
        let res = patch_local_toml(
            dir.path().to_str().unwrap(),
            &[SpecChange {
                path: "services.web.port".into(),
                op: "change".into(),
                old: Some(serde_json::json!(8080)),
                new: Some(serde_json::json!(9090)),
            }],
            Some(2),
            None,
            Some("p1".into()),
            Some("https://hoplet.test".into()),
            fresh_state.raw_sha256.as_deref(),
        )
        .unwrap();
        assert!(res.changed);
        let saved_raw = std::fs::read_to_string(hoplet_dir.join("state.json")).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&saved_raw).unwrap();
        assert_eq!(saved["services"]["web"], "sha256:abc");
        assert_eq!(saved["custom_flag"], true);
        assert_eq!(saved["base_revision"], 2);
    }
}
