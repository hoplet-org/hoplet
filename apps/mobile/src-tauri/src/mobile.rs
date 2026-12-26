use super::{origin, valid_target};
use hoplet_api::ExchangePairingRequest;
use hoplet_client::{Client, ClientError, ClientOptions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tauri_plugin_keystore::{KeystoreExt, RetrieveRequest, StoreRequest};
use tokio::{
    sync::Mutex,
    time::{Duration, timeout},
};

const KEY: &str = "org.hoplet.mobile.servers.v1";
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Serialize, Deserialize)]
struct Server {
    id: String,
    name: String,
    url: String,
    pin: Option<String>,
    role: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Account {
    server: Server,
    secret: String,
    #[serde(skip)]
    transport: Option<Client>,
}

// Only the native process sees credentials. Serialize unlocks and commit changes
// to the in-memory session only after the OS has accepted the new vault.
#[derive(Default)]
struct Vault(Mutex<Option<Vec<Account>>>);

fn locked(_: impl std::fmt::Display) -> String {
    "Could not unlock secure storage. Check biometric enrollment and try again.".into()
}
async fn save(app: &AppHandle, accounts: &[Account]) -> Result<()> {
    app.keystore()
        .store(StoreRequest {
            key: KEY.into(),
            value: serde_json::to_string(accounts).map_err(locked)?,
            prompt: None,
        })
        .await
        .map_err(locked)
}

#[tauri::command]
async fn servers(app: AppHandle, vault: State<'_, Vault>) -> Result<Vec<Server>> {
    let mut guard = vault.0.lock().await;
    if guard.is_none() {
        let response = app
            .keystore()
            .retrieve(RetrieveRequest {
                key: KEY.into(),
                prompt: None,
            })
            .await
            .map_err(locked)?;
        *guard =
            Some(serde_json::from_str(response.value.as_deref().unwrap_or("[]")).map_err(locked)?);
    }
    Ok(guard.iter().flatten().map(|a| a.server.clone()).collect())
}

fn error(e: ClientError) -> String {
    match e {
        ClientError::Auth(_) | ClientError::Api { status: 401, .. } => "revoked".into(),
        ClientError::TlsPinMismatch { .. } => "pin_changed".into(),
        _ => e.to_string(),
    }
}
fn client(server: &Server, token: Option<String>) -> Result<Client> {
    let mut opts = ClientOptions::new(origin(&server.url)?);
    opts.token = token;
    opts.pinned_tls_sha256 = server.pin.clone();
    opts.user_agent = concat!("hoplet-mobile/", env!("CARGO_PKG_VERSION")).into();
    Client::build(opts).map_err(error)
}
async fn connected(vault: &Vault, id: &str) -> Result<Client> {
    let mut guard = vault.0.lock().await;
    let a = guard
        .iter_mut()
        .flatten()
        .find(|a| a.server.id == id)
        .ok_or("Server unavailable")?;
    if let Some(c) = &a.transport {
        return Ok(c.clone());
    }
    let c = client(&a.server, Some(a.secret.clone()))?;
    a.transport = Some(c.clone());
    Ok(c)
}
fn elapsed(_: tokio::time::error::Elapsed) -> String {
    "Connection timed out. Check your network or VPN.".into()
}

#[tauri::command]
async fn probe(url: String) -> Result<Option<String>> {
    let tls = timeout(
        Duration::from_secs(15),
        hoplet_client::probe_tls(&origin(&url)?),
    )
    .await
    .map_err(elapsed)?
    .map_err(|e| e.to_string())?;
    if tls.trusted_by_roots {
        Ok(None)
    } else {
        tls.fingerprint_sha256
            .map(Some)
            .ok_or("Missing certificate".into())
    }
}

#[tauri::command]
async fn pair(
    app: AppHandle,
    vault: State<'_, Vault>,
    url: String,
    code: String,
    name: String,
    device_name: String,
    replace_id: Option<String>,
    pin: Option<String>,
) -> Result<Server> {
    let url = origin(&url)?;
    let mut guard = vault.0.lock().await;
    let mut accounts = guard.clone().ok_or("Unlock servers first")?;
    if let Some(old) = replace_id {
        accounts.retain(|a| a.server.id != old);
    }
    if accounts.iter().any(|a| a.server.url == url) {
        return Err("Server already paired. Forget it before pairing again.".into());
    }
    if device_name.trim().is_empty() || code.trim().is_empty() {
        return Err("Enter the device name and code".into());
    }
    let mut server = Server {
        id: uuid::Uuid::now_v7().to_string(),
        name: name.trim().into(),
        url,
        pin,
        role: String::new(),
    };
    let c = client(&server, None)?;
    let meta = timeout(Duration::from_secs(12), c.meta())
        .await
        .map_err(elapsed)?
        .map_err(error)?;
    if meta.api_version < hoplet_client::MIN_API_VERSION {
        return Err("Upgrade this Hoplet server before pairing.".into());
    }
    let paired = timeout(
        Duration::from_secs(20),
        c.exchange_pairing(&ExchangePairingRequest {
            code: code.trim().into(),
            device_name: device_name.trim().into(),
        }),
    )
    .await
    .map_err(elapsed)?
    .map_err(|e| e.to_string())?;
    server.role = paired.role.as_str().into();
    if server.name.is_empty() {
        server.name = paired.org.name;
    }
    accounts.push(Account {
        server: server.clone(),
        secret: paired.secret.clone(),
        transport: None,
    });
    if let Err(reason) = save(&app, &accounts).await {
        if let Ok(c) = client(&server, Some(paired.secret)) {
            let _ = timeout(Duration::from_secs(5), c.revoke_device(&paired.token.id)).await;
        }
        return Err(format!(
            "{reason} Check paired devices in the dashboard and revoke any unused entry."
        ));
    }
    *guard = Some(accounts);
    Ok(server)
}

#[tauri::command]
async fn forget(app: AppHandle, vault: State<'_, Vault>, id: String) -> Result<()> {
    let mut guard = vault.0.lock().await;
    let mut accounts = guard.clone().ok_or("Unlock servers first")?;
    accounts.retain(|a| a.server.id != id);
    save(&app, &accounts).await?;
    *guard = Some(accounts);
    Ok(())
}

#[tauri::command]
async fn snapshot(vault: State<'_, Vault>, id: String) -> Result<serde_json::Value> {
    let c = connected(&vault, &id).await?;
    let (apps, dbs, system) = timeout(Duration::from_secs(18), async {
        tokio::join!(c.list_apps(None), c.list_databases(), c.system())
    })
    .await
    .map_err(elapsed)?;
    let system = match system {
        Ok(s) => Some(s),
        Err(ClientError::Api { status: 403, .. } | ClientError::NotFound(_)) => None,
        Err(e) => return Err(error(e)),
    };
    // Keep configuration, repository URLs and database credentials out of the webview.
    let apps: Vec<_> = apps
        .map_err(error)?
        .into_iter()
        .map(|a| {
            serde_json::json!({
                "id":a.id, "project_name":a.project_name, "name":a.name, "status":a.status,
                "port":a.port, "memory_mb":a.memory_mb, "primary_url":a.primary_url,
                "git_branch":a.git_branch, "last_crash":a.last_crash
            })
        })
        .collect();
    let databases: Vec<_> = dbs
        .map_err(error)?
        .into_iter()
        .map(|d| {
            serde_json::json!({
                "id":d.id, "project_name":d.project_name, "name":d.name, "engine":d.engine,
                "version":d.version, "status":d.status, "error":d.error
            })
        })
        .collect();
    let system = system.map(|s| {
        serde_json::json!({
            "version":s.version, "proxy_ready":s.proxy_ready, "cpu_percent":s.cpu_percent,
            "memory_used":s.memory_used, "memory_total":s.memory_total, "disk_used":s.disk_used,
            "disk_total":s.disk_total, "apps_running":s.apps_running, "apps_total":s.apps_total
        })
    });
    Ok(serde_json::json!({"apps":apps,"databases":databases,"system":system}))
}

#[tauri::command]
async fn action(
    vault: State<'_, Vault>,
    id: String,
    kind: String,
    target: String,
    operation: String,
) -> Result<()> {
    if !valid_target(&target) {
        return Err("Invalid resource".into());
    }
    let c = connected(&vault, &id).await?;
    timeout(Duration::from_secs(45), async {
        match (kind.as_str(), operation.as_str()) {
            ("app", "start") => c.start_app(&target).await.map(|_| ()),
            ("app", "stop") => c.stop_app(&target).await.map(|_| ()),
            ("app", "restart") => c.restart_app(&target).await.map(|_| ()),
            ("database", "start") => c.start_database(&target).await.map(|_| ()),
            ("database", "stop") => c.stop_database(&target).await.map(|_| ()),
            _ => return Err("Unsupported action".into()),
        }
        .map_err(error)
    })
    .await
    .map_err(|_| "Request timed out. Refresh to check the result before retrying.")?
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_keystore::init())
        .plugin(tauri_plugin_barcode_scanner::init())
        .manage(Vault::default())
        .invoke_handler(tauri::generate_handler![
            servers, probe, pair, forget, snapshot, action
        ])
        .run(tauri::generate_context!())
        .expect("Failed to start Hoplet");
}
