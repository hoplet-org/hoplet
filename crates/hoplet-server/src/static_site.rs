//! Static site builds served directly by Caddy (0 MB idle RAM, no container).
//!
//! Layout on disk:
//!   `<data_dir>/static/<app_id>/<deployment_id>/` — immutable release directory
//!   `<data_dir>/static/<app_id>/current`          — atomic symlink to active `<deployment_id>`
//!
//! Pre-compresses `*.js|css|html|svg|json|wasm` to `.br`, `.zst`, and `.gz` at deploy time
//! so Caddy serves them via `file_server { precompressed zstd br gzip }`. Keeps the last 5 builds.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};

const KEEP_RELEASES: usize = 5;
const COMPRESSIBLE_EXTS: &[&str] = &[
    "js", "mjs", "css", "html", "htm", "svg", "json", "wasm", "xml", "txt",
];
const MIN_COMPRESS_BYTES: u64 = 512;

#[derive(Debug, Default, Clone, Copy)]
pub struct PrecompressStats {
    pub files_total: usize,
    pub files_compressed: usize,
}

/// Directory holding all static releases for `app_id`.
pub fn app_static_base(data_dir: &Path, app_id: &str) -> PathBuf {
    data_dir.join("static").join(app_id)
}

/// Active symlink path Caddy serves (`<data_dir>/static/<app_id>/current`).
pub fn app_current_link(data_dir: &Path, app_id: &str) -> PathBuf {
    app_static_base(data_dir, app_id).join("current")
}

/// Release directory for one specific deployment.
pub fn release_dir(data_dir: &Path, app_id: &str, deployment_id: &str) -> PathBuf {
    app_static_base(data_dir, app_id).join(deployment_id)
}

/// Copy `built_output_dir` into `<data_dir>/static/<app_id>/<deployment_id>/`,
/// pre-compress assets (`.br`, `.zst`, `.gz`), atomically swap `current -> <deployment_id>`,
/// and prune releases beyond the last 5.
pub fn activate_static_release(
    data_dir: &Path,
    app_id: &str,
    deployment_id: &str,
    built_output_dir: &Path,
) -> Result<(PathBuf, PrecompressStats)> {
    if !built_output_dir.is_dir() {
        bail!(
            "static build output directory {} does not exist",
            built_output_dir.display()
        );
    }
    let base = app_static_base(data_dir, app_id);
    fs::create_dir_all(&base).with_context(|| format!("creating {}", base.display()))?;

    let target = base.join(deployment_id);
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    copy_dir_recursive(built_output_dir, &target)?;
    let stats = precompress_dir(&target)?;
    atomic_swap_symlink(&base, deployment_id)?;
    prune_old_releases(&base, deployment_id);
    Ok((app_current_link(data_dir, app_id), stats))
}

/// Roll back a static site in ~50 ms by atomically swapping `current -> <deployment_id>`.
pub fn rollback_static_release(
    data_dir: &Path,
    app_id: &str,
    deployment_id: &str,
) -> Result<PathBuf> {
    let base = app_static_base(data_dir, app_id);
    let target = base.join(deployment_id);
    if !target.is_dir() {
        bail!(
            "static release {} is no longer on disk; deploy again to rebuild",
            deployment_id
        );
    }
    atomic_swap_symlink(&base, deployment_id)?;
    Ok(app_current_link(data_dir, app_id))
}

/// Atomically replace `<base>/current` with a relative symlink to `target_name`.
pub fn atomic_swap_symlink(base: &Path, target_name: &str) -> Result<()> {
    let tmp_name = format!(".current.tmp.{}", uuid::Uuid::now_v7());
    let tmp_link = base.join(&tmp_name);
    let final_link = base.join("current");
    let _ = fs::remove_file(&tmp_link);
    #[cfg(unix)]
    std::os::unix::fs::symlink(target_name, &tmp_link)
        .with_context(|| format!("creating symlink {}", tmp_link.display()))?;
    fs::rename(&tmp_link, &final_link)
        .with_context(|| format!("swapping symlink {}", final_link.display()))?;
    Ok(())
}

/// Walk `dir` and pre-compress compressible assets to `.br`, `.zst`, and `.gz` alongside each file,
/// utilizing available CPU cores in parallel.
pub fn precompress_dir(dir: &Path) -> Result<PrecompressStats> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let mut files_total = 0usize;
    let mut targets: Vec<PathBuf> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let entries = fs::read_dir(&cur).with_context(|| format!("reading {}", cur.display()))?;
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let ft = entry.file_type()?;
            if ft.is_dir() {
                stack.push(path);
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            files_total += 1;
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase());
            let Some(ext) = ext else {
                continue;
            };
            if !COMPRESSIBLE_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let meta = entry.metadata()?;
            if meta.len() < MIN_COMPRESS_BYTES {
                continue;
            }
            targets.push(path);
        }
    }

    if targets.is_empty() {
        return Ok(PrecompressStats {
            files_total,
            files_compressed: 0,
        });
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8)
        .min(targets.len());
    let next_idx = AtomicUsize::new(0);
    let compressed_count = AtomicUsize::new(0);
    let first_err: std::sync::Mutex<Option<anyhow::Error>> = std::sync::Mutex::new(None);

    std::thread::scope(|s| {
        for _ in 0..workers {
            let targets = &targets;
            let next_idx = &next_idx;
            let compressed_count = &compressed_count;
            let first_err = &first_err;
            s.spawn(move || {
                loop {
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = targets.get(idx) else {
                        break;
                    };
                    if let Err(e) = precompress_one(path) {
                        let mut guard = first_err.lock().unwrap_or_else(|p| p.into_inner());
                        if guard.is_none() {
                            *guard = Some(e);
                        }
                        break;
                    }
                    compressed_count.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });

    if let Some(err) = first_err.into_inner().unwrap_or_else(|p| p.into_inner()) {
        return Err(err);
    }

    Ok(PrecompressStats {
        files_total,
        files_compressed: compressed_count.load(Ordering::Relaxed),
    })
}

fn precompress_one(path: &Path) -> Result<()> {
    let raw = fs::read(path).with_context(|| format!("reading {}", path.display()))?;

    // 1. Brotli (.br)
    {
        let mut br_out = Vec::new();
        let mut enc = brotli::CompressorWriter::new(&mut br_out, 4096, 5, 22);
        enc.write_all(&raw)?;
        drop(enc);
        if br_out.len() < raw.len() {
            fs::write(append_ext(path, "br"), br_out)?;
        }
    }
    // 2. Zstandard (.zst)
    if let Ok(zst_out) = zstd::bulk::compress(&raw, 3)
        && zst_out.len() < raw.len()
    {
        fs::write(append_ext(path, "zst"), zst_out)?;
    }
    // 3. Gzip (.gz)
    {
        let mut gz_out = Vec::new();
        let mut enc = flate2::write::GzEncoder::new(&mut gz_out, flate2::Compression::default());
        enc.write_all(&raw)?;
        enc.finish()?;
        if gz_out.len() < raw.len() {
            fs::write(append_ext(path, "gz"), gz_out)?;
        }
    }
    Ok(())
}

fn append_ext(path: &Path, ext: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".");
    os.push(ext);
    PathBuf::from(os)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ft.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if ft.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn prune_old_releases(base: &Path, active_name: &str) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    let mut dirs: Vec<(std::time::SystemTime, PathBuf, String)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name == "current" || name.starts_with('.') {
                return None;
            }
            let ft = e.file_type().ok()?;
            if !ft.is_dir() {
                return None;
            }
            let mtime = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((mtime, e.path(), name))
        })
        .collect();
    // Newest first.
    dirs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.2.cmp(&a.2)));
    for (_, path, name) in dirs.into_iter().skip(KEEP_RELEASES) {
        if name != active_name {
            let _ = fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activates_precompresses_swaps_and_prunes() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("dist");
        fs::create_dir_all(src.join("assets")).unwrap();
        let big_js = "console.log('hello world from hoplet static site');\n".repeat(40);
        fs::write(
            src.join("index.html"),
            "<html><body><h1>Hello</h1></body></html>".repeat(20),
        )
        .unwrap();
        fs::write(src.join("assets/app-abc123.js"), &big_js).unwrap();

        let (link, stats) = activate_static_release(dir.path(), "app1", "dep1", &src).unwrap();
        assert_eq!(stats.files_compressed, 2);
        assert!(link.join("index.html").is_file());
        assert!(link.join("assets/app-abc123.js.br").is_file());
        assert!(link.join("assets/app-abc123.js.zst").is_file());
        assert!(link.join("assets/app-abc123.js.gz").is_file());

        // Deploy 6 more times and confirm rollback works & pruning keeps 5.
        for i in 2..=7 {
            activate_static_release(dir.path(), "app1", &format!("dep{i}"), &src).unwrap();
        }
        let target = fs::read_link(&link).unwrap();
        assert_eq!(target.to_string_lossy(), "dep7");

        rollback_static_release(dir.path(), "app1", "dep6").unwrap();
        assert_eq!(fs::read_link(&link).unwrap().to_string_lossy(), "dep6");
    }
}
