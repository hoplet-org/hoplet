//! `hoplet backup ls|create|download|restore|import|rm`.

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Subcommand};
use hoplet_api::{Backup, BackupStatus, OffsiteStatus};
use serde_json::json;

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::ops;
use crate::output::{
    OutputOpts, bytes, confirm, label, print_names, print_structured, relative_time, short,
    style_status, table,
};

#[derive(Args)]
pub struct BackupArgs {
    #[command(subcommand)]
    pub command: BackupCommand,
}

#[derive(Subcommand)]
pub enum BackupCommand {
    /// List backups for a database.
    Ls {
        /// Database name, `project/db`, or id.
        database: String,
    },
    /// Take a new backup of a running database.
    Create {
        /// Database name, `project/db`, or id.
        database: String,
        /// Wait until the backup finishes.
        #[arg(long)]
        wait: bool,
    },
    /// Download a backup dump file.
    Download {
        /// Backup id.
        id: String,
        /// Destination file path (defaults to the server-suggested filename in the current directory).
        #[arg(long, short = 'f')]
        out_file: Option<PathBuf>,
    },
    /// Restore a backup into its database, overwriting objects included in the dump (objects created later can remain).
    Restore {
        /// Backup id.
        id: String,
    },
    /// Bring an off-site copy onto this server as a backup of a database, ready to restore.
    Import {
        /// Running database to import into: name, `project/db`, or id.
        database: String,
        /// Object key from `hoplet storage ls`.
        key: String,
        /// Return at once instead of waiting for the download.
        #[arg(long)]
        no_wait: bool,
    },
    /// Delete a backup, its dump file and its off-site copy.
    Rm {
        /// Backup id.
        id: String,
    },
}

fn offsite_label(b: &Backup) -> String {
    match &b.offsite {
        None => "-".into(),
        Some(o) => match o.status {
            OffsiteStatus::Pending => "waiting",
            OffsiteStatus::Uploading => "copying",
            OffsiteStatus::Stored => "yes",
            OffsiteStatus::Failed => "failed",
        }
        .into(),
    }
}

pub async fn run(api: &Client, args: BackupArgs, out: OutputOpts) -> CliResult<()> {
    match args.command {
        BackupCommand::Ls { database } => {
            let db = ops::databases::resolve_database(api, &database).await?;
            let backups = api.list_backups(&db.id).await?;
            if out.is_structured() {
                return print_structured(&backups, out.format);
            }
            if out.is_name() {
                let names: Vec<String> = backups.iter().map(|b| b.id.clone()).collect();
                print_names(&names);
                return Ok(());
            }
            let rows = backups
                .iter()
                .map(|b| {
                    let size = b
                        .size_bytes
                        .and_then(|s| u64::try_from(s).ok())
                        .map(bytes)
                        .unwrap_or_else(|| "-".into());
                    vec![
                        short(&b.id),
                        style_status(&label(&b.status)),
                        size,
                        if b.restorable { "yes" } else { "no" }.into(),
                        if b.scheduled {
                            "schedule"
                        } else if b.original_created_at.is_some() {
                            "import"
                        } else {
                            "manual"
                        }
                        .into(),
                        offsite_label(b),
                        relative_time(b.original_created_at.as_ref().unwrap_or(&b.created_at)),
                        b.id.clone(),
                    ]
                })
                .collect();
            table(
                &[
                    "SHORT",
                    "STATUS",
                    "SIZE",
                    "RESTORABLE",
                    "TAKEN BY",
                    "OFF-SITE",
                    "CREATED",
                    "ID",
                ],
                rows,
                Some(&format!(
                    "No backups for {} yet. Take one with: hoplet backup create {}",
                    db.name, db.name
                )),
                out.wide,
            );
        }
        BackupCommand::Create { database, wait } => {
            let db = ops::databases::resolve_database(api, &database).await?;
            let mut backup = api.create_backup(&db.id).await?;
            if wait {
                backup = ops::databases::wait_backup_done(
                    api,
                    &db.id,
                    &backup.id,
                    Duration::from_secs(300),
                )
                .await?;
            }
            if out.is_structured() {
                return print_structured(&backup, out.format);
            }
            if out.is_name() {
                println!("{}", backup.id);
                return Ok(());
            }
            println!(
                "Backup {} for {}: {}",
                short(&backup.id),
                db.name,
                style_status(&label(&backup.status))
            );
        }
        BackupCommand::Download { id, out_file } => {
            let (path, written) = api.download_backup(&id, out_file.as_deref()).await?;
            if out.is_structured() {
                return print_structured(
                    &json!({
                        "backup_id": id,
                        "path": path.display().to_string(),
                        "bytes": written,
                    }),
                    out.format,
                );
            }
            if out.is_name() {
                println!("{}", path.display());
                return Ok(());
            }
            println!("Saved {} ({})", path.display(), bytes(written));
        }
        BackupCommand::Restore { id } => {
            confirm(&restore_confirm_prompt(&id), out.yes)?;
            api.restore_backup(&id).await?;
            if out.is_structured() {
                return print_structured(&json!({ "restored": id }), out.format);
            }
            if out.is_name() {
                println!("{id}");
                return Ok(());
            }
            println!("Restored backup {}", short(&id));
        }
        BackupCommand::Import {
            database,
            key,
            no_wait,
        } => {
            let db = ops::databases::resolve_database(api, &database).await?;
            let mut backup = api.import_backup(&db.id, &key).await?;
            if !no_wait {
                backup = ops::databases::wait_backup_done(
                    api,
                    &db.id,
                    &backup.id,
                    Duration::from_secs(60 * 60),
                )
                .await?;
            }
            if out.is_structured() {
                print_structured(&backup, out.format)?;
            } else if out.is_name() {
                println!("{}", backup.id);
            }
            if backup.status == BackupStatus::Failed {
                return Err(CliError::message(
                    backup.error.unwrap_or_else(|| "the import failed".into()),
                ));
            }
            if out.is_structured() || out.is_name() {
                return Ok(());
            }
            if backup.status == BackupStatus::Running {
                println!(
                    "Importing into {}. Follow it with: hoplet backup ls {database}",
                    db.name
                );
            } else {
                println!("Imported backup {} for {}", short(&backup.id), db.name);
                println!("Restore it with: hoplet backup restore {}", backup.id);
            }
        }
        BackupCommand::Rm { id } => {
            confirm(&format!("Delete backup {}?", short(&id)), out.yes)?;
            api.delete_backup(&id).await?;
            if out.is_structured() {
                return print_structured(&json!({ "deleted": id }), out.format);
            }
            if out.is_name() {
                println!("{id}");
                return Ok(());
            }
            println!("Deleted backup {}", short(&id));
        }
    }
    Ok(())
}

fn restore_confirm_prompt(id: &str) -> String {
    format!(
        "Restore backup {}? Applies the engine dump (pg_restore --clean for PostgreSQL, SQL replay for MySQL/MariaDB, mongorestore --drop for MongoDB) and overwrites objects included in the backup; tables, collections, or other objects created after the backup can remain.",
        short(id)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_prompt_accurately_describes_object_scoped_restore() {
        let prompt = restore_confirm_prompt("bkp_0123456789abcdef");
        assert!(prompt.contains("pg_restore --clean"));
        assert!(prompt.contains("SQL replay"));
        assert!(prompt.contains("mongorestore --drop"));
        assert!(prompt.contains("created after the backup can remain"));
        assert!(
            !prompt
                .to_ascii_lowercase()
                .contains("replace all current data"),
            "prompt must not overstate full-database replacement: {prompt}"
        );
    }
}
