//! MC-449: a running pane at its 400-entry cap drops its oldest entry for each one added. That change used to send every save of
//! the pane to a rewrite of its whole body file (megabytes, several times a minute); it is now one journal line. An app before
//! 0.8.7 reads the same journal safely, and the index is not rewritten for a running pane's revision and observed time alone.

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::temp_dir;
use mighty_core::json::Wire;
use mighty_core::locale::Locale;
use mighty_core::model::{AgentRunTiming, AppSnapshot, LogEntry, RunSession, SessionUsage, Workspace};
use mighty_core::normalize::MAXIMUM_ENTRIES;
use mighty_core::store::{self, BodyJournalOp, Store};
use mighty_core::time::DateTimeOffset;
use serde_json::Value;

const PANE: &str = "33333333-3333-4333-8333-333333333333";

fn entry(n: usize) -> LogEntry {
    LogEntry {
        source: None,
        id: Some(format!("e{n:05}")),
        kind: Some(if n.is_multiple_of(7) { "user" } else { "assistant" }.into()),
        // About 1.5 KB each: 400 of them make a body file of about 600 KB (the measured panes were 2.8 and 5.3 MB, the rest of it
        // their diagram runs, which the pane's text budget keeps here).
        text: Some(format!("block {n}: {}", "lorem ipsum dolor sit amet ".repeat(55))),
        timestamp: Some(format!("2026-12-16T10:{:02}:{:02}Z", (n / 60) % 60, n % 60)),
        provider: Some("claude".into()),
        activity: None,
        images: None,
        phase: None,
    }
}

fn pane(logs: Vec<LogEntry>, status: &str) -> RunSession {
    let started = DateTimeOffset::now();
    RunSession {
        id: Some(PANE.into()),
        workspace_id: Some("w1".into()),
        title: Some("Long".into()),
        title_mode: Some("fixed".into()),
        kind: Some("claude".into()),
        provider: Some("claude".into()),
        status: Some(status.into()),
        run_timing: Some(AgentRunTiming { started_at: started, last_observed_at: started, finished_at: None, is_approximate: false }),
        logs: Some(logs),
        ..RunSession::default()
    }
}

/// A store holding one pane with `MAXIMUM_ENTRIES` entries, saved once whole and then running.
fn running_store(dir: &Path) -> Store {
    let workspace = Workspace {
        id: Some("w1".into()),
        name: Some("Alpha".into()),
        path: Some(if cfg!(windows) { r"C:\mighty-test\alpha".into() } else { "/mighty-test/alpha".into() }),
        created_at: Some("2026-12-16T00:00:00Z".into()),
        ..Workspace::default()
    };
    let initial = AppSnapshot {
        workspaces: Some(vec![workspace]),
        sessions: Some(vec![Arc::new(pane((0..MAXIMUM_ENTRIES).map(entry).collect(), "idle"))]),
        active_workspace_id: Some("w1".into()),
        active_session_id: Some(PANE.into()),
        ..AppSnapshot::default()
    };
    fs::write(dir.join(store::STATE_FILE), initial.to_json()).unwrap();
    let mut store = Store::new(dir.to_path_buf(), None, true);
    let loaded = store.load(&Locale::new("en")).unwrap();
    store.save(&loaded).unwrap();
    let mut running = store.snapshot.clone();
    let p = RunSession { status: Some("running".into()), ..RunSession::clone(running.session(PANE).unwrap()) };
    running.sessions = Some(vec![Arc::new(p)]);
    store.save(&running).unwrap();
    store
}

/// The pane with block `n` added and the oldest dropped, as the run's 400-entry cap does.
fn add_block(store: &Store, n: usize) -> AppSnapshot {
    let mut next = store.snapshot.clone();
    let mut p = RunSession::clone(next.session(PANE).unwrap());
    let mut logs = p.logs().to_vec();
    logs.push(entry(n));
    let skip = logs.len().saturating_sub(MAXIMUM_ENTRIES);
    p.logs = Some(logs.into_iter().skip(skip).collect());
    p.run_timing = p.run_timing.map(|t| AgentRunTiming { last_observed_at: DateTimeOffset::now(), ..t });
    next.sessions = Some(vec![Arc::new(p)]);
    next
}

fn size(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

#[test]
fn a_front_trim_is_one_op_before_the_appends() {
    let before = pane((0..MAXIMUM_ENTRIES).map(entry).collect(), "running");
    let mut logs: Vec<LogEntry> = (2..MAXIMUM_ENTRIES).map(entry).collect();
    logs.extend([entry(MAXIMUM_ENTRIES), entry(MAXIMUM_ENTRIES + 1)]);
    let after = RunSession { logs: Some(logs), ..before.clone() };
    let ops = store::diff_body(&before, &after).expect("a front trim is incremental");
    assert_eq!(ops[0], BodyJournalOp::LogTrimFront { count: 2, first_id: Some("e00002".into()) });
    assert_eq!(ops.len(), 3);
    assert!(matches!(&ops[1], BodyJournalOp::LogAppend { entry } if entry.id() == "e00400"));
    // Something gone from the middle is still no trim: the file is written whole.
    let mut gapped: Vec<LogEntry> = (0..MAXIMUM_ENTRIES).map(entry).collect();
    gapped.remove(10);
    gapped.push(entry(MAXIMUM_ENTRIES));
    assert!(store::diff_body(&before, &RunSession { logs: Some(gapped), ..before.clone() }).is_none());
    // A first entry `before` never held is no trim either.
    let foreign = RunSession { logs: Some(vec![entry(9_999)]), ..before.clone() };
    assert!(store::diff_body(&before, &foreign).is_none());
}

#[test]
fn a_pane_at_its_cap_adding_a_block_writes_only_its_journal_and_reads_back_exactly() {
    let dir = temp_dir("front-trim");
    let mut store = running_store(&dir);
    let sessions = dir.join(store::SESSIONS_DIR);
    let body = sessions.join(store::body_file_name(PANE));
    let journal = sessions.join(store::journal_file_name(PANE));
    let body_bytes = fs::read(&body).unwrap();
    assert!(body_bytes.len() > 500_000, "{}", body_bytes.len());

    let next = add_block(&store, MAXIMUM_ENTRIES);
    store.save(&next).unwrap();
    assert_eq!(fs::read(&body).unwrap(), body_bytes, "the body file is not written again");
    let line = fs::read_to_string(&journal).unwrap();
    assert_eq!(line.lines().count(), 1);
    assert!(line.len() < 3_000, "one line of about one block: {}", line.len());

    // What an app reads back after a crash is the pane as it was: 400 entries, the oldest dropped.
    let mut after_crash = Store::new(dir.clone(), None, true);
    let loaded = after_crash.load(&Locale::new("en")).unwrap();
    let ids: Vec<String> = loaded.session(PANE).unwrap().logs().iter().map(|l| l.id().to_string()).collect();
    let expected: Vec<String> = (1..=MAXIMUM_ENTRIES).map(|n| format!("e{n:05}")).collect();
    assert_eq!(ids, expected);
    let cold = store::read_cold_body_logs(&dir, PANE).unwrap();
    assert_eq!(cold.iter().map(|l| l.id().to_string()).collect::<Vec<_>>(), expected);
    fs::remove_dir_all(dir).unwrap();
}

/// What an app before 0.8.7 reads: its record reader knows `rev`, `sessionId` and `ops` and passes over other fields, and stops at
/// an op it does not know. Every line must keep the ops it knows only, and its load, which keeps the newest 400 entries, must end
/// on the same pane.
#[test]
fn an_older_app_reads_the_journal_and_loads_the_same_pane() {
    let dir = temp_dir("front-trim-old");
    let mut store = running_store(&dir);
    for n in MAXIMUM_ENTRIES..MAXIMUM_ENTRIES + 20 {
        let next = add_block(&store, n);
        store.save(&next).unwrap();
    }
    let journal = dir.join(store::SESSIONS_DIR).join(store::journal_file_name(PANE));
    let text = fs::read_to_string(&journal).unwrap();
    let mut older = String::new();
    for line in text.lines() {
        let mut record: Value = serde_json::from_str(line).unwrap();
        for op in record["ops"].as_array().unwrap() {
            let name = op["op"].as_str().unwrap();
            assert!(["logAppend", "logReplaceLast", "graphRunUpsert", "meta"].contains(&name), "{name}");
        }
        assert!(record.get("trimFront").is_some());
        // The older reader passes over the fields it does not know.
        let fields = record.as_object_mut().unwrap();
        fields.remove("trimFront");
        fields.remove("firstId");
        older.push_str(&serde_json::to_string(&record).unwrap());
        older.push('\n');
    }
    fs::write(&journal, older).unwrap();
    // Without the trims the journal replays the dropped entries in front too; the load keeps the newest 400, as an older app's does.
    let mut reloaded = Store::new(dir.clone(), None, true);
    let loaded = reloaded.load(&Locale::new("en")).unwrap();
    let ids: Vec<String> = loaded.session(PANE).unwrap().logs().iter().map(|l| l.id().to_string()).collect();
    let expected: Vec<String> = (20..MAXIMUM_ENTRIES + 20).map(|n| format!("e{n:05}")).collect();
    assert_eq!(ids, expected);
    fs::remove_dir_all(dir).unwrap();
}

/// The write volume of a long run at the cap: before MC-449 each of these saves wrote the whole body file.
#[test]
fn the_bytes_written_for_many_blocks_at_the_cap_are_about_the_blocks_themselves() {
    let dir = temp_dir("front-trim-volume");
    let mut store = running_store(&dir);
    let sessions = dir.join(store::SESSIONS_DIR);
    let body = sessions.join(store::body_file_name(PANE));
    let journal = sessions.join(store::journal_file_name(PANE));
    let state = dir.join(store::STATE_FILE);
    let body_size = size(&body);
    let appends = 300;
    let (mut written, mut rewrites, mut index_writes) = (0u64, 0usize, 0usize);
    let mut body_bytes = fs::read(&body).unwrap();
    let mut index_bytes = fs::read(&state).unwrap();
    for n in MAXIMUM_ENTRIES..MAXIMUM_ENTRIES + appends {
        let journal_before = size(&journal);
        let next = add_block(&store, n);
        store.save(&next).unwrap();
        let now = fs::read(&body).unwrap();
        if now != body_bytes {
            rewrites += 1;
            written += now.len() as u64;
            body_bytes = now;
        }
        let journal_after = size(&journal);
        if journal_after > journal_before {
            written += journal_after - journal_before;
        }
        let index = fs::read(&state).unwrap();
        if index != index_bytes {
            index_writes += 1;
            written += index.len() as u64;
            index_bytes = index;
        }
    }
    let before_fix = body_size * appends as u64;
    println!(
        "{appends} blocks at the cap: {written} bytes written ({rewrites} whole-file compactions, {index_writes} index writes); \
         before MC-449 at least {before_fix} bytes ({appends} whole-file writes of {body_size} bytes)"
    );
    // The journal is compacted when it reaches its cap (128 lines or 1.5 MiB), not at every block.
    assert!(rewrites <= appends / 60, "{rewrites}");
    assert!(written * 20 < before_fix, "{written} vs {before_fix}");
    // Within the deferral, the index is written for its running pane's revision and time once, not at every save.
    assert!(index_writes <= rewrites + 1, "{index_writes}");
    // And what the store holds reads back as it is.
    let mut reloaded = Store::new(dir.clone(), None, true);
    let loaded = reloaded.load(&Locale::new("en")).unwrap();
    let last = loaded.session(PANE).unwrap().logs().last().map(|l| l.id().to_string());
    assert_eq!(last.as_deref(), Some(format!("e{:05}", MAXIMUM_ENTRIES + appends - 1).as_str()));
    assert_eq!(reloaded.body_revision(PANE), store.body_revision(PANE));
    fs::remove_dir_all(dir).unwrap();
}

fn usage(tokens: i64) -> SessionUsage {
    SessionUsage {
        provider: "claude".into(),
        source: "claude-cli".into(),
        token_scope: "session".into(),
        model: None,
        selected_model: None,
        provider_session_id: None,
        input_tokens: Some(tokens),
        output_tokens: Some(tokens / 4),
        cache_read_tokens: None,
        cache_write_tokens: None,
        reasoning_tokens: None,
        total_tokens: None,
        context_used_tokens: Some(tokens),
        context_window_tokens: Some(200_000),
        cost_usd: None,
        cost_scope: None,
        rate_limits: None,
        rate_limits_updated_at: None,
        updated_at: format!("2026-12-19T10:00:{:02}Z", tokens % 60),
    }
}

#[test]
fn an_index_change_beyond_the_running_ticks_is_written_at_once() {
    let dir = temp_dir("front-trim-index");
    let mut store = running_store(&dir);
    let state = dir.join(store::STATE_FILE);
    let next = add_block(&store, MAXIMUM_ENTRIES);
    store.save(&next).unwrap();
    let index = fs::read(&state).unwrap();
    // Another block: only the running pane's revision and time changed in the index, which waits.
    let next = add_block(&store, MAXIMUM_ENTRIES + 1);
    store.save(&next).unwrap();
    assert_eq!(fs::read(&state).unwrap(), index);
    // MC-491: so does its usage, new at each response of the run.
    for (n, tokens) in [(0, 1_000), (1, 2_500)] {
        let mut counted = store.snapshot.clone();
        let p = RunSession { session_usage: Some(usage(tokens)), ..RunSession::clone(counted.session(PANE).unwrap()) };
        counted.sessions = Some(vec![Arc::new(p)]);
        store.save(&counted).unwrap();
        assert_eq!(store.snapshot.session(PANE).unwrap().session_usage.as_ref().and_then(|u| u.input_tokens), Some(tokens), "{n}");
        assert!(fs::read(&state).unwrap() == index, "the usage of save {n} waits too");
    }
    // A new title is written at once, with the newest revision.
    let mut renamed = add_block(&store, MAXIMUM_ENTRIES + 2);
    let p = RunSession { title: Some("Renamed".into()), ..RunSession::clone(renamed.session(PANE).unwrap()) };
    renamed.sessions = Some(vec![Arc::new(p)]);
    store.save(&renamed).unwrap();
    let written: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    let entry = &written["sessions"][0];
    assert_eq!(entry["title"], "Renamed");
    assert_eq!(entry["bodyRevision"].as_u64(), Some(store.body_revision(PANE)));
    // The run ending compacts the journal and writes the index.
    let mut done = store.snapshot.clone();
    let p = RunSession { status: Some("completed".into()), ..RunSession::clone(done.session(PANE).unwrap()) };
    done.sessions = Some(vec![Arc::new(p)]);
    store.save(&done).unwrap();
    let written: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    assert_eq!(written["sessions"][0]["status"], "completed");
    assert!(!dir.join(store::SESSIONS_DIR).join(store::journal_file_name(PANE)).exists());
    fs::remove_dir_all(dir).unwrap();
}
