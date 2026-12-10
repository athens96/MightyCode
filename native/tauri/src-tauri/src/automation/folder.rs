//! MC-178: OS-event folder watch runtime (`TriggerSource::Folder`).
//!
//! Uses `notify::recommended_watcher` (FSEvents on macOS, ReadDirectoryChangesW on Windows, inotify on Linux) so the app
//! never busy-polls and stays idle with zero wake-ups when no files change.
//!
//! Safety & loop prevention:
//! - Debounces OS events until a file is quiet and its size stops changing (`debounce_secs`, default 4s).
//! - Ignores OS/app temporary files (`.DS_Store`, `.crdownload`, `.part`, `.tmp`, `.git/`, `.mighty/`, etc.).
//! - Enforces canonical path boundary (`folder_watch::is_within_root`) so symlinks escaping the watched folder are ignored.
//! - Suppresses self-write loops via [`folder_watch::LoopGuard`] (active bot run + post-run grace window + recent content hash
//!   deduplication for bot moves/renames) and works alongside default `oncePer: subject` (`<rel_path>@<hash>`) in `policy.rs`.
//! - Stops cleanly when the bot sleeps, is deleted, is paused, or the app closes (dropping the `notify` watcher).

use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::{Duration, Instant};

use mighty_core::automation::folder_watch::{
    self, DebounceQueue, FolderEventKind, LoopGuard, fingerprint_file, is_ignored_path, is_within_root, matches_patterns, resolve_folder,
};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use tokio::sync::mpsc;

use super::Job;
use crate::host::Host;

/// Grace window after a bot finishes a run during which file writes in its watched folder are still treated as self-writes.
const SELF_WRITE_GRACE_MS: u64 = 4_000;
/// Maximum existing files scanned during initial baseline seeding.
const MAX_SEED_FILES: usize = 4_096;
/// Maximum directory recursion depth when `recursive` is enabled.
const MAX_SEED_DEPTH: usize = 12;
/// Bounded channel capacity for raw OS notifications.
const RAW_EVENT_CAPACITY: usize = 512;

/// Resolves the watched root directory for `job`.
/// For a bot trigger, prefers the bot pane's own `working_folder` (independent bots keep their files there),
/// falling back to `job.workspace_path`.
pub(crate) fn target_folder(host: &Host, job: &Job, path: Option<&str>) -> Option<PathBuf> {
    let base = job
        .action()
        .bot()
        .and_then(|handle| {
            let view = host.view();
            view.snapshot.bot_pane(&handle).and_then(|pane| {
                pane.working_folder
                    .as_deref()
                    .filter(|f| !f.trim().is_empty())
                    .map(PathBuf::from)
                    .or_else(|| view.snapshot.workspace(pane.workspace_id()).map(|w| PathBuf::from(w.path())))
            })
        })
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| (!job.workspace_path.trim().is_empty()).then(|| PathBuf::from(&job.workspace_path)))?;
    Some(resolve_folder(path, &base, std::env::home_dir().as_deref()))
}

/// Whether the bot targeted by `job` is currently running a turn.
fn bot_is_running(host: &Host, job: &Job) -> bool {
    let Some(handle) = job.action().bot() else {
        return false;
    };
    let pane_id = {
        let view = host.view();
        view.snapshot.bot_pane(&handle).map(|p| p.id().to_string())
    };
    let Some(pane_id) = pane_id else {
        return false;
    };
    host.runs().is_some_and(|runs| runs.service.is_session_running(&pane_id))
}

/// Whether `job`'s bot (if any) is still present and awake.
pub(crate) fn bot_watch_active(host: &Host, job: &Job) -> bool {
    let Some(handle) = job.action().bot() else {
        return true;
    };
    let view = host.view();
    match view.snapshot.bot_pane(&handle) {
        Some(pane) => !pane.bot.as_ref().is_some_and(mighty_core::model::PaneBot::is_asleep),
        None => false,
    }
}

/// Seeds `guard` with the current files under `root` so pre-existing files do not trigger on startup.
fn seed_baseline(root: &Path, recursive: bool, guard: &mut LoopGuard) {
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut count = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            if count >= MAX_SEED_FILES {
                return;
            }
            let path = entry.path();
            if is_ignored_path(&path) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if recursive && depth < MAX_SEED_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if meta.is_file()
                && is_within_root(root, &path)
                && let Ok((_, hash)) = fingerprint_file(&path)
            {
                let canon = std::fs::canonicalize(&path).unwrap_or(path);
                guard.seed(canon, hash);
                count += 1;
            }
        }
    }
}

/// Runs the OS-event folder watcher task for `job` until aborted or the host closes.
pub(crate) async fn watch(weak: Weak<Host>, job: Job, path: Option<String>, patterns: Vec<String>, debounce_secs: u32, recursive: bool) {
    let Some(host) = weak.upgrade() else { return };
    let Some(root) = target_folder(&host, &job, path.as_deref()) else {
        super::triggers::set_problem_for(&host, &job, "folder", "folder.watch.failed", Some(host.locale.get("automation.folder.missing")));
        return;
    };

    // Create default `inbox/` automatically when `path` is unset and the parent bot/workspace folder exists.
    if path.as_deref().map(str::trim).unwrap_or("").is_empty() && host.writes() && root.parent().is_some_and(Path::is_dir) && !root.exists()
    {
        let _ = std::fs::create_dir_all(&root);
    }

    if !root.is_dir() {
        let reason = host.locale.get_with("automation.folder.notFound", &[("path", &root.display().to_string())]);
        super::triggers::set_problem_for(&host, &job, "folder", "folder.watch.failed", Some(reason));
        return;
    }

    let canon_root = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
    let root_display = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| root.display().to_string());
    let source_name = format!("folder:{root_display}");

    // Seed baseline off the async reactor.
    let seed_root = canon_root.clone();
    let mut guard = tauri::async_runtime::spawn_blocking(move || {
        let mut guard = LoopGuard::default();
        seed_baseline(&seed_root, recursive, &mut guard);
        guard
    })
    .await
    .unwrap_or_default();

    let (tx, mut rx) = mpsc::channel::<notify::Result<Event>>(RAW_EVENT_CAPACITY);
    let watcher_res = notify::recommended_watcher(move |res| {
        let _ = tx.try_send(res);
    });
    let mut watcher = match watcher_res {
        Ok(w) => w,
        Err(error) => {
            super::triggers::set_problem_for(&host, &job, &source_name, "folder.watch.failed", Some(error.to_string()));
            return;
        }
    };
    let mode = if recursive { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
    if let Err(error) = watcher.watch(&canon_root, mode) {
        super::triggers::set_problem_for(&host, &job, &source_name, "folder.watch.failed", Some(error.to_string()));
        return;
    }
    super::triggers::set_problem_for(&host, &job, &source_name, "folder.watch.failed", None);
    host.log.line(&format!("automation: folder trigger '{}' watching {}", job.name(), canon_root.display()));
    drop(host);

    let debounce_ms = u64::from(debounce_secs.clamp(folder_watch::MIN_DEBOUNCE_SECS, folder_watch::MAX_DEBOUNCE_SECS)) * 1_000;
    let epoch = Instant::now();
    let mut queue = DebounceQueue::default();

    // Keep `_watcher` alive until this task is aborted or returns.
    let _watcher = watcher;

    loop {
        if queue.is_empty() {
            // Completely idle: park on OS events with zero timers / zero wakeups.
            let Some(msg) = rx.recv().await else { return };
            ingest_notify_event(&canon_root, recursive, msg, &mut queue, &mut guard, epoch.elapsed().as_millis() as u64);
            continue;
        }

        // Wait either for the next OS event or a short debounce tick (250ms) until queued files settle.
        tokio::select! {
            maybe = rx.recv() => {
                let Some(msg) = maybe else { return };
                ingest_notify_event(&canon_root, recursive, msg, &mut queue, &mut guard, epoch.elapsed().as_millis() as u64);
            }
            _ = tokio::time::sleep(Duration::from_millis(250)) => {}
        }

        let now_ms = epoch.elapsed().as_millis() as u64;
        let ready = queue.drain_ready(now_ms, debounce_ms, |p| std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len()));
        if ready.is_empty() {
            continue;
        }

        let Some(host) = weak.upgrade() else { return };
        if host.closing() || !bot_watch_active(&host, &job) {
            return;
        }
        if super::paused() || super::policy::over(&job).is_some() {
            continue;
        }

        let bot_running = bot_is_running(&host, &job);
        if bot_running {
            guard.mark_bot_active(now_ms.saturating_add(SELF_WRITE_GRACE_MS));
        }

        let mut passed = 0usize;
        for (raw_path, _) in ready {
            if is_ignored_path(&raw_path) || !is_within_root(&canon_root, &raw_path) {
                continue;
            }
            let canon_file = match std::fs::canonicalize(&raw_path) {
                Ok(p) if p.is_file() => p,
                _ => continue,
            };
            let rel_path = match canon_file.strip_prefix(&canon_root) {
                Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            if !recursive && rel_path.contains('/') {
                continue;
            }
            let file_name = canon_file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if !matches_patterns(&rel_path, &file_name, &patterns) {
                continue;
            }

            let fp_path = canon_file.clone();
            let Ok(Ok((size, hash))) = tauri::async_runtime::spawn_blocking(move || fingerprint_file(&fp_path)).await else {
                continue;
            };
            let Some(kind) = guard.observe(&canon_file, &hash, now_ms, bot_running) else {
                continue;
            };

            let abs_str = canon_file.to_string_lossy().to_string();
            let event = folder_watch::event_of(&root_display, kind, &rel_path, &abs_str, size, &hash);
            let held = passed >= super::triggers::MAX_FIRES_A_LOOK;
            passed += super::triggers::deliver(&host, std::slice::from_ref(&job), event, held, |_, _| {});
        }
    }
}

fn ingest_notify_event(
    canon_root: &Path,
    recursive: bool,
    res: notify::Result<Event>,
    queue: &mut DebounceQueue,
    guard: &mut LoopGuard,
    now_ms: u64,
) {
    let Ok(event) = res else { return };
    let kind = match event.kind {
        EventKind::Create(_) => Some(FolderEventKind::Added),
        EventKind::Modify(_) => Some(FolderEventKind::Changed),
        EventKind::Remove(_) => {
            for path in event.paths {
                queue.remove(&path);
                guard.forget_path(&path);
            }
            return;
        }
        _ => None,
    };
    let Some(kind) = kind else { return };
    for path in event.paths {
        if is_ignored_path(&path) {
            continue;
        }
        if !recursive && path.parent().is_some_and(|parent| parent != canon_root) {
            // Check canonical parent in case macOS FSEvents reports `/var` vs `/private/var`.
            let parent_matches = path.parent().and_then(|p| std::fs::canonicalize(p).ok()).is_some_and(|p| p == canon_root);
            if !parent_matches {
                continue;
            }
        }
        let size = std::fs::metadata(&path).ok().filter(|m| m.is_file()).map(|m| m.len());
        if size.is_some() {
            queue.record(path, kind, now_ms, size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// End-to-end OS watcher test using `notify` on a temporary directory:
    /// - ignores `.crdownload` and `.DS_Store`
    /// - debounces a real created file
    /// - rejects symlinks escaping the watched directory
    /// - stops cleanly when dropped
    #[tokio::test]
    async fn os_folder_watcher_detects_new_file_ignores_temps_and_blocks_symlink_escape() {
        let base = std::env::temp_dir().join(format!("mc-folder-watch-test-{}", uuid::Uuid::new_v4().simple()));
        let watched = base.join("inbox");
        let outside = base.join("outside");
        std::fs::create_dir_all(&watched).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let canon_root = std::fs::canonicalize(&watched).unwrap();

        let (tx, mut rx) = mpsc::channel::<notify::Result<Event>>(64);
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.try_send(res);
        })
        .unwrap();
        watcher.watch(&canon_root, RecursiveMode::NonRecursive).unwrap();

        let mut queue = DebounceQueue::default();
        let mut guard = LoopGuard::default();
        let epoch = Instant::now();

        // Write temp files (ignored) and a real PDF (accepted) plus a symlink escape (blocked).
        std::fs::write(watched.join(".DS_Store"), b"junk").unwrap();
        std::fs::write(watched.join("partial.crdownload"), b"downloading").unwrap();
        std::fs::write(outside.join("secret.pdf"), b"secret").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.join("secret.pdf"), watched.join("escape.pdf")).unwrap();
        std::fs::write(watched.join("receipt.pdf"), b"%PDF-1.4 receipt content").unwrap();

        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let mut found = Vec::new();
        while tokio::time::Instant::now() < deadline && found.is_empty() {
            tokio::select! {
                Some(ev) = rx.recv() => {
                    ingest_notify_event(&canon_root, false, ev, &mut queue, &mut guard, epoch.elapsed().as_millis() as u64);
                }
                _ = tokio::time::sleep(Duration::from_millis(80)) => {
                    let now_ms = epoch.elapsed().as_millis() as u64;
                    let ready = queue.drain_ready(now_ms, 200, |p| std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len()));
                    for (path, _) in ready {
                        if !is_within_root(&canon_root, &path) {
                            continue;
                        }
                        if let Ok((size, hash)) = fingerprint_file(&path)
                            && let Some(kind) = guard.observe(&path, &hash, now_ms, false)
                        {
                            found.push((path.file_name().unwrap().to_string_lossy().to_string(), kind, size));
                        }
                    }
                }
            }
        }
        drop(watcher);
        let _ = std::fs::remove_dir_all(&base);

        assert_eq!(found.len(), 1, "expected only receipt.pdf, got {found:?}");
        assert_eq!(found[0].0, "receipt.pdf");
        assert_eq!(found[0].1, FolderEventKind::Added);
        assert!(found[0].2 > 0);
    }
}
