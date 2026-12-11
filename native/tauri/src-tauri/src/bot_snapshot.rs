//! MC-179: host integration for non-Git bot folder snapshots, 14-day retention, and one-click revert.
//!
//! Captures a snapshot of a bot's working folder synchronously BEFORE a turn starts whenever that folder is NOT inside a Git
//! repository (standalone bot folders `<data>/bots/<handle>` or ordinary document folders). Git repositories continue to use
//! the existing Git checkpoint machinery untouched.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use mighty_core::bot_snapshot::{FolderSnapshotSummary, SnapshotSkipReason};
use mighty_core::retention::RetentionPolicy;
use mighty_core::workspace_files;
use mighty_files::folder_snapshot::{self, CaptureOutcome, RestoreReport, SnapshotLimits, SnapshotManifest, SnapshotMeta};
use mighty_run::StartRunRequest;
use serde_json::json;

use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// Subdirectory under `<data_dir>` holding non-Git bot folder snapshots.
pub const STORE_DIR: &str = "bot-snapshots";

/// Tracks pending pre-turn snapshots for direct (non-automation) bot turns, keyed by `pane_id`.
///
/// Invariants (MC-179 r3):
/// - Works for EVERY provider (including providers outside `GRAPH_PROVIDERS`, where `Service::start` sets `graph_run_id = None`).
/// - Does not depend on `graph_run_id`, which `mighty-run::Service::start` overwrites after `start_run`.
/// - Because direct capture runs synchronously before send and a pane executes one turn at a time, registering a new capture for
///   `pane_id` replaces and returns any older stale pending capture so the caller deletes its directory immediately — keeping the
///   book strictly bounded to at most one pending capture per pane.
/// - `discard` removes the pending capture when sending fails or does not start, leaving nothing behind.
#[derive(Debug, Default)]
pub(crate) struct DirectCaptureBook {
    by_pane: HashMap<String, String>,
}

impl DirectCaptureBook {
    /// Registers a completed synchronous capture for `pane_id`.
    /// Returns any displaced older pending `snapshot_id` for that pane so the caller can delete its directory immediately.
    pub(crate) fn register_capture(&mut self, pane_id: &str, snapshot_id: String) -> Option<String> {
        self.by_pane.insert(pane_id.to_string(), snapshot_id)
    }

    /// Takes the pane's pending direct capture when its turn finishes.
    pub(crate) fn take_for_finish(&mut self, pane_id: &str) -> Option<String> {
        self.by_pane.remove(pane_id)
    }

    /// Discards the pane's pending capture when sending failed or did not start (only if it still matches `snapshot_id`).
    pub(crate) fn discard(&mut self, pane_id: &str, snapshot_id: &str) -> bool {
        if self.by_pane.get(pane_id).is_some_and(|cur| cur == snapshot_id) {
            self.by_pane.remove(pane_id);
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.by_pane.len()
    }
}

static ACTIVE_BY_RECORD: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
static ACTIVE_RECORD_BY_PANE: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
static DIRECT_BOOK: LazyLock<Mutex<DirectCaptureBook>> = LazyLock::new(Default::default);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn store_root(data_dir: &Path) -> PathBuf {
    data_dir.join(STORE_DIR)
}

/// Lightweight descriptor of a running session for active-run overlap checks.
#[derive(Debug, Clone)]
pub(crate) struct ActiveSessionInfo {
    pub pane_id: String,
    pub folder: Option<PathBuf>,
}

/// Pure check: whether any currently active session matches `target_pane` or works in the same / overlapping folder as
/// `target_folder` (equal, ancestor, or descendant).
pub(crate) fn has_active_run_overlap(
    active_sessions: &[ActiveSessionInfo],
    target_pane: Option<&str>,
    target_folder: Option<&Path>,
) -> bool {
    let canon_target = target_folder.map(|f| workspace_files::real_path(f).unwrap_or_else(|| f.to_path_buf()));
    for session in active_sessions {
        if target_pane.is_some_and(|p| p == session.pane_id) {
            return true;
        }
        if let (Some(target), Some(sess_dir)) = (canon_target.as_ref(), session.folder.as_ref()) {
            let canon_sess = workspace_files::real_path(sess_dir).unwrap_or_else(|| sess_dir.clone());
            if canon_sess == *target || workspace_files::contains(&canon_sess, target) || workspace_files::contains(target, &canon_sess) {
                return true;
            }
        }
    }
    false
}

/// Returns true if any run is currently active in `target_pane` or in a folder overlapping `target_folder`.
pub fn active_run_in_pane_or_folder(host: &Host, target_pane: Option<&str>, target_folder: Option<&Path>) -> bool {
    let service = host.runs().map(|r| r.service.clone());
    let active: Vec<ActiveSessionInfo> = {
        let view = host.view();
        view.snapshot
            .sessions()
            .iter()
            .filter(|s| s.status() == "running" || service.as_ref().is_some_and(|svc| svc.is_session_running(s.id())))
            .map(|s| {
                let folder = s
                    .working_folder
                    .as_deref()
                    .filter(|f| !f.is_empty())
                    .or_else(|| view.snapshot.workspace(s.workspace_id()).and_then(|w| w.path.as_deref()).filter(|p| !p.is_empty()))
                    .map(PathBuf::from);
                ActiveSessionInfo { pane_id: s.id().to_string(), folder }
            })
            .collect()
    };
    has_active_run_overlap(&active, target_pane, target_folder)
}

/// Resolves a local non-Git folder for a bot pane; returns `None` for non-bot panes, remote/SSH/mirror panes, or Git repos.
fn bot_non_git_folder(host: &Host, pane_id: &str) -> Option<(String, PathBuf)> {
    let (handle, folder) = {
        let view = host.view();
        let pane = view.snapshot.session(pane_id)?;
        let bot = pane.bot.as_ref()?;
        if pane.mirror.is_some() {
            return None;
        }
        let workspace = view.snapshot.workspace(pane.workspace_id())?;
        if workspace.remote.is_some() || workspace.is_ssh() {
            return None;
        }
        let folder =
            pane.working_folder.as_deref().filter(|f| !f.is_empty()).or_else(|| workspace.path.as_deref().filter(|p| !p.is_empty()))?;
        (bot.handle.clone(), PathBuf::from(folder))
    };
    if !folder.is_absolute() || !folder.is_dir() || folder_snapshot::is_git_repo(&folder) {
        return None;
    }
    Some((handle, folder))
}

/// Captures a pre-turn snapshot synchronously (on a blocking thread) before an automation bot run sends its prompt.
pub async fn capture_for_record(host: &Arc<Host>, pane_id: &str, record_id: &str, job_name: Option<&str>) {
    if !host.writes() || host.smoke.is_some() {
        return;
    }
    let Some((handle, folder)) = bot_non_git_folder(host, pane_id) else { return };
    let root = store_root(&host.data_dir);
    let meta = SnapshotMeta {
        bot_handle: Some(handle.clone()),
        pane_id: Some(pane_id.to_string()),
        run_id: None,
        record_id: Some(record_id.to_string()),
        label: job_name.map(str::to_string),
    };
    let captured = tauri::async_runtime::spawn_blocking(move || folder_snapshot::capture(&root, &folder, SnapshotLimits::default(), meta))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    let outcome = match captured {
        Ok(outcome) => outcome,
        Err(error) => {
            host.log.line(&format!("bot snapshot: capture failed for @{handle}: {error}"));
            return;
        }
    };
    let id = outcome.id().to_string();
    match &outcome {
        CaptureOutcome::Captured { file_count, total_bytes, .. } => {
            host.log.line(&format!("bot snapshot: captured {id} for @{handle} ({file_count} files, {total_bytes} bytes)"));
        }
        CaptureOutcome::Skipped { reason, .. } => {
            host.log.line(&format!("bot snapshot: skipped {id} for @{handle} ({reason:?})"));
        }
    }
    lock(&ACTIVE_BY_RECORD).insert(record_id.to_string(), id);
    lock(&ACTIVE_RECORD_BY_PANE).insert(pane_id.to_string(), record_id.to_string());
}

/// Finalizes the snapshot captured for `record_id` after the automation run finishes.
/// Drops no-op snapshots (zero file changes and not skipped) so storage stays tidy.
pub async fn finalize_for_record(host: &Arc<Host>, pane_id: &str, record_id: &str) -> Option<FolderSnapshotSummary> {
    let snapshot_id = lock(&ACTIVE_BY_RECORD).remove(record_id);
    {
        let mut by_pane = lock(&ACTIVE_RECORD_BY_PANE);
        if by_pane.get(pane_id).is_some_and(|rec| rec == record_id) {
            by_pane.remove(pane_id);
        }
    }
    let snapshot_id = snapshot_id?;
    let root = store_root(&host.data_dir);
    let id_for_finalize = snapshot_id.clone();
    let summary =
        tauri::async_runtime::spawn_blocking(move || folder_snapshot::finalize(&root, &id_for_finalize)).await.ok().and_then(Result::ok)?;
    if summary.changes.is_empty() && summary.skipped.is_none() {
        let cleanup_dir = store_root(&host.data_dir).join(&snapshot_id);
        let _ = tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(cleanup_dir)).await;
        return None;
    }
    Some(summary)
}

/// Captures a pre-turn snapshot synchronously (blocking the request start until complete) for a direct (non-automation) bot turn,
/// keyed by `pane_id`. Replaces and deletes any older stale pending capture for that pane.
/// Returns `Some(snapshot_id)` so the caller can call [`discard_direct_run`] if the send fails or does not start.
pub async fn capture_for_direct_run(host: &Arc<Host>, pane_id: &str, input: &str) -> Option<String> {
    if !host.writes() || host.smoke.is_some() {
        return None;
    }
    // Automation runs own their own synchronous capture via `capture_for_record`.
    if lock(&ACTIVE_RECORD_BY_PANE).contains_key(pane_id) {
        return None;
    }
    let (handle, folder) = bot_non_git_folder(host, pane_id)?;
    let root = store_root(&host.data_dir);
    let label = mighty_core::normalize::shortened(input);
    let meta = SnapshotMeta { bot_handle: Some(handle.clone()), pane_id: Some(pane_id.to_string()), run_id: None, record_id: None, label };
    let capture_root = root.clone();
    let captured =
        tauri::async_runtime::spawn_blocking(move || folder_snapshot::capture(&capture_root, &folder, SnapshotLimits::default(), meta))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
    let outcome = match captured {
        Ok(outcome) => outcome,
        Err(error) => {
            host.log.line(&format!("bot snapshot: direct turn capture failed for @{handle}: {error}"));
            return None;
        }
    };
    let id = outcome.id().to_string();
    let displaced = lock(&DIRECT_BOOK).register_capture(pane_id, id.clone());
    if let Some(old_id) = displaced {
        let stale = root.join(old_id);
        let _ = tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(stale)).await;
    }
    host.log.line(&format!("bot snapshot: captured direct turn snapshot {id} for @{handle}"));
    Some(id)
}

/// Removes and deletes a direct-turn capture when the run never started (e.g. rejected or failed before spawning).
pub async fn discard_direct_run(host: &Arc<Host>, pane_id: &str, snapshot_id: &str) {
    if lock(&DIRECT_BOOK).discard(pane_id, snapshot_id) {
        let cleanup = store_root(&host.data_dir).join(snapshot_id);
        let _ = tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(cleanup)).await;
    }
}

/// Minimal hook called from `runs.rs` when a request starts: direct-turn snapshots are already captured synchronously before
/// send and keyed by pane (independent of `request.graph_run_id`), so nothing needs to happen here.
pub fn on_request_starting(_host: &Arc<Host>, _request: &StartRunRequest) {}

/// Finalizes a direct-turn snapshot on disk, deleting no-op snapshots (zero changes and not skipped).
fn finalize_direct_snapshot(store_root: &Path, snapshot_id: &str) -> Option<FolderSnapshotSummary> {
    let summary = folder_snapshot::finalize(store_root, snapshot_id).ok()?;
    if summary.changes.is_empty() && summary.skipped.is_none() {
        let _ = std::fs::remove_dir_all(store_root.join(snapshot_id));
        return None;
    }
    Some(summary)
}

/// Minimal hook called from `runs.rs` when a turn ends: takes and finalizes the pane's pending direct-turn snapshot.
pub fn on_run_finished(host: &Arc<Host>, pane_id: &str, _status: &str) {
    // If an automation record owns this pane's current turn, `finalize_for_record` handles it.
    if lock(&ACTIVE_RECORD_BY_PANE).contains_key(pane_id) {
        return;
    }
    let Some(snapshot_id) = lock(&DIRECT_BOOK).take_for_finish(pane_id) else { return };
    let root = store_root(&host.data_dir);
    let host_clone = host.clone();
    tauri::async_runtime::spawn(async move {
        let id = snapshot_id.clone();
        let summary = tauri::async_runtime::spawn_blocking(move || finalize_direct_snapshot(&root, &id)).await.ok().flatten();
        if summary.is_some() {
            host_clone.schedule();
        }
    });
}

/// Recent direct-turn snapshots for a bot pane that are not already attached to an automation `RunRecord`.
pub fn recent_direct_for_bot(
    host: &Host,
    handle: &str,
    pane_id: &str,
    attached_ids: &HashSet<String>,
    limit: usize,
) -> Vec<SnapshotManifest> {
    let root = store_root(&host.data_dir);
    folder_snapshot::list_for_bot(&root, handle, pane_id, limit.saturating_mul(2))
        .into_iter()
        .filter(|m| !attached_ids.contains(&m.id) && (!m.changes.is_empty() || m.skipped.is_some()))
        .take(limit)
        .collect()
}

/// Prunes expired non-Git bot snapshots using the profile retention policy (14 days default).
pub fn prune(data_dir: &Path, policy: &RetentionPolicy) -> (usize, u64) {
    folder_snapshot::prune(&store_root(data_dir), policy.snapshot_keep_days, folder_snapshot::DEFAULT_MAX_STORE_BYTES)
}

/// Formats a localized status note describing a [`RestoreReport`].
pub fn restore_note(l: &mighty_core::locale::Locale, report: &RestoreReport) -> String {
    let reverted = report.restored.len() + report.trashed.len() + report.moved_back.len();
    if !report.conflicts.is_empty() {
        let names = report.conflicts.iter().map(|c| c.path.as_str()).collect::<Vec<_>>().join(", ");
        return l.get_with("bot.snapshot.revertConflict", &[("count", &report.conflicts.len().to_string()), ("files", &names)]);
    }
    if !report.refused.is_empty() || !report.errors.is_empty() {
        let count = report.refused.len() + report.errors.len();
        return l.get_with("bot.snapshot.revertPartial", &[("reverted", &reverted.to_string()), ("failed", &count.to_string())]);
    }
    if reverted == 0 {
        return l.get("bot.snapshot.revertUnchanged");
    }
    l.get_with("bot.snapshot.reverted", &[("count", &reverted.to_string())])
}

/// Localized explanation for a skipped snapshot reason.
pub fn skipped_words(l: &mighty_core::locale::Locale, reason: &SnapshotSkipReason) -> String {
    let mb = |b: u64| format!("{:.1}MB", (b as f64) / (1024.0 * 1024.0));
    match reason {
        SnapshotSkipReason::TooManyFiles { count, limit } => {
            l.get_with("bot.snapshot.skippedFiles", &[("count", &count.to_string()), ("limit", &limit.to_string())])
        }
        SnapshotSkipReason::TooLarge { bytes, limit } => {
            l.get_with("bot.snapshot.skippedSize", &[("size", &mb(*bytes)), ("limit", &mb(*limit))])
        }
        SnapshotSkipReason::StoreFull { used, limit } => {
            l.get_with("bot.snapshot.skippedStoreFull", &[("size", &mb(*used)), ("limit", &mb(*limit))])
        }
    }
}

pub fn register(methods: &mut Registry) {
    methods.add("botSnapshotRevert", |host: Arc<Host>, args| async move {
        let id = arg(&args, "snapshotId").unwrap_or_default().trim().to_string();
        if !folder_snapshot::is_valid_id(&id) {
            return Ok(json!({ "error": host.locale.get("bot.snapshot.notFound") }));
        }
        let root = store_root(&host.data_dir);
        let manifest = match folder_snapshot::load_manifest(&root, &id) {
            Ok(m) => m,
            Err(_) => return Ok(json!({ "error": host.locale.get("bot.snapshot.notFound") })),
        };
        // Refuse restore while the bot's pane (or any pane in its folder) has an active run.
        if active_run_in_pane_or_folder(&host, manifest.meta.pane_id.as_deref(), Some(Path::new(&manifest.folder))) {
            return Ok(json!({ "error": host.locale.get("bot.snapshot.activeRun") }));
        }
        let trash = crate::platform::file_trash();
        let id_for_restore = id.clone();
        let restored = tauri::async_runtime::spawn_blocking(move || folder_snapshot::restore(&root, &id_for_restore, trash.as_ref()))
            .await
            .map_err(|e| e.to_string())?;
        match restored {
            Ok(report) => {
                if let Some(reverted_at) = report.reverted_at.as_deref() {
                    crate::automation::mark_snapshot_reverted(&host, &id, reverted_at);
                    crate::bot_report::mark_snapshot_reverted(&host, &id, reverted_at);
                    host.schedule();
                }
                let note = restore_note(&host.locale, &report);
                Ok(json!({
                    "ok": report.is_clean(),
                    "note": note,
                    "report": report,
                }))
            }
            Err(error) => Ok(json!({ "error": error })),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::locale::Locale;
    use mighty_files::folder_snapshot::{ConflictReason, RestoreConflict};

    #[test]
    fn localized_snapshot_notes_render_cleanly_in_every_language() {
        for lang in ["ko", "en", "ja", "zh"] {
            let l = Locale::new(lang);
            let clean = RestoreReport {
                snapshot_id: "s1".into(),
                restored: vec!["a.txt".into()],
                trashed: vec!["b.txt".into()],
                moved_back: vec![],
                skipped_unchanged: vec![],
                conflicts: vec![],
                refused: vec![],
                errors: vec![],
                reverted_at: Some("2026-12-10T00:00:00Z".into()),
            };
            let note = restore_note(&l, &clean);
            assert!(!note.contains("bot.snapshot."), "{lang:?}: {note}");
            assert!(note.contains('2'), "{lang:?}: {note}");

            let conflicted = RestoreReport {
                conflicts: vec![RestoreConflict { path: "notes.md".into(), reason: ConflictReason::ModifiedAfterRun }],
                ..clean.clone()
            };
            let cnote = restore_note(&l, &conflicted);
            assert!(!cnote.contains("bot.snapshot."), "{lang:?}: {cnote}");
            assert!(cnote.contains("notes.md"), "{lang:?}: {cnote}");

            let skip_files = skipped_words(&l, &SnapshotSkipReason::TooManyFiles { count: 6000, limit: 5000 });
            assert!(!skip_files.contains("bot.snapshot."), "{lang:?}: {skip_files}");
            assert!(skip_files.contains("6000"), "{lang:?}: {skip_files}");

            let skip_size = skipped_words(&l, &SnapshotSkipReason::TooLarge { bytes: 150 * 1024 * 1024, limit: 100 * 1024 * 1024 });
            assert!(!skip_size.contains("bot.snapshot."), "{lang:?}: {skip_size}");
            assert!(skip_size.contains("150.0MB"), "{lang:?}: {skip_size}");

            let skip_store = skipped_words(&l, &SnapshotSkipReason::StoreFull { used: 512 * 1024 * 1024, limit: 512 * 1024 * 1024 });
            assert!(!skip_store.contains("bot.snapshot."), "{lang:?}: {skip_store}");
            assert!(skip_store.contains("512.0MB"), "{lang:?}: {skip_store}");
        }
    }

    /// Review r3 MAJOR: overwriting or clearing `request.graph_run_id` inside `mighty-run::Service::start`
    /// (both for `GRAPH_PROVIDERS` and non-`GRAPH_PROVIDERS` like `pi` / `opencode` / `hermes`) MUST NOT break
    /// direct-turn snapshot finalization.
    #[test]
    fn direct_turn_finalizes_even_when_service_overwrites_or_clears_graph_run_id() {
        let root = std::env::temp_dir().join(format!("mighty-direct-r3-{}", uuid::Uuid::new_v4().simple()));
        let store = root.join("store");
        let folder = root.join("bot-docs");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("memo.md"), "before\n").unwrap();

        let mut book = DirectCaptureBook::default();

        for (provider, service_graph_run_id) in
            [("claude", Some(mighty_core::wire::new_id())), ("pi", None), ("opencode", None), ("hermes", None)]
        {
            // 1. Pre-send synchronous capture (like `composer::start_run` / `phone::start_mobile_run`).
            let meta = SnapshotMeta {
                bot_handle: Some("tidy".into()),
                pane_id: Some("pane-1".into()),
                run_id: None,
                record_id: None,
                label: Some(format!("turn for {provider}")),
            };
            let captured = folder_snapshot::capture(&store, &folder, SnapshotLimits::default(), meta).unwrap();
            let snap_id = captured.id().to_string();
            assert_eq!(book.register_capture("pane-1", snap_id.clone()), None);
            assert_eq!(book.len(), 1);

            // 2. Simulate `mighty-run::Service::start` overwriting `request.graph_run_id` (to a new UUID or None).
            let mut request = StartRunRequest::new("pane-1", "ws-1", "claude", "update memo");
            request.provider = provider.into();
            request.graph_run_id = service_graph_run_id;
            // `on_request_starting` sees the overwritten/cleared `graph_run_id` and must not disturb the pane's capture.
            assert_eq!(request.session_id, "pane-1");

            // 3. Bot mutates a file during the turn.
            std::fs::write(folder.join("memo.md"), format!("after {provider}\n")).unwrap();

            // 4. `on_run_finished` takes the pane's pending capture and finalizes it regardless of `graph_run_id`.
            let taken = book.take_for_finish("pane-1").expect("pending capture must be found");
            assert_eq!(taken, snap_id);
            assert_eq!(book.len(), 0, "book must be empty after finish");
            let summary = finalize_direct_snapshot(&store, &taken).expect("modified file produces finalized summary");
            assert_eq!(summary.id, snap_id);
            assert_eq!(summary.changes.len(), 1);
            assert_eq!(summary.changes[0].path, "memo.md");
            assert_eq!(summary.changes[0].status, "M");
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Review r3 MAJOR: book stays strictly bounded (<= 1 pending capture per pane), replacing and deleting stale dirs,
    /// and a failed/not-started send leaves nothing in the book or on disk.
    #[test]
    fn direct_capture_book_stays_bounded_and_discards_failed_or_superseded_captures() {
        let root = std::env::temp_dir().join(format!("mighty-direct-bound-{}", uuid::Uuid::new_v4().simple()));
        let store = root.join("store");
        let folder = root.join("bot-docs");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), "hello\n").unwrap();

        let mut book = DirectCaptureBook::default();

        // Two turns on the same pane without a finish in between -> at most 1 pending capture; stale dir deleted.
        let id1 = folder_snapshot::capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        assert_eq!(book.register_capture("pane-1", id1.clone()), None);
        assert!(store.join(&id1).is_dir());

        let id2 = folder_snapshot::capture(&store, &folder, SnapshotLimits::default(), SnapshotMeta::default()).unwrap().id().to_string();
        let displaced = book.register_capture("pane-1", id2.clone());
        assert_eq!(displaced.as_deref(), Some(id1.as_str()));
        if let Some(old) = displaced {
            std::fs::remove_dir_all(store.join(old)).unwrap();
        }
        assert_eq!(book.len(), 1, "two turns on one pane leave at most one pending capture");
        assert!(!store.join(&id1).exists(), "displaced stale snapshot dir must be deleted");
        assert!(store.join(&id2).is_dir());

        // Discarding an outdated id does NOT remove the active id2; discarding id2 cleans both book and disk.
        assert!(!book.discard("pane-1", &id1));
        assert_eq!(book.len(), 1);
        assert!(book.discard("pane-1", &id2));
        std::fs::remove_dir_all(store.join(&id2)).unwrap();
        assert_eq!(book.len(), 0, "failed/not-started send leaves nothing in book");
        assert!(!store.join(&id2).exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Review #1(d) & #5: active run detection catches the same pane, same folder, child folder, and parent folder.
    #[test]
    fn active_run_overlap_blocks_same_pane_and_overlapping_folders() {
        let root = std::env::temp_dir().join(format!("mighty-overlap-{}", uuid::Uuid::new_v4().simple()));
        let docs = root.join("docs");
        let child = docs.join("sub");
        let other = root.join("other");
        std::fs::create_dir_all(&child).unwrap();
        std::fs::create_dir_all(&other).unwrap();

        let active = vec![ActiveSessionInfo { pane_id: "pane-a".into(), folder: Some(docs.clone()) }];
        assert!(has_active_run_overlap(&active, Some("pane-a"), None), "same pane blocked");
        assert!(has_active_run_overlap(&active, Some("pane-b"), Some(&docs)), "same folder blocked");
        assert!(has_active_run_overlap(&active, Some("pane-b"), Some(&child)), "child folder blocked");
        assert!(has_active_run_overlap(&active, Some("pane-b"), Some(&root)), "ancestor folder blocked");
        assert!(!has_active_run_overlap(&active, Some("pane-b"), Some(&other)), "unrelated pane & folder allowed");

        let _ = std::fs::remove_dir_all(&root);
    }
}
