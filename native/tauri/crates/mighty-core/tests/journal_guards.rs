//! MC-544: what the pane store refuses to read, or to drop, while a pane's journal and its body file are not one yet: a journal with a
//! revision missing, a reader ahead of it, a journal older than its body, and a pane whose body leaves memory while a journal is open.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::temp_dir;
use mighty_core::json::Wire;
use mighty_core::locale::Locale;
use mighty_core::model::{AppSnapshot, LogEntry, MirrorReference, RunSession, Workspace};
use mighty_core::store::{self, Store, read_body_deltas_since};

const PANE: &str = "11111111-1111-4111-8111-111111111111";
const OTHER: &str = "22222222-2222-4222-8222-222222222222";

fn entry(n: usize) -> LogEntry {
    LogEntry::new(format!("e{n}"), "assistant", format!("block {n}"), "2026-12-27T00:00:00Z".to_string(), None)
}

fn workspace(id: &str) -> Workspace {
    let path = if cfg!(windows) { format!(r"C:\mighty-test\{id}") } else { format!("/mighty-test/{id}") };
    Workspace { id: Some(id.into()), name: Some(id.into()), path: Some(path), ..Workspace::default() }
}

fn pane(id: &str, workspace: &str) -> RunSession {
    RunSession { id: Some(id.into()), workspace_id: Some(workspace.into()), logs: Some(vec![entry(0)]), ..RunSession::default() }
}

/// A store whose pane was saved whole (revision 1) and then grew by a block at each of `ticks` saves while it ran: revisions 2 to
/// `ticks + 1`, all in its journal.
fn running(dir: &Path, ticks: usize) -> Store {
    let initial = AppSnapshot {
        workspaces: Some(vec![workspace("w1"), workspace("w2")]),
        sessions: Some(vec![Arc::new(pane(PANE, "w1")), Arc::new(pane(OTHER, "w2"))]),
        active_workspace_id: Some("w1".into()),
        ..AppSnapshot::default()
    };
    fs::write(dir.join(store::STATE_FILE), initial.to_json()).unwrap();
    let mut store = Store::new(dir.to_path_buf(), None, true);
    let loaded = store.load(&Locale::new("en")).unwrap();
    store.save(&loaded).unwrap();
    for n in 1..=ticks {
        grow(&mut store, n, "running");
    }
    assert_eq!(store.body_revision(PANE), ticks as u64 + 1);
    assert_eq!(journal(dir).exists(), ticks > 0);
    store
}

/// The pane saved with block `n` added.
fn grow(store: &mut Store, n: usize, status: &str) {
    let next = with_block(store, n, status);
    store.save(&next).unwrap();
}

fn with_block(store: &Store, n: usize, status: &str) -> AppSnapshot {
    let mut next = store.snapshot.clone();
    for held in next.sessions_mut().iter_mut().filter(|s| s.id() == PANE) {
        let mut logs = held.logs().to_vec();
        logs.push(entry(n));
        *held = Arc::new(RunSession { status: Some(status.into()), logs: Some(logs), ..RunSession::clone(held) });
    }
    next
}

fn body(dir: &Path) -> PathBuf {
    dir.join(store::SESSIONS_DIR).join(store::body_file_name(PANE))
}

fn journal(dir: &Path) -> PathBuf {
    dir.join(store::SESSIONS_DIR).join(store::journal_file_name(PANE))
}

fn blocks(logs: &[LogEntry]) -> Vec<&str> {
    logs.iter().map(LogEntry::id).collect()
}

/// The revisions a reader at `since` is given; None when it has to read the pane whole.
fn since(dir: &Path, since: u64) -> Option<Vec<u64>> {
    read_body_deltas_since(dir, PANE, since).map(|records| records.iter().map(|r| r.rev).collect())
}

/// A journal with a revision missing gives a reader before the gap nothing to add up: it reads the pane whole. One after it goes on.
#[test]
fn a_reader_before_a_gap_in_the_journal_reads_the_pane_whole() {
    let dir = temp_dir("journal-gap");
    let _store = running(&dir, 4);
    assert_eq!(since(&dir, 1), Some(vec![2, 3, 4, 5]));
    let lines: Vec<String> = fs::read_to_string(journal(&dir)).unwrap().lines().map(str::to_string).collect();
    assert!(lines[1].contains("\"rev\":3"), "{}", lines[1]);
    fs::write(journal(&dir), [&lines[0], &lines[2], &lines[3]].map(|l| format!("{l}\n")).concat()).unwrap();
    assert_eq!(since(&dir, 1), None, "revision 3 is missing in between");
    assert_eq!(since(&dir, 2), None, "or right at the start");
    assert_eq!(since(&dir, 3), Some(vec![4, 5]), "nothing is missing after it");
    fs::remove_dir_all(dir).unwrap();
}

/// A reader that says it has a revision the pane never reached (its state was put back from a backup) is not told it is up to date.
#[test]
fn a_reader_past_the_newest_revision_reads_the_pane_whole() {
    let dir = temp_dir("journal-past");
    let mut store = running(&dir, 2);
    assert_eq!(since(&dir, 3), Some(vec![]), "at the newest");
    assert_eq!(since(&dir, 4), None, "past the journal's newest");
    grow(&mut store, 3, "completed");
    assert!(!journal(&dir).exists());
    assert_eq!(since(&dir, 4), Some(vec![]), "at the body's");
    assert_eq!(since(&dir, 5), None, "past the body's");
    assert_eq!(since(&dir, 3), None, "before it, its changes are in the body now");
    fs::remove_dir_all(dir).unwrap();
}

/// A crash between the body's write and its journal's removal leaves a journal older than the body: nothing of it is newer, and a load
/// lays none of it over the body again.
#[test]
fn a_journal_older_than_its_body_adds_nothing() {
    let dir = temp_dir("journal-older");
    let mut store = running(&dir, 2);
    let left = fs::read(journal(&dir)).unwrap();
    grow(&mut store, 3, "completed");
    fs::write(journal(&dir), &left).unwrap();
    assert_eq!(since(&dir, 4), Some(vec![]), "the body's revision is the newest");
    assert_eq!(since(&dir, 3), None, "and the journal does not lead to it");
    let mut again = Store::new(dir.clone(), None, true);
    let loaded = again.load(&Locale::new("en")).unwrap();
    assert_eq!(blocks(loaded.session(PANE).unwrap().logs()), ["e0", "e1", "e2", "e3"]);
    assert_eq!(again.body_revision(PANE), 4);
    // A journal a crash cut short of its last lines, whose body is behind both: what it has is laid over once, no line twice.
    let mut partly = left.clone();
    partly.extend_from_slice(&left);
    fs::write(journal(&dir), partly).unwrap();
    fs::copy(dir.join(store::SESSIONS_DIR).join(format!("{}.bak", store::body_file_name(PANE))), body(&dir)).unwrap();
    assert_eq!(blocks(&store::read_cold_body_logs(&dir, PANE).unwrap()), ["e0", "e1", "e2"]);
    fs::remove_dir_all(dir).unwrap();
}

/// A pane whose body leaves memory while its journal is open: the body file takes everything first, and the journal goes.
#[test]
fn a_body_that_leaves_memory_takes_its_open_journal_into_its_file() {
    let dir = temp_dir("evict-journal");
    let mut store = running(&dir, 2);
    let cold = store.evict_loaded_body(PANE).expect("evicted");
    assert!(cold.body_on_disk && !journal(&dir).exists(), "no journal is left beside the file");
    assert_eq!(cold.body_revision, Some(3), "what was journalled already is no new revision");
    let written: serde_json::Value = serde_json::from_slice(&fs::read(body(&dir)).unwrap()).unwrap();
    assert_eq!((written["bodyRevision"].as_u64(), written["logs"].as_array().unwrap().len()), (Some(3), 3), "the file holds it all");
    assert!(store.evict_loaded_body(PANE).is_none(), "nothing is left to take out of memory");
    let whole = store.load_pane_body(&cold).unwrap();
    assert_eq!(blocks(whole.logs()), ["e0", "e1", "e2"]);
    // One with a block no save has seen: that is a revision of its own.
    let unsaved = with_block(&store, 3, "running");
    let cold = store.evict_live_body(unsaved.session(PANE).unwrap()).expect("evicted");
    assert_eq!(cold.body_revision, Some(4));
    assert_eq!(blocks(&store::read_cold_body_logs(&dir, PANE).unwrap()), ["e0", "e1", "e2", "e3"]);
    // Its file gone meanwhile: written again rather than taken as there.
    let whole = store.load_pane_body(&cold).unwrap();
    fs::remove_file(body(&dir)).unwrap();
    store.evict_live_body(&Arc::new(whole)).expect("evicted");
    assert_eq!(blocks(&store::read_cold_body_logs(&dir, PANE).unwrap()), ["e0", "e1", "e2", "e3"]);
    assert!(body(&dir).exists());
    fs::remove_dir_all(dir).unwrap();
}

/// A store that may not write lets a body go only when its file alone holds all of it.
#[test]
fn without_writing_only_a_body_its_file_holds_leaves_memory() {
    let dir = temp_dir("evict-read-only");
    let mut writer = running(&dir, 2);
    let reader = || {
        let mut store = Store::new(dir.clone(), None, false);
        store.load(&Locale::new("en")).unwrap();
        store
    };
    let mut store = reader();
    let bytes = fs::read(journal(&dir)).unwrap();
    assert!(store.evict_loaded_body(PANE).is_none(), "the file is behind its journal");
    assert!(!store.snapshot.session(PANE).unwrap().body_on_disk, "the pane keeps its body");
    assert_eq!(fs::read(journal(&dir)).unwrap(), bytes, "and the journal stays");

    grow(&mut writer, 3, "completed");
    let mut store = reader();
    let ahead = with_block(&store, 4, "completed");
    assert!(store.evict_live_body(ahead.session(PANE).unwrap()).is_none(), "a block the file does not hold");
    let kept = fs::read(body(&dir)).unwrap();
    fs::remove_file(body(&dir)).unwrap();
    assert!(store.evict_loaded_body(PANE).is_none(), "no file");
    fs::write(body(&dir), kept).unwrap();
    assert!(store.evict_loaded_body(PANE).is_some_and(|cold| cold.body_on_disk), "the file holds it all");
    fs::remove_dir_all(dir).unwrap();
}

/// A pane of another workspace that a crash left with a journal is read whole at the load, its summary being older than the journal; and
/// the next save makes them one file again.
#[test]
fn a_lazy_load_reads_a_pane_with_an_open_journal_whole() {
    let dir = temp_dir("lazy-journal");
    let mut store = running(&dir, 1);
    let mut moved = store.snapshot.clone();
    moved.active_workspace_id = Some("w2".into());
    store.save(&moved).unwrap();
    grow(&mut store, 2, "running");
    drop(store);
    let mut again = Store::new(dir.clone(), None, true);
    again.lazy = true;
    let loaded = again.load(&Locale::new("en")).unwrap();
    let pane = loaded.session(PANE).unwrap();
    assert!(!pane.body_on_disk);
    assert_eq!(blocks(pane.logs()), ["e0", "e1", "e2"]);
    assert_eq!(pane.body_revision, Some(3), "the journal's revision, whatever the index named");
    again.save(&loaded).unwrap();
    assert!(!journal(&dir).exists());
    assert_eq!(blocks(&store::read_cold_body_logs(&dir, PANE).unwrap()), ["e0", "e1", "e2"]);
    fs::remove_dir_all(dir).unwrap();
}

/// Compacting on request: the journal's pane written whole at the revision it had; nothing without a journal, and nothing by a store
/// that may not write.
#[test]
fn a_journal_is_compacted_at_its_own_revision_and_only_by_a_store_that_writes() {
    let dir = temp_dir("compact");
    let mut store = running(&dir, 2);
    let mut reader = Store::new(dir.clone(), None, false);
    reader.load(&Locale::new("en")).unwrap();
    assert!(!reader.compact_pane_journal(PANE) && journal(&dir).exists());
    let mut unloaded = Store::new(dir.clone(), None, true);
    assert!(!unloaded.compact_pane_journal(PANE) && journal(&dir).exists());
    assert!(store.compact_pane_journal(PANE) && !journal(&dir).exists());
    assert_eq!(store.body_revision(PANE), 3);
    assert_eq!(blocks(&store::read_cold_body_logs(&dir, PANE).unwrap()), ["e0", "e1", "e2"]);
    assert!(!store.compact_pane_journal(PANE), "no journal any more");
    fs::remove_dir_all(dir).unwrap();
}

/// A journal's lines are its pane's: one naming another pane ends what is read of it.
#[test]
fn a_journal_is_read_up_to_a_line_of_another_pane() {
    let dir = temp_dir("journal-foreign");
    let _store = running(&dir, 3);
    let lines: Vec<String> = fs::read_to_string(journal(&dir)).unwrap().lines().map(str::to_string).collect();
    fs::write(journal(&dir), format!("{}\n{}\n{}\n", lines[0], lines[1].replace(PANE, OTHER), lines[2])).unwrap();
    assert_eq!(since(&dir, 1), Some(vec![2]));
    assert_eq!(blocks(&store::read_cold_body_logs(&dir, PANE).unwrap()), ["e0", "e1"]);
    fs::remove_dir_all(dir).unwrap();
}

/// A mirrored pane's body is its host's and has no file here: it never leaves memory for one. Nor does a pane of a kind that has none.
#[test]
fn a_pane_without_a_file_of_its_own_keeps_its_body_in_memory() {
    let dir = temp_dir("evict-mirror");
    let mut store = running(&dir, 1);
    let pane = store.snapshot.session(PANE).unwrap().clone();
    let mirror = MirrorReference {
        connection_id: "connection".into(),
        host_session_id: "there".into(),
        host_workspace_id: "workspace".into(),
        host_name: "other".into(),
    };
    assert!(store.evict_live_body(&Arc::new(RunSession { mirror: Some(mirror), ..(*pane).clone() })).is_none());
    assert!(store.evict_live_body(&Arc::new(RunSession { kind: Some("another".into()), ..(*pane).clone() })).is_none());
    assert!(journal(&dir).exists() && !store.snapshot.session(PANE).unwrap().body_on_disk);
    assert!(store.evict_live_body(&pane).is_some(), "the pane as it is does leave");
    fs::remove_dir_all(dir).unwrap();
}
