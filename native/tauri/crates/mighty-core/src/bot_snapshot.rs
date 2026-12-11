//! MC-179: shared summary models for non-Git bot folder snapshots (attached to `RunRecord`, bot `Report`, and Bot Home rows).

use serde::{Deserialize, Serialize};

/// Maximum changed-file rows embedded inline in a run record or report summary (the rest are counted in `more`).
pub const MAX_SUMMARY_FILES: usize = 50;

/// One file changed during a bot turn in a non-Git folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotFileChange {
    pub path: String,
    /// `"A"` (created), `"M"` (modified), `"D"` (deleted), `"R"` (moved/renamed).
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
}

/// Why a non-Git folder snapshot was skipped instead of capturing a partial snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SnapshotSkipReason {
    TooManyFiles { count: usize, limit: usize },
    TooLarge { bytes: u64, limit: u64 },
    StoreFull { used: u64, limit: u64 },
}

/// Compact summary of a non-Git folder snapshot for result cards and one-click revert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSnapshotSummary {
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<SnapshotFileChange>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub more: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<SnapshotSkipReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverted_at: Option<String>,
    /// Paths the snapshot could not see (unreadable, a symlink, a name this system cannot restore): a restore does not cover them.
    /// At most [`MAX_SUMMARY_FILES`]; the rest are counted in `not_covered_more`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_covered: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub not_covered_more: usize,
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}
