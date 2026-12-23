//! Names of the files Hoplet reads from a project folder.
//!
//! Hoplet used to be called Rig, so projects may still carry the older names.
//! The current name wins when both exist in the same folder.

use std::path::{Path, PathBuf};

/// Project file written by new versions.
pub const SPEC_FILE: &str = "hoplet.toml";
/// Project file name from before the rename. Still read and updated in place.
pub const LEGACY_SPEC_FILE: &str = "rig.toml";
/// Upload ignore file.
pub const IGNORE_FILE: &str = ".hopletignore";
/// Upload ignore file name from before the rename.
pub const LEGACY_IGNORE_FILE: &str = ".rigignore";

fn pick(dir: &Path, current: &str, legacy: &str) -> PathBuf {
    let path = dir.join(current);
    let old = dir.join(legacy);
    if !path.is_file() && old.is_file() {
        old
    } else {
        path
    }
}

/// The project file to use in `dir`: an existing file under either name, or the
/// path a new one should be written to.
pub fn spec_file_in(dir: &Path) -> PathBuf {
    pick(dir, SPEC_FILE, LEGACY_SPEC_FILE)
}

/// The ignore file to use in `dir`, under either name. It may not exist.
pub fn ignore_file_in(dir: &Path) -> PathBuf {
    pick(dir, IGNORE_FILE, LEGACY_IGNORE_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_current_name_and_falls_back_to_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(spec_file_in(dir.path()), dir.path().join("hoplet.toml"));
        std::fs::write(dir.path().join("rig.toml"), "").unwrap();
        assert_eq!(spec_file_in(dir.path()), dir.path().join("rig.toml"));
        std::fs::write(dir.path().join("hoplet.toml"), "").unwrap();
        assert_eq!(spec_file_in(dir.path()), dir.path().join("hoplet.toml"));

        std::fs::write(dir.path().join(".rigignore"), "").unwrap();
        assert_eq!(ignore_file_in(dir.path()), dir.path().join(".rigignore"));
    }
}
