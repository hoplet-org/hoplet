//! Repo-local `hoplet.toml` linking so commands can omit `<app>` inside a project directory.

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};

use crate::error::{CliError, CliResult};

pub use hoplet_config::spec_file_in;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HopletLink {
    /// Linked app name, slug, `project/app`, or app id.
    pub app: String,
    /// Optional project name or id to disambiguate `app`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Optional saved context name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// Optional server URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// Optional prebuilt image reference (written by `hoplet adopt`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Optional container port for `hoplet up`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Optional Dockerfile/Containerfile relative path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile: Option<String>,
    /// Optional HTTP health check path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_path: Option<String>,
    /// Optional memory limit in MB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
    /// Optional CPU limit in millicores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_millis: Option<u32>,
    /// Optional default binary path for direct binary `hoplet up`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
    /// Optional default remote-build toggle for `hoplet up`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_build: Option<bool>,
    /// Optional volumes recorded in `hoplet.toml`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volumes: Vec<String>,
    /// Optional domains recorded in `hoplet.toml`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<String>,
    /// Populated when loaded from a declarative v2 `hoplet.toml` listing all `[services.*]` keys.
    #[serde(skip)]
    pub v2_services: Vec<String>,
}

impl HopletLink {
    /// Returns `project/app` when `project` is set and `app` isn't already qualified.
    pub fn app_ref(&self) -> String {
        if self.app.contains('/') {
            return self.app.clone();
        }
        match &self.project {
            Some(p) if !p.trim().is_empty() => format!("{p}/{}", self.app),
            _ => self.app.clone(),
        }
    }

    /// Returns the unambiguous app reference, or an error when a declarative v2 `hoplet.toml`
    /// defines multiple services and the user did not specify `--app`.
    pub fn require_single_app(&self) -> CliResult<String> {
        if self.v2_services.len() > 1 {
            return Err(CliError::message(format!(
                "hoplet.toml defines multiple services ({}); specify one explicitly with --app <service>",
                self.v2_services.join(", ")
            )));
        }
        Ok(self.app_ref())
    }
}

/// Returns true if `path` exists and parses as a declarative v2 `hoplet.toml`
/// (`[project]`, `[services.*]`, `[databases.*]`).
pub fn is_v2_toml_file(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    hoplet_config::parse_toml(&text).is_ok_and(|p| p.format_version == 2)
}

/// Walks upward from `start` looking for `hoplet.toml`.
pub fn find_from(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        let candidate = spec_file_in(d);
        if candidate.is_file() {
            return Some(candidate);
        }
        dir = d.parent();
    }
    None
}

/// Loads the nearest `hoplet.toml` walking upward from `start` (supports both v1 and v2).
pub fn discover_from(start: &Path) -> CliResult<Option<(PathBuf, HopletLink)>> {
    let Some(path) = find_from(start) else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("could not read {}", path.display()))?;
    if let Ok(parsed) = hoplet_config::parse_toml(&text)
        && parsed.format_version == 2
    {
        let v2_services: Vec<String> = parsed.spec.services.keys().cloned().collect();
        let single_svc = if parsed.spec.services.len() == 1 {
            parsed.spec.services.iter().next()
        } else {
            None
        };
        let (app_name, svc) = match single_svc {
            Some((n, s)) => (n.clone(), Some(s)),
            None if v2_services.is_empty() => (parsed.spec.project.name.clone(), None),
            None => (String::new(), None),
        };
        let link = HopletLink {
            app: app_name,
            project: (!parsed.spec.project.name.is_empty())
                .then(|| parsed.spec.project.name.clone()),
            context: parsed.spec.project.server.clone(),
            server: None,
            image: svc.and_then(|s| match &s.source {
                Some(hoplet_api::ServiceSourceSpec::Image { image }) => Some(image.clone()),
                _ => None,
            }),
            port: svc.and_then(|s| s.port),
            dockerfile: svc.and_then(|s| s.dockerfile.clone()),
            health_path: svc.and_then(|s| s.health.as_ref().and_then(|h| h.path.clone())),
            memory_mb: svc
                .and_then(|s| s.memory.as_ref().and_then(|m| m.max_bytes))
                .map(hoplet_config::units::bytes_to_mb),
            cpu_millis: svc.and_then(|s| s.cpu.map(|c| (c * 1000.0).round() as u32)),
            binary: None,
            remote_build: svc
                .and_then(|s| s.build_where.as_deref())
                .map(|w| w == "remote"),
            volumes: svc.map(|s| s.volumes.clone()).unwrap_or_default(),
            domains: svc.map(|s| s.domains.clone()).unwrap_or_default(),
            v2_services,
        };
        return Ok(Some((path, link)));
    }
    let link: HopletLink =
        toml::from_str(&text).with_context(|| format!("{} is not valid TOML", path.display()))?;
    if link.app.trim().is_empty() {
        return Err(CliError::message(format!(
            "{} is missing `app`",
            path.display()
        )));
    }
    Ok(Some((path, link)))
}

/// Local `.hoplet/state.json` tracking the last synced spec revision & service map.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LocalSyncState {
    pub server: String,
    pub project_id: String,
    pub base_revision: i64,
    pub base_hash: String,
    #[serde(default)]
    pub services: std::collections::BTreeMap<String, String>,
}

/// Per-target cache entry inside `.hoplet/cache.json` tracking the last deployed tree & spec
/// hashes and deployment ID for fast, target-isolated no-op detection in `hoplet up`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalBuildCache {
    pub tree_sha: String,
    pub spec_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deployment_id: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ScopedBuildCacheFile {
    #[serde(default)]
    targets: std::collections::BTreeMap<String, LocalBuildCache>,
}

pub fn build_cache_key(server_base: &str, app_id: &str) -> String {
    format!("{}::{app_id}", server_base.trim_end_matches('/'))
}

pub fn load_state(project_dir: &Path) -> Option<LocalSyncState> {
    let p = project_dir.join(".hoplet").join("state.json");
    let text = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save_state(project_dir: &Path, state: &LocalSyncState) -> CliResult<()> {
    let dir = project_dir.join(".hoplet");
    std::fs::create_dir_all(&dir)?;
    let p = dir.join("state.json");
    std::fs::write(&p, serde_json::to_string_pretty(state)?)?;
    Ok(())
}

/// Loads the scoped build cache entry for `(server_base, app_id)` from `.hoplet/cache.json`.
/// Legacy unscoped cache files without a `targets` map are ignored cleanly so deploys
/// are never skipped across different apps, previews, or servers.
pub fn load_build_cache(
    project_dir: &Path,
    server_base: &str,
    app_id: &str,
) -> Option<LocalBuildCache> {
    let p = project_dir.join(".hoplet").join("cache.json");
    let text = std::fs::read_to_string(p).ok()?;
    let file: ScopedBuildCacheFile = serde_json::from_str(&text).ok()?;
    let key = build_cache_key(server_base, app_id);
    file.targets.get(&key).cloned()
}

/// Saves the scoped build cache entry for `(server_base, app_id)` into `.hoplet/cache.json`,
/// preserving cached entries for other apps, previews, and servers.
pub fn save_build_cache(
    project_dir: &Path,
    server_base: &str,
    app_id: &str,
    cache: &LocalBuildCache,
) -> CliResult<()> {
    let dir = project_dir.join(".hoplet");
    std::fs::create_dir_all(&dir)?;
    let p = dir.join("cache.json");
    let mut file: ScopedBuildCacheFile = std::fs::read_to_string(&p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    file.targets
        .insert(build_cache_key(server_base, app_id), cache.clone());
    std::fs::write(&p, serde_json::to_string_pretty(&file)?)?;
    Ok(())
}

/// Ensure `.hoplet/` is listed in `<dir>/.gitignore` (creating it if absent).
pub fn ensure_hoplet_gitignored(dir: &Path) -> CliResult<bool> {
    let p = dir.join(".gitignore");
    let existing = std::fs::read_to_string(&p).unwrap_or_default();
    if existing
        .lines()
        .any(|l| matches!(l.trim(), ".hoplet" | ".hoplet/" | "/.hoplet" | "/.hoplet/"))
    {
        return Ok(false);
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(".hoplet/\n");
    std::fs::write(&p, updated)?;
    Ok(true)
}

/// Atomically write `content` to `path` via temp file + rename, aborting if the file's
/// mtime changed since `expected_mtime`.
pub fn atomic_write_toml(
    path: &Path,
    content: &str,
    expected_mtime: Option<std::time::SystemTime>,
) -> CliResult<()> {
    if let Some(want) = expected_mtime
        && let Ok(meta) = std::fs::metadata(path)
        && let Ok(cur) = meta.modified()
        && cur != want
    {
        return Err(CliError::conflict(format!(
            "{} changed on disk while syncing; re-run the command",
            path.display()
        )));
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    std::fs::write(tmp.path(), content)?;
    tmp.persist(path)
        .map_err(|e| CliError::message(format!("writing {}: {}", path.display(), e.error)))?;
    Ok(())
}

/// Loads the nearest `hoplet.toml` walking upward from the current working directory.
pub fn discover() -> CliResult<Option<(PathBuf, HopletLink)>> {
    let cwd = std::env::current_dir()?;
    discover_from(&cwd)
}

/// Saves `link` to `dir/hoplet.toml`.
pub fn save(dir: &Path, link: &HopletLink) -> CliResult<PathBuf> {
    let path = spec_file_in(dir);
    let body = toml::to_string_pretty(link)?;
    std::fs::write(&path, body).with_context(|| format!("could not write {}", path.display()))?;
    Ok(path)
}

// ---------------------------------------------------------------------------
// Fast zero-subprocess Git repository inspection & URL normalization
// ---------------------------------------------------------------------------

/// Walks upward from `start` to locate the enclosing Git repository root
/// (containing a `.git` directory or worktree/submodule `.git` file).
pub fn find_git_root(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        if d.join(".git").exists() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

/// Resolves the `.git` directory for `repo_root` (handling linked worktrees & submodules).
fn resolve_git_dir(repo_root: &Path) -> Option<PathBuf> {
    let dot_git = repo_root.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    if dot_git.is_file() {
        let pointer = std::fs::read_to_string(&dot_git).ok()?;
        let raw = pointer.trim().strip_prefix("gitdir:")?.trim();
        let resolved = if Path::new(raw).is_absolute() {
            PathBuf::from(raw)
        } else {
            repo_root.join(raw)
        };
        return Some(resolved);
    }
    None
}

/// Reads `[remote "origin"] url = ...` directly from `.git/config` without spawning `git`.
pub fn read_origin_url(start: &Path) -> Option<String> {
    let root = find_git_root(start)?;
    let git_dir = resolve_git_dir(&root)?;
    let commondir = git_dir.join("commondir");
    let config_path = if commondir.is_file()
        && let Ok(rel) = std::fs::read_to_string(&commondir)
    {
        let rel = rel.trim();
        if Path::new(rel).is_absolute() {
            PathBuf::from(rel).join("config")
        } else {
            git_dir.join(rel).join("config")
        }
    } else {
        git_dir.join("config")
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

/// Reads the current Git branch name directly from `.git/HEAD` without spawning `git`.
pub fn read_current_branch(start: &Path) -> Option<String> {
    let root = find_git_root(start)?;
    let git_dir = resolve_git_dir(&root)?;
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let branch = head.trim().strip_prefix("ref: refs/heads/")?.trim();
    (!branch.is_empty()).then(|| branch.to_owned())
}

/// Normalizes SSH / HTTPS / SCP-style Git URLs into a canonical lowercase `host/owner/repo`
/// identifier so `git@github.com:user/portfolio.git` matches `https://github.com/user/portfolio`.
pub fn normalize_git_url(raw: &str) -> Option<String> {
    let mut s = raw.trim().to_owned();
    if s.is_empty() {
        return None;
    }
    if !s.contains("://")
        && let Some((left, right)) = s.split_once(':')
        && !left.contains('/')
    {
        let host = left.rsplit_once('@').map_or(left, |(_, h)| h);
        s = format!("{host}/{right}");
    } else {
        if let Some((_, rest)) = s.split_once("://") {
            s = rest.to_owned();
        }
        if let Some((before_slash, after_slash)) = s.split_once('/') {
            let host = before_slash
                .rsplit_once('@')
                .map_or(before_slash, |(_, h)| h);
            s = format!("{host}/{after_slash}");
        }
    }
    let trimmed = s.trim_end_matches('/');
    let without_git = trimmed
        .strip_suffix(".git")
        .or_else(|| trimmed.strip_suffix(".GIT"))
        .unwrap_or(trimmed);
    let lower = without_git.to_ascii_lowercase();
    (!lower.is_empty()).then_some(lower)
}

/// Returns `(dirty_files, unpushed_commits)` for the Git repo enclosing `start`, if any.
pub fn inspect_git_dirty(start: &Path) -> Option<(usize, usize)> {
    let root = find_git_root(start)?;
    let out = std::process::Command::new("git")
        .current_dir(&root)
        .args(["status", "--porcelain=v2", "--branch"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut dirty = 0usize;
    let mut ahead = 0usize;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# branch.ab ") {
            if let Some(ahead_tok) = rest.split_whitespace().next()
                && let Some(n) = ahead_tok
                    .strip_prefix('+')
                    .and_then(|s| s.parse::<usize>().ok())
            {
                ahead = n;
            }
        } else if !line.starts_with('#') && !line.trim().is_empty() {
            dirty += 1;
        }
    }
    Some((dirty, ahead))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_parses_hoplet_toml_upward() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("packages/web/src");
        std::fs::create_dir_all(&nested).unwrap();

        let link = HopletLink {
            app: "web".into(),
            project: Some("Alpha".into()),
            context: Some("prod".into()),
            server: None,
            ..Default::default()
        };
        let written = save(dir.path(), &link).unwrap();
        assert_eq!(find_from(&nested).as_deref(), Some(written.as_path()));
        assert_eq!(link.app_ref(), "Alpha/web");

        let parsed: HopletLink =
            toml::from_str(&std::fs::read_to_string(&written).unwrap()).unwrap();
        assert_eq!(parsed, link);
    }

    #[test]
    fn normalizes_ssh_https_and_scp_git_urls_equivalently() {
        let expected = Some("github.com/acme/portfolio".to_string());
        assert_eq!(
            normalize_git_url("https://github.com/Acme/Portfolio.git"),
            expected
        );
        assert_eq!(
            normalize_git_url("https://github.com/acme/portfolio/"),
            expected
        );
        assert_eq!(
            normalize_git_url("git@github.com:acme/portfolio.git"),
            expected
        );
        assert_eq!(
            normalize_git_url("ssh://git@github.com/acme/portfolio.git"),
            expected
        );
        assert_eq!(normalize_git_url("   "), None);
    }

    #[test]
    fn reads_origin_url_and_branch_from_nested_directory() {
        let dir = tempfile::tempdir().unwrap();
        let git = dir.path().join(".git");
        let nested = dir.path().join("src/components");
        std::fs::create_dir_all(&git).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(
            git.join("config"),
            "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = git@github.com:acme/portfolio.git\n",
        )
        .unwrap();
        std::fs::write(git.join("HEAD"), "ref: refs/heads/feat/hero\n").unwrap();

        assert_eq!(
            read_origin_url(&nested).as_deref(),
            Some("git@github.com:acme/portfolio.git")
        );
        assert_eq!(read_current_branch(&nested).as_deref(), Some("feat/hero"));
    }

    #[test]
    fn scoped_build_cache_isolates_apps_previews_and_servers() {
        let dir = tempfile::tempdir().unwrap();
        let entry_main = LocalBuildCache {
            tree_sha: "aaa".into(),
            spec_hash: "s1".into(),
            deployment_id: Some("dep-main".into()),
            updated_at: "2026-01-01T00:00:00Z".into(),
        };
        let entry_preview = LocalBuildCache {
            tree_sha: "bbb".into(),
            spec_hash: "s1".into(),
            deployment_id: Some("dep-prev".into()),
            updated_at: "2026-01-01T00:01:00Z".into(),
        };
        save_build_cache(
            dir.path(),
            "https://prod.example.com/",
            "app-1",
            &entry_main,
        )
        .unwrap();
        save_build_cache(
            dir.path(),
            "https://prod.example.com",
            "app-1-prev",
            &entry_preview,
        )
        .unwrap();

        assert_eq!(
            load_build_cache(dir.path(), "https://prod.example.com", "app-1"),
            Some(entry_main)
        );
        assert_eq!(
            load_build_cache(dir.path(), "https://prod.example.com/", "app-1-prev"),
            Some(entry_preview)
        );
        assert_eq!(
            load_build_cache(dir.path(), "https://staging.example.com", "app-1"),
            None
        );
    }

    #[test]
    fn v2_toml_detection_and_multi_service_guard() {
        let dir = tempfile::tempdir().unwrap();
        let toml_path = dir.path().join("hoplet.toml");
        std::fs::write(
            &toml_path,
            "[project]\nname = \"demo\"\n\n[services.api]\nport = 8080\n\n[services.web]\nport = 3000\n",
        )
        .unwrap();
        assert!(is_v2_toml_file(&toml_path));

        let (_, link) = discover_from(dir.path()).unwrap().unwrap();
        assert_eq!(link.v2_services, vec!["api".to_string(), "web".to_string()]);
        let err = link.require_single_app().unwrap_err().to_string();
        assert!(err.contains("multiple services"), "{err}");
        assert!(err.contains("api") && err.contains("web"), "{err}");
    }
}
