//! `hoplet storage [status|connect|check|ls|rm|key|disconnect]`.

use std::io::{IsTerminal, Write};

use clap::{Args, Subcommand};
use hoplet_api::{BackupStorage, ConnectBackupStorageRequest};
use serde_json::json;

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::output::{
    OutputOpts, bytes, confirm, label, print_names, print_structured, relative_time, table,
};

#[derive(Args)]
pub struct StorageArgs {
    #[command(subcommand)]
    pub command: Option<StorageCommand>,
}

#[derive(Subcommand)]
pub enum StorageCommand {
    /// Show the connected bucket and how copying is going.
    Status,
    /// Connect an S3-compatible bucket, or change its credentials.
    ///
    /// The secret access key is read from HOPLET_S3_SECRET_ACCESS_KEY or AWS_SECRET_ACCESS_KEY,
    /// or asked for. It is never a flag, so it stays out of your shell history.
    Connect {
        /// S3 API address without the bucket, e.g. `https://s3.eu-west-1.amazonaws.com`.
        #[arg(long)]
        endpoint: String,
        /// Bucket name. It must exist already.
        #[arg(long)]
        bucket: String,
        /// Region. Worked out from the endpoint when left out.
        #[arg(long)]
        region: Option<String>,
        /// Folder inside the bucket.
        #[arg(long)]
        prefix: Option<String>,
        /// Access key id.
        #[arg(long, env = "HOPLET_S3_ACCESS_KEY_ID")]
        access_key_id: Option<String>,
        /// The bucket already holds Hoplet backups: read their recovery key from
        /// HOPLET_RECOVERY_KEY, or ask for it.
        #[arg(long)]
        existing: bool,
    },
    /// Test access now, and retry copies that were waiting or failed.
    Check,
    /// List the database backups in the bucket, including those of other servers.
    Ls {
        /// Only copies this server does not list, such as those of deleted databases.
        #[arg(long)]
        orphans: bool,
    },
    /// Delete a copy whose backup this server no longer lists.
    Rm {
        /// Object key from `hoplet storage ls`.
        key: String,
    },
    /// Print the recovery key that decrypts the copies.
    Key,
    /// Stop copying backups off-site. Copies in the bucket stay there.
    Disconnect,
}

fn from_env(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|n| std::env::var(n).ok().filter(|v| !v.trim().is_empty()))
}

/// A secret from the environment, or typed without echo.
fn secret(names: &[&str], prompt: &str) -> CliResult<String> {
    if let Some(value) = from_env(names) {
        return Ok(value);
    }
    let term = console::Term::stderr();
    if !std::io::stdin().is_terminal() || !term.is_term() {
        return Err(CliError::message(format!(
            "set {} to provide the {}",
            names[0],
            prompt.to_lowercase()
        )));
    }
    eprint!("{prompt}: ");
    std::io::stderr().flush().ok();
    let value = term
        .read_secure_line()
        .map_err(|e| CliError::message(format!("could not read the answer: {e}")))?;
    if value.trim().is_empty() {
        return Err(CliError::message(format!(
            "the {} is empty",
            prompt.to_lowercase()
        )));
    }
    Ok(value)
}

fn location(s: &BackupStorage) -> String {
    format!("{}/{} at {}", s.bucket, s.prefix, s.endpoint)
}

fn print_status(s: &BackupStorage) {
    println!("Bucket     {}", location(s));
    println!("Region     {}", s.region);
    println!(
        "Copies     {} stored, {} waiting, {} failed",
        s.stored, s.pending, s.failed
    );
    match &s.last_error {
        Some(e) => {
            let since = s.failing_since.as_deref().map(relative_time);
            println!(
                "Health     failing since {}: {e}",
                since.unwrap_or_default()
            );
            println!(
                "           Backups are still kept on the server. Retry now with: hoplet storage check"
            );
        }
        None => println!(
            "Health     ok, last reached {}",
            s.last_ok_at
                .as_deref()
                .map(relative_time)
                .unwrap_or_else(|| "never".into())
        ),
    }
    if s.failed > 0 {
        println!(
            "           Failed copies have a missing or damaged file. Take new backups of those databases."
        );
    }
    if !s.can_delete {
        println!("Deletes    refused by the bucket. Expire old copies with a lifecycle rule");
    }
}

pub async fn run(api: &Client, args: StorageArgs, out: OutputOpts) -> CliResult<()> {
    match args.command.unwrap_or(StorageCommand::Status) {
        StorageCommand::Status => {
            let status = api.backup_storage().await?;
            if out.is_structured() {
                return print_structured(&status, out.format);
            }
            match &status.storage {
                Some(s) if out.is_name() => println!("{}", s.bucket),
                Some(s) => print_status(s),
                None if out.is_name() => {}
                None => println!(
                    "No backup storage. Backups only exist on the server. Connect a bucket with: hoplet storage connect"
                ),
            }
        }
        StorageCommand::Connect {
            endpoint,
            bucket,
            region,
            prefix,
            access_key_id,
            existing,
        } => {
            let access_key_id = access_key_id
                .or_else(|| from_env(&["AWS_ACCESS_KEY_ID"]))
                .ok_or_else(|| {
                    CliError::message("pass --access-key-id, or set HOPLET_S3_ACCESS_KEY_ID")
                })?;
            let secret_access_key = secret(
                &["HOPLET_S3_SECRET_ACCESS_KEY", "AWS_SECRET_ACCESS_KEY"],
                "Secret access key",
            )?;
            let recovery_key = if existing {
                Some(secret(&["HOPLET_RECOVERY_KEY"], "Recovery key")?)
            } else {
                from_env(&["HOPLET_RECOVERY_KEY"])
            };
            let connected = api
                .connect_backup_storage(&ConnectBackupStorageRequest {
                    endpoint,
                    bucket,
                    region,
                    prefix,
                    access_key_id,
                    secret_access_key,
                    recovery_key,
                })
                .await?;
            if out.is_structured() {
                return print_structured(&connected, out.format);
            }
            if out.is_name() {
                println!("{}", connected.storage.bucket);
                return Ok(());
            }
            println!("Connected {}", location(&connected.storage));
            if connected.storage.pending > 0 {
                println!(
                    "Copying {} existing backups in the background",
                    connected.storage.pending
                );
            }
            if !connected.storage.can_delete {
                println!(
                    "The bucket refuses deletes, so old copies stay until a lifecycle rule expires them"
                );
            }
            if connected.recovery_key_is_new {
                println!("\nRecovery key: {}", connected.recovery_key);
                println!(
                    "Save it somewhere other than this server. Without it, nobody can read the copies if the server is lost."
                );
            }
        }
        StorageCommand::Check => {
            let check = api.check_backup_storage().await?;
            if out.is_structured() {
                print_structured(&check, out.format)?;
            }
            if let Some(e) = check.error.filter(|_| !check.ok) {
                return Err(CliError::message(e));
            }
            if !out.is_structured() && !out.is_name() {
                println!("Storage works. Waiting copies are being retried");
            }
        }
        StorageCommand::Ls { orphans } => {
            let mut copies = api.list_offsite_copies().await?;
            if orphans {
                copies.retain(|c| !c.known);
            }
            if out.is_structured() {
                return print_structured(&copies, out.format);
            }
            if out.is_name() {
                print_names(&copies.iter().map(|c| c.key.clone()).collect::<Vec<_>>());
                return Ok(());
            }
            let rows = copies
                .iter()
                .map(|c| {
                    vec![
                        format!("{}/{}", c.project, c.database),
                        label(&c.engine),
                        u64::try_from(c.size_bytes)
                            .map(bytes)
                            .unwrap_or_else(|_| "-".into()),
                        relative_time(&c.created_at),
                        if c.known { "yes" } else { "no" }.into(),
                        c.key.clone(),
                    ]
                })
                .collect();
            table(
                &["DATABASE", "ENGINE", "SIZE", "TAKEN", "ON SERVER", "KEY"],
                rows,
                Some("No copies in the bucket"),
                out.wide,
            );
        }
        StorageCommand::Rm { key } => {
            confirm(
                &format!("Permanently delete {key} from the bucket?"),
                out.yes,
            )?;
            api.delete_offsite_copy(&key).await?;
            if out.is_structured() {
                return print_structured(&json!({ "deleted": key }), out.format);
            }
            println!("{}{key}", if out.is_name() { "" } else { "Deleted " });
        }
        StorageCommand::Key => {
            let key = api.reveal_backup_recovery_key().await?;
            if out.is_structured() {
                return print_structured(&key, out.format);
            }
            println!("{}", key.recovery_key);
        }
        StorageCommand::Disconnect => {
            confirm(
                "Stop copying backups off-site? Copies stay in the bucket, and you need the recovery key (hoplet storage key) to read them.",
                out.yes,
            )?;
            api.disconnect_backup_storage().await?;
            if out.is_structured() {
                return print_structured(&json!({ "disconnected": true }), out.format);
            }
            if !out.is_name() {
                println!("Disconnected. New backups only exist on the server");
            }
        }
    }
    Ok(())
}
