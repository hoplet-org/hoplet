//! Destination-side staged file transfer (`/api/v1/migrations/{id}/transfers`).
//!
//! The manifest types mirror `hoplet_migrate::transfer::Manifest` field for
//! field, so a scanned manifest converts through serde without loss.

use serde::{Deserialize, Serialize};

/// Largest manifest request body the server reads.
pub const TRANSFER_MAX_MANIFEST_BYTES: usize = 32 << 20;
/// Largest number of entries, and of excluded paths, in one manifest.
pub const TRANSFER_MAX_ENTRIES: usize = 200_000;
/// Size of every file chunk except a file's last one.
pub const TRANSFER_CHUNK_BYTES: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferManifest {
    pub version: u32,
    pub entries: Vec<TransferEntry>,
    pub excluded: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferEntry {
    pub path: String,
    pub uid: u32,
    pub gid: u32,
    pub mode: u32,
    pub mtime: (u64, u32),
    pub kind: TransferKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TransferKind {
    Dir,
    File { size: u64, chunks: Vec<String> },
    Symlink { target: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateTransferRequest {
    /// A target project of the migration run's plan.
    pub project_id: String,
    /// Names the volume or bind mount, so that each gets its own tree. It is
    /// only a label and is never used as a path.
    pub tree: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferSession {
    pub id: String,
    pub project_id: String,
    pub expires_at: String,
}

/// What the server still needs for the accepted manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferStatus {
    pub manifest_id: String,
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitTransferRequest {
    pub manifest_id: String,
}

/// The tree was assembled in private staging. Nothing live was changed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferCommit {
    pub manifest_id: String,
    pub files: u64,
    pub bytes: u64,
}
