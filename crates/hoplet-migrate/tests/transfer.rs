#![cfg(target_os = "linux")]
use hoplet_migrate::transfer::*;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use tempfile::TempDir;

struct Lab {
    _dir: TempDir,
    source: std::path::PathBuf,
    staging: std::path::PathBuf,
}

fn lab() -> Lab {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    fs::create_dir(&source).unwrap();
    let staging = dir.path().join("staging");
    Lab {
        _dir: dir,
        source,
        staging,
    }
}

fn send(source: &Path, session: &mut Session, manifest: &Manifest, limit: usize) -> usize {
    let id = manifest.id().unwrap();
    let missing = session.missing().unwrap();
    let mut sent = 0;
    for hash in missing.iter().take(limit) {
        let (path, index) = manifest
            .entries
            .iter()
            .find_map(|e| match &e.kind {
                Kind::File { chunks, .. } => chunks
                    .iter()
                    .position(|c| c == hash)
                    .map(|i| (e.path.clone(), i)),
                _ => None,
            })
            .unwrap();
        let data = read_chunk(source, manifest, &path, index).unwrap();
        session.put(&id, hash, &data).unwrap();
        sent += 1;
    }
    sent
}

#[test]
fn interrupted_transfer_resumes_and_final_delta_deletes() {
    let lab = lab();
    let mut big = vec![1u8; CHUNK_SIZE];
    big.extend(vec![0u8; CHUNK_SIZE]);
    big.extend(b"tail");
    fs::create_dir(lab.source.join("uploads")).unwrap();
    fs::write(lab.source.join("uploads/big"), &big).unwrap();
    fs::write(lab.source.join("old"), "old").unwrap();
    fs::write(lab.source.join("empty"), "").unwrap();
    symlink("../old", lab.source.join("uploads/link")).unwrap();
    fs::set_permissions(lab.source.join("uploads"), PermissionsExt::from_mode(0o550)).unwrap();

    let first = scan(&lab.source, &[]).unwrap();
    let staging = Staging::open(&lab.staging, 1 << 30).unwrap();
    {
        let mut session = staging.session("run-1").unwrap();
        assert!(staging.session("run-1").is_err());
        session.begin(first.clone()).unwrap();
        assert_eq!(send(&lab.source, &mut session, &first, 1), 1);
        assert!(session.commit(&first.id().unwrap()).is_err());
    }
    // A crash leaves half-written state behind.
    let run = lab.staging.join("run-1");
    fs::write(run.join("chunks/partial.tmp"), "x").unwrap();
    fs::create_dir(run.join("next")).unwrap();

    let mut session = staging.session("run-1").unwrap();
    assert!(!run.join("chunks/partial.tmp").exists());
    assert_eq!(send(&lab.source, &mut session, &first, 99), 3);
    let tree = session.commit(&first.id().unwrap()).unwrap();
    assert_eq!(fs::read(tree.join("uploads/big")).unwrap(), big);
    assert_eq!(fs::read(tree.join("uploads/link")).unwrap(), b"old");
    assert_eq!(
        fs::metadata(tree.join("uploads")).unwrap().mode() & 0o7777,
        0o550
    );
    assert_eq!(
        fs::metadata(tree.join("old")).unwrap().mtime(),
        fs::metadata(lab.source.join("old")).unwrap().mtime()
    );

    fs::remove_file(lab.source.join("old")).unwrap();
    fs::write(lab.source.join("new"), "new").unwrap();
    let last = scan(&lab.source, &[]).unwrap();
    assert_eq!(session.begin(last.clone()).unwrap().len(), 1);
    assert!(tree.join("old").exists());
    let stale = first.id().unwrap();
    assert!(session.put(&stale, "x", b"").is_err());
    assert!(session.commit(&stale).is_err());
    send(&lab.source, &mut session, &last, 99);
    session.commit(&last.id().unwrap()).unwrap();
    assert!(!tree.join("old").exists());
    assert_eq!(fs::read(tree.join("new")).unwrap(), b"new");
    assert!(!run.join("next").exists());
    assert!(lab.source.join("uploads/big").exists());
    // Let the temporary directory clean up.
    for dir in [lab.source.join("uploads"), tree.join("uploads")] {
        fs::set_permissions(dir, PermissionsExt::from_mode(0o700)).unwrap();
    }
}

#[test]
fn corruption_is_rejected_and_repaired() {
    let lab = lab();
    fs::write(lab.source.join("a"), "data").unwrap();
    let manifest = scan(&lab.source, &[]).unwrap();
    let id = manifest.id().unwrap();
    let staging = Staging::open(&lab.staging, 1000).unwrap();
    let mut session = staging.session("run").unwrap();
    let hash = session.begin(manifest.clone()).unwrap().remove(0);
    assert!(session.put(&id, &hash, b"DATA").is_err());
    assert!(session.put(&id, &hash, b"data-longer").is_err());
    session.put(&id, &hash, b"data").unwrap();
    fs::write(lab.staging.join("run/chunks").join(&hash), "DATA").unwrap();
    assert!(session.commit(&id).is_err());
    assert!(!lab.staging.join("run/tree").exists());
    assert_eq!(session.missing().unwrap(), [hash]);

    fs::write(lab.source.join("a"), "diff").unwrap();
    assert!(read_chunk(&lab.source, &manifest, "a", 0).is_err());
}

#[test]
fn hostile_manifests_and_quota_are_refused() {
    let lab = lab();
    fs::write(lab.source.join("a"), "data").unwrap();
    let good = scan(&lab.source, &[]).unwrap();
    let staging = Staging::open(&lab.staging, 7).unwrap();
    let mut session = staging.session("run").unwrap();
    assert!(
        session
            .begin(good.clone())
            .unwrap_err()
            .to_string()
            .contains("quota")
    );

    let staging = Staging::open(&lab.staging, 1000).unwrap();
    drop(session);
    let mut session = staging.session("run").unwrap();
    for path in ["../x", "/etc/x", "a/../../x", "missing/x", "a//b", ""] {
        let mut bad = good.clone();
        bad.entries[1].path = path.into();
        assert!(session.begin(bad).is_err(), "{path}");
    }
    for target in ["/etc/passwd", "..", "../x", "d/../../x"] {
        let mut bad = good.clone();
        bad.entries[1].kind = Kind::Symlink {
            target: target.into(),
        };
        assert!(session.begin(bad).is_err(), "{target}");
    }
    // Nothing may be nested under a symlink.
    let mut bad = good.clone();
    bad.entries[1].kind = Kind::Symlink { target: ".".into() };
    let mut child = good.entries[1].clone();
    child.path = "a/b".into();
    bad.entries.push(child);
    assert!(session.begin(bad).is_err());
    let mut bad = good.clone();
    bad.entries[1].mode = 0o4755;
    assert!(session.begin(bad).is_err());
    for id in ["", "..", "a/b"] {
        assert!(staging.session(id).is_err());
    }
}

#[test]
fn unsupported_sources_are_refused() {
    let lab = lab();
    symlink("/etc/passwd", lab.source.join("link")).unwrap();
    assert!(scan(&lab.source, &[]).is_err());
    fs::remove_file(lab.source.join("link")).unwrap();

    fs::write(lab.source.join("a"), "data").unwrap();
    fs::hard_link(lab.source.join("a"), lab.source.join("b")).unwrap();
    assert!(scan(&lab.source, &[]).is_err());
    fs::remove_file(lab.source.join("b")).unwrap();

    let socket = std::os::unix::net::UnixListener::bind(lab.source.join("s")).unwrap();
    assert!(scan(&lab.source, &[]).is_err());
    drop(socket);
    fs::remove_file(lab.source.join("s")).unwrap();

    fs::set_permissions(lab.source.join("a"), PermissionsExt::from_mode(0o4755)).unwrap();
    assert!(scan(&lab.source, &[]).is_err());

    let alias = lab.source.with_file_name("alias");
    symlink(&lab.source, &alias).unwrap();
    assert!(scan(&alias, &[]).is_err());
}

#[test]
fn database_data_is_excluded() {
    let lab = lab();
    for dir in ["pg", "skip"] {
        fs::create_dir(lab.source.join(dir)).unwrap();
    }
    fs::write(lab.source.join("pg/PG_VERSION"), "17").unwrap();
    fs::write(lab.source.join("skip/x"), "x").unwrap();
    fs::write(lab.source.join("app.db"), b"SQLite format 3\0rest").unwrap();
    fs::write(lab.source.join("app.db-wal"), "wal").unwrap();
    let manifest = scan(&lab.source, &["skip".into()]).unwrap();
    assert_eq!(manifest.entries.len(), 1);
    assert_eq!(manifest.excluded, ["app.db", "app.db-wal", "pg", "skip"]);
    assert!(scan(&lab.source.join("pg"), &[]).is_err());
}

#[test]
fn staging_root_must_be_private_and_dedicated() {
    let lab = lab();
    fs::write(lab.source.join("keep"), "x").unwrap();
    fs::set_permissions(&lab.source, PermissionsExt::from_mode(0o700)).unwrap();
    assert!(Staging::open(&lab.source, 1).is_err());
    symlink(&lab.source, &lab.staging).unwrap();
    assert!(Staging::open(&lab.staging, 1).is_err());
    fs::remove_file(&lab.staging).unwrap();

    let staging = Staging::open(&lab.staging, 1).unwrap();
    symlink(&lab.source, lab.staging.join("run")).unwrap();
    assert!(staging.session("run").is_err());
    assert_eq!(fs::read_dir(&lab.source).unwrap().count(), 1);
}

#[test]
fn resume_enforces_the_current_quota() {
    let lab = lab();
    fs::write(lab.source.join("photo"), b"abcd").unwrap();
    let manifest = scan(&lab.source, &[]).unwrap();
    let id = manifest.id().unwrap();
    let staging = Staging::open(&lab.staging, 8).unwrap();
    let mut initial = staging.session("run").unwrap();
    initial.begin(manifest.clone()).unwrap();
    send(&lab.source, &mut initial, &manifest, 1);
    drop(initial);

    let smaller = Staging::open(&lab.staging, 7).unwrap();
    if let Ok(mut resumed) = smaller.session("run") {
        assert!(resumed.commit(&id).is_err());
    }
    assert!(!lab.staging.join("run/tree").exists());
    let mut resumed = staging.session("run").unwrap();
    assert!(resumed.missing().unwrap().is_empty());
    let tree = resumed.commit(&id).unwrap();
    assert_eq!(fs::read(tree.join("photo")).unwrap(), b"abcd");
    // Rebuilding the same tree would temporarily require 12 bytes.
    assert!(resumed.commit(&id).is_err());
}
