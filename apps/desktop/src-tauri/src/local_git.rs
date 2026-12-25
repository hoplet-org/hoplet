//! Local Git checkout inspector and source-bundle deployer (§9.1).
//!
//! Lets the user pick a local Git repository folder, see its branch, HEAD
//! commit, remote URL, uncommitted changes, and unpushed commits, then deploy
//! directly to a Hoplet app via Hoplet's content-addressed local source upload API.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use futures_util::stream::{self, StreamExt};
use hoplet_api::{
    ArchiveBlobEntry, BinaryDeployRequest, ContextFileEntry, Deployment, LocalImageDeployRequest,
    LocalSourceDeployRequest,
};
use hoplet_client::Client;
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command as TokioCommand;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalGitStatus {
    pub path: String,
    pub is_git_repo: bool,
    pub branch: Option<String>,
    pub head_sha: Option<String>,
    pub head_subject: Option<String>,
    pub remote_url: Option<String>,
    pub dirty_files: usize,
    pub unpushed_commits: usize,
    pub has_dockerfile: bool,
    pub stacks: Vec<String>,
    #[serde(default)]
    pub hoplet_toml_app: Option<String>,
    #[serde(default)]
    pub hoplet_toml_project: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalGitDirtyFile {
    pub status: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalGitDiff {
    pub files: Vec<LocalGitDirtyFile>,
    pub diff: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredRepo {
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
    pub head_sha: Option<String>,
    pub head_subject: Option<String>,
    pub remote_url: Option<String>,
    pub dirty_files: usize,
    pub unpushed_commits: usize,
    pub has_dockerfile: bool,
    pub stacks: Vec<String>,
    pub modified_epoch: u64,
    #[serde(default)]
    pub hoplet_toml_app: Option<String>,
    #[serde(default)]
    pub hoplet_toml_project: Option<String>,
}

/// Parses `hoplet.toml` (v1 or v2) inside `dir` to extract linked `(app, project)` hints
/// so Desktop stays synchronized with `hoplet link` / declarative `hoplet.toml`.
pub(crate) fn read_hoplet_toml_hint(dir: &Path) -> (Option<String>, Option<String>) {
    let path = hoplet_config::spec_file_in(dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return (None, None);
    };
    if let Ok(parsed) = hoplet_config::parse_toml(&text) {
        let project = (!parsed.spec.project.name.trim().is_empty())
            .then(|| parsed.spec.project.name.trim().to_owned());
        if parsed.format_version == 2 {
            let app = if parsed.spec.services.len() == 1 {
                parsed.spec.services.keys().next().cloned()
            } else {
                None
            };
            return (app, project);
        }
        // v1 parsed by hoplet_config: single service key matches `app`
        if let Some((svc_name, _)) = parsed.spec.services.iter().next() {
            return (Some(svc_name.clone()), project);
        }
    }
    // Lightweight fallback for minimal v1 `app = "..."` / `project = "..."` files
    let mut app: Option<String> = None;
    let mut project: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            break;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'').trim();
            if val.is_empty() {
                continue;
            }
            if key == "app" {
                app = Some(val.to_owned());
            } else if key == "project" {
                project = Some(val.to_owned());
            }
        }
    }
    (app, project)
}

fn detect_stacks(dir: &Path) -> Vec<String> {
    let mut stacks = Vec::new();
    if dir.join("Dockerfile").is_file() || dir.join("Containerfile").is_file() {
        stacks.push("Docker".into());
    }
    if dir.join("docker-compose.yml").is_file()
        || dir.join("docker-compose.yaml").is_file()
        || dir.join("compose.yml").is_file()
        || dir.join("compose.yaml").is_file()
    {
        stacks.push("Compose".into());
    }
    if dir.join("Cargo.toml").is_file() {
        stacks.push("Rust".into());
    }
    if dir.join("package.json").is_file() {
        stacks.push("Node".into());
    }
    if dir.join("go.mod").is_file() {
        stacks.push("Go".into());
    }
    if dir.join("pyproject.toml").is_file() || dir.join("requirements.txt").is_file() {
        stacks.push("Python".into());
    }
    stacks
}

struct RepoCandidate {
    name: String,
    dir: PathBuf,
    has_git: bool,
    has_dockerfile: bool,
    stacks: Vec<String>,
    modified_epoch: u64,
}

/// Returns the existing default developer directories under `$HOME` scanned by Hoplet Desktop.
pub fn default_scan_roots() -> Vec<String> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for sub in [
        "code",
        "Code",
        "projects",
        "Projects",
        "src",
        "dev",
        "Dev",
        "workspace",
        "repos",
        "work",
    ] {
        let p = home.join(sub);
        if p.is_dir()
            && let Ok(canon) = p.canonicalize()
            && seen.insert(canon)
        {
            out.push(p.display().to_string());
        }
    }
    out
}

/// Scans standard developer roots *plus* any user-provided extra folders to discover
/// local Git repositories / deployable project folders quickly without descending into
/// build artifacts or dependencies. Git metadata is inspected in parallel.
pub fn discover_repos(extra_roots: Option<Vec<String>>) -> Vec<DiscoveredRepo> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut seen_roots: HashSet<PathBuf> = HashSet::new();
    let mut push_root = |p: PathBuf| {
        if p.is_dir()
            && let Ok(canon) = p.canonicalize()
            && seen_roots.insert(canon)
        {
            roots.push(p);
        }
    };

    // Always include default home scan roots AND append user-configured extra roots
    // so adding a custom scan root never silently wipes out ~/code or ~/projects.
    for def in default_scan_roots() {
        push_root(PathBuf::from(def));
    }
    if let Some(extras) = extra_roots {
        for r in extras {
            let trimmed = r.trim();
            if !trimmed.is_empty() {
                push_root(PathBuf::from(trimmed));
            }
        }
    }

    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for root in roots {
        scan_dir_for_repos(&root, 0, 3, &mut seen, &mut candidates);
        if candidates.len() >= 80 {
            break;
        }
    }

    if candidates.is_empty() {
        return Vec::new();
    }

    // Inspect discovered git repos in parallel across up to 8 threads.
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .min(8)
        .min(candidates.len());
    let next_idx = AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<DiscoveredRepo>> =
        std::sync::Mutex::new(Vec::with_capacity(candidates.len()));

    std::thread::scope(|s| {
        for _ in 0..workers {
            let candidates = &candidates;
            let next_idx = &next_idx;
            let results = &results;
            s.spawn(move || {
                let mut local = Vec::new();
                loop {
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    let Some(c) = candidates.get(idx) else {
                        break;
                    };
                    let (branch, head_sha, head_subject, remote_url, dirty_files, unpushed_commits) =
                        if c.has_git {
                            inspect_git_fast(&c.dir)
                        } else {
                            (None, None, None, None, 0, 0)
                        };
                    let (hoplet_toml_app, hoplet_toml_project) = read_hoplet_toml_hint(&c.dir);
                    local.push(DiscoveredRepo {
                        name: c.name.clone(),
                        path: c.dir.display().to_string(),
                        branch,
                        head_sha,
                        head_subject,
                        remote_url,
                        dirty_files,
                        unpushed_commits,
                        has_dockerfile: c.has_dockerfile,
                        stacks: c.stacks.clone(),
                        modified_epoch: c.modified_epoch,
                        hoplet_toml_app,
                        hoplet_toml_project,
                    });
                }
                if !local.is_empty() {
                    results
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .extend(local);
                }
            });
        }
    });

    let mut found = results.into_inner().unwrap_or_else(|p| p.into_inner());
    found.sort_by(|a, b| {
        b.modified_epoch
            .cmp(&a.modified_epoch)
            .then_with(|| a.name.cmp(&b.name))
    });
    found
}

fn scan_dir_for_repos(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<RepoCandidate>,
) {
    if depth > max_depth || out.len() >= 80 {
        return;
    }
    let Ok(canon) = dir.canonicalize() else {
        return;
    };
    if !seen.insert(canon.clone()) {
        return;
    }

    let has_git = dir.join(".git").exists();
    let stacks = detect_stacks(dir);
    let is_project = has_git || !stacks.is_empty();

    if depth > 0 && is_project {
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
            .to_owned();
        let modified_epoch = std::fs::metadata(dir.join(".git").join("HEAD"))
            .or_else(|_| std::fs::metadata(dir))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let has_dockerfile =
            dir.join("Dockerfile").is_file() || dir.join("Containerfile").is_file();

        out.push(RepoCandidate {
            name,
            dir: dir.to_path_buf(),
            has_git,
            has_dockerfile,
            stacks,
            modified_epoch,
        });
        // Do not descend into subdirs of a git repo.
        if has_git {
            return;
        }
    }

    if depth == max_depth {
        return;
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.')
            || matches!(
                name.as_ref(),
                "node_modules"
                    | "target"
                    | "dist"
                    | "build"
                    | "vendor"
                    | "__pycache__"
                    | "venv"
                    | ".venv"
            )
        {
            continue;
        }
        scan_dir_for_repos(&path, depth + 1, max_depth, seen, out);
    }
}

/// Reads `[remote "origin"]` URL directly from `.git/config` without spawning a process.
fn read_origin_url_from_git_config(dir: &Path) -> Option<String> {
    let git_path = dir.join(".git");
    let config_path = if git_path.is_dir() {
        git_path.join("config")
    } else if git_path.is_file() {
        // Linked worktree / submodule: `.git` file points to `gitdir: ...`.
        let pointer = std::fs::read_to_string(&git_path).ok()?;
        let gitdir = pointer.trim().strip_prefix("gitdir:")?.trim();
        let resolved = if Path::new(gitdir).is_absolute() {
            PathBuf::from(gitdir)
        } else {
            dir.join(gitdir)
        };
        let commondir = resolved.join("commondir");
        if commondir.is_file()
            && let Ok(rel) = std::fs::read_to_string(&commondir)
        {
            resolved.join(rel.trim()).join("config")
        } else {
            resolved.join("config")
        }
    } else {
        return None;
    };
    let text = std::fs::read_to_string(config_path).ok()?;
    let mut in_origin = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_origin = line.eq_ignore_ascii_case("[remote \"origin\"]");
            continue;
        }
        if in_origin
            && let Some((k, v)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case("url")
        {
            let url = v.trim();
            if !url.is_empty() {
                return Some(url.to_owned());
            }
        }
    }
    None
}

/// Collapses 6 git subprocesses into 2 (`git status --porcelain=v2 --branch` + `git log -1`)
/// plus direct `.git/config` reading.
fn inspect_git_fast(
    dir: &Path,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    usize,
    usize,
) {
    let mut branch: Option<String> = None;
    let mut dirty_files: usize = 0;
    let mut unpushed_commits: usize = 0;

    if let Some(status_out) = run_git(dir, &["status", "--porcelain=v2", "--branch"]) {
        for line in status_out.lines() {
            if let Some(rest) = line.strip_prefix("# branch.head ") {
                let b = rest.trim();
                if !b.is_empty() {
                    branch = Some(if b == "(detached)" {
                        "HEAD".into()
                    } else {
                        b.to_owned()
                    });
                }
            } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
                // Format: `+ahead -behind`
                if let Some(ahead_tok) = rest.split_whitespace().next()
                    && let Some(n) = ahead_tok
                        .strip_prefix('+')
                        .and_then(|s| s.parse::<usize>().ok())
                {
                    unpushed_commits = n;
                }
            } else if !line.starts_with('#') && !line.trim().is_empty() {
                dirty_files += 1;
            }
        }
    }

    let (head_sha, head_subject) = run_git(dir, &["log", "-1", "--format=%h\x1f%s"])
        .map(|s| match s.split_once('\x1f') {
            Some((sha, subj)) => (
                (!sha.trim().is_empty()).then(|| sha.trim().to_owned()),
                (!subj.trim().is_empty()).then(|| subj.trim().to_owned()),
            ),
            None => (None, None),
        })
        .unwrap_or((None, None));

    let remote_url = read_origin_url_from_git_config(dir)
        .or_else(|| run_git(dir, &["remote", "get-url", "origin"]));

    (
        branch,
        head_sha,
        head_subject,
        remote_url,
        dirty_files,
        unpushed_commits,
    )
}

fn run_git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

pub fn inspect_repo(path: &str) -> Result<LocalGitStatus> {
    let dir = Path::new(path);
    if !dir.is_dir() {
        bail!("directory does not exist: {path}");
    }
    let has_dockerfile = dir.join("Dockerfile").is_file() || dir.join("Containerfile").is_file();
    let stacks = detect_stacks(dir);
    let (hoplet_toml_app, hoplet_toml_project) = read_hoplet_toml_hint(dir);
    let is_git = run_git(dir, &["rev-parse", "--is-inside-work-tree"]).is_some_and(|s| s == "true");
    if !is_git {
        return Ok(LocalGitStatus {
            path: dir.display().to_string(),
            is_git_repo: false,
            branch: None,
            head_sha: None,
            head_subject: None,
            remote_url: None,
            dirty_files: 0,
            unpushed_commits: 0,
            has_dockerfile,
            stacks,
            hoplet_toml_app,
            hoplet_toml_project,
        });
    }

    let (branch, head_sha, head_subject, remote_url, dirty_files, unpushed_commits) =
        inspect_git_fast(dir);

    Ok(LocalGitStatus {
        path: dir.display().to_string(),
        is_git_repo: true,
        branch,
        head_sha,
        head_subject,
        remote_url,
        dirty_files,
        unpushed_commits,
        has_dockerfile,
        stacks,
        hoplet_toml_app,
        hoplet_toml_project,
    })
}

/// Returns the list of modified/untracked files and a bounded unified `git diff`
/// for the working tree at `path`.
pub fn inspect_repo_diff(path: &str) -> Result<LocalGitDiff> {
    const MAX_DIFF_BYTES: usize = 32 * 1024;
    let dir = Path::new(path);
    if !dir.is_dir() {
        bail!("directory does not exist: {path}");
    }
    let mut files = Vec::new();
    if let Some(porcelain) = run_git(dir, &["status", "--porcelain=v1", "-uall"]) {
        for line in porcelain.lines() {
            if line.len() < 4 {
                continue;
            }
            let status = line[..2].trim().to_owned();
            let file_path = line[3..].trim().to_owned();
            if !file_path.is_empty() {
                files.push(LocalGitDirtyFile {
                    status: if status.is_empty() {
                        "M".into()
                    } else {
                        status
                    },
                    path: file_path,
                });
            }
        }
    }
    let raw_diff = run_git(dir, &["diff", "--no-color", "HEAD"])
        .or_else(|| run_git(dir, &["diff", "--no-color"]))
        .unwrap_or_default();
    let (diff, truncated) = if raw_diff.len() > MAX_DIFF_BYTES {
        let mut end = MAX_DIFF_BYTES;
        while end > 0 && !raw_diff.is_char_boundary(end) {
            end -= 1;
        }
        (raw_diff[..end].to_owned(), true)
    } else {
        (raw_diff, false)
    };
    Ok(LocalGitDiff {
        files,
        diff,
        truncated,
    })
}

/// Uploads the local checkout (honoring `.gitignore` & `.dockerignore`, skipping `.git`
/// and symlinks) using Hoplet's deduplicated content-addressed blob API, streaming the
/// zstd delta tarball from disk with live progress, and triggers a deployment.
pub async fn deploy_local_checkout<F>(
    client: &Client,
    app_id: &str,
    repo_path: &str,
    dockerfile_path: Option<String>,
    on_progress: F,
) -> Result<Deployment>
where
    F: Fn(LocalBuildProgress) + Send + Sync + 'static,
{
    let on_progress = Arc::new(on_progress);
    let root = Path::new(repo_path).to_path_buf();
    if !root.is_dir() {
        bail!("local path is not a directory: {repo_path}");
    }

    on_progress(LocalBuildProgress {
        stage: "upload".into(),
        line: format!("Scanning {repo_path} (respecting .gitignore & .dockerignore)…"),
    });

    // Stream-hash files in parallel without loading the entire repository into RAM.
    let df_for_scan = dockerfile_path.clone();
    let (entries, paths_by_hash, skipped_dirs) =
        tokio::task::spawn_blocking(move || collect_source_entries(&root, df_for_scan.as_deref()))
            .await
            .context("scanning local checkout")??;

    if !skipped_dirs.is_empty() {
        on_progress(LocalBuildProgress {
            stage: "upload".into(),
            line: format!(
                "Skipped top-level build dirs: {} (add .hopletignore to customize)",
                skipped_dirs.join(", ")
            ),
        });
    }

    if entries.is_empty() {
        bail!("no deployable files found in {repo_path}");
    }

    let unique_hashes: Vec<String> = paths_by_hash.keys().cloned().collect();
    let check = client
        .check_blobs(&unique_hashes)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    // Stream ONLY missing blobs directly into a zstd-compressed temp tarball (zero RAM buffering).
    if check.missing.is_empty() {
        on_progress(LocalBuildProgress {
            stage: "upload".into(),
            line: format!(
                "All {} file(s) already cached on server (0 B delta)",
                unique_hashes.len()
            ),
        });
    } else {
        on_progress(LocalBuildProgress {
            stage: "upload".into(),
            line: format!(
                "Packing {} changed file(s) ({} cached) into zstd delta…",
                check.missing.len(),
                check.present.len()
            ),
        });
        let missing = check.missing.clone();
        let (tmp_delta, comp_len) =
            tokio::task::spawn_blocking(move || -> Result<(tempfile::NamedTempFile, u64)> {
                let tmp = tempfile::NamedTempFile::new().context("creating temp delta file")?;
                let dst = tmp.reopen()?;
                let mut enc = zstd::stream::write::Encoder::new(dst, 3)
                    .context("initializing zstd encoder for source delta")?;
                {
                    let mut builder = tar::Builder::new(&mut enc);
                    for hash in &missing {
                        if let Some(abs_path) = paths_by_hash.get(hash) {
                            let mut f = std::fs::File::open(abs_path)
                                .with_context(|| format!("opening {}", abs_path.display()))?;
                            let meta = f.metadata()?;
                            let mut hdr = tar::Header::new_gnu();
                            hdr.set_size(meta.len());
                            hdr.set_mode(0o644);
                            hdr.set_cksum();
                            builder.append_data(&mut hdr, hash, &mut f)?;
                        }
                    }
                    builder.finish()?;
                }
                enc.finish().context("finishing zstd delta stream")?;
                let len = std::fs::metadata(tmp.path())?.len();
                Ok((tmp, len))
            })
            .await
            .context("compressing source batch")??;

        on_progress(LocalBuildProgress {
            stage: "upload".into(),
            line: format!("Uploading delta ({} zstd)…", format_human_bytes(comp_len)),
        });

        let last_pct = Arc::new(AtomicU64::new(0));
        let prog_cb = Arc::clone(&on_progress);
        client
            .upload_blob_batch_file_with_progress(tmp_delta.path(), move |sent, total| {
                if total >= 256 * 1024 {
                    let pct = sent.saturating_mul(100) / total.max(1);
                    let bucket = pct / 20;
                    if bucket > last_pct.load(Ordering::Relaxed) && pct < 100 {
                        last_pct.store(bucket, Ordering::Relaxed);
                        prog_cb(LocalBuildProgress {
                            stage: "upload".into(),
                            line: format!(
                                "Uploading delta: {pct}% ({} / {})",
                                format_human_bytes(sent),
                                format_human_bytes(total)
                            ),
                        });
                    }
                }
            })
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    on_progress(LocalBuildProgress {
        stage: "deploy".into(),
        line: "Triggering remote build and zero-downtime swap…".into(),
    });
    let label = Path::new(repo_path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned);
    let deployment = client
        .deploy_local_source(
            app_id,
            &LocalSourceDeployRequest {
                files: entries,
                dockerfile: dockerfile_path,
                label,
            },
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(deployment)
}

/// Validates a local pre-compiled Linux ELF binary (magic + CPU architecture vs server),
/// streams it zstd-compressed from a temp file with progress, and triggers a direct
/// `scratch`/`distroless` binary deployment.
#[allow(clippy::too_many_arguments)]
pub async fn deploy_local_binary<F>(
    client: &Client,
    app_id: &str,
    binary_path: &str,
    port: Option<u16>,
    args: Vec<String>,
    base_image: Option<String>,
    on_progress: F,
) -> Result<Deployment>
where
    F: Fn(LocalBuildProgress) + Send + Sync + 'static,
{
    let on_progress = Arc::new(on_progress);
    let bin_path = PathBuf::from(binary_path.trim());
    if !bin_path.is_file() {
        bail!("binary does not exist or is not a file: {binary_path}");
    }

    // Inspect ELF magic and CPU architecture locally before uploading anything.
    let bin_for_elf = bin_path.clone();
    let elf_arch = tokio::task::spawn_blocking(move || -> Result<Option<&'static str>> {
        let mut f = std::fs::File::open(&bin_for_elf)?;
        let mut head = [0u8; 64];
        let n = f.read(&mut head)?;
        if n < 4 || &head[0..4] != b"\x7fELF" {
            bail!(
                "{} is not a Linux ELF binary. Cross-compile for Linux first (e.g. `GOOS=linux GOARCH=amd64 go build` or `cargo build --release --target x86_64-unknown-linux-musl`).",
                bin_for_elf.display()
            );
        }
        if n < 20 || head[5] != 1 {
            return Ok(None);
        }
        let e_machine = u16::from_le_bytes([head[18], head[19]]);
        Ok(match e_machine {
            62 => Some("amd64"),
            183 => Some("arm64"),
            3 => Some("386"),
            40 => Some("arm"),
            243 => Some("riscv64"),
            _ => None,
        })
    })
    .await
    .context("inspecting ELF header")??;

    if let Some(bin_arch) = elf_arch
        && let Ok(meta) = client.meta().await
        && let Some(server_arch) = meta.arch.as_deref()
        && bin_arch != server_arch
    {
        bail!(
            "linux/{bin_arch} binary cannot run on this linux/{server_arch} server. Cross-compile for linux/{server_arch} first."
        );
    }

    let filename = bin_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("app")
        .to_owned();
    on_progress(LocalBuildProgress {
        stage: "upload".into(),
        line: format!("Hashing binary `{filename}`…"),
    });

    let bin_for_hash = bin_path.clone();
    let (sha256, raw_size, _) =
        tokio::task::spawn_blocking(move || stream_hash_file(&bin_for_hash))
            .await
            .context("hashing binary")??;

    let check = client
        .check_blobs(std::slice::from_ref(&sha256))
        .await
        .map_err(|e| anyhow::anyhow!("checking server blob cache: {e}"))?;

    if check.missing.is_empty() {
        on_progress(LocalBuildProgress {
            stage: "upload".into(),
            line: "Binary already cached on server (0 B uploaded)".into(),
        });
    } else {
        on_progress(LocalBuildProgress {
            stage: "upload".into(),
            line: format!(
                "Compressing `{filename}` ({} raw) with zstd…",
                format_human_bytes(raw_size)
            ),
        });
        let bin_for_zst = bin_path.clone();
        let (tmp_zst, comp_len) =
            tokio::task::spawn_blocking(move || -> Result<(tempfile::NamedTempFile, u64)> {
                let tmp = tempfile::NamedTempFile::new().context("creating temp zstd binary")?;
                let src = std::fs::File::open(&bin_for_zst)?;
                let mut reader = std::io::BufReader::with_capacity(256 * 1024, src);
                let dst = tmp.reopen()?;
                let level = if raw_size > 4 * 1024 * 1024 { 1 } else { 3 };
                let mut enc = zstd::stream::write::Encoder::new(dst, level)?;
                std::io::copy(&mut reader, &mut enc)?;
                enc.finish()?;
                let len = std::fs::metadata(tmp.path())?.len();
                Ok((tmp, len))
            })
            .await
            .context("compressing binary")??;

        on_progress(LocalBuildProgress {
            stage: "upload".into(),
            line: format!(
                "Uploading `{filename}` ({} compressed)…",
                format_human_bytes(comp_len)
            ),
        });
        let last_pct = Arc::new(AtomicU64::new(0));
        let prog_cb = Arc::clone(&on_progress);
        client
            .upload_blob_file_with_progress(
                &sha256,
                tmp_zst.path(),
                "application/zstd",
                move |sent, total| {
                    if total >= 256 * 1024 {
                        let pct = sent.saturating_mul(100) / total.max(1);
                        let bucket = pct / 20;
                        if bucket > last_pct.load(Ordering::Relaxed) && pct < 100 {
                            last_pct.store(bucket, Ordering::Relaxed);
                            prog_cb(LocalBuildProgress {
                                stage: "upload".into(),
                                line: format!(
                                    "Uploading binary: {pct}% ({} / {})",
                                    format_human_bytes(sent),
                                    format_human_bytes(total)
                                ),
                            });
                        }
                    }
                },
            )
            .await
            .map_err(|e| anyhow::anyhow!("uploading binary: {e}"))?;
    }

    on_progress(LocalBuildProgress {
        stage: "deploy".into(),
        line: "Wrapping binary into minimal OCI image and starting zero-downtime swap…".into(),
    });
    let deployment = client
        .deploy_binary(
            app_id,
            &BinaryDeployRequest {
                sha256,
                filename,
                args,
                base_image,
                port,
            },
        )
        .await
        .map_err(|e| anyhow::anyhow!("deploying binary: {e}"))?;
    Ok(deployment)
}

fn stream_hash_file(path: &Path) -> Result<(String, u64, u32)> {
    let mut f = std::fs::File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let meta = f.metadata()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o777
    };
    #[cfg(not(unix))]
    let mode = 0o644u32;
    Ok((hex::encode(hasher.finalize()), meta.len(), mode))
}

pub(crate) fn collect_source_entries(
    root: &Path,
    explicit_dockerfile: Option<&str>,
) -> Result<(Vec<ContextFileEntry>, HashMap<String, PathBuf>, Vec<String>)> {
    let has_hopletignore = hoplet_config::ignore_file_in(root).is_file();
    let skipped_top_dirs = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let skipped_for_filter = Arc::clone(&skipped_top_dirs);

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .follow_links(false)
        .add_custom_ignore_filename(".dockerignore")
        .add_custom_ignore_filename(hoplet_config::IGNORE_FILE)
        .filter_entry(move |e| {
            let name = e.file_name().to_string_lossy();
            if name == ".git" || name == ".hoplet" {
                return false;
            }
            // Scope implicit build-artifact exclusions to top-level directories only
            // so nested tracked paths like `src/target/helper.txt` are never dropped.
            if !has_hopletignore
                && e.depth() == 1
                && e.file_type().is_some_and(|ft| ft.is_dir())
                && matches!(
                    name.as_ref(),
                    "node_modules"
                        | ".next"
                        | "dist"
                        | ".venv"
                        | "__pycache__"
                        | ".turbo"
                        | "target"
                )
            {
                if let Ok(mut list) = skipped_for_filter.lock() {
                    list.push(name.into_owned());
                }
                return false;
            }
            true
        })
        .build();

    let mut candidates: Vec<(PathBuf, String)> = Vec::new();
    let mut seen_rel: HashSet<String> = HashSet::new();
    for item in walker {
        let entry = item?;
        let path = entry.path();
        if path == root {
            continue;
        }
        // Strictly use `symlink_metadata` so symlinks are NEVER followed or exfiltrated.
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.is_empty() || rel == ".git" || rel.starts_with(".git/") {
            continue;
        }
        if seen_rel.insert(rel.clone()) {
            candidates.push((path.to_path_buf(), rel));
        }
    }

    // Preserve Dockerfile, Containerfile, explicit dockerfile, and .dockerignore even
    // if matched by an ignore file (matching CLI `scan_context` and Docker semantics).
    let mut must_keep: Vec<String> = vec![
        "Dockerfile".into(),
        "Containerfile".into(),
        ".dockerignore".into(),
    ];
    if let Some(df) = explicit_dockerfile.map(str::trim).filter(|s| !s.is_empty()) {
        must_keep.push(df.trim_start_matches("./").replace('\\', "/"));
    }
    for rel_str in must_keep {
        if seen_rel.contains(&rel_str) {
            continue;
        }
        let candidate = root.join(&rel_str);
        if let Ok(meta) = std::fs::symlink_metadata(&candidate)
            && meta.is_file()
        {
            seen_rel.insert(rel_str.clone());
            candidates.push((candidate, rel_str));
        }
    }

    let mut skipped = skipped_top_dirs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    skipped.sort();
    skipped.dedup();

    if candidates.is_empty() {
        return Ok((Vec::new(), HashMap::new(), skipped));
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8)
        .min(candidates.len());
    let next_idx = AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<(ContextFileEntry, PathBuf)>> =
        std::sync::Mutex::new(Vec::with_capacity(candidates.len()));
    let first_err: std::sync::Mutex<Option<anyhow::Error>> = std::sync::Mutex::new(None);

    std::thread::scope(|s| {
        for _ in 0..workers {
            let candidates = &candidates;
            let next_idx = &next_idx;
            let results = &results;
            let first_err = &first_err;
            s.spawn(move || {
                let mut local = Vec::new();
                loop {
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    let Some((abs_path, rel)) = candidates.get(idx) else {
                        break;
                    };
                    match stream_hash_file(abs_path) {
                        Ok((sha, size, mode)) => local.push((
                            ContextFileEntry {
                                path: rel.clone(),
                                sha256: sha,
                                mode,
                                size,
                            },
                            abs_path.clone(),
                        )),
                        Err(e) => {
                            let mut g = first_err.lock().unwrap_or_else(|p| p.into_inner());
                            if g.is_none() {
                                *g = Some(e);
                            }
                            break;
                        }
                    }
                }
                if !local.is_empty() {
                    results
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .extend(local);
                }
            });
        }
    });

    if let Some(err) = first_err.into_inner().unwrap_or_else(|p| p.into_inner()) {
        return Err(err);
    }

    let mut pairs = results.into_inner().unwrap_or_else(|p| p.into_inner());
    pairs.sort_by(|a, b| a.0.path.cmp(&b.0.path));
    let mut entries = Vec::with_capacity(pairs.len());
    let mut paths_by_hash = HashMap::new();
    for (entry, abs_path) in pairs {
        paths_by_hash
            .entry(entry.sha256.clone())
            .or_insert(abs_path);
        entries.push(entry);
    }
    Ok((entries, paths_by_hash, skipped))
}

// ---------------------------------------------------------------------------
// Local OCI image build + deduplicated layer deploy (Docker / Podman / Railpack)
// ---------------------------------------------------------------------------

const RAILPACK_VERSION: &str = "0.43.0";
const RAILPACK_FRONTEND: &str = "ghcr.io/railwayapp/railpack-frontend:v0.43.0@sha256:355ef61fae6f2551103cd8b10c710cb07167dd353d561f15c69b8d7ac1c676cc";
const RAILPACK_DOWNLOAD_LIMIT: u64 = 64 * 1024 * 1024;
static RAILPACK_FETCH_LOCK: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalBuildEnv {
    pub engine: Option<String>,
    pub has_buildx: bool,
    pub has_railpack: bool,
    pub can_auto_fetch_railpack: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalBuildProgress {
    pub stage: String,
    pub line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalBuildDeployResult {
    pub deployment: Deployment,
    pub mode: String,
    pub total_layers: usize,
    pub uploaded_layers: usize,
    pub cached_layers: usize,
    pub uploaded_bytes_compressed: u64,
}

fn can_auto_fetch_railpack() -> bool {
    cfg!(target_os = "linux") && matches!(std::env::consts::ARCH, "x86_64" | "aarch64")
}

fn railpack_cache_path() -> Option<PathBuf> {
    dirs::cache_dir().map(|c| c.join("hoplet").join("bin").join("railpack"))
}

fn find_local_railpack_sync() -> Option<PathBuf> {
    if let Some(cached) = railpack_cache_path()
        && cached.is_file()
    {
        return Some(cached);
    }
    let path = std::env::var_os("PATH")?;
    let exe_name = if cfg!(windows) {
        "railpack.exe"
    } else {
        "railpack"
    };
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

async fn cmd_succeeds(program: &str, args: &[&str]) -> bool {
    TokioCommand::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}

/// Inspects local container/Railpack build capabilities on the workstation.
pub async fn detect_local_build_env() -> LocalBuildEnv {
    let has_docker = cmd_succeeds("docker", &["version"]).await;
    let has_buildx = has_docker && cmd_succeeds("docker", &["buildx", "version"]).await;
    let has_podman = if has_docker {
        false
    } else {
        cmd_succeeds("podman", &["version"]).await
    };
    let engine = if has_docker {
        Some("docker".to_string())
    } else if has_podman {
        Some("podman".to_string())
    } else {
        None
    };
    let has_railpack = find_local_railpack_sync().is_some();
    LocalBuildEnv {
        engine,
        has_buildx,
        has_railpack,
        can_auto_fetch_railpack: can_auto_fetch_railpack(),
    }
}

pub(crate) fn detect_dockerfile_candidate(dir: &Path, explicit: Option<&str>) -> Option<String> {
    if let Some(df) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return dir.join(df).is_file().then(|| df.to_string());
    }
    for name in ["Dockerfile", "Containerfile"] {
        if dir.join(name).is_file() {
            return Some(name.to_string());
        }
    }
    None
}

async fn ensure_local_railpack<F>(on_progress: &F) -> Result<PathBuf>
where
    F: Fn(LocalBuildProgress) + Send + Sync,
{
    if let Some(found) = find_local_railpack_sync() {
        return Ok(found);
    }
    let _guard = RAILPACK_FETCH_LOCK.lock().await;
    if let Some(found) = find_local_railpack_sync() {
        return Ok(found);
    }

    if !can_auto_fetch_railpack() {
        bail!(
            "`railpack` is not installed on PATH. Install Railpack (https://railpack.com) or add a Dockerfile to this project."
        );
    }

    let (asset_name, expected_sha) = match std::env::consts::ARCH {
        "x86_64" => (
            "railpack-v0.43.0-x86_64-unknown-linux-musl.tar.gz",
            "248a8f60f36854aabed6124113631078a802de3461660855fc4de9c26065c1fb",
        ),
        "aarch64" => (
            "railpack-v0.43.0-arm64-unknown-linux-musl.tar.gz",
            "732ece14eb4f4676a43ebba19431f954edf7b130acb76159ef0f2ff86ac42ac9",
        ),
        other => bail!("No Railpack binary for {other}; add a Dockerfile to build locally"),
    };

    let dest = railpack_cache_path().context("could not resolve local cache directory")?;
    on_progress(LocalBuildProgress {
        stage: "prepare".into(),
        line: format!("Downloading pinned Railpack v{RAILPACK_VERSION}…"),
    });

    let url = format!(
        "https://github.com/railwayapp/railpack/releases/download/v{RAILPACK_VERSION}/{asset_name}"
    );
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()?;
    let resp = http
        .get(&url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .context("downloading Railpack")?;
    if resp
        .content_length()
        .is_some_and(|n| n > RAILPACK_DOWNLOAD_LIMIT)
    {
        bail!("Railpack archive exceeds size limit");
    }
    let bytes = resp.bytes().await.context("downloading Railpack")?;
    if bytes.len() as u64 > RAILPACK_DOWNLOAD_LIMIT {
        bail!("Railpack archive exceeds size limit");
    }
    let got = hex::encode(Sha256::digest(&bytes));
    if got != expected_sha {
        bail!("Railpack download checksum mismatch (got {got})");
    }

    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || unpack_railpack(&bytes, &dest_clone))
        .await
        .context("unpacking Railpack")??;
    Ok(dest)
}

fn unpack_railpack(archive: &[u8], dest: &Path) -> Result<()> {
    let dir = dest.parent().context("missing parent dir for railpack")?;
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
                .take(RAILPACK_DOWNLOAD_LIMIT * 4)
                .read_to_end(&mut data)?;
            let tmp = tempfile::NamedTempFile::new_in(dir)?;
            std::fs::write(tmp.path(), &data)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o755))?;
            }
            tmp.persist(dest).context("installing railpack binary")?;
            return Ok(());
        }
    }
    bail!("Railpack archive did not contain a `railpack` binary")
}

/// Checks whether a project has a pnpm v10+ settings-only `pnpm-workspace.yaml`
/// (missing/empty `packages:`) while `package.json` omits `packageManager`.
fn needs_pnpm_v10_plan_patch(dir: &Path) -> bool {
    let Ok(ws_yaml) = std::fs::read_to_string(dir.join("pnpm-workspace.yaml")) else {
        return false;
    };
    let mut in_packages = false;
    let mut has_packages_entry = false;
    for raw in ws_yaml.lines() {
        let line = raw.split('#').next().unwrap_or("");
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            if let Some(rest) = trimmed.strip_prefix("packages:") {
                let rest = rest.trim();
                if rest.starts_with('[') && rest.ends_with(']') {
                    let inner = rest[1..rest.len() - 1].trim();
                    if !inner.is_empty() {
                        has_packages_entry = true;
                        break;
                    }
                    in_packages = false;
                } else {
                    in_packages = true;
                }
            } else {
                in_packages = false;
            }
        } else if in_packages && trimmed.starts_with('-') && !trimmed[1..].trim().is_empty() {
            has_packages_entry = true;
            break;
        }
    }
    if has_packages_entry {
        return false;
    }

    let Ok(pkg_raw) = std::fs::read_to_string(dir.join("package.json")) else {
        return false;
    };
    let Ok(pkg) = serde_json::from_str::<serde_json::Value>(&pkg_raw) else {
        return false;
    };
    let Some(obj) = pkg.as_object() else {
        return false;
    };
    obj.get("packageManager").and_then(|v| v.as_str()).is_none()
        && obj
            .get("devEngines")
            .and_then(|d| d.get("packageManager"))
            .is_none()
        && obj
            .get("engines")
            .and_then(|e| e.get("pnpm"))
            .and_then(|v| v.as_str())
            .is_none()
}

/// Upgrades Railpack's generated plan JSON from default pnpm v9 to `10.11.0`
/// without mutating the user's working tree.
pub(crate) fn patch_railpack_plan_pnpm_v10(plan_path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(plan_path) else {
        return false;
    };
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    fn walk(v: &mut serde_json::Value, changed: &mut bool) {
        match v {
            serde_json::Value::Object(map) => {
                for (k, child) in map.iter_mut() {
                    if k == "pnpm"
                        && let Some(ver) = child.as_str()
                        && (ver == "9" || ver.starts_with("9."))
                    {
                        *child = serde_json::Value::String("10.11.0".into());
                        *changed = true;
                    } else if k == "mise.toml"
                        && let Some(toml_str) = child.as_str()
                        && toml_str.contains("pnpm = \"9")
                    {
                        let patched = toml_str
                            .lines()
                            .map(|l| {
                                if l.trim_start().starts_with("pnpm = \"9") {
                                    "pnpm = \"10.11.0\"".to_string()
                                } else {
                                    l.to_string()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        *child = serde_json::Value::String(patched);
                        *changed = true;
                    } else {
                        walk(child, changed);
                    }
                }
            }
            serde_json::Value::Array(arr) => {
                for item in arr {
                    walk(item, changed);
                }
            }
            _ => {}
        }
    }
    let mut changed = false;
    walk(&mut val, &mut changed);
    if !changed {
        return false;
    }
    if let Ok(pretty) = serde_json::to_string_pretty(&val) {
        let _ = std::fs::write(plan_path, pretty);
    }
    true
}

/// Spawns `cmd`, streaming both stdout and stderr lines to `on_progress` and
/// returning the last few error lines if the process exits non-zero.
async fn run_streaming_cmd<F>(
    mut cmd: TokioCommand,
    stage: &str,
    label: &str,
    on_progress: &F,
) -> Result<()>
where
    F: Fn(LocalBuildProgress) + Send + Sync,
{
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .with_context(|| format!("failed to launch `{label}`"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(256);
    if let Some(out) = stdout {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tx.send(line).await.is_err() {
                    break;
                }
            }
        });
    }
    if let Some(err) = stderr {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tx.send(line).await.is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut tail: Vec<String> = Vec::with_capacity(16);
    while let Some(line) = rx.recv().await {
        if !line.trim().is_empty() {
            if tail.len() >= 12 {
                tail.remove(0);
            }
            tail.push(line.clone());
            on_progress(LocalBuildProgress {
                stage: stage.to_string(),
                line,
            });
        }
    }

    let status = child
        .wait()
        .await
        .with_context(|| format!("waiting for `{label}`"))?;
    if !status.success() {
        let detail = if tail.is_empty() {
            String::new()
        } else {
            format!("\n{}", tail.join("\n"))
        };
        bail!("`{label}` failed ({status}){detail}");
    }
    Ok(())
}

/// Streams a saved OCI/Docker tarball into content-addressed files under `blobs_dir`
/// using constant memory (256 KiB buffer) and returns the manifest entries + hash map.
pub(crate) fn stream_extract_tar_blobs(
    saved_tar: &Path,
    blobs_dir: &Path,
) -> Result<(Vec<ArchiveBlobEntry>, HashMap<String, PathBuf>)> {
    std::fs::create_dir_all(blobs_dir)?;
    let mut entries: Vec<ArchiveBlobEntry> = Vec::new();
    let mut blobs_by_hash: HashMap<String, PathBuf> = HashMap::new();

    let file = std::fs::File::open(saved_tar)
        .with_context(|| format!("opening {}", saved_tar.display()))?;
    let mut archive = tar::Archive::new(file);
    let mut buf = vec![0u8; 256 * 1024];

    for item in archive.entries()? {
        let mut item = item?;
        if !item.header().entry_type().is_file() {
            continue;
        }
        let rel = item
            .path()?
            .to_string_lossy()
            .trim_start_matches("./")
            .to_string();
        let mode_bits = item.header().mode().unwrap_or(0o644);

        let mut tmp = tempfile::NamedTempFile::new_in(blobs_dir)?;
        let mut hasher = Sha256::new();
        loop {
            let n = item.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            tmp.write_all(&buf[..n])?;
        }
        tmp.flush()?;
        let sha = hex::encode(hasher.finalize());
        if !blobs_by_hash.contains_key(&sha) {
            let dest = blobs_dir.join(&sha);
            if !dest.exists() {
                tmp.persist(&dest)
                    .context("persisting extracted layer blob")?;
            }
            blobs_by_hash.insert(sha.clone(), dest);
        }
        entries.push(ArchiveBlobEntry {
            archive_path: rel,
            sha256: sha,
            mode: mode_bits,
        });
    }
    Ok((entries, blobs_by_hash))
}

const DEFAULT_LOCAL_DOCKERIGNORE: &str = "\
.git
.hoplet
node_modules
.next
.turbo
.vercel
dist
target
.venv
__pycache__
";

fn write_sidecar_dockerignore(context_dir: &Path, dockerfile_path: &Path) {
    if context_dir.join(".dockerignore").is_file() {
        return;
    }
    let mut sidecar = dockerfile_path.as_os_str().to_os_string();
    sidecar.push(".dockerignore");
    let sidecar_path = PathBuf::from(sidecar);
    let hopletignore = hoplet_config::ignore_file_in(context_dir);
    let contents = if hopletignore.is_file() {
        std::fs::read_to_string(&hopletignore).unwrap_or_else(|_| DEFAULT_LOCAL_DOCKERIGNORE.into())
    } else {
        DEFAULT_LOCAL_DOCKERIGNORE.into()
    };
    let _ = std::fs::write(sidecar_path, contents);
}

fn is_already_compressed_file(path: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 6];
    let Ok(n) = f.read(&mut magic) else {
        return false;
    };
    (n >= 2 && magic[0] == 0x1f && magic[1] == 0x8b)
        || (n >= 4 && magic[0..4] == [0x28, 0xb5, 0x2f, 0xfd])
        || (n >= 6 && magic[0..6] == [0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00])
        || (n >= 3 && magic[0..3] == [b'B', b'Z', b'h'])
}

fn format_human_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GiB", b / GB)
    } else if b >= MB {
        format!("{:.1} MiB", b / MB)
    } else if b >= KB {
        format!("{:.1} KiB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Builds the project OCI image locally (via Dockerfile/Containerfile with Docker Buildx/Podman,
/// or via Railpack + Docker Buildx when no Dockerfile is present), deduplicates layers
/// against the target Hoplet server, uploads only changed layers concurrently, and triggers
/// a zero-downtime deployment.
pub async fn build_and_deploy_local<F>(
    client: &Client,
    app_id: &str,
    repo_path: &str,
    dockerfile_path: Option<String>,
    on_progress: F,
) -> Result<LocalBuildDeployResult>
where
    F: Fn(LocalBuildProgress) + Send + Sync,
{
    let root = Path::new(repo_path).to_path_buf();
    if !root.is_dir() {
        bail!("local path is not a directory: {repo_path}");
    }

    let env = detect_local_build_env().await;
    let Some(engine) = env.engine.clone() else {
        bail!(
            "No local container engine found. Install Docker or Podman on this machine to build locally."
        );
    };

    let app = client
        .get_app(app_id)
        .await
        .map_err(|e| anyhow::anyhow!("loading app metadata: {e}"))?;
    let ts = time::OffsetDateTime::now_utc().unix_timestamp();
    let tag = format!("hoplet/{}:local-{ts}", app.slug);
    let label = root.file_name().and_then(|n| n.to_str()).map(str::to_owned);

    let tmp_dir = tempfile::tempdir().context("creating temporary directory for image export")?;
    let saved_tar = tmp_dir.path().join("image.tar");

    let detected_df = detect_dockerfile_candidate(&root, dockerfile_path.as_deref());
    let (mode, exported_directly) = if let Some(df) = detected_df {
        if engine == "docker" && env.has_buildx {
            let df_src = root.join(&df);
            let df_path = if root.join(".dockerignore").is_file() {
                df_src
            } else {
                let staged = tmp_dir.path().join("Dockerfile.staged");
                let _ = std::fs::copy(&df_src, &staged);
                write_sidecar_dockerignore(&root, &staged);
                staged
            };
            on_progress(LocalBuildProgress {
                stage: "build".into(),
                line: format!(
                    "Building & exporting OCI image locally with Docker Buildx ({df}) -> {tag}"
                ),
            });
            let mut cmd = TokioCommand::new("docker");
            cmd.env("BUILDX_NO_DEFAULT_ATTESTATIONS", "1")
                .args([
                    "buildx",
                    "build",
                    "--progress=plain",
                    "--provenance=false",
                    "-f",
                ])
                .arg(&df_path)
                .arg("--output")
                .arg(format!(
                    "type=docker,name={tag},dest={}",
                    saved_tar.display()
                ))
                .arg(&root);
            run_streaming_cmd(cmd, "build", "docker buildx build", &on_progress).await?;
            ("local-dockerfile".to_string(), true)
        } else {
            on_progress(LocalBuildProgress {
                stage: "build".into(),
                line: format!("Building OCI image locally with `{engine}` ({df}) -> {tag}"),
            });
            let mut cmd = TokioCommand::new(&engine);
            if engine == "docker" {
                cmd.env("DOCKER_BUILDKIT", "1");
            }
            cmd.arg("build")
                .arg("-f")
                .arg(root.join(&df))
                .arg("-t")
                .arg(&tag)
                .arg(&root);
            run_streaming_cmd(cmd, "build", &format!("{engine} build"), &on_progress).await?;
            ("local-dockerfile".to_string(), false)
        }
    } else {
        if !env.has_buildx {
            bail!(
                "No Dockerfile found in `{}` and `docker buildx` is not available locally. Install Docker Buildx (for Railpack) or add a Dockerfile.",
                root.display()
            );
        }
        let railpack_bin = ensure_local_railpack(&on_progress).await?;
        let plan_dir = tempfile::tempdir().context("creating temporary directory for Railpack")?;
        let plan_out = plan_dir.path().join("railpack-plan.json");
        let info_out = plan_dir.path().join("railpack-info.json");

        on_progress(LocalBuildProgress {
            stage: "prepare".into(),
            line: "Preparing local Railpack build plan…".into(),
        });
        let mut prep = TokioCommand::new(&railpack_bin);
        prep.arg("prepare")
            .arg("--plan-out")
            .arg(&plan_out)
            .arg("--info-out")
            .arg(&info_out)
            .arg("--error-missing-start")
            .arg("--")
            .arg(&root);
        if let Some(bc) = app.build_cmd.as_deref().filter(|s| !s.trim().is_empty()) {
            prep.env("RAILPACK_BUILD_CMD", bc);
        }
        if let Some(sc) = app.start_cmd.as_deref().filter(|s| !s.trim().is_empty()) {
            prep.env("RAILPACK_START_CMD", sc);
        }
        run_streaming_cmd(prep, "prepare", "railpack prepare", &on_progress).await?;

        if needs_pnpm_v10_plan_patch(&root) && patch_railpack_plan_pnpm_v10(&plan_out) {
            on_progress(LocalBuildProgress {
                stage: "prepare".into(),
                line: "Detected pnpm v10+ pnpm-workspace.yaml without `packages:` — pinned pnpm@10.11.0 in build plan".into(),
            });
        }
        write_sidecar_dockerignore(&root, &plan_out);

        on_progress(LocalBuildProgress {
            stage: "build".into(),
            line: format!(
                "Building & exporting OCI image locally with Docker Buildx + Railpack -> {tag}"
            ),
        });
        let mut build = TokioCommand::new("docker");
        build
            .env("BUILDX_NO_DEFAULT_ATTESTATIONS", "1")
            .args([
                "buildx",
                "build",
                "--progress=plain",
                "--provenance=false",
                "-f",
            ])
            .arg(&plan_out)
            .arg("--build-arg")
            .arg(format!("BUILDKIT_SYNTAX={RAILPACK_FRONTEND}"))
            .arg("--build-arg")
            .arg(format!("RAILPACK_CACHE_KEY=hoplet-app-{}", app.id))
            .arg("--build-arg")
            .arg("NEXT_TELEMETRY_DISABLED=1")
            .arg("--output")
            .arg(format!(
                "type=docker,name={tag},dest={}",
                saved_tar.display()
            ))
            .arg(&root);
        run_streaming_cmd(build, "build", "docker buildx build", &on_progress).await?;
        ("local-railpack".to_string(), true)
    };

    if !exported_directly {
        on_progress(LocalBuildProgress {
            stage: "export".into(),
            line: format!("Exporting OCI image layers from `{engine}`…"),
        });
        let mut save = TokioCommand::new(&engine);
        save.args(["save", "-o"]).arg(&saved_tar).arg(&tag);
        run_streaming_cmd(save, "export", &format!("{engine} save"), &on_progress).await?;
    }

    on_progress(LocalBuildProgress {
        stage: "export".into(),
        line: "Hashing image layers for deduplication…".into(),
    });
    let blobs_dir = tmp_dir.path().join("blobs");
    let saved_tar_clone = saved_tar.clone();
    let blobs_dir_clone = blobs_dir.clone();
    let (entries, blobs_by_hash) = tokio::task::spawn_blocking(move || {
        stream_extract_tar_blobs(&saved_tar_clone, &blobs_dir_clone)
    })
    .await
    .context("extracting image tar layers")??;
    let _ = std::fs::remove_file(&saved_tar);

    let unique_hashes: Vec<String> = blobs_by_hash.keys().cloned().collect();
    let check = client
        .check_blobs(&unique_hashes)
        .await
        .map_err(|e| anyhow::anyhow!("checking server blob cache: {e}"))?;
    let total_layers = unique_hashes.len();
    let cached_layers = check.present.len();
    let uploaded_layers = check.missing.len();

    on_progress(LocalBuildProgress {
        stage: "upload".into(),
        line: format!(
            "Layer diff: {uploaded_layers} to upload, {cached_layers} already cached on server"
        ),
    });

    let zst_dir = tmp_dir.path().join("zst");
    let _ = std::fs::create_dir_all(&zst_dir);
    let upload_jobs: Vec<(usize, String, PathBuf)> = check
        .missing
        .iter()
        .enumerate()
        .filter_map(|(idx, sha)| {
            blobs_by_hash
                .get(sha)
                .map(|p| (idx, sha.clone(), p.clone()))
        })
        .collect();

    let mut upload_stream = stream::iter(upload_jobs)
        .map(|(idx, sha, blob_path)| {
            let client = client.clone();
            let zst_dir = zst_dir.clone();
            async move {
                let sha_for_file = sha.clone();
                let (upload_path, content_type, wire_bytes, cleanup_path) =
                    tokio::task::spawn_blocking(
                        move || -> Result<(PathBuf, &'static str, u64, Option<PathBuf>)> {
                            let raw_size = std::fs::metadata(&blob_path)?.len();
                            if is_already_compressed_file(&blob_path) {
                                return Ok((blob_path, "application/octet-stream", raw_size, None));
                            }
                            let zst_path = zst_dir.join(format!("{sha_for_file}.zst"));
                            let src = std::fs::File::open(&blob_path)?;
                            let dst = std::fs::File::create(&zst_path)?;
                            let level = if raw_size > 1024 * 1024 { 1 } else { 3 };
                            let mut enc = zstd::stream::write::Encoder::new(dst, level)
                                .context("initializing zstd encoder")?;
                            let mut reader = std::io::BufReader::with_capacity(256 * 1024, src);
                            std::io::copy(&mut reader, &mut enc)
                                .context("compressing layer blob")?;
                            enc.finish().context("finishing zstd layer stream")?;
                            let comp_len = std::fs::metadata(&zst_path)?.len();
                            Ok((
                                zst_path.clone(),
                                "application/zstd",
                                comp_len,
                                Some(zst_path),
                            ))
                        },
                    )
                    .await
                    .context("compressing layer blob")??;

                let res = client
                    .upload_blob_file(&sha, &upload_path, content_type)
                    .await
                    .map_err(|e| anyhow::anyhow!("uploading layer {}: {e}", idx + 1));
                if let Some(p) = cleanup_path {
                    let _ = std::fs::remove_file(p);
                }
                res?;
                Ok::<u64, anyhow::Error>(wire_bytes)
            }
        })
        .buffer_unordered(4);

    let mut total_compressed = 0u64;
    let mut completed = 0usize;
    while let Some(res) = upload_stream.next().await {
        let wire_bytes = res?;
        completed += 1;
        total_compressed += wire_bytes;
        on_progress(LocalBuildProgress {
            stage: "upload".into(),
            line: format!(
                "Uploaded layer {completed}/{uploaded_layers} ({})…",
                format_human_bytes(wire_bytes)
            ),
        });
    }

    on_progress(LocalBuildProgress {
        stage: "deploy".into(),
        line: "Streaming image into server engine and starting zero-downtime swap…".into(),
    });
    let deployment = client
        .deploy_local_image(
            app_id,
            &LocalImageDeployRequest {
                image_ref: tag,
                entries,
                label,
            },
        )
        .await
        .map_err(|e| anyhow::anyhow!("deploying local image: {e}"))?;

    on_progress(LocalBuildProgress {
        stage: "deploy".into(),
        line: format!(
            "Deployment {} started on server",
            &deployment.id[deployment.id.len().saturating_sub(6)..]
        ),
    });

    Ok(LocalBuildDeployResult {
        deployment,
        mode,
        total_layers,
        uploaded_layers,
        cached_layers,
        uploaded_bytes_compressed: total_compressed,
    })
}

fn strip_port(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return &authority[..=end + 1];
        }
        return authority;
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => authority,
    }
}

fn extract_web_authority_and_host(github_web: &str) -> Option<(String, String)> {
    let trimmed = github_web.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let after_scheme = if lower.starts_with("https://") {
        &trimmed[8..]
    } else if lower.starts_with("http://") {
        &trimmed[7..]
    } else {
        trimmed
    };
    let authority = after_scheme.split('/').next()?.trim().to_ascii_lowercase();
    if authority.is_empty() {
        return None;
    }
    let hostname = strip_port(&authority).to_string();
    if hostname.is_empty() {
        return None;
    }
    Some((authority, hostname))
}

/// Extracts `(owner, repo)` from a GitHub HTTPS or SSH URL matching `github_web`
/// (e.g. `https://github.com` or a GitHub Enterprise Server URL such as
/// `https://github.enterprise.internal`).
pub(crate) fn parse_github_owner_repo_for_web(
    raw: &str,
    github_web: &str,
) -> Option<(String, String)> {
    let (web_authority, web_host) = extract_web_authority_and_host(github_web)?;
    let trimmed = raw.trim().trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();

    let rest = if lower.starts_with("https://") || lower.starts_with("http://") {
        let scheme_len = if lower.starts_with("https://") { 8 } else { 7 };
        let after_scheme = &trimmed[scheme_len..];
        let (url_authority, path) = after_scheme.split_once('/')?;
        let url_authority = url_authority
            .rsplit_once('@')
            .map(|(_, host)| host)
            .unwrap_or(url_authority)
            .to_ascii_lowercase();
        if url_authority != web_authority {
            return None;
        }
        path
    } else if lower.starts_with("git@") {
        let after_user = &trimmed[4..];
        let (ssh_host, path) = after_user.split_once(':')?;
        if ssh_host.to_ascii_lowercase() != web_host {
            return None;
        }
        path
    } else if lower.starts_with("ssh://git@") {
        let after_user = &trimmed[10..];
        let (ssh_authority, path) = after_user.split_once('/')?;
        let ssh_host = strip_port(&ssh_authority.to_ascii_lowercase()).to_string();
        if ssh_host != web_host {
            return None;
        }
        path
    } else {
        return None;
    };

    let rest = rest
        .strip_suffix(".git")
        .or_else(|| rest.strip_suffix(".GIT"))
        .unwrap_or(rest);
    let (owner, repo) = rest.split_once('/')?;
    let ok = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (ok(owner) && ok(repo)).then(|| (owner.to_string(), repo.to_string()))
}

/// Extracts `(owner, repo)` from a GitHub HTTPS or SSH URL (`github.com`).
#[allow(dead_code)]
pub(crate) fn parse_github_owner_repo(raw: &str) -> Option<(String, String)> {
    parse_github_owner_repo_for_web(raw, "https://github.com")
}

/// Builds a connected Git repository locally on this workstation and deploys the
/// resulting deduplicated OCI image layers to `app_id`.
///
/// - When `local_path` is provided and exists on disk, builds directly from that local
///   checkout (instant — zero cloning and preserves Docker Buildx cache locality).
/// - Otherwise performs a shallow single-branch clone into a temporary directory
///   (requesting a short-lived read-only GitHub App clone token from Hoplet Server when
///   cloning a connected GitHub repo, passed solely via `GIT_CONFIG_*` env vars so the
///   token never touches argv, disk, or logs), builds locally, uploads changed layers,
///   and deletes the temporary directory on exit.
pub async fn build_and_deploy_git_local<F>(
    client: &Client,
    app_id: &str,
    git_url: &str,
    branch: Option<String>,
    local_path: Option<String>,
    dockerfile_path: Option<String>,
    on_progress: F,
) -> Result<LocalBuildDeployResult>
where
    F: Fn(LocalBuildProgress) + Send + Sync,
{
    if let Some(path) = local_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return build_and_deploy_local(client, app_id, path, dockerfile_path, on_progress).await;
    }

    let raw_url = git_url.trim();
    if raw_url.is_empty() {
        bail!("git_url is required to clone and build locally");
    }

    let tmp_clone = tempfile::tempdir().context("creating temporary directory for git clone")?;
    let clone_dest = tmp_clone.path().join("repo");

    // For connected GitHub repos (including GitHub Enterprise / custom `--github-web`),
    // ask Hoplet Server for a short-lived read-only clone token (silently falls back to
    // unauthenticated / local git credentials for public or non-GitHub repos).
    let mut clone_url = raw_url.to_string();
    let mut auth_header: Option<(String, String)> = None;
    let github_web = client
        .github_status()
        .await
        .ok()
        .and_then(|s| s.github_web)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://github.com".to_string());
    if let Some((owner, repo)) = parse_github_owner_repo_for_web(raw_url, &github_web)
        && let Ok(tok) = client.github_clone_token(&owner, &repo).await
    {
        clone_url = tok.clone_url;
        let basic = BASE64.encode(format!("x-access-token:{}", tok.token));
        let fallback_prefix = format!("{}/", github_web.trim().trim_end_matches('/'));
        let host_prefix = clone_url
            .find("://")
            .and_then(|idx| {
                let after = &clone_url[idx + 3..];
                after
                    .find('/')
                    .map(|slash| &clone_url[..idx + 3 + slash + 1])
            })
            .unwrap_or(fallback_prefix.as_str());
        auth_header = Some((
            format!("http.{host_prefix}.extraheader"),
            format!("AUTHORIZATION: basic {basic}"),
        ));
    }

    let branch_clean = branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    on_progress(LocalBuildProgress {
        stage: "clone".into(),
        line: match &branch_clean {
            Some(b) => format!("Shallow-cloning {raw_url} ({b}) into temporary build directory…"),
            None => format!("Shallow-cloning {raw_url} into temporary build directory…"),
        },
    });

    let build_clone_cmd = |use_partial_filter: bool| {
        let mut cmd = TokioCommand::new("git");
        cmd.env("GIT_TERMINAL_PROMPT", "0");
        if let Some((k, v)) = &auth_header {
            cmd.env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", k)
                .env("GIT_CONFIG_VALUE_0", v);
        }
        cmd.args(["clone", "--depth", "1", "--single-branch", "--progress"]);
        if use_partial_filter {
            cmd.arg("--filter=blob:none");
        }
        if let Some(b) = &branch_clean {
            cmd.arg("--branch").arg(b);
        }
        cmd.arg("--").arg(&clone_url).arg(&clone_dest);
        cmd
    };

    if let Err(first_err) =
        run_streaming_cmd(build_clone_cmd(true), "clone", "git clone", &on_progress).await
    {
        // Some self-hosted Git servers do not advertise partial-clone filters; retry cleanly without it.
        let _ = std::fs::remove_dir_all(&clone_dest);
        on_progress(LocalBuildProgress {
            stage: "clone".into(),
            line: format!(
                "Partial clone not supported ({}); retrying standard shallow clone…",
                first_err.to_string().lines().next().unwrap_or("retrying")
            ),
        });
        run_streaming_cmd(build_clone_cmd(false), "clone", "git clone", &on_progress).await?;
    }

    build_and_deploy_local(
        client,
        app_id,
        &clone_dest.display().to_string(),
        dockerfile_path,
        on_progress,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_explicit_dockerfile_or_containerfile() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(detect_dockerfile_candidate(dir.path(), None), None);

        std::fs::write(dir.path().join("Containerfile"), "FROM scratch\n").unwrap();
        assert_eq!(
            detect_dockerfile_candidate(dir.path(), None).as_deref(),
            Some("Containerfile")
        );

        std::fs::write(dir.path().join("Dockerfile"), "FROM scratch\n").unwrap();
        assert_eq!(
            detect_dockerfile_candidate(dir.path(), None).as_deref(),
            Some("Dockerfile")
        );
        assert_eq!(
            detect_dockerfile_candidate(dir.path(), Some("Containerfile")).as_deref(),
            Some("Containerfile")
        );
        assert_eq!(
            detect_dockerfile_candidate(dir.path(), Some("Missing.Dockerfile")),
            None
        );
    }

    #[test]
    fn streams_and_deduplicates_tar_layer_blobs() {
        let dir = tempfile::tempdir().unwrap();
        let tar_path = dir.path().join("image.tar");
        {
            let f = std::fs::File::create(&tar_path).unwrap();
            let mut builder = tar::Builder::new(f);
            for (name, content) in [
                ("manifest.json", b"[{\"Config\":\"cfg.json\"}]".as_slice()),
                ("layer1.tar", b"duplicate-layer-bytes".as_slice()),
                ("layer2.tar", b"duplicate-layer-bytes".as_slice()),
            ] {
                let mut hdr = tar::Header::new_gnu();
                hdr.set_size(content.len() as u64);
                hdr.set_mode(0o644);
                hdr.set_cksum();
                builder.append_data(&mut hdr, name, content).unwrap();
            }
            builder.finish().unwrap();
        }

        let blobs_dir = dir.path().join("blobs");
        let (entries, blobs) = stream_extract_tar_blobs(&tar_path, &blobs_dir).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(blobs.len(), 2); // layer1 and layer2 deduplicated to 1 sha256
        assert_eq!(entries[1].sha256, entries[2].sha256);
    }

    #[test]
    fn patches_pnpm_v9_to_v10_in_generated_railpack_plan() {
        let dir = tempfile::tempdir().unwrap();
        let plan = dir.path().join("railpack-plan.json");
        std::fs::write(
            &plan,
            r#"{
              "steps": [{
                "name": "packages:mise",
                "assets": { "mise.toml": "[tools]\nnode = \"22\"\npnpm = \"9.15.9\"\n" }
              }],
              "packages": { "pnpm": "9.15.9" }
            }"#,
        )
        .unwrap();
        assert!(patch_railpack_plan_pnpm_v10(&plan));
        let updated = std::fs::read_to_string(&plan).unwrap();
        assert!(updated.contains("10.11.0"));
        assert!(!updated.contains("9.15.9"));
    }

    #[test]
    fn sidecar_dockerignore_writes_default_and_respects_existing() {
        let dir = tempfile::tempdir().unwrap();
        let df = dir.path().join("Dockerfile.staged");
        std::fs::write(&df, "FROM scratch\n").unwrap();

        write_sidecar_dockerignore(dir.path(), &df);
        let sidecar = dir.path().join("Dockerfile.staged.dockerignore");
        assert!(sidecar.is_file());
        let text = std::fs::read_to_string(&sidecar).unwrap();
        assert!(text.contains("node_modules"));
        assert!(text.contains(".next"));

        // When `.dockerignore` exists in the repo, do not write a sidecar.
        let dir2 = tempfile::tempdir().unwrap();
        std::fs::write(dir2.path().join(".dockerignore"), "custom\n").unwrap();
        let df2 = dir2.path().join("Dockerfile.staged");
        std::fs::write(&df2, "FROM scratch\n").unwrap();
        write_sidecar_dockerignore(dir2.path(), &df2);
        assert!(!dir2.path().join("Dockerfile.staged.dockerignore").exists());
    }

    #[test]
    fn compressed_file_magic_detection_matches_common_formats() {
        let dir = tempfile::tempdir().unwrap();
        let gz = dir.path().join("a.gz");
        let zst = dir.path().join("b.zst");
        let plain = dir.path().join("c.tar");
        std::fs::write(&gz, [0x1f, 0x8b, 0x08, 0x00]).unwrap();
        std::fs::write(&zst, [0x28, 0xb5, 0x2f, 0xfd, 0x00]).unwrap();
        std::fs::write(&plain, b"plain tar header bytes").unwrap();

        assert!(is_already_compressed_file(&gz));
        assert!(is_already_compressed_file(&zst));
        assert!(!is_already_compressed_file(&plain));
    }

    #[test]
    fn reads_origin_url_directly_from_git_config() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::write(
            dir.path().join(".git/config"),
            "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = git@github.com:acme/web.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n",
        )
        .unwrap();
        assert_eq!(
            read_origin_url_from_git_config(dir.path()).as_deref(),
            Some("git@github.com:acme/web.git")
        );
    }

    #[test]
    fn parses_github_owner_and_repo_from_https_and_ssh() {
        assert_eq!(
            parse_github_owner_repo("https://github.com/acme/portfolio.git"),
            Some(("acme".into(), "portfolio".into()))
        );
        assert_eq!(
            parse_github_owner_repo("git@github.com:acme/portfolio.git"),
            Some(("acme".into(), "portfolio".into()))
        );
        assert_eq!(
            parse_github_owner_repo("ssh://git@github.com/acme/portfolio.git"),
            Some(("acme".into(), "portfolio".into()))
        );
        assert_eq!(
            parse_github_owner_repo("https://gitlab.com/acme/portfolio.git"),
            None
        );
    }

    #[test]
    fn parses_custom_github_web_enterprise_hosts() {
        let ghe = "https://github.enterprise.internal/";
        assert_eq!(
            parse_github_owner_repo_for_web("https://github.enterprise.internal/acme/api.git", ghe),
            Some(("acme".into(), "api".into()))
        );
        assert_eq!(
            parse_github_owner_repo_for_web("http://github.enterprise.internal/acme/api/", ghe),
            Some(("acme".into(), "api".into()))
        );
        assert_eq!(
            parse_github_owner_repo_for_web("git@github.enterprise.internal:acme/api.git", ghe),
            Some(("acme".into(), "api".into()))
        );
        assert_eq!(
            parse_github_owner_repo_for_web(
                "ssh://git@github.enterprise.internal/acme/api.git",
                ghe
            ),
            Some(("acme".into(), "api".into()))
        );
        assert_eq!(
            parse_github_owner_repo_for_web(
                "ssh://git@github.enterprise.internal:2222/acme/api.git",
                ghe
            ),
            Some(("acme".into(), "api".into()))
        );
        // Custom port & trailing slash on --github-web
        let ghe_port = "https://ghe.corp.local:8443/";
        assert_eq!(
            parse_github_owner_repo_for_web("https://ghe.corp.local:8443/team/web.git", ghe_port),
            Some(("team".into(), "web".into()))
        );
        assert_eq!(
            parse_github_owner_repo_for_web("git@ghe.corp.local:team/web.git", ghe_port),
            Some(("team".into(), "web".into()))
        );
        // Mismatched hosts are rejected
        assert_eq!(
            parse_github_owner_repo_for_web("https://github.com/acme/api.git", ghe),
            None
        );
        assert_eq!(
            parse_github_owner_repo_for_web(
                "https://evil.github.enterprise.internal/acme/api.git",
                ghe
            ),
            None
        );
    }

    #[test]
    fn collect_source_entries_skips_symlinks_keeps_nested_target_and_dockerfile() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.txt");
        std::fs::write(&secret, "top-secret").unwrap();

        std::fs::create_dir(dir.path().join(".git")).unwrap();
        std::fs::write(dir.path().join(".gitignore"), "Dockerfile\n").unwrap();
        std::fs::write(dir.path().join("Dockerfile"), "FROM scratch\n").unwrap();
        std::fs::create_dir_all(dir.path().join("target/debug")).unwrap();
        std::fs::write(dir.path().join("target/debug/out"), "artifact").unwrap();
        std::fs::create_dir_all(dir.path().join("src/target")).unwrap();
        std::fs::write(dir.path().join("src/target/helper.txt"), "kept").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, dir.path().join("leak.txt")).unwrap();

        let (entries, _, skipped) = collect_source_entries(dir.path(), None).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert!(
            names.contains(&"Dockerfile"),
            "Dockerfile must be kept: {names:?}"
        );
        assert!(
            names.contains(&"src/target/helper.txt"),
            "nested src/target must be kept: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n.starts_with("target/")),
            "top-level target must be skipped"
        );
        assert!(
            !names.contains(&"leak.txt"),
            "symlinks must never be followed: {names:?}"
        );
        assert_eq!(skipped, vec!["target".to_string()]);
    }

    #[test]
    fn read_hoplet_toml_hint_parses_v1_and_v2() {
        let v1 = tempfile::tempdir().unwrap();
        std::fs::write(
            v1.path().join("hoplet.toml"),
            "app = \"billing-api\"\nproject = \"Acme\"\n",
        )
        .unwrap();
        assert_eq!(
            read_hoplet_toml_hint(v1.path()),
            (Some("billing-api".into()), Some("Acme".into()))
        );

        let v2 = tempfile::tempdir().unwrap();
        std::fs::write(
            v2.path().join("hoplet.toml"),
            "[project]\nname = \"Acme\"\n\n[services.web]\nport = 3000\n",
        )
        .unwrap();
        assert_eq!(
            read_hoplet_toml_hint(v2.path()),
            (Some("web".into()), Some("Acme".into()))
        );
    }
}
