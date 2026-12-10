//! MC-179: host integration for non-Git bot folder snapshots, 14-day retention, and one-click revert.
//!
//! Captures a snapshot of a bot's working folder before a turn starts whenever that folder is NOT inside a Git repository
//! (standalone bot folders `<data>/bots/<handle>` or ordinary document folders). Git repositories continue to use the
//! existing Git checkpoint machinery untouched.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use mighty_core::bot_snapshot::{FolderSnapshotSummary, SnapshotSkipReason};
use mighty_core::retention::RetentionPolicy;
use mighty_files::folder_snapshot::{self, CaptureOutcome, RestoreReport, SnapshotLimits, SnapshotManifest, SnapshotMeta};
use mighty_run::StartRunRequest;
use serde_json::json;

use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// Subdirectory under `<data_dir>` holding non-Git bot folder snapshots.
pub const STORE_DIR: &str = "bot-snapshots";

#[derive(Debug, Clone)]
struct ActiveCapture {
    snapshot_id: String,
    record_id: Option<String>,
}

static ACTIVE_BY_RECORD: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
static ACTIVE_BY_PANE: LazyLock<Mutex<HashMap<String, ActiveCapture>>> = LazyLock::new(Default::default);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn store_root(data_dir: &Path) -> PathBuf {
    data_dir.join(STORE_DIR)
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
    lock(&ACTIVE_BY_RECORD).insert(record_id.to_string(), id.clone());
    lock(&ACTIVE_BY_PANE).insert(pane_id.to_string(), ActiveCapture { snapshot_id: id, record_id: Some(record_id.to_string()) });
}

/// Finalizes the snapshot captured for `record_id` after the automation run finishes.
/// Drops no-op snapshots (zero file changes and not skipped) so storage stays tidy.
pub async fn finalize_for_record(host: &Arc<Host>, pane_id: &str, record_id: &str) -> Option<FolderSnapshotSummary> {
    let snapshot_id = lock(&ACTIVE_BY_RECORD).remove(record_id);
    {
        let mut by_pane = lock(&ACTIVE_BY_PANE);
        if by_pane.get(pane_id).is_some_and(|a| a.record_id.as_deref() == Some(record_id)) {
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

/// Minimal hook called from `runs.rs` when a request starts: captures a snapshot for direct (non-automation) turns in a
/// non-Git bot folder. Automation runs already captured synchronously via [`capture_for_record`].
pub fn on_request_starting(host: &Arc<Host>, request: &StartRunRequest) {
    if !host.writes() || host.smoke.is_some() {
        return;
    }
    let pane_id = request.session_id.clone();
    if lock(&ACTIVE_BY_PANE).contains_key(&pane_id) {
        return;
    }
    let Some((handle, folder)) = bot_non_git_folder(host, &pane_id) else { return };
    let root = store_root(&host.data_dir);
    let run_id = request.graph_run_id.clone();
    let label = mighty_core::normalize::shortened(&request.input);
    let host_clone = host.clone();
    tauri::async_runtime::spawn(async move {
        let meta = SnapshotMeta { bot_handle: Some(handle.clone()), pane_id: Some(pane_id.clone()), run_id, record_id: None, label };
        let captured =
            tauri::async_runtime::spawn_blocking(move || folder_snapshot::capture(&root, &folder, SnapshotLimits::default(), meta))
                .await
                .ok()
                .and_then(Result::ok);
        if let Some(outcome) = captured {
            let id = outcome.id().to_string();
            let mut by_pane = lock(&ACTIVE_BY_PANE);
            // Do not clobber a synchronous automation capture that arrived meanwhile.
            by_pane.entry(pane_id).or_insert(ActiveCapture { snapshot_id: id, record_id: None });
            host_clone.log.line(&format!("bot snapshot: captured direct turn snapshot for @{handle}"));
        }
    });
}

/// Minimal hook called from `runs.rs` when a turn ends: finalizes any direct (non-automation) bot turn snapshot.
pub fn on_run_finished(host: &Arc<Host>, pane_id: &str, _status: &str) {
    let active = {
        let mut by_pane = lock(&ACTIVE_BY_PANE);
        match by_pane.get(pane_id) {
            Some(entry) if entry.record_id.is_none() => by_pane.remove(pane_id),
            _ => None,
        }
    };
    let Some(active) = active else { return };
    let root = store_root(&host.data_dir);
    let host_clone = host.clone();
    tauri::async_runtime::spawn(async move {
        let id = active.snapshot_id.clone();
        let finalize_root = root.clone();
        let summary =
            tauri::async_runtime::spawn_blocking(move || folder_snapshot::finalize(&finalize_root, &id)).await.ok().and_then(Result::ok);
        if let Some(summary) = summary {
            if summary.changes.is_empty() && summary.skipped.is_none() {
                let cleanup = root.join(&active.snapshot_id);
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
    match reason {
        SnapshotSkipReason::TooManyFiles { count, limit } => {
            l.get_with("bot.snapshot.skippedFiles", &[("count", &count.to_string()), ("limit", &limit.to_string())])
        }
        SnapshotSkipReason::TooLarge { bytes, limit } => {
            let mb = |b: u64| format!("{:.1}MB", (b as f64) / (1024.0 * 1024.0));
            l.get_with("bot.snapshot.skippedSize", &[("size", &mb(*bytes)), ("limit", &mb(*limit))])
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
        }
    }
}
