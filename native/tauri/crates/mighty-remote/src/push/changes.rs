//! What a finished run changed, for its completed or failed alert (MC-284): the files the snapshots of its folder (checkpoints,
//! mighty-run `checkpoints.rs`) saw change over the newest request, gathered as the desktop's 최종 결과 gathers them
//! (web `mighty/rollup.ts` `byFile`).
//!
//! The run's last snapshot is taken after it ends, on a task of its own, so when the alert is planned it may not be taken yet:
//! the pane then says [`RunChanges::Pending`] and the hub holds the alert until it is, at most [`CHANGES_WAIT_MS`]. Only paths
//! leave the host, never a file's contents: paths from the repository's top folder, redacted like a progress label and
//! shortened from the front.

use std::collections::HashMap;

use mighty_core::graph::RunCheckpoint;
use mighty_core::model::RunSession;
use mighty_run::checkpoints::request_of;

use crate::push::progress::sanitize_preview;

/// How many changed files an alert names.
pub const MAX_CHANGED_FILES: usize = 3;
/// The longest path an alert names, in Unicode scalars.
pub const MAX_CHANGED_PATH_SCALARS: usize = 60;
/// The highest count an alert says.
pub const MAX_CHANGED_COUNT: u32 = 9_999;
/// The longest a completed or failed alert waits for its run's last snapshot.
pub const CHANGES_WAIT_MS: i64 = 4_000;

/// `changes` in a completed or failed alert: how many files the run changed and the first few of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushChanges {
    /// 1 to [`MAX_CHANGED_COUNT`].
    pub count: u32,
    /// Up to [`MAX_CHANGED_FILES`] paths from the repository's top folder, each at most [`MAX_CHANGED_PATH_SCALARS`] long.
    pub files: Vec<String>,
}

/// What a pane knows of the files its newest run changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RunChanges {
    /// Not known: the pane is not settled, its folder has no snapshots, or nothing changed.
    #[default]
    Unknown,
    /// The run ended and its last snapshot is still being taken.
    Pending,
    /// The files the run changed.
    Known(PushChanges),
}

impl RunChanges {
    /// The changes an alert carries now.
    pub fn known(&self) -> Option<&PushChanges> {
        match self {
            RunChanges::Known(changes) => Some(changes),
            _ => None,
        }
    }
}

/// What `session`'s newest run changed, read from the snapshots of its request (the request's own run and its notice runs); only
/// for a pane that settled as completed or failed. `ending` tells whether a run's last snapshot was asked for and is not taken
/// yet (mighty-run `Checkpoints::ending`). Every local agent run has a diagram block (mighty-run `service.rs`), so the newest
/// one is the run that just ended.
pub fn run_changes(session: &RunSession, ending: &dyn Fn(&str) -> bool) -> RunChanges {
    if !matches!(session.status.as_deref(), Some("completed" | "error")) {
        return RunChanges::Unknown;
    }
    let runs = session.graph_runs.as_deref().unwrap_or_default();
    let Some(newest) = runs.last() else { return RunChanges::Unknown };
    let request = request_of(newest.id());
    let checkpoints: Vec<&RunCheckpoint> =
        runs.iter().filter(|run| request_of(run.id()) == request).flat_map(|run| run.checkpoints()).collect();
    // The end's snapshot is being taken. Asked before the empty check: the one worker may not have delivered even the run's
    // `start` yet (a big untracked tree, another pane's snapshot ahead in the queue, the prune at app start).
    if ending(newest.id()) {
        return RunChanges::Pending;
    }
    // No snapshot at all: the folder is not in a git repository (or the snapshots are off).
    if checkpoints.is_empty() {
        return RunChanges::Unknown;
    }
    // The diagram block has not ended yet, so its end is not even asked for.
    if !mighty_core::graph::terminal(newest.status()) {
        return RunChanges::Pending;
    }
    changes_of(&checkpoints).map_or(RunChanges::Unknown, RunChanges::Known)
}

/// The files over `checkpoints`, each once in the order it first changed (a renamed file is found by its old path); None when
/// none changed. The count never says more than changed: the files past a snapshot's list are not named, so the same ones
/// in two snapshots cannot be told apart. It is the larger of the files named and the largest single snapshot.
fn changes_of(checkpoints: &[&RunCheckpoint]) -> Option<PushChanges> {
    let mut order: Vec<String> = vec![];
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut largest: u64 = 0;
    for checkpoint in checkpoints.iter().filter(|c| c.kind != "start" && c.base.is_some()) {
        largest = largest.max(checkpoint.files.len() as u64 + checkpoint.more.unwrap_or(0).max(0) as u64);
        for file in &checkpoint.files {
            let known = places.get(&file.path).or_else(|| file.old_path.as_ref().and_then(|old| places.get(old))).copied();
            match known {
                Some(place) if order[place] != file.path => {
                    places.remove(&order[place]);
                    order[place] = file.path.clone();
                    places.insert(file.path.clone(), place);
                }
                Some(_) => {}
                None => {
                    places.insert(file.path.clone(), order.len());
                    order.push(file.path.clone());
                }
            }
        }
    }
    let count = (order.len() as u64).max(largest).min(MAX_CHANGED_COUNT as u64) as u32;
    if count == 0 {
        return None;
    }
    let files = order.iter().filter_map(|path| shown_path(path)).take(MAX_CHANGED_FILES).collect();
    Some(PushChanges { count, files })
}

/// A changed file's path as an alert may show it: only a plain relative path (no absolute one, no `..`, no control
/// characters), redacted, and cut from the front to [`MAX_CHANGED_PATH_SCALARS`] keeping the file name.
fn shown_path(path: &str) -> Option<String> {
    if path.is_empty() || unsafe_path(path) {
        return None;
    }
    // Each folder and name on its own, so a token-like one is caught however deep it sits.
    let redacted: Vec<String> = path.split('/').map(|part| sanitize_preview(part, 2_048)).collect();
    let shown = redacted.join("/");
    // Checked again after the trim: a folder named " " or ".. " would otherwise turn into `/…` or `..`.
    (redacted.iter().any(|part| !part.is_empty()) && !unsafe_path(&shown)).then(|| shorten(&shown))
}

/// An absolute path (`/`, `\`, `~`, a drive letter), a `..` part, or a character that draws differently from its bytes
/// (control, bidi override or isolate, line or paragraph separator).
fn unsafe_path(path: &str) -> bool {
    path.starts_with(['/', '\\', '~'])
        || path.as_bytes().get(1) == Some(&b':')
        || path.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}'))
        || path.split(['/', '\\']).any(|part| part.trim() == "..")
}

/// `path` at most [`MAX_CHANGED_PATH_SCALARS`] long: whole folders dropped from the front behind `…/`, and a file name too long
/// on its own kept by its end behind `…`.
pub fn shorten(path: &str) -> String {
    if path.chars().count() <= MAX_CHANGED_PATH_SCALARS {
        return path.to_string();
    }
    let room = MAX_CHANGED_PATH_SCALARS - 2;
    let mut kept: Vec<&str> = vec![];
    let mut length = 0;
    for part in path.rsplit('/') {
        let added = part.chars().count() + usize::from(!kept.is_empty());
        if length + added > room {
            break;
        }
        length += added;
        kept.push(part);
    }
    if kept.is_empty() {
        let name: Vec<char> = path.chars().collect();
        return std::iter::once('…').chain(name[name.len() - (MAX_CHANGED_PATH_SCALARS - 1)..].iter().copied()).collect();
    }
    kept.reverse();
    format!("…/{}", kept.join("/"))
}
