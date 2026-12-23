//! Names of the files Hoplet reads from a project folder.

use std::path::{Path, PathBuf};

/// Project file.
pub const SPEC_FILE: &str = "hoplet.toml";
/// Upload ignore file.
pub const IGNORE_FILE: &str = ".hopletignore";

/// The project file in `dir`. It may not exist.
pub fn spec_file_in(dir: &Path) -> PathBuf {
    dir.join(SPEC_FILE)
}

/// The ignore file in `dir`. It may not exist.
pub fn ignore_file_in(dir: &Path) -> PathBuf {
    dir.join(IGNORE_FILE)
}
