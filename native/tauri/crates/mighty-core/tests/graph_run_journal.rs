//! MC-488: while a request runs, each save of its pane changes its diagram run (a block more, a step done, the usage counted). The
//! run used to go to the journal whole at each save (a `graphRunUpsert` of 100 to 250 KB), which filled the journal's 512 KB in
//! a few blocks and rewrote the pane's whole body file (megabytes) about every 6 blocks. It now goes as what changed in it (a
//! `graphRunPatch`, beside the record's `ops`), which replays to the same pane.

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::temp_dir;
use mighty_core::graph::{FlowStep, GraphResponseRecord, GraphTokenUsage, MightyGraphAgent, MightyGraphRun};
use mighty_core::json::Wire;
use mighty_core::locale::Locale;
use mighty_core::model::{AgentRunTiming, AppSnapshot, LogEntry, RunSession, Workspace};
use mighty_core::normalize::MAXIMUM_ENTRIES;
use mighty_core::store::{self, BodyJournalOp, BodyJournalRecord, Store};
use mighty_core::time::DateTimeOffset;
use serde_json::Value;

const PANE: &str = "44444444-4444-4444-8444-444444444444";

/// About 1.8 KB, as the measured panes' blocks are (760 KB for 400 entries, 1.7 KB a diagram block).
fn entry(id: String, n: usize, words: usize) -> LogEntry {
    LogEntry {
        source: None,
        id: Some(id),
        kind: Some(if n.is_multiple_of(9) { "user" } else { "assistant" }.into()),
        text: Some(format!("block {n}: {}", "lorem ipsum dolor sit amet ".repeat(words))),
        timestamp: Some(format!("2026-12-18T{:02}:{:02}:{:02}Z", 8 + n / 3600, (n / 60) % 60, n % 60)),
        provider: Some("claude".into()),
        activity: None,
        images: None,
        phase: None,
    }
}

fn log(n: usize) -> LogEntry {
    entry(format!("e{n:05}"), n, 65)
}

fn step(run: usize, n: usize, status: &str) -> FlowStep {
    FlowStep {
        key: Some(format!("r{run}-s{n}")),
        content: Some(format!("Step {n} of the request: read the files, change the code and check it")),
        active_form: Some(format!("Working on step {n}")),
        status: Some(status.into()),
        started_at: Some(format!("2026-12-18T09:{:02}:00Z", n % 60)),
        ended_at: (status == "completed").then(|| format!("2026-12-18T09:{:02}:30Z", n % 60)),
    }
}

fn record(run: usize, n: usize) -> Option<GraphResponseRecord> {
    Some(GraphResponseRecord {
        response_id: Some(format!("msg_{run:03}_{n:05}")),
        model: Some("claude-opus-5-5".into()),
        usage: Some(GraphTokenUsage {
            input_tokens: 1_200 + n as i64,
            output_tokens: 300,
            cache_read_tokens: 40_000,
            cache_creation_tokens: 0,
        }),
        activity_ids: Some(vec![Some(format!("toolu_{run:03}_{n:05}"))]),
        marked_as_configured: false,
    })
}

/// A diagram run of `blocks` blocks (and a sub-agent of a third of them), `status` as given.
fn run(index: usize, blocks: usize, status: &str) -> MightyGraphRun {
    let agent_blocks = blocks / 3;
    let agents = if agent_blocks > 0 {
        vec![MightyGraphAgent {
            id: Some(format!("run{index:03}-agent")),
            title: Some("Explore the code".into()),
            input: Some("Find where the journal is written".into()),
            status: Some(if status == "running" { "running" } else { "completed" }.into()),
            entries: Some((0..agent_blocks).map(|n| entry(format!("run{index:03}-a{n:04}"), n, 60)).collect()),
            ..MightyGraphAgent::default()
        }]
    } else {
        vec![]
    };
    MightyGraphRun {
        id: Some(format!("run{index:03}")),
        input: Some(format!("Request {index}: make the journal append only")),
        status: Some(status.into()),
        root_entries: Some((0..blocks).map(|n| entry(format!("run{index:03}-b{n:04}"), n, 60)).collect()),
        agents: Some(agents),
        result_entries: Some(vec![]),
        final_output: (status == "completed").then(|| "Done: the journal is append only.".to_string()),
        usage: Some(GraphTokenUsage {
            input_tokens: 10_000 + blocks as i64,
            output_tokens: 2_000,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        }),
        response_records: Some((0..blocks / 2).map(|n| record(index, n)).collect()),
        provider: Some("claude".into()),
        steps: Some(
            (0..blocks / 4)
                .map(|n| step(index, n, if status == "running" && n + 1 == blocks / 4 { "in_progress" } else { "completed" }))
                .collect(),
        ),
        ..MightyGraphRun::default()
    }
}

fn pane(logs: Vec<LogEntry>, runs: Vec<MightyGraphRun>, status: &str) -> RunSession {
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
        graph_runs: Some(runs),
        ..RunSession::default()
    }
}

/// The older requests of the pane: about 1.3 MB of diagram runs beside 400 entries, as the measured panes (2.7 to 4.4 MB).
const OLDER_RUNS: usize = 12;

/// A store holding one pane at its cap with its older requests, saved once whole, then running a new request.
fn running_store(dir: &Path) -> Store {
    let workspace = Workspace {
        id: Some("w1".into()),
        name: Some("Alpha".into()),
        path: Some(if cfg!(windows) { r"C:\mighty-test\alpha".into() } else { "/mighty-test/alpha".into() }),
        created_at: Some("2026-12-18T00:00:00Z".into()),
        ..Workspace::default()
    };
    let older: Vec<MightyGraphRun> = (0..OLDER_RUNS).map(|i| run(i, 55, "completed")).collect();
    let initial = AppSnapshot {
        workspaces: Some(vec![workspace]),
        sessions: Some(vec![Arc::new(pane((0..MAXIMUM_ENTRIES).map(log).collect(), older, "idle"))]),
        active_workspace_id: Some("w1".into()),
        active_session_id: Some(PANE.into()),
        ..AppSnapshot::default()
    };
    fs::write(dir.join(store::STATE_FILE), initial.to_json()).unwrap();
    let mut store = Store::new(dir.to_path_buf(), None, true);
    let loaded = store.load(&Locale::new("en")).unwrap();
    store.save(&loaded).unwrap();
    let mut running = store.snapshot.clone();
    let mut p = RunSession::clone(running.session(PANE).unwrap());
    p.status = Some("running".into());
    p.graph_runs.get_or_insert_with(Vec::new).push(run(OLDER_RUNS, 0, "running"));
    running.sessions = Some(vec![Arc::new(p)]);
    store.save(&running).unwrap();
    store
}

/// The pane with block `n` of the running request added: a log entry (the oldest dropped at the cap), the same block in the run,
/// the run's usage counted, a response record every second block, a step every fourth, the sub-agent's entries a third of the time.
fn add_block(store: &Store, n: usize) -> AppSnapshot {
    let mut next = store.snapshot.clone();
    let mut p = RunSession::clone(next.session(PANE).unwrap());
    let at = MAXIMUM_ENTRIES + n;
    let mut logs = p.logs().to_vec();
    logs.push(log(at));
    let skip = logs.len().saturating_sub(MAXIMUM_ENTRIES);
    p.logs = Some(logs.into_iter().skip(skip).collect());
    let runs = p.graph_runs.as_mut().unwrap();
    let r = runs.last_mut().unwrap();
    let index = OLDER_RUNS;
    r.root_entries.get_or_insert_with(Vec::new).push(entry(format!("run{index:03}-b{n:04}"), n, 60));
    r.usage = Some(GraphTokenUsage {
        input_tokens: 10_000 + n as i64 * 1_300,
        output_tokens: 300 * n as i64,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
    });
    if n.is_multiple_of(2) {
        r.response_records.get_or_insert_with(Vec::new).push(record(index, n));
    }
    if n.is_multiple_of(4) {
        let steps = r.steps.get_or_insert_with(Vec::new);
        let count = steps.len();
        if let Some(last) = steps.last_mut() {
            *last = step(index, count - 1, "completed");
        }
        steps.push(step(index, count, "in_progress"));
    }
    if n.is_multiple_of(3) {
        let agents = r.agents.get_or_insert_with(Vec::new);
        if agents.is_empty() {
            agents.push(MightyGraphAgent {
                id: Some(format!("run{index:03}-agent")),
                title: Some("Explore the code".into()),
                input: Some("Find where the journal is written".into()),
                status: Some("running".into()),
                entries: Some(vec![]),
                ..MightyGraphAgent::default()
            });
        }
        agents[0].entries.get_or_insert_with(Vec::new).push(entry(format!("run{index:03}-a{n:04}"), n, 60));
    }
    p.run_timing = p.run_timing.map(|t| AgentRunTiming { last_observed_at: DateTimeOffset::now(), ..t });
    next.sessions = Some(vec![Arc::new(p)]);
    next
}

fn size(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

#[derive(Debug, Default)]
struct Volume {
    body_writes: usize,
    body_bytes: u64,
    journal_bytes: u64,
    index_writes: usize,
    index_bytes: u64,
}

impl Volume {
    fn total(&self) -> u64 {
        self.body_bytes + self.journal_bytes + self.index_bytes
    }
}

/// Blocks `from..to` of the request through the host's save, and what each file had written.
fn drive(store: &mut Store, dir: &Path, from: usize, to: usize) -> Volume {
    let sessions = dir.join(store::SESSIONS_DIR);
    let body = sessions.join(store::body_file_name(PANE));
    let journal = sessions.join(store::journal_file_name(PANE));
    let state = dir.join(store::STATE_FILE);
    let mut volume = Volume::default();
    let mut body_now = fs::read(&body).unwrap();
    let mut index_now = fs::read(&state).unwrap();
    for n in from..to {
        let journal_before = size(&journal);
        let next = add_block(store, n);
        store.save(&next).unwrap();
        let written = fs::read(&body).unwrap();
        if written != body_now {
            volume.body_writes += 1;
            volume.body_bytes += written.len() as u64;
            body_now = written;
        } else {
            volume.journal_bytes += size(&journal).saturating_sub(journal_before);
        }
        let index = fs::read(&state).unwrap();
        if index != index_now {
            volume.index_writes += 1;
            volume.index_bytes += index.len() as u64;
            index_now = index;
        }
    }
    volume
}

/// The running request's run as the store holds it.
fn running_run(store: &Store) -> MightyGraphRun {
    store.snapshot.session(PANE).unwrap().graph_runs().last().unwrap().clone()
}

#[test]
fn a_running_requests_run_is_journalled_as_its_changes_beside_ops() {
    let dir = temp_dir("graph-run-journal-op");
    let mut store = running_store(&dir);
    drive(&mut store, &dir, 0, 8);
    let before = store.snapshot.session(PANE).cloned().unwrap();
    let next = add_block(&store, 8);
    store.save(&next).unwrap();
    let after = store.snapshot.session(PANE).cloned().unwrap();
    let ops = store::diff_body(&before, &after).expect("a block of a request is incremental");
    assert!(!ops.iter().any(|op| matches!(op, BodyJournalOp::GraphRunUpsert { .. })), "{ops:?}");
    assert!(matches!(ops.last(), Some(BodyJournalOp::GraphRunPatch { id, .. }) if id == "run012"));
    // On disk the patch is the record's `graphPatches`, not an op an older app would stop at; the record reads back the same.
    let journal = dir.join(store::SESSIONS_DIR).join(store::journal_file_name(PANE));
    let text = fs::read_to_string(&journal).unwrap();
    // The request's start (its run added, whole), then a line a block.
    assert_eq!(text.lines().count(), 10);
    for line in text.lines().skip(1) {
        let record: Value = serde_json::from_str(line).unwrap();
        for op in record["ops"].as_array().unwrap() {
            let name = op["op"].as_str().unwrap();
            assert!(["logAppend", "logReplaceLast", "graphRunUpsert", "meta"].contains(&name), "{name}");
        }
        assert_eq!(record["graphPatches"].as_array().map(Vec::len), Some(1), "{line}");
        assert!(line.len() < 9_000, "about the block added: {}", line.len());
        let read = BodyJournalRecord::read(&record).unwrap();
        assert_eq!(read.to_json(), line);
    }
    fs::remove_dir_all(dir).unwrap();
}

/// The pane read back from its body file and journal is the pane the store holds, and the one a whole write of it reads back as.
#[test]
fn the_journal_replays_to_the_pane_a_whole_save_writes() {
    let dir = temp_dir("graph-run-journal-replay");
    let mut store = running_store(&dir);
    let volume = drive(&mut store, &dir, 0, 45);
    assert_eq!(volume.body_writes, 0, "{volume:?}");
    let pane = store.snapshot.session(PANE).cloned().unwrap();
    let journal = dir.join(store::SESSIONS_DIR).join(store::journal_file_name(PANE));
    assert_eq!(fs::read_to_string(&journal).unwrap().lines().count(), 46);

    let (logs, runs) = store::read_cold_body(&dir, PANE).unwrap();
    assert_eq!(logs, pane.logs());
    assert_eq!(runs.as_deref(), Some(pane.graph_runs()));

    // The same pane written whole, as the save does when the run ends or the journal is full.
    let whole = temp_dir("graph-run-journal-whole");
    let sessions = whole.join(store::SESSIONS_DIR);
    fs::create_dir_all(&sessions).unwrap();
    let bytes = store::encode_body(&pane, store.body_revision(PANE)).unwrap();
    fs::write(sessions.join(store::body_file_name(PANE)), bytes).unwrap();
    let (whole_logs, whole_runs) = store::read_cold_body(&whole, PANE).unwrap();
    assert_eq!(logs, whole_logs);
    assert_eq!(runs, whole_runs);

    // And an app started after a crash loads it with every block of the running request.
    let mut after_crash = Store::new(dir.clone(), None, true);
    let loaded = after_crash.load(&Locale::new("en")).unwrap();
    let run = loaded.session(PANE).unwrap().graph_runs().last().unwrap().clone();
    assert_eq!(run.root_entries(), running_run(&store).root_entries());
    assert_eq!(run.agents()[0].entries(), running_run(&store).agents()[0].entries());
    assert_eq!(loaded.session(PANE).unwrap().logs(), pane.logs());
    assert_eq!(after_crash.body_revision(PANE), store.body_revision(PANE));
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(whole).unwrap();
}

/// What an app before 0.8.8 reads: it passes over `graphPatches`, so it replays every entry and keeps the running request's run
/// as the body file had it.
#[test]
fn an_older_app_reads_every_entry_and_the_run_as_its_file_had_it() {
    let dir = temp_dir("graph-run-journal-old");
    let mut store = running_store(&dir);
    let on_file = store::read_cold_body(&dir, PANE).unwrap().1.unwrap();
    drive(&mut store, &dir, 0, 20);
    let journal = dir.join(store::SESSIONS_DIR).join(store::journal_file_name(PANE));
    let mut older = String::new();
    for line in fs::read_to_string(&journal).unwrap().lines() {
        let mut record: Value = serde_json::from_str(line).unwrap();
        record.as_object_mut().unwrap().remove("graphPatches");
        older.push_str(&serde_json::to_string(&record).unwrap());
        older.push('\n');
    }
    fs::write(&journal, older).unwrap();
    let (logs, runs) = store::read_cold_body(&dir, PANE).unwrap();
    assert_eq!(logs, store.snapshot.session(PANE).unwrap().logs());
    assert_eq!(runs.unwrap(), on_file);
    fs::remove_dir_all(dir).unwrap();
}

/// A patch laid over a run other than the one it was made from is not laid, nor are that run's later ones: the run stays as it was
/// before, and the entries are all replayed.
#[test]
fn a_patch_over_another_run_is_passed_over() {
    let dir = temp_dir("graph-run-journal-mismatch");
    let mut store = running_store(&dir);
    drive(&mut store, &dir, 0, 1);
    let expected = running_run(&store);
    drive(&mut store, &dir, 1, 10);
    // Block 1's patch lost: block 2's is made from a run of 2 blocks, which the replay does not hold.
    let journal = dir.join(store::SESSIONS_DIR).join(store::journal_file_name(PANE));
    let mut lines: Vec<String> = fs::read_to_string(&journal).unwrap().lines().map(str::to_string).collect();
    let mut record: Value = serde_json::from_str(&lines[2]).unwrap();
    assert!(record.as_object_mut().unwrap().remove("graphPatches").is_some());
    lines[2] = serde_json::to_string(&record).unwrap();
    fs::write(&journal, lines.join("\n") + "\n").unwrap();
    let (logs, runs) = store::read_cold_body(&dir, PANE).unwrap();
    assert_eq!(logs, store.snapshot.session(PANE).unwrap().logs());
    let runs = runs.unwrap();
    assert_eq!(runs.len(), OLDER_RUNS + 1);
    assert_eq!(runs.last().unwrap(), &expected);
    fs::remove_dir_all(dir).unwrap();
}

/// The write volume of a request of 60 blocks. Before MC-488 the run went whole into the journal at each save, which was full
/// after 5 to 9 blocks: 8 whole-file writes (19.9 MB) and 3.9 MB of journal for these 60 blocks, 70 writes (180 MB) and 29.8 MB
/// for 250.
#[test]
fn the_bytes_written_for_a_long_request_are_about_its_blocks() {
    let dir = temp_dir("graph-run-journal-volume");
    let mut store = running_store(&dir);
    let body = dir.join(store::SESSIONS_DIR).join(store::body_file_name(PANE));
    let body_size = size(&body);
    let blocks = 60;
    let volume = drive(&mut store, &dir, 0, blocks);
    println!(
        "{blocks} blocks of a request beside a body file of {body_size} bytes: {} bytes written ({} whole-file writes of {} bytes, \
         {} bytes of journal, {} index writes of {} bytes)",
        volume.total(),
        volume.body_writes,
        volume.body_bytes,
        volume.journal_bytes,
        volume.index_writes,
        volume.index_bytes
    );
    assert_eq!(volume.body_writes, 0, "{volume:?}");
    // A block here is about 1.8 KB in the log, 1.7 KB in the run and 1.7 KB in its sub-agent's a third of the time.
    assert!(volume.journal_bytes < blocks as u64 * 6_000, "{volume:?}");
    assert!(volume.total() < 400_000, "{volume:?}");
    fs::remove_dir_all(dir).unwrap();
}
