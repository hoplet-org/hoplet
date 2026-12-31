//! `hoplet snapshot download|inspect|restore|status` — full portable server snapshots.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::time::Instant;

use clap::{Args, Subcommand, ValueEnum};
use hoplet_api::{
    SnapshotDatabaseDumpState, SnapshotExportRequest, SnapshotInspectResult, SnapshotRestoreMode,
    SnapshotRestoreOptions, SnapshotRestoreReport,
};
use hoplet_client::SnapshotExportProgress;
use serde_json::json;

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::output::{OutputOpts, bytes, confirm, print_structured, style_status, table};

#[derive(Args)]
pub struct SnapshotArgs {
    /// Target a specific Hoplet server context or URL (overrides default context).
    #[arg(long)]
    pub node: Option<String>,
    #[command(subcommand)]
    pub command: SnapshotCommand,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum CliRestoreMode {
    Merge,
    Replace,
}

impl From<CliRestoreMode> for SnapshotRestoreMode {
    fn from(m: CliRestoreMode) -> Self {
        match m {
            CliRestoreMode::Merge => SnapshotRestoreMode::Merge,
            CliRestoreMode::Replace => SnapshotRestoreMode::Replace,
        }
    }
}

#[derive(Subcommand)]
pub enum SnapshotCommand {
    /// Download a server snapshot. App volume contents are excluded.
    Download {
        /// Destination file path (defaults to the server-suggested filename).
        #[arg(long, short = 'f')]
        out_file: Option<PathBuf>,
        /// Encrypt the snapshot with this passphrase. Prompts for one when omitted on a terminal.
        #[arg(long, env = "HOPLET_SNAPSHOT_PASSPHRASE", value_parser = clap::builder::NonEmptyStringValueParser::new())]
        passphrase: Option<String>,
        /// Save without encryption. Anyone with the file can read every secret in it.
        #[arg(long)]
        unencrypted: bool,
        /// Skip live database dumps (configuration & secrets only).
        #[arg(long)]
        no_databases: bool,
        /// Exclude alert channels & webhook targets.
        #[arg(long)]
        no_alerts: bool,
        /// Include the organization's GitHub App private key & installation.
        #[arg(long)]
        include_github: bool,
    },
    /// Inspect a local snapshot archive against the target server without modifying anything.
    Inspect {
        /// Path to the `.hoplet-snapshot.tar.zst` or `.enc` file.
        file: PathBuf,
        /// Passphrase for encrypted snapshots.
        #[arg(long, env = "HOPLET_SNAPSHOT_PASSPHRASE")]
        passphrase: Option<String>,
    },
    /// Restore a local snapshot archive onto the target Hoplet server.
    Restore {
        /// Path to the `.hoplet-snapshot.tar.zst` or `.enc` file.
        file: PathBuf,
        /// Merge safely (skip existing name/slug conflicts) or delete all existing target projects, apps, and databases before restoring.
        #[arg(long, value_enum, default_value = "merge")]
        mode: CliRestoreMode,
        /// Passphrase for encrypted snapshots.
        #[arg(long, env = "HOPLET_SNAPSHOT_PASSPHRASE")]
        passphrase: Option<String>,
        /// Skip updating organization branding/logo.
        #[arg(long)]
        no_branding: bool,
        /// Do not start databases or auto-import database dumps (included dumps are still saved as ready backups).
        #[arg(long)]
        no_databases: bool,
        /// Skip restoring alert channels (in Replace mode, also keeps existing target alert channels).
        #[arg(long)]
        no_alerts: bool,
        /// Opt in to restore GitHub App configuration if present in the snapshot (replaces target GitHub App even in Merge mode).
        #[arg(long)]
        restore_github: bool,
        /// Do not automatically queue deployments for previously running apps.
        #[arg(long)]
        no_deploy: bool,
    },
    /// Check asynchronous database dump import and app deployment outcomes for a snapshot restore.
    Status {
        /// Restore ID returned by `hoplet snapshot restore`.
        restore_id: String,
    },
}

fn format_target_label(preview: &SnapshotInspectResult, target_url: &str) -> String {
    if preview.target_org_name.is_empty() {
        target_url.to_string()
    } else {
        format!("`{}` ({target_url})", preview.target_org_name)
    }
}

fn format_restore_confirmation(
    preview: &SnapshotInspectResult,
    target_url: &str,
    opts: &SnapshotRestoreOptions,
) -> String {
    let target_label = format_target_label(preview, target_url);
    let mut lines = Vec::new();
    if let Some(url) = &preview.source_url {
        lines.push(format!("Source dashboard: {url}"));
    }
    match opts.mode {
        SnapshotRestoreMode::Replace => {
            let alert_clause = if opts.restore_alerts {
                format!(
                    ", and all {} existing alert channel{}",
                    preview.target_alert_channel_count,
                    if preview.target_alert_channel_count == 1 {
                        ""
                    } else {
                        "s"
                    }
                )
            } else {
                " (existing alert channels will be kept)".into()
            };
            lines.push(format!(
                "REPLACE mode will DELETE ALL existing projects, apps, and databases{alert_clause} on {target_label} and tear down their containers and owned volumes after the import commits. Source: `{}` ({} projects, {} apps, {} databases).",
                preview.source_org_name,
                preview.projects.len(),
                preview.apps.len(),
                preview.databases.len(),
            ));
            let target_only_total = preview.target_only_projects.len()
                + preview.target_only_apps.len()
                + preview.target_only_databases.len();
            if target_only_total > 0 {
                let mut parts = Vec::new();
                if !preview.target_only_projects.is_empty() {
                    let names: Vec<&str> = preview
                        .target_only_projects
                        .iter()
                        .take(5)
                        .map(|p| p.slug.as_str())
                        .collect();
                    parts.push(format!(
                        "{} project(s): {}",
                        preview.target_only_projects.len(),
                        names.join(", ")
                    ));
                }
                if !preview.target_only_apps.is_empty() {
                    let names: Vec<String> = preview
                        .target_only_apps
                        .iter()
                        .take(5)
                        .map(|a| match &a.project_slug {
                            Some(ps) => format!("{ps}/{}", a.name),
                            None => a.name.clone(),
                        })
                        .collect();
                    parts.push(format!(
                        "{} app(s): {}",
                        preview.target_only_apps.len(),
                        names.join(", ")
                    ));
                }
                if !preview.target_only_databases.is_empty() {
                    let names: Vec<String> = preview
                        .target_only_databases
                        .iter()
                        .take(5)
                        .map(|d| match &d.project_slug {
                            Some(ps) => format!("{ps}/{}", d.name),
                            None => d.name.clone(),
                        })
                        .collect();
                    parts.push(format!(
                        "{} database(s): {}",
                        preview.target_only_databases.len(),
                        names.join(", ")
                    ));
                }
                lines.push(format!(
                    "Target-only resources that will be permanently removed: {}.",
                    parts.join("; ")
                ));
            }
            if opts.restore_github && preview.has_github_app {
                lines.push(
                    "Target GitHub App integration will be replaced by the snapshot's GitHub App."
                        .into(),
                );
            }
            lines.push("Target users, sessions, and paired devices are preserved.".into());
            lines.push(format!("Proceed with REPLACE restore onto {target_label}?"));
        }
        SnapshotRestoreMode::Merge => {
            lines.push(format!(
                "MERGE snapshot from `{}` ({} projects, {} apps, {} databases) onto {target_label}.",
                preview.source_org_name,
                preview.projects.len(),
                preview.apps.len(),
                preview.databases.len(),
            ));
            let proj_conflicts = preview
                .projects
                .iter()
                .filter(|p| p.exists_on_target)
                .count();
            let app_conflicts = preview.apps.iter().filter(|a| a.exists_on_target).count();
            let db_conflicts = preview
                .databases
                .iter()
                .filter(|d| d.exists_on_target)
                .count();
            if proj_conflicts + app_conflicts + db_conflicts + preview.project_secret_conflicts > 0
            {
                lines.push(format!(
                    "Conflicts skipped (missing items inside matching projects will still be added): {} project(s), {} app(s), {} database(s), {} vault secret(s).",
                    proj_conflicts, app_conflicts, db_conflicts, preview.project_secret_conflicts
                ));
            }
            if opts.restore_branding && !preview.branding_changes.is_empty() {
                lines.push(format!(
                    "Branding updates to apply: {}.",
                    preview.branding_changes.join("; ")
                ));
            }
            if opts.restore_alerts && !preview.alert_channels.is_empty() {
                let added = preview
                    .alert_channels
                    .iter()
                    .filter(|c| !c.exists_on_target)
                    .count();
                let skipped = preview.alert_channels.len().saturating_sub(added);
                lines.push(format!(
                    "Alert channels: {added} new added, {skipped} existing skipped."
                ));
            }
            if opts.restore_github && preview.has_github_app {
                lines.push(
                    "GitHub App: snapshot integration will REPLACE the target server's GitHub App even in Merge mode."
                        .into(),
                );
            }
            lines.push(format!("Proceed with MERGE restore onto {target_label}?"));
        }
    }
    lines.join("\n")
}

fn dump_state_label(state: SnapshotDatabaseDumpState) -> &'static str {
    match state {
        SnapshotDatabaseDumpState::NoDump => "no dump",
        SnapshotDatabaseDumpState::SkippedExisting => "skipped",
        SnapshotDatabaseDumpState::Scheduled => "scheduled",
        SnapshotDatabaseDumpState::Importing => "importing",
        SnapshotDatabaseDumpState::Imported => "imported",
        SnapshotDatabaseDumpState::Failed => "failed",
        SnapshotDatabaseDumpState::StagedUnscheduled => "staged (not imported)",
        SnapshotDatabaseDumpState::UnsupportedEngine => "unsupported (redis)",
    }
}

fn print_restore_report_human(server_url: &str, report: &SnapshotRestoreReport) {
    println!(
        "Restored onto {server_url}: {} projects (+{} skipped), {} vault secrets (+{} skipped), {} apps (+{} skipped, {} deploys queued), {} databases (+{} skipped, {} dumps scheduled, {} unscheduled, {} imported, {} failed), {} alerts (+{} skipped)",
        report.projects_created,
        report.projects_skipped,
        report.project_secrets_restored,
        report.project_secrets_skipped,
        report.apps_created,
        report.apps_skipped,
        report.apps_deployments_queued,
        report.databases_created,
        report.databases_skipped,
        report.database_dumps_scheduled,
        report.database_dumps_unscheduled,
        report.database_dumps_succeeded,
        report.database_dumps_failed,
        report.alerts_created,
        report.alerts_skipped,
    );
    if let Some(rid) = &report.restore_id {
        println!("Restore ID: {rid}");
    }
    if !report.database_outcomes.is_empty() {
        println!("\nDatabase dump outcomes:");
        for db in &report.database_outcomes {
            let state = style_status(dump_state_label(db.dump_state));
            let mut detail = format!(
                "  - {}/{} ({}): {state}",
                db.project_slug,
                db.name,
                db.engine.as_str()
            );
            if db.dump_state == SnapshotDatabaseDumpState::StagedUnscheduled
                && let Some(bk_id) = &db.staged_backup_id
            {
                detail.push_str(&format!(
                    " — saved as backup {bk_id}; start database then run `hoplet backups restore {bk_id}`"
                ));
            } else if db.dump_state == SnapshotDatabaseDumpState::Failed {
                if let Some(err) = &db.error {
                    detail.push_str(&format!(" — {err}"));
                }
                if let Some(bk_id) = &db.staged_backup_id {
                    detail.push_str(&format!(" (retry: `hoplet backups restore {bk_id}`)"));
                }
            } else if let Some(err) = &db.error {
                detail.push_str(&format!(" — {err}"));
            }
            println!("{detail}");
        }
    }
    if !report.app_deployments.is_empty() {
        println!("\nApp deployments:");
        for dep in &report.app_deployments {
            let status = style_status(&dep.status);
            let mut line = format!("  - {}/{}: {status}", dep.project_slug, dep.name);
            if let Some(id) = &dep.deployment_id {
                line.push_str(&format!(" (deployment {id})"));
            }
            if let Some(err) = &dep.error {
                line.push_str(&format!(" — {err}"));
            }
            println!("{line}");
        }
    }
    let has_pending = report.database_outcomes.iter().any(|d| {
        matches!(
            d.dump_state,
            SnapshotDatabaseDumpState::Scheduled | SnapshotDatabaseDumpState::Importing
        )
    }) || report
        .app_deployments
        .iter()
        .any(|a| matches!(a.status.as_str(), "queued" | "building" | "deploying"));
    if has_pending && let Some(rid) = &report.restore_id {
        println!("\nCheck async progress with: hoplet snapshot status {rid}");
    }
    for w in &report.warnings {
        println!("  warning: {w}");
    }
}

/// The passphrase to encrypt an export with. A snapshot holds every secret in
/// plain text, so leaving encryption out has to be a decision, not a default.
fn export_passphrase(given: Option<String>, unencrypted: bool) -> CliResult<Option<String>> {
    if unencrypted {
        eprintln!(
            "Warning: this snapshot is not encrypted. Anyone with the file can read your secrets."
        );
        return Ok(None);
    }
    if let Some(passphrase) = given.filter(|s| !s.is_empty()) {
        return Ok(Some(passphrase));
    }
    let term = console::Term::stderr();
    if !std::io::stdin().is_terminal() || !term.is_term() {
        return Err(CliError::message(
            "a snapshot contains your secrets, so it needs a passphrase. Set HOPLET_SNAPSHOT_PASSPHRASE, \
             or pass --unencrypted to save it without one",
        ));
    }
    let ask = |prompt: &str| -> CliResult<String> {
        eprint!("{prompt}: ");
        std::io::stderr().flush().ok();
        term.read_secure_line()
            .map_err(|e| CliError::message(format!("could not read the passphrase: {e}")))
    };
    eprintln!("Choose a passphrase. You need it to restore, and it cannot be recovered.");
    let first = ask("Passphrase")?;
    if first.is_empty() {
        return Err(CliError::message(
            "the passphrase is empty. Pass --unencrypted to save without one",
        ));
    }
    if ask("Repeat passphrase")? != first {
        return Err(CliError::message("the passphrases do not match"));
    }
    Ok(Some(first))
}

pub async fn run(api: &Client, args: SnapshotArgs, out: OutputOpts) -> CliResult<()> {
    match args.command {
        SnapshotCommand::Download {
            out_file,
            passphrase,
            unencrypted,
            no_databases,
            no_alerts,
            include_github,
        } => {
            eprintln!(
                "Warning: App volume contents are excluded. Back up uploads and SQLite files separately. Snapshots with app mounts cannot be restored."
            );
            let passphrase = export_passphrase(passphrase, unencrypted)?;
            let req = SnapshotExportRequest {
                include_database_dumps: !no_databases,
                include_alerts: !no_alerts,
                include_github,
                passphrase,
            };
            let show_progress =
                !out.is_structured() && !out.is_name() && std::io::stderr().is_terminal();
            let base = api.base().to_owned();
            let mut last_draw = Instant::now();
            let (path, written, encrypted) = api
                .export_snapshot_with_progress(&req, out_file.as_deref(), |phase| {
                    if !show_progress {
                        return;
                    }
                    let mut err = std::io::stderr();
                    match phase {
                        SnapshotExportProgress::Preparing => {
                            let _ = write!(err, "\rPreparing server snapshot on {base}…");
                            let _ = err.flush();
                        }
                        SnapshotExportProgress::Downloading {
                            bytes: written,
                            total_bytes,
                        } => {
                            if written > 0
                                && last_draw.elapsed().as_millis() < 100
                                && total_bytes.is_none_or(|t| written < t)
                            {
                                return;
                            }
                            last_draw = Instant::now();
                            match total_bytes {
                                Some(total) if total > 0 => {
                                    let pct = ((written as f64 / total as f64) * 100.0).min(100.0);
                                    let _ = write!(
                                        err,
                                        "\r\x1b[2KDownloading snapshot: {} / {} ({pct:.0}%)",
                                        bytes(written),
                                        bytes(total)
                                    );
                                }
                                _ => {
                                    let _ = write!(
                                        err,
                                        "\r\x1b[2KDownloading snapshot: {}",
                                        bytes(written)
                                    );
                                }
                            }
                            let _ = err.flush();
                        }
                        SnapshotExportProgress::Complete { .. } => {
                            let _ = write!(err, "\r\x1b[2K");
                            let _ = err.flush();
                        }
                    }
                })
                .await?;
            if out.is_structured() {
                return print_structured(
                    &json!({
                        "path": path.display().to_string(),
                        "bytes": written,
                        "encrypted": encrypted,
                        "server": api.base(),
                    }),
                    out.format,
                );
            }
            if out.is_name() {
                println!("{}", path.display());
                return Ok(());
            }
            let enc = if encrypted { " (encrypted)" } else { "" };
            println!(
                "Saved server snapshot {} ({}){enc}",
                path.display(),
                bytes(written)
            );
        }
        SnapshotCommand::Inspect { file, passphrase } => {
            let preview = api.inspect_snapshot(&file, passphrase.as_deref()).await?;
            if out.is_structured() {
                return print_structured(&preview, out.format);
            }
            if out.is_name() {
                println!("{}", preview.source_org_name);
                return Ok(());
            }
            let target_label = format_target_label(&preview, api.base());
            println!(
                "Snapshot v{} · Source: {} -> Target: {target_label} · Created: {} · Server v{} · Encrypted: {}",
                preview.format_version,
                preview.source_org_name,
                preview.created_at,
                preview.hoplet_version,
                if preview.encrypted { "yes" } else { "no" },
            );
            if let Some(url) = &preview.source_url {
                println!("Source dashboard: {url}");
            }
            let proj_conflicts = preview
                .projects
                .iter()
                .filter(|p| p.exists_on_target)
                .count();
            let app_conflicts = preview.apps.iter().filter(|a| a.exists_on_target).count();
            let db_conflicts = preview
                .databases
                .iter()
                .filter(|d| d.exists_on_target)
                .count();
            let alert_conflicts = preview
                .alert_channels
                .iter()
                .filter(|c| c.exists_on_target)
                .count();
            let count_with_conflicts = |total: usize, conflicts: usize| -> String {
                if conflicts > 0 {
                    format!(
                        "{total} ({conflicts} conflict{})",
                        if conflicts == 1 { "" } else { "s" }
                    )
                } else {
                    total.to_string()
                }
            };
            let rows = vec![
                vec![
                    "Projects".into(),
                    count_with_conflicts(preview.projects.len(), proj_conflicts),
                ],
                vec![
                    "Vault secrets".into(),
                    count_with_conflicts(
                        preview.project_secret_count,
                        preview.project_secret_conflicts,
                    ),
                ],
                vec![
                    "Apps".into(),
                    count_with_conflicts(preview.apps.len(), app_conflicts),
                ],
                vec![
                    "Databases".into(),
                    count_with_conflicts(preview.databases.len(), db_conflicts),
                ],
                vec![
                    "Alert channels".into(),
                    count_with_conflicts(preview.alert_channel_count, alert_conflicts),
                ],
                vec![
                    "GitHub App".into(),
                    if preview.has_github_app {
                        let name = preview
                            .archive_github_app_name
                            .as_deref()
                            .unwrap_or("included");
                        if preview.target_has_github_app {
                            format!("{name} (target also configured)")
                        } else {
                            name.to_string()
                        }
                    } else {
                        "no".into()
                    },
                ],
                vec!["Media files".into(), preview.media_count.to_string()],
            ];
            table(&["RESOURCE", "COUNT"], rows, None, out.wide);

            let has_conflicts = proj_conflicts > 0
                || app_conflicts > 0
                || db_conflicts > 0
                || preview.project_secret_conflicts > 0
                || alert_conflicts > 0;
            if has_conflicts {
                println!("\nExisting target conflicts (skipped in Merge, replaced in Replace):");
                for p in preview.projects.iter().filter(|p| p.exists_on_target) {
                    println!("  - project: {} ({})", p.name, p.slug);
                }
                for a in preview.apps.iter().filter(|a| a.exists_on_target) {
                    println!("  - app: {}/{} ({})", a.project_slug, a.name, a.slug);
                }
                for d in preview.databases.iter().filter(|d| d.exists_on_target) {
                    println!("  - database: {}/{} ({})", d.project_slug, d.name, d.slug);
                }
                for path in &preview.project_secret_conflict_paths {
                    println!("  - vault secret: {path}");
                }
                for ch in preview.alert_channels.iter().filter(|c| c.exists_on_target) {
                    println!("  - alert channel: {}", ch.name);
                }
            }

            if !preview.target_only_projects.is_empty()
                || !preview.target_only_apps.is_empty()
                || !preview.target_only_databases.is_empty()
            {
                println!("\nTarget-only resources (removed in Replace, kept in Merge):");
                for p in &preview.target_only_projects {
                    println!("  - project: {} ({})", p.name, p.slug);
                }
                for a in &preview.target_only_apps {
                    let prefix = a.project_slug.as_deref().unwrap_or("");
                    println!("  - app: {prefix}/{} ({})", a.name, a.slug);
                }
                for d in &preview.target_only_databases {
                    let prefix = d.project_slug.as_deref().unwrap_or("");
                    println!("  - database: {prefix}/{} ({})", d.name, d.slug);
                }
            }

            println!("\nSettings applied independently of workload conflicts (unless opted out):");
            if preview.branding_changes.is_empty() {
                println!("  - Branding: matches target organization");
            } else {
                for change in &preview.branding_changes {
                    println!("  - Branding: {change}");
                }
            }
            if preview.alert_channel_count > 0 || preview.target_alert_channel_count > 0 {
                let added = preview
                    .alert_channels
                    .iter()
                    .filter(|c| !c.exists_on_target)
                    .count();
                println!(
                    "  - Alerts: Merge adds {added} new and skips {alert_conflicts} existing; Replace clears {} target channel(s) when alerts are enabled (--no-alerts keeps them)",
                    preview.target_alert_channel_count
                );
            }
            if preview.has_github_app {
                let name = preview
                    .archive_github_app_name
                    .as_deref()
                    .unwrap_or("archive GitHub App");
                println!(
                    "  - GitHub App: opt-in (--restore-github); restoring `{name}` replaces the target's GitHub App even in Merge mode"
                );
            }

            if !preview.warnings.is_empty() {
                println!("\nWarnings:");
                for w in &preview.warnings {
                    println!("  - {w}");
                }
            }
        }
        SnapshotCommand::Restore {
            file,
            mode,
            passphrase,
            no_branding,
            no_databases,
            no_alerts,
            restore_github,
            no_deploy,
        } => {
            let preview = api.inspect_snapshot(&file, passphrase.as_deref()).await?;
            let opts = SnapshotRestoreOptions {
                mode: mode.into(),
                restore_branding: !no_branding,
                restore_alerts: !no_alerts,
                restore_github,
                start_databases: !no_databases,
                deploy_running_apps: !no_deploy,
            };
            for warning in &preview.warnings {
                eprintln!("Warning: {warning}");
            }
            if preview.blocked_modes.contains(&opts.mode) {
                return Err(CliError::message(
                    "Restore blocked by app storage checks. Review the snapshot inspection warnings.",
                ));
            }
            let prompt = format_restore_confirmation(&preview, api.base(), &opts);
            confirm(&prompt, out.yes)?;
            let report = api
                .restore_snapshot(&file, passphrase.as_deref(), &opts)
                .await?;
            if out.is_structured() {
                return print_structured(&report, out.format);
            }
            if out.is_name() {
                println!("{}", api.base());
                return Ok(());
            }
            print_restore_report_human(api.base(), &report);
        }
        SnapshotCommand::Status { restore_id } => {
            let report = api.get_snapshot_restore_status(&restore_id).await?;
            if out.is_structured() {
                return print_structured(&report, out.format);
            }
            if out.is_name() {
                println!("{}", report.restore_id.as_deref().unwrap_or(&restore_id));
                return Ok(());
            }
            print_restore_report_human(api.base(), &report);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_is_encrypted_unless_told_otherwise() {
        assert_eq!(
            export_passphrase(Some("pw".into()), false)
                .unwrap()
                .as_deref(),
            Some("pw")
        );
        assert_eq!(export_passphrase(None, true).unwrap(), None);
        // Explicit consent wins over a passphrase left in the environment.
        assert_eq!(export_passphrase(Some("pw".into()), true).unwrap(), None);
    }
    use hoplet_api::{SnapshotAlertChannelPreview, SnapshotProjectPreview, SnapshotTargetResource};

    fn sample_preview() -> SnapshotInspectResult {
        SnapshotInspectResult {
            blocked_modes: Vec::new(),
            format_version: 1,
            encrypted: true,
            created_at: "2026-12-13T00:00:00Z".into(),
            hoplet_version: "0.0.1".into(),
            source_url: Some("https://source.example.com".into()),
            source_org_name: "Source Cloud".into(),
            source_org_slug: "source".into(),
            target_org_name: "Target Prod".into(),
            target_org_slug: "target".into(),
            has_logo: false,
            has_github_app: true,
            archive_github_app_name: Some("Hoplet Bot".into()),
            target_has_github_app: true,
            target_github_app_name: Some("Old Bot".into()),
            branding_changes: vec!["Organization name: `Target Prod` -> `Source Cloud`".into()],
            media_count: 0,
            alert_channel_count: 2,
            alert_channels: vec![
                SnapshotAlertChannelPreview {
                    name: "Ops".into(),
                    exists_on_target: true,
                },
                SnapshotAlertChannelPreview {
                    name: "Pager".into(),
                    exists_on_target: false,
                },
            ],
            target_alert_channel_count: 1,
            project_secret_count: 1,
            project_secret_conflicts: 1,
            project_secret_conflict_paths: vec!["atlas/vault:stripe".into()],
            projects: vec![SnapshotProjectPreview {
                name: "Atlas".into(),
                slug: "atlas".into(),
                description: "".into(),
                exists_on_target: true,
            }],
            apps: Vec::new(),
            databases: Vec::new(),
            target_only_projects: vec![SnapshotTargetResource {
                project_slug: None,
                name: "Dest Only".into(),
                slug: "dest-only".into(),
            }],
            target_only_apps: Vec::new(),
            target_only_databases: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn replace_confirmation_names_target_only_resources_and_respects_alert_option() {
        let preview = sample_preview();
        let with_alerts = format_restore_confirmation(
            &preview,
            "https://target.example.com",
            &SnapshotRestoreOptions {
                mode: SnapshotRestoreMode::Replace,
                restore_alerts: true,
                ..Default::default()
            },
        );
        assert!(with_alerts.contains("DELETE ALL existing projects, apps, and databases"));
        assert!(with_alerts.contains("all 1 existing alert channel"));
        assert!(with_alerts.contains("dest-only"));
        assert!(with_alerts.contains("Target Prod"));
        assert!(with_alerts.contains("https://source.example.com"));
        assert!(with_alerts.contains("https://target.example.com"));

        let without_alerts = format_restore_confirmation(
            &preview,
            "https://target.example.com",
            &SnapshotRestoreOptions {
                mode: SnapshotRestoreMode::Replace,
                restore_alerts: false,
                ..Default::default()
            },
        );
        assert!(without_alerts.contains("existing alert channels will be kept"));
        assert!(!without_alerts.contains("all 1 existing alert channel"));
    }

    #[test]
    fn merge_confirmation_discloses_branding_alerts_and_github_side_effects() {
        let preview = sample_preview();
        let prompt = format_restore_confirmation(
            &preview,
            "https://target.example.com",
            &SnapshotRestoreOptions {
                mode: SnapshotRestoreMode::Merge,
                restore_branding: true,
                restore_alerts: true,
                restore_github: true,
                ..Default::default()
            },
        );
        assert!(prompt.contains("Source Cloud"));
        assert!(prompt.contains("Target Prod"));
        assert!(prompt.contains("Branding updates to apply"));
        assert!(prompt.contains("1 new added, 1 existing skipped"));
        assert!(prompt.contains("REPLACE the target server's GitHub App even in Merge mode"));
    }
}
