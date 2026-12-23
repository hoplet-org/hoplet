//! Builds for repositories without a Dockerfile, using [Railpack].
//!
//! Railpack reads the source and writes a build plan. The plan is then built
//! by BuildKit through Railpack's frontend image, so nothing stays running
//! between builds. The CLI is fetched on first use from a pinned release and
//! checked against a pinned SHA-256 before it is ever run.
//!
//! [Railpack]: https://railpack.com

use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use crate::runtime::LogSink;

pub const VERSION: &str = "0.43.0";

/// BuildKit frontend that turns a Railpack plan into an image. Pinned by
/// digest so a moved tag cannot change what runs.
pub const FRONTEND: &str = "ghcr.io/railwayapp/railpack-frontend:v0.43.0@sha256:355ef61fae6f2551103cd8b10c710cb07167dd353d561f15c69b8d7ac1c676cc";

/// Release asset name and SHA-256 for each supported architecture.
fn asset() -> Result<(&'static str, &'static str)> {
    Ok(match std::env::consts::ARCH {
        "x86_64" => (
            "railpack-v0.43.0-x86_64-unknown-linux-musl.tar.gz",
            "248a8f60f36854aabed6124113631078a802de3461660855fc4de9c26065c1fb",
        ),
        "aarch64" => (
            "railpack-v0.43.0-arm64-unknown-linux-musl.tar.gz",
            "732ece14eb4f4676a43ebba19431f954edf7b130acb76159ef0f2ff86ac42ac9",
        ),
        other => bail!("Railpack has no build for {other}. Add a Dockerfile to the repository"),
    })
}

const DOWNLOAD_LIMIT: u64 = 64 * 1024 * 1024;
const PREPARE_TIMEOUT: Duration = Duration::from_secs(120);

/// Only one deploy fetches the binary at a time.
static FETCH: Mutex<()> = Mutex::const_new(());

/// Path to a usable `railpack`: `<data_dir>/bin/railpack`, then `PATH`,
/// otherwise the pinned release is downloaded into `<data_dir>/bin`.
pub async fn binary(data_dir: &Path, log: &LogSink) -> Result<PathBuf> {
    let local = data_dir.join("bin").join("railpack");
    if is_file(&local).await {
        return Ok(local);
    }
    if let Some(found) = on_path().await {
        return Ok(found);
    }
    let _guard = FETCH.lock().await;
    if is_file(&local).await {
        return Ok(local);
    }
    log.line("build", format!("Fetching Railpack v{VERSION}"))
        .await;
    fetch(&local).await?;
    Ok(local)
}

async fn is_file(p: &Path) -> bool {
    tokio::fs::metadata(p).await.is_ok_and(|m| m.is_file())
}

async fn on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join("railpack");
        if is_file(&candidate).await {
            return Some(candidate);
        }
    }
    None
}

async fn fetch(dest: &Path) -> Result<()> {
    let (name, sha) = asset()?;
    let url = format!("https://github.com/railwayapp/railpack/releases/download/v{VERSION}/{name}");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()?;
    let resp = client
        .get(&url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .context("downloading Railpack")?;
    if resp.content_length().is_some_and(|n| n > DOWNLOAD_LIMIT) {
        bail!("the Railpack download is larger than expected");
    }
    let bytes = resp.bytes().await.context("downloading Railpack")?;
    if bytes.len() as u64 > DOWNLOAD_LIMIT {
        bail!("the Railpack download is larger than expected");
    }
    let got = hex::encode(Sha256::digest(&bytes));
    if got != sha {
        bail!("the Railpack download failed its checksum (got {got})");
    }
    let dest = dest.to_path_buf();
    tokio::task::spawn_blocking(move || unpack(&bytes, &dest))
        .await
        .context("unpacking Railpack")?
}

/// Write the `railpack` entry of the archive to `dest`, atomically.
fn unpack(archive: &[u8], dest: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let dir = dest.parent().context("no parent directory")?;
    std::fs::create_dir_all(dir)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        if path.file_name().is_some_and(|n| n == "railpack")
            && entry.header().entry_type().is_file()
        {
            let mut data = Vec::new();
            entry
                .by_ref()
                .take(DOWNLOAD_LIMIT * 4)
                .read_to_end(&mut data)?;
            let tmp = tempfile::NamedTempFile::new_in(dir)?;
            std::fs::write(tmp.path(), &data)?;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o755))?;
            tmp.persist(dest).context("installing Railpack")?;
            return Ok(());
        }
    }
    bail!("the Railpack archive has no railpack binary")
}

/// Optional overrides forwarded from `hoplet_config::detect` / `hoplet.toml` into `railpack prepare`.
#[derive(Debug, Default, Clone)]
pub struct PrepareOptions<'a> {
    pub build_cmd: Option<&'a str>,
    pub start_cmd: Option<&'a str>,
    pub packages: Option<&'a str>,
    pub build_env: &'a [(String, String)],
}

/// Run `railpack prepare` on `source`, writing `railpack-plan.json` into
/// `plan_dir`. Railpack only reads the source here; it runs nothing from it.
#[allow(dead_code)]
pub async fn prepare(bin: &Path, source: &Path, plan_dir: &Path, log: &LogSink) -> Result<()> {
    prepare_with(bin, source, plan_dir, &PrepareOptions::default(), log).await
}

/// Run `railpack prepare` with explicit build/start/env overrides so detection and Railpack stay in sync.
pub async fn prepare_with(
    bin: &Path,
    source: &Path,
    plan_dir: &Path,
    opts: &PrepareOptions<'_>,
    log: &LogSink,
) -> Result<()> {
    tokio::fs::create_dir_all(plan_dir).await?;
    if maybe_pin_pnpm_v10_for_settings_workspace(source) {
        log.line(
            "build",
            "Detected pnpm v10+ pnpm-workspace.yaml without `packages:` and no `packageManager` in package.json — pinning pnpm@10.11.0 for this build",
        )
        .await;
    }
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg("prepare")
        .arg("--plan-out")
        .arg(plan_dir.join("railpack-plan.json"))
        .arg("--info-out")
        .arg(plan_dir.join("railpack-info.json"))
        .arg("--error-missing-start");
    for (k, v) in opts.build_env {
        cmd.arg("--env").arg(format!("{k}={v}"));
    }
    cmd.arg("--")
        .arg(source)
        // Keep the server's own environment (and anything secret in it) out
        // of the plan: only what Railpack needs to run.
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", plan_dir)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    if let Some(b) = opts.build_cmd.filter(|s| !s.trim().is_empty()) {
        cmd.env("RAILPACK_BUILD_CMD", b);
    }
    if let Some(s) = opts.start_cmd.filter(|s| !s.trim().is_empty()) {
        cmd.env("RAILPACK_START_CMD", s);
    }
    if let Some(p) = opts.packages.filter(|s| !s.trim().is_empty()) {
        cmd.env("RAILPACK_PACKAGES", p);
    }
    let out = tokio::time::timeout(PREPARE_TIMEOUT, cmd.output())
        .await
        .context("Railpack took too long to read the repository")?
        .context("running Railpack")?;
    for line in String::from_utf8_lossy(&out.stdout)
        .lines()
        .chain(String::from_utf8_lossy(&out.stderr).lines())
    {
        log.line("build", line).await;
    }
    if !out.status.success() {
        let detected = hoplet_config::detect_dir(source);
        if let Some(reason) = detected.reason {
            bail!("{reason}");
        }
        bail!(
            "Railpack could not work out how to build this repository. Add a Dockerfile, set `start` in hoplet.toml, or add a railpack.json"
        );
    }
    Ok(())
}

/// pnpm v10+ writes single-package settings (e.g. `onlyBuiltDependencies`) into
/// `pnpm-workspace.yaml` without a `packages:` field. When `package.json` omits
/// `packageManager`, Railpack defaults to pnpm v9, which fails with
/// `ERROR packages field missing or empty`. Pinning `packageManager` in the
/// ephemeral staged copy tells Railpack/Corepack to provision pnpm v10.
fn maybe_pin_pnpm_v10_for_settings_workspace(source: &Path) -> bool {
    let ws_path = source.join("pnpm-workspace.yaml");
    let pkg_path = source.join("package.json");
    let Ok(ws_yaml) = std::fs::read_to_string(&ws_path) else {
        return false;
    };
    if !pnpm_workspace_missing_packages(&ws_yaml) {
        return false;
    }
    let Ok(pkg_raw) = std::fs::read_to_string(&pkg_path) else {
        return false;
    };
    let Ok(mut pkg) = serde_json::from_str::<serde_json::Value>(&pkg_raw) else {
        return false;
    };
    let Some(obj) = pkg.as_object_mut() else {
        return false;
    };
    if obj.get("packageManager").and_then(|v| v.as_str()).is_some()
        || obj
            .get("devEngines")
            .and_then(|d| d.get("packageManager"))
            .is_some()
        || obj
            .get("engines")
            .and_then(|e| e.get("pnpm"))
            .and_then(|v| v.as_str())
            .is_some()
    {
        return false;
    }
    obj.insert(
        "packageManager".into(),
        serde_json::Value::String("pnpm@10.11.0".into()),
    );
    if let Ok(updated) = serde_json::to_string_pretty(&pkg) {
        return std::fs::write(&pkg_path, format!("{updated}\n")).is_ok();
    }
    false
}

fn pnpm_workspace_missing_packages(yaml: &str) -> bool {
    let mut has_packages_key = false;
    let mut in_packages = false;
    let mut has_package_item = false;
    for raw_line in yaml.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let is_top_level = !raw_line.starts_with(' ') && !raw_line.starts_with('\t');
        if is_top_level {
            if let Some(rest) = trimmed.strip_prefix("packages:") {
                has_packages_key = true;
                in_packages = true;
                let rest = rest.trim();
                if rest.starts_with('[') && rest != "[]" {
                    has_package_item = true;
                }
            } else {
                in_packages = false;
            }
        } else if in_packages && trimmed.starts_with('-') {
            has_package_item = true;
        }
    }
    !has_packages_key || !has_package_item
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        {
            let mut b = tar::Builder::new(&mut gz);
            for (name, data) in entries {
                let mut h = tar::Header::new_gnu();
                h.set_size(data.len() as u64);
                h.set_mode(0o644);
                h.set_cksum();
                b.append_data(&mut h, name, *data).unwrap();
            }
            b.finish().unwrap();
        }
        gz.finish().unwrap()
    }

    #[test]
    fn unpacks_only_the_binary() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("bin").join("railpack");
        let a = archive(&[("README.md", b"hi"), ("railpack", b"#!bin")]);
        unpack(&a, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"#!bin");
        assert!(!dir.path().join("bin").join("README.md").exists());
    }

    #[test]
    fn refuses_an_archive_without_the_binary() {
        let dir = tempfile::tempdir().unwrap();
        let a = archive(&[("README.md", b"hi")]);
        assert!(unpack(&a, &dir.path().join("railpack")).is_err());
    }

    #[test]
    fn pins_pnpm_v10_when_workspace_yaml_has_no_packages_field() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("pnpm-workspace.yaml"),
            "onlyBuiltDependencies:\n  - sharp\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("package.json"),
            r#"{"name":"web","dependencies":{"next":"15.0.0"}}"#,
        )
        .unwrap();

        assert!(maybe_pin_pnpm_v10_for_settings_workspace(dir.path()));
        let pkg: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join("package.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(pkg["packageManager"], "pnpm@10.11.0");

        // Does not touch real monorepos with `packages:`.
        let mono = tempfile::tempdir().unwrap();
        std::fs::write(
            mono.path().join("pnpm-workspace.yaml"),
            "packages:\n  - 'apps/*'\n",
        )
        .unwrap();
        std::fs::write(mono.path().join("package.json"), r#"{"name":"mono"}"#).unwrap();
        assert!(!maybe_pin_pnpm_v10_for_settings_workspace(mono.path()));
    }
}
