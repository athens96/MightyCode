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
//!   Files that arrive while the bot runs are held, and once it is done those the person dropped (a modification time from before
//!   the run, content the folder did not have) are delivered; the bot's own writes never are.
//! - Stops cleanly when the bot sleeps, is deleted, is paused, or the app closes (dropping the `notify` watcher).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime};

use mighty_core::automation::folder_watch::{
    self, DebounceQueue, FolderEventKind, HeldFile, LoopGuard, fingerprint_file, is_ignored_path, is_within_root, matches_patterns,
    resolve_folder,
};
use mighty_core::model::PaneBot;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use tokio::sync::mpsc;

use super::Job;
use crate::host::Host;

/// Grace window after a bot finishes a run during which file writes in its watched folder are still treated as self-writes.
const SELF_WRITE_GRACE_MS: u64 = 4_000;
/// Maximum recent `(start, end + grace)` windows kept per bot.
const MAX_BOT_RUN_WINDOWS: usize = 64;
/// Maximum existing files scanned during initial baseline seeding.
const MAX_SEED_FILES: usize = 4_096;
/// Maximum directory recursion depth when `recursive` is enabled.
const MAX_SEED_DEPTH: usize = 12;
/// Bounded channel capacity for raw OS notifications.
const RAW_EVENT_CAPACITY: usize = 512;

#[derive(Debug, Default)]
struct BotRunTracker {
    active_runs: usize,
    active_since: Option<Instant>,
    windows: VecDeque<(Instant, Instant)>,
}

fn bot_runs() -> &'static Mutex<HashMap<String, BotRunTracker>> {
    static RUNS: OnceLock<Mutex<HashMap<String, BotRunTracker>>> = OnceLock::new();
    RUNS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bot_key_for_session(host: &Host, session_id: &str) -> Option<String> {
    let view = host.view();
    let pane = view.snapshot.session(session_id)?;
    if let Some(bot) = &pane.bot {
        return Some(PaneBot::key(&bot.handle));
    }
    let parent_id = pane.parent_session_id.as_deref()?;
    let parent = view.snapshot.session(parent_id)?;
    parent.bot.as_ref().map(|bot| PaneBot::key(&bot.handle))
}

fn record_bot_run_started(bot_key: &str, at: Instant) {
    let mut map = super::lock(bot_runs());
    let entry = map.entry(bot_key.to_string()).or_default();
    if entry.active_runs == 0 {
        entry.active_since = Some(at);
    }
    entry.active_runs = entry.active_runs.saturating_add(1);
}

fn record_bot_run_finished(bot_key: &str, end: Instant, grace: Duration) {
    let mut map = super::lock(bot_runs());
    let entry = map.entry(bot_key.to_string()).or_default();
    let start = if entry.active_runs > 0 {
        entry.active_runs -= 1;
        if entry.active_runs == 0 { entry.active_since.take().unwrap_or(end) } else { entry.active_since.unwrap_or(end) }
    } else {
        end
    };
    let until = end + grace;
    entry.windows.push_back((start, until));
    while entry.windows.len() > MAX_BOT_RUN_WINDOWS {
        entry.windows.pop_front();
    }
}

fn bot_was_active_at(bot_key: &str, at: Instant) -> bool {
    let map = super::lock(bot_runs());
    let Some(entry) = map.get(bot_key) else {
        return false;
    };
    if entry.active_runs > 0 && entry.active_since.is_some_and(|start| at >= start) {
        return true;
    }
    entry.windows.iter().any(|&(start, end)| at >= start && at <= end)
}

/// When the bot's run that `at` fell in (or its grace period) started.
fn bot_run_start_at(bot_key: &str, at: Instant) -> Option<Instant> {
    let map = super::lock(bot_runs());
    let entry = map.get(bot_key)?;
    let windows = entry.windows.iter().filter(|&&(start, end)| at >= start && at <= end).map(|&(start, _)| start);
    let active = entry.active_since.filter(|start| entry.active_runs > 0 && at >= *start);
    windows.chain(active).min()
}

/// Whether the person dropped the held file at `path` while the bot ran: it still has the held content, and its modification time
/// is from before `run_started` (a file copied or moved in keeps its own; whatever the bot writes gets one inside the run). Its
/// size when so.
fn dropped_by_person(path: &Path, held: &HeldFile, run_started: SystemTime) -> Option<u64> {
    let modified = std::fs::symlink_metadata(path).ok().filter(|m| m.is_file())?.modified().ok()?;
    if modified >= run_started {
        return None;
    }
    let (size, hash) = fingerprint_file(path).ok()?;
    (hash == held.hash).then_some(size)
}

fn bot_is_in_grace_or_active(bot_key: &str, now: Instant) -> bool {
    let map = super::lock(bot_runs());
    let Some(entry) = map.get(bot_key) else {
        return false;
    };
    entry.active_runs > 0 || entry.windows.iter().any(|&(_, end)| now <= end)
}

/// Called from `runs.rs` when a run starts so folder triggers targeting that bot suppress self-writes regardless of debounce timing.
pub(crate) fn on_bot_run_started(host: &Host, session_id: &str) {
    if let Some(key) = bot_key_for_session(host, session_id) {
        record_bot_run_started(&key, Instant::now());
    }
}

/// Called from `runs.rs` when a run finishes, extending the suppression window through `end + SELF_WRITE_GRACE_MS`.
pub(crate) fn on_bot_run_finished(host: &Host, session_id: &str) {
    if let Some(key) = bot_key_for_session(host, session_id) {
        record_bot_run_finished(&key, Instant::now(), Duration::from_millis(SELF_WRITE_GRACE_MS));
    }
}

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
    let bot_key = job.action().bot().map(|h| PaneBot::key(&h));
    let epoch = Instant::now();
    let mut queue = DebounceQueue::default();

    // Keep `_watcher` alive until this task is aborted or returns.
    let _watcher = watcher;

    loop {
        if queue.is_empty() && !guard.has_held() {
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
        if ready.is_empty() && !guard.has_held() {
            continue;
        }

        let Some(host) = weak.upgrade() else { return };
        if host.closing() || !bot_watch_active(&host, &job) {
            return;
        }
        if super::paused() || super::policy::over(&job).is_some() {
            continue;
        }

        let now_instant = epoch + Duration::from_millis(now_ms);
        let bot_running = bot_is_running(&host, &job) || bot_key.as_deref().is_some_and(|k| bot_is_in_grace_or_active(k, now_instant));
        if bot_running {
            guard.mark_bot_active(now_ms.saturating_add(SELF_WRITE_GRACE_MS));
        }

        let mut passed = 0usize;
        // The bot is done: the files the person dropped while it ran are delivered now; the bot's own never are.
        let held = guard.take_held(now_ms, bot_running);
        if !held.is_empty() {
            let (now_wall, now_at) = (SystemTime::now(), Instant::now());
            // A run whose start is unknown leaves its files the bot's, as before.
            let checks: Vec<(PathBuf, HeldFile, Option<SystemTime>)> = held
                .into_iter()
                .map(|(path, file)| {
                    let first_at = epoch + Duration::from_millis(file.first_event_ms);
                    let started = bot_key.as_deref().and_then(|k| bot_run_start_at(k, first_at));
                    let started = started.and_then(|at| now_wall.checked_sub(now_at.saturating_duration_since(at)));
                    (path, file, started)
                })
                .collect();
            let Ok(sizes) = tauri::async_runtime::spawn_blocking(move || {
                checks
                    .into_iter()
                    .map(|(path, file, started)| {
                        let size = started.and_then(|started| dropped_by_person(&path, &file, started));
                        (path, file, size)
                    })
                    .collect::<Vec<_>>()
            })
            .await
            else {
                continue;
            };
            for (path, file, size) in sizes {
                let Some(kind) = guard.settle_held(&path, &file, size.is_some()) else { continue };
                let Ok(rel) = path.strip_prefix(&canon_root) else { continue };
                let rel_path = rel.to_string_lossy().replace('\\', "/");
                let abs_str = path.to_string_lossy().to_string();
                let event = folder_watch::event_of(&root_display, kind, &rel_path, &abs_str, size.unwrap_or_default(), &file.hash);
                let held_back = passed >= super::triggers::MAX_FIRES_A_LOOK;
                passed += super::triggers::deliver(&host, std::slice::from_ref(&job), event, held_back, |_, _| {});
            }
        }
        for ready_file in ready {
            let raw_path = ready_file.path;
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
            let first_at = epoch + Duration::from_millis(ready_file.first_event_ms);
            let last_at = epoch + Duration::from_millis(ready_file.last_event_ms);
            let arrived_during_bot_run =
                bot_key.as_deref().is_some_and(|k| bot_was_active_at(k, first_at) || bot_was_active_at(k, last_at));
            let Some(kind) = guard.observe_event(
                &canon_file,
                &hash,
                ready_file.first_event_ms,
                ready_file.last_event_ms,
                now_ms,
                bot_running || arrived_during_bot_run,
            ) else {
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

    /// MC-178: of the files held while the bot ran, one the person copied in (its modification time from before the run) is theirs;
    /// one the bot wrote during the run, or one that changed since it was held, is not.
    #[test]
    fn a_held_file_is_the_persons_only_when_it_predates_the_run() {
        let base = std::env::temp_dir().join(format!("mc-folder-held-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&base).unwrap();
        let run_started = SystemTime::now() - Duration::from_secs(30);
        let dropped = base.join("second.pdf");
        std::fs::write(&dropped, b"%PDF the person's file").unwrap();
        std::fs::File::options().write(true).open(&dropped).unwrap().set_modified(run_started - Duration::from_secs(3_600)).unwrap();
        let written = base.join("summary.md");
        std::fs::write(&written, b"the bot's summary").unwrap();
        let held = |path: &Path| HeldFile { hash: fingerprint_file(path).unwrap().1, kind: FolderEventKind::Added, first_event_ms: 0 };
        let (dropped_held, written_held) = (held(&dropped), held(&written));
        assert_eq!(dropped_by_person(&dropped, &dropped_held, run_started), Some(22));
        assert_eq!(dropped_by_person(&written, &written_held, run_started), None, "the bot wrote it during the run");
        std::fs::write(&dropped, b"%PDF changed since").unwrap();
        std::fs::File::options().write(true).open(&dropped).unwrap().set_modified(run_started - Duration::from_secs(3_600)).unwrap();
        assert_eq!(dropped_by_person(&dropped, &dropped_held, run_started), None, "not the content that was held");
        let _ = std::fs::remove_dir_all(&base);
    }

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
                    for ready_file in ready {
                        let path = ready_file.path;
                        if !is_within_root(&canon_root, &path) {
                            continue;
                        }
                        if let Ok((size, hash)) = fingerprint_file(&path)
                            && let Some(kind) = guard.observe_event(
                                &path,
                                &hash,
                                ready_file.first_event_ms,
                                ready_file.last_event_ms,
                                now_ms,
                                false,
                            )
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

    #[test]
    fn bot_run_lifecycle_hooks_suppress_write_drained_after_bot_stops() {
        let bot_key = format!("test-bot-{}", uuid::Uuid::new_v4().simple());
        let epoch = Instant::now();
        let mut queue = DebounceQueue::default();
        let mut guard = LoopGuard::default();

        // Bot starts at +100ms, writes a file at +200ms, finishes at +300ms (with 4s grace -> busy through +4300ms).
        record_bot_run_started(&bot_key, epoch + Duration::from_millis(100));
        let bot_file = PathBuf::from("/inbox/bot-result.csv");
        queue.record(bot_file.clone(), FolderEventKind::Added, 200, Some(64));
        record_bot_run_finished(&bot_key, epoch + Duration::from_millis(300), Duration::from_millis(SELF_WRITE_GRACE_MS));

        // Drain happens at +5500ms (5s debounce): bot is already stopped AND grace has expired!
        let now_ms = 5_500;
        let ready = queue.drain_ready(now_ms, 5_000, |_| Some(64));
        assert_eq!(ready.len(), 1);
        let rf = &ready[0];
        let first_at = epoch + Duration::from_millis(rf.first_event_ms);
        let last_at = epoch + Duration::from_millis(rf.last_event_ms);
        let now_at = epoch + Duration::from_millis(now_ms);
        assert!(!bot_is_in_grace_or_active(&bot_key, now_at), "bot is no longer running or in grace at drain time");
        assert!(bot_was_active_at(&bot_key, first_at), "file arrival overlapped bot run");

        let suppressed =
            bot_is_in_grace_or_active(&bot_key, now_at) || bot_was_active_at(&bot_key, first_at) || bot_was_active_at(&bot_key, last_at);
        assert_eq!(
            guard.observe_event(&rf.path, "hash-bot", rf.first_event_ms, rf.last_event_ms, now_ms, suppressed),
            None,
            "file written during bot run must not re-trigger when drained after bot stopped"
        );

        // A user file dropped at +6000ms (after grace ended) and drained at +11500ms fires normally.
        let user_file = PathBuf::from("/inbox/user-drop.pdf");
        queue.record(user_file.clone(), FolderEventKind::Added, 6_000, Some(128));
        let ready = queue.drain_ready(11_500, 5_000, |_| Some(128));
        assert_eq!(ready.len(), 1);
        let rf = &ready[0];
        let first_at = epoch + Duration::from_millis(rf.first_event_ms);
        let last_at = epoch + Duration::from_millis(rf.last_event_ms);
        let now_at = epoch + Duration::from_millis(11_500);
        let suppressed =
            bot_is_in_grace_or_active(&bot_key, now_at) || bot_was_active_at(&bot_key, first_at) || bot_was_active_at(&bot_key, last_at);
        assert!(!suppressed);
        assert_eq!(
            guard.observe_event(&rf.path, "hash-user", rf.first_event_ms, rf.last_event_ms, 11_500, suppressed),
            Some(FolderEventKind::Added)
        );
    }
}
