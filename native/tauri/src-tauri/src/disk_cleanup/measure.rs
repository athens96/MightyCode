//! GitHub #101: what a folder under the worktree root takes on disk, and the build caches inside it (ignored folders such as `target`
//! and `node_modules`), in one walk. Links are never followed, a file with several hard links is counted once, and on Unix the size
//! is what the file system allocated (a sparse or compressed file counts what it really takes).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The folder names that hold a build's or a package manager's output, rebuilt by the next build or install.
pub const CACHE_NAMES: [&str; 14] = [
    "target",
    "node_modules",
    ".next",
    ".nuxt",
    ".turbo",
    ".parcel-cache",
    ".svelte-kit",
    ".gradle",
    ".venv",
    "build",
    "dist",
    "DerivedData",
    "Pods",
    ".expo",
];

/// How deep under a worktree a cache folder is looked for (`native/tauri/target` is three folders down).
pub const CACHE_DEPTH: usize = 4;

/// A cache unused for this long is chosen for removal by default.
pub const OLD_CACHE: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// What a folder takes: its bytes and the newest change of anything in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub bytes: u64,
    pub newest: Option<SystemTime>,
}

impl Usage {
    fn add(&mut self, other: Usage) {
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.newest = newest(self.newest, other.newest);
    }

    /// The newest change in milliseconds since 1970, for the page.
    pub fn newest_ms(&self) -> Option<i64> {
        self.newest.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64)
    }

    /// Whether nothing in it changed for [`OLD_CACHE`] up to `now` (an empty folder counts as old).
    pub fn is_old(&self, now: SystemTime) -> bool {
        self.newest.is_none_or(|t| now.duration_since(t).is_ok_and(|age| age >= OLD_CACHE))
    }
}

fn newest(a: Option<SystemTime>, b: Option<SystemTime>) -> Option<SystemTime> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// A worktree's walk: the whole folder, and each cache folder found within [`CACHE_DEPTH`] (its bytes are in the whole too).
#[derive(Debug, Clone, Default)]
pub struct Measured {
    pub total: Usage,
    pub caches: Vec<(PathBuf, Usage)>,
}

/// Walks `folder` once. A link (a symbolic link, a junction) counts as itself and is never followed; `.git` and the delegation notes are
/// counted but never searched for caches.
pub fn measure(folder: &Path) -> Measured {
    let mut seen = HashSet::new();
    let mut caches = Vec::new();
    let total = walk(folder, 0, true, &mut seen, &mut caches);
    Measured { total, caches }
}

fn walk(folder: &Path, depth: usize, search: bool, seen: &mut HashSet<(u64, u64)>, caches: &mut Vec<(PathBuf, Usage)>) -> Usage {
    let mut usage = Usage::default();
    let Ok(meta) = std::fs::symlink_metadata(folder) else { return usage };
    usage.add(entry_usage(&meta, seen));
    if !meta.is_dir() || is_link(&meta) {
        return usage;
    }
    let Ok(entries) = std::fs::read_dir(folder) else { return usage };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() && !is_link(&meta) {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let looks_for_caches =
                search && depth < CACHE_DEPTH && name != ".git" && name != mighty_delegation::git::worktree::NOTES_FOLDER;
            if looks_for_caches && CACHE_NAMES.contains(&name.as_ref()) {
                let cache = walk(&path, depth + 1, false, seen, caches);
                caches.push((path, cache));
                usage.add(cache);
            } else {
                usage.add(walk(&path, depth + 1, looks_for_caches, seen, caches));
            }
        } else {
            usage.add(entry_usage(&meta, seen));
        }
    }
    usage
}

/// A symbolic link, or on Windows any reparse point (a junction among them).
#[cfg(windows)]
fn is_link(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_type().is_symlink() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// A symbolic link.
#[cfg(not(windows))]
fn is_link(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

#[cfg(unix)]
fn entry_usage(meta: &std::fs::Metadata, seen: &mut HashSet<(u64, u64)>) -> Usage {
    use std::os::unix::fs::MetadataExt;
    if !meta.is_dir() && meta.nlink() > 1 && !seen.insert((meta.dev(), meta.ino())) {
        return Usage::default();
    }
    Usage { bytes: meta.blocks().saturating_mul(512), newest: meta.modified().ok() }
}

#[cfg(not(unix))]
fn entry_usage(meta: &std::fs::Metadata, _seen: &mut HashSet<(u64, u64)>) -> Usage {
    Usage { bytes: if meta.is_dir() { 0 } else { meta.len() }, newest: meta.modified().ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mighty-disk-cleanup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_walk_finds_the_caches_within_reach_and_counts_them_in_the_whole() {
        let dir = temp("walk");
        std::fs::write(dir.join("README.md"), vec![b'x'; 10_000]).unwrap();
        std::fs::create_dir_all(dir.join("native/tauri/target/debug")).unwrap();
        std::fs::write(dir.join("native/tauri/target/debug/app"), vec![b'x'; 50_000]).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/pkg/node_modules")).unwrap();
        std::fs::write(dir.join("node_modules/pkg/index.js"), vec![b'x'; 20_000]).unwrap();
        std::fs::create_dir_all(dir.join(".git/target")).unwrap();
        std::fs::create_dir_all(dir.join("a/b/c/d/target")).unwrap();
        let measured = measure(&dir);
        let mut names: Vec<String> =
            measured.caches.iter().map(|(p, _)| p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/")).collect();
        names.sort();
        assert_eq!(names, ["native/tauri/target", "node_modules"], "not inside .git, not deeper than the reach, not a cache's own");
        let cache_bytes: u64 = measured.caches.iter().map(|(_, u)| u.bytes).sum();
        assert!(cache_bytes >= 70_000, "{cache_bytes}");
        assert!(measured.total.bytes >= cache_bytes + 10_000, "{measured:?}");
        assert!(measured.total.newest.is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed() {
        let dir = temp("link");
        let outside = temp("link-outside");
        std::fs::write(outside.join("big"), vec![b'x'; 200_000]).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("node_modules")).unwrap();
        let measured = measure(&dir);
        assert!(measured.caches.is_empty(), "a linked cache is not this worktree's to remove");
        assert!(measured.total.bytes < 100_000, "{measured:?}");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
    }

    #[test]
    fn a_cache_is_old_after_three_days_without_a_change() {
        let now = SystemTime::now();
        assert!(Usage { bytes: 1, newest: Some(now - OLD_CACHE - Duration::from_secs(1)) }.is_old(now));
        assert!(!Usage { bytes: 1, newest: Some(now - Duration::from_secs(60)) }.is_old(now));
        assert!(Usage::default().is_old(now));
    }
}
