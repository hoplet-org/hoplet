//! Tauri IPC command boundary for Hoplet Desktop (§5.1).
//!
//! The React webview NEVER performs direct HTTP requests or touches bearer tokens.
//! Every command validates inputs, delegates to `hoplet-client` or native Rust
//! subsystems (keychain, log ring buffer, `.env` diff, local Git, terminal WS),
//! and returns lean, typed DTOs.

use std::sync::Arc;
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use hoplet_api::{
    AddDomainRequest, AddMemberRequest, AdoptExecuteRequest, AdoptExecuteResult, AdoptPreview,
    AdoptPreviewRequest, AlertChannel, AlertTestResult, ApiToken, App, AppWebhook, AuditPage,
    AuditQuery, Backup, BudgetReport, ChangePasswordRequest, ComposeFileView, ComposeServiceStatus,
    CreateAlertChannelRequest, CreateApiTokenRequest, CreateAppRequest, CreateDatabaseRequest,
    CreatePairingRequest, CreatePreviewRequest, CreateProjectRequest, CreatedAlertChannel,
    CreatedApiToken, Database, DatabaseCredentials, DatabaseEngineInfo, Deployment, DetectReport,
    DeviceLoginRequest, DiscoveredContainer, Domain, DriftReport, EnvVar, ExchangePairingRequest,
    GithubBranch, GithubRepo, GithubStatus, LogLine, McpConnection, McpPolicySetting, Me, Member,
    MemberWithPassword, MetricRange, MetricSeries, NetworkInfo, Organization, PairingCode,
    PasswordConfirm, PreviewInfo, Project, ProjectSecretMeta, RecoveryCodes, RemoteMcpStatus,
    RevealedEnvVar, RevealedSecret, Role, ServerEvent, ServerMeta, SessionInfo, SetEnvVarRequest,
    SetupRequest, SetupStatus, SnapshotExportRequest, SnapshotInspectResult,
    SnapshotRestoreOptions, SnapshotRestoreReport, SpecApplyRequest, SpecApplyResult, SpecChange,
    SpecConflict, SpecHead, SpecMergeRequest, SpecMergeResponse, SpecPlan, SpecPlanRequest,
    SpecRevisionDetail, SpecRevisionSummary, SystemInfo, TotpCode, TotpDisable, TotpEnrollment,
    TotpStatus, UpdateAlertChannelRequest, UpdateAppRequest, UpdateMemberRequest,
    UpdateOrganizationRequest, UpdateProfileRequest, UpdateProjectRequest, UploadImageRequest,
    User,
};
use hoplet_client::{AppLogQuery, Client, ClientError, ClientOptions, MIN_API_VERSION, TlsProbe};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State, ipc::Channel};

use crate::connection::ConnectionManager;
use crate::env_diff::{EnvDiffItem, EnvDiffPreview, diff_env, to_bulk_request};
use crate::github_oauth::{GithubConnectController, run_github_connect};
use crate::keychain::TokenStore;
use crate::local_git::{
    DiscoveredRepo, LocalBuildDeployResult, LocalBuildEnv, LocalBuildProgress, LocalGitDiff,
    LocalGitStatus, build_and_deploy_git_local, build_and_deploy_local, default_scan_roots,
    deploy_local_binary, deploy_local_checkout, detect_local_build_env, discover_repos,
    inspect_repo, inspect_repo_diff,
};
use crate::log_engine::{
    FRAME_FLUSH_INTERVAL, LogBufferStats, LogChannelFrame, LogEngine, LogQueryResult,
    MAX_LINES_PER_BATCH,
};
use crate::registry::{
    BackupReminder, CachedServerSnapshot, ServerEntry, ServerHealth, ServerRegistry,
};
use crate::spec_sync::{
    HopletTomlWatcher, LocalHopletTomlPatchResult, LocalHopletTomlState, detect_folder,
    patch_local_toml, read_local_toml, write_local_toml,
};
use crate::terminal::{TerminalFrame, TerminalManager};
use tokio::sync::RwLock;

pub struct DesktopState {
    pub started_at: Instant,
    pub registry: Arc<RwLock<ServerRegistry>>,
    pub registry_recovery_notice: Option<String>,
    pub tokens: Arc<TokenStore>,
    pub connections: Arc<ConnectionManager>,
    pub logs: Arc<LogEngine>,
    pub terminals: Arc<TerminalManager>,
    pub github_connect: Arc<GithubConnectController>,
    pub hoplet_toml_watcher: HopletTomlWatcher,
    pub local_builds:
        Arc<tokio::sync::Mutex<std::collections::HashMap<String, tokio::task::AbortHandle>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerView {
    pub id: String,
    pub name: String,
    pub url: String,
    pub accent: String,
    pub pinned_tls_sha256: Option<String>,
    pub user_email: Option<String>,
    pub org_name: Option<String>,
    pub meta: Option<ServerMeta>,
    pub health: ServerHealth,
    pub health_error: Option<String>,
    pub cache: CachedServerSnapshot,
    pub backup_reminder: BackupReminder,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadedFile {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotExportResult {
    pub path: String,
    pub bytes: u64,
    pub encrypted: bool,
    pub reminder: BackupReminder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServersStatePayload {
    pub active_server_id: Option<String>,
    pub servers: Vec<ServerView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeServerResult {
    pub normalized_url: String,
    pub tls: TlsProbe,
    pub meta: Option<ServerMeta>,
    pub setup: Option<SetupStatus>,
    pub needs_tls_pin_confirmation: bool,
    pub api_compatible: bool,
    pub compatibility_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerSnapshot {
    pub server_id: String,
    pub from_cache: bool,
    pub system: Option<SystemInfo>,
    pub projects: Vec<Project>,
    pub apps: Vec<App>,
    pub databases: Vec<Database>,
    pub recent_events: Vec<ServerEvent>,
    pub meta: Option<ServerMeta>,
    pub fetch_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppDetailSnapshot {
    pub app: App,
    pub deployments: Vec<Deployment>,
    pub env: Vec<EnvVar>,
    pub domains: Vec<Domain>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerfDiagnostics {
    pub uptime_ms: u64,
    pub server_count: usize,
    pub log_buffers: Vec<LogBufferStats>,
    pub client_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliInfo {
    pub installed: bool,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub config_path: String,
    pub config_exists: bool,
    pub active_context: Option<String>,
    pub contexts_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopAppInfo {
    pub app_version: String,
    pub client_version: String,
    pub os: String,
    pub arch: String,
    pub registry_path: String,
    pub token_storage_backend: String,
    pub session_token_count: usize,
    pub legacy_token_file_path: Option<String>,
    pub registry_recovery_notice: Option<String>,
    pub repository_url: String,
    pub cli: CliInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SectionResult {
    Ok,
    Forbidden { message: String },
    Error { message: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SettingsSectionStatuses {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<SectionResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<SectionResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<SectionResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<SectionResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alerts: Option<SectionResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<SectionResult>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ServerSettingsSnapshot {
    pub me: Option<Me>,
    pub network: Option<NetworkInfo>,
    pub devices: Vec<ApiToken>,
    pub tokens: Vec<ApiToken>,
    pub members: Vec<Member>,
    pub alerts: Vec<AlertChannel>,
    pub github: Option<GithubStatus>,
    #[serde(default)]
    pub sections: SettingsSectionStatuses,
}

fn classify_section<T>(res: Result<T, ClientError>) -> (Option<T>, SectionResult) {
    match res {
        Ok(val) => (Some(val), SectionResult::Ok),
        Err(ClientError::Auth(message)) => (None, SectionResult::Forbidden { message }),
        Err(err) => (
            None,
            SectionResult::Error {
                message: err.to_string(),
            },
        ),
    }
}

fn admin_forbidden_status() -> SectionResult {
    SectionResult::Forbidden {
        message: "Requires Admin or Owner role.".into(),
    }
}

fn default_device_name() -> String {
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "desktop".into());
    format!("{host} · Hoplet Desktop")
}

fn normalize_server_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Enter a server URL (e.g. https://hoplet.example.com)".into());
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else if trimmed.starts_with("127.0.0.1") || trimmed.starts_with("localhost") {
        format!("http://{trimmed}")
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&with_scheme).map_err(|e| format!("Invalid URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only http:// and https:// URLs are supported".into());
    }
    Ok(parsed.as_str().trim_end_matches('/').to_owned())
}

fn pick_accent(index: usize) -> &'static str {
    const PALETTE: &[&str] = &[
        "emerald", "sky", "violet", "amber", "rose", "cyan", "indigo", "teal",
    ];
    PALETTE[index % PALETTE.len()]
}

async fn client_for_server(
    state: &DesktopState,
    server_id: &str,
) -> Result<(ServerEntry, Client), String> {
    let entry = state
        .registry
        .read()
        .await
        .get(server_id)
        .cloned()
        .ok_or_else(|| "Server not found".to_string())?;
    let client = state.connections.get_client(&entry, &state.tokens).await?;
    Ok((entry, client))
}

// ------------------------------------------------------------ server registry

#[tauri::command]
pub async fn list_servers(state: State<'_, DesktopState>) -> Result<ServersStatePayload, String> {
    let reg = state.registry.read().await;
    let health = state.connections.health_map().await;
    let servers = reg
        .list()
        .iter()
        .map(|s| {
            let (h, err) = health
                .get(&s.id)
                .cloned()
                .unwrap_or((ServerHealth::Connecting, None));
            ServerView {
                id: s.id.clone(),
                name: s.name.clone(),
                url: s.url.clone(),
                accent: s.accent.clone(),
                pinned_tls_sha256: s.pinned_tls_sha256.clone(),
                user_email: s.user_email.clone(),
                org_name: s.org_name.clone(),
                meta: s.meta.clone(),
                health: h,
                health_error: err,
                cache: s.cache.clone(),
                backup_reminder: s.backup_reminder.clone(),
                created_at: s.created_at.clone(),
            }
        })
        .collect();
    Ok(ServersStatePayload {
        active_server_id: reg.active_id().map(str::to_owned),
        servers,
    })
}

/// Probes a server's TLS certificate, `/api/v1/meta`, and `/api/v1/setup` before pairing.
#[tauri::command]
pub async fn probe_server(
    url: String,
    accept_fingerprint: Option<String>,
) -> Result<ProbeServerResult, String> {
    let normalized_url = normalize_server_url(&url)?;
    let tls = hoplet_client::probe_tls(&normalized_url)
        .await
        .map_err(|e| e.to_string())?;

    let needs_pin = tls.is_https && !tls.trusted_by_roots;
    let pin_to_use = if needs_pin {
        match accept_fingerprint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(fp) => Some(fp.to_owned()),
            None => {
                // Return early so the user explicitly confirms the SHA-256 fingerprint (TOFU).
                return Ok(ProbeServerResult {
                    normalized_url,
                    tls,
                    meta: None,
                    setup: None,
                    needs_tls_pin_confirmation: true,
                    api_compatible: true,
                    compatibility_note: None,
                });
            }
        }
    } else {
        None
    };

    let client = Client::build(ClientOptions {
        base_url: normalized_url.clone(),
        token: None,
        pinned_tls_sha256: pin_to_use,
        user_agent: concat!("hoplet-desktop/", env!("CARGO_PKG_VERSION")).into(),
        verbose: false,
        warn_skew: false,
        extra_headers: Vec::new(),
    })
    .map_err(|e| e.to_string())?;

    let meta_res = client.meta().await;
    let setup_res = client.setup_status().await;

    let (meta, setup) = match (meta_res, setup_res) {
        (Ok(m), Ok(s)) => (Some(m), Some(s)),
        (Ok(m), Err(ClientError::NotFound(_))) => (Some(m), None),
        (Ok(_), Err(err)) => return Err(err.to_string()),
        (Err(ClientError::NotFound(_)), Ok(s)) => (None, Some(s)),
        (Err(ClientError::NotFound(_)), Err(err)) => {
            return Err(format!(
                "Could not verify a Hoplet server at {normalized_url}: {err}"
            ));
        }
        (Err(err), _) => return Err(err.to_string()),
    };

    let (api_compatible, compatibility_note) = match &meta {
        Some(m) if m.api_version < MIN_API_VERSION => (
            false,
            Some(format!(
                "Server API v{} is older than the minimum supported API v{MIN_API_VERSION}. Upgrade Hoplet on this server.",
                m.api_version
            )),
        ),
        None => (
            true,
            Some("Server did not expose /api/v1/meta (older Hoplet version). Some desktop features may be unavailable.".into()),
        ),
        _ => (true, None),
    };

    Ok(ProbeServerResult {
        normalized_url,
        tls,
        meta,
        setup,
        needs_tls_pin_confirmation: false,
        api_compatible,
        compatibility_note,
    })
}

/// Initializes a brand-new (or headless) Hoplet server and pairs this desktop app automatically.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn init_server_setup(
    app: AppHandle,
    state: State<'_, DesktopState>,
    url: String,
    pinned_tls_sha256: Option<String>,
    server_name: Option<String>,
    setup_token: String,
    org_name: String,
    name: String,
    email: String,
    password: String,
) -> Result<ServerView, String> {
    let normalized_url = normalize_server_url(&url)?;
    let client = Client::build(ClientOptions {
        base_url: normalized_url.clone(),
        token: None,
        pinned_tls_sha256: pinned_tls_sha256.clone(),
        user_agent: concat!("hoplet-desktop/", env!("CARGO_PKG_VERSION")).into(),
        verbose: false,
        warn_skew: false,
        extra_headers: Vec::new(),
    })
    .map_err(|e| e.to_string())?;

    client
        .complete_setup(&SetupRequest {
            token: setup_token.trim().to_owned(),
            name: name.trim().to_owned(),
            email: email.trim().to_owned(),
            password: password.clone(),
            org_name: org_name.trim().to_owned(),
        })
        .await
        .map_err(|e| e.to_string())?;

    let paired = client
        .device_login(&DeviceLoginRequest {
            email: email.trim().to_owned(),
            password,
            code: None,
            challenge_token: None,
            new_password: None,
            device_name: default_device_name(),
        })
        .await
        .map_err(|e| {
            format!(
                "SETUP_COMPLETE_LOGIN_FAILED: Server initialized as {}, but automatic sign-in failed ({e}). Sign in with your email and password below.",
                email.trim()
            )
        })?;

    finish_add_server(
        app,
        &state,
        normalized_url,
        pinned_tls_sha256,
        server_name,
        paired,
        None,
    )
    .await
}

/// Exchanges a one-time pairing code (`hoplet devices pair`) for a device token and saves the server.
#[tauri::command]
pub async fn pair_server(
    app: AppHandle,
    state: State<'_, DesktopState>,
    url: String,
    code: String,
    server_name: Option<String>,
    pinned_tls_sha256: Option<String>,
    replace_server_id: Option<String>,
) -> Result<ServerView, String> {
    let normalized_url = normalize_server_url(&url)?;
    let client = Client::build(ClientOptions {
        base_url: normalized_url.clone(),
        token: None,
        pinned_tls_sha256: pinned_tls_sha256.clone(),
        user_agent: concat!("hoplet-desktop/", env!("CARGO_PKG_VERSION")).into(),
        verbose: false,
        warn_skew: false,
        extra_headers: Vec::new(),
    })
    .map_err(|e| e.to_string())?;

    let paired = client
        .exchange_pairing(&ExchangePairingRequest {
            code: code.trim().to_owned(),
            device_name: default_device_name(),
        })
        .await
        .map_err(|e| e.to_string())?;

    finish_add_server(
        app,
        &state,
        normalized_url,
        pinned_tls_sha256,
        server_name,
        paired,
        replace_server_id,
    )
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeviceLoginResult {
    Paired {
        server: ServerView,
    },
    SecondFactorRequired {
        challenge_token: Option<String>,
        message: String,
    },
    ChallengeExpired {
        message: String,
    },
    PasswordChangeRequired {
        message: String,
    },
}

/// Password (+ optional TOTP / temporary password replacement) sign-in that mints
/// a device token for Hoplet Desktop.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn login_server(
    app: AppHandle,
    state: State<'_, DesktopState>,
    url: String,
    email: String,
    password: String,
    totp_code: Option<String>,
    challenge_token: Option<String>,
    new_password: Option<String>,
    server_name: Option<String>,
    pinned_tls_sha256: Option<String>,
    replace_server_id: Option<String>,
) -> Result<DeviceLoginResult, String> {
    let normalized_url = normalize_server_url(&url)?;
    let client = Client::build(ClientOptions {
        base_url: normalized_url.clone(),
        token: None,
        pinned_tls_sha256: pinned_tls_sha256.clone(),
        user_agent: concat!("hoplet-desktop/", env!("CARGO_PKG_VERSION")).into(),
        verbose: false,
        warn_skew: false,
        extra_headers: Vec::new(),
    })
    .map_err(|e| e.to_string())?;

    match client
        .device_login(&DeviceLoginRequest {
            email: email.trim().to_owned(),
            password,
            code: totp_code.filter(|c| !c.trim().is_empty()),
            challenge_token: challenge_token.filter(|c| !c.trim().is_empty()),
            new_password: new_password.filter(|p| !p.is_empty()),
            device_name: default_device_name(),
        })
        .await
    {
        Ok(paired) => {
            let server = finish_add_server(
                app,
                &state,
                normalized_url,
                pinned_tls_sha256,
                server_name,
                paired,
                replace_server_id,
            )
            .await?;
            Ok(DeviceLoginResult::Paired { server })
        }
        Err(ClientError::SecondFactorRequired {
            message,
            challenge_token,
        }) => Ok(DeviceLoginResult::SecondFactorRequired {
            challenge_token,
            message,
        }),
        Err(ClientError::ChallengeExpired(message)) => {
            Ok(DeviceLoginResult::ChallengeExpired { message })
        }
        Err(ClientError::PasswordChangeRequired(message)) => {
            Ok(DeviceLoginResult::PasswordChangeRequired { message })
        }
        Err(err) => Err(err.to_string()),
    }
}

async fn finish_add_server(
    app: AppHandle,
    state: &DesktopState,
    normalized_url: String,
    pinned_tls_sha256: Option<String>,
    server_name: Option<String>,
    paired: hoplet_api::PairedDevice,
    replace_server_id: Option<String>,
) -> Result<ServerView, String> {
    let entry = if let Some(existing_id) = replace_server_id.filter(|s| !s.trim().is_empty()) {
        if state.registry.read().await.get(&existing_id).is_none() {
            return Err("Server not found".to_string());
        }
        state
            .tokens
            .set(&existing_id, &paired.secret)
            .map_err(|e| format!("saving device token: {e}"))?;
        state.connections.invalidate_client(&existing_id).await;
        let updated = state
            .registry
            .write()
            .await
            .reauth_server(
                &existing_id,
                pinned_tls_sha256,
                Some(paired.user.email),
                Some(paired.org.name),
            )
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Server not found".to_string())?;
        updated
    } else {
        let id = uuid::Uuid::now_v7().to_string();
        state
            .tokens
            .set(&id, &paired.secret)
            .map_err(|e| format!("saving device token: {e}"))?;

        let display_name = server_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if !paired.org.name.is_empty() {
                    paired.org.name.clone()
                } else {
                    url::Url::parse(&normalized_url)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .unwrap_or_else(|| "Hoplet Server".into())
                }
            });

        let count = state.registry.read().await.list().len();
        let accent = if !paired.org.accent_color.is_empty() {
            paired.org.accent_color.clone()
        } else {
            pick_accent(count).to_owned()
        };

        let entry = ServerEntry {
            id: id.clone(),
            name: display_name,
            url: normalized_url,
            accent,
            pinned_tls_sha256,
            user_email: Some(paired.user.email),
            org_name: Some(paired.org.name),
            meta: None,
            cache: CachedServerSnapshot::default(),
            backup_reminder: BackupReminder::default(),
            created_at: hoplet_api::timestamp(time::OffsetDateTime::now_utc()),
        };

        if let Err(err) = state.registry.write().await.add(entry.clone()) {
            let _ = state.tokens.delete(&id);
            return Err(err.to_string());
        }
        entry
    };

    // Start (or restart) the persistent lightweight /api/v1/events watcher for this server.
    state
        .connections
        .ensure_watcher(
            app,
            entry.clone(),
            Arc::clone(&state.tokens),
            Arc::clone(&state.registry),
        )
        .await;

    Ok(ServerView {
        id: entry.id,
        name: entry.name,
        url: entry.url,
        accent: entry.accent,
        pinned_tls_sha256: entry.pinned_tls_sha256,
        user_email: entry.user_email,
        org_name: entry.org_name,
        meta: entry.meta,
        health: ServerHealth::Connecting,
        health_error: None,
        cache: entry.cache,
        backup_reminder: entry.backup_reminder,
        created_at: entry.created_at,
    })
}

/// Switches the active server: stops view-level streams for the old server,
/// keeps its cache intact, and persists `active_server_id` off the write lock (< 10ms).
#[tauri::command]
pub async fn select_server(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<bool, String> {
    state.logs.stop_all();
    state.terminals.close_all().await;
    let staged = {
        let mut reg = state.registry.write().await;
        reg.stage_set_active(&server_id)
            .map_err(|e| e.to_string())?
    };
    let Some((path, json)) = staged else {
        return Ok(false);
    };
    tokio::task::spawn_blocking(move || {
        let _ = ServerRegistry::write_json_file(&path, &json);
    });
    Ok(true)
}

#[tauri::command]
pub async fn remove_server(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<bool, String> {
    // Best-effort revoke the paired device token on the server before deleting it locally
    // so removing a server never leaves orphaned never-expiring credentials behind.
    if let Ok((_, client)) = client_for_server(&state, &server_id).await {
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            client.revoke_current_token(),
        )
        .await;
    }
    state.connections.stop_watcher(&server_id).await;
    state.logs.stop_all();
    state.terminals.close_all().await;
    if let Err(err) = state.tokens.delete(&server_id) {
        tracing::warn!(
            server_id = %server_id,
            error = %err,
            "removed server from registry, but failed to delete its OS keychain token"
        );
    }
    state
        .registry
        .write()
        .await
        .remove(&server_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reorder_servers(
    state: State<'_, DesktopState>,
    ordered_ids: Vec<String>,
) -> Result<(), String> {
    state
        .registry
        .write()
        .await
        .reorder(&ordered_ids)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_server(
    state: State<'_, DesktopState>,
    server_id: String,
    name: Option<String>,
    accent: Option<String>,
) -> Result<ServerView, String> {
    let updated = state
        .registry
        .write()
        .await
        .update_server(&server_id, name, accent)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Server not found".to_string())?;
    let health_map = state.connections.health_map().await;
    let (health, health_error) = health_map
        .get(&updated.id)
        .cloned()
        .unwrap_or((ServerHealth::Connecting, None));
    Ok(ServerView {
        id: updated.id,
        name: updated.name,
        url: updated.url,
        accent: updated.accent,
        pinned_tls_sha256: updated.pinned_tls_sha256,
        user_email: updated.user_email,
        org_name: updated.org_name,
        meta: updated.meta,
        health,
        health_error,
        cache: updated.cache,
        backup_reminder: updated.backup_reminder,
        created_at: updated.created_at,
    })
}

/// Updates (or clears) a server's pinned TLS SHA-256 certificate fingerprint in-place
/// and immediately reconnects the watcher with the updated trust pin.
#[tauri::command]
pub async fn update_server_tls_pin(
    app: AppHandle,
    state: State<'_, DesktopState>,
    server_id: String,
    pinned_tls_sha256: Option<String>,
) -> Result<ServerView, String> {
    let updated = state
        .registry
        .write()
        .await
        .update_tls_pin(&server_id, pinned_tls_sha256)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Server not found".to_string())?;
    state.connections.invalidate_client(&server_id).await;
    state
        .connections
        .ensure_watcher(
            app,
            updated.clone(),
            Arc::clone(&state.tokens),
            Arc::clone(&state.registry),
        )
        .await;
    Ok(ServerView {
        id: updated.id,
        name: updated.name,
        url: updated.url,
        accent: updated.accent,
        pinned_tls_sha256: updated.pinned_tls_sha256,
        user_email: updated.user_email,
        org_name: updated.org_name,
        meta: updated.meta,
        health: ServerHealth::Connecting,
        health_error: None,
        cache: updated.cache,
        backup_reminder: updated.backup_reminder,
        created_at: updated.created_at,
    })
}

/// Immediately restarts the SSE event watcher and resets the cached HTTP client
/// for a server (useful after recovering from network loss or token rotation).
#[tauri::command]
pub async fn reconnect_server(
    app: AppHandle,
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<(), String> {
    let entry = state
        .registry
        .read()
        .await
        .get(&server_id)
        .cloned()
        .ok_or_else(|| "Server not found".to_string())?;
    state
        .connections
        .ensure_watcher(
            app,
            entry,
            Arc::clone(&state.tokens),
            Arc::clone(&state.registry),
        )
        .await;
    Ok(())
}

/// Syncs the user's desktop notification toggle into the native Rust core so
/// muting notifications suppresses OS notifications too.
#[tauri::command]
pub fn set_notifications_enabled(state: State<'_, DesktopState>, enabled: bool) {
    state.connections.set_notifications_enabled(enabled);
}

// ------------------------------------------------------------ workspace data

/// Fetches live overview data in parallel; falls back cleanly to the cached
/// read-only snapshot if the server is currently offline (§5.4).
#[tauri::command]
pub async fn get_server_snapshot(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<ServerSnapshot, String> {
    let started = Instant::now();
    let recent_events = state.connections.recent_events_for(&server_id).await;
    let (entry, client) = client_for_server(&state, &server_id).await?;

    let need_meta = entry.meta.is_none();
    let (sys_res, proj_res, apps_res, dbs_res, meta_res) = tokio::join!(
        client.system(),
        client.list_projects(),
        client.list_apps(None),
        client.list_databases(),
        async {
            if need_meta {
                client.meta().await.ok()
            } else {
                None
            }
        },
    );

    if let (Ok(sys), Ok(projects), Ok(apps), Ok(databases)) = (sys_res, proj_res, apps_res, dbs_res)
    {
        let meta = meta_res.or_else(|| entry.meta.clone());
        let cache = CachedServerSnapshot {
            system: Some(sys.clone()),
            projects: projects.clone(),
            apps: apps.clone(),
            databases: databases.clone(),
            cached_at: Some(hoplet_api::timestamp(time::OffsetDateTime::now_utc())),
        };
        let staged = {
            let mut reg = state.registry.write().await;
            reg.stage_snapshot_update(&server_id, cache, meta.clone())
                .ok()
                .flatten()
        };
        if let Some((path, json)) = staged {
            tokio::task::spawn_blocking(move || {
                let _ = ServerRegistry::write_json_file(&path, &json);
            });
        }
        return Ok(ServerSnapshot {
            server_id,
            from_cache: false,
            system: Some(sys),
            projects,
            apps,
            databases,
            recent_events,
            meta,
            fetch_ms: started.elapsed().as_millis() as u64,
        });
    }

    // Offline fallback: return cached snapshot read-only.
    Ok(ServerSnapshot {
        server_id,
        from_cache: true,
        system: entry.cache.system,
        projects: entry.cache.projects,
        apps: entry.cache.apps,
        databases: entry.cache.databases,
        recent_events,
        meta: entry.meta,
        fetch_ms: started.elapsed().as_millis() as u64,
    })
}

#[tauri::command]
pub async fn get_app_detail(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<AppDetailSnapshot, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let (app, deployments, env, domains) = tokio::try_join!(
        client.get_app(&app_id),
        client.list_deployments(&app_id),
        client.list_env(&app_id),
        client.list_domains(&app_id),
    )
    .map_err(|e| e.to_string())?;
    Ok(AppDetailSnapshot {
        app,
        deployments,
        env,
        domains,
    })
}

#[tauri::command]
pub async fn create_project(
    state: State<'_, DesktopState>,
    server_id: String,
    name: String,
    description: Option<String>,
) -> Result<Project, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .create_project(&CreateProjectRequest {
            name,
            description: description.unwrap_or_default(),
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_project(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    name: Option<String>,
    description: Option<String>,
) -> Result<Project, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .update_project(&project_id, &UpdateProjectRequest { name, description })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_project(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    databases_action: Option<String>,
    target_project_id: Option<String>,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_project(
            &project_id,
            databases_action.as_deref().or(Some("delete")),
            target_project_id.as_deref(),
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_app(
    state: State<'_, DesktopState>,
    server_id: String,
    req: CreateAppRequest,
) -> Result<App, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.create_app(&req).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_app(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    req: UpdateAppRequest,
) -> Result<App, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .update_app(&app_id, &req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_app(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.delete_app(&app_id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn app_action(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    action: String,
) -> Result<serde_json::Value, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    match action.as_str() {
        "deploy" => {
            let d = client
                .deploy_app(&app_id)
                .await
                .map_err(|e| e.to_string())?;
            serde_json::to_value(d).map_err(|e| e.to_string())
        }
        "start" => {
            let d = client.start_app(&app_id).await.map_err(|e| e.to_string())?;
            serde_json::to_value(d).map_err(|e| e.to_string())
        }
        "restart" => {
            let d = client
                .restart_app(&app_id)
                .await
                .map_err(|e| e.to_string())?;
            serde_json::to_value(d).map_err(|e| e.to_string())
        }
        "stop" => {
            let a = client.stop_app(&app_id).await.map_err(|e| e.to_string())?;
            serde_json::to_value(a).map_err(|e| e.to_string())
        }
        other => Err(format!("unknown app action: {other}")),
    }
}

#[tauri::command]
pub async fn rollback_deployment(
    state: State<'_, DesktopState>,
    server_id: String,
    deployment_id: String,
) -> Result<Deployment, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .rollback_deployment(&deployment_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cancel_deployment(
    state: State<'_, DesktopState>,
    server_id: String,
    deployment_id: String,
) -> Result<Deployment, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .cancel_deployment(&deployment_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_domain(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    req: AddDomainRequest,
) -> Result<Domain, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .add_domain(&app_id, &req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_domain(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    domain_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_domain(&app_id, &domain_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_compose_services(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<Vec<ComposeServiceStatus>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_compose_services(&app_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn compose_service_action(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    service: String,
    action: String,
) -> Result<Vec<ComposeServiceStatus>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .compose_service_action(&app_id, &service, &action)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_compose_file(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<ComposeFileView, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .get_compose_file(&app_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_database_engines(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<DatabaseEngineInfo>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_database_engines()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_database(
    state: State<'_, DesktopState>,
    server_id: String,
    req: CreateDatabaseRequest,
) -> Result<Database, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .create_database(&req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_database(
    state: State<'_, DesktopState>,
    server_id: String,
    db_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_database(&db_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn database_action(
    state: State<'_, DesktopState>,
    server_id: String,
    db_id: String,
    action: String,
) -> Result<Database, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    match action.as_str() {
        "start" => client
            .start_database(&db_id)
            .await
            .map_err(|e| e.to_string()),
        "stop" => client
            .stop_database(&db_id)
            .await
            .map_err(|e| e.to_string()),
        other => Err(format!("unknown database action: {other}")),
    }
}

#[tauri::command]
pub async fn reveal_database(
    state: State<'_, DesktopState>,
    server_id: String,
    db_id: String,
) -> Result<DatabaseCredentials, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .reveal_database(&db_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_backups(
    state: State<'_, DesktopState>,
    server_id: String,
    db_id: String,
) -> Result<Vec<Backup>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.list_backups(&db_id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_backup(
    state: State<'_, DesktopState>,
    server_id: String,
    db_id: String,
) -> Result<Backup, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .create_backup(&db_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn restore_backup(
    state: State<'_, DesktopState>,
    server_id: String,
    backup_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .restore_backup(&backup_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_backup(
    state: State<'_, DesktopState>,
    server_id: String,
    backup_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_backup(&backup_id)
        .await
        .map_err(|e| e.to_string())
}

// ------------------------------------------------------------ backup storage

#[tauri::command]
pub async fn backup_storage(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<hoplet_api::BackupStorageStatus, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.backup_storage().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn connect_backup_storage(
    state: State<'_, DesktopState>,
    server_id: String,
    request: hoplet_api::ConnectBackupStorageRequest,
) -> Result<hoplet_api::ConnectedBackupStorage, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .connect_backup_storage(&request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_backup_storage(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<hoplet_api::BackupStorageCheck, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .check_backup_storage()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reveal_backup_recovery_key(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<String, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .reveal_backup_recovery_key()
        .await
        .map(|k| k.recovery_key)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn disconnect_backup_storage(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .disconnect_backup_storage()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_offsite_copies(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<hoplet_api::OffsiteCopy>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_offsite_copies()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_offsite_copy(
    state: State<'_, DesktopState>,
    server_id: String,
    key: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_offsite_copy(&key)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_backup(
    state: State<'_, DesktopState>,
    server_id: String,
    db_id: String,
    key: String,
) -> Result<Backup, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .import_backup(&db_id, &key)
        .await
        .map_err(|e| e.to_string())
}

// -------------------------------------------------- full server settings CRUD

#[tauri::command]
pub async fn get_server_settings(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<ServerSettingsSnapshot, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    // `client.me()` succeeds for every valid authenticated caller (including Viewer).
    // Surfacing its error prevents SettingsView from rendering empty placeholder lists
    // when the device token was revoked, the server is offline, or TLS pin failed.
    let me = client.me().await.map_err(|e| e.to_string())?;
    let is_admin = matches!(me.role, Role::Admin | Role::Owner);

    let (network_res, devices_res, tokens_res, github_res, members_res, alerts_res) = tokio::join!(
        client.network(),
        client.list_devices(),
        client.list_tokens(),
        client.github_status(),
        async {
            if is_admin {
                Some(client.list_members().await)
            } else {
                None
            }
        },
        async {
            if is_admin {
                Some(client.list_alert_channels().await)
            } else {
                None
            }
        },
    );

    let (network, network_status) = classify_section(network_res);
    let (devices, devices_status) = classify_section(devices_res);
    let (tokens, tokens_status) = classify_section(tokens_res);
    let (github, github_status) = classify_section(github_res);
    let (members, members_status) = match members_res {
        Some(res) => classify_section(res),
        None => (None, admin_forbidden_status()),
    };
    let (alerts, alerts_status) = match alerts_res {
        Some(res) => classify_section(res),
        None => (None, admin_forbidden_status()),
    };
    Ok(ServerSettingsSnapshot {
        me: Some(me),
        network,
        devices: devices.unwrap_or_default(),
        tokens: tokens.unwrap_or_default(),
        members: members.unwrap_or_default(),
        alerts: alerts.unwrap_or_default(),
        github,
        sections: SettingsSectionStatuses {
            network: Some(network_status),
            devices: Some(devices_status),
            tokens: Some(tokens_status),
            members: Some(members_status),
            alerts: Some(alerts_status),
            github: Some(github_status),
        },
    })
}

#[tauri::command]
pub async fn query_audit(
    state: State<'_, DesktopState>,
    server_id: String,
    query: Option<AuditQuery>,
) -> Result<AuditPage, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .query_audit(&query.unwrap_or_default())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_organization(
    state: State<'_, DesktopState>,
    server_id: String,
    req: UpdateOrganizationRequest,
) -> Result<Organization, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .update_organization(&req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_member(
    state: State<'_, DesktopState>,
    server_id: String,
    req: AddMemberRequest,
) -> Result<MemberWithPassword, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.add_member(&req).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_member(
    state: State<'_, DesktopState>,
    server_id: String,
    user_id: String,
    req: UpdateMemberRequest,
) -> Result<Member, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .update_member(&user_id, &req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remove_member(
    state: State<'_, DesktopState>,
    server_id: String,
    user_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .remove_member(&user_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reset_member_password(
    state: State<'_, DesktopState>,
    server_id: String,
    user_id: String,
) -> Result<MemberWithPassword, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .reset_member_password(&user_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_alert_channel(
    state: State<'_, DesktopState>,
    server_id: String,
    req: CreateAlertChannelRequest,
) -> Result<CreatedAlertChannel, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .create_alert_channel(&req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_alert_channel(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
    req: UpdateAlertChannelRequest,
) -> Result<AlertChannel, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .update_alert_channel(&id, &req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn test_alert_channel(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
) -> Result<AlertTestResult, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .test_alert_channel(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_alert_channel(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_alert_channel(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_webhooks(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<hoplet_api::Webhook>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .get("/api/v1/webhooks")
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_webhook(
    state: State<'_, DesktopState>,
    server_id: String,
    req: hoplet_api::CreateWebhookRequest,
) -> Result<hoplet_api::CreatedWebhook, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .post("/api/v1/webhooks", Some(&req))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_webhook(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
    req: hoplet_api::UpdateWebhookRequest,
) -> Result<hoplet_api::Webhook, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .patch(
            &format!("/api/v1/webhooks/{}", hoplet_client::segment(&id)),
            &req,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_webhook(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete(&format!("/api/v1/webhooks/{}", hoplet_client::segment(&id)))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn test_webhook(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
) -> Result<hoplet_api::WebhookDelivery, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .post(
            &format!("/api/v1/webhooks/{}/test", hoplet_client::segment(&id)),
            None::<&()>,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_webhook_deliveries(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
) -> Result<Vec<hoplet_api::WebhookDelivery>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .get(&format!(
            "/api/v1/webhooks/{}/deliveries?limit=50",
            hoplet_client::segment(&id)
        ))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_token(
    state: State<'_, DesktopState>,
    server_id: String,
    req: CreateApiTokenRequest,
) -> Result<CreatedApiToken, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.create_token(&req).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn revoke_token(
    state: State<'_, DesktopState>,
    server_id: String,
    token_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_token(&token_id)
        .await
        .map_err(|e| e.to_string())
}

// -------------------------------------------------------------------- github

#[tauri::command]
pub async fn get_github_status(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<GithubStatus, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.github_status().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_github_repos(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<GithubRepo>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.github_repos().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_github_branches(
    state: State<'_, DesktopState>,
    server_id: String,
    owner: String,
    repo: String,
) -> Result<Vec<GithubBranch>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .github_branches(&owner, &repo)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn connect_github_app(
    app: AppHandle,
    state: State<'_, DesktopState>,
    server_id: String,
    organization: Option<String>,
) -> Result<GithubStatus, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let cancel_rx = state.github_connect.start_new().await;
    run_github_connect(&app, &client, organization, cancel_rx).await
}

#[tauri::command]
pub async fn cancel_github_connect(state: State<'_, DesktopState>) -> Result<(), String> {
    state.github_connect.cancel().await;
    Ok(())
}

#[tauri::command]
pub async fn disconnect_github(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.github_disconnect().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_devices(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<ApiToken>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.list_devices().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_pairing_code(
    state: State<'_, DesktopState>,
    server_id: String,
    role: Option<hoplet_api::Role>,
    expires_in_secs: Option<u32>,
) -> Result<PairingCode, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .create_pairing(&CreatePairingRequest {
            role,
            expires_in_secs,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn revoke_device(
    state: State<'_, DesktopState>,
    server_id: String,
    device_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .revoke_device(&device_id)
        .await
        .map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ machines

#[tauri::command]
pub async fn list_machines(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<hoplet_api::Machine>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.list_machines().await.map_err(|e| e.to_string())
}

/// The reply carries the one-time invitation. It is shown once and never stored.
#[tauri::command]
pub async fn create_machine(
    state: State<'_, DesktopState>,
    server_id: String,
    name: String,
    roles: Vec<hoplet_api::MachineRole>,
) -> Result<hoplet_api::MachineInvitation, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .create_machine(&hoplet_api::CreateMachineRequest { name, roles })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn invite_machine(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
) -> Result<hoplet_api::MachineInvitation, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .invite_machine(&machine_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn drain_machine(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
) -> Result<hoplet_api::Machine, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .drain_machine(&machine_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn resume_machine(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
) -> Result<hoplet_api::Machine, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .resume_machine(&machine_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn revoke_machine(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
) -> Result<hoplet_api::Machine, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .revoke_machine(&machine_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_machine_projects(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
) -> Result<Vec<hoplet_api::MachineProject>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_machine_projects(&machine_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_machine_grant(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
    project_id: String,
    granted: bool,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    if granted {
        client.grant_machine_project(&machine_id, &project_id).await
    } else {
        client
            .ungrant_machine_project(&machine_id, &project_id)
            .await
    }
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_machine_gateway(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
) -> Result<hoplet_api::MachineGateway, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .machine_gateway(&machine_id)
        .await
        .map_err(|e| e.to_string())
}

/// `endpoint` is what the operator reviewed; the server refuses anything newer.
#[tauri::command]
pub async fn approve_machine_gateway(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
    endpoint: hoplet_api::GatewayEndpoint,
) -> Result<hoplet_api::MachineGateway, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .approve_machine_gateway(&machine_id, &endpoint)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn withdraw_machine_gateway(
    state: State<'_, DesktopState>,
    server_id: String,
    machine_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .withdraw_machine_gateway(&machine_id)
        .await
        .map_err(|e| e.to_string())
}

// -------------------------------------------------- high-perf Rust log engine

#[tauri::command]
pub async fn start_app_logs(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    stream_id: String,
    tail: Option<u32>,
    service: Option<String>,
    on_frame: Channel<LogChannelFrame>,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let engine = Arc::clone(&state.logs);
    let stop_rx = engine.register_stream(&stream_id);

    tokio::spawn(async move {
        let _ = on_frame.send(LogChannelFrame::Status {
            stream_id: stream_id.clone(),
            state: "connecting".into(),
            message: None,
        });

        let (line_tx, mut line_rx) = tokio::sync::mpsc::channel::<LogLine>(4096);

        // Batch flusher: caps UI updates to <= 1 batch per 16ms animation frame.
        let flusher_engine = Arc::clone(&engine);
        let flusher_sid = stream_id.clone();
        let flusher_chan = on_frame.clone();
        let flusher = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(FRAME_FLUSH_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut batch = Vec::with_capacity(256);
            let mut last_buf = 0usize;
            let mut last_drop = 0u64;
            let mut seq_counter = 0u64;

            loop {
                tokio::select! {
                    maybe = line_rx.recv() => {
                        match maybe {
                            Some(ll) => {
                                seq_counter += 1;
                                let seq = if ll.seq > 0 { ll.seq as u64 } else { seq_counter };
                                let (parsed, buf, dropped) = flusher_engine.push_line(
                                    &flusher_sid,
                                    seq,
                                    ll.ts,
                                    ll.stream,
                                    &ll.line,
                                );
                                last_buf = buf;
                                last_drop = dropped;
                                batch.push(parsed);
                                if batch.len() >= MAX_LINES_PER_BATCH {
                                    let send_batch = std::mem::take(&mut batch);
                                    if flusher_chan.send(LogChannelFrame::Batch {
                                        stream_id: flusher_sid.clone(),
                                        lines: send_batch,
                                        total_buffered: last_buf,
                                        dropped_total: last_drop,
                                    }).is_err() {
                                        break;
                                    }
                                }
                            }
                            None => {
                                if !batch.is_empty() {
                                    let _ = flusher_chan.send(LogChannelFrame::Batch {
                                        stream_id: flusher_sid.clone(),
                                        lines: batch,
                                        total_buffered: last_buf,
                                        dropped_total: last_drop,
                                    });
                                }
                                break;
                            }
                        }
                    }
                    _ = ticker.tick() => {
                        if !batch.is_empty() {
                            let send_batch = std::mem::take(&mut batch);
                            if flusher_chan.send(LogChannelFrame::Batch {
                                stream_id: flusher_sid.clone(),
                                lines: send_batch,
                                total_buffered: last_buf,
                                dropped_total: last_drop,
                            }).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        });

        let _ = on_frame.send(LogChannelFrame::Status {
            stream_id: stream_id.clone(),
            state: "streaming".into(),
            message: None,
        });

        let q = AppLogQuery {
            tail: Some(tail.unwrap_or(500)),
            follow: Some(true),
            timestamps: Some(true),
            service,
            ..Default::default()
        };
        let mut terminal_status: Option<(String, Option<String>)> = None;
        let res = client
            .app_logs_stream_cancellable(&app_id, &q, stop_rx, |ev| {
                if ev.event == "log"
                    && let Ok(parsed) = serde_json::from_str::<LogLine>(&ev.data)
                {
                    let _ = line_tx.try_send(parsed);
                } else if ev.event == "stream_error" {
                    let msg = serde_json::from_str::<hoplet_api::LogStreamStatusEvent>(&ev.data)
                        .map(|s| s.message)
                        .unwrap_or_else(|_| ev.data.clone());
                    let _ = on_frame.send(LogChannelFrame::Status {
                        stream_id: stream_id.clone(),
                        state: "error".into(),
                        message: Some(msg),
                    });
                } else if ev.event == "end"
                    && let Ok(st) =
                        serde_json::from_str::<hoplet_api::LogStreamStatusEvent>(&ev.data)
                {
                    let state_str = if matches!(st.reason.as_str(), "source_error" | "auth_expired")
                    {
                        "error".to_owned()
                    } else {
                        "ended".to_owned()
                    };
                    terminal_status = Some((state_str, Some(st.message)));
                }
            })
            .await;

        drop(line_tx);
        let _ = flusher.await;

        let (st, msg) = match res {
            Ok(()) => terminal_status.unwrap_or_else(|| ("ended".into(), None)),
            Err(e) => ("error".into(), Some(e.to_string())),
        };
        let _ = on_frame.send(LogChannelFrame::Status {
            stream_id,
            state: st,
            message: msg,
        });
    });

    Ok(())
}

#[tauri::command]
pub async fn start_log_benchmark(
    state: State<'_, DesktopState>,
    stream_id: String,
    lines_per_sec: Option<u32>,
    duration_secs: Option<u32>,
    on_frame: Channel<LogChannelFrame>,
) -> Result<(), String> {
    let rate = lines_per_sec.unwrap_or(5_000);
    let secs = duration_secs.unwrap_or(5);
    state
        .logs
        .spawn_benchmark(stream_id, rate, secs, move |frame| {
            on_frame.send(frame).is_ok()
        });
    Ok(())
}

#[tauri::command]
pub fn stop_log_stream(state: State<'_, DesktopState>, stream_id: String) {
    state.logs.stop_stream(&stream_id);
}

#[tauri::command]
pub fn query_log_buffer(
    state: State<'_, DesktopState>,
    stream_id: String,
    filter: Option<String>,
    stream_filter: Option<String>,
    offset: usize,
    limit: usize,
) -> LogQueryResult {
    state.logs.query(
        &stream_id,
        filter.as_deref(),
        stream_filter.as_deref(),
        offset,
        limit.clamp(1, 2000),
    )
}

#[tauri::command]
pub async fn get_perf_diagnostics(
    state: State<'_, DesktopState>,
) -> Result<PerfDiagnostics, String> {
    let server_count = state.registry.read().await.list().len();
    Ok(PerfDiagnostics {
        uptime_ms: state.started_at.elapsed().as_millis() as u64,
        server_count,
        log_buffers: state.logs.stats(),
        client_version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

fn find_cli_binary() -> Option<std::path::PathBuf> {
    find_binary("hoplet")
}

fn find_binary(name: &str) -> Option<std::path::PathBuf> {
    let bin_name = &format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let mut extras = Vec::new();
    if let Some(home) = dirs::home_dir() {
        extras.push(home.join(".local/bin").join(bin_name));
        extras.push(home.join(".cargo/bin").join(bin_name));
    }
    extras.push(std::path::PathBuf::from("/usr/local/bin").join(bin_name));
    extras.push(std::path::PathBuf::from("/opt/homebrew/bin").join(bin_name));
    extras.into_iter().find(|p| p.is_file())
}

fn inspect_cli_config() -> (String, bool, Option<String>, usize) {
    let path = std::env::var_os("HOPLET_CONFIG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            let dir = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
            dir.join("hoplet").join("config.toml")
        });
    let path_str = path.display().to_string();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return (path_str, false, None, 0);
    };
    let mut active_context = None;
    let mut contexts_count = 0usize;
    for line in raw.lines() {
        let t = line.trim();
        if active_context.is_none()
            && let Some(rest) = t.strip_prefix("current")
            && let Some((_, val)) = rest.split_once('=')
        {
            let v = val.trim().trim_matches('"').trim_matches('\'');
            if !v.is_empty() {
                active_context = Some(v.to_owned());
            }
        }
        if t.starts_with("[contexts.") && t.ends_with(']') {
            contexts_count += 1;
        }
    }
    (path_str, true, active_context, contexts_count)
}

fn detect_cli_info_sync() -> CliInfo {
    let (config_path, config_exists, active_context, contexts_count) = inspect_cli_config();
    let Some(bin) = find_cli_binary() else {
        return CliInfo {
            installed: false,
            binary_path: None,
            version: None,
            config_path,
            config_exists,
            active_context,
            contexts_count,
        };
    };
    let version = std::process::Command::new(&bin)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty());
    CliInfo {
        installed: true,
        binary_path: Some(bin.display().to_string()),
        version,
        config_path,
        config_exists,
        active_context,
        contexts_count,
    }
}

#[tauri::command]
pub async fn get_app_info(state: State<'_, DesktopState>) -> Result<DesktopAppInfo, String> {
    let registry_path = state.registry.read().await.path().display().to_string();
    let storage = state.tokens.storage_status();
    let cli = tokio::task::spawn_blocking(detect_cli_info_sync)
        .await
        .map_err(|e| e.to_string())?;
    Ok(DesktopAppInfo {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        client_version: env!("CARGO_PKG_VERSION").to_owned(),
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        registry_path,
        token_storage_backend: storage.backend.to_owned(),
        session_token_count: storage.session_token_count,
        legacy_token_file_path: storage.legacy_fallback_path,
        registry_recovery_notice: state.registry_recovery_notice.clone(),
        repository_url: "https://github.com/hoplet-org/hoplet".to_owned(),
        cli,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PrereleaseId {
    Numeric(u64),
    Alpha(String),
}

impl Ord for PrereleaseId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::Alpha(_)) => Ordering::Less,
            (Self::Alpha(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::Alpha(a), Self::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PrereleaseId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Semver {
    major: u64,
    minor: u64,
    patch: u64,
    /// Empty represents a normal release, which outranks any prerelease.
    pre: Vec<PrereleaseId>,
}

impl Ord for Semver {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let core =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if core != Ordering::Equal {
            return core;
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => self.pre.cmp(&other.pre),
        }
    }
}

impl PartialOrd for Semver {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

pub(crate) fn parse_semver(raw: &str) -> Option<Semver> {
    let trimmed = raw.trim();
    let without_v = trimmed.strip_prefix('v').unwrap_or(trimmed);
    // Strip build metadata (+...); ignored for precedence per SemVer 2.0.0.
    let without_build = without_v.split('+').next()?;
    let (core, pre_str) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre_str {
        None => Vec::new(),
        Some(p) => {
            if p.is_empty() {
                return None;
            }
            let mut ids = Vec::new();
            for ident in p.split('.') {
                if ident.is_empty() {
                    return None;
                }
                if ident.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(n) = ident.parse::<u64>() {
                        ids.push(PrereleaseId::Numeric(n));
                    } else {
                        ids.push(PrereleaseId::Alpha(ident.to_owned()));
                    }
                } else {
                    ids.push(PrereleaseId::Alpha(ident.to_owned()));
                }
            }
            ids
        }
    };
    Some(Semver {
        major,
        minor,
        patch,
        pre,
    })
}

// -------------------------------------------------- desktop-only features (§9)

#[tauri::command]
pub async fn start_deploy_logs(
    state: State<'_, DesktopState>,
    server_id: String,
    deployment_id: String,
    stream_id: String,
    on_frame: Channel<LogChannelFrame>,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let engine = Arc::clone(&state.logs);
    let stop_rx = engine.register_stream(&stream_id);

    tokio::spawn(async move {
        let _ = on_frame.send(LogChannelFrame::Status {
            stream_id: stream_id.clone(),
            state: "connecting".into(),
            message: None,
        });

        let (line_tx, mut line_rx) = tokio::sync::mpsc::channel::<LogLine>(4096);
        let flusher_engine = Arc::clone(&engine);
        let flusher_sid = stream_id.clone();
        let flusher_chan = on_frame.clone();
        let flusher = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(FRAME_FLUSH_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut batch = Vec::with_capacity(256);
            let mut last_buf = 0usize;
            let mut last_drop = 0u64;
            let mut seq_counter = 0u64;

            loop {
                tokio::select! {
                    maybe = line_rx.recv() => {
                        match maybe {
                            Some(ll) => {
                                seq_counter += 1;
                                let seq = if ll.seq > 0 { ll.seq as u64 } else { seq_counter };
                                let (parsed, buf, dropped) = flusher_engine.push_line(
                                    &flusher_sid,
                                    seq,
                                    ll.ts,
                                    ll.stream,
                                    &ll.line,
                                );
                                last_buf = buf;
                                last_drop = dropped;
                                batch.push(parsed);
                                if batch.len() >= MAX_LINES_PER_BATCH {
                                    let send_batch = std::mem::take(&mut batch);
                                    if flusher_chan.send(LogChannelFrame::Batch {
                                        stream_id: flusher_sid.clone(),
                                        lines: send_batch,
                                        total_buffered: last_buf,
                                        dropped_total: last_drop,
                                    }).is_err() {
                                        break;
                                    }
                                }
                            }
                            None => {
                                if !batch.is_empty() {
                                    let _ = flusher_chan.send(LogChannelFrame::Batch {
                                        stream_id: flusher_sid.clone(),
                                        lines: batch,
                                        total_buffered: last_buf,
                                        dropped_total: last_drop,
                                    });
                                }
                                break;
                            }
                        }
                    }
                    _ = ticker.tick() => {
                        if !batch.is_empty() {
                            let send_batch = std::mem::take(&mut batch);
                            if flusher_chan.send(LogChannelFrame::Batch {
                                stream_id: flusher_sid.clone(),
                                lines: send_batch,
                                total_buffered: last_buf,
                                dropped_total: last_drop,
                            }).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        });

        let _ = on_frame.send(LogChannelFrame::Status {
            stream_id: stream_id.clone(),
            state: "streaming".into(),
            message: None,
        });
        let path = format!(
            "/api/v1/deployments/{}/logs",
            hoplet_client::segment(&deployment_id)
        );
        let res = client
            .events_cancellable(&path, None, stop_rx, |ev| {
                if ev.event == "log"
                    && let Ok(ll) = serde_json::from_str::<LogLine>(&ev.data)
                {
                    let _ = line_tx.try_send(ll);
                }
            })
            .await;

        drop(line_tx);
        let _ = flusher.await;

        let (st, msg) = match res {
            Ok(()) => ("ended".into(), None),
            Err(e) => ("error".into(), Some(e.to_string())),
        };
        let _ = on_frame.send(LogChannelFrame::Status {
            stream_id,
            state: st,
            message: msg,
        });
    });

    Ok(())
}

#[tauri::command]
pub async fn set_env_var(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    req: SetEnvVarRequest,
) -> Result<EnvVar, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .set_env(&app_id, &req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reveal_env_var(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    key: String,
) -> Result<RevealedEnvVar, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .reveal_env(&app_id, &key)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_env_var(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    key: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_env(&app_id, &key)
        .await
        .map_err(|e| e.to_string())
}

/// Discovers local Git repositories & deployable project folders on this machine.
#[tauri::command]
pub async fn discover_local_repos(
    extra_roots: Option<Vec<String>>,
) -> Result<Vec<DiscoveredRepo>, String> {
    tokio::task::spawn_blocking(move || discover_repos(extra_roots))
        .await
        .map_err(|e| e.to_string())
}

/// Parses dropped `.env` content locally in Rust and diffs against current server env vars.
#[tauri::command]
pub async fn preview_env_diff(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    dotenv_content: String,
) -> Result<EnvDiffPreview, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let current = client.list_env(&app_id).await.map_err(|e| e.to_string())?;
    Ok(diff_env(&dotenv_content, &current))
}

/// Applies diffed `.env` items in one atomic bulk request.
#[tauri::command]
pub async fn apply_env_diff(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    items: Vec<EnvDiffItem>,
) -> Result<Vec<EnvVar>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let req = to_bulk_request(&items);
    if req.vars.is_empty() {
        return client.list_env(&app_id).await.map_err(|e| e.to_string());
    }
    client
        .set_env_bulk(&app_id, &req)
        .await
        .map_err(|e| e.to_string())
}

async fn run_cancellable_local_job<T, Fut>(
    state: &DesktopState,
    job_id: Option<String>,
    fut: Fut,
) -> Result<T, String>
where
    T: Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<T>> + Send + 'static,
{
    let handle = tokio::spawn(fut);
    if let Some(ref id) = job_id {
        let mut map = state.local_builds.lock().await;
        map.insert(id.clone(), handle.abort_handle());
    }
    let joined = handle.await;
    if let Some(ref id) = job_id {
        let mut map = state.local_builds.lock().await;
        map.remove(id);
    }
    match joined {
        Ok(Ok(val)) => Ok(val),
        Ok(Err(e)) => Err(e.to_string()),
        Err(join_err) if join_err.is_cancelled() => Err("LOCAL_BUILD_CANCELLED".into()),
        Err(join_err) => Err(join_err.to_string()),
    }
}

#[tauri::command]
pub async fn get_default_scan_roots() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(default_scan_roots)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn inspect_local_git(path: String) -> Result<LocalGitStatus, String> {
    tokio::task::spawn_blocking(move || inspect_repo(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn inspect_local_git_diff(path: String) -> Result<LocalGitDiff, String> {
    tokio::task::spawn_blocking(move || inspect_repo_diff(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cancel_local_build(
    state: State<'_, DesktopState>,
    job_id: String,
) -> Result<bool, String> {
    let mut map = state.local_builds.lock().await;
    if let Some(abort_handle) = map.remove(&job_id) {
        abort_handle.abort();
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
pub async fn deploy_local_git(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    path: String,
    dockerfile_path: Option<String>,
    job_id: Option<String>,
    on_progress: Channel<LocalBuildProgress>,
) -> Result<Deployment, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    run_cancellable_local_job(&state, job_id, async move {
        deploy_local_checkout(&client, &app_id, &path, dockerfile_path, move |evt| {
            let _ = on_progress.send(evt);
        })
        .await
    })
    .await
}

#[tauri::command]
pub async fn check_local_build_env() -> Result<LocalBuildEnv, String> {
    Ok(detect_local_build_env().await)
}

#[tauri::command]
pub async fn build_and_deploy_local_git(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    path: String,
    dockerfile_path: Option<String>,
    job_id: Option<String>,
    on_progress: Channel<LocalBuildProgress>,
) -> Result<LocalBuildDeployResult, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    run_cancellable_local_job(&state, job_id, async move {
        build_and_deploy_local(&client, &app_id, &path, dockerfile_path, move |evt| {
            let _ = on_progress.send(evt);
        })
        .await
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn build_and_deploy_git_local_cmd(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    git_url: String,
    branch: Option<String>,
    local_path: Option<String>,
    dockerfile_path: Option<String>,
    job_id: Option<String>,
    on_progress: Channel<LocalBuildProgress>,
) -> Result<LocalBuildDeployResult, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    run_cancellable_local_job(&state, job_id, async move {
        build_and_deploy_git_local(
            &client,
            &app_id,
            &git_url,
            branch,
            local_path,
            dockerfile_path,
            move |evt| {
                let _ = on_progress.send(evt);
            },
        )
        .await
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn deploy_local_binary_cmd(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    binary_path: String,
    port: Option<u16>,
    args: Option<Vec<String>>,
    base_image: Option<String>,
    job_id: Option<String>,
    on_progress: Channel<LocalBuildProgress>,
) -> Result<Deployment, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    run_cancellable_local_job(&state, job_id, async move {
        deploy_local_binary(
            &client,
            &app_id,
            &binary_path,
            port,
            args.unwrap_or_default(),
            base_image,
            move |evt| {
                let _ = on_progress.send(evt);
            },
        )
        .await
    })
    .await
}

#[tauri::command]
pub async fn open_terminal(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    session_id: String,
    cols: u16,
    rows: u16,
    service: Option<String>,
    on_frame: Channel<TerminalFrame>,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    state
        .terminals
        .open(
            session_id,
            client,
            app_id,
            cols,
            rows,
            service,
            move |frame| on_frame.send(frame).is_ok(),
        )
        .await
}

#[tauri::command]
pub async fn write_terminal(
    state: State<'_, DesktopState>,
    session_id: String,
    data: Vec<u8>,
) -> Result<(), String> {
    state.terminals.write(&session_id, data).await
}

#[tauri::command]
pub async fn resize_terminal(
    state: State<'_, DesktopState>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    state.terminals.resize(&session_id, cols, rows).await
}

#[tauri::command]
pub async fn close_terminal(
    state: State<'_, DesktopState>,
    session_id: String,
) -> Result<(), String> {
    state.terminals.close(&session_id).await;
    Ok(())
}

// ------------------------------------------------ metrics, webhooks & downloads

#[tauri::command]
pub async fn get_metrics(
    state: State<'_, DesktopState>,
    server_id: String,
    target_kind: String,
    target_id: Option<String>,
    range: MetricRange,
) -> Result<MetricSeries, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    match target_kind.as_str() {
        "host" => client.host_metrics(range).await.map_err(|e| e.to_string()),
        "app" => {
            let id = target_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "target_id is required for app metrics".to_string())?;
            client
                .app_metrics(id, range)
                .await
                .map_err(|e| e.to_string())
        }
        "database" => {
            let id = target_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "target_id is required for database metrics".to_string())?;
            client
                .database_metrics(id, range)
                .await
                .map_err(|e| e.to_string())
        }
        other => Err(format!("unknown metrics target kind: {other}")),
    }
}

#[tauri::command]
pub async fn get_app_environment(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<hoplet_api::AppEnvironmentSetting, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .get(&format!(
            "/api/v1/apps/{}/environment",
            hoplet_client::segment(&app_id)
        ))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_app_environment(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    req: hoplet_api::AppEnvironmentSetting,
) -> Result<hoplet_api::AppEnvironmentSetting, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .put(
            &format!(
                "/api/v1/apps/{}/environment",
                hoplet_client::segment(&app_id)
            ),
            &req,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_app_webhook(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<AppWebhook, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.get_webhook(&app_id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn rotate_app_webhook(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<AppWebhook, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .rotate_webhook(&app_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_backup(
    state: State<'_, DesktopState>,
    server_id: String,
    backup_id: String,
    dest_path: String,
) -> Result<DownloadedFile, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let dest = std::path::PathBuf::from(dest_path.trim());
    if dest.as_os_str().is_empty() {
        return Err("destination path is required".into());
    }
    let (saved, bytes) = client
        .download_backup(&backup_id, Some(&dest))
        .await
        .map_err(|e| e.to_string())?;
    Ok(DownloadedFile {
        path: saved.display().to_string(),
        bytes,
    })
}

// ------------------------------------------ org logo, media proxy & account

#[tauri::command]
pub async fn upload_org_logo(
    state: State<'_, DesktopState>,
    server_id: String,
    req: UploadImageRequest,
) -> Result<Organization, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .upload_org_logo(&req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_org_logo(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Organization, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.delete_org_logo().await.map_err(|e| e.to_string())
}

/// Fetches a server-hosted `/api/v1/media/{id}` asset through `hoplet-client`
/// (honoring auth & TLS pinning) and returns a `data:<ct>;base64,...` URL
/// safe to render under Hoplet Desktop's strict CSP.
#[tauri::command]
pub async fn fetch_media_data_url(
    state: State<'_, DesktopState>,
    server_id: String,
    path: String,
) -> Result<String, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let (ct, bytes) = client.fetch_media(&path).await.map_err(|e| e.to_string())?;
    Ok(format!("data:{ct};base64,{}", BASE64.encode(bytes)))
}

/// Fetches a public external `https://` raster image through `hoplet-client`
/// (HTTPS-only, SSRF-guarded, DNS-pinned, 768 KB max, magic-byte validated)
/// and returns a `data:<ct>;base64,...` URL safe under Hoplet Desktop's strict CSP.
#[tauri::command]
pub async fn fetch_external_image_data_url(url: String) -> Result<String, String> {
    let (ct, bytes) = Client::fetch_external_image(&url)
        .await
        .map_err(|e| e.to_string())?;
    Ok(format!("data:{ct};base64,{}", BASE64.encode(bytes)))
}

#[tauri::command]
pub async fn get_me(state: State<'_, DesktopState>, server_id: String) -> Result<Me, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.me().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_sessions(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<SessionInfo>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.list_sessions().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn revoke_session(
    state: State<'_, DesktopState>,
    server_id: String,
    session_id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .revoke_session(&session_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_profile(
    state: State<'_, DesktopState>,
    server_id: String,
    req: UpdateProfileRequest,
) -> Result<User, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.update_profile(&req).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn upload_avatar(
    state: State<'_, DesktopState>,
    server_id: String,
    req: UploadImageRequest,
) -> Result<User, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.upload_avatar(&req).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_avatar(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<User, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.delete_avatar().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn change_password(
    state: State<'_, DesktopState>,
    server_id: String,
    req: ChangePasswordRequest,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .change_password(&req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_totp_status(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<TotpStatus, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.totp_status().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn totp_setup(
    state: State<'_, DesktopState>,
    server_id: String,
    password: String,
) -> Result<TotpEnrollment, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .totp_setup(&PasswordConfirm { password })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn totp_enable(
    state: State<'_, DesktopState>,
    server_id: String,
    code: String,
) -> Result<RecoveryCodes, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .totp_enable(&TotpCode { code })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn totp_disable(
    state: State<'_, DesktopState>,
    server_id: String,
    password: String,
    code: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .totp_disable(&TotpDisable { password, code })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn totp_regenerate_recovery_codes(
    state: State<'_, DesktopState>,
    server_id: String,
    password: String,
    code: String,
) -> Result<RecoveryCodes, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .totp_regenerate_recovery_codes(&TotpDisable { password, code })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_text_file(path: String, content: String) -> Result<u64, String> {
    let p = std::path::PathBuf::from(path.trim());
    if p.as_os_str().is_empty() {
        return Err("destination path is required".into());
    }
    let bytes = content.into_bytes();
    let len = bytes.len() as u64;
    tokio::fs::write(&p, bytes)
        .await
        .map_err(|e| format!("saving {}: {e}", p.display()))?;
    Ok(len)
}

// -------------------------------------- full server snapshots & reminders

#[tauri::command]
pub async fn export_server_snapshot(
    state: State<'_, DesktopState>,
    server_id: String,
    req: SnapshotExportRequest,
    dest_path: String,
    on_progress: Channel<hoplet_client::SnapshotExportProgress>,
) -> Result<SnapshotExportResult, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let dest = std::path::PathBuf::from(dest_path.trim());
    if dest.as_os_str().is_empty() {
        return Err("destination path is required".into());
    }
    let mut last_sent = Instant::now();
    let (saved, bytes, encrypted) = client
        .export_snapshot_with_progress(&req, Some(&dest), |progress| {
            let should_send = match &progress {
                hoplet_client::SnapshotExportProgress::Downloading { bytes, total_bytes } => {
                    *bytes == 0
                        || last_sent.elapsed().as_millis() >= 100
                        || total_bytes.is_some_and(|t| *bytes >= t)
                }
                _ => true,
            };
            if should_send {
                last_sent = Instant::now();
                let _ = on_progress.send(progress);
            }
        })
        .await
        .map_err(|e| e.to_string())?;
    let saved_str = saved.display().to_string();
    let reminder = state
        .registry
        .write()
        .await
        .record_snapshot_download(&server_id, saved_str.clone(), bytes)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    Ok(SnapshotExportResult {
        path: saved_str,
        bytes,
        encrypted,
        reminder,
    })
}

#[tauri::command]
pub async fn inspect_server_snapshot(
    state: State<'_, DesktopState>,
    server_id: String,
    archive_path: String,
    passphrase: Option<String>,
) -> Result<SnapshotInspectResult, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let path = std::path::PathBuf::from(archive_path.trim());
    client
        .inspect_snapshot(&path, passphrase.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn restore_server_snapshot(
    state: State<'_, DesktopState>,
    server_id: String,
    archive_path: String,
    passphrase: Option<String>,
    options: SnapshotRestoreOptions,
) -> Result<SnapshotRestoreReport, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let path = std::path::PathBuf::from(archive_path.trim());
    client
        .restore_snapshot(&path, passphrase.as_deref(), &options)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_snapshot_restore_status(
    state: State<'_, DesktopState>,
    server_id: String,
    restore_id: String,
) -> Result<SnapshotRestoreReport, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .get_snapshot_restore_status(&restore_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_backup_reminder(
    state: State<'_, DesktopState>,
    server_id: String,
    enabled: bool,
    interval_days: u32,
) -> Result<BackupReminder, String> {
    state
        .registry
        .write()
        .await
        .update_backup_reminder(&server_id, enabled, interval_days)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Server not found".to_string())
}

#[tauri::command]
pub async fn snooze_backup_reminder(
    state: State<'_, DesktopState>,
    server_id: String,
    hours: u32,
) -> Result<BackupReminder, String> {
    state
        .registry
        .write()
        .await
        .snooze_backup_reminder(&server_id, hours)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Server not found".to_string())
}

// -------------------------------------- hoplet.toml v2, spec sync, secrets, previews & budget

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SpecPlanOutcome {
    Planned { plan: SpecPlan },
    Conflict { conflict: SpecConflict },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SpecApplyOutcome {
    Applied { result: SpecApplyResult },
    PendingApproval { result: SpecApplyResult },
    Conflict { conflict: SpecConflict },
}

#[tauri::command]
pub async fn detect_local_folder(path: String) -> Result<DetectReport, String> {
    tokio::task::spawn_blocking(move || detect_folder(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn read_local_hoplet_toml(dir: String) -> Result<LocalHopletTomlState, String> {
    tokio::task::spawn_blocking(move || read_local_toml(&dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn write_local_hoplet_toml(
    dir: String,
    content: String,
    base_revision: Option<i64>,
    base_hash: Option<String>,
    project_id: Option<String>,
    server_url: Option<String>,
    expected_raw_sha256: Option<String>,
) -> Result<LocalHopletTomlState, String> {
    tokio::task::spawn_blocking(move || {
        write_local_toml(
            &dir,
            &content,
            base_revision,
            base_hash,
            project_id,
            server_url,
            expected_raw_sha256.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn patch_local_hoplet_toml(
    dir: String,
    changes: Vec<SpecChange>,
    base_revision: Option<i64>,
    base_hash: Option<String>,
    project_id: Option<String>,
    server_url: Option<String>,
    expected_raw_sha256: Option<String>,
) -> Result<LocalHopletTomlPatchResult, String> {
    tokio::task::spawn_blocking(move || {
        patch_local_toml(
            &dir,
            &changes,
            base_revision,
            base_hash,
            project_id,
            server_url,
            expected_raw_sha256.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn start_hoplet_toml_watch(
    app: AppHandle,
    state: State<'_, DesktopState>,
    dir: String,
) -> Result<(), String> {
    let p = std::path::PathBuf::from(dir.trim());
    if !p.is_dir() {
        return Err(format!("directory does not exist: {dir}"));
    }
    state.hoplet_toml_watcher.watch(app, p).await;
    Ok(())
}

#[tauri::command]
pub async fn get_project_spec(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
) -> Result<SpecHead, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .get_project_spec(&project_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_spec_revisions(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    hash: Option<String>,
) -> Result<Vec<SpecRevisionSummary>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_spec_revisions(&project_id, None, hash.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_spec_revision(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    revision: i64,
) -> Result<SpecRevisionDetail, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .get_spec_revision(&project_id, revision)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn plan_project_spec(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    req: SpecPlanRequest,
) -> Result<SpecPlanOutcome, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    match client.plan_project_spec(&project_id, &req).await {
        Ok(plan) => Ok(SpecPlanOutcome::Planned { plan }),
        Err(ClientError::SpecConflict(conflict)) => Ok(SpecPlanOutcome::Conflict {
            conflict: *conflict,
        }),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn merge_project_spec(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    req: SpecMergeRequest,
) -> Result<SpecMergeResponse, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .merge_project_spec(&project_id, &req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_project_spec(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    req: SpecApplyRequest,
) -> Result<SpecApplyOutcome, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    match client.apply_project_spec(&project_id, &req).await {
        Ok(result) if result.status == "pending_approval" => {
            Ok(SpecApplyOutcome::PendingApproval { result })
        }
        Ok(result) => Ok(SpecApplyOutcome::Applied { result }),
        Err(ClientError::SpecConflict(conflict)) => Ok(SpecApplyOutcome::Conflict {
            conflict: *conflict,
        }),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn list_spec_plans(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
) -> Result<Vec<SpecPlan>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_spec_plans(&project_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn approve_spec_plan(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    plan_id: String,
) -> Result<SpecPlan, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .approve_spec_plan(&project_id, &plan_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn approve_and_apply_spec_plan(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    plan_id: String,
    acknowledge_warnings: Option<bool>,
) -> Result<SpecApplyOutcome, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    match client
        .approve_and_apply_spec_plan(&project_id, &plan_id, acknowledge_warnings.unwrap_or(false))
        .await
    {
        Ok(result) if result.status == "pending_approval" => {
            Ok(SpecApplyOutcome::PendingApproval { result })
        }
        Ok(result) => Ok(SpecApplyOutcome::Applied { result }),
        Err(ClientError::SpecConflict(conflict)) => Ok(SpecApplyOutcome::Conflict {
            conflict: *conflict,
        }),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn reject_spec_plan(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    plan_id: String,
    _reason: Option<String>,
) -> Result<SpecPlan, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .reject_spec_plan(&project_id, &plan_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_project_drift(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    base_revision: Option<i64>,
    local_dir: Option<String>,
) -> Result<DriftReport, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let mut report = client
        .get_project_drift(&project_id, base_revision)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(dir) = local_dir.filter(|s| !s.trim().is_empty()) {
        let local_state = tokio::task::spawn_blocking(move || read_local_toml(&dir))
            .await
            .map_err(|e| e.to_string())??;
        if let Some(local_spec) = local_state.spec {
            let head = client
                .get_project_spec(&project_id)
                .await
                .map_err(|e| e.to_string())?;
            report.local_drift = hoplet_config::diff(&head.spec, &local_spec);
            report.in_sync = report.local_drift.is_empty()
                && report.remote_drift.is_empty()
                && report.runtime_drift.is_empty();
        }
    }
    Ok(report)
}

#[tauri::command]
pub async fn get_system_budget(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<BudgetReport, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.get_system_budget().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_mcp_policy(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<McpPolicySetting, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.get_mcp_policy().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_mcp_policy(
    state: State<'_, DesktopState>,
    server_id: String,
    policy: String,
) -> Result<McpPolicySetting, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .set_mcp_policy(&policy)
        .await
        .map_err(|e| e.to_string())
}

fn map_remote_mcp_status_result(
    res: Result<RemoteMcpStatus, ClientError>,
) -> Result<Option<RemoteMcpStatus>, String> {
    match res {
        Ok(status) => Ok(Some(status)),
        // Older servers without `/api/v1/mcp` return 404; hide the section quietly.
        Err(ClientError::NotFound(_)) | Err(ClientError::Api { status: 404, .. }) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

#[tauri::command]
pub async fn get_remote_mcp(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Option<RemoteMcpStatus>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    map_remote_mcp_status_result(client.remote_mcp_status().await)
}

#[tauri::command]
pub async fn set_remote_mcp(
    state: State<'_, DesktopState>,
    server_id: String,
    enabled: bool,
) -> Result<RemoteMcpStatus, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .set_remote_mcp(enabled)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_mcp_connections(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<McpConnection>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_mcp_connections()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_mcp_connection(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
    role: Role,
    scope_policy: Option<hoplet_api::McpScopePolicy>,
) -> Result<McpConnection, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .update_mcp_access(&id, role, scope_policy)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn revoke_mcp_connection(
    state: State<'_, DesktopState>,
    server_id: String,
    id: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .revoke_mcp_connection(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_dashboard_access(
    state: State<'_, DesktopState>,
    server_id: String,
    access: hoplet_api::Access,
) -> Result<hoplet_api::NetworkInfo, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .set_dashboard_access(&hoplet_api::DashboardAccessRequest { access })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_dashboard_domain(
    state: State<'_, DesktopState>,
    server_id: String,
    host: Option<String>,
    tls_mode: hoplet_api::TlsMode,
) -> Result<hoplet_api::NetworkInfo, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .set_dashboard_domain(&hoplet_api::DashboardDomainRequest {
            host,
            tls_mode: Some(tls_mode),
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_project_secrets(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
) -> Result<Vec<ProjectSecretMeta>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_project_secrets(&project_id)
        .await
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PutProjectSecretResponse {
    #[serde(flatten)]
    pub meta: ProjectSecretMeta,
    pub sealed: bool,
}

#[tauri::command]
pub async fn put_project_secret(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    name: String,
    value: String,
) -> Result<PutProjectSecretResponse, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    let (meta, sealed) = client
        .put_project_secret_with_seal_info(&project_id, &name, &value)
        .await
        .map_err(|e| e.to_string())?;
    Ok(PutProjectSecretResponse { meta, sealed })
}

#[tauri::command]
pub async fn delete_project_secret(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    name: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_project_secret(&project_id, &name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reveal_project_secret(
    state: State<'_, DesktopState>,
    server_id: String,
    project_id: String,
    name: String,
) -> Result<RevealedSecret, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .reveal_project_secret(&project_id, &name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_app_previews(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<Vec<PreviewInfo>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_app_previews(&app_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_app_preview(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    req: CreatePreviewRequest,
) -> Result<PreviewInfo, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .create_app_preview(&app_id, &req)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extend_preview(
    state: State<'_, DesktopState>,
    server_id: String,
    preview_id: String,
    ttl_seconds: u64,
) -> Result<PreviewInfo, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .extend_preview(&preview_id, ttl_seconds)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_app_preview(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
    name: String,
) -> Result<(), String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .delete_app_preview(&app_id, &name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wake_app(
    state: State<'_, DesktopState>,
    server_id: String,
    app_id: String,
) -> Result<serde_json::Value, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.wake_app(&app_id).await.map_err(|e| e.to_string())
}

// -------------------------------------------- adopt existing containers (`hoplet adopt`)

#[tauri::command]
pub async fn list_adoptable_containers(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<DiscoveredContainer>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .list_adoptable_containers()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn preview_adopt(
    state: State<'_, DesktopState>,
    server_id: String,
    req: AdoptPreviewRequest,
) -> Result<AdoptPreview, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.preview_adopt(&req).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn execute_adopt(
    state: State<'_, DesktopState>,
    server_id: String,
    req: AdoptExecuteRequest,
) -> Result<AdoptExecuteResult, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.execute_adopt(&req).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_section_results_without_collapsing_errors() {
        let (val, st) = classify_section::<Vec<hoplet_api::AuditEntry>>(Ok(Vec::new()));
        assert!(val.is_some());
        assert_eq!(st, SectionResult::Ok);

        let (val, st) = classify_section::<Vec<hoplet_api::AuditEntry>>(Err(ClientError::auth(
            "your role does not allow this action",
        )));
        assert!(val.is_none());
        assert_eq!(
            st,
            SectionResult::Forbidden {
                message: "your role does not allow this action".into()
            }
        );

        let (val, st) = classify_section::<Vec<hoplet_api::AuditEntry>>(Err(ClientError::Api {
            status: 500,
            code: "internal".into(),
            message: "database locked".into(),
        }));
        assert!(val.is_none());
        assert_eq!(
            st,
            SectionResult::Error {
                message: "database locked".into()
            }
        );
    }

    #[test]
    fn serializes_section_statuses_with_tagged_status() {
        let snapshot = ServerSettingsSnapshot {
            me: None,
            network: None,
            devices: Vec::new(),
            tokens: Vec::new(),
            members: Vec::new(),
            alerts: Vec::new(),
            github: None,
            sections: SettingsSectionStatuses {
                alerts: Some(SectionResult::Error {
                    message: "server timed out".into(),
                }),
                members: Some(admin_forbidden_status()),
                ..Default::default()
            },
        };
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["sections"]["alerts"]["status"], "error");
        assert_eq!(json["sections"]["alerts"]["message"], "server timed out");
        assert_eq!(json["sections"]["members"]["status"], "forbidden");
    }

    #[test]
    fn semver_handles_prerelease_build_metadata_and_v_prefix() {
        let v = |s: &str| parse_semver(s).unwrap_or_else(|| panic!("failed to parse {s}"));

        // Leading 'v' prefix and build metadata are ignored for precedence.
        assert_eq!(v("v0.0.1"), v("0.0.1"));
        assert_eq!(v("0.0.1+build.1"), v("0.0.1"));
        assert_eq!(v("0.0.1+build.1"), v("0.0.1+build.2"));
        assert_eq!(v("0.0.1-rc.1+build.1"), v("0.0.1-rc.1"));

        // Prerelease precedence order < normal release < next patch.
        assert!(v("0.0.1-alpha.1") < v("0.0.1-alpha.2"));
        assert!(v("0.0.1-alpha.2") < v("0.0.1-alpha.10"));
        assert!(v("0.0.1-alpha.1") < v("0.0.1-rc.1"));
        assert!(v("0.0.1-rc.1") < v("0.0.1"));
        assert!(v("0.0.1-1") < v("0.0.1-alpha"));
        assert!(v("0.0.1") < v("0.0.2"));
        assert!(v("0.0.1+build.1") < v("0.0.2"));
    }

    #[test]
    fn maps_remote_mcp_404_to_none_and_preserves_other_errors() {
        let status = RemoteMcpStatus {
            enabled: true,
            url: Some("https://hoplet.example.com/mcp".into()),
            issue: None,
        };
        assert_eq!(
            map_remote_mcp_status_result(Ok(status.clone())).unwrap(),
            Some(status)
        );
        assert_eq!(
            map_remote_mcp_status_result(Err(ClientError::not_found("missing"))).unwrap(),
            None
        );
        assert_eq!(
            map_remote_mcp_status_result(Err(ClientError::Api {
                status: 404,
                code: "not_found".into(),
                message: "route missing".into(),
            }))
            .unwrap(),
            None
        );
        assert_eq!(
            map_remote_mcp_status_result(Err(ClientError::auth("forbidden"))).unwrap_err(),
            "forbidden"
        );
        assert_eq!(
            map_remote_mcp_status_result(Err(ClientError::Api {
                status: 500,
                code: "internal".into(),
                message: "boom".into(),
            }))
            .unwrap_err(),
            "boom"
        );
    }
}

// ------------------------------------------------------------------ approvals

/// Encodes an id as one URL path segment, refusing anything that could leave it.
fn approval_segment(id: &str) -> Result<&str, String> {
    if !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Ok(id)
    } else {
        Err("invalid id".to_string())
    }
}

fn approval_channel_path(channel_id: &str) -> Result<String, String> {
    Ok(format!(
        "/api/v1/alerts/channels/{}/approvals",
        approval_segment(channel_id)?
    ))
}

#[tauri::command]
pub async fn list_approvals(
    state: State<'_, DesktopState>,
    server_id: String,
) -> Result<Vec<hoplet_api::ApprovalRequest>, String> {
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .get("/api/v1/approvals")
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_approval(
    state: State<'_, DesktopState>,
    server_id: String,
    plan_id: String,
) -> Result<hoplet_api::ApprovalRequest, String> {
    let path = format!("/api/v1/approvals/{}", approval_segment(&plan_id)?);
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.get(&path).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn decide_approval(
    state: State<'_, DesktopState>,
    server_id: String,
    plan_id: String,
    req: hoplet_api::DecideApprovalRequest,
) -> Result<hoplet_api::ApprovalRequest, String> {
    let path = format!("/api/v1/approvals/{}/decide", approval_segment(&plan_id)?);
    let (_, client) = client_for_server(&state, &server_id).await?;
    client
        .post(&path, Some(&req))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_approval_channel(
    state: State<'_, DesktopState>,
    server_id: String,
    channel_id: String,
) -> Result<Option<hoplet_api::ApprovalChannelConfig>, String> {
    let path = approval_channel_path(&channel_id)?;
    let (_, client) = client_for_server(&state, &server_id).await?;
    match client.get(&path).await {
        Ok(config) => Ok(config),
        Err(hoplet_client::ClientError::NotFound(_)) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn save_approval_channel(
    state: State<'_, DesktopState>,
    server_id: String,
    channel_id: String,
    req: hoplet_api::UpdateApprovalChannelRequest,
) -> Result<hoplet_api::ApprovalChannelConfig, String> {
    let path = approval_channel_path(&channel_id)?;
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.put(&path, &req).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn disable_approval_channel(
    state: State<'_, DesktopState>,
    server_id: String,
    channel_id: String,
) -> Result<(), String> {
    let path = approval_channel_path(&channel_id)?;
    let (_, client) = client_for_server(&state, &server_id).await?;
    client.delete(&path).await.map_err(|e| e.to_string())
}
