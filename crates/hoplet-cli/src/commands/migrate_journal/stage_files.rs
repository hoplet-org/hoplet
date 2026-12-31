//! `hoplet migrate stage-files`: copy one local directory into a migration
//! run's private staging on the server. It never promotes the tree and never
//! writes to a live volume. The source is only read.

use std::path::PathBuf;

#[derive(clap::Args, Debug)]
pub struct StageFilesArgs {
    /// Target run id from `hoplet migrate list`.
    #[arg(long)]
    pub run: String,
    /// Target project id in that run's plan.
    #[arg(long, value_name = "ID")]
    pub project: String,
    /// Label for this volume or bind mount. Reuse it to resume.
    #[arg(long, value_name = "LABEL")]
    pub tree: String,
    /// Local directory to copy.
    #[arg(long, value_name = "DIR")]
    pub root: PathBuf,
    /// Path below the root that must not be read. Repeat to add more.
    #[arg(long, value_name = "PATH")]
    pub exclude: Vec<String>,
}

#[cfg(not(target_os = "linux"))]
pub async fn run(
    _: &crate::api::Client,
    _: StageFilesArgs,
    _: crate::output::OutputOpts,
) -> crate::error::CliResult<()> {
    Err(crate::error::CliError::message(
        "stage-files only runs on Linux; run it on the source server",
    ))
}

#[cfg(target_os = "linux")]
pub use linux::run;

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::io::{IsTerminal, Write};
    use std::path::Path;
    use std::time::Duration;

    use anyhow::{Context, ensure};
    use hoplet_api::{TransferCommit, TransferManifest};
    use hoplet_client::{Client as Server, ClientError};
    use hoplet_migrate::transfer::{Kind, Manifest, read_chunk, scan};

    use super::super::clean;
    use super::StageFilesArgs;
    use crate::api::Client;
    use crate::error::{CliError, CliResult};
    use crate::output::OutputOpts;

    /// Bound retries even when the same chunk is repeatedly accepted then lost.
    const ATTEMPTS: u32 = 3;

    /// Where each chunk can be read from.
    type Sources<'a> = HashMap<&'a str, (usize, usize)>;

    /// The source, scanned once. Every upload is checked against this scan.
    struct Source<'a> {
        root: &'a Path,
        manifest: &'a Manifest,
        wire: TransferManifest,
        id: String,
        chunks: Sources<'a>,
        files: u64,
        bytes: u64,
    }

    impl<'a> Source<'a> {
        fn new(root: &'a Path, manifest: &'a Manifest) -> anyhow::Result<Self> {
            let mut chunks = Sources::new();
            let (mut files, mut bytes) = (0, 0u64);
            for (entry, item) in manifest.entries.iter().enumerate() {
                if let Kind::File { size, chunks: list } = &item.kind {
                    files += 1;
                    bytes = bytes.saturating_add(*size);
                    for (index, hash) in list.iter().enumerate() {
                        chunks.insert(hash, (entry, index));
                    }
                }
            }
            Ok(Self {
                root,
                manifest,
                wire: serde_json::from_value(serde_json::to_value(manifest)?)?,
                id: manifest.id()?,
                chunks,
                files,
                bytes,
            })
        }

        fn chunk(&self, hash: &str) -> anyhow::Result<Vec<u8>> {
            let &(entry, index) = self
                .chunks
                .get(hash)
                .context("the server asked for a chunk that is not in the manifest")?;
            let entry = &self.manifest.entries[entry];
            // `read_chunk` searches the manifest, so hand it only this file.
            let one = Manifest {
                version: self.manifest.version,
                entries: vec![entry.clone()],
                excluded: Vec::new(),
            };
            read_chunk(self.root, &one, &entry.path, index)
        }

        fn same(&self, manifest_id: &str) -> CliResult<()> {
            if manifest_id == self.id {
                Ok(())
            } else {
                Err(CliError::message(
                    "the server answered for a different manifest; nothing more was sent",
                ))
            }
        }
    }

    /// File data and the token only travel encrypted, or not off this machine.
    /// `--insecure` does not relax this.
    fn require_private(base: &str) -> CliResult<()> {
        let url = reqwest::Url::parse(base).context("invalid server address")?;
        let host = url.host_str().unwrap_or_default();
        let loopback = host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if url.scheme() == "https" || (url.scheme() == "http" && loopback) {
            Ok(())
        } else {
            Err(CliError::message(
                "stage-files needs an https:// server, or one on this machine",
            ))
        }
    }

    /// A misspelt exclusion would upload what it was meant to keep back.
    fn exclusions(root: &Path, given: &[String]) -> anyhow::Result<Vec<String>> {
        given
            .iter()
            .map(|path| {
                let path = path.trim_end_matches('/');
                ensure!(
                    !path.is_empty() && path.split('/').all(|c| !matches!(c, "" | "." | "..")),
                    "--exclude takes a path below the root, not {path:?}"
                );
                ensure!(
                    root.join(path).symlink_metadata().is_ok(),
                    "excluded path {path:?} does not exist below the root"
                );
                Ok(path.to_owned())
            })
            .collect()
    }

    /// Asks on the terminal. `--yes` does not skip this.
    fn confirm(api: &Client, args: &StageFilesArgs, source: &Source<'_>) -> CliResult<()> {
        eprintln!("Destination: {}", clean(api.base()));
        eprintln!("Run:         {}", clean(&args.run));
        eprintln!("Project:     {}", clean(&args.project));
        eprintln!("Tree:        {}", clean(&args.tree));
        eprintln!("Source:      {}", clean(&source.root.display().to_string()));
        eprintln!(
            "Contents:    {} files, {} bytes",
            source.files, source.bytes
        );
        if source.manifest.excluded.is_empty() {
            eprintln!("Excluded:    nothing");
        } else {
            eprintln!("Excluded (your choices and detected database data):");
            for path in &source.manifest.excluded {
                eprintln!("  {}", clean(path));
            }
        }
        eprint!("Upload to private staging? [y/N]: ");
        std::io::stderr().flush().ok();
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            Ok(())
        } else {
            Err(CliError::message("cancelled; nothing was uploaded"))
        }
    }

    /// One session: send the manifest, the missing chunks, then assemble.
    async fn send(
        server: &Server,
        run: &str,
        session: &str,
        source: &Source<'_>,
    ) -> CliResult<TransferCommit> {
        let status = server.transfer_manifest(run, session, &source.wire).await?;
        source.same(&status.manifest_id)?;
        let mut missing = status.missing;
        // A second round covers chunks the server rejected on re-reading.
        for _ in 0..ATTEMPTS {
            if missing.is_empty() {
                break;
            }
            eprintln!("Uploading {} chunks", missing.len());
            for hash in &missing {
                let data = source.chunk(hash)?;
                server
                    .transfer_chunk(run, session, &source.id, hash, data)
                    .await?;
            }
            let status = server.transfer_missing(run, session, &source.id).await?;
            source.same(&status.manifest_id)?;
            missing = status.missing;
        }
        if !missing.is_empty() {
            return Err(CliError::message(
                "the server still lacks chunks; run the same command again to resume",
            ));
        }
        let done = server.commit_transfer(run, session, &source.id).await?;
        source.same(&done.manifest_id)?;
        if (done.files, done.bytes) != (source.files, source.bytes) {
            return Err(CliError::message(
                "the staged file count or size does not match the source",
            ));
        }
        Ok(done)
    }

    /// A lost connection or an expired session. A new session resumes.
    fn resumable(error: &CliError) -> bool {
        matches!(error, CliError::Network(_) | CliError::NotFound(_))
    }

    async fn upload(
        server: &Server,
        args: &StageFilesArgs,
        source: &Source<'_>,
    ) -> CliResult<TransferCommit> {
        let mut failures = 0;
        loop {
            let session = server
                .create_transfer(&args.run, &args.project, &args.tree)
                .await?;
            let result = send(server, &args.run, &session.id, source).await;
            // Closing keeps the staged data, so it is safe after a failure too.
            if let Err(error) = server.close_transfer(&args.run, &session.id).await
                && !matches!(error, ClientError::NotFound(_))
            {
                eprintln!(
                    "warning: could not close the transfer session: {}",
                    clean(&error.to_string())
                );
            }
            match result {
                Err(error) if resumable(&error) => {
                    failures += 1;
                    if failures >= ATTEMPTS {
                        return Err(error);
                    }
                    eprintln!("Transfer interrupted, resuming");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                other => return other,
            }
        }
    }

    pub async fn run(api: &Client, args: StageFilesArgs, out: OutputOpts) -> CliResult<()> {
        require_private(api.base())?;
        if args.tree.is_empty() || args.tree.len() > 256 {
            return Err(CliError::message("--tree must be 1 to 256 bytes"));
        }
        if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
            return Err(CliError::message(
                "stage-files must be confirmed at a terminal; --yes does not skip this",
            ));
        }
        let root = args
            .root
            .canonicalize()
            .context("cannot open the source root")?;
        let excluded = exclusions(&root, &args.exclude)?;
        eprintln!("Reading the source");
        let manifest = scan(&root, &excluded)?;
        let source = Source::new(&root, &manifest)?;
        confirm(api, &args, &source)?;

        let done = upload(api.inner(), &args, &source).await?;
        if out.is_structured() {
            return out.print_value(&done);
        }
        if out.is_name() {
            println!("{}", done.manifest_id);
        } else {
            println!(
                "Staged {} files, {} bytes, manifest {}. Nothing was promoted.",
                done.files, done.bytes, done.manifest_id
            );
        }
        Ok(())
    }
}
