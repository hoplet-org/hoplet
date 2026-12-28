//! Fetching and unpacking a job's source archive (`tar` compressed with zstd).

use std::{
    fs,
    io::{self, Read},
    path::{Component, Path},
    sync::Arc,
};

use async_trait::async_trait;
use hoplet_agent_protocol::{BuildPayload, FailureCode, source_path};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::runner::JobError;

const MAX_ENTRIES: usize = 100_000;

fn source_error(message: impl Into<String>) -> JobError {
    JobError::new(FailureCode::Source, message)
}

#[async_trait]
pub trait Source: Send + Sync + 'static {
    /// Write the job's archive to `dest`, verifying its size and SHA-256.
    async fn fetch(&self, job_id: &str, build: &BuildPayload, dest: &Path) -> Result<(), JobError>;
}

/// Streams from the controller over the machine's mTLS identity. The URL comes
/// from local configuration and the job ID, never from the offer.
pub struct HttpSource {
    client: reqwest::Client,
    base: String,
}

impl HttpSource {
    pub fn new(controller_url: &str, tls: Arc<rustls::ClientConfig>) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .use_preconfigured_tls((*tls).clone())
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(10))
            .read_timeout(std::time::Duration::from_secs(60))
            .build()?;
        Ok(Self {
            client,
            base: controller_url.trim_end_matches('/').into(),
        })
    }
}

/// Checks a byte stream against the expected length and hash.
pub struct Verifier {
    hash: Sha256,
    seen: u64,
    expected_len: u64,
    expected_sha256: String,
}

impl Verifier {
    pub fn new(build: &BuildPayload) -> Self {
        Self {
            hash: Sha256::new(),
            seen: 0,
            expected_len: build.archive_bytes,
            expected_sha256: build.archive_sha256.to_ascii_lowercase(),
        }
    }

    pub fn update(&mut self, chunk: &[u8]) -> Result<(), JobError> {
        self.seen += chunk.len() as u64;
        if self.seen > self.expected_len {
            return Err(source_error("source archive is larger than declared"));
        }
        self.hash.update(chunk);
        Ok(())
    }

    pub fn finish(self) -> Result<(), JobError> {
        if self.seen != self.expected_len
            || hex::encode(self.hash.finalize()) != self.expected_sha256
        {
            return Err(source_error("source archive does not match its hash"));
        }
        Ok(())
    }
}

#[async_trait]
impl Source for HttpSource {
    async fn fetch(&self, job_id: &str, build: &BuildPayload, dest: &Path) -> Result<(), JobError> {
        let url = format!("{}{}", self.base, source_path(job_id));
        let failed = |e: reqwest::Error| source_error(format!("fetching source: {e}"));
        let mut response = self
            .client
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(failed)?;
        let io_failed = |e: io::Error| source_error(format!("writing source: {e}"));
        let mut file = tokio::fs::File::create(dest).await.map_err(io_failed)?;
        let mut verifier = Verifier::new(build);
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            verifier.update(&chunk)?;
            file.write_all(&chunk).await.map_err(io_failed)?;
        }
        file.flush().await.map_err(io_failed)?;
        verifier.finish()
    }
}

/// Create validated links last so archive writes never traverse a link.
pub fn unpack(archive: &Path, dest: &Path, max_bytes: u64) -> Result<(), JobError> {
    let failed = |e: io::Error| source_error(format!("unpacking source: {e}"));
    let decoder = zstd::stream::read::Decoder::new(fs::File::open(archive).map_err(failed)?)
        .map_err(failed)?;
    // Also bounds headers and long names, which the per-file count misses.
    let bounded = decoder.take(max_bytes.saturating_add(MAX_ENTRIES as u64 * 1024));
    let mut tar = tar::Archive::new(bounded);
    #[cfg(unix)]
    let mut links = Vec::new();
    let mut total = 0u64;
    for (index, entry) in tar.entries().map_err(failed)?.enumerate() {
        let mut entry = entry.map_err(failed)?;
        if index >= MAX_ENTRIES {
            return Err(source_error("source has too many files"));
        }
        let kind = entry.header().entry_type();
        if kind.is_pax_global_extensions() {
            continue;
        }
        let path = entry.path().map_err(failed)?.into_owned();
        if !path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(source_error("source path escapes the build directory"));
        }
        if path.components().any(|c| c.as_os_str() == ".git") {
            continue;
        }
        let target = dest.join(&path);
        #[cfg(unix)]
        if kind.is_symlink() {
            let link = entry
                .link_name()
                .map_err(failed)?
                .ok_or_else(|| source_error("missing link target"))?
                .into_owned();
            if !hoplet_agent_protocol::safe_source_link(&path, &link) {
                return Err(source_error("unsafe source link"));
            }
            fs::create_dir_all(
                target
                    .parent()
                    .ok_or_else(|| source_error("invalid link path"))?,
            )
            .map_err(failed)?;
            links.push((link, target));
            continue;
        }
        if kind.is_dir() {
            fs::create_dir_all(&target).map_err(failed)?;
        } else if kind.is_file() {
            total = total.saturating_add(entry.size());
            if total > max_bytes {
                return Err(source_error("unpacked source is over the size limit"));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(failed)?;
            }
            let mut file = fs::File::create(&target).map_err(failed)?;
            io::copy(&mut entry, &mut file).map_err(failed)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let exec = entry.header().mode().map_err(failed)? & 0o111 != 0;
                let mode = if exec { 0o755 } else { 0o644 };
                file.set_permissions(fs::Permissions::from_mode(mode))
                    .map_err(failed)?;
            }
        } else {
            return Err(source_error("source contains a link or special file"));
        }
    }
    #[cfg(unix)]
    for (link, target) in links {
        std::os::unix::fs::symlink(link, target).map_err(failed)?;
    }
    Ok(())
}
