//! MC-179: host integration for non-Git bot folder snapshots, 14-day retention, and one-click revert.
//!
//! Captures a snapshot of a bot's working folder synchronously BEFORE a turn starts whenever that folder is NOT inside a Git
//! repository (standalone bot folders `<data>/bots/<handle>` or ordinary document folders). Git repositories continue to use
//! the existing Git checkpoint machinery untouched.

use std::collections::{HashMap, HashSet, VecDeque};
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

/// Maximum finished run ids retained in [`DirectCaptureBook`] to guard against late registrations.
const MAX_FINISHED_RUN_IDS: usize = 512;

#[derive(Debug, Clone)]
struct ActiveDirectCapture {
    pane_id: String,
    snapshot_id: String,
}

/// Tracks pre-turn snapshots for direct (non-automation) bot turns, keyed strictly by `run_id`.
///
/// Invariants (MC-179 review #2):
/// - Captures are keyed by `run_id`, never just by `pane_id`.
/// - If a turn finishes before a capture registers, `register_capture` rejects it so the caller deletes the stale snapshot dir.
/// - Finishing a second turn can NEVER finalize or reuse a stale capture from an earlier turn.
#[derive(Debug, Default)]
pub(crate) struct DirectCaptureBook {
    by_run: HashMap<String, ActiveDirectCapture>,
    latest_run_by_pane: HashMap<String, String>,
    finished_runs: HashSet<String>,
    finished_order: VecDeque<String>,
}

impl DirectCaptureBook {
    fn mark_finished(&mut self, run_id: &str) {
        if self.finished_runs.insert(run_id.to_string()) {
            self.finished_order.push_back(run_id.to_string());
            while self.finished_order.len() > MAX_FINISHED_RUN_IDS {
                if let Some(evicted) = self.finished_order.pop_front() {
                    self.finished_runs.remove(&evicted);
                }
            }
        }
    }

    /// Registers a completed capture for `(pane_id, run_id)`.
    /// Returns `Err(())` if `run_id` has already finished (caller must discard the snapshot on disk).
    pub(crate) fn register_capture(&mut self, pane_id: &str, run_id: &str, snapshot_id: String) -> Result<(), ()> {
        if self.finished_runs.contains(run_id) {
            return Err(());
        }
        self.by_run.insert(run_id.to_string(), ActiveDirectCapture { pane_id: pane_id.to_string(), snapshot_id });
        self.latest_run_by_pane.insert(pane_id.to_string(), run_id.to_string());
        Ok(())
    }

    /// Notes that `run_id` started on `pane_id` (updates the pane's latest run id even if no snapshot was captured).
    pub(crate) fn note_run_started(&mut self, pane_id: &str, run_id: &str) {
        if !self.finished_runs.contains(run_id) {
            self.latest_run_by_pane.insert(pane_id.to_string(), run_id.to_string());
        }
    }

    /// Marks the turn finished and pops ONLY the snapshot belonging to that `run_id`.
    pub(crate) fn finish_run(&mut self, pane_id: &str, run_id: Option<&str>) -> Option<String> {
        let resolved = match run_id.filter(|r| !r.is_empty()) {
            Some(id) => {
                if self.latest_run_by_pane.get(pane_id).is_some_and(|cur| cur == id) {
                    self.latest_run_by_pane.remove(pane_id);
                }
                id.to_string()
            }
            None => self.latest_run_by_pane.remove(pane_id)?,
        };
        self.mark_finished(&resolved);
        self.by_run.remove(&resolved).map(|entry| entry.snapshot_id)
    }

    /// Discards an unused capture (for example when starting the run failed or was rejected).
    pub(crate) fn discard_run(&mut self, run_id: &str) -> Option<String> {
        self.mark_finished(run_id);
        let removed = self.by_run.remove(run_id)?;
        if self.latest_run_by_pane.get(&removed.pane_id).is_some_and(|cur| cur == run_id) {
            self.latest_run_by_pane.remove(&removed.pane_id);
        }
        Some(removed.snapshot_id)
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
        .ok()
        .and_then(Result::ok);
    let Some(outcome) = captured else { return };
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
/// keyed strictly by `run_id`. Returns `true` if a capture was registered and must be discarded if the run fails to start.
pub async fn capture_for_direct_run(host: &Arc<Host>, pane_id: &str, run_id: &str, input: &str) -> bool {
    if !host.writes() || host.smoke.is_some() || run_id.is_empty() {
        return false;
    }
    // Automation runs own their own synchronous capture via `capture_for_record`.
    if lock(&ACTIVE_RECORD_BY_PANE).contains_key(pane_id) {
        return false;
    }
    let Some((handle, folder)) = bot_non_git_folder(host, pane_id) else { return false };
    let root = store_root(&host.data_dir);
    let label = mighty_core::normalize::shortened(input);
    let meta = SnapshotMeta {
        bot_handle: Some(handle.clone()),
        pane_id: Some(pane_id.to_string()),
        run_id: Some(run_id.to_string()),
        record_id: None,
        label,
    };
    let capture_root = root.clone();
    let captured =
        tauri::async_runtime::spawn_blocking(move || folder_snapshot::capture(&capture_root, &folder, SnapshotLimits::default(), meta))
            .await
            .ok()
            .and_then(Result::ok);
    let Some(outcome) = captured else { return false };
    let id = outcome.id().to_string();
    let registered = lock(&DIRECT_BOOK).register_capture(pane_id, run_id, id.clone());
    if registered.is_err() {
        // The run already finished before registration — discard the stale snapshot dir immediately.
        let stale = root.join(&id);
        let _ = tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(stale)).await;
        return false;
    }
    host.log.line(&format!("bot snapshot: captured direct turn snapshot {id} for @{handle} (run {run_id})"));
    true
}

/// Removes and deletes a direct-turn capture when the run never started (e.g. rejected or failed before spawning).
pub async fn discard_direct_run(host: &Arc<Host>, run_id: &str) {
    let Some(snapshot_id) = lock(&DIRECT_BOOK).discard_run(run_id) else { return };
    let cleanup = store_root(&host.data_dir).join(snapshot_id);
    let _ = tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(cleanup)).await;
}

/// Minimal hook called from `runs.rs` when a request starts: records the active `run_id` for the pane without spawning
/// any asynchronous background capture (direct turns already captured synchronously before send).
pub fn on_request_starting(_host: &Arc<Host>, request: &StartRunRequest) {
    if let Some(run_id) = request.graph_run_id.as_deref().filter(|id| !id.is_empty()) {
        lock(&DIRECT_BOOK).note_run_started(&request.session_id, run_id);
    }
}

/// Minimal hook called from `runs.rs` when a turn ends: finalizes ONLY the direct-turn snapshot matching this turn's run id.
pub fn on_run_finished(host: &Arc<Host>, pane_id: &str, _status: &str) {
    // If an automation record owns this pane's current turn, `finalize_for_record` handles it.
    if lock(&ACTIVE_RECORD_BY_PANE).contains_key(pane_id) {
        return;
    }
    let current_run_id =
        host.view().snapshot.session(pane_id).and_then(|s| s.graph_runs.as_deref().and_then(|runs| runs.last()).and_then(|r| r.id.clone()));
    let Some(snapshot_id) = lock(&DIRECT_BOOK).finish_run(pane_id, current_run_id.as_deref()) else { return };
    let root = store_root(&host.data_dir);
    let host_clone = host.clone();
    tauri::async_runtime::spawn(async move {
        let id = snapshot_id.clone();
        let finalize_root = root.clone();
        let summary =
            tauri::async_runtime::spawn_blocking(move || folder_snapshot::finalize(&finalize_root, &id)).await.ok().and_then(Result::ok);
        if let Some(summary) = summary {
            if summary.changes.is_empty() && summary.skipped.is_none() {
                let cleanup = root.join(&snapshot_id);
                let _ = tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(cleanup)).await;
            } else {
                host_clone.schedule();
            }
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

    /// Review #2: when a turn finishes before capture registers, the late capture is rejected and never left stale;
    /// a second turn never reuses a stale capture from turn 1.
    #[test]
    fn direct_capture_book_discards_late_capture_and_never_reuses_stale_capture_for_second_turn() {
        let mut book = DirectCaptureBook::default();

        // Scenario A: turn 1 finishes BEFORE its capture registers.
        book.note_run_started("pane-1", "run-1");
        assert_eq!(book.finish_run("pane-1", Some("run-1")), None);
        // Late capture for run-1 must be refused (so caller deletes the snapshot on disk and leaves no stale entry).
        assert!(book.register_capture("pane-1", "run-1", "snap-1".into()).is_err());

        // Turn 2 starts and registers its own fresh capture; finishing turn 2 returns ONLY snap-2.
        assert!(book.register_capture("pane-1", "run-2", "snap-2".into()).is_ok());
        assert_eq!(book.finish_run("pane-1", Some("run-2")), Some("snap-2".into()));

        // Scenario B: turn 3 has a capture that never received its own finish event (or was superseded by turn 4 without capture).
        // Finishing turn 4 MUST NOT finalize turn 3's stale snap-3!
        assert!(book.register_capture("pane-1", "run-3", "snap-3".into()).is_ok());
        book.note_run_started("pane-1", "run-4");
        assert_eq!(book.finish_run("pane-1", Some("run-4")), None, "turn 4 must never reuse turn 3's stale capture");
        // Even with run_id = None, latest_run_by_pane was updated to run-4, so a second finish still cannot grab snap-3.
        assert_eq!(book.finish_run("pane-1", None), None);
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
