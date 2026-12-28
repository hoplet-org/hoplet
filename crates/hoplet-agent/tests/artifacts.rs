//! machines_artifact_rejected: nothing unverified is built or pushed.
mod common;

use std::{fs, io::Write, path::Path};

use common::*;
use hoplet_agent::{
    builder::{build_args, builder_name},
    source::{Verifier, unpack},
};
use hoplet_agent_protocol::*;
use sha2::{Digest, Sha256};

/// One raw entry, bypassing the path checks `tar::Builder` applies.
fn archive(dir: &Path, name: &str, kind: tar::EntryType, body: &[u8]) -> std::path::PathBuf {
    let mut header = tar::Header::new_old();
    header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
    header.set_entry_type(kind);
    header.set_size(body.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    let mut tar = tar::Builder::new(Vec::new());
    tar.append(&header, body).unwrap();
    let path = dir.join("a.tar.zst");
    let mut encoder = zstd::Encoder::new(fs::File::create(&path).unwrap(), 1).unwrap();
    encoder.write_all(&tar.into_inner().unwrap()).unwrap();
    encoder.finish().unwrap();
    path
}

#[test]
fn machines_artifact_rejected() {
    use tar::EntryType as T;
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out");
    fs::create_dir(&dest).unwrap();
    let check = |name, kind, body: &[u8], max| {
        unpack(&archive(dir.path(), name, kind, body), &dest, max).map_err(|e| e.code)
    };
    let rejected = Err(FailureCode::Source);
    assert_eq!(check("../escape", T::Regular, b"x", 100), rejected);
    assert_eq!(check("/abs", T::Regular, b"x", 100), rejected);
    assert_eq!(check("link", T::Symlink, b"", 100), rejected);
    assert_eq!(check("hard", T::Link, b"", 100), rejected);
    assert_eq!(check("big", T::Regular, &[0; 101], 100), rejected);
    assert_eq!(
        check("src/Dockerfile", T::Regular, b"FROM scratch", 100),
        Ok(())
    );
    assert_eq!(check(".git/config", T::Regular, b"token", 100), Ok(()));
    assert!(!dest.join(".git").exists(), "VCS data is skipped");
    assert!(!dir.path().join("escape").exists());

    let mut build = payload();
    build.archive_bytes = 3;
    build.archive_sha256 = hex::encode(Sha256::digest(b"abc"));
    for (bytes, ok) in [
        (&b"abc"[..], true),
        (b"abd", false),
        (b"ab", false),
        (b"abcd", false),
    ] {
        let mut v = Verifier::new(&build);
        assert_eq!(v.update(bytes).and_then(|_| v.finish()).is_ok(), ok);
    }
}

#[test]
fn build_command_is_isolated() {
    let mut build = payload();
    build.build_args.insert("A".into(), "--privileged".into());
    let job = spec("j1", build);
    let args = build_args(
        &job,
        "b",
        Path::new("/w/src"),
        Path::new("/w/m.json"),
        false,
    );
    let line = args.join(" ");
    assert!(line.contains("name=localhost:5000/p1/web:j1-a1,push=true"));
    assert!(
        line.contains("--build-arg A=--privileged"),
        "a value, not a flag"
    );
    for banned in [
        "docker.sock",
        "--allow",
        "--secret",
        "--ssh",
        "insecure",
        "--network",
    ] {
        assert!(!line.contains(banned), "{banned}");
    }
    assert_ne!(builder_name("p1", 512, 1000), builder_name("p2", 512, 1000));
}

#[cfg(unix)]
#[test]
fn a_readable_private_key_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path(), 1);
    config.key_file = dir.path().join("key");
    fs::write(&config.key_file, "k").unwrap();
    fs::set_permissions(&config.key_file, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(config.validate().is_err());
    fs::set_permissions(&config.key_file, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(config.validate().is_ok());
    config.controller_url = "http://x".into();
    assert!(config.validate().is_err());
}
