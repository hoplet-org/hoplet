//! Local-only MCP tool execution and `Workspace` implementation backed by `crate::link`.

use hoplet_api::{SnapshotExportRequest, SnapshotRestoreMode, SnapshotRestoreOptions};
use hoplet_mcp::tools::{Outcome, ProgressSink, ToolContext, Workspace, flag, follow, text};
use serde_json::{Map, Value, json};

use crate::error::{CliError, CliResult};
use crate::link;
use crate::ops;

/// Implements [`Workspace`] on top of the current working directory's `hoplet.toml`
/// and `.hoplet/state.json`.
pub struct LocalWorkspace;

impl Workspace for LocalWorkspace {
    fn read_toml(&self) -> Option<(String, String)> {
        let cwd = std::env::current_dir().ok()?;
        let path = link::find_from(&cwd)?;
        let contents = std::fs::read_to_string(&path).ok()?;
        Some((path.display().to_string(), contents))
    }

    fn base_revision(&self) -> Option<i64> {
        let cwd = std::env::current_dir().ok()?;
        let toml_path = link::find_from(&cwd);
        let dir = toml_path
            .as_deref()
            .and_then(|p| p.parent())
            .unwrap_or(&cwd);
        link::load_state(dir).map(|s| s.base_revision)
    }

    fn write_toml(
        &self,
        server_url: &str,
        project_id: &str,
        head_revision: i64,
        head_hash: &str,
        next_text: &str,
    ) -> CliResult<()> {
        let cwd = std::env::current_dir()?;
        let Some(path) = link::find_from(&cwd) else {
            return Ok(());
        };
        link::atomic_write_toml(&path, next_text, None)?;
        if let Some(dir) = path.parent() {
            link::save_state(
                dir,
                &link::LocalSyncState {
                    server: server_url.to_string(),
                    project_id: project_id.to_string(),
                    base_revision: head_revision,
                    base_hash: head_hash.to_string(),
                    services: std::collections::BTreeMap::new(),
                },
            )?;
        }
        Ok(())
    }
}

/// The passphrase for a snapshot export: the argument, then the environment. A
/// snapshot holds every secret in plain text, so going without has to be asked for.
fn snapshot_passphrase(
    given: Option<&str>,
    env: Option<String>,
    allow_unencrypted: bool,
) -> CliResult<Option<String>> {
    let passphrase = given.map(str::to_owned).or(env).filter(|s| !s.is_empty());
    if passphrase.is_none() && !allow_unencrypted {
        return Err(CliError::message(
            "a snapshot contains secrets, so it needs a passphrase. Ask the person to set \
             HOPLET_SNAPSHOT_PASSPHRASE for `hoplet mcp`, or to agree to allow_unencrypted=true",
        ));
    }
    Ok(passphrase)
}

/// Attempts to execute a `local_only` tool. Returns `None` for shared tools.
pub async fn run_local(
    ctx: &ToolContext<'_>,
    tool: &str,
    args: &Map<String, Value>,
    mut progress: Option<&mut ProgressSink>,
) -> Option<CliResult<Outcome>> {
    let api = ctx.api;
    let res: CliResult<Outcome> = async {
        let value: Value = match tool {
            "deploy_local" => {
                let path_opt = text(args, "path").map(std::path::PathBuf::from);
                let mut target_app: Option<hoplet_api::App> = None;
                let mut preview_url: Option<String> = None;
                let mut preview_name_out: Option<String> = None;

                if let Some(preview_val) = args.get("preview").and_then(Value::as_str) {
                    let start_dir = path_opt.clone().or_else(|| std::env::current_dir().ok());
                    let current_branch = start_dir
                        .as_deref()
                        .and_then(crate::link::read_current_branch);
                    let preview_name = if preview_val.trim().is_empty() {
                        current_branch.clone().unwrap_or_else(|| "preview".into())
                    } else {
                        preview_val.trim().to_owned()
                    };
                    let resolved =
                        ops::apps::resolve_app_or_linked_detailed(api, text(args, "app")).await?;
                    let prev = api
                        .create_app_preview(
                            &resolved.app.id,
                            &hoplet_api::CreatePreviewRequest {
                                preview_name: preview_name.clone(),
                                git_branch: current_branch,
                                image_ref: None,
                                source_dir: None,
                                pr_number: None,
                                defer_deploy: true,
                                ..Default::default()
                            },
                        )
                        .await?;
                    preview_url = prev.url.clone();
                    preview_name_out = Some(prev.preview_name.clone());
                    target_app = Some(api.get_app(&prev.id).await?);
                }

                let binary_args: Vec<String> = args
                    .get("binary_args")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();

                let up_opts = ops::up::UpOptions {
                    path: path_opt,
                    binary: text(args, "binary").map(std::path::PathBuf::from),
                    app: if target_app.is_some() {
                        None
                    } else {
                        text(args, "app").map(str::to_owned)
                    },
                    target_app,
                    project: text(args, "project").map(str::to_owned),
                    remote_build: flag(args, "remote_build", false),
                    local_build: flag(args, "local_build", false),
                    force: flag(args, "force", false),
                    port: args
                        .get("port")
                        .and_then(Value::as_u64)
                        .and_then(|p| u16::try_from(p).ok()),
                    dockerfile: text(args, "dockerfile").map(str::to_owned),
                    health_path: text(args, "health_path").map(str::to_owned),
                    base_image: text(args, "base_image").map(str::to_owned),
                    binary_args,
                };
                let mut step = 0usize;
                let summary = ops::up::execute_up(api, &up_opts, |msg| {
                    step += 1;
                    if let Some(p) = progress.as_deref_mut() {
                        p.notify(step, msg);
                    }
                })
                .await?;

                if summary.mode == "noop" {
                    let mut res = json!({
                        "mode": "noop",
                        "deployment_id": summary.deployment.id,
                        "status": "noop",
                        "app": summary.app.name,
                        "uploaded_assets": 0,
                        "cached_assets": summary.cached_assets,
                        "uploaded_bytes_compressed": 0,
                        "message": "Working tree and hoplet.toml unchanged since last successful deploy; pass force=true to override.",
                    });
                    if let Some(obj) = res.as_object_mut() {
                        if let Some(pn) = preview_name_out {
                            obj.insert("preview_name".into(), Value::String(pn));
                        }
                        if let Some(pu) = preview_url {
                            obj.insert("preview_url".into(), Value::String(pu));
                        }
                    }
                    return Ok(res.into());
                }

                if !flag(args, "wait", true) {
                    let mut res = json!({
                        "mode": summary.mode,
                        "deployment_id": summary.deployment.id,
                        "status": "queued",
                        "app": summary.app.name,
                        "uploaded_assets": summary.uploaded_assets,
                        "cached_assets": summary.cached_assets,
                        "uploaded_bytes_compressed": summary.uploaded_bytes_compressed,
                    });
                    if let Some(obj) = res.as_object_mut() {
                        if let Some(pn) = preview_name_out {
                            obj.insert("preview_name".into(), Value::String(pn));
                        }
                        if let Some(pu) = preview_url {
                            obj.insert("preview_url".into(), Value::String(pu));
                        }
                    }
                    return Ok(res.into());
                }
                let mut outcome = follow(ctx, &summary.app, &summary.deployment.id, progress).await?;
                if let Some(obj) = outcome.value.as_object_mut() {
                    obj.insert("mode".into(), Value::String(summary.mode));
                    obj.insert("uploaded_assets".into(), json!(summary.uploaded_assets));
                    obj.insert("cached_assets".into(), json!(summary.cached_assets));
                    obj.insert(
                        "uploaded_bytes_compressed".into(),
                        json!(summary.uploaded_bytes_compressed),
                    );
                    if let Some(pn) = preview_name_out {
                        obj.insert("preview_name".into(), Value::String(pn));
                    }
                    if let Some(pu) = preview_url {
                        obj.insert("preview_url".into(), Value::String(pu));
                    }
                }
                return Ok(outcome);
            }
            "export_server_snapshot" => {
                let dest = text(args, "out_file")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(std::path::PathBuf::from);
                let passphrase = snapshot_passphrase(
                    text(args, "passphrase"),
                    std::env::var("HOPLET_SNAPSHOT_PASSPHRASE").ok(),
                    flag(args, "allow_unencrypted", false),
                )?;
                let req = SnapshotExportRequest {
                    include_database_dumps: flag(args, "include_databases", true),
                    include_alerts: flag(args, "include_alerts", true),
                    include_github: flag(args, "include_github", false),
                    passphrase,
                };
                let (path, written, encrypted) = api.export_snapshot(&req, dest.as_deref()).await?;
                json!({
                    "server": api.base(),
                    "path": path.display().to_string(),
                    "bytes": written,
                    "encrypted": encrypted,
                })
            }
            "inspect_server_snapshot" => {
                let file = std::path::PathBuf::from(text(args, "file").unwrap_or_default());
                let preview = api
                    .inspect_snapshot(&file, text(args, "passphrase").filter(|s| !s.is_empty()))
                    .await?;
                serde_json::to_value(preview)?
            }
            "restore_server_snapshot" => {
                let file = std::path::PathBuf::from(text(args, "file").unwrap_or_default());
                let mode = match text(args, "mode")
                    .map(|s| s.trim().to_ascii_lowercase())
                    .as_deref()
                {
                    None | Some("") | Some("merge") => SnapshotRestoreMode::Merge,
                    Some("replace") => SnapshotRestoreMode::Replace,
                    Some(other) => {
                        return Err(CliError::message(format!(
                            "invalid mode `{other}`; use `merge` or `replace`"
                        )));
                    }
                };
                let opts = SnapshotRestoreOptions {
                    mode,
                    restore_branding: flag(args, "restore_org", true),
                    restore_alerts: flag(args, "restore_alerts", true),
                    restore_github: flag(args, "restore_github", false),
                    start_databases: flag(args, "restore_databases", true),
                    deploy_running_apps: flag(args, "deploy_apps", true),
                };
                let report = api
                    .restore_snapshot(
                        &file,
                        text(args, "passphrase").filter(|s| !s.is_empty()),
                        &opts,
                    )
                    .await?;
                serde_json::to_value(report)?
            }
            _ => return Ok(Outcome::from(Value::Null)),
        };
        Ok(value.into())
    }
    .await;

    match tool {
        "deploy_local"
        | "export_server_snapshot"
        | "inspect_server_snapshot"
        | "restore_server_snapshot" => Some(res),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_export_needs_a_passphrase_or_explicit_consent() {
        assert!(snapshot_passphrase(None, None, false).is_err());
        assert!(snapshot_passphrase(Some(""), None, false).is_err());
        assert_eq!(snapshot_passphrase(None, None, true).unwrap(), None);
        assert_eq!(
            snapshot_passphrase(None, Some("from-env".into()), true)
                .unwrap()
                .as_deref(),
            Some("from-env")
        );
        assert_eq!(
            snapshot_passphrase(Some("given"), Some("from-env".into()), false)
                .unwrap()
                .as_deref(),
            Some("given")
        );
    }
}
