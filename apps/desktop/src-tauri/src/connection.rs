//! Per-server connection lifecycle manager (§5.4).
//!
//! - Every paired server maintains one lightweight `GET /api/v1/events` SSE
//!   subscription in Rust, driving left-rail health dots and OS notifications
//!   even when the server is inactive.
//! - Offline servers back off exponentially (1s -> 2s -> 4s -> 8s -> 15s -> 30s)
//!   and keep serving their cached read-only snapshot.
//! - Switching servers immediately closes the previous server's view streams
//!   (log streams & terminals) while preserving its cache.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use hoplet_api::{ServerEvent, ServerMeta};
use hoplet_client::{Client, ClientError, ClientOptions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::{RwLock, watch};

use crate::keychain::TokenStore;
use crate::registry::{ServerEntry, ServerHealth, ServerRegistry};

const BACKOFF_SECS: [u64; 6] = [1, 2, 4, 8, 15, 30];
const MAX_RECENT_EVENTS: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerStatusPayload {
    pub server_id: String,
    pub health: ServerHealth,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<ServerMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerEventPayload {
    pub server_id: String,
    pub server_name: String,
    pub event: ServerEvent,
}

#[derive(Clone)]
struct CachedClient {
    url: String,
    pinned_tls_sha256: Option<String>,
    client: Client,
}

#[derive(Default)]
struct ClientCache {
    entries: HashMap<String, CachedClient>,
    generations: HashMap<String, u64>,
}

impl ClientCache {
    fn get_matching(&self, entry: &ServerEntry) -> Option<Client> {
        let cached = self.entries.get(&entry.id)?;
        if cached.url == entry.url && cached.pinned_tls_sha256 == entry.pinned_tls_sha256 {
            Some(cached.client.clone())
        } else {
            None
        }
    }

    fn generation(&self, server_id: &str) -> u64 {
        self.generations.get(server_id).copied().unwrap_or(0)
    }

    fn insert_if_current(
        &mut self,
        entry: &ServerEntry,
        expected_gen: u64,
        client: Client,
    ) -> bool {
        if self.generation(&entry.id) != expected_gen {
            return false;
        }
        self.entries.insert(
            entry.id.clone(),
            CachedClient {
                url: entry.url.clone(),
                pinned_tls_sha256: entry.pinned_tls_sha256.clone(),
                client,
            },
        );
        true
    }

    fn invalidate(&mut self, server_id: &str) {
        self.entries.remove(server_id);
        let generation = self.generations.entry(server_id.to_owned()).or_insert(0);
        *generation = generation.wrapping_add(1);
    }
}

fn health_for_client_error(err: &str) -> ServerHealth {
    if err.contains("missing from OS keychain") || err.contains("OS keychain unavailable") {
        ServerHealth::Unauthorized
    } else {
        ServerHealth::Offline
    }
}

pub struct ConnectionManager {
    watchers: RwLock<HashMap<String, watch::Sender<bool>>>,
    health: RwLock<HashMap<String, (ServerHealth, Option<String>)>>,
    recent_events: RwLock<HashMap<String, VecDeque<ServerEvent>>>,
    /// Per-server cached HTTP/TLS clients so IPC commands reuse warm TCP/TLS pools
    /// and avoid hitting the OS keychain on every single request. Generation counters
    /// prevent in-flight builds from repopulating stale tokens after invalidation.
    clients: RwLock<ClientCache>,
    /// Mirrors the user's "Event Notifications" desktop preference so muting
    /// notifications silences native OS notifications as well as in-app toasts.
    notifications_enabled: AtomicBool,
}

impl Default for ConnectionManager {
    fn default() -> Self {
        Self {
            watchers: RwLock::default(),
            health: RwLock::default(),
            recent_events: RwLock::default(),
            clients: RwLock::default(),
            notifications_enabled: AtomicBool::new(true),
        }
    }
}

impl ConnectionManager {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn set_notifications_enabled(&self, enabled: bool) {
        self.notifications_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn notifications_enabled(&self) -> bool {
        self.notifications_enabled.load(Ordering::Relaxed)
    }

    pub async fn health_map(&self) -> HashMap<String, (ServerHealth, Option<String>)> {
        self.health.read().await.clone()
    }

    pub async fn recent_events_for(&self, server_id: &str) -> Vec<ServerEvent> {
        self.recent_events
            .read()
            .await
            .get(server_id)
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Returns a cached `hoplet_client::Client` for `entry`, building one (and reading
    /// the OS keychain off the async runtime) only on first use or config change.
    pub async fn get_client(
        &self,
        entry: &ServerEntry,
        tokens: &Arc<TokenStore>,
    ) -> Result<Client, String> {
        let expected_gen = {
            let guard = self.clients.read().await;
            if let Some(client) = guard.get_matching(entry) {
                return Ok(client);
            }
            guard.generation(&entry.id)
        };
        let entry_owned = entry.clone();
        let tokens_owned = Arc::clone(tokens);
        let client =
            tokio::task::spawn_blocking(move || Self::build_client(&entry_owned, &tokens_owned))
                .await
                .map_err(|e| format!("building client: {e}"))??;
        let inserted =
            self.clients
                .write()
                .await
                .insert_if_current(entry, expected_gen, client.clone());
        if !inserted {
            return Err("server credentials changed; retry request".to_string());
        }
        Ok(client)
    }

    pub async fn invalidate_client(&self, server_id: &str) {
        self.clients.write().await.invalidate(server_id);
    }

    pub fn build_client(entry: &ServerEntry, tokens: &TokenStore) -> Result<Client, String> {
        let token = tokens
            .get(&entry.id)
            .map_err(|e| format!("{e}; re-authenticate for a session-only token"))?
            .ok_or_else(|| {
                "device token missing from OS keychain; re-pair this server".to_string()
            })?;
        Client::build(ClientOptions {
            base_url: entry.url.clone(),
            token: Some(token),
            pinned_tls_sha256: entry.pinned_tls_sha256.clone(),
            user_agent: concat!("hoplet-desktop/", env!("CARGO_PKG_VERSION")).into(),
            verbose: false,
            warn_skew: false,
            extra_headers: Vec::new(),
        })
        .map_err(|e| e.to_string())
    }

    /// Starts (or restarts) the lightweight `/api/v1/events` SSE loop for one server.
    pub async fn ensure_watcher(
        self: &Arc<Self>,
        app: AppHandle,
        entry: ServerEntry,
        tokens: Arc<TokenStore>,
        registry: Arc<RwLock<ServerRegistry>>,
    ) {
        self.stop_watcher(&entry.id).await;
        let (tx, mut stop_rx) = watch::channel(false);
        self.watchers.write().await.insert(entry.id.clone(), tx);
        self.set_health(&app, &entry.id, ServerHealth::Connecting, None, None)
            .await;

        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            let mut last_event_id: Option<u64> = None;
            let mut attempt: usize = 0;

            loop {
                if *stop_rx.borrow() {
                    break;
                }
                let client = match mgr.get_client(&entry, &tokens).await {
                    Ok(c) => c,
                    Err(err) => {
                        let health = health_for_client_error(&err);
                        mgr.set_health(&app, &entry.id, health, Some(err), None)
                            .await;
                        break;
                    }
                };

                // Refresh /api/v1/meta on connect and verify authentication before marking Online
                // so a revoked token never flashes green or clobbers saved mode/access metadata.
                let fresh_meta = match client.meta().await {
                    Ok(meta) => {
                        if meta.mode.is_none() {
                            match client.me().await {
                                Ok(_) => Some(meta),
                                Err(ClientError::Auth(msg)) => {
                                    mgr.set_health(
                                        &app,
                                        &entry.id,
                                        ServerHealth::Unauthorized,
                                        Some(msg),
                                        None,
                                    )
                                    .await;
                                    break;
                                }
                                Err(ClientError::TlsPinMismatch { expected, actual }) => {
                                    mgr.set_health(
                                        &app,
                                        &entry.id,
                                        ServerHealth::TlsMismatch,
                                        Some(format!(
                                            "TLS certificate fingerprint changed (pinned {expected}, server presented {actual})"
                                        )),
                                        None,
                                    )
                                    .await;
                                    break;
                                }
                                Err(err) => {
                                    mgr.set_health(
                                        &app,
                                        &entry.id,
                                        ServerHealth::Offline,
                                        Some(err.to_string()),
                                        None,
                                    )
                                    .await;
                                    let delay = Duration::from_secs(
                                        BACKOFF_SECS[attempt.min(BACKOFF_SECS.len() - 1)],
                                    );
                                    attempt = attempt.saturating_add(1);
                                    tokio::select! {
                                        _ = stop_rx.wait_for(|&s| s) => break,
                                        _ = tokio::time::sleep(delay) => continue,
                                    }
                                }
                            }
                        } else {
                            Some(meta)
                        }
                    }
                    Err(ClientError::Auth(msg)) => {
                        mgr.set_health(
                            &app,
                            &entry.id,
                            ServerHealth::Unauthorized,
                            Some(msg),
                            None,
                        )
                        .await;
                        break;
                    }
                    Err(ClientError::TlsPinMismatch { expected, actual }) => {
                        mgr.set_health(
                            &app,
                            &entry.id,
                            ServerHealth::TlsMismatch,
                            Some(format!(
                                "TLS certificate fingerprint changed (pinned {expected}, server presented {actual})"
                            )),
                            None,
                        )
                        .await;
                        break;
                    }
                    Err(err) => {
                        mgr.set_health(
                            &app,
                            &entry.id,
                            ServerHealth::Offline,
                            Some(err.to_string()),
                            None,
                        )
                        .await;
                        let delay =
                            Duration::from_secs(BACKOFF_SECS[attempt.min(BACKOFF_SECS.len() - 1)]);
                        attempt = attempt.saturating_add(1);
                        tokio::select! {
                            _ = stop_rx.wait_for(|&s| s) => break,
                            _ = tokio::time::sleep(delay) => continue,
                        }
                    }
                };

                if let Some(meta) = fresh_meta.as_ref() {
                    let staged = {
                        let mut reg = registry.write().await;
                        reg.stage_meta_update(&entry.id, meta.clone())
                            .ok()
                            .flatten()
                    };
                    if let Some((path, json)) = staged {
                        let _ = tokio::task::spawn_blocking(move || {
                            ServerRegistry::write_json_file(&path, &json)
                        })
                        .await;
                    }
                }

                attempt = 0;
                mgr.set_health(&app, &entry.id, ServerHealth::Online, None, fresh_meta)
                    .await;

                let app_clone = app.clone();
                let mgr_clone = Arc::clone(&mgr);
                let sid = entry.id.clone();
                let sname = entry.name.clone();
                let res = client
                    .server_events_stream(last_event_id, stop_rx.clone(), move |ev| {
                        let app_ev = app_clone.clone();
                        let mgr_ev = Arc::clone(&mgr_clone);
                        let sid_ev = sid.clone();
                        let sname_ev = sname.clone();
                        tokio::spawn(async move {
                            mgr_ev.handle_event(&app_ev, &sid_ev, &sname_ev, ev).await;
                        });
                    })
                    .await;

                if *stop_rx.borrow() {
                    break;
                }

                match res {
                    Ok(latest) => {
                        if latest.is_some() {
                            last_event_id = latest;
                        }
                    }
                    Err(ClientError::Auth(msg)) => {
                        mgr.set_health(
                            &app,
                            &entry.id,
                            ServerHealth::Unauthorized,
                            Some(msg),
                            None,
                        )
                        .await;
                        break;
                    }
                    Err(ClientError::TlsPinMismatch { expected, actual }) => {
                        mgr.set_health(
                            &app,
                            &entry.id,
                            ServerHealth::TlsMismatch,
                            Some(format!(
                                "TLS certificate fingerprint changed (pinned {expected}, server presented {actual})"
                            )),
                            None,
                        )
                        .await;
                        break;
                    }
                    Err(err) => {
                        mgr.set_health(
                            &app,
                            &entry.id,
                            ServerHealth::Offline,
                            Some(err.to_string()),
                            None,
                        )
                        .await;
                    }
                }

                let delay = Duration::from_secs(BACKOFF_SECS[attempt.min(BACKOFF_SECS.len() - 1)]);
                attempt = attempt.saturating_add(1);
                tokio::select! {
                    _ = stop_rx.wait_for(|&s| s) => break,
                    _ = tokio::time::sleep(delay) => {}
                }
            }
        });
    }

    pub async fn stop_watcher(&self, server_id: &str) {
        if let Some(tx) = self.watchers.write().await.remove(server_id) {
            let _ = tx.send(true);
        }
        self.invalidate_client(server_id).await;
    }

    async fn set_health(
        &self,
        app: &AppHandle,
        server_id: &str,
        health: ServerHealth,
        error: Option<String>,
        meta: Option<ServerMeta>,
    ) {
        let before = self
            .health
            .write()
            .await
            .insert(server_id.to_owned(), (health, error.clone()));
        if before.is_none_or(|(h, _)| h != health) {
            let name = match health {
                ServerHealth::Online => Some("online"),
                ServerHealth::Offline => Some("offline"),
                ServerHealth::Unauthorized => Some("unauthorized"),
                ServerHealth::TlsMismatch => Some("tls_pin_mismatch"),
                _ => None,
            };
            if let Some(name) = name {
                hoplet_telemetry::count("connection", name);
            }
        }
        let _ = app.emit(
            "hoplet://server-status",
            ServerStatusPayload {
                server_id: server_id.to_owned(),
                health,
                error,
                meta,
            },
        );
    }

    async fn handle_event(
        &self,
        app: &AppHandle,
        server_id: &str,
        server_name: &str,
        ev: ServerEvent,
    ) {
        // Update server health dot from event semantics.
        match ev.kind.as_str() {
            "deploy.started" => {
                self.set_health(app, server_id, ServerHealth::Deploying, None, None)
                    .await;
            }
            "deploy.finished" => {
                self.set_health(app, server_id, ServerHealth::Online, None, None)
                    .await;
            }
            "deploy.failed" | "app.crashed" | "app.down" | "disk.low" | "backup.failed" => {
                self.set_health(
                    app,
                    server_id,
                    ServerHealth::Degraded,
                    ev.detail.clone().or_else(|| Some(ev.title.clone())),
                    None,
                )
                .await;
            }
            _ => {}
        }

        // Record in per-server recent events buffer.
        {
            let mut map = self.recent_events.write().await;
            let buf = map
                .entry(server_id.to_owned())
                .or_insert_with(|| VecDeque::with_capacity(MAX_RECENT_EVENTS));
            if buf.len() >= MAX_RECENT_EVENTS {
                buf.pop_front();
            }
            buf.push_back(ev.clone());
        }

        let _ = app.emit(
            "hoplet://server-event",
            ServerEventPayload {
                server_id: server_id.to_owned(),
                server_name: server_name.to_owned(),
                event: ev.clone(),
            },
        );

        // Send native OS notification for high-signal events from ANY paired server
        // when the user has desktop notifications enabled.
        if self.notifications_enabled() && ev.kind == "plan.approval_requested" {
            let body = ev.detail.as_deref().unwrap_or(&ev.title);
            let _ = app
                .notification()
                .builder()
                .title(format!("{server_name} · {}", ev.title))
                .body(body)
                .extra("kind", "approval")
                .extra("server_id", server_id)
                .extra("plan_id", ev.plan_id.as_deref().unwrap_or_default())
                .show();
        }

        if self.notifications_enabled()
            && matches!(
                ev.kind.as_str(),
                "deploy.finished" | "deploy.failed" | "app.crashed" | "app.down" | "disk.low"
            )
        {
            let body = ev.detail.as_deref().unwrap_or(&ev.title);
            let _ = app
                .notification()
                .builder()
                .title(format!("{server_name} · {}", ev.title))
                .body(body)
                .show();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{BackupReminder, CachedServerSnapshot};

    fn sample_entry(id: &str) -> ServerEntry {
        ServerEntry {
            id: id.to_owned(),
            name: "Test".to_owned(),
            url: "https://hoplet.example.com".to_owned(),
            accent: "emerald".to_owned(),
            pinned_tls_sha256: None,
            user_email: None,
            org_name: None,
            meta: None,
            cache: CachedServerSnapshot::default(),
            backup_reminder: BackupReminder::default(),
            created_at: "2026-01-01T00:00:00Z".to_owned(),
        }
    }

    fn sample_client(token: &str) -> Client {
        Client::build(ClientOptions {
            base_url: "https://hoplet.example.com".to_owned(),
            token: Some(token.to_owned()),
            pinned_tls_sha256: None,
            user_agent: "hoplet-desktop-test/0.0.1".into(),
            verbose: false,
            warn_skew: false,
            extra_headers: Vec::new(),
        })
        .unwrap()
    }

    #[test]
    fn client_cache_rejects_stale_insert_after_invalidation() {
        let mut cache = ClientCache::default();
        let entry = sample_entry("srv1");
        let stale_gen = cache.generation("srv1");

        // Simulates reauth or remove racing with an in-flight build_client call.
        cache.invalidate("srv1");
        assert!(!cache.insert_if_current(&entry, stale_gen, sample_client("old_token")));
        assert!(cache.get_matching(&entry).is_none());

        // A build started after invalidation succeeds and caches cleanly.
        let current_gen = cache.generation("srv1");
        assert!(cache.insert_if_current(&entry, current_gen, sample_client("new_token")));
        assert_eq!(cache.get_matching(&entry).unwrap().token(), "new_token");
    }

    #[test]
    fn health_for_client_error_maps_keychain_states_to_unauthorized() {
        assert_eq!(
            health_for_client_error("device token missing from OS keychain; re-pair this server"),
            ServerHealth::Unauthorized
        );
        assert_eq!(
            health_for_client_error(
                "OS keychain unavailable: no service; re-authenticate for a session-only token"
            ),
            ServerHealth::Unauthorized
        );
        assert_eq!(
            health_for_client_error("server credentials changed; retry request"),
            ServerHealth::Offline
        );
    }
}
