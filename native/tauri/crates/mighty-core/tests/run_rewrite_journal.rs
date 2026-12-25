//! MC-491: one request of about 150 blocks in a pane at its 400-entry cap whose 16 diagram runs (about 2.9 MB) are past the
//! diagram budget (2 MiB). The real app (build 3328) rewrote that pane's whole body file 6 times for the request, with journal
//! lines of 8.6 KB on average. The target: about one whole write per 100 blocks, plus one as the run ends.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::temp_dir;
use mighty_core::graph::{FlowStep, GraphResponseRecord, GraphTokenUsage, MightyGraphAgent, MightyGraphRun};
use mighty_core::json::Wire;
use mighty_core::locale::Locale;
use mighty_core::model::{
    AgentActivity, AgentRunTiming, AppSnapshot, BackgroundTask, BackgroundWork, LogEntry, RunSession, TodoItem, TodoProgress, Workspace,
};
use mighty_core::normalize::MAXIMUM_ENTRIES;
use mighty_core::store::{self, BodyJournalRecord, Store};
use mighty_core::time::DateTimeOffset;
use serde_json::Value;

const PANE: &str = "55555555-5555-4555-8555-555555555555";
const OLDER_RUNS: usize = 16;
const REQUEST: usize = OLDER_RUNS;

fn words(n: usize) -> String {
    "lorem ipsum dolor sit amet ".repeat(n)
}

fn stamp(n: usize) -> String {
    format!("2026-12-19T{:02}:{:02}:{:02}Z", (n / 3600) % 24, (n / 60) % 60, n % 60)
}

/// The same words as three-byte letters: as many bytes as `words(n)` or a little fewer, in a third of the characters.
fn wide_words(n: usize) -> String {
    "가나다라 마바사아".repeat(n)
}

/// A block of text, or every third one a tool call with its output (as the measured panes' blocks are).
fn block(id: String, n: usize, text_words: usize, done: bool) -> LogEntry {
    let tool = n % 3 == 1;
    LogEntry {
        source: None,
        id: Some(id.clone()),
        kind: Some(if n.is_multiple_of(11) { "user" } else { "assistant" }.into()),
        text: Some(format!("block {n}: {}", words(text_words))),
        timestamp: Some(stamp(n)),
        provider: Some("claude".into()),
        activity: tool.then(|| AgentActivity {
            id: format!("{id}-tool"),
            provider: "claude".into(),
            kind: "command".into(),
            state: if done { "completed" } else { "running" }.into(),
            summary: format!("cargo test --workspace -- block {n}"),
            tool_name: Some("Bash".into()),
            output: done.then(|| words(70)),
            duration_ms: done.then_some(1_200.0),
        }),
        images: None,
        phase: None,
    }
}

/// An entry of the log before the request: a short one, as only the entries' number counts (the 400-entry cap).
fn log(n: usize) -> LogEntry {
    block(format!("e{n:05}"), n, 2, true)
}

/// A block of an older run, its bytes in wide letters: every save cleans the runs letter by letter, which in a debug build was most
/// of these checks' time, while the diagram budget counts bytes.
fn older_block(id: String, n: usize) -> LogEntry {
    let mut entry = block(id, n, 0, true);
    entry.text = Some(format!("block {n}: {}", wide_words(27)));
    if let Some(activity) = &mut entry.activity {
        activity.output = Some(wide_words(75));
    }
    entry
}

fn step(run: usize, n: usize, status: &str) -> FlowStep {
    FlowStep {
        key: Some(format!("r{run}-s{n}")),
        content: Some(format!("Step {n}: read the files, change the code and check it")),
        active_form: Some(format!("Working on step {n}")),
        status: Some(status.into()),
        started_at: Some(stamp(n * 60)),
        ended_at: (status == "completed").then(|| stamp(n * 60 + 30)),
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

fn agent(run: usize, a: usize, entries: usize, status: &str) -> MightyGraphAgent {
    MightyGraphAgent {
        id: Some(format!("run{run:03}-agent{a}")),
        title: Some(format!("Explore part {a} of the code")),
        input: Some(format!("Find where part {a} of the journal is written. {}", words(20))),
        status: Some(status.into()),
        entries: Some((0..entries).map(|n| block(format!("run{run:03}-a{a}-{n:04}"), n, 25, true)).collect()),
        ..MightyGraphAgent::default()
    }
}

/// An older, finished request: about 180 KB of JSON (the measured pane's 16 were about 2.9 MB).
fn older_run(index: usize) -> MightyGraphRun {
    let blocks = 100;
    let older_agent = |a: usize| MightyGraphAgent {
        entries: Some((0..30).map(|n| older_block(format!("run{index:03}-a{a}-{n:04}"), n)).collect()),
        ..agent(index, a, 0, "completed")
    };
    MightyGraphRun {
        id: Some(format!("run{index:03}")),
        input: Some(format!("Request {index}: make the journal append only. {}", words(30))),
        status: Some("completed".into()),
        root_entries: Some((0..blocks).map(|n| older_block(format!("run{index:03}-b{n:04}"), n)).collect()),
        agents: Some((0..2).map(older_agent).collect()),
        result_entries: Some(vec![]),
        final_output: Some(format!("Done: the journal is append only. {}", words(250))),
        usage: Some(GraphTokenUsage { input_tokens: 90_000, output_tokens: 12_000, cache_read_tokens: 0, cache_creation_tokens: 0 }),
        response_records: Some((0..blocks / 2).map(|n| record(index, n)).collect()),
        provider: Some("claude".into()),
        steps: Some((0..12).map(|n| step(index, n, "completed")).collect()),
        ..MightyGraphRun::default()
    }
}

fn todo(done: usize) -> TodoProgress {
    TodoProgress {
        items: Some(
            (0..30)
                .map(|n| TodoItem {
                    content: Some(format!("Item {n} of the request: {}", words(5))),
                    status: Some(
                        match n.cmp(&done) {
                            std::cmp::Ordering::Less => "completed",
                            std::cmp::Ordering::Equal => "in_progress",
                            std::cmp::Ordering::Greater => "pending",
                        }
                        .into(),
                    ),
                    active_form: Some(format!("Working on item {n}: {}", words(4))),
                    id: Some(format!("todo-{n}")),
                })
                .collect(),
        ),
        run_id: Some(format!("run{REQUEST:03}")),
    }
}

fn background(started: usize, ended: usize) -> BackgroundWork {
    BackgroundWork {
        tasks: Some(
            (0..started)
                .map(|n| BackgroundTask {
                    id: Some(format!("bg-{n}")),
                    kind: Some("agent".into()),
                    description: Some(format!("Background check {n}")),
                    started_at: Some(stamp(n * 600)),
                    status: Some(if n < ended { "completed" } else { "running" }.into()),
                    tool_use_id: Some(format!("toolu_bg_{n}")),
                    summary: (n < ended).then(|| format!("Check {n} passed")),
                    ended_at: (n < ended).then(|| stamp(n * 600 + 300)),
                })
                .collect(),
        ),
        turn_ended: false,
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

/// A store holding the measured pane (400 entries, 16 older requests past the diagram budget), saved once whole while idle.
fn idle_store(dir: &Path) -> Store {
    let workspace = Workspace {
        id: Some("w1".into()),
        name: Some("Alpha".into()),
        path: Some(if cfg!(windows) { r"C:\mighty-test\alpha".into() } else { "/mighty-test/alpha".into() }),
        created_at: Some("2026-12-19T00:00:00Z".into()),
        ..Workspace::default()
    };
    let older: Vec<MightyGraphRun> = (0..OLDER_RUNS).map(older_run).collect();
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
    store
}

/// A request of `blocks` blocks, which `ends` (its last save finds the run completed) or is still running.
struct Request {
    blocks: usize,
    ends: bool,
}

impl Request {
    fn entry(&self, n: usize, streaming: bool) -> LogEntry {
        block(format!("e{:05}", MAXIMUM_ENTRIES + n), n, if streaming { 40 } else { 110 }, !streaming)
    }

    fn run_block(&self, n: usize, streaming: bool) -> LogEntry {
        block(format!("run{REQUEST:03}-b{n:04}"), n, if streaming { 10 } else { 25 }, !streaming)
    }

    /// The pane as the app holds it with blocks `0..=n`, `status` as given: `streaming` says block `n` is still being written (its
    /// text half there, its tool call running), as a save between two blocks finds it.
    fn pane(&self, base: &RunSession, n: usize, streaming: bool, status: &str) -> RunSession {
        let mut p = base.clone();
        p.status = Some(status.into());
        let mut logs = base.logs().to_vec();
        logs.extend((0..=n).map(|i| self.entry(i, streaming && i == n)));
        let skip = logs.len().saturating_sub(MAXIMUM_ENTRIES);
        p.logs = Some(logs.into_iter().skip(skip).collect());
        let agents = (n / 40 + 1).min(3);
        let finished = status != "running";
        let run = MightyGraphRun {
            id: Some(format!("run{REQUEST:03}")),
            input: Some(format!("Request {REQUEST}: write one whole file per hundred blocks. {}", words(30))),
            status: Some(status.into()),
            root_entries: Some((0..=n).map(|i| self.run_block(i, streaming && i == n)).collect()),
            agents: Some(
                (0..agents)
                    .map(|a| {
                        let from = a * 40;
                        let count = (n + 1).saturating_sub(from).min(if a + 1 == agents { usize::MAX } else { 40 }) / 2;
                        let mut built = agent(REQUEST, a, count, if a + 1 == agents && !finished { "running" } else { "completed" });
                        built.input = Some(format!("Find where part {a} of the journal is written. {}", words(20)));
                        built
                    })
                    .collect(),
            ),
            result_entries: Some(vec![]),
            final_output: finished.then(|| format!("Done: one whole file per hundred blocks. {}", words(250))),
            usage: Some(GraphTokenUsage {
                input_tokens: 10_000 + n as i64 * 1_300,
                output_tokens: 300 * n as i64,
                cache_read_tokens: 0,
                cache_creation_tokens: 0,
            }),
            response_records: Some((0..=n / 2).map(|i| record(REQUEST, i)).collect()),
            provider: Some("claude".into()),
            steps: Some((0..=n / 8).map(|i| step(REQUEST, i, if i == n / 8 && !finished { "in_progress" } else { "completed" })).collect()),
            ..MightyGraphRun::default()
        };
        let mut runs = base.graph_runs().to_vec();
        runs.push(run);
        p.graph_runs = Some(runs);
        p.todo_progress = Some(todo((n / 6).min(29)));
        p.background_work = Some(background((n / 30 + 1).min(5), n / 30));
        p.run_timing = p.run_timing.map(|t| AgentRunTiming { last_observed_at: DateTimeOffset::now(), ..t });
        p
    }
}

fn size(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

#[derive(Debug, Default)]
struct Measure {
    saves: usize,
    rewrites: Vec<(usize, &'static str)>,
    rewrite_bytes: u64,
    records: usize,
    journal_bytes: u64,
    /// Bytes per kind of op (patches by the run member they change).
    kinds: BTreeMap<String, (usize, u64)>,
    largest_record: usize,
    index_writes: usize,
}

fn count_record(measure: &mut Measure, line: &str) {
    measure.records += 1;
    measure.journal_bytes += line.len() as u64 + 1;
    measure.largest_record = measure.largest_record.max(line.len());
    let value: Value = serde_json::from_str(line).unwrap();
    for (name, member) in value.as_object().unwrap() {
        let list = match member {
            Value::Array(list) => list,
            // The record's own fields: the front trims and the meta patch.
            _ if ["trimFront", "trimRuns", "metaPatch"].contains(&name.as_str()) => {
                let slot = measure.kinds.entry(name.clone()).or_default();
                slot.0 += 1;
                slot.1 += serde_json::to_string(member).unwrap().len() as u64;
                continue;
            }
            _ => continue,
        };
        for op in list {
            let mut kind = op["op"].as_str().unwrap_or(name).to_string();
            if kind == "graphRunPatch" {
                let own = op["id"].as_str() == Some(&format!("run{REQUEST:03}"));
                kind = format!("graphRunPatch({})", if own { "the request's run" } else { "an older run" });
            }
            let bytes = serde_json::to_string(op).unwrap().len() as u64;
            let slot = measure.kinds.entry(kind.clone()).or_default();
            slot.0 += 1;
            slot.1 += bytes;
            if let Some(fields) = op["patch"]["fields"].as_object() {
                for (field, patch) in fields {
                    let slot = measure.kinds.entry(format!("{kind}.{field}")).or_default();
                    slot.0 += 1;
                    slot.1 += serde_json::to_string(patch).unwrap().len() as u64;
                }
            }
            if let Some(op) = op.as_object().filter(|o| o.get("op").and_then(Value::as_str) == Some("meta")) {
                for (field, v) in op {
                    if field != "op" && !v.is_null() {
                        let slot = measure.kinds.entry(format!("meta.{field}")).or_default();
                        slot.0 += 1;
                        slot.1 += serde_json::to_string(v).unwrap().len() as u64;
                    }
                }
            }
        }
    }
    // Every record reads back as it was written.
    assert_eq!(BodyJournalRecord::read(&value).unwrap().to_json(), line);
}

/// Why the save that just rewrote the whole file did: the change was no journal diff (and which part of it), or the line or the
/// journal was full.
fn cause(before: &RunSession, after: &RunSession, journal_before: u64) -> &'static str {
    if after.status() != "running" {
        return "run ended";
    }
    match store::diff_body(before, after) {
        None if after.graph_runs().len() < before.graph_runs().len() => "(c) an older run left the diagram budget",
        None if after.graph_runs().iter().zip(before.graph_runs()).any(|(a, b)| a.id != b.id) => "(c) an older run left the diagram budget",
        None => "(b) a log change outside the journal's window",
        Some(ops) => {
            let line = BodyJournalRecord { rev: 1, session_id: PANE.into(), ops }.to_json().len();
            if line >= store::JOURNAL_MAX_LINE_BYTES {
                "(a) one record over the line cap"
            } else if journal_before + line as u64 > store::JOURNAL_MAX_FILE_BYTES {
                "journal full (bytes)"
            } else {
                "journal full (records)"
            }
        }
    }
}

/// The request through the store's save as the app's saver makes them: a save as each block starts streaming every fourth block,
/// and a save once each block is whole; then the run's end.
fn drive(store: &mut Store, dir: &Path, request: &Request) -> Measure {
    let sessions = dir.join(store::SESSIONS_DIR);
    let body = sessions.join(store::body_file_name(PANE));
    let journal = sessions.join(store::journal_file_name(PANE));
    let state = dir.join(store::STATE_FILE);
    let base = RunSession::clone(store.snapshot.session(PANE).unwrap());
    let mut measure = Measure::default();
    let mut body_now = fs::read(&body).unwrap();
    let mut index_now = fs::read(&state).unwrap();
    let mut save = |store: &mut Store, pane: RunSession, at: usize, measure: &mut Measure| {
        let before = RunSession::clone(store.snapshot.session(PANE).unwrap());
        let journal_text = fs::read_to_string(&journal).unwrap_or_default();
        let journal_before = journal_text.len() as u64;
        let mut next = store.snapshot.clone();
        next.sessions = Some(vec![Arc::new(pane)]);
        store.save(&next).unwrap();
        measure.saves += 1;
        let written = fs::read(&body).unwrap();
        if written != body_now {
            let after = RunSession::clone(store.snapshot.session(PANE).unwrap());
            measure.rewrites.push((at, cause(&before, &after, journal_before)));
            measure.rewrite_bytes += written.len() as u64;
            body_now = written;
        } else {
            let text = fs::read_to_string(&journal).unwrap_or_default();
            if let Some(line) = text.get(journal_text.len()..).and_then(|rest| rest.lines().next()) {
                count_record(measure, line);
            }
        }
        let index = fs::read(&state).unwrap();
        if index != index_now {
            measure.index_writes += 1;
            index_now = index;
        }
    };
    for n in 0..request.blocks {
        if n % 4 == 0 {
            save(store, request.pane(&base, n, true, "running"), n, &mut measure);
        }
        save(store, request.pane(&base, n, false, "running"), n, &mut measure);
    }
    if request.ends {
        save(store, request.pane(&base, request.blocks - 1, false, "completed"), request.blocks, &mut measure);
    }
    measure
}

fn report(measure: &Measure, body_bytes: u64) {
    println!("body file {body_bytes} bytes; {} saves, {} index writes", measure.saves, measure.index_writes);
    println!("{} whole-file rewrites ({} bytes):", measure.rewrites.len(), measure.rewrite_bytes);
    for (at, why) in &measure.rewrites {
        println!("  at block {at}: {why}");
    }
    println!(
        "{} journal records, {} bytes, {} a record on average, the largest {}",
        measure.records,
        measure.journal_bytes,
        measure.journal_bytes / measure.records.max(1) as u64,
        measure.largest_record
    );
    for (kind, (count, bytes)) in &measure.kinds {
        println!("  {kind}: {count} x, {bytes} bytes, {} each", bytes / (*count).max(1) as u64);
    }
}

/// Measured with this test before MC-491 (0.8.8): 4 whole-file writes (14.1 MB: one as an older run left the diagram budget, two
/// as the journal's 512 KB filled, one as the run ended) and 185 journal records of 8.2 KB on average, 25 of them a `meta` of 11 KB
/// (the checklist whole). The real app's pane rewrote its file 6 times, with records of 8.6 KB on average.
#[test]
fn a_request_of_150_blocks_beside_runs_past_the_budget_rewrites_the_file_at_most_twice() {
    let dir = temp_dir("run-rewrite-journal");
    let mut store = idle_store(&dir);
    let body = dir.join(store::SESSIONS_DIR).join(store::body_file_name(PANE));
    let body_bytes = size(&body);
    let request = Request { blocks: 150, ends: true };
    let measure = drive(&mut store, &dir, &request);
    report(&measure, body_bytes);
    // One as the journal reaches its 128 records (about 100 blocks), one as the run ends.
    assert!(measure.rewrites.len() <= 2, "{measure:#?}");
    assert!(measure.rewrites.iter().all(|(_, why)| ["journal full (records)", "run ended"].contains(why)), "{:?}", measure.rewrites);
    assert!(measure.kinds.contains_key("trimRuns"), "an older run left the budget as a record's trim: {:?}", measure.kinds.keys());
    // The checklist whole once (the request's first), then what changed in it.
    assert!(measure.kinds.get("meta").is_none_or(|(count, _)| *count <= 1), "{:?}", measure.kinds.get("meta"));
    // About what the block added: its log entry (3 KB here), its copy in the run and a sub-agent's.
    assert!(measure.journal_bytes / (measure.records as u64) < 7_500, "{measure:#?}");
    fs::remove_dir_all(dir).unwrap();
}

/// The request's first 90 blocks (an older run left the budget at block 28, the checklist changed every 6 blocks): the pane read back
/// from its body file and journal is the pane the store holds, the one a whole write of it reads back as, and the one an app started
/// after a crash loads.
#[test]
fn the_journal_with_run_trims_and_meta_patches_replays_to_the_pane() {
    let dir = temp_dir("run-rewrite-journal-replay");
    let mut store = idle_store(&dir);
    let measure = drive(&mut store, &dir, &Request { blocks: 90, ends: false });
    assert_eq!(measure.rewrites.len(), 0, "{measure:#?}");
    assert!(measure.kinds.contains_key("trimRuns") && measure.kinds.contains_key("metaPatch"), "{:?}", measure.kinds.keys());
    let pane = store.snapshot.session(PANE).cloned().unwrap();

    let (logs, runs) = store::read_cold_body(&dir, PANE).unwrap();
    assert_eq!(logs, pane.logs());
    assert_eq!(runs.as_deref(), Some(pane.graph_runs()));

    let whole = temp_dir("run-rewrite-journal-whole");
    let sessions = whole.join(store::SESSIONS_DIR);
    fs::create_dir_all(&sessions).unwrap();
    fs::write(sessions.join(store::body_file_name(PANE)), store::encode_body(&pane, store.body_revision(PANE)).unwrap()).unwrap();
    let (whole_logs, whole_runs) = store::read_cold_body(&whole, PANE).unwrap();
    assert_eq!(logs, whole_logs);
    assert_eq!(runs, whole_runs);

    let mut after_crash = Store::new(dir.clone(), None, true);
    let loaded = after_crash.load(&Locale::new("en")).unwrap();
    let restored = loaded.session(PANE).unwrap();
    assert_eq!(restored.logs(), pane.logs());
    assert_eq!(restored.todo_progress, pane.todo_progress);
    assert_eq!(
        restored.background_work.as_ref().map(|b| b.tasks.as_ref().map(Vec::len)),
        pane.background_work.as_ref().map(|b| b.tasks.as_ref().map(Vec::len))
    );
    let ids = |runs: &[MightyGraphRun]| runs.iter().map(|r| r.id().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(restored.graph_runs()), ids(pane.graph_runs()));
    assert_eq!(restored.graph_runs().last().unwrap().root_entries(), pane.graph_runs().last().unwrap().root_entries());
    assert_eq!(after_crash.body_revision(PANE), store.body_revision(PANE));
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(whole).unwrap();
}

/// What an app before 0.8.9 reads: it passes over `trimRuns`/`firstRunId` and `metaPatch`, so it keeps the run that left the budget
/// in front and the checklist as the request's first save had it; every log entry replays, and its load leaves the older run out
/// again.
#[test]
fn an_older_app_reads_every_entry_and_its_load_leaves_the_run_out() {
    let dir = temp_dir("run-rewrite-journal-old");
    let mut store = idle_store(&dir);
    drive(&mut store, &dir, &Request { blocks: 60, ends: false });
    let journal = dir.join(store::SESSIONS_DIR).join(store::journal_file_name(PANE));
    let mut older = String::new();
    let mut first_meta = None;
    for line in fs::read_to_string(&journal).unwrap().lines() {
        let mut record: Value = serde_json::from_str(line).unwrap();
        let fields = record.as_object_mut().unwrap();
        for name in ["trimRuns", "firstRunId", "metaPatch"] {
            fields.remove(name);
        }
        for op in fields["ops"].as_array().unwrap() {
            assert!(["logAppend", "logReplaceLast", "graphRunUpsert", "meta"].contains(&op["op"].as_str().unwrap()), "{op}");
            if op["op"] == "meta" && first_meta.is_none() {
                first_meta = Some(op["todoProgress"].clone());
            }
        }
        older.push_str(&serde_json::to_string(&record).unwrap());
        older.push('\n');
    }
    fs::write(&journal, older).unwrap();
    let pane = store.snapshot.session(PANE).cloned().unwrap();
    let (logs, runs) = store::read_cold_body(&dir, PANE).unwrap();
    assert_eq!(logs, pane.logs());
    let runs = runs.unwrap();
    assert_eq!(runs.len(), pane.graph_runs().len() + 1, "the run that left the budget is still in front");
    assert_eq!(&runs[1..].last().unwrap().root_entries(), &pane.graph_runs().last().unwrap().root_entries());

    let mut loaded_store = Store::new(dir.clone(), None, true);
    let loaded = loaded_store.load(&Locale::new("en")).unwrap();
    let restored = loaded.session(PANE).unwrap();
    assert_eq!(restored.logs(), pane.logs());
    let ids = |runs: &[MightyGraphRun]| runs.iter().map(|r| r.id().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(restored.graph_runs()), ids(pane.graph_runs()));
    let checklist = restored.todo_progress.as_ref().map(|t| serde_json::from_str::<Value>(&t.to_json()).unwrap());
    assert_eq!(checklist, first_meta);
    fs::remove_dir_all(dir).unwrap();
}
