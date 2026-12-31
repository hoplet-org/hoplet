//! Verified, resumable file staging for host-to-host moves.
//!
//! The source side ([`scan`], [`read_chunk`]) only reads. The destination side
//! ([`Staging`]) writes only below a private staging root. This module has no
//! network code: the caller must authenticate and encrypt the transport, bind
//! the session to one destination, expire it and bound the manifest's wire size.
//!
//! A final delta is another `begin` / `put` / `commit` round with a manifest
//! scanned under a write freeze. Only missing chunks are sent, and the new tree
//! replaces the old one in one rename, so deleted files disappear with it.
//! The freeze itself is the caller's job.
//!
//! Database directories and SQLite files are recognised by well-known markers
//! and listed in [`Manifest::excluded`]. Markers can miss a database, so pass
//! every known database path to [`scan`] as well.

use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, RenameFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Permissions};
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{
    DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt, PermissionsExt, fchown, lchown, symlink,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

pub const CHUNK_SIZE: usize = 1 << 20;
const VERSION: u32 = 1;
const MAX_ENTRIES: usize = 200_000;
const MAX_DEPTH: usize = 64;
const MARKER: &str = ".hoplet-staging";
const DATABASE_MARKERS: [&str; 5] = [
    "PG_VERSION",
    "ibdata1",
    "WiredTiger",
    "appendonlydir",
    "dump.rdb",
];
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    /// Sorted by path. The first entry, with an empty path, is the root itself.
    pub entries: Vec<Entry>,
    /// Paths left out, so that the report can name them.
    pub excluded: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub uid: u32,
    pub gid: u32,
    pub mode: u32,
    /// Seconds and nanoseconds. Not applied to symlinks.
    pub mtime: (u64, u32),
    pub kind: Kind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Kind {
    Dir,
    File { size: u64, chunks: Vec<String> },
    Symlink { target: String },
}

impl Manifest {
    pub fn id(&self) -> Result<String> {
        Ok(digest(&serde_json::to_vec(self)?))
    }

    /// Checks an untrusted manifest and returns each needed chunk with its length.
    fn validate(&self) -> Result<BTreeMap<String, u64>> {
        ensure!(self.version == VERSION, "unsupported manifest version");
        ensure!(self.entries.len() <= MAX_ENTRIES, "too many entries");
        let mut dirs = BTreeSet::new();
        let mut chunks = BTreeMap::new();
        let mut previous: Option<&str> = None;
        let mut total = 0u64;
        for entry in &self.entries {
            let path = entry.path.as_str();
            ensure!(
                previous.is_none_or(|p| p < path),
                "entries are not sorted and unique"
            );
            if previous.is_none() {
                ensure!(
                    path.is_empty() && entry.kind == Kind::Dir,
                    "missing root directory"
                );
            } else {
                check_path(path)?;
                let parent = path.rsplit_once('/').map_or("", |p| p.0);
                ensure!(
                    dirs.contains(parent),
                    "parent of {path:?} is not a directory"
                );
            }
            previous = Some(path);
            let allowed = if entry.kind == Kind::Dir {
                0o3777
            } else {
                0o777
            };
            ensure!(entry.mode & !allowed == 0, "unsupported mode on {path:?}");
            // u32::MAX means "leave unchanged" to chown.
            ensure!(
                entry.uid != u32::MAX && entry.gid != u32::MAX,
                "unsupported ownership on {path:?}"
            );
            ensure!(
                entry.mtime.0 <= i64::MAX as u64 / 2 && entry.mtime.1 < 1_000_000_000,
                "invalid time on {path:?}"
            );
            match &entry.kind {
                Kind::Dir => {
                    dirs.insert(path);
                }
                Kind::Symlink { target } => check_link(path, target)?,
                Kind::File { size, chunks: list } => {
                    total = total.checked_add(*size).context("size overflow")?;
                    ensure!(
                        list.len() as u64 == size.div_ceil(CHUNK_SIZE as u64),
                        "wrong chunk count for {path:?}"
                    );
                    for (index, hash) in list.iter().enumerate() {
                        ensure!(is_digest(hash), "invalid chunk hash for {path:?}");
                        let length =
                            (size - index as u64 * CHUNK_SIZE as u64).min(CHUNK_SIZE as u64);
                        ensure!(
                            chunks
                                .insert(hash.clone(), length)
                                .is_none_or(|old| old == length),
                            "conflicting chunk lengths"
                        );
                    }
                }
            }
        }
        ensure!(previous.is_some(), "empty manifest");
        Ok(chunks)
    }

    fn bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter_map(|e| match e.kind {
                Kind::File { size, .. } => Some(size),
                _ => None,
            })
            .fold(0, u64::saturating_add)
    }
}

fn digest(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn check_path(path: &str) -> Result<()> {
    ensure!(
        path.len() < 4096
            && !path.contains('\0')
            && path.split('/').count() <= MAX_DEPTH
            && path
                .split('/')
                .all(|c| !matches!(c, "" | "." | "..") && c.len() <= 255),
        "unsafe path {path:?}"
    );
    Ok(())
}

/// Allows only relative targets whose `..` components all come first and stay
/// below the root. Every link then resolves inside the tree, even through
/// other links, because each of them follows the same rule.
fn check_link(path: &str, target: &str) -> Result<()> {
    let mut depth = path.split('/').count() - 1;
    let mut descending = false;
    let safe = !target.is_empty()
        && target.len() < 4096
        && !target.starts_with('/')
        && !target.contains('\0')
        && target.split('/').all(|c| match c {
            "" | "." => true,
            ".." => {
                let ok = !descending && depth > 0;
                depth = depth.saturating_sub(1);
                ok
            }
            _ => {
                descending = true;
                true
            }
        });
    ensure!(safe, "symlink {path:?} may escape the root");
    Ok(())
}

fn open_at(dir: &OwnedFd, name: &str, flags: OFlags) -> Result<OwnedFd> {
    rustix::fs::openat(
        dir,
        name,
        flags | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .with_context(|| format!("cannot open {name:?}"))
}

fn open_root(root: &Path) -> Result<OwnedFd> {
    rustix::fs::open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .context("source root must be a real directory")
}

/// Refuses extended attributes, ACLs included. SELinux labels belong to the
/// host and are left for the destination to assign.
fn refuse_xattrs(fd: &OwnedFd, path: &str) -> Result<()> {
    let mut names = vec![0u8; 65536];
    let length = match rustix::fs::flistxattr(fd, names.as_mut_slice()) {
        Ok(length) => length,
        Err(rustix::io::Errno::NOTSUP) => return Ok(()),
        Err(error) => return Err(error).context("cannot list extended attributes"),
    };
    ensure!(
        names[..length]
            .split(|b| *b == 0)
            .all(|n| n.is_empty() || n == b"security.selinux"),
        "unsupported extended attributes on {path:?}"
    );
    Ok(())
}

fn read_full(file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

/// Reads the source tree into a manifest. `excluded` holds relative paths that
/// must not be read, such as live database directories.
pub fn scan(root: &Path, excluded: &[String]) -> Result<Manifest> {
    for path in excluded {
        check_path(path)?;
    }
    let fd = open_root(root)?;
    let stat = rustix::fs::fstat(&fd)?;
    let mut manifest = Manifest {
        version: VERSION,
        entries: Vec::new(),
        excluded: Vec::new(),
    };
    let mut databases = BTreeSet::new();
    scan_dir(&fd, "", &stat, excluded, &mut manifest, &mut databases)?;
    // SQLite sidecars are database data too.
    manifest.entries.retain(|e| {
        let sidecar = ["-wal", "-shm", "-journal"].iter().any(|suffix| {
            e.path
                .strip_suffix(suffix)
                .is_some_and(|base| databases.contains(base))
        });
        if sidecar {
            manifest.excluded.push(e.path.clone());
        }
        !sidecar
    });
    manifest.excluded.extend(databases);
    ensure!(
        !manifest.excluded.iter().any(String::is_empty),
        "the root is a database directory; move it with a database method"
    );
    manifest.entries.sort_by(|a, b| a.path.cmp(&b.path));
    manifest.excluded.sort();
    manifest.validate()?;
    Ok(manifest)
}

fn entry(path: &str, stat: &rustix::fs::Stat, kind: Kind) -> Result<Entry> {
    Ok(Entry {
        path: path.into(),
        uid: stat.st_uid,
        gid: stat.st_gid,
        mode: stat.st_mode & 0o7777,
        mtime: (
            u64::try_from(stat.st_mtime)
                .with_context(|| format!("unsupported time on {path:?}"))?,
            stat.st_mtime_nsec as u32,
        ),
        kind,
    })
}

fn scan_dir(
    dir: &OwnedFd,
    path: &str,
    stat: &rustix::fs::Stat,
    excluded: &[String],
    out: &mut Manifest,
    databases: &mut BTreeSet<String>,
) -> Result<()> {
    let mut names = BTreeSet::new();
    for item in rustix::fs::Dir::read_from(dir)? {
        let item = item?;
        let name = item
            .file_name()
            .to_str()
            .with_context(|| format!("non UTF-8 name in {path:?}"))?;
        if !matches!(name, "." | "..") {
            names.insert(name.to_owned());
        }
        ensure!(names.len() <= MAX_ENTRIES, "too many entries");
    }
    if DATABASE_MARKERS.iter().any(|m| names.contains(*m)) {
        out.excluded.push(path.into());
        return Ok(());
    }
    refuse_xattrs(dir, path)?;
    out.entries.push(entry(path, stat, Kind::Dir)?);
    let join = |name: &str| {
        if path.is_empty() {
            name.to_owned()
        } else {
            format!("{path}/{name}")
        }
    };
    for name in &names {
        let child = join(name);
        if excluded.contains(&child) {
            out.excluded.push(child);
            continue;
        }
        check_path(&child)?;
        ensure!(out.entries.len() < MAX_ENTRIES, "too many entries");
        let found = rustix::fs::statat(dir, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
        let kind = FileType::from_raw_mode(found.st_mode);
        ensure!(
            kind == FileType::Directory || found.st_nlink == 1,
            "unsupported hard link {child:?}"
        );
        match kind {
            FileType::Directory => {
                ensure!(found.st_dev == stat.st_dev, "nested mount at {child:?}");
                let next = open_at(dir, name, OFlags::DIRECTORY)?;
                let found = rustix::fs::fstat(&next)?;
                scan_dir(&next, &child, &found, excluded, out, databases)?;
            }
            FileType::Symlink => {
                let target = rustix::fs::readlinkat(dir, name.as_str(), Vec::new())?;
                let target = target
                    .into_string()
                    .ok()
                    .with_context(|| format!("non UTF-8 link target at {child:?}"))?;
                check_link(&child, &target)?;
                out.entries
                    .push(entry(&child, &found, Kind::Symlink { target })?);
            }
            FileType::RegularFile => {
                let fd = open_at(dir, name, OFlags::NONBLOCK)?;
                let before = rustix::fs::fstat(&fd)?;
                ensure!(
                    FileType::from_raw_mode(before.st_mode) == FileType::RegularFile,
                    "source changed at {child:?}"
                );
                refuse_xattrs(&fd, &child)?;
                let mut file = File::from(fd);
                let mut buffer = vec![0; CHUNK_SIZE];
                let (mut size, mut chunks) = (0u64, Vec::new());
                let mut database = false;
                loop {
                    let length = read_full(&mut file, &mut buffer)?;
                    if length == 0 {
                        break;
                    }
                    if size == 0 && buffer[..length].starts_with(SQLITE_MAGIC) {
                        database = true;
                        break;
                    }
                    size += length as u64;
                    chunks.push(digest(&buffer[..length]));
                    // Stop on a file that grows faster than it can be read.
                    ensure!(size <= before.st_size as u64, "source changed at {child:?}");
                }
                if database {
                    databases.insert(child);
                    continue;
                }
                let after = rustix::fs::fstat(&file)?;
                ensure!(
                    size == after.st_size as u64
                        && before.st_mtime == after.st_mtime
                        && before.st_mtime_nsec == after.st_mtime_nsec
                        && before.st_ctime == after.st_ctime
                        && before.st_ctime_nsec == after.st_ctime_nsec,
                    "source changed at {child:?}"
                );
                out.entries
                    .push(entry(&child, &after, Kind::File { size, chunks })?);
            }
            _ => bail!("unsupported special file {child:?}"),
        }
    }
    Ok(())
}

/// Reads one chunk named by the manifest and fails if the source has changed.
pub fn read_chunk(root: &Path, manifest: &Manifest, path: &str, index: usize) -> Result<Vec<u8>> {
    let found = manifest
        .entries
        .iter()
        .find(|e| e.path == path)
        .context("path is not in the manifest")?;
    let Kind::File { chunks, .. } = &found.kind else {
        bail!("{path:?} is not a file");
    };
    let hash = chunks.get(index).context("chunk index out of range")?;
    check_path(path)?;
    let mut dir = open_root(root)?;
    let mut parts = path.split('/').peekable();
    let file = loop {
        let name = parts.next().context("empty path")?;
        if parts.peek().is_none() {
            break open_at(&dir, name, OFlags::NONBLOCK)?;
        }
        dir = open_at(&dir, name, OFlags::DIRECTORY)?;
    };
    ensure!(
        FileType::from_raw_mode(rustix::fs::fstat(&file)?.st_mode) == FileType::RegularFile,
        "source changed at {path:?}"
    );
    let file = File::from(file);
    let mut buffer = vec![0; CHUNK_SIZE];
    let mut length = 0;
    while length < buffer.len() {
        let offset = index as u64 * CHUNK_SIZE as u64 + length as u64;
        match file.read_at(&mut buffer[length..], offset)? {
            0 => break,
            read => length += read,
        }
    }
    buffer.truncate(length);
    ensure!(digest(&buffer) == *hash, "source changed at {path:?}");
    Ok(buffer)
}

/// The destination's private staging root.
pub struct Staging {
    root: PathBuf,
    quota: u64,
}

impl Staging {
    /// Creates or reopens a staging root. `quota` limits each session's chunks
    /// plus its old and new trees, in logical file bytes.
    pub fn open(root: &Path, quota: u64) -> Result<Self> {
        ensure!(root.is_absolute(), "staging root must be absolute");
        let created = private_dir(root)?;
        let marker = root.join(MARKER);
        if !marker.exists() {
            ensure!(
                created || fs::read_dir(root)?.next().is_none(),
                "staging root must be new or empty"
            );
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&marker)?;
        }
        Ok(Self {
            root: root.to_owned(),
            quota,
        })
    }

    /// Locks a session and discards whatever an interrupted run left half done.
    pub fn session(&self, id: &str) -> Result<Session> {
        ensure!(
            !id.is_empty()
                && id.len() <= 64
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            "invalid session id"
        );
        let dir = self.root.join(id);
        private_dir(&dir)?;
        let lock = File::open(&dir)?;
        lock.try_lock().context("session is already in use")?;
        private_dir(&dir.join("chunks"))?;
        remove_tree(&dir.join("next"))?;
        for folder in [dir.clone(), dir.join("chunks")] {
            for item in fs::read_dir(folder)? {
                let item = item?;
                if item.file_name().to_string_lossy().ends_with(".tmp") {
                    fs::remove_file(item.path())?;
                }
            }
        }
        let saved = match fs::read(dir.join("manifest.json")) {
            Ok(bytes) => {
                let manifest: Manifest = serde_json::from_slice(&bytes)?;
                let chunks = manifest.validate()?;
                // Keep cached chunks for a smaller replacement manifest, but
                // never resume writes under a quota that no longer fits.
                if staging_bytes(&manifest, &chunks, &dir)? <= self.quota {
                    Some((manifest.id()?, manifest, chunks))
                } else {
                    None
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        Ok(Session {
            dir,
            quota: self.quota,
            saved,
            _lock: lock,
        })
    }
}

/// Returns true if the directory was created now.
fn private_dir(path: &Path) -> Result<bool> {
    let created = match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => false,
        Err(error) => return Err(error.into()),
    };
    let found = fs::symlink_metadata(path)?;
    ensure!(
        found.is_dir()
            && found.uid() == rustix::process::geteuid().as_raw()
            && found.mode() & 0o077 == 0,
        "{} must be a private directory owned by this user",
        path.display()
    );
    Ok(created)
}

/// Removes a staged tree without following links, whatever its modes are.
fn remove_tree(path: &Path) -> Result<()> {
    fn unlock(path: &Path) -> std::io::Result<()> {
        if fs::symlink_metadata(path)?.is_dir() {
            fs::set_permissions(path, Permissions::from_mode(0o700))?;
            for item in fs::read_dir(path)? {
                unlock(&item?.path())?;
            }
        }
        Ok(())
    }
    match unlock(path) {
        Ok(()) => Ok(fs::remove_dir_all(path)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// An upper bound for the committed tree's size. It is recorded because the
/// tree's own modes may stop it from being read.
fn tree_bytes(session: &Path) -> Result<u64> {
    match fs::read_to_string(session.join("tree.bytes")) {
        Ok(value) => Ok(value.parse()?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error.into()),
    }
}

fn write_durable(path: &Path, data: &[u8]) -> Result<()> {
    let temporary = path.with_extension("tmp");
    let result = (|| -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        File::open(path.parent().context("no parent")?)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// One locked transfer. Reopening it after an interruption resumes it.
pub struct Session {
    dir: PathBuf,
    quota: u64,
    saved: Option<(String, Manifest, BTreeMap<String, u64>)>,
    _lock: File,
}

fn staging_bytes(manifest: &Manifest, chunks: &BTreeMap<String, u64>, dir: &Path) -> Result<u64> {
    let cached = chunks
        .values()
        .copied()
        .try_fold(manifest.bytes(), u64::checked_add)
        .context("staging size overflow")?;
    cached
        .checked_add(tree_bytes(dir)?)
        .context("staging size overflow")
}

impl Session {
    fn check_quota(&self, manifest: &Manifest, chunks: &BTreeMap<String, u64>) -> Result<()> {
        let needed = staging_bytes(manifest, chunks, &self.dir)?;
        ensure!(
            needed <= self.quota,
            "transfer needs {needed} bytes, over the {} byte quota",
            self.quota
        );
        Ok(())
    }

    /// Accepts a manifest, drops chunks it no longer needs and returns the
    /// hashes still to be sent. The committed tree is left as it is.
    pub fn begin(&mut self, manifest: Manifest) -> Result<Vec<String>> {
        let chunks = manifest.validate()?;
        self.check_quota(&manifest, &chunks)?;
        for item in fs::read_dir(self.dir.join("chunks"))? {
            let item = item?;
            if !item
                .file_name()
                .to_str()
                .is_some_and(|n| chunks.contains_key(n))
            {
                fs::remove_file(item.path())?;
            }
        }
        write_durable(
            &self.dir.join("manifest.json"),
            &serde_json::to_vec(&manifest)?,
        )?;
        self.saved = Some((manifest.id()?, manifest, chunks));
        self.missing()
    }

    /// Verifies stored chunks, deleting corrupt ones, and lists the rest.
    pub fn missing(&self) -> Result<Vec<String>> {
        let (_, _, chunks) = self.saved.as_ref().context("no manifest")?;
        let mut missing = Vec::new();
        for hash in chunks.keys() {
            let path = self.dir.join("chunks").join(hash);
            match fs::read(&path) {
                Ok(data) if digest(&data) == *hash => {}
                Ok(_) => {
                    fs::remove_file(path)?;
                    missing.push(hash.clone());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    missing.push(hash.clone())
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(missing)
    }

    fn current(&self, id: &str) -> Result<(&Manifest, &BTreeMap<String, u64>)> {
        match &self.saved {
            Some((saved, manifest, chunks)) if saved == id => Ok((manifest, chunks)),
            _ => bail!("stale or unknown manifest"),
        }
    }

    /// Stores one chunk of the current manifest. Sending it twice is harmless.
    pub fn put(&mut self, manifest_id: &str, hash: &str, data: &[u8]) -> Result<()> {
        let (_, chunks) = self.current(manifest_id)?;
        let length = *chunks.get(hash).context("chunk is not in the manifest")?;
        ensure!(
            data.len() as u64 == length && digest(data) == hash,
            "chunk failed verification"
        );
        write_durable(&self.dir.join("chunks").join(hash), data)
    }

    /// Builds the whole tree beside the committed one, then swaps them in one
    /// step. On failure the committed tree is unchanged.
    pub fn commit(&mut self, manifest_id: &str) -> Result<PathBuf> {
        let (manifest, chunks) = self.current(manifest_id)?;
        self.check_quota(manifest, chunks)?;
        let next = self.dir.join("next");
        let tree = self.dir.join("tree");
        remove_tree(&next)?;
        if let Err(error) = self.assemble(manifest, &next) {
            let _ = remove_tree(&next);
            return Err(error);
        }
        // Cover both trees first, in case the run stops right after the swap.
        let size = manifest.bytes();
        let record = self.dir.join("tree.bytes");
        let bound = size.max(tree_bytes(&self.dir)?);
        write_durable(&record, bound.to_string().as_bytes())?;
        let flags = if fs::symlink_metadata(&tree).is_ok() {
            RenameFlags::EXCHANGE
        } else {
            RenameFlags::NOREPLACE
        };
        rustix::fs::renameat_with(rustix::fs::CWD, &next, rustix::fs::CWD, &tree, flags)
            .context("cannot promote the staged tree")?;
        File::open(&self.dir)?.sync_all()?;
        write_durable(&record, size.to_string().as_bytes())?;
        // The new tree is in place. The next run retries a failed cleanup.
        let _ = remove_tree(&next);
        Ok(tree)
    }

    fn assemble(&self, manifest: &Manifest, next: &Path) -> Result<()> {
        let at = |path: &str| {
            if path.is_empty() {
                next.to_owned()
            } else {
                next.join(path)
            }
        };
        // Sorted order creates every directory before what is inside it.
        for item in &manifest.entries {
            let path = at(&item.path);
            match &item.kind {
                Kind::Dir => fs::DirBuilder::new().mode(0o700).create(&path)?,
                Kind::Symlink { target } => {
                    symlink(target, &path)?;
                    lchown(&path, Some(item.uid), Some(item.gid))
                        .with_context(|| format!("unsupported ownership on {:?}", item.path))?;
                }
                Kind::File { size, chunks } => {
                    let file = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .open(&path)?;
                    let mut offset = 0;
                    for hash in chunks {
                        let data = fs::read(self.dir.join("chunks").join(hash))
                            .context("missing chunk")?;
                        ensure!(digest(&data) == *hash, "corrupt chunk");
                        // Skipping zero chunks keeps sparse files sparse.
                        if data.iter().any(|b| *b != 0) {
                            file.write_all_at(&data, offset)?;
                        }
                        offset += data.len() as u64;
                    }
                    ensure!(offset == *size, "wrong file length");
                    file.set_len(*size)?;
                    apply(&file, item)?;
                }
            }
        }
        // Deepest first, after their contents exist.
        for item in manifest.entries.iter().rev() {
            if item.kind == Kind::Dir {
                apply(&File::open(at(&item.path))?, item)?;
            }
        }
        Ok(())
    }
}

fn apply(file: &File, item: &Entry) -> Result<()> {
    fchown(file, Some(item.uid), Some(item.gid))
        .with_context(|| format!("unsupported ownership on {:?}", item.path))?;
    file.set_permissions(Permissions::from_mode(item.mode))?;
    file.set_modified(UNIX_EPOCH + Duration::new(item.mtime.0, item.mtime.1))?;
    file.sync_all()?;
    ensure!(
        file.metadata()?.mode() & 0o7777 == item.mode,
        "unsupported permissions on {:?}",
        item.path
    );
    Ok(())
}
