//! MC-179: snapshots, diffs, safe one-click restore, 14-day retention, and a Dry Run write guard for non-Git folders
//! (standalone bot folders `<data>/bots/<handle>` or ordinary document folders).
//!
//! Layout under `store_root` (`<data>/bot-snapshots`):
//! - `<id>/manifest.json`: folder path, timestamps, metadata, pre-run entries, post-run entries, computed changes, skip reason,
//!   and revert timestamp.
//! - `<id>/blobs/<sha256>`: pre-run regular file contents, content-addressed so special names cannot escape or collide.
//!
//! Security & integrity invariants:
//! - Never follows symlinks during scanning, copying, or restoring.
//! - Above `max_files` or `max_total_bytes`, skips the snapshot and records the reason; never writes a partial snapshot.
//! - Snapshot store paths stay strictly inside `store_root`; restore refuses any path escaping `target_root` (`..`, absolute
//!   paths, NUL, on Windows `\\` and `:`, or symlinks in any component).
//! - What a scan cannot see (an unreadable file or folder, a symlink, a name this system cannot restore) is recorded with its size
//!   and time as not covered, never silently dropped: the summary lists it and the Dry Run guard is not clean when it changed.
//! - Files the bot created are moved to the OS Trash through [`mighty_platform::FileTrash`], never permanently deleted.
//! - If a user edited/created/deleted a file after the bot run settled, restore never silently overwrites or trashes it: it
//!   reports a [`RestoreConflict`] for that path while still restoring non-conflicting files.
//! - Snapshots older than [`KEEP_DAYS`] (14 days, matching `mighty_core::retention::DEFAULT_SNAPSHOT_KEEP_DAYS`) are pruned.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::Utc;
use mighty_core::bot_snapshot::{FolderSnapshotSummary, MAX_SUMMARY_FILES, SnapshotFileChange, SnapshotSkipReason};
use mighty_core::retention::DEFAULT_SNAPSHOT_KEEP_DAYS;
use mighty_core::workspace_files;
use mighty_platform::FileTrash;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::revert::{is_reparse_point, same_file};

/// Default snapshot retention in days (aligned with `mighty_core::retention::DEFAULT_SNAPSHOT_KEEP_DAYS`).
pub const KEEP_DAYS: u64 = DEFAULT_SNAPSHOT_KEEP_DAYS;
/// Default maximum number of regular files in a non-Git folder snapshot.
pub const DEFAULT_MAX_FILES: usize = 5_000;
/// Default maximum total size (100 MiB) of regular files in a non-Git folder snapshot.
pub const DEFAULT_MAX_TOTAL_BYTES: u64 = 100 * 1024 * 1024;
/// Default total storage cap across all non-Git bot snapshots (512 MiB).
pub const DEFAULT_MAX_STORE_BYTES: u64 = 512 * 1024 * 1024;
/// Stale staging `.tmp` directories older than this are swept during pruning.
const STALE_TMP_AGE: Duration = Duration::from_secs(10 * 60);
/// Dry-run guard directories older than 1 day are swept during pruning.
const GUARD_KEEP_AGE: Duration = Duration::from_secs(24 * 3600);
const SECS_PER_DAY: u64 = 24 * 3600;
const DRY_RUN_GUARDS_DIR: &str = ".dry-run-guards";

/// File-count, per-snapshot total-byte, and overall store-byte caps for capturing a non-Git folder snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotLimits {
    pub max_files: usize,
    pub max_total_bytes: u64,
    /// Maximum total bytes across the entire snapshot store (`0` disables the store cap).
    pub max_store_bytes: u64,
}

impl Default for SnapshotLimits {
    fn default() -> Self {
        SnapshotLimits { max_files: DEFAULT_MAX_FILES, max_total_bytes: DEFAULT_MAX_TOTAL_BYTES, max_store_bytes: DEFAULT_MAX_STORE_BYTES }
    }
}

/// Optional metadata describing which bot turn produced a snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// One regular file captured in a pre-run or post-run manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotFileEntry {
    /// `/`-separated relative path inside the target folder.
    pub path: String,
    /// Lowercase hex SHA-256 of the file's bytes.
    pub sha256: String,
    pub size: u64,
    /// Unix permission bits (`mode & 0o7777`), `None` on non-Unix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
}

/// On-disk manifest stored at `<store_root>/<id>/manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotManifest {
    pub id: String,
    pub folder: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finalized_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverted_at: Option<String>,
    #[serde(default)]
    pub meta: SnapshotMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<SnapshotSkipReason>,
    #[serde(default)]
    pub pre_files: Vec<SnapshotFileEntry>,
    /// Plain subdirectories that existed before the turn, used to clean up only newly-created empty directories on revert.
    #[serde(default)]
    pub pre_dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_files: Option<Vec<SnapshotFileEntry>>,
    #[serde(default)]
    pub changes: Vec<SnapshotFileChange>,
    /// What the pre-run scan could not see, so a restore does not cover it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pre_unseen: Vec<UnseenEntry>,
    /// What the post-run scan could not see.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub post_unseen: Vec<UnseenEntry>,
}

/// A path a scan could not read or will not follow (an unreadable file or folder, a symlink, a name this system cannot restore),
/// with its size and modification time as its metadata gave them, so a later scan can tell whether it changed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnseenEntry {
    pub path: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_ns: Option<u64>,
}

impl UnseenEntry {
    fn of(path: String, meta: Option<&fs::Metadata>) -> UnseenEntry {
        let modified_ns = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        UnseenEntry { path, size: meta.map_or(0, fs::Metadata::len), modified_ns }
    }
}

/// The paths among what neither scan could see that appeared, went or changed between `pre` and `post`.
fn unseen_changes(pre: &[UnseenEntry], post: &[UnseenEntry]) -> Vec<String> {
    let before: HashSet<&UnseenEntry> = pre.iter().collect();
    let after: HashSet<&UnseenEntry> = post.iter().collect();
    let mut paths: Vec<String> = before.symmetric_difference(&after).map(|e| e.path.clone()).collect();
    paths.sort();
    paths.dedup();
    paths
}

impl SnapshotManifest {
    pub fn summary(&self) -> FolderSnapshotSummary {
        let more = self.changes.len().saturating_sub(MAX_SUMMARY_FILES);
        let changes = self.changes.iter().take(MAX_SUMMARY_FILES).cloned().collect();
        let mut unseen: Vec<&str> = self.pre_unseen.iter().chain(&self.post_unseen).map(|e| e.path.as_str()).collect();
        unseen.sort_unstable();
        unseen.dedup();
        let not_covered_more = unseen.len().saturating_sub(MAX_SUMMARY_FILES);
        let not_covered = unseen.into_iter().take(MAX_SUMMARY_FILES).map(str::to_string).collect();
        FolderSnapshotSummary {
            id: self.id.clone(),
            changes,
            more,
            skipped: self.skipped.clone(),
            reverted_at: self.reverted_at.clone(),
            not_covered,
            not_covered_more,
        }
    }
}

/// Result of capturing a pre-turn snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureOutcome {
    Captured { id: String, file_count: usize, total_bytes: u64 },
    Skipped { id: String, reason: SnapshotSkipReason },
}

impl CaptureOutcome {
    pub fn id(&self) -> &str {
        match self {
            CaptureOutcome::Captured { id, .. } | CaptureOutcome::Skipped { id, .. } => id,
        }
    }
}

/// Why restoring a single file was skipped to protect post-run edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictReason {
    /// The file was modified on disk after the bot run finished.
    ModifiedAfterRun,
    /// A new file appeared after the bot deleted or moved the original away.
    CreatedAfterRun,
    /// The file the bot created or moved was removed after the run finished.
    DeletedAfterRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreConflict {
    pub path: String,
    pub reason: ConflictReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreIssue {
    pub path: String,
    pub message: String,
}

/// Detailed result of reverting a non-Git folder snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub snapshot_id: String,
    pub restored: Vec<String>,
    pub trashed: Vec<String>,
    pub moved_back: Vec<String>,
    pub skipped_unchanged: Vec<String>,
    pub conflicts: Vec<RestoreConflict>,
    pub refused: Vec<RestoreIssue>,
    pub errors: Vec<RestoreIssue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverted_at: Option<String>,
}

impl RestoreReport {
    pub fn is_clean(&self) -> bool {
        self.conflicts.is_empty() && self.refused.is_empty() && self.errors.is_empty()
    }
}

/// Whether `folder` sits inside a Git repository (has a `.git` file or folder in itself or any ancestor).
/// Git repositories continue to use the existing Git checkpoint mechanism untouched.
pub fn is_git_repo(folder: &Path) -> bool {
    let start = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut current: Option<&Path> = Some(&start);
    while let Some(dir) = current {
        if fs::symlink_metadata(dir.join(".git")).is_ok() {
            return true;
        }
        current = dir.parent();
    }
    false
}

/// Strict identifier check for snapshot ids: ASCII alphanumeric, `-`, `_`, 1..=64 chars.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn is_valid_sha256(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Validates a `/`-separated relative path inside the target folder (no `..`, no empty/`.` segments, no root, no NUL, and on
/// Windows no `\\` or `:`). On Unix both are ordinary name characters: macOS keeps Finder's "Meeting 12/11.md" as `Meeting 12:11.md`.
pub fn is_safe_relative(relative: &str) -> bool {
    if relative.is_empty()
        || relative.len() > workspace_files::MAXIMUM_PATH_BYTES
        || relative.starts_with('/')
        || relative.contains('\0')
        || (cfg!(windows) && (relative.contains('\\') || relative.contains(':')))
    {
        return false;
    }
    relative.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Resolves `store_root/<id>` and verifies containment inside `store_root`.
fn snapshot_dir_in(store_root: &Path, id: &str) -> Result<PathBuf, String> {
    if !is_valid_id(id) {
        return Err("invalid snapshot identifier".into());
    }
    let root_real = workspace_files::real_path(store_root).ok_or_else(|| "snapshot store root is invalid".to_string())?;
    let candidate = workspace_files::full_path(&root_real.join(id)).ok_or_else(|| "invalid snapshot path".to_string())?;
    if !workspace_files::contains(&candidate, &root_real) || candidate == root_real {
        return Err("snapshot path escapes store root".into());
    }
    Ok(candidate)
}

#[cfg(unix)]
fn file_mode(meta: &fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt as _;
    Some(meta.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn file_mode(_meta: &fs::Metadata) -> Option<u32> {
    None
}

#[cfg(unix)]
fn apply_mode(path: &Path, mode: Option<u32>) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    if let Some(bits) = mode {
        fs::set_permissions(path, fs::Permissions::from_mode(bits))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn apply_mode(_path: &Path, _mode: Option<u32>) -> io::Result<()> {
    Ok(())
}

/// Verifies `path` is a plain regular file (never a symlink or reparse point), opens it, checks `same_file`, and hashes/reads
/// its contents while enforcing an optional remaining byte budget.
fn read_plain_file_bounded(path: &Path, max_bytes: Option<u64>) -> Result<(Vec<u8>, String, Option<u32>), io::Error> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || is_reparse_point(&meta) || !meta.file_type().is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a plain regular file"));
    }
    if let Some(limit) = max_bytes
        && meta.len() > limit
    {
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, "exceeds snapshot size limit"));
    }
    let mode = file_mode(&meta);
    let mut file = fs::File::open(path)?;
    let opened = file.metadata()?;
    if !opened.file_type().is_file() || !same_file(&meta, &opened) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "file changed before read"));
    }
    let mut bytes = Vec::new();
    match max_bytes {
        Some(limit) => {
            io::Read::by_ref(&mut file).take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > limit {
                return Err(io::Error::new(io::ErrorKind::FileTooLarge, "exceeds snapshot size limit"));
            }
        }
        None => {
            file.read_to_end(&mut bytes)?;
        }
    }
    let hash = sha256_hex(&bytes);
    Ok((bytes, hash, mode))
}

fn hash_plain_file_bounded(path: &Path, max_bytes: Option<u64>) -> Result<(String, u64, Option<u32>), io::Error> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || is_reparse_point(&meta) || !meta.file_type().is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a plain regular file"));
    }
    if let Some(limit) = max_bytes
        && meta.len() > limit
    {
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, "exceeds scan size limit"));
    }
    let mode = file_mode(&meta);
    let mut file = fs::File::open(path)?;
    let opened = file.metadata()?;
    if !opened.file_type().is_file() || !same_file(&meta, &opened) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "file changed before read"));
    }
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if let Some(limit) = max_bytes
            && total > limit
        {
            return Err(io::Error::new(io::ErrorKind::FileTooLarge, "exceeds scan size limit"));
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok((hex_of(&digest), total, mode))
}

fn hash_plain_file(path: &Path) -> Result<(String, u64, Option<u32>), io::Error> {
    hash_plain_file_bounded(path, None)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex_of(&digest)
}

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[derive(Debug)]
struct ScannedFile {
    relative: String,
    absolute: PathBuf,
    size: u64,
}

enum ScanOutcome {
    WithinLimits { files: Vec<ScannedFile>, dirs: Vec<String>, total_bytes: u64, unseen: Vec<UnseenEntry> },
    Skipped(SnapshotSkipReason),
}

/// One entry of a folder a scan meets: a plain file or folder it may read (with its relative path and metadata), or one it
/// records as unseen. `None` for what it passes over on purpose (`.git`, anything neither a file, a folder nor a link).
enum Met {
    Plain(String, fs::Metadata),
    Unseen(UnseenEntry),
}

/// Sorts out `entry` of the folder at `prefix`: symlinks and reparse points are never followed, and a name that is not UTF-8 or
/// not a safe relative path on this system cannot be restored, so they are unseen.
fn meet(entry: &fs::DirEntry, prefix: &str, exclude_git: bool) -> Option<Met> {
    let raw = entry.file_name();
    let lossy = raw.to_string_lossy();
    if exclude_git && lossy == ".git" {
        return None;
    }
    let rel = if prefix.is_empty() { lossy.into_owned() } else { format!("{prefix}/{lossy}") };
    let Ok(meta) = fs::symlink_metadata(entry.path()) else { return Some(Met::Unseen(UnseenEntry::of(rel, None))) };
    let kind = meta.file_type();
    let link = kind.is_symlink() || is_reparse_point(&meta);
    if !link && !kind.is_dir() && !kind.is_file() {
        return None;
    }
    if link || raw.to_str().is_none() || !is_safe_relative(&rel) {
        return Some(Met::Unseen(UnseenEntry::of(rel, Some(&meta))));
    }
    Some(Met::Plain(rel, meta))
}

/// Phase-1 walk over `root` (canonical, existing plain directory): never follows symlinks, excludes `.git` (dir or file)
/// when `exclude_git` is set, records what it cannot see as unseen, and checks file count (what it saw and what it could not)
/// and total byte limits before any blob is written.
fn scan_for_capture(root: &Path, limits: SnapshotLimits, exclude_git: bool) -> Result<ScanOutcome, String> {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut unseen = Vec::new();
    let mut total_bytes = 0u64;
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if prefix.is_empty() => return Err(format!("failed to read folder {}: {e}", dir.display())),
            Err(_) => {
                unseen.push(UnseenEntry::of(prefix, fs::symlink_metadata(&dir).ok().as_ref()));
                continue;
            }
        };
        let mut children: Vec<_> = entries.flatten().collect();
        children.sort_by_key(|e| e.file_name());
        for entry in children {
            let (rel, meta) = match meet(&entry, &prefix, exclude_git) {
                None => continue,
                Some(met) if files.len() + unseen.len() >= limits.max_files && !matches!(&met, Met::Plain(_, m) if m.is_dir()) => {
                    // Count at least limit + 1 to report truthfully without scanning unbounded trees forever.
                    let count = files.len() + unseen.len() + 1;
                    return Ok(ScanOutcome::Skipped(SnapshotSkipReason::TooManyFiles { count, limit: limits.max_files }));
                }
                Some(Met::Unseen(item)) => {
                    unseen.push(item);
                    continue;
                }
                Some(Met::Plain(rel, meta)) => (rel, meta),
            };
            let path = entry.path();
            if meta.file_type().is_dir() {
                dirs.push(rel.clone());
                stack.push((path, rel));
            } else {
                let size = meta.len();
                total_bytes = total_bytes.saturating_add(size);
                if total_bytes > limits.max_total_bytes {
                    return Ok(ScanOutcome::Skipped(SnapshotSkipReason::TooLarge { bytes: total_bytes, limit: limits.max_total_bytes }));
                }
                files.push(ScannedFile { relative: rel, absolute: path, size });
            }
        }
    }
    files.sort_by(|a, b| a.relative.cmp(&b.relative));
    dirs.sort();
    unseen.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ScanOutcome::WithinLimits { files, dirs, total_bytes, unseen })
}

enum ScanHashesOutcome {
    WithinLimits { entries: Vec<SnapshotFileEntry>, unseen: Vec<UnseenEntry>, empty_dirs: Vec<String> },
    Exceeded(SnapshotSkipReason),
}

/// Scans `root` for post-run or dry-run verification without copying bytes; never follows symlinks, excludes `.git` when
/// `exclude_git` is true, records what it cannot see as unseen, and enforces `limits.max_files` (what it saw and what it could
/// not) and `limits.max_total_bytes`.
fn scan_hashes_bounded(root: &Path, limits: SnapshotLimits, exclude_git: bool) -> Result<ScanHashesOutcome, String> {
    let mut empty_dirs = Vec::new();
    let mut entries = Vec::new();
    let mut unseen = Vec::new();
    let mut total_bytes = 0u64;
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let read = match fs::read_dir(&dir) {
            Ok(read) => read,
            Err(_) if prefix.is_empty() => continue,
            Err(_) => {
                unseen.push(UnseenEntry::of(prefix, fs::symlink_metadata(&dir).ok().as_ref()));
                continue;
            }
        };
        let mut children: Vec<_> = read.flatten().collect();
        if children.is_empty() && !prefix.is_empty() {
            empty_dirs.push(prefix.clone());
        }
        children.sort_by_key(|e| e.file_name());
        for entry in children {
            let (rel, meta) = match meet(&entry, &prefix, exclude_git) {
                None => continue,
                Some(met) if entries.len() + unseen.len() >= limits.max_files && !matches!(&met, Met::Plain(_, m) if m.is_dir()) => {
                    let count = entries.len() + unseen.len() + 1;
                    return Ok(ScanHashesOutcome::Exceeded(SnapshotSkipReason::TooManyFiles { count, limit: limits.max_files }));
                }
                Some(Met::Unseen(item)) => {
                    unseen.push(item);
                    continue;
                }
                Some(Met::Plain(rel, meta)) => (rel, meta),
            };
            let path = entry.path();
            if meta.file_type().is_dir() {
                stack.push((path, rel));
            } else {
                let remaining = limits.max_total_bytes.saturating_sub(total_bytes);
                match hash_plain_file_bounded(&path, Some(remaining)) {
                    Ok((sha256, size, mode)) => {
                        total_bytes = total_bytes.saturating_add(size);
                        if total_bytes > limits.max_total_bytes {
                            return Ok(ScanHashesOutcome::Exceeded(SnapshotSkipReason::TooLarge {
                                bytes: total_bytes,
                                limit: limits.max_total_bytes,
                            }));
                        }
                        entries.push(SnapshotFileEntry { path: rel, sha256, size, mode });
                    }
                    Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
                        let est = total_bytes.saturating_add(meta.len().max(1));
                        return Ok(ScanHashesOutcome::Exceeded(SnapshotSkipReason::TooLarge { bytes: est, limit: limits.max_total_bytes }));
                    }
                    // Unreadable, or swapped for something else mid-scan: unseen, so it is reported and a guard notices it.
                    Err(_) => unseen.push(UnseenEntry::of(rel, fs::symlink_metadata(&path).ok().as_ref())),
                }
            }
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    unseen.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ScanHashesOutcome::WithinLimits { entries, unseen, empty_dirs })
}

/// Computes total disk bytes currently stored under `store_root` (snapshots + `.dry-run-guards`), never following symlinks.
fn store_total_bytes(store_root: &Path) -> u64 {
    dir_size(store_root)
}

fn write_manifest_atomic(dir: &Path, manifest: &SnapshotManifest) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(manifest).map_err(|e| format!("failed to serialize manifest: {e}"))?;
    let target = dir.join("manifest.json");
    let tmp = dir.join(format!(".manifest.{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut file =
        fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| format!("failed to open temp manifest: {e}"))?;
    file.write_all(&bytes).map_err(|e| format!("failed to write temp manifest: {e}"))?;
    file.sync_all().map_err(|e| format!("failed to sync temp manifest: {e}"))?;
    drop(file);
    if let Err(e) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("failed to replace manifest: {e}"));
    }
    Ok(())
}

fn write_skipped_manifest(
    store_root: &Path,
    id: &str,
    folder: &Path,
    meta: SnapshotMeta,
    reason: SnapshotSkipReason,
) -> Result<(), String> {
    let dir = snapshot_dir_in(store_root, id)?;
    let tmp_dir = store_root.join(format!("{id}.tmp"));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("failed to create skipped snapshot staging dir: {e}"))?;
    let now = Utc::now().to_rfc3339();
    let manifest = SnapshotManifest {
        id: id.to_string(),
        folder: folder.to_string_lossy().into_owned(),
        created_at: now.clone(),
        finalized_at: Some(now),
        reverted_at: None,
        meta,
        skipped: Some(reason),
        pre_files: Vec::new(),
        pre_dirs: Vec::new(),
        post_files: None,
        changes: Vec::new(),
        pre_unseen: Vec::new(),
        post_unseen: Vec::new(),
    };
    if let Err(e) = write_manifest_atomic(&tmp_dir, &manifest) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_dir, &dir) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!("failed to commit skipped snapshot: {e}"));
    }
    Ok(())
}

/// Captures a pre-turn snapshot of non-Git `folder` into `store_root` (`<data>/bot-snapshots`).
/// Above `limits.max_files` or `limits.max_total_bytes`, records a skipped manifest with the reason and writes no blobs.
pub fn capture(store_root: &Path, folder: &Path, limits: SnapshotLimits, meta: SnapshotMeta) -> Result<CaptureOutcome, String> {
    let folder_meta = fs::symlink_metadata(folder).map_err(|e| format!("target folder unreadable: {e}"))?;
    if folder_meta.file_type().is_symlink() || is_reparse_point(&folder_meta) || !folder_meta.file_type().is_dir() {
        return Err("target folder must be a plain directory".into());
    }
    let real_folder = fs::canonicalize(folder).map_err(|e| format!("failed to resolve target folder: {e}"))?;
    fs::create_dir_all(store_root).map_err(|e| format!("failed to create snapshot store: {e}"))?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let final_dir = snapshot_dir_in(store_root, &id)?;

    let (scanned_files, scanned_dirs, estimated_bytes, mut unseen) = match scan_for_capture(&real_folder, limits, true)? {
        ScanOutcome::Skipped(reason) => {
            write_skipped_manifest(store_root, &id, &real_folder, meta, reason.clone())?;
            return Ok(CaptureOutcome::Skipped { id, reason });
        }
        ScanOutcome::WithinLimits { files, dirs, total_bytes, unseen } => (files, dirs, total_bytes, unseen),
    };

    // Enforce the overall store cap at capture time so unbounded snapshots never fill disk.
    if limits.max_store_bytes > 0 {
        let used = store_total_bytes(store_root);
        if used.saturating_add(estimated_bytes) > limits.max_store_bytes {
            let reason = SnapshotSkipReason::StoreFull { used, limit: limits.max_store_bytes };
            write_skipped_manifest(store_root, &id, &real_folder, meta, reason.clone())?;
            return Ok(CaptureOutcome::Skipped { id, reason });
        }
    }

    let tmp_dir = store_root.join(format!("{id}.tmp"));
    let blobs_dir = tmp_dir.join("blobs");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&blobs_dir).map_err(|e| format!("failed to create snapshot blobs dir: {e}"))?;

    let mut pre_files = Vec::with_capacity(scanned_files.len());
    let mut written_blobs: HashSet<String> = HashSet::new();
    let mut copied_bytes = 0u64;

    for item in scanned_files {
        let remaining = limits.max_total_bytes.saturating_sub(copied_bytes);
        let (bytes, sha256, mode) = match read_plain_file_bounded(&item.absolute, Some(remaining)) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
                let _ = fs::remove_dir_all(&tmp_dir);
                let reason =
                    SnapshotSkipReason::TooLarge { bytes: copied_bytes.saturating_add(item.size.max(1)), limit: limits.max_total_bytes };
                write_skipped_manifest(store_root, &id, &real_folder, meta, reason.clone())?;
                return Ok(CaptureOutcome::Skipped { id, reason });
            }
            // A file removed or turned into a symlink mid-scan is skipped rather than following a symlink.
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidInput) => continue,
            // One the app may not read (a locked or protected file) leaves the others their snapshot and is listed as not covered.
            Err(_) => {
                unseen.push(UnseenEntry::of(item.relative, fs::symlink_metadata(&item.absolute).ok().as_ref()));
                continue;
            }
        };
        let actual_len = bytes.len() as u64;
        copied_bytes = copied_bytes.saturating_add(actual_len);
        if copied_bytes > limits.max_total_bytes {
            let _ = fs::remove_dir_all(&tmp_dir);
            let reason = SnapshotSkipReason::TooLarge { bytes: copied_bytes, limit: limits.max_total_bytes };
            write_skipped_manifest(store_root, &id, &real_folder, meta, reason.clone())?;
            return Ok(CaptureOutcome::Skipped { id, reason });
        }
        if !written_blobs.contains(&sha256) {
            let blob_path = blobs_dir.join(&sha256);
            if let Err(e) = fs::write(&blob_path, &bytes) {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err(format!("failed to write snapshot blob: {e}"));
            }
            written_blobs.insert(sha256.clone());
        }
        pre_files.push(SnapshotFileEntry { path: item.relative, sha256, size: actual_len, mode });
    }

    let file_count = pre_files.len();
    unseen.sort_by(|a, b| a.path.cmp(&b.path));
    let manifest = SnapshotManifest {
        id: id.clone(),
        folder: real_folder.to_string_lossy().into_owned(),
        created_at: Utc::now().to_rfc3339(),
        finalized_at: None,
        reverted_at: None,
        meta,
        skipped: None,
        pre_files,
        pre_dirs: scanned_dirs,
        post_files: None,
        changes: Vec::new(),
        pre_unseen: unseen,
        post_unseen: Vec::new(),
    };
    if let Err(e) = write_manifest_atomic(&tmp_dir, &manifest) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_dir, &final_dir) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!("failed to commit snapshot: {e}"));
    }
    Ok(CaptureOutcome::Captured { id, file_count, total_bytes: copied_bytes })
}

fn snapshot_changes(manifest: &SnapshotManifest, post: &[SnapshotFileEntry], empty_dirs: &[String]) -> Vec<SnapshotFileChange> {
    let mut changes = diff_entries(&manifest.pre_files, post);
    let mut before = HashMap::new();
    for dir in &manifest.pre_dirs {
        before.entry(dir.to_lowercase()).and_modify(|old| *old = None).or_insert(Some(dir));
    }
    let occupied: HashSet<_> = manifest
        .pre_files
        .iter()
        .map(|f| &f.path)
        .chain(&manifest.pre_dirs)
        .chain(manifest.pre_unseen.iter().map(|f| &f.path))
        .filter_map(|p| p.rsplit_once('/').map(|(parent, _)| parent))
        .collect();
    let current: HashSet<_> = empty_dirs.iter().collect();
    for dir in empty_dirs {
        if let Some(Some(old)) = before.get(&dir.to_lowercase())
            && *old != dir
            && !current.contains(old)
            && !occupied.contains(old.as_str())
        {
            changes.push(SnapshotFileChange { path: dir.clone(), status: "R".into(), old_path: Some((*old).clone()) });
        }
    }
    changes
}

/// Computes the diff between `pre` and `post` file sets:
/// - `M`: present in both with different content hash or unix permission mode.
/// - `R`: removed from `old_path` and created at `path` with the exact same content hash (1-to-1 match, sorted deterministically).
/// - `A`: created during the turn (not paired as a rename).
/// - `D`: deleted during the turn (not paired as a rename).
pub fn diff_entries(pre: &[SnapshotFileEntry], post: &[SnapshotFileEntry]) -> Vec<SnapshotFileChange> {
    let pre_map: BTreeMap<&str, &SnapshotFileEntry> = pre.iter().map(|e| (e.path.as_str(), e)).collect();
    let post_map: BTreeMap<&str, &SnapshotFileEntry> = post.iter().map(|e| (e.path.as_str(), e)).collect();

    let mut modified = Vec::new();
    let mut removed: Vec<&SnapshotFileEntry> = Vec::new();
    let mut added: Vec<&SnapshotFileEntry> = Vec::new();

    for (path, before) in &pre_map {
        match post_map.get(path) {
            Some(after) => {
                if before.sha256 != after.sha256 || before.mode != after.mode {
                    modified.push(SnapshotFileChange { path: (*path).to_string(), status: "M".into(), old_path: None });
                }
            }
            None => removed.push(before),
        }
    }
    for (path, after) in &post_map {
        if !pre_map.contains_key(path) {
            added.push(after);
        }
    }

    let mut matched_removed = HashSet::new();
    let mut matched_added = HashSet::new();
    let mut changes = modified;
    let unique_empty = removed.iter().filter(|e| e.size == 0).count() == 1 && added.iter().filter(|e| e.size == 0).count() == 1;

    // Reserve case-only paths before matching basenames, then generic moves. Index
    // each pass so a directory full of identical files stays linear after sorting.
    for pass in 0..3 {
        let name = |path: &str| match pass {
            0 => path.to_lowercase(),
            1 => path.rsplit('/').next().unwrap_or_default().to_lowercase(),
            _ => String::new(),
        };
        let mut candidates = HashMap::new();
        for (idx, entry) in removed.iter().enumerate().rev() {
            if !matched_removed.contains(&idx) {
                candidates.entry((entry.sha256.as_str(), name(&entry.path))).or_insert_with(Vec::new).push(idx);
            }
        }
        for (add_idx, after) in added.iter().enumerate() {
            if matched_added.contains(&add_idx) || (pass != 0 && after.size == 0 && !unique_empty) {
                continue;
            }
            let Some(rem_idx) = candidates.get_mut(&(after.sha256.as_str(), name(&after.path))).and_then(Vec::pop) else { continue };
            matched_removed.insert(rem_idx);
            matched_added.insert(add_idx);
            changes.push(SnapshotFileChange {
                path: after.path.clone(),
                status: "R".into(),
                old_path: Some(removed[rem_idx].path.clone()),
            });
        }
    }
    for (idx, before) in removed.iter().enumerate() {
        if !matched_removed.contains(&idx) {
            changes.push(SnapshotFileChange { path: before.path.clone(), status: "D".into(), old_path: None });
        }
    }
    for (idx, after) in added.iter().enumerate() {
        if !matched_added.contains(&idx) {
            changes.push(SnapshotFileChange { path: after.path.clone(), status: "A".into(), old_path: None });
        }
    }
    changes.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.status.cmp(&b.status)));
    changes
}

/// Loads a snapshot manifest from `store_root`, enforcing path containment inside `store_root`.
pub fn load_manifest(store_root: &Path, id: &str) -> Result<SnapshotManifest, String> {
    let dir = snapshot_dir_in(store_root, id)?;
    let path = dir.join("manifest.json");
    let bytes = fs::read(&path).map_err(|e| format!("snapshot manifest unreadable: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("snapshot manifest corrupt: {e}"))
}

/// Scans the target folder after the bot turn finishes (bounded by [`SnapshotLimits::default`]), records post-run hashes and
/// diff in `manifest.json`, and returns the compact summary for the result card.
pub fn finalize(store_root: &Path, id: &str) -> Result<FolderSnapshotSummary, String> {
    finalize_with_limits(store_root, id, SnapshotLimits::default())
}

/// [`finalize`] with explicit scan limits (used by tests and Dry Run guards).
pub fn finalize_with_limits(store_root: &Path, id: &str, limits: SnapshotLimits) -> Result<FolderSnapshotSummary, String> {
    let dir = snapshot_dir_in(store_root, id)?;
    let mut manifest = load_manifest(store_root, id)?;
    if manifest.skipped.is_some() {
        return Ok(manifest.summary());
    }
    let folder = Path::new(&manifest.folder);
    match scan_hashes_bounded(folder, limits, true)? {
        ScanHashesOutcome::Exceeded(reason) => {
            manifest.skipped = Some(reason);
            manifest.post_files = None;
            manifest.post_unseen.clear();
            manifest.changes.clear();
            manifest.finalized_at = Some(Utc::now().to_rfc3339());
            write_manifest_atomic(&dir, &manifest)?;
            Ok(manifest.summary())
        }
        ScanHashesOutcome::WithinLimits { entries: post, unseen, empty_dirs } => {
            let changes = snapshot_changes(&manifest, &post, &empty_dirs);
            manifest.post_files = Some(post);
            manifest.post_unseen = unseen;
            manifest.changes = changes;
            manifest.finalized_at = Some(Utc::now().to_rfc3339());
            write_manifest_atomic(&dir, &manifest)?;
            Ok(manifest.summary())
        }
    }
}

/// Resolves a relative path inside `real_root`, verifying no component escapes `real_root` and no existing component along the
/// path (including the leaf, if it exists) is a symlink or Windows reparse point.
fn safe_target_path(real_root: &Path, relative: &str) -> Result<PathBuf, String> {
    if !is_safe_relative(relative) {
        return Err(format!("unsafe path refused: {relative}"));
    }
    let mut cur = real_root.to_path_buf();
    for part in relative.split('/') {
        cur.push(part);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || is_reparse_point(&meta) {
                    return Err(format!("symlink path refused: {relative}"));
                }
                let resolved = workspace_files::real_path(&cur).ok_or_else(|| format!("unresolvable path: {relative}"))?;
                if !workspace_files::contains(&resolved, real_root) {
                    return Err(format!("path escapes target folder: {relative}"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let planned = workspace_files::full_path(&cur).ok_or_else(|| format!("invalid path: {relative}"))?;
                if !workspace_files::contains(&planned, real_root) {
                    return Err(format!("path escapes target folder: {relative}"));
                }
            }
            Err(e) => return Err(format!("cannot inspect {relative}: {e}")),
        }
    }
    Ok(cur)
}

/// Safely ensures every parent directory of `relative` exists as a plain directory inside `real_root` (never traversing symlinks).
fn ensure_plain_parents(real_root: &Path, relative: &str) -> Result<PathBuf, String> {
    let target = safe_target_path(real_root, relative)?;
    let parts: Vec<&str> = relative.split('/').collect();
    let mut cur = real_root.to_path_buf();
    for part in &parts[..parts.len().saturating_sub(1)] {
        cur.push(part);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || is_reparse_point(&meta) || !meta.file_type().is_dir() {
                    return Err(format!("parent is not a plain directory: {relative}"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&cur).map_err(|err| format!("failed to create directory {}: {err}", cur.display()))?;
            }
            Err(e) => return Err(format!("cannot inspect parent of {relative}: {e}")),
        }
        let resolved = workspace_files::real_path(&cur).ok_or_else(|| format!("parent path invalid: {relative}"))?;
        if !workspace_files::contains(&resolved, real_root) {
            return Err(format!("parent escapes target folder: {relative}"));
        }
    }
    Ok(target)
}

fn read_blob(snapshot_dir: &Path, sha256: &str) -> Result<Vec<u8>, String> {
    if !is_valid_sha256(sha256) {
        return Err("invalid blob hash".into());
    }
    let blobs = snapshot_dir.join("blobs");
    let blob = blobs.join(sha256);
    let real_blobs = workspace_files::real_path(&blobs).ok_or_else(|| "snapshot blobs dir missing".to_string())?;
    let real_blob = workspace_files::real_path(&blob).ok_or_else(|| "snapshot blob missing".to_string())?;
    if !workspace_files::contains(&real_blob, &real_blobs) {
        return Err("blob path escapes snapshot store".into());
    }
    let meta = fs::symlink_metadata(&real_blob).map_err(|e| format!("blob unreadable: {e}"))?;
    if meta.file_type().is_symlink() || is_reparse_point(&meta) || !meta.file_type().is_file() {
        return Err("blob is not a regular file".into());
    }
    fs::read(&real_blob).map_err(|e| format!("failed to read snapshot blob: {e}"))
}

/// Portable non-replacing rename fallback: atomically hard-link `to` (fails with `AlreadyExists` if present) then remove
/// `from`; falls back to exclusive `create_new` copy + remove if hard links are unsupported across devices/filesystems.
fn rename_no_replace_link_fallback(from: &Path, to: &Path) -> io::Result<()> {
    match fs::hard_link(from, to) {
        Ok(()) => {
            if let Err(e) = fs::remove_file(from) {
                let _ = fs::remove_file(to);
                return Err(e);
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        Err(_) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "destination already exists"));
            }
            let bytes = fs::read(from)?;
            let mut dest = fs::OpenOptions::new().write(true).create_new(true).open(to)?;
            dest.write_all(&bytes)?;
            dest.sync_all()?;
            drop(dest);
            fs::remove_file(from)?;
            Ok(())
        }
    }
}

/// Atomically renames `from` to `to` WITHOUT replacing an existing file at `to`.
/// Returns `io::ErrorKind::AlreadyExists` if `to` already exists (race-safe conflict detection).
/// On macOS volumes without `RENAME_EXCL` support (SMB, exFAT, FAT), falls back to [`rename_no_replace_link_fallback`].
#[cfg(target_os = "macos")]
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;
    let from_c =
        CString::new(from.as_os_str().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in source path"))?;
    let to_c =
        CString::new(to.as_os_str().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in destination path"))?;
    // SAFETY: both pointers are valid NUL-terminated C strings live for the duration of the syscall.
    let rc = unsafe { libc::renamex_np(from_c.as_ptr(), to_c.as_ptr(), libc::RENAME_EXCL) };
    if rc == 0 {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::EEXIST) => Err(io::Error::new(io::ErrorKind::AlreadyExists, "destination already exists")),
        // Volumes without `RENAME_EXCL` (SMB, exFAT, FAT) return ENOTSUP / EINVAL / EOPNOTSUPP.
        Some(code) if code == libc::ENOTSUP || code == libc::EINVAL || code == libc::EOPNOTSUPP => {
            rename_no_replace_link_fallback(from, to)
        }
        _ => Err(err),
    }
}

/// Non-replacing rename on non-macOS platforms.
#[cfg(not(target_os = "macos"))]
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    rename_no_replace_link_fallback(from, to)
}

/// Stages `bytes` and `mode` into a fresh sibling temp file (synced to disk) before touching `target`. Its name does not carry
/// `target`'s, so a name near the file system's limit (255 bytes) still has room for it; the same folder keeps the final rename
/// atomic. Every staged name still ends in `.mighty-restore.tmp`.
fn stage_temp_file(target: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<PathBuf> {
    let tmp = target.with_file_name(format!(".{}.mighty-restore.tmp", uuid::Uuid::new_v4().simple()));
    let res = (|| -> io::Result<()> {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        apply_mode(&tmp, mode)
    })();
    if let Err(e) = res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(tmp)
}

/// Writes `bytes` to `target` without ever overwriting an existing file (`AlreadyExists` if another writer raced into `target`).
fn write_file_exclusive(target: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
    let tmp = stage_temp_file(target, bytes, mode)?;
    let move_res = rename_no_replace(&tmp, target).and_then(|()| apply_mode(target, mode));
    if move_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    move_res
}

/// Restores a modified (`"M"`) file without ever leaving `target` missing from the folder:
/// 1. Stages & syncs the restored bytes into a sibling temp file FIRST (if staging fails, `target` is untouched).
/// 2. Moves current `target` to the OS Trash only once the restored bytes are ready on the same volume.
/// 3. Moves the staged temp file into `target` via `rename_no_replace` (conflict if another file raced into place;
///    if `rename_no_replace` hits a non-conflict error while `target` is absent, falls back to `fs::rename` so the file is
///    never left missing).
///
/// `current` is the file the Trash takes: `target` itself, or the bot's file under another case of its name (see [`case_twins`]).
fn restore_modified_via_trash(target: &Path, current: &Path, bytes: &[u8], mode: Option<u32>, trash: &dyn FileTrash) -> io::Result<()> {
    let tmp = stage_temp_file(target, bytes, mode)?;
    if let Err(e) = trash.trash(current) {
        let _ = fs::remove_file(&tmp);
        return Err(io::Error::other(e.to_string()));
    }
    match rename_no_replace(&tmp, target) {
        Ok(()) => apply_mode(target, mode),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
        Err(first_err) => {
            // Only if `target` is still absent, fall back to plain rename so the file is never left missing from disk.
            if fs::symlink_metadata(target).is_err() && fs::rename(&tmp, target).is_ok() {
                return apply_mode(target, mode);
            }
            let _ = fs::remove_file(&tmp);
            Err(first_err)
        }
    }
}

/// Whether every step of `relative` is an entry of exactly that name, not another case of it that a case-insensitive file system
/// (APFS, NTFS) resolves it to.
fn named_exactly(real_root: &Path, relative: &str) -> bool {
    let mut dir = real_root.to_path_buf();
    for part in relative.split('/') {
        let Ok(read) = fs::read_dir(&dir) else { return false };
        if !read.flatten().any(|e| e.file_name() == std::ffi::OsStr::new(part)) {
            return false;
        }
        dir.push(part);
    }
    true
}

/// The deleted (`"D"`) paths that are the same file as a created (`"A"`) one under another case of the name: a case-only rename
/// (`Notes.md` to `notes.md`) with an edit, on a case-insensitive file system. The `"D"` name then opens the bot's file, so the
/// pair is restored together (the original back under its own name, the bot's file to the Trash). Found on disk, not assumed: on
/// a case-sensitive file system the `"D"` name is simply absent and there are none.
fn case_twins<'a>(real_root: &Path, changes: &'a [SnapshotFileChange]) -> HashMap<&'a str, &'a str> {
    let created: Vec<&str> = changes.iter().filter(|c| c.status == "A").map(|c| c.path.as_str()).collect();
    let mut twins = HashMap::new();
    for deleted in changes.iter().filter(|c| c.status == "D").map(|c| c.path.as_str()) {
        let Ok(at) = safe_target_path(real_root, deleted) else { continue };
        let Ok(meta) = fs::symlink_metadata(&at) else { continue };
        if named_exactly(real_root, deleted) {
            continue;
        }
        let lower = deleted.to_lowercase();
        let twin = created.iter().copied().find(|path| {
            path.to_lowercase() == lower
                && named_exactly(real_root, path)
                && safe_target_path(real_root, path).ok().and_then(|p| fs::symlink_metadata(p).ok()).is_some_and(|m| same_file(&meta, &m))
        });
        if let Some(twin) = twin {
            twins.insert(deleted, twin);
        }
    }
    twins
}

/// Which name a case-only rename's one file is listed under now (see [`case_only_rename`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaseRename {
    /// Under the bot's name: to be renamed back.
    Bot,
    /// Under its own name again.
    Back,
}

/// Walk the spelling of each component separately. Another file from the same
/// snapshot may already have restored one or more shared parent directories.
fn case_components(root: &Path, old: &str, new: &str) -> Option<Vec<(PathBuf, PathBuf)>> {
    if old == new || old.to_lowercase() != new.to_lowercase() {
        return None;
    }
    let mut dir = root.to_owned();
    let mut changes = Vec::new();
    for (before, after) in old.split('/').zip(new.split('/')) {
        if before != after {
            let from = dir.join(after);
            let to = dir.join(before);
            let a = fs::symlink_metadata(&from).ok()?;
            let b = fs::symlink_metadata(&to).ok()?;
            if !same_file(&a, &b) || a.is_symlink() || b.is_symlink() || is_reparse_point(&a) || is_reparse_point(&b) {
                return None;
            }
            match (named_exactly(&dir, before), named_exactly(&dir, after)) {
                (false, true) => changes.push((from, to)),
                (true, false) => (),
                _ => return None,
            }
        }
        dir.push(before);
    }
    Some(changes)
}

fn case_only_rename(real_root: &Path, old_rel: &str, new_rel: &str, old_abs: &Path, new_abs: &Path) -> Option<CaseRename> {
    if !same_file(&fs::symlink_metadata(old_abs).ok()?, &fs::symlink_metadata(new_abs).ok()?) {
        return None;
    }
    Some(if case_components(real_root, old_rel, new_rel)?.is_empty() { CaseRename::Back } else { CaseRename::Bot })
}

// A directory cannot use the file hard-link fallback.
#[cfg(target_os = "macos")]
fn rename_empty_dir(from: &Path, to: &Path) -> io::Result<()> {
    rename_no_replace(from, to)
}

#[cfg(not(target_os = "macos"))]
fn rename_empty_dir(from: &Path, to: &Path) -> io::Result<()> {
    if to.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

fn restore_case(root: &Path, old: &str, new: &str) -> io::Result<()> {
    let changes = case_components(root, old, new).ok_or_else(|| io::Error::other("path spelling changed during restore"))?;
    for (from, to) in changes {
        if from.symlink_metadata()?.is_dir() {
            fs::rename(from, to)?;
        } else {
            rename_case_back(&from, &to)?;
        }
    }
    Ok(())
}

/// Renames the file listed as `from` back to `to`, another case of the same name, through a temporary name beside it: a
/// case-insensitive file system takes the two names as one, so a non-replacing rename straight to `to` would see it as taken.
/// On a failed second step the file goes back to `from`.
fn rename_case_back(from: &Path, to: &Path) -> io::Result<()> {
    let tmp = from.with_file_name(format!(".{}.mighty-restore.tmp", uuid::Uuid::new_v4().simple()));
    rename_no_replace(from, &tmp)?;
    rename_no_replace(&tmp, to).inspect_err(|_| {
        let _ = fs::rename(&tmp, from);
    })
}

fn current_state(path: &Path) -> Result<Option<(String, Option<u32>)>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot inspect {}: {e}", path.display())),
        Ok(meta) => {
            if meta.file_type().is_symlink() || is_reparse_point(&meta) || !meta.file_type().is_file() {
                return Err("target is not a plain regular file".into());
            }
            let (hash, _, mode) = hash_plain_file(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
            Ok(Some((hash, mode)))
        }
    }
}

fn entry_matches(state: &(String, Option<u32>), entry: &SnapshotFileEntry) -> bool {
    state.0 == entry.sha256 && state.1 == entry.mode
}

/// Removes empty directories created after `pre_dirs`, bottom-up, never following symlinks and never leaving `real_root`.
fn cleanup_empty_created_dirs(real_root: &Path, pre_dirs: &[String], touched_paths: &[String]) {
    let pre_set: HashSet<&str> = pre_dirs.iter().map(String::as_str).collect();
    let mut candidate_dirs: HashSet<String> = HashSet::new();
    for rel in touched_paths {
        let mut parts: Vec<&str> = rel.split('/').collect();
        while parts.len() > 1 {
            parts.pop();
            let dir_rel = parts.join("/");
            if !dir_rel.is_empty() && !pre_set.contains(dir_rel.as_str()) {
                candidate_dirs.insert(dir_rel);
            }
        }
    }
    let mut sorted: Vec<String> = candidate_dirs.into_iter().collect();
    // Deepest paths first so nested empty folders collapse cleanly.
    sorted.sort_by(|a, b| b.matches('/').count().cmp(&a.matches('/').count()).then_with(|| b.cmp(a)));
    for dir_rel in sorted {
        let Ok(abs) = safe_target_path(real_root, &dir_rel) else { continue };
        let Ok(meta) = fs::symlink_metadata(&abs) else { continue };
        if meta.file_type().is_dir() && !meta.file_type().is_symlink() && !is_reparse_point(&meta) {
            let _ = fs::remove_dir(&abs);
        }
    }
}

/// Restores `deleted` (at `target`) whose name now opens the bot's file `twin` (see [`case_twins`]): the bot's file goes to the
/// Trash and the original comes back under its own name, unless the file changed after the run (then both are left as they are).
#[allow(clippy::too_many_arguments)]
fn restore_case_twin(
    snapshot_dir: &Path,
    real_root: &Path,
    deleted: &str,
    target: &Path,
    twin: &str,
    pre: &SnapshotFileEntry,
    post: Option<&SnapshotFileEntry>,
    trash: &dyn FileTrash,
    report: &mut RestoreReport,
) {
    let current = match safe_target_path(real_root, twin) {
        Ok(p) => p,
        Err(msg) => return report.refused.push(RestoreIssue { path: twin.to_string(), message: msg }),
    };
    match current_state(&current) {
        Err(msg) => report.refused.push(RestoreIssue { path: twin.to_string(), message: msg }),
        Ok(None) => report.conflicts.push(RestoreConflict { path: twin.to_string(), reason: ConflictReason::DeletedAfterRun }),
        Ok(Some(now)) if !post.is_some_and(|post| entry_matches(&now, post)) => {
            report.conflicts.push(RestoreConflict { path: twin.to_string(), reason: ConflictReason::ModifiedAfterRun });
        }
        Ok(Some(_)) => match read_blob(snapshot_dir, &pre.sha256) {
            Ok(bytes) => {
                // The replacement below restores the file name itself, but its parents
                // may also have changed case. Other siblings may have fixed them already.
                if let (Some((before, _)), Some((after, _))) = (deleted.rsplit_once('/'), twin.rsplit_once('/'))
                    && before != after
                    && let Err(e) = restore_case(real_root, before, after)
                {
                    return report.errors.push(RestoreIssue { path: deleted.to_string(), message: e.to_string() });
                }
                match restore_modified_via_trash(target, &current, &bytes, pre.mode, trash) {
                    Ok(()) => {
                        report.restored.push(deleted.to_string());
                        report.trashed.push(twin.to_string());
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        report.conflicts.push(RestoreConflict { path: deleted.to_string(), reason: ConflictReason::CreatedAfterRun });
                    }
                    Err(e) => report.errors.push(RestoreIssue { path: deleted.to_string(), message: e.to_string() }),
                }
            }
            Err(msg) => report.errors.push(RestoreIssue { path: deleted.to_string(), message: msg }),
        },
    }
}

/// Restores the non-Git folder to the state captured in snapshot `id`.
/// - Modified and deleted files are restored with original bytes and Unix permissions.
/// - Moved/renamed files are moved back to their original path with original permissions.
/// - Created files are moved to the OS Trash through `trash`, never permanently deleted.
/// - Files modified/created/deleted by the user after the run are reported as conflicts and left untouched.
pub fn restore(store_root: &Path, id: &str, trash: &dyn FileTrash) -> Result<RestoreReport, String> {
    let snapshot_dir = snapshot_dir_in(store_root, id)?;
    let mut manifest = load_manifest(store_root, id)?;
    if manifest.skipped.is_some() {
        return Err("cannot restore a skipped snapshot".into());
    }
    let target_root = Path::new(&manifest.folder);
    let root_meta = fs::symlink_metadata(target_root).map_err(|e| format!("target folder missing: {e}"))?;
    if root_meta.file_type().is_symlink() || is_reparse_point(&root_meta) || !root_meta.file_type().is_dir() {
        return Err("target folder is not a plain directory".into());
    }
    let real_root = fs::canonicalize(target_root).map_err(|e| format!("target folder unresolvable: {e}"))?;

    // If finalize was never called yet, compute post_files and changes from disk right now (bounded).
    if manifest.post_files.is_none() {
        match scan_hashes_bounded(&real_root, SnapshotLimits::default(), true)? {
            ScanHashesOutcome::Exceeded(_) => return Err("folder exceeds snapshot limits".into()),
            ScanHashesOutcome::WithinLimits { entries: post, unseen, empty_dirs } => {
                manifest.changes = snapshot_changes(&manifest, &post, &empty_dirs);
                manifest.post_files = Some(post);
                manifest.post_unseen = unseen;
            }
        }
    }

    let pre_map: HashMap<&str, &SnapshotFileEntry> = manifest.pre_files.iter().map(|e| (e.path.as_str(), e)).collect();
    let post_map: HashMap<&str, &SnapshotFileEntry> =
        manifest.post_files.as_deref().unwrap_or_default().iter().map(|e| (e.path.as_str(), e)).collect();

    let mut report = RestoreReport { snapshot_id: id.to_string(), ..RestoreReport::default() };
    let mut removed_paths = Vec::new();
    let twins = case_twins(&real_root, &manifest.changes);

    for change in &manifest.changes {
        match change.status.as_str() {
            "M" => {
                let Some(pre) = pre_map.get(change.path.as_str()) else { continue };
                let Some(post) = post_map.get(change.path.as_str()) else { continue };
                let target = match safe_target_path(&real_root, &change.path) {
                    Ok(p) => p,
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: msg });
                        continue;
                    }
                };
                match current_state(&target) {
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: msg });
                    }
                    Ok(None) => {
                        report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::DeletedAfterRun });
                    }
                    Ok(Some(now)) if entry_matches(&now, pre) => {
                        report.skipped_unchanged.push(change.path.clone());
                    }
                    Ok(Some(now)) if !entry_matches(&now, post) => {
                        report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::ModifiedAfterRun });
                    }
                    Ok(Some(_)) => match read_blob(&snapshot_dir, &pre.sha256) {
                        Ok(bytes) => match restore_modified_via_trash(&target, &target, &bytes, pre.mode, trash) {
                            Ok(()) => report.restored.push(change.path.clone()),
                            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                                report
                                    .conflicts
                                    .push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::CreatedAfterRun });
                            }
                            Err(e) => report.errors.push(RestoreIssue { path: change.path.clone(), message: e.to_string() }),
                        },
                        Err(msg) => report.errors.push(RestoreIssue { path: change.path.clone(), message: msg }),
                    },
                }
            }
            "A" => {
                // The bot's file of a case-only rename: its "D" twin restores it.
                if twins.values().any(|twin| *twin == change.path) {
                    continue;
                }
                let Some(post) = post_map.get(change.path.as_str()) else { continue };
                let target = match safe_target_path(&real_root, &change.path) {
                    Ok(p) => p,
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: msg });
                        continue;
                    }
                };
                match current_state(&target) {
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: msg });
                    }
                    Ok(None) => {
                        report.skipped_unchanged.push(change.path.clone());
                    }
                    // A case-insensitive file system opened another spelling of the name: the bot's file is already gone (an
                    // earlier restore put the original back), and what answers is the original. Leave it alone.
                    Ok(Some(_)) if !named_exactly(&real_root, &change.path) => {
                        report.skipped_unchanged.push(change.path.clone());
                    }
                    Ok(Some(now)) if !entry_matches(&now, post) => {
                        report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::ModifiedAfterRun });
                    }
                    Ok(Some(_)) => match trash.trash(&target) {
                        Ok(()) => {
                            report.trashed.push(change.path.clone());
                            removed_paths.push(change.path.clone());
                        }
                        Err(e) => report.errors.push(RestoreIssue { path: change.path.clone(), message: e.to_string() }),
                    },
                }
            }
            "D" => {
                let Some(pre) = pre_map.get(change.path.as_str()) else { continue };
                let target = match safe_target_path(&real_root, &change.path) {
                    Ok(p) => p,
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: msg });
                        continue;
                    }
                };
                if let Some(&twin) = twins.get(change.path.as_str()) {
                    restore_case_twin(
                        &snapshot_dir,
                        &real_root,
                        &change.path,
                        &target,
                        twin,
                        pre,
                        post_map.get(twin).copied(),
                        trash,
                        &mut report,
                    );
                    continue;
                }
                match current_state(&target) {
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: msg });
                    }
                    Ok(Some(now)) if entry_matches(&now, pre) => {
                        report.skipped_unchanged.push(change.path.clone());
                    }
                    Ok(Some(_)) => {
                        report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::CreatedAfterRun });
                    }
                    Ok(None) => match ensure_plain_parents(&real_root, &change.path) {
                        Err(msg) => report.refused.push(RestoreIssue { path: change.path.clone(), message: msg }),
                        Ok(abs) => match read_blob(&snapshot_dir, &pre.sha256) {
                            Ok(bytes) => match write_file_exclusive(&abs, &bytes, pre.mode) {
                                Ok(()) => report.restored.push(change.path.clone()),
                                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                                    report
                                        .conflicts
                                        .push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::CreatedAfterRun });
                                }
                                Err(e) => report.errors.push(RestoreIssue { path: change.path.clone(), message: e.to_string() }),
                            },
                            Err(msg) => report.errors.push(RestoreIssue { path: change.path.clone(), message: msg }),
                        },
                    },
                }
            }
            "R" => {
                let Some(old_rel) = change.old_path.as_deref() else { continue };
                if !pre_map.contains_key(old_rel)
                    && manifest.pre_dirs.iter().any(|d| d == old_rel)
                    && old_rel.to_lowercase() == change.path.to_lowercase()
                    && old_rel != change.path
                {
                    let Ok(from) = safe_target_path(&real_root, &change.path) else {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: "invalid directory".into() });
                        continue;
                    };
                    let Ok(to) = safe_target_path(&real_root, old_rel) else { continue };
                    let empty = |p: &Path| {
                        p.symlink_metadata().is_ok_and(|m| m.is_dir() && !is_reparse_point(&m))
                            && p.read_dir().is_ok_and(|mut items| items.next().is_none())
                    };
                    if empty(&to)
                        && (!from.exists() || case_only_rename(&real_root, old_rel, &change.path, &to, &from) == Some(CaseRename::Back))
                    {
                        report.skipped_unchanged.push(old_rel.into());
                    } else if !empty(&from) {
                        report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::ModifiedAfterRun });
                    } else {
                        let result = if !to.exists() && from.parent() == to.parent() {
                            rename_empty_dir(&from, &to)
                        } else {
                            restore_case(&real_root, old_rel, &change.path)
                        };
                        match result {
                            Ok(()) => report.moved_back.push(format!("{old_rel} ← {}", change.path)),
                            Err(e) => report.errors.push(RestoreIssue { path: change.path.clone(), message: e.to_string() }),
                        }
                    }
                    continue;
                }
                let Some(pre) = pre_map.get(old_rel) else { continue };
                let Some(post) = post_map.get(change.path.as_str()) else { continue };
                let old_abs = match safe_target_path(&real_root, old_rel) {
                    Ok(p) => p,
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: old_rel.to_string(), message: msg });
                        continue;
                    }
                };
                let new_abs = match safe_target_path(&real_root, &change.path) {
                    Ok(p) => p,
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: msg });
                        continue;
                    }
                };
                let old_now = match current_state(&old_abs) {
                    Ok(s) => s,
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: old_rel.to_string(), message: msg });
                        continue;
                    }
                };
                let new_now = match current_state(&new_abs) {
                    Ok(s) => s,
                    Err(msg) => {
                        report.refused.push(RestoreIssue { path: change.path.clone(), message: msg });
                        continue;
                    }
                };
                // Already moved back?
                if old_now.as_ref().is_some_and(|s| entry_matches(s, pre)) && new_now.is_none() {
                    report.skipped_unchanged.push(old_rel.to_string());
                    continue;
                }
                // A case-only rename (`Notes.md` to `notes.md`) on a case-insensitive file system: both names open the one file.
                if let Some(case) = case_only_rename(&real_root, old_rel, &change.path, &old_abs, &new_abs) {
                    match (case, new_now) {
                        (CaseRename::Back, Some(now)) if entry_matches(&now, pre) => report.skipped_unchanged.push(old_rel.to_string()),
                        (CaseRename::Back, _) => {
                            report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::ModifiedAfterRun })
                        }
                        (CaseRename::Bot, Some(now)) if entry_matches(&now, post) => {
                            match restore_case(&real_root, old_rel, &change.path) {
                                Ok(()) => {
                                    let _ = apply_mode(&old_abs, pre.mode);
                                    report.moved_back.push(format!("{old_rel} ← {}", change.path));
                                }
                                Err(e) => report.errors.push(RestoreIssue { path: change.path.clone(), message: e.to_string() }),
                            }
                        }
                        (CaseRename::Bot, _) => {
                            report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::ModifiedAfterRun });
                        }
                    }
                    continue;
                }
                if old_now.is_some() {
                    report.conflicts.push(RestoreConflict { path: old_rel.to_string(), reason: ConflictReason::CreatedAfterRun });
                    continue;
                }
                match new_now {
                    None => {
                        report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::DeletedAfterRun });
                    }
                    Some(now) if !entry_matches(&now, post) => {
                        report.conflicts.push(RestoreConflict { path: change.path.clone(), reason: ConflictReason::ModifiedAfterRun });
                    }
                    Some(_) => match ensure_plain_parents(&real_root, old_rel) {
                        Err(msg) => report.refused.push(RestoreIssue { path: old_rel.to_string(), message: msg }),
                        Ok(dest) => match rename_no_replace(&new_abs, &dest).and_then(|()| apply_mode(&dest, pre.mode)) {
                            Ok(()) => {
                                report.moved_back.push(format!("{old_rel} ← {}", change.path));
                                removed_paths.push(change.path.clone());
                            }
                            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                                report
                                    .conflicts
                                    .push(RestoreConflict { path: old_rel.to_string(), reason: ConflictReason::CreatedAfterRun });
                            }
                            Err(e) => report.errors.push(RestoreIssue { path: change.path.clone(), message: e.to_string() }),
                        },
                    },
                }
            }
            _ => {}
        }
    }

    cleanup_empty_created_dirs(&real_root, &manifest.pre_dirs, &removed_paths);

    if report.is_clean() {
        let now = Utc::now().to_rfc3339();
        manifest.reverted_at = Some(now.clone());
        report.reverted_at = Some(now);
        let _ = write_manifest_atomic(&snapshot_dir, &manifest);
    }

    Ok(report)
}

/// Lists recent finalized non-Git snapshots for `bot_handle` (case-insensitive) or `pane_id`, newest first.
pub fn list_for_bot(store_root: &Path, bot_handle: &str, pane_id: &str, limit: usize) -> Vec<SnapshotManifest> {
    let Ok(entries) = fs::read_dir(store_root) else { return Vec::new() };
    let handle_key = bot_handle.trim().trim_start_matches('@').to_lowercase();
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() || !ft.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_valid_id(&name) {
            continue;
        }
        let Ok(manifest) = load_manifest(store_root, &name) else { continue };
        if manifest.finalized_at.is_none() {
            continue;
        }
        let matches_pane = manifest.meta.pane_id.as_deref() == Some(pane_id);
        let matches_bot = manifest
            .meta
            .bot_handle
            .as_deref()
            .is_some_and(|h| h.trim().trim_start_matches('@').to_lowercase() == handle_key && !handle_key.is_empty());
        if matches_pane || matches_bot {
            found.push(manifest);
        }
    }
    found.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    found.truncate(limit);
    found
}

fn dir_size(root: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(root) else { return 0 };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file()
                && let Ok(m) = entry.metadata()
            {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

/// Sweeps expired non-Git bot snapshots under `store_root`:
/// - Removes stale `.tmp` staging directories older than 10 minutes.
/// - Deletes snapshots older than `keep_days` (default [`KEEP_DAYS`] = 14 days).
/// - If `max_total_bytes > 0`, evicts oldest remaining snapshots until total bytes fit under the cap.
/// - Never follows symlinks.
///
/// Returns `(snapshots_removed, bytes_reclaimed)`.
pub fn prune(store_root: &Path, keep_days: u64, max_total_bytes: u64) -> (usize, u64) {
    prune_at(store_root, keep_days, max_total_bytes, SystemTime::now())
}

/// [`prune`] at an explicit clock time (for deterministic retention tests).
pub fn prune_at(store_root: &Path, keep_days: u64, max_total_bytes: u64, now: SystemTime) -> (usize, u64) {
    let Ok(root_meta) = fs::symlink_metadata(store_root) else { return (0, 0) };
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return (0, 0);
    }
    let Ok(entries) = fs::read_dir(store_root) else { return (0, 0) };
    let keep_limit = Duration::from_secs(keep_days.saturating_mul(SECS_PER_DAY));

    struct Kept {
        path: PathBuf,
        modified: SystemTime,
        bytes: u64,
    }

    let mut remaining = Vec::new();
    let mut swept = 0usize;
    let mut reclaimed = 0u64;

    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() || !ft.is_dir() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let dir_mtime = entry.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        if name.ends_with(".tmp") {
            let age = now.duration_since(dir_mtime).unwrap_or(Duration::ZERO);
            if age > STALE_TMP_AGE {
                let bytes = dir_size(&path);
                if fs::remove_dir_all(&path).is_ok() {
                    swept += 1;
                    reclaimed = reclaimed.saturating_add(bytes);
                }
            }
            continue;
        }
        if name == DRY_RUN_GUARDS_DIR {
            // Sweep dry-run guard dirs older than 1 day and include remaining ones in the overall store cap.
            if let Ok(guard_entries) = fs::read_dir(&path) {
                for guard in guard_entries.flatten() {
                    let Ok(gft) = guard.file_type() else { continue };
                    if gft.is_symlink() || !gft.is_dir() {
                        continue;
                    }
                    let gpath = guard.path();
                    let gname = guard.file_name().to_string_lossy().into_owned();
                    let gmtime = guard.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                    if gname.ends_with(".tmp") {
                        let age = now.duration_since(gmtime).unwrap_or(Duration::ZERO);
                        if age > STALE_TMP_AGE {
                            let bytes = dir_size(&gpath);
                            if fs::remove_dir_all(&gpath).is_ok() {
                                swept += 1;
                                reclaimed = reclaimed.saturating_add(bytes);
                            }
                        }
                        continue;
                    }
                    if !is_valid_id(&gname) {
                        continue;
                    }
                    let mtime = fs::metadata(gpath.join("manifest.json")).and_then(|m| m.modified()).unwrap_or(gmtime);
                    let age = now.duration_since(mtime).unwrap_or(Duration::ZERO);
                    let bytes = dir_size(&gpath);
                    if age > GUARD_KEEP_AGE {
                        if fs::remove_dir_all(&gpath).is_ok() {
                            swept += 1;
                            reclaimed = reclaimed.saturating_add(bytes);
                        }
                    } else {
                        remaining.push(Kept { path: gpath, modified: mtime, bytes });
                    }
                }
            }
            continue;
        }
        if !is_valid_id(&name) {
            continue;
        }
        let manifest_mtime = fs::metadata(path.join("manifest.json")).and_then(|m| m.modified()).unwrap_or(dir_mtime);
        let age = now.duration_since(manifest_mtime).unwrap_or(Duration::ZERO);
        let bytes = dir_size(&path);
        if age > keep_limit {
            if fs::remove_dir_all(&path).is_ok() {
                swept += 1;
                reclaimed = reclaimed.saturating_add(bytes);
            }
        } else {
            remaining.push(Kept { path, modified: manifest_mtime, bytes });
        }
    }

    if max_total_bytes > 0 {
        let mut total: u64 = remaining.iter().map(|s| s.bytes).sum();
        if total > max_total_bytes {
            remaining.sort_by_key(|s| s.modified);
            for item in remaining {
                if total <= max_total_bytes {
                    break;
                }
                if fs::remove_dir_all(&item.path).is_ok() {
                    total = total.saturating_sub(item.bytes);
                    swept += 1;
                    reclaimed = reclaimed.saturating_add(item.bytes);
                }
            }
        }
    }

    (swept, reclaimed)
}

// ── MC-179: Dry Run write guard ────────────────────────────────────────────────────────────────────────────────────────────

/// How [`DryRunGuard`] handles files that changed on disk during a Dry Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DryRunGuardMode {
    /// macOS Seatbelt already blocked writes from the agent at the kernel level: only report changes without reverting
    /// (changes seen on disk came from another process/editor and must not be overwritten or trashed).
    ReportOnly,
    /// No OS sandbox was applied (for example Windows): restore the folder using OS Trash for any modified/created files
    /// (never overwriting in place).
    RevertWithTrash,
}

/// Error returned when arming [`DryRunGuard`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DryRunArmError {
    /// Target folder (or snapshot store) exceeded [`SnapshotLimits`]; refuse Dry Run before launching the agent.
    LimitExceeded(SnapshotSkipReason),
    /// Filesystem/setup error while arming the guard.
    Io(String),
}

impl std::fmt::Display for DryRunArmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DryRunArmError::LimitExceeded(reason) => write!(f, "dry-run folder exceeds limit: {reason:?}"),
            DryRunArmError::Io(msg) => f.write_str(msg),
        }
    }
}

/// Outcome of verifying the target folder after a Dry Run finished.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DryRunGuardReport {
    /// True when zero files (excluding `.git`) were created, modified, moved, or deleted during the Dry Run.
    pub clean: bool,
    /// True when the guard reverted mutations (`RevertWithTrash`); false in `ReportOnly` mode.
    pub reverted: bool,
    /// Relative paths that changed during the Dry Run.
    pub blocked_paths: Vec<String>,
    /// Any paths that could not be automatically reverted (in `RevertWithTrash` mode).
    pub unrecovered_paths: Vec<String>,
}

/// Pre/post-flight write guard around a bot Dry Run.
///
/// - Always excludes `.git` (directory or file) from guard snapshots and diffs so Git metadata is never touched.
/// - In [`DryRunGuardMode::ReportOnly`] (when macOS Seatbelt was applied), takes a bounded hash inventory before/after and
///   ONLY reports external changes without reverting them.
/// - In [`DryRunGuardMode::RevertWithTrash`] (when no OS sandbox was applied), captures a bounded pre-flight snapshot and
///   reverts any changes by moving current modified/created files to OS Trash via [`FileTrash`] (never overwriting in place).
/// - If the folder exceeds `limits` (5,000 files / 100 MiB or store cap), refuses arming before the agent starts.
pub struct DryRunGuard {
    store_root: PathBuf,
    folder: PathBuf,
    limits: SnapshotLimits,
    mode: DryRunGuardMode,
    snapshot_id: Option<String>,
    report_only_pre: Option<(Vec<SnapshotFileEntry>, Vec<UnseenEntry>)>,
}

impl DryRunGuard {
    pub fn arm(store_root: &Path, folder: &Path, limits: SnapshotLimits, mode: DryRunGuardMode) -> Result<DryRunGuard, DryRunArmError> {
        let real_folder = fs::canonicalize(folder).map_err(|e| DryRunArmError::Io(format!("failed to resolve dry-run folder: {e}")))?;
        match mode {
            DryRunGuardMode::ReportOnly => match scan_hashes_bounded(&real_folder, limits, true).map_err(DryRunArmError::Io)? {
                ScanHashesOutcome::Exceeded(reason) => Err(DryRunArmError::LimitExceeded(reason)),
                ScanHashesOutcome::WithinLimits { entries, unseen, .. } => Ok(DryRunGuard {
                    store_root: store_root.join(DRY_RUN_GUARDS_DIR),
                    folder: real_folder,
                    limits,
                    mode,
                    snapshot_id: None,
                    report_only_pre: Some((entries, unseen)),
                }),
            },
            DryRunGuardMode::RevertWithTrash => {
                let guard_root = store_root.join(DRY_RUN_GUARDS_DIR);
                fs::create_dir_all(&guard_root).map_err(|e| DryRunArmError::Io(format!("failed to prepare dry-run guard dir: {e}")))?;
                // Enforce the overall store cap across all snapshots + guards before writing guard blobs.
                let used = store_total_bytes(store_root);
                if limits.max_store_bytes > 0 && used >= limits.max_store_bytes {
                    return Err(DryRunArmError::LimitExceeded(SnapshotSkipReason::StoreFull { used, limit: limits.max_store_bytes }));
                }
                let guard_limits = SnapshotLimits {
                    max_files: limits.max_files,
                    max_total_bytes: limits.max_total_bytes,
                    max_store_bytes: if limits.max_store_bytes > 0 { limits.max_store_bytes.saturating_sub(used).max(1) } else { 0 },
                };
                match capture(&guard_root, &real_folder, guard_limits, SnapshotMeta::default()).map_err(DryRunArmError::Io)? {
                    CaptureOutcome::Captured { id, .. } => Ok(DryRunGuard {
                        store_root: guard_root,
                        folder: real_folder,
                        limits,
                        mode,
                        snapshot_id: Some(id),
                        report_only_pre: None,
                    }),
                    CaptureOutcome::Skipped { id, reason } => {
                        let _ = snapshot_dir_in(&guard_root, &id).and_then(|d| fs::remove_dir_all(d).map_err(|e| e.to_string()));
                        Err(DryRunArmError::LimitExceeded(reason))
                    }
                }
            }
        }
    }

    /// Discards the guard without touching the target folder (used when spawning the Dry Run child fails or is cancelled).
    pub fn disarm(self) {
        if let Some(id) = self.snapshot_id
            && let Ok(dir) = snapshot_dir_in(&self.store_root, &id)
        {
            let _ = fs::remove_dir_all(dir);
        }
    }

    /// Checks whether anything (outside `.git`) changed on disk during the Dry Run.
    /// In `ReportOnly` mode, only reports changes without touching disk.
    /// In `RevertWithTrash` mode, reverts every change via OS Trash (never overwriting in place).
    pub fn verify(self, trash: &dyn FileTrash) -> Result<DryRunGuardReport, String> {
        match self.mode {
            DryRunGuardMode::ReportOnly => {
                let (pre, pre_unseen) = self.report_only_pre.unwrap_or_default();
                let (post, post_unseen) = match scan_hashes_bounded(&self.folder, self.limits, true)? {
                    ScanHashesOutcome::WithinLimits { entries, unseen, .. } => (entries, unseen),
                    ScanHashesOutcome::Exceeded(_) => {
                        return Ok(DryRunGuardReport { clean: false, reverted: false, blocked_paths: vec![], unrecovered_paths: vec![] });
                    }
                };
                // What it could not read and see changed counts as a change too: the guard never calls a folder clean blind.
                let mut blocked_paths: Vec<String> = diff_entries(&pre, &post).into_iter().map(|c| c.path).collect();
                blocked_paths.extend(unseen_changes(&pre_unseen, &post_unseen));
                Ok(DryRunGuardReport { clean: blocked_paths.is_empty(), reverted: false, blocked_paths, unrecovered_paths: vec![] })
            }
            DryRunGuardMode::RevertWithTrash => {
                let Some(id) = self.snapshot_id else {
                    return Err("dry-run guard snapshot missing".into());
                };
                let summary = finalize_with_limits(&self.store_root, &id, self.limits)?;
                let discard = || {
                    if let Ok(dir) = snapshot_dir_in(&self.store_root, &id) {
                        let _ = fs::remove_dir_all(dir);
                    }
                };
                if summary.skipped.is_some() {
                    discard();
                    return Ok(DryRunGuardReport { clean: false, reverted: false, blocked_paths: vec![], unrecovered_paths: vec![] });
                }
                let manifest = load_manifest(&self.store_root, &id)?;
                // What it could not read and see changed cannot be reverted, and keeps the guard from calling the folder clean.
                let unseen = unseen_changes(&manifest.pre_unseen, &manifest.post_unseen);
                if summary.changes.is_empty() && unseen.is_empty() {
                    discard();
                    return Ok(DryRunGuardReport { clean: true, reverted: false, blocked_paths: vec![], unrecovered_paths: vec![] });
                }
                let mut blocked_paths: Vec<String> = manifest.changes.iter().map(|c| c.path.clone()).collect();
                blocked_paths.extend(unseen.iter().cloned());
                let mut unrecovered = unseen;
                let reverted = !manifest.changes.is_empty();
                if reverted {
                    let restored = restore(&self.store_root, &id, trash)?;
                    unrecovered.extend(restored.conflicts.into_iter().map(|c| c.path));
                    unrecovered.extend(restored.refused.into_iter().map(|r| r.path));
                    unrecovered.extend(restored.errors.into_iter().map(|e| e.path));
                }
                discard();
                Ok(DryRunGuardReport { clean: false, reverted, blocked_paths, unrecovered_paths: unrecovered })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mighty_platform::fake::FakeTrash;

    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mighty-fsnap-{tag}-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        fs::canonicalize(dir).unwrap()
    }

    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    /// macOS keeps Finder's "Meeting 12/11.md" as `Meeting 12:11.md`: on Unix `:` is an ordinary name character, so such files are
    /// snapshotted, restored and seen by the Dry Run guard.
    #[test]
    #[cfg(unix)]
    fn names_with_a_colon_are_snapshotted_restored_and_guarded() {
        let root = temp_root("colon");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Meeting 12:11.md"), "original notes\n").unwrap();
        fs::write(folder.join("Budget 1:2.md"), "original budget\n").unwrap();
        fs::write(folder.join("plain.md"), "plain\n").unwrap();
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        assert_eq!(load_manifest(&store, &id).unwrap().pre_files.len(), 3);

        fs::write(folder.join("Meeting 12:11.md"), "overwritten by the bot\n").unwrap();
        fs::remove_file(folder.join("Budget 1:2.md")).unwrap();
        fs::write(folder.join("New 3:4.md"), "made by the bot\n").unwrap();
        let summary = finalize(&store, &id).unwrap();
        let mut changed: Vec<(&str, &str)> = summary.changes.iter().map(|c| (c.path.as_str(), c.status.as_str())).collect();
        changed.sort();
        assert_eq!(changed, [("Budget 1:2.md", "D"), ("Meeting 12:11.md", "M"), ("New 3:4.md", "A")]);
        let trash = FakeTrash::new();
        let report = restore(&store, &id, &trash).unwrap();
        assert!(report.is_clean(), "{report:?}");
        assert_eq!(fs::read_to_string(folder.join("Meeting 12:11.md")).unwrap(), "original notes\n");
        assert_eq!(fs::read_to_string(folder.join("Budget 1:2.md")).unwrap(), "original budget\n");
        assert!(!folder.join("New 3:4.md").exists());

        for mode in [DryRunGuardMode::RevertWithTrash, DryRunGuardMode::ReportOnly] {
            let guard = DryRunGuard::arm(&store, &folder, SnapshotLimits::default(), mode).unwrap();
            fs::write(folder.join("Dry 5:6.md"), "created during a dry run\n").unwrap();
            let verdict = guard.verify(&trash).unwrap();
            assert!(!verdict.clean, "{mode:?}: the dry run wrote a file");
            assert_eq!(verdict.blocked_paths, ["Dry 5:6.md"], "{mode:?}");
            let _ = fs::remove_file(folder.join("Dry 5:6.md"));
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// What the scans cannot see (a symlink, an unreadable file) is listed as not covered, and the guard is not clean when such a
    /// path appears, goes or changes during the Dry Run.
    #[test]
    #[cfg(unix)]
    fn paths_the_scans_cannot_see_are_reported_and_keep_the_guard_from_clean() {
        let root = temp_root("unseen");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.md"), "a\n").unwrap();
        std::os::unix::fs::symlink(folder.join("a.md"), folder.join("link.md")).unwrap();
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        assert_eq!(load_manifest(&store, &id).unwrap().summary().not_covered, ["link.md"]);

        for mode in [DryRunGuardMode::RevertWithTrash, DryRunGuardMode::ReportOnly] {
            let guard = DryRunGuard::arm(&store, &folder, SnapshotLimits::default(), mode).unwrap();
            assert!(guard.verify(&FakeTrash::new()).unwrap().clean, "{mode:?}: an untouched link is clean");
            let guard = DryRunGuard::arm(&store, &folder, SnapshotLimits::default(), mode).unwrap();
            std::os::unix::fs::symlink(folder.join("a.md"), folder.join("new-link.md")).unwrap();
            let verdict = guard.verify(&FakeTrash::new()).unwrap();
            assert!(!verdict.clean, "{mode:?}: a link the guard cannot read appeared");
            assert!(verdict.blocked_paths.contains(&"new-link.md".to_string()), "{mode:?}: {verdict:?}");
            fs::remove_file(folder.join("new-link.md")).unwrap();
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// A file name near the file system's limit is restored: the staged copy's name does not grow with the original's.
    #[test]
    fn a_modified_file_with_a_long_name_is_restored() {
        let root = temp_root("longname");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        let name = format!("{}.md", "n".repeat(230));
        fs::write(folder.join(&name), "original\n").unwrap();
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        fs::write(folder.join(&name), "changed by the bot\n").unwrap();
        assert_eq!(finalize(&store, &id).unwrap().changes.len(), 1);
        let report = restore(&store, &id, &FakeTrash::new()).unwrap();
        assert!(report.is_clean(), "{report:?}");
        assert_eq!(fs::read_to_string(folder.join(&name)).unwrap(), "original\n");
        assert_eq!(names_in(&folder), [name]);
        let _ = fs::remove_dir_all(&root);
    }

    /// The bot renames `Notes.md` to `notes.md` and edits it. On a case-insensitive file system (APFS) both names are one file; one
    /// restore brings back `Notes.md` with its text and moves the bot's version to the Trash. Holds on a case-sensitive one too.
    #[test]
    fn one_restore_undoes_a_case_only_rename_with_an_edit() {
        let root = temp_root("case");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Notes.md"), "original\n").unwrap();
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        fs::rename(folder.join("Notes.md"), folder.join("notes.md")).unwrap();
        fs::write(folder.join("notes.md"), "edited by the bot\n").unwrap();
        finalize(&store, &id).unwrap();
        let trash = FakeTrash::with_bin(root.join("bin"));
        let report = restore(&store, &id, &trash).unwrap();
        assert!(report.is_clean(), "{report:?}");
        assert_eq!(names_in(&folder), ["Notes.md"]);
        assert_eq!(fs::read_to_string(folder.join("Notes.md")).unwrap(), "original\n");
        let trashed = trash.trashed_items();
        assert_eq!(trashed.len(), 1, "{trashed:?}");
        assert_eq!(trashed[0].1, b"edited by the bot\n");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_case_change_preserves_edits_and_reports_conflicts_even_after_a_sibling_moved() {
        for edit_after in [false, true] {
            let root = temp_root("case-with-edits");
            let store = root.join("store");
            let folder = root.join("workspace");
            fs::create_dir_all(folder.join("Docs")).unwrap();
            if !folder.join("docs").exists() {
                mighty_test_skip::skipped!("this volume's names are case-sensitive");
                return;
            }
            fs::write(folder.join("Docs/a"), "one").unwrap();
            if edit_after {
                fs::write(folder.join("Docs/b"), "two").unwrap();
            }
            let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
            fs::rename(folder.join("Docs"), folder.join("docs")).unwrap();
            if !edit_after {
                fs::write(folder.join("docs/a"), "bot").unwrap();
            }
            finalize(&store, &id).unwrap();
            if edit_after {
                fs::write(folder.join("docs/b"), "user").unwrap();
            }
            let report = restore(&store, &id, &FakeTrash::with_bin(root.join("bin"))).unwrap();
            assert_eq!(names_in(&folder), ["Docs"]);
            assert_eq!(fs::read_to_string(folder.join("Docs/a")).unwrap(), "one");
            if edit_after {
                assert_eq!(fs::read_to_string(folder.join("Docs/b")).unwrap(), "user");
                assert_eq!(report.conflicts.len(), 1);
                assert!(matches!(report.conflicts[0].reason, ConflictReason::ModifiedAfterRun));
                assert!(report.reverted_at.is_none());
            } else {
                assert!(report.is_clean(), "{report:?}");
            }
            let _ = fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn restoring_a_case_change_twice_leaves_the_restored_files_alone() {
        type Step = fn(&Path);
        let cases: [(&str, Step, Step, &[&str]); 3] = [
            (
                "empty-in-folders",
                |f| {
                    fs::create_dir_all(f.join("Docs/Sub")).unwrap();
                    fs::write(f.join("Docs/__init__.py"), "").unwrap();
                    fs::write(f.join("Docs/Sub/__init__.py"), "").unwrap();
                },
                |f| {
                    fs::rename(f.join("Docs"), f.join("docs")).unwrap();
                    fs::rename(f.join("docs/Sub"), f.join("docs/sub")).unwrap();
                },
                &["Docs/__init__.py", "Docs/Sub/__init__.py"],
            ),
            (
                "empty-files",
                |f| {
                    fs::write(f.join("X.py"), "").unwrap();
                    fs::write(f.join("Y.py"), "").unwrap();
                },
                |f| {
                    fs::rename(f.join("X.py"), f.join("x.py")).unwrap();
                    fs::rename(f.join("Y.py"), f.join("y.py")).unwrap();
                },
                &["X.py", "Y.py"],
            ),
            (
                "edited-in-folder",
                |f| {
                    fs::create_dir_all(f.join("Docs")).unwrap();
                    fs::write(f.join("Docs/a.md"), "one").unwrap();
                    fs::write(f.join("Docs/b.md"), "bee").unwrap();
                },
                |f| {
                    fs::rename(f.join("Docs"), f.join("docs")).unwrap();
                    fs::write(f.join("docs/a.md"), "edited").unwrap();
                },
                &["Docs/a.md", "Docs/b.md"],
            ),
        ];
        for (tag, setup, bot, kept) in cases {
            let root = temp_root(tag);
            let store = root.join("store");
            let folder = root.join("workspace");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("Probe"), "").unwrap();
            if !folder.join("probe").exists() {
                mighty_test_skip::skipped!("this volume's names are case-sensitive");
                return;
            }
            fs::remove_file(folder.join("Probe")).unwrap();
            setup(&folder);
            let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
            bot(&folder);
            finalize(&store, &id).unwrap();
            let trash = FakeTrash::with_bin(root.join("bin"));
            let first = restore(&store, &id, &trash).unwrap();
            assert!(first.is_clean(), "{tag}: {first:?}");
            let second = restore(&store, &id, &trash).unwrap();
            assert!(second.trashed.is_empty(), "{tag}: {second:?}");
            assert!(second.conflicts.is_empty(), "{tag}: {second:?}");
            for path in kept {
                assert!(named_exactly(&folder, path), "{tag}: {path} is gone after the second restore");
            }
            let _ = fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn same_content_and_empty_directories_keep_their_names() {
        let root = temp_root("case-identical");
        let store = root.join("store");
        let folder = root.join("workspace");
        fs::create_dir_all(folder.join("Empty")).unwrap();
        fs::create_dir_all(folder.join("Docs/Sub")).unwrap();
        for file in ["A.md", "Docs/a.md", "Docs/Sub/b.md"] {
            fs::write(folder.join(file), "x").unwrap();
        }
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        fs::rename(folder.join("Empty"), folder.join("empty")).unwrap();
        fs::rename(folder.join("Docs"), folder.join("docs")).unwrap();
        fs::remove_file(folder.join("A.md")).unwrap();
        let summary = finalize(&store, &id).unwrap();
        assert!(summary.changes.iter().any(|c| c.path == "A.md" && c.status == "D"));
        let trash = FakeTrash::with_bin(root.join("bin"));
        for _ in 0..2 {
            let report = restore(&store, &id, &trash).unwrap();
            assert!(report.is_clean(), "{report:?}");
            assert!(named_exactly(&folder, "Empty"));
            for file in ["A.md", "Docs/a.md", "Docs/Sub/b.md"] {
                assert_eq!(fs::read(folder.join(file)).unwrap(), b"x");
            }
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_case_only_folder_rename_is_restored() {
        let root = temp_root("folder-case");
        let store = root.join("store");
        let folder = root.join("workspace");
        fs::create_dir_all(folder.join("Docs/Sub")).unwrap();
        if !folder.join("docs").exists() {
            mighty_test_skip::skipped!("this volume's names are case-sensitive");
            return;
        }
        fs::write(folder.join("Docs/a.md"), "one").unwrap();
        fs::write(folder.join("Docs/Sub/B.md"), "two").unwrap();
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        fs::rename(folder.join("Docs"), folder.join("docs")).unwrap();
        fs::rename(folder.join("docs/Sub"), folder.join("docs/sub")).unwrap();
        fs::rename(folder.join("docs/sub/B.md"), folder.join("docs/sub/b.md")).unwrap();
        finalize(&store, &id).unwrap();
        let trash = FakeTrash::with_bin(root.join("bin"));
        let report = restore(&store, &id, &trash).unwrap();
        assert!(report.is_clean(), "{report:?}");
        assert!(report.moved_back.contains(&"Docs/a.md ← docs/a.md".to_string()), "{report:?}");
        assert_eq!(names_in(&folder), ["Docs"]);
        assert!(named_exactly(&folder, "Docs/Sub/B.md"));
        assert!(restore(&store, &id, &trash).unwrap().is_clean());
        let _ = fs::remove_dir_all(&root);
    }

    /// MC-323: the bot only renames `Notes.md` to `notes.md`. On a case-insensitive file system both names open the one file, so a
    /// plain rename back saw the original name as taken (a conflict, the file left as it was); it goes back through a temporary
    /// name. A case-sensitive file system takes the usual rename path, and the outcome is the same.
    #[test]
    fn a_case_only_rename_without_an_edit_is_restored() {
        let root = temp_root("case-rename");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Notes.md"), "original\n").unwrap();
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        fs::rename(folder.join("Notes.md"), folder.join("notes.md")).unwrap();
        let summary = finalize(&store, &id).unwrap();
        let changes: Vec<(&str, &str, Option<&str>)> =
            summary.changes.iter().map(|c| (c.path.as_str(), c.status.as_str(), c.old_path.as_deref())).collect();
        assert_eq!(changes, [("notes.md", "R", Some("Notes.md"))]);
        let case_insensitive = folder.join("NOTES.MD").exists();
        if case_insensitive {
            let (old_abs, new_abs) = (folder.join("Notes.md"), folder.join("notes.md"));
            assert_eq!(case_only_rename(&folder, "Notes.md", "notes.md", &old_abs, &new_abs), Some(CaseRename::Bot));
        }
        let trash = FakeTrash::with_bin(root.join("bin"));
        let report = restore(&store, &id, &trash).unwrap();
        assert!(report.is_clean(), "{report:?}");
        assert_eq!(report.moved_back, ["Notes.md ← notes.md"]);
        assert!(trash.trashed_items().is_empty());
        assert_eq!(names_in(&folder), ["Notes.md"]);
        assert_eq!(fs::read_to_string(folder.join("Notes.md")).unwrap(), "original\n");
        if case_insensitive {
            let (old_abs, new_abs) = (folder.join("Notes.md"), folder.join("notes.md"));
            assert_eq!(case_only_rename(&folder, "Notes.md", "notes.md", &old_abs, &new_abs), Some(CaseRename::Back));
        }
        // Two different files, or names that differ by more than case, are never taken for one.
        assert_eq!(case_only_rename(&folder, "Notes.md", "other.md", &folder.join("Notes.md"), &folder.join("other.md")), None);
        assert_eq!(case_only_rename(&folder, "a/Notes.md", "b/notes.md", &folder.join("Notes.md"), &folder.join("Notes.md")), None);
        let _ = fs::remove_dir_all(&root);
    }

    /// The same rename with nothing but the file's case changed, then edited by the person after the run: left in place.
    #[test]
    fn a_case_only_rename_edited_by_the_person_is_left_in_place() {
        let root = temp_root("case-rename-edit");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Notes.md"), "original\n").unwrap();
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        fs::rename(folder.join("Notes.md"), folder.join("notes.md")).unwrap();
        finalize(&store, &id).unwrap();
        fs::write(folder.join("notes.md"), "edited by the person\n").unwrap();
        let report = restore(&store, &id, &FakeTrash::new()).unwrap();
        assert!(!report.conflicts.is_empty(), "{report:?}");
        assert_eq!(names_in(&folder), ["notes.md"]);
        assert_eq!(fs::read_to_string(folder.join("notes.md")).unwrap(), "edited by the person\n");
        let _ = fs::remove_dir_all(&root);
    }

    /// The same rename, then the person edits the bot's file after the run: restore reports the conflict and leaves the file.
    #[test]
    fn a_case_only_rename_edited_after_the_run_is_left_in_place() {
        let root = temp_root("case-conflict");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Notes.md"), "original\n").unwrap();
        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        fs::rename(folder.join("Notes.md"), folder.join("notes.md")).unwrap();
        fs::write(folder.join("notes.md"), "edited by the bot\n").unwrap();
        finalize(&store, &id).unwrap();
        fs::write(folder.join("notes.md"), "edited by the person\n").unwrap();
        let report = restore(&store, &id, &FakeTrash::new()).unwrap();
        assert!(!report.conflicts.is_empty(), "{report:?}");
        assert!(report.trashed.is_empty(), "{report:?}");
        let texts: Vec<String> = names_in(&folder).iter().map(|n| fs::read_to_string(folder.join(n)).unwrap()).collect();
        assert!(texts.contains(&"edited by the person\n".to_string()), "{texts:?}");
        let _ = fs::remove_dir_all(&root);
    }

    /// One file the app cannot read does not cost the rest their snapshot: it is listed as not covered.
    #[test]
    #[cfg(unix)]
    fn an_unreadable_file_is_left_out_of_the_snapshot_and_listed() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = temp_root("unreadable");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.md"), "a\n").unwrap();
        fs::write(folder.join("locked.md"), "locked\n").unwrap();
        fs::set_permissions(folder.join("locked.md"), fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(folder.join("locked.md")).is_ok() {
            let _ = fs::remove_dir_all(&root);
            mighty_test_skip::skipped!("running as root, nothing is unreadable");
            return;
        }
        let outcome = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default());
        fs::set_permissions(folder.join("locked.md"), fs::Permissions::from_mode(0o644)).unwrap();
        let outcome = outcome.unwrap();
        assert!(matches!(outcome, CaptureOutcome::Captured { file_count: 1, .. }), "{outcome:?}");
        let manifest = load_manifest(&store, outcome.id()).unwrap();
        assert_eq!(manifest.pre_files.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["a.md"]);
        assert_eq!(manifest.summary().not_covered, ["locked.md"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn non_git_detection_distinguishes_plain_folders_from_git_repos() {
        let root = temp_root("gitcheck");
        let plain = root.join("docs");
        fs::create_dir_all(&plain).unwrap();
        assert!(!is_git_repo(&plain));

        let repo = root.join("repo");
        let sub = repo.join("src");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(&sub).unwrap();
        assert!(is_git_repo(&repo));
        assert!(is_git_repo(&sub));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn limits_skip_snapshot_and_record_reason_without_partial_files() {
        let root = temp_root("limits");
        let store = root.join("store");
        let folder = root.join("bot");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "11111").unwrap();
        fs::write(folder.join("b.txt"), "22222").unwrap();
        fs::write(folder.join("c.txt"), "33333").unwrap();

        // Exceeds file count limit (max 2).
        let over_count = capture(
            &store,
            &folder,
            SnapshotLimits { max_files: 2, max_total_bytes: 1024 * 1024, max_store_bytes: DEFAULT_MAX_STORE_BYTES },
            SnapshotMeta::default(),
        )
        .unwrap();
        match &over_count {
            CaptureOutcome::Skipped { id, reason: SnapshotSkipReason::TooManyFiles { count, limit } } => {
                assert_eq!(*limit, 2);
                assert!(*count > 2);
                let dir = store.join(id);
                assert!(!dir.join("blobs").exists(), "never writes partial blobs when skipped");
                let summary = finalize(&store, id).unwrap();
                assert_eq!(summary.skipped, Some(SnapshotSkipReason::TooManyFiles { count: *count, limit: 2 }));
                let trash = FakeTrash::new();
                assert!(restore(&store, id, &trash).is_err(), "skipped snapshot cannot be restored");
            }
            other => panic!("expected TooManyFiles skip, got {other:?}"),
        }

        // Exceeds total byte limit (max 10 bytes, folder has 15 bytes).
        let over_bytes = capture(
            &store,
            &folder,
            SnapshotLimits { max_files: 100, max_total_bytes: 10, max_store_bytes: DEFAULT_MAX_STORE_BYTES },
            SnapshotMeta::default(),
        )
        .unwrap();
        match &over_bytes {
            CaptureOutcome::Skipped { id, reason: SnapshotSkipReason::TooLarge { bytes, limit } } => {
                assert_eq!(*limit, 10);
                assert!(*bytes > 10);
                assert!(!store.join(id).join("blobs").exists(), "never writes partial blobs when skipped");
            }
            other => panic!("expected TooLarge skip, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&root);
    }

    /// Checklist #5: restore integrity — file permissions, renames, deletes, created files -> OS trash.
    #[test]
    fn restore_preserves_permissions_reverts_renames_restores_deletes_and_trashes_created_files() {
        let root = temp_root("integrity");
        let store = root.join("store");
        let folder = root.join("docs");
        let bin = root.join("fake-trash");
        fs::create_dir_all(folder.join("sub")).unwrap();

        let keep_file = folder.join("notes.txt");
        let script_file = folder.join("run.sh");
        let moved_src = folder.join("draft.md");
        let deleted_file = folder.join("sub/archive.txt");

        fs::write(&keep_file, "original notes\n").unwrap();
        fs::write(&script_file, "#!/bin/sh\necho old\n").unwrap();
        fs::write(&moved_src, "unique draft content for rename detection\n").unwrap();
        fs::write(&deleted_file, "important archived content\n").unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&script_file, fs::Permissions::from_mode(0o755)).unwrap();
            fs::set_permissions(&deleted_file, fs::Permissions::from_mode(0o640)).unwrap();
        }

        let captured = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap();
        let id = captured.id().to_string();

        // Simulate bot actions:
        // 1. Modify content and drop executable bit on run.sh
        fs::write(&script_file, "#!/bin/sh\necho modified\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&script_file, fs::Permissions::from_mode(0o644)).unwrap();
        }
        // 2. Rename draft.md -> published/final.md
        fs::create_dir_all(folder.join("published")).unwrap();
        fs::rename(&moved_src, folder.join("published/final.md")).unwrap();
        // 3. Delete sub/archive.txt
        fs::remove_file(&deleted_file).unwrap();
        // 4. Create new/created.txt
        fs::create_dir_all(folder.join("new")).unwrap();
        fs::write(folder.join("new/created.txt"), "bot generated output\n").unwrap();

        let summary = finalize(&store, &id).unwrap();
        assert!(summary.skipped.is_none());
        let statuses: HashMap<&str, (&str, Option<&str>)> =
            summary.changes.iter().map(|c| (c.path.as_str(), (c.status.as_str(), c.old_path.as_deref()))).collect();
        assert_eq!(statuses.get("run.sh"), Some(&("M", None)));
        assert_eq!(statuses.get("published/final.md"), Some(&("R", Some("draft.md"))));
        assert_eq!(statuses.get("sub/archive.txt"), Some(&("D", None)));
        assert_eq!(statuses.get("new/created.txt"), Some(&("A", None)));

        let trash = FakeTrash::with_bin(bin.clone());
        let report = restore(&store, &id, &trash).unwrap();
        assert!(report.is_clean(), "expected clean restore, got {report:?}");
        assert!(report.reverted_at.is_some());

        // Verify restored content & permissions
        assert_eq!(fs::read_to_string(&script_file).unwrap(), "#!/bin/sh\necho old\n");
        assert_eq!(fs::read_to_string(&moved_src).unwrap(), "unique draft content for rename detection\n");
        assert!(!folder.join("published/final.md").exists());
        assert!(!folder.join("published").exists(), "newly created empty folder cleaned up");
        assert_eq!(fs::read_to_string(&deleted_file).unwrap(), "important archived content\n");
        assert_eq!(fs::read_to_string(&keep_file).unwrap(), "original notes\n");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(fs::metadata(&script_file).unwrap().permissions().mode() & 0o777, 0o755);
            assert_eq!(fs::metadata(&deleted_file).unwrap().permissions().mode() & 0o777, 0o640);
        }

        // Verify both created file AND replaced modified file went to OS trash (FakeTrash) and were never permanently destroyed.
        assert!(!folder.join("new/created.txt").exists());
        assert!(!folder.join("new").exists(), "empty created dir cleaned up");
        let trashed = trash.trashed_items();
        assert_eq!(trashed.len(), 2, "both created file and pre-restore modified file go to trash: {trashed:?}");
        let created_trash = trashed.iter().find(|(p, _)| p.ends_with("new/created.txt")).expect("created file trashed");
        assert_eq!(created_trash.1, b"bot generated output\n");
        let mod_trash = trashed.iter().find(|(p, _)| p.ends_with("run.sh")).expect("modified file trashed before restore");
        assert_eq!(mod_trash.1, b"#!/bin/sh\necho modified\n");
        assert!(bin.join("0-created.txt").is_file() || bin.join("1-created.txt").is_file(), "file preserved in fake trash bin");

        let _ = fs::remove_dir_all(&root);
    }

    /// Checklist #5: conflict — user edited the file after the run; do not overwrite silently, report it.
    #[test]
    fn restore_reports_conflicts_without_overwriting_user_edits() {
        let root = temp_root("conflict");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();

        fs::write(folder.join("conflict.txt"), "before bot\n").unwrap();
        fs::write(folder.join("safe.txt"), "safe before\n").unwrap();
        fs::write(folder.join("deleted_then_recreated.txt"), "old deleted\n").unwrap();

        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();

        // Bot modifies both files, deletes one, and creates a new file.
        fs::write(folder.join("conflict.txt"), "bot edit\n").unwrap();
        fs::write(folder.join("safe.txt"), "bot safe edit\n").unwrap();
        fs::remove_file(folder.join("deleted_then_recreated.txt")).unwrap();
        fs::write(folder.join("created_then_edited.txt"), "bot created\n").unwrap();

        finalize(&store, &id).unwrap();

        // User edits files AFTER the bot run settled!
        fs::write(folder.join("conflict.txt"), "user manual edit after run\n").unwrap();
        fs::write(folder.join("created_then_edited.txt"), "user kept and edited this\n").unwrap();
        fs::write(folder.join("deleted_then_recreated.txt"), "user wrote a brand new file\n").unwrap();

        let trash = FakeTrash::new();
        let report = restore(&store, &id, &trash).unwrap();
        assert!(!report.is_clean());
        assert!(report.reverted_at.is_none(), "snapshot stays un-reverted while conflicts remain");

        // Non-conflicting file still restored cleanly.
        assert_eq!(report.restored, vec!["safe.txt"]);
        assert_eq!(fs::read_to_string(folder.join("safe.txt")).unwrap(), "safe before\n");

        // Conflicted files MUST NOT be overwritten or trashed (only safe.txt's bot-edited copy went to trash before restoring).
        assert_eq!(fs::read_to_string(folder.join("conflict.txt")).unwrap(), "user manual edit after run\n");
        assert_eq!(fs::read_to_string(folder.join("created_then_edited.txt")).unwrap(), "user kept and edited this\n");
        assert_eq!(fs::read_to_string(folder.join("deleted_then_recreated.txt")).unwrap(), "user wrote a brand new file\n");
        assert!(
            trash.trashed_paths().iter().all(|p| p.ends_with("safe.txt")),
            "conflicted files must never be trashed: {:?}",
            trash.trashed_paths()
        );

        let conflicts: HashMap<&str, ConflictReason> = report.conflicts.iter().map(|c| (c.path.as_str(), c.reason)).collect();
        assert_eq!(conflicts.get("conflict.txt"), Some(&ConflictReason::ModifiedAfterRun));
        assert_eq!(conflicts.get("created_then_edited.txt"), Some(&ConflictReason::ModifiedAfterRun));
        assert_eq!(conflicts.get("deleted_then_recreated.txt"), Some(&ConflictReason::CreatedAfterRun));

        let _ = fs::remove_dir_all(&root);
    }

    /// Security: capture never follows symlinks; restore refuses `..` traversal and symlinks pointing outside.
    #[test]
    fn security_refuses_symlinks_and_path_traversal() {
        let root = temp_root("security");
        let store = root.join("store");
        let folder = root.join("docs");
        let outside = root.join("outside");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let secret = outside.join("secret.txt");
        fs::write(&secret, "top secret\n").unwrap();
        fs::write(folder.join("plain.txt"), "ok\n").unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&secret, folder.join("link_to_secret.txt")).unwrap();
            std::os::unix::fs::symlink(&outside, folder.join("link_dir")).unwrap();
        }

        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        let manifest = load_manifest(&store, &id).unwrap();
        assert_eq!(manifest.pre_files.len(), 1, "symlinks and symlinked dirs are never followed/copied");
        assert_eq!(manifest.pre_files[0].path, "plain.txt");

        // Tamper a manifest with `../outside/secret.txt` and ensure restore refuses it without touching outside.
        let mut tampered = manifest.clone();
        tampered.pre_files.push(SnapshotFileEntry {
            path: "../outside/secret.txt".into(),
            sha256: manifest.pre_files[0].sha256.clone(),
            size: 3,
            mode: None,
        });
        tampered.post_files = Some(manifest.pre_files.clone());
        tampered.changes = vec![SnapshotFileChange { path: "../outside/secret.txt".into(), status: "D".into(), old_path: None }];
        write_manifest_atomic(&store.join(&id), &tampered).unwrap();

        let trash = FakeTrash::new();
        let report = restore(&store, &id, &trash).unwrap();
        assert_eq!(report.refused.len(), 1);
        assert_eq!(fs::read_to_string(&secret).unwrap(), "top secret\n", "outside file untouched");

        // Also test symlink swapped into place before restore.
        #[cfg(unix)]
        {
            let id2 = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
            fs::write(folder.join("plain.txt"), "bot changed\n").unwrap();
            finalize(&store, &id2).unwrap();
            fs::remove_file(folder.join("plain.txt")).unwrap();
            std::os::unix::fs::symlink(&secret, folder.join("plain.txt")).unwrap();

            let report2 = restore(&store, &id2, &trash).unwrap();
            assert_eq!(report2.refused.len(), 1, "symlink target must be refused");
            assert_eq!(fs::read_to_string(&secret).unwrap(), "top secret\n", "symlink target outside folder untouched");
        }

        // Snapshot id traversal is rejected.
        assert!(load_manifest(&store, "../outside").is_err());
        assert!(restore(&store, "../outside", &trash).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn retention_prunes_snapshots_older_than_14_days() {
        let root = temp_root("prune");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "hello\n").unwrap();

        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        assert!(store.join(&id).is_dir());

        // Still fresh at +13 days: kept.
        let now = SystemTime::now();
        let (swept_early, _) = prune_at(&store, KEEP_DAYS, 0, now + Duration::from_secs(13 * SECS_PER_DAY));
        assert_eq!(swept_early, 0);
        assert!(store.join(&id).is_dir());

        // Past 14 days (+15 days): removed.
        let (swept_old, bytes) = prune_at(&store, KEEP_DAYS, 0, now + Duration::from_secs(15 * SECS_PER_DAY));
        assert_eq!(swept_old, 1);
        assert!(bytes > 0);
        assert!(!store.join(&id).exists());

        let _ = fs::remove_dir_all(&root);
    }

    /// Checklist #5 & Review #1(a)-(c): Dry Run guard modes, trash-before-overwrite, and `.git` exclusion.
    #[test]
    fn dry_run_guard_modes_report_only_revert_with_trash_and_exclude_git() {
        let root = temp_root("dryrun-guard");
        let store = root.join("store");
        let folder = root.join("docs");
        let bin = root.join("fake-trash");
        fs::create_dir_all(folder.join(".git/objects")).unwrap();
        fs::write(folder.join(".git/index"), "git index v1").unwrap();

        let existing = folder.join("report.md");
        let untouched = folder.join("keep.txt");
        fs::write(&existing, "# Original\n").unwrap();
        fs::write(&untouched, "do not delete\n").unwrap();

        // 1(a) ReportOnly mode (Seatbelt applied): reports external changes without reverting or trashing them, and ignores .git.
        let report_guard = DryRunGuard::arm(&store, &folder, SnapshotLimits::default(), DryRunGuardMode::ReportOnly).unwrap();
        fs::write(&existing, "# User edited in editor\n").unwrap();
        fs::write(folder.join(".git/index"), "git index v2").unwrap();
        fs::write(folder.join(".git/objects/abc"), "git obj").unwrap();
        let trash_ro = FakeTrash::new();
        let ro_verdict = report_guard.verify(&trash_ro).unwrap();
        assert!(!ro_verdict.clean);
        assert!(!ro_verdict.reverted, "ReportOnly must never revert");
        assert_eq!(ro_verdict.blocked_paths, vec!["report.md".to_string()], ".git changes must be excluded");
        assert_eq!(fs::read_to_string(&existing).unwrap(), "# User edited in editor\n", "user edit must survive intact");
        assert_eq!(fs::read_to_string(folder.join(".git/index")).unwrap(), "git index v2", ".git must never be touched");
        assert!(trash_ro.trashed_paths().is_empty(), "ReportOnly must never trash anything");

        // Reset report.md before testing RevertWithTrash.
        fs::write(&existing, "# Original\n").unwrap();

        // 1(b) + 1(c) RevertWithTrash mode (no Seatbelt): moves modified AND created files to OS Trash before restoring,
        // never overwrites in place, and excludes .git completely.
        let clean_guard = DryRunGuard::arm(&store, &folder, SnapshotLimits::default(), DryRunGuardMode::RevertWithTrash).unwrap();
        let trash = FakeTrash::with_bin(bin.clone());
        // Mutating .git alone must still look completely clean to the guard.
        fs::write(folder.join(".git/index"), "git index v3").unwrap();
        let clean = clean_guard.verify(&trash).unwrap();
        assert!(clean.clean && clean.blocked_paths.is_empty(), ".git edits must not trigger guard");
        assert_eq!(fs::read_to_string(folder.join(".git/index")).unwrap(), "git index v3");

        let guard = DryRunGuard::arm(&store, &folder, SnapshotLimits::default(), DryRunGuardMode::RevertWithTrash).unwrap();
        fs::write(&existing, "# Corrupted by dry run\n").unwrap();
        fs::remove_file(&untouched).unwrap();
        fs::write(folder.join("unauthorized.txt"), "should not exist\n").unwrap();
        fs::write(folder.join(".git/index"), "git index v4").unwrap();

        let verdict = guard.verify(&trash).unwrap();
        assert!(!verdict.clean, "write attempts must be detected");
        assert!(verdict.reverted);
        assert!(verdict.unrecovered_paths.is_empty(), "every write attempt must be rolled back: {verdict:?}");
        assert!(verdict.blocked_paths.contains(&"report.md".to_string()));
        assert!(verdict.blocked_paths.contains(&"keep.txt".to_string()));
        assert!(verdict.blocked_paths.contains(&"unauthorized.txt".to_string()));
        assert!(!verdict.blocked_paths.iter().any(|p| p.starts_with(".git")), ".git must never be in diff");

        // Verify disk restored, .git untouched, and BOTH modified report.md AND created unauthorized.txt preserved in OS Trash.
        assert_eq!(fs::read_to_string(&existing).unwrap(), "# Original\n");
        assert_eq!(fs::read_to_string(&untouched).unwrap(), "do not delete\n");
        assert!(!folder.join("unauthorized.txt").exists());
        assert_eq!(fs::read_to_string(folder.join(".git/index")).unwrap(), "git index v4", ".git untouched during revert");
        let trashed_items = trash.trashed_items();
        assert!(
            trashed_items.iter().any(|(p, b)| p.ends_with("report.md") && b == b"# Corrupted by dry run\n"),
            "modified file must be moved to trash before restoring old bytes: {trashed_items:?}"
        );
        assert!(
            trashed_items.iter().any(|(p, b)| p.ends_with("unauthorized.txt") && b == b"should not exist\n"),
            "created file must be moved to trash: {trashed_items:?}"
        );

        let _ = fs::remove_dir_all(&root);
    }

    /// Review #3: fallback scan & guard arming enforce file-count and byte caps and refuse before starting the agent.
    #[test]
    fn dry_run_guard_refuses_when_folder_exceeds_limits() {
        let root = temp_root("dryrun-cap");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "111111").unwrap();
        fs::write(folder.join("b.txt"), "222222").unwrap();
        fs::write(folder.join("c.txt"), "333333").unwrap();

        let tight_files = SnapshotLimits { max_files: 2, max_total_bytes: 1024, max_store_bytes: 1024 * 1024 };
        let tight_bytes = SnapshotLimits { max_files: 100, max_total_bytes: 10, max_store_bytes: 1024 * 1024 };

        assert!(matches!(
            DryRunGuard::arm(&store, &folder, tight_files, DryRunGuardMode::ReportOnly),
            Err(DryRunArmError::LimitExceeded(SnapshotSkipReason::TooManyFiles { limit: 2, .. }))
        ));
        assert!(matches!(
            DryRunGuard::arm(&store, &folder, tight_bytes, DryRunGuardMode::ReportOnly),
            Err(DryRunArmError::LimitExceeded(SnapshotSkipReason::TooLarge { limit: 10, .. }))
        ));
        assert!(matches!(
            DryRunGuard::arm(&store, &folder, tight_files, DryRunGuardMode::RevertWithTrash),
            Err(DryRunArmError::LimitExceeded(SnapshotSkipReason::TooManyFiles { limit: 2, .. }))
        ));
        assert!(matches!(
            DryRunGuard::arm(&store, &folder, tight_bytes, DryRunGuardMode::RevertWithTrash),
            Err(DryRunArmError::LimitExceeded(SnapshotSkipReason::TooLarge { limit: 10, .. }))
        ));

        let _ = fs::remove_dir_all(&root);
    }

    /// Review #5: R (rename) restore must never replace an existing destination — reports ConflictReason::CreatedAfterRun.
    #[test]
    fn restore_rename_reports_conflict_when_destination_now_exists_and_never_replaces() {
        let root = temp_root("rename-conflict");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("orig.md"), "unique original bytes for rename test\n").unwrap();

        let id = capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        fs::rename(folder.join("orig.md"), folder.join("moved.md")).unwrap();
        finalize(&store, &id).unwrap();

        // User creates a brand-new file at orig.md after the run!
        fs::write(folder.join("orig.md"), "brand new user file\n").unwrap();

        let trash = FakeTrash::new();
        let report = restore(&store, &id, &trash).unwrap();
        assert!(!report.is_clean());
        assert_eq!(report.conflicts.len(), 1);
        assert_eq!(report.conflicts[0].path, "orig.md");
        assert_eq!(report.conflicts[0].reason, ConflictReason::CreatedAfterRun);
        // Neither file was overwritten or deleted.
        assert_eq!(fs::read_to_string(folder.join("orig.md")).unwrap(), "brand new user file\n");
        assert_eq!(fs::read_to_string(folder.join("moved.md")).unwrap(), "unique original bytes for rename test\n");

        // Also directly test rename_no_replace refuses to overwrite an existing destination atomically.
        let src = root.join("src.txt");
        let dst = root.join("dst.txt");
        fs::write(&src, "from").unwrap();
        fs::write(&dst, "already here").unwrap();
        let err = rename_no_replace(&src, &dst).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&dst).unwrap(), "already here");
        assert_eq!(fs::read_to_string(&src).unwrap(), "from");

        let _ = fs::remove_dir_all(&root);
    }

    /// Review #6: prune sweeps `.dry-run-guards/*` older than 1 day, counts them in store cap, capture enforces store cap,
    /// and finalize bounds its post-run scan.
    #[test]
    fn guard_pruning_store_cap_at_capture_and_bounded_finalize() {
        let root = temp_root("guard-prune-cap");
        let store = root.join("store");
        let folder = root.join("docs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("data.bin"), vec![b'x'; 2048]).unwrap();

        // Leave a leaked dry-run guard dir inside `.dry-run-guards`.
        let guard_root = store.join(DRY_RUN_GUARDS_DIR);
        let guard_id = capture(&guard_root, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        assert!(guard_root.join(&guard_id).is_dir());

        // Still kept at +12 hours, swept after +25 hours (> 1 day).
        let now = SystemTime::now();
        let (swept_early, _) = prune_at(&store, KEEP_DAYS, 0, now + Duration::from_secs(12 * 3600));
        assert_eq!(swept_early, 0);
        assert!(guard_root.join(&guard_id).is_dir());

        // Store cap counts `.dry-run-guards` too: evicting with tiny max_total_bytes removes the guard dir immediately.
        let (swept_cap, bytes_cap) = prune_at(&store, KEEP_DAYS, 100, now);
        assert_eq!(swept_cap, 1);
        assert!(bytes_cap >= 2048);
        assert!(!guard_root.join(&guard_id).exists());

        // Re-create a guard and verify > 1 day TTL sweeps it even with max_total_bytes = 0.
        let guard_id2 = capture(&guard_root, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        let (swept_old, _) = prune_at(&store, KEEP_DAYS, 0, now + Duration::from_secs(25 * 3600));
        assert_eq!(swept_old, 1);
        assert!(!guard_root.join(&guard_id2).exists());

        // Capture enforces store cap at capture time (skip with StoreFull, no blobs written).
        let cap_limits = SnapshotLimits { max_files: 100, max_total_bytes: 100_000, max_store_bytes: 3000 };
        let first = capture(&store, &folder, cap_limits, SnapshotMeta::default()).unwrap();
        assert!(matches!(first, CaptureOutcome::Captured { .. }));
        let second = capture(&store, &folder, cap_limits, SnapshotMeta::default()).unwrap();
        match second {
            CaptureOutcome::Skipped { id, reason: SnapshotSkipReason::StoreFull { limit, .. } } => {
                assert_eq!(limit, 3000);
                assert!(!store.join(&id).join("blobs").exists());
            }
            other => panic!("expected StoreFull skip, got {other:?}"),
        }

        // Bounded finalize: folder starts small, then grows past limit during the turn -> finalize skips cleanly.
        let small_dir = root.join("grows");
        fs::create_dir_all(&small_dir).unwrap();
        fs::write(small_dir.join("one.txt"), "ok").unwrap();
        let snap_limits = SnapshotLimits { max_files: 2, max_total_bytes: 1024, max_store_bytes: 0 };
        let grow_id = capture(&store, &small_dir, snap_limits, SnapshotMeta::default()).unwrap().id().to_string();
        fs::write(small_dir.join("two.txt"), "ok").unwrap();
        fs::write(small_dir.join("three.txt"), "over limit").unwrap();
        let fin = finalize_with_limits(&store, &grow_id, snap_limits).unwrap();
        assert!(matches!(fin.skipped, Some(SnapshotSkipReason::TooManyFiles { limit: 2, .. })));

        let _ = fs::remove_dir_all(&root);
    }

    /// Review r3 MINOR: `rename_no_replace_link_fallback` refuses to overwrite existing files and moves cleanly otherwise;
    /// `restore_modified_via_trash` stages the temp file before calling `trash` and never leaves the target missing on failure.
    #[test]
    fn rename_fallback_and_temp_first_modified_restore_never_leave_file_missing() {
        struct ObservingTrash {
            inner: FakeTrash,
            saw_staged_temp: std::sync::atomic::AtomicBool,
            fail: bool,
        }
        impl FileTrash for ObservingTrash {
            fn trash(&self, path: &Path) -> mighty_platform::Result<()> {
                let parent = path.parent().unwrap();
                let found_tmp =
                    fs::read_dir(parent).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".mighty-restore.tmp"));
                self.saw_staged_temp.store(found_tmp, std::sync::atomic::Ordering::SeqCst);
                if self.fail {
                    return Err(mighty_platform::PlatformError::unsupported("FileTrash", "simulated trash failure"));
                }
                self.inner.trash(path)
            }
        }

        let root = temp_root("r3-rename-fallback");
        let src = root.join("src.txt");
        let dst = root.join("dst.txt");
        fs::write(&src, "from").unwrap();
        fs::write(&dst, "occupied").unwrap();

        // Fallback refuses to overwrite existing destination.
        let err = rename_no_replace_link_fallback(&src, &dst).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&dst).unwrap(), "occupied");
        assert_eq!(fs::read_to_string(&src).unwrap(), "from");

        // Fallback succeeds when destination is absent.
        let dst2 = root.join("dst2.txt");
        rename_no_replace_link_fallback(&src, &dst2).unwrap();
        assert_eq!(fs::read_to_string(&dst2).unwrap(), "from");
        assert!(!src.exists());

        // Modified restore stages temp file BEFORE trashing; if trash fails, target stays intact and temp is cleaned up.
        let target = root.join("doc.md");
        fs::write(&target, "bot modified").unwrap();
        let failing_trash = ObservingTrash { inner: FakeTrash::new(), saw_staged_temp: false.into(), fail: true };
        assert!(restore_modified_via_trash(&target, &target, b"original bytes", None, &failing_trash).is_err());
        assert!(failing_trash.saw_staged_temp.load(std::sync::atomic::Ordering::SeqCst), "temp must be staged before trash");
        assert_eq!(fs::read_to_string(&target).unwrap(), "bot modified", "target never missing when trash fails");
        assert!(
            !fs::read_dir(&root).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".mighty-restore.tmp")),
            "temp cleaned up on error"
        );

        // When trash succeeds, temp is staged before trash, target gets original bytes, and modified copy is in trash.
        let ok_trash = ObservingTrash { inner: FakeTrash::new(), saw_staged_temp: false.into(), fail: false };
        restore_modified_via_trash(&target, &target, b"original bytes", None, &ok_trash).unwrap();
        assert!(ok_trash.saw_staged_temp.load(std::sync::atomic::Ordering::SeqCst), "temp must be staged before trash");
        assert_eq!(fs::read_to_string(&target).unwrap(), "original bytes");
        assert_eq!(ok_trash.inner.trashed_items().len(), 1);
        assert_eq!(ok_trash.inner.trashed_items()[0].1, b"bot modified");

        let _ = fs::remove_dir_all(&root);
    }
}
