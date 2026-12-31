//! Hoplet Desktop native Rust core (Tauri 2).
//!
//! Responsibilities:
//! - Multi-server registry & read-only cache (`registry`)
//! - OS Keychain token storage (`keychain`)
//! - Per-server `/api/v1/events` SSE lifecycle + OS notifications (`connection`)
//! - High-throughput Rust log ring buffer, ANSI parser & 60Hz batcher (`log_engine`)
//! - Local `.env` parser/diff (`env_diff`), local Git deploy (`local_git`),
//!   and container terminal WebSocket bridge (`terminal`)
//! - Signed self-update (`updater`)

pub mod commands;
pub mod connection;
pub mod env_diff;
pub mod github_oauth;
pub mod keychain;
pub mod local_git;
pub mod log_engine;
pub mod registry;
pub mod spec_sync;
pub mod telemetry;
pub mod terminal;
pub mod updater;

use std::sync::Arc;
use std::time::Instant;

use tauri::{
    Emitter, Manager,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_notification::{Action, ActionType, NotificationExt};
use tokio::sync::RwLock;

use crate::commands::DesktopState;
use crate::connection::ConnectionManager;
use crate::github_oauth::GithubConnectController;
use crate::keychain::TokenStore;
use crate::log_engine::LogEngine;
use crate::registry::ServerRegistry;
use crate::spec_sync::HopletTomlWatcher;
use crate::terminal::TerminalManager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let started_at = Instant::now();
    use tracing_subscriber::{Layer as _, layer::SubscriberExt as _, util::SubscriberInitExt as _};
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer().with_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| "info,hoplet_desktop_lib=debug".into()),
            ),
        )
        .with(
            hoplet_telemetry::ErrorLayer.with_filter(tracing_subscriber::filter::LevelFilter::WARN),
        )
        .init();
    telemetry::init();

    let (registry, registry_recovery_notice) =
        ServerRegistry::load_or_recover(ServerRegistry::default_path());

    let initial_servers = registry.list().to_vec();
    let registry = Arc::new(RwLock::new(registry));
    let tokens = Arc::new(TokenStore::default());
    if let Some(legacy_path) = tokens.storage_status().legacy_fallback_path {
        tracing::warn!(
            path = %legacy_path,
            "Legacy plaintext token file detected; Hoplet Desktop no longer reads or writes it. Revoke old device tokens on your server and delete the file manually."
        );
    }
    let connections = ConnectionManager::new();
    let logs = LogEngine::new();
    let terminals = TerminalManager::new();
    let github_connect = Arc::new(GithubConnectController::new());
    let hoplet_toml_watcher = HopletTomlWatcher::new();

    let telemetry_registry = Arc::clone(&registry);
    let boot_registry = Arc::clone(&registry);
    let boot_tokens = Arc::clone(&tokens);
    let boot_connections = Arc::clone(&connections);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater::DesktopUpdater::default())
        .manage(DesktopState {
            started_at,
            registry,
            registry_recovery_notice,
            tokens,
            connections,
            logs,
            terminals,
            github_connect,
            hoplet_toml_watcher,
            local_builds: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
        })
        .setup(move |app| {
            tauri::async_runtime::spawn(telemetry::worker(telemetry_registry));

            // System tray / menu-bar icon with Show & Quit actions (§8).
            if let Ok(show_item) = MenuItem::with_id(app, "show", "Show Hoplet Desktop", true, None::<&str>)
                && let Ok(quit_item) = MenuItem::with_id(app, "quit", "Quit Hoplet", true, None::<&str>)
                && let Ok(menu) = Menu::with_items(app, &[&show_item, &quit_item])
            {
                let mut builder = TrayIconBuilder::with_id("hoplet-tray")
                    .tooltip("Hoplet Desktop")
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "show" => {
                            if let Some(win) = app.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                        "quit" => app.exit(0),
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            let app = tray.app_handle();
                            if let Some(win) = app.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                    });
                if let Some(icon) = app.default_window_icon() {
                    builder = builder.icon(icon.clone());
                }
                let _ = builder.build(app);
            }

            // Start lightweight /api/v1/events SSE watchers for every paired server.
            let handle = app.handle().clone();
            let reminder_handle = app.handle().clone();
            let reminder_registry = Arc::clone(&boot_registry);
            tauri::async_runtime::spawn(async move {
                for entry in initial_servers {
                    boot_connections
                        .ensure_watcher(
                            handle.clone(),
                            entry,
                            Arc::clone(&boot_tokens),
                            Arc::clone(&boot_registry),
                        )
                        .await;
                }
            });

            // Register click/action handling for backup reminder OS notifications so clicking
            // the notification or its action focuses the app and navigates to Settings -> Backup.
            let _ = app.notification().register_action_types(vec![
                ActionType::builder("hoplet-backup-reminder")
                    .actions(vec![Action::builder("open-backup", "Back up now").build()])
                    .build(),
            ]);
            let click_handle = app.handle().clone();
            let _ = app.notification().on_action(move |performed| {
                let Some(notif) = performed.notification() else {
                    return;
                };
                let kind = notif.extra().get("kind").and_then(|v| v.as_str());
                let event = match kind {
                    Some("backup-reminder") => "hoplet://backup-reminder-open",
                    Some("approval") => "hoplet://approval-open",
                    _ => return,
                };
                let plan_id = notif
                    .extra()
                    .get("plan_id")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let server_id = notif
                    .extra()
                    .get("server_id")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                if let Some(w) = click_handle.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
                if let Some(sid) = server_id {
                    let _ = click_handle.emit(
                        event,
                        serde_json::json!({ "server_id": sid, "plan_id": plan_id }),
                    );
                }
            });

            // Periodic snapshot backup reminder ticker: checks shortly after startup, then every 15 minutes.
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(15 * 60));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    ticker.tick().await;
                    let now = time::OffsetDateTime::now_utc();
                    let due_servers: Vec<(String, String, u32, Option<String>)> = {
                        let reg = reminder_registry.read().await;
                        reg.list()
                            .iter()
                            .filter(|s| s.backup_reminder.should_notify(now))
                            .map(|s| {
                                (
                                    s.id.clone(),
                                    s.name.clone(),
                                    s.backup_reminder.interval_days,
                                    s.backup_reminder.last_snapshot_at.clone(),
                                )
                            })
                            .collect()
                    };
                    for (server_id, server_name, interval_days, last_snapshot_at) in due_servers {
                        let body = match &last_snapshot_at {
                            Some(_) => format!(
                                "It has been more than {interval_days} day(s) since your last snapshot backup of {server_name}."
                            ),
                            None => format!(
                                "Time to download your first full snapshot backup of {server_name}."
                            ),
                        };
                        let _ = reminder_handle
                            .notification()
                            .builder()
                            .title(format!("Hoplet Backup Reminder · {server_name}"))
                            .body(&body)
                            .action_type_id("hoplet-backup-reminder")
                            .extra("kind", "backup-reminder")
                            .extra("server_id", &server_id)
                            .show();
                        let _ = reminder_handle.emit(
                            "hoplet://backup-reminder-due",
                            serde_json::json!({
                                "server_id": server_id,
                                "server_name": server_name,
                                "interval_days": interval_days,
                                "last_snapshot_at": last_snapshot_at,
                            }),
                        );
                        let _ = reminder_registry
                            .write()
                            .await
                            .mark_reminder_notified(&server_id);
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_servers,
            commands::probe_server,
            commands::init_server_setup,
            commands::pair_server,
            commands::login_server,
            commands::select_server,
            commands::remove_server,
            commands::reorder_servers,
            commands::update_server,
            commands::update_server_tls_pin,
            commands::reconnect_server,
            commands::set_notifications_enabled,
            telemetry::get_telemetry,
            telemetry::set_telemetry,
            telemetry::telemetry_notice_shown,
            telemetry::preview_telemetry,
            telemetry::telemetry_count,
            commands::get_server_snapshot,
            commands::get_app_detail,
            commands::create_project,
            commands::update_project,
            commands::delete_project,
            commands::create_app,
            commands::update_app,
            commands::delete_app,
            commands::app_action,
            commands::rollback_deployment,
            commands::cancel_deployment,
            commands::add_domain,
            commands::delete_domain,
            commands::list_compose_services,
            commands::compose_service_action,
            commands::get_compose_file,
            commands::list_database_engines,
            commands::create_database,
            commands::delete_database,
            commands::database_action,
            commands::reveal_database,
            commands::list_backups,
            commands::create_backup,
            commands::restore_backup,
            commands::delete_backup,
            commands::backup_storage,
            commands::connect_backup_storage,
            commands::check_backup_storage,
            commands::reveal_backup_recovery_key,
            commands::disconnect_backup_storage,
            commands::list_offsite_copies,
            commands::delete_offsite_copy,
            commands::import_backup,
            commands::get_server_settings,
            commands::query_audit,
            commands::update_organization,
            commands::add_member,
            commands::update_member,
            commands::remove_member,
            commands::reset_member_password,
            commands::create_alert_channel,
            commands::update_alert_channel,
            commands::test_alert_channel,
            commands::delete_alert_channel,
            commands::list_approvals,
            commands::get_approval,
            commands::decide_approval,
            commands::get_approval_channel,
            commands::save_approval_channel,
            commands::disable_approval_channel,
            commands::list_webhooks,
            commands::create_webhook,
            commands::update_webhook,
            commands::delete_webhook,
            commands::test_webhook,
            commands::list_webhook_deliveries,
            commands::create_token,
            commands::revoke_token,
            commands::get_github_status,
            commands::list_github_repos,
            commands::list_github_branches,
            commands::connect_github_app,
            commands::cancel_github_connect,
            commands::disconnect_github,
            commands::list_devices,
            commands::create_pairing_code,
            commands::revoke_device,
            commands::list_machines,
            commands::create_machine,
            commands::invite_machine,
            commands::drain_machine,
            commands::resume_machine,
            commands::revoke_machine,
            commands::list_machine_projects,
            commands::set_machine_grant,
            commands::get_machine_gateway,
            commands::approve_machine_gateway,
            commands::withdraw_machine_gateway,
            commands::start_app_logs,
            commands::start_deploy_logs,
            commands::start_log_benchmark,
            commands::stop_log_stream,
            commands::query_log_buffer,
            commands::get_perf_diagnostics,
            commands::get_app_info,
            updater::check_desktop_updates,
            updater::download_desktop_update,
            updater::install_desktop_update,
            commands::set_env_var,
            commands::reveal_env_var,
            commands::delete_env_var,
            commands::preview_env_diff,
            commands::apply_env_diff,
            commands::discover_local_repos,
            commands::get_default_scan_roots,
            commands::inspect_local_git,
            commands::inspect_local_git_diff,
            commands::cancel_local_build,
            commands::deploy_local_git,
            commands::deploy_local_binary_cmd,
            commands::check_local_build_env,
            commands::build_and_deploy_local_git,
            commands::build_and_deploy_git_local_cmd,
            commands::open_terminal,
            commands::write_terminal,
            commands::resize_terminal,
            commands::close_terminal,
            commands::get_metrics,
            commands::get_app_environment,
            commands::set_app_environment,
            commands::get_app_webhook,
            commands::rotate_app_webhook,
            commands::download_backup,
            commands::upload_org_logo,
            commands::delete_org_logo,
            commands::fetch_media_data_url,
            commands::fetch_external_image_data_url,
            commands::get_me,
            commands::list_sessions,
            commands::revoke_session,
            commands::update_profile,
            commands::upload_avatar,
            commands::delete_avatar,
            commands::change_password,
            commands::get_totp_status,
            commands::totp_setup,
            commands::totp_enable,
            commands::totp_disable,
            commands::totp_regenerate_recovery_codes,
            commands::save_text_file,
            commands::export_server_snapshot,
            commands::inspect_server_snapshot,
            commands::restore_server_snapshot,
            commands::get_snapshot_restore_status,
            commands::set_backup_reminder,
            commands::snooze_backup_reminder,
            commands::detect_local_folder,
            commands::read_local_hoplet_toml,
            commands::write_local_hoplet_toml,
            commands::patch_local_hoplet_toml,
            commands::start_hoplet_toml_watch,
            commands::get_project_spec,
            commands::list_spec_revisions,
            commands::get_spec_revision,
            commands::plan_project_spec,
            commands::merge_project_spec,
            commands::apply_project_spec,
            commands::list_spec_plans,
            commands::approve_spec_plan,
            commands::approve_and_apply_spec_plan,
            commands::reject_spec_plan,
            commands::get_project_drift,
            commands::get_system_budget,
            commands::get_mcp_policy,
            commands::set_mcp_policy,
            commands::get_remote_mcp,
            commands::set_remote_mcp,
            commands::list_mcp_connections,
            commands::update_mcp_connection,
            commands::revoke_mcp_connection,
            commands::set_dashboard_access,
            commands::set_dashboard_domain,
            commands::list_project_secrets,
            commands::put_project_secret,
            commands::delete_project_secret,
            commands::reveal_project_secret,
            commands::list_app_previews,
            commands::create_app_preview,
            commands::extend_preview,
            commands::delete_app_preview,
            commands::wake_app,
            commands::list_adoptable_containers,
            commands::preview_adopt,
            commands::execute_adopt,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Hoplet Desktop");
}
