use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use hoplet_agent_protocol::is_safe_id;
use serde::Deserialize;

const GIB: u64 = 1024 * 1024 * 1024;

/// Read from a JSON file. The host's limits cap whatever a job asks for.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// `https://host:port` of the controller's agent listener.
    pub controller_url: String,
    pub machine_id: String,
    /// The only CA trusted for the controller.
    pub ca_file: PathBuf,
    pub cert_file: PathBuf,
    pub key_file: PathBuf,
    /// Journal, build workspaces and builder state.
    pub state_dir: PathBuf,
    #[serde(default = "one")]
    pub slots: u32,
    #[serde(default = "min_free")]
    pub min_free_disk_bytes: u64,
    #[serde(default = "memory")]
    pub max_memory_mb: u32,
    #[serde(default = "cpu")]
    pub max_cpu_millis: u32,
    #[serde(default = "timeout")]
    pub max_timeout_ms: u64,
    #[serde(default = "source_bytes")]
    pub max_source_bytes: u64,
    #[serde(default = "archive_bytes")]
    pub max_archive_bytes: u64,
    /// Build cache kept per project builder.
    #[serde(default = "cache")]
    pub max_cache_bytes: u64,
    /// Network for the BuildKit container. `None` is the engine default.
    #[serde(default)]
    pub builder_network: Option<String>,
    /// Push over plain HTTP. For disposable test registries only.
    #[serde(default)]
    pub insecure_registry: bool,
    /// Run remote services (release B). Absent leaves this machine build only.
    #[serde(default)]
    pub runtime: Option<crate::runtime::RuntimeConfig>,
}

fn one() -> u32 {
    1
}
fn min_free() -> u64 {
    5 * GIB
}
fn memory() -> u32 {
    4096
}
fn cpu() -> u32 {
    4000
}
fn timeout() -> u64 {
    60 * 60 * 1000
}
fn source_bytes() -> u64 {
    2 * GIB
}
fn archive_bytes() -> u64 {
    GIB
}
fn cache() -> u64 {
    10 * GIB
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let config: Self =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        let url = url::Url::parse(&self.controller_url).context("controller_url")?;
        if url.scheme() != "https" || url.host_str().is_none() {
            bail!("controller_url must be an https:// address");
        }
        if !is_safe_id(&self.machine_id) {
            bail!("machine_id is not a valid identifier");
        }
        if self.slots == 0 {
            bail!("slots must be at least 1");
        }
        if let Some(runtime) = &self.runtime {
            runtime.validate()?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A missing key is reported when TLS loads it.
            if let Ok(meta) = fs::metadata(&self.key_file)
                && meta.permissions().mode() & 0o077 != 0
            {
                bail!(
                    "{} is readable by other users; run chmod 600",
                    self.key_file.display()
                );
            }
        }
        Ok(())
    }
}
