//! MC-151: what each turn of a loop planned, did, answered and changed, for the loop's detail (docs/loops-contract.md "Rounds").
//!
//! - A [`Round`] is read from the turn's own run (its steps, snapshots, words and answer; mighty-core graph.rs) when the turn ends, and the
//!   results of its checks are put to it as they end. Secrets are redacted and every text is cut.
//! - They are kept in `<data>/loop-rounds/<loop id>.json` by run id, apart from `loops.json`: that list is pushed whole on every change.
//!   A loop forgotten takes its file along.
//! - The page asks for them (`loopRounds`) when a detail opens and as the loop moves; the turn under way is read live, and a turn from
//!   before this file existed is read from its pane while that is there.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mighty_core::graph::{MightyGraphRun, RunCheckpoint};
use mighty_delegation::loops::CheckResult;
use mighty_delegation::verify::cap_chars;
use serde::{Deserialize, Serialize};

use crate::host::Host;

/// The most of a request, an answer and one of the agent's words on the way.
const ASKED_CHARS: usize = 2_000;
const ANSWER_CHARS: usize = 12_000;
const SAID_CHARS: usize = 400;
/// The most steps, words on the way and files of one turn.
const MAXIMUM_STEPS: usize = 60;
const MAXIMUM_SAID: usize = 40;
const MAXIMUM_FILES: usize = 300;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Round {
    pub run_id: String,
    /// What the turn was asked.
    pub asked: String,
    /// The agent's own plan, as its steps stood.
    pub plan: Vec<Step>,
    /// What it said on the way, oldest first.
    pub said: Vec<Said>,
    /// Its tool uses by kind (`read`, `edit`, `command`, `tool`), and its sub-agents.
    pub uses: BTreeMap<String, u32>,
    pub helpers: Vec<Helper>,
    /// Its final answer.
    pub answer: String,
    /// What it changed: the files between the snapshots `base` and `tree`, and how many more there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree: Option<String>,
    pub files: Vec<File>,
    pub more: i64,
    /// The app's checks after it, the last result of each.
    pub checks: Vec<Check>,
    /// Still under way.
    pub live: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Step {
    pub text: String,
    /// `pending`, `in_progress`, `completed`, …
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    /// The files its snapshot saw changed.
    pub files: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Said {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Helper {
    pub title: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct File {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Check {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
    pub summary: String,
    pub duration_ms: u64,
}

fn words(text: &str, most: usize) -> String {
    cap_chars(crate::verify::redact(text).trim(), most)
}

/// The words of a run as its result shows them: its final answer, else the last of its result, else the last it said.
fn answer_of(run: &MightyGraphRun) -> String {
    let said = |entries: &[mighty_core::model::LogEntry]| {
        entries.iter().rev().find(|e| e.kind() == "assistant" && !e.text().trim().is_empty()).map(|e| e.text().to_string())
    };
    run.final_output
        .clone()
        .filter(|f| !f.trim().is_empty())
        .or_else(|| said(run.result_entries.as_deref().unwrap_or_default()))
        .or_else(|| said(run.root_entries.as_deref().unwrap_or_default()))
        .unwrap_or_default()
}

/// The files of every snapshot of the turn, one entry a path, as it first and last was.
fn files_of(checkpoints: &[RunCheckpoint]) -> (Vec<File>, i64) {
    let after = checkpoints.iter().filter(|c| c.kind != "start");
    let more = after.clone().map(|c| c.more.unwrap_or(0)).sum();
    let files = after.flat_map(|c| &c.files).map(|f| File {
        path: f.path.clone(),
        old_path: f.old_path.clone(),
        status: f.status.clone(),
        added: f.added,
        removed: f.removed,
    });
    merged(files, more)
}

/// MC-230: `round` with what the runs before it left for it (they reached their agent's usage limit): one turn, all its changes.
pub fn go_on(round: &mut Round, earlier: &[Round]) {
    if earlier.is_empty() {
        return;
    }
    let more = earlier.iter().map(|r| r.more).sum::<i64>() + round.more;
    let files = earlier.iter().flat_map(|r| &r.files).chain(&round.files).cloned();
    (round.files, round.more) = merged(files, more);
    round.base = earlier.iter().find_map(|r| r.base.clone()).or(round.base.take());
    round.tree = round.tree.take().or_else(|| earlier.iter().rev().find_map(|r| r.tree.clone()));
}

fn merged(all: impl Iterator<Item = File>, mut more: i64) -> (Vec<File>, i64) {
    let mut found: BTreeMap<String, File> = BTreeMap::new();
    for file in all {
        merge(&mut found, &file);
    }
    let mut files: Vec<File> = found.into_values().collect();
    more += files.len().saturating_sub(MAXIMUM_FILES) as i64;
    files.truncate(MAXIMUM_FILES);
    (files, more)
}

fn merge(found: &mut BTreeMap<String, File>, file: &File) {
    let sum = |a: Option<i64>, b: Option<i64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    };
    let earlier = file.old_path.as_ref().and_then(|old| found.remove(old)).or_else(|| found.remove(&file.path));
    let status = match (earlier.as_ref().map(|e| e.status.as_str()), file.status.as_str()) {
        // Made and taken away in the same turn: nothing of it is left.
        (Some("A"), "D") => return,
        (Some("A"), _) => "A".to_string(),
        // Taken away and written again: it was there before the turn and is there after it.
        (Some("D"), "A") => "M".to_string(),
        // Named anew, then changed: still named anew.
        (Some("R"), "M") => "R".to_string(),
        _ => file.status.clone(),
    };
    let old_path = match &earlier {
        Some(e) if e.status == "A" => None,
        Some(e) => e.old_path.clone().or_else(|| file.old_path.clone()),
        None => file.old_path.clone(),
    };
    let (added, removed) = earlier.map_or((None, None), |e| (e.added, e.removed));
    let (added, removed) = (sum(added, file.added), sum(removed, file.removed));
    let (path, old_path, status) = match old_path {
        // Named anew, then taken away: the old one is gone; the new name was never there before the turn.
        Some(old) if status == "D" => (old, None, status),
        // Named back: the same file, changed if a line of it was.
        Some(old) if old == file.path => {
            if added.unwrap_or(0) + removed.unwrap_or(0) == 0 {
                return;
            }
            (old, None, "M".to_string())
        }
        old_path => (file.path.clone(), old_path, status),
    };
    found.insert(path.clone(), File { path, old_path, status, added, removed });
}

/// MC-237: what a run the app takes back from the daemon after a restart is asked: it goes on with the turn before it.
pub const TAKEN_BACK: &str = "(continue)";

/// The runs of the turn that ended as `runs[last]`, oldest first: the app may have quit and come back during it.
pub fn one_turn(runs: &[MightyGraphRun], last: usize) -> Vec<String> {
    let first = (0..=last).rev().find(|&i| runs[i].input.as_deref() != Some(TAKEN_BACK)).unwrap_or(last);
    runs[first..=last].iter().filter_map(|r| r.id.clone()).collect()
}

/// The runs of the turn that began between `from` and `to` and went on after a restart; none when none did, or it has not ended.
pub fn went_on(runs: &[MightyGraphRun], from: &str, to: &str) -> Vec<String> {
    let began = |run: &MightyGraphRun| {
        let start = run.checkpoints.as_deref().unwrap_or_default().iter().find(|c| c.kind == "start").and_then(|c| c.at.clone());
        start.or_else(|| run.root_entries.as_deref()?.first()?.timestamp.clone())
    };
    let last = runs.iter().rposition(|r| r.input.as_deref() == Some(TAKEN_BACK));
    let Some(last) = last.filter(|&i| matches!(runs[i].status(), "completed" | "error" | "stopped")) else { return Vec::new() };
    let turn = one_turn(runs, last);
    let first = runs.iter().find(|r| r.id.as_ref() == turn.first()).and_then(began);
    if first.is_some_and(|at| from <= at.as_str() && at.as_str() <= to) { turn } else { Vec::new() }
}

/// The turn `run` as a round; its checks are put to it later ([`checked`]).
pub fn read(run: &MightyGraphRun, live: bool) -> Round {
    let checkpoints = run.checkpoints.as_deref().unwrap_or_default();
    let (files, more) = files_of(checkpoints);
    let plan = run
        .steps
        .as_deref()
        .unwrap_or_default()
        .iter()
        .take(MAXIMUM_STEPS)
        .map(|s| Step {
            text: words(s.content.as_deref().unwrap_or_default(), SAID_CHARS),
            status: s.status.clone().unwrap_or_default(),
            started_at: s.started_at.clone(),
            ended_at: s.ended_at.clone(),
            files: checkpoints
                .iter()
                .filter(|c| c.kind == "step" && c.step_key.is_some() && c.step_key == s.key)
                .map(|c| c.files.len() as u32 + c.more.unwrap_or(0).max(0) as u32)
                .sum(),
        })
        .filter(|s| !s.text.is_empty())
        .collect();
    let answer = answer_of(run);
    let root = run.root_entries.as_deref().unwrap_or_default();
    let mut uses: BTreeMap<String, u32> = BTreeMap::new();
    for activity in root.iter().filter_map(|e| e.activity.as_ref()) {
        *uses.entry(activity.kind.clone()).or_default() += 1;
    }
    let mut said: Vec<Said> = root
        .iter()
        .filter(|e| e.kind() == "assistant" && !e.text().trim().is_empty() && e.text().trim() != answer.trim())
        .map(|e| Said { at: e.timestamp.clone(), text: words(e.text(), SAID_CHARS) })
        .collect();
    let over = said.len().saturating_sub(MAXIMUM_SAID);
    said.drain(..over);
    let helpers = run
        .agents
        .as_deref()
        .unwrap_or_default()
        .iter()
        .take(MAXIMUM_STEPS)
        .map(|a| Helper { title: words(a.title.as_deref().unwrap_or_default(), 120), status: a.status.clone().unwrap_or_default() })
        .filter(|h| !h.title.is_empty())
        .collect();
    Round {
        run_id: run.id.clone().unwrap_or_default(),
        asked: words(run.input.as_deref().unwrap_or_default(), ASKED_CHARS),
        plan,
        said,
        uses,
        helpers,
        answer: if live { String::new() } else { words(&answer, ANSWER_CHARS) },
        base: checkpoints.iter().find(|c| c.kind == "start").map(|c| c.tree.clone()).or_else(|| checkpoints.first()?.base.clone()),
        tree: checkpoints.iter().rev().find(|c| c.kind != "start").map(|c| c.tree.clone()),
        files,
        more,
        checks: Vec::new(),
        live,
    }
}

/// `results` put to the round's checks, the last of each kept.
pub fn checked(round: &mut Round, results: &[CheckResult]) {
    for result in results {
        let check = Check {
            id: result.id.clone(),
            passed: result.passed,
            summary: words(&result.summary, SAID_CHARS),
            duration_ms: result.duration_ms,
        };
        match round.checks.iter_mut().find(|c| c.id == check.id) {
            Some(slot) => *slot = check,
            None => round.checks.push(check),
        }
    }
}

// ── the store ────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn path(host: &Host, id: &str) -> Option<PathBuf> {
    let plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    plain.then(|| host.data_dir.join("loop-rounds").join(format!("{id}.json")))
}

/// The kept rounds of the loop `id`, by run id.
pub fn load(host: &Host, id: &str) -> BTreeMap<String, Round> {
    let bytes = path(host, id).and_then(|p| std::fs::read(p).ok());
    bytes.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// One round of the loop `id` made or changed. Only its driver writes a loop's file.
pub fn keep(host: &Host, id: &str, run_id: &str, edit: impl FnOnce(&mut Round)) {
    let Some(file) = path(host, id) else { return };
    let mut rounds = load(host, id);
    let round = rounds.entry(run_id.to_string()).or_insert_with(|| Round { run_id: run_id.to_string(), ..Round::default() });
    edit(round);
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(&rounds) {
        let _ = mighty_core::automation::write_atomic(&file, &bytes);
    }
}

pub fn forget(host: &Host, id: &str) {
    if let Some(file) = path(host, id) {
        let _ = std::fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use mighty_core::graph::{CheckpointFile, FlowStep};
    use mighty_core::model::{AgentActivity, LogEntry};

    use super::*;

    fn file(path: &str, status: &str, added: i64, removed: i64) -> CheckpointFile {
        CheckpointFile { path: path.into(), old_path: None, status: status.into(), added: Some(added), removed: Some(removed) }
    }

    fn checkpoint(kind: &str, tree: &str, key: Option<&str>, files: Vec<CheckpointFile>) -> RunCheckpoint {
        RunCheckpoint {
            kind: kind.into(),
            at: None,
            label: None,
            step_key: key.map(str::to_string),
            tree: tree.into(),
            base: None,
            files,
            more: None,
        }
    }

    fn entry(kind: &str, text: &str, tool: Option<&str>) -> LogEntry {
        let activity = tool.map(|kind| AgentActivity {
            id: "a".into(),
            provider: "claude".into(),
            kind: kind.into(),
            state: "completed".into(),
            summary: String::new(),
            tool_name: None,
            output: None,
            duration_ms: None,
        });
        LogEntry { kind: Some(kind.into()), text: Some(text.into()), activity, ..LogEntry::default() }
    }

    fn run() -> MightyGraphRun {
        let step = |key: &str, text: &str| FlowStep {
            key: Some(key.into()),
            content: Some(text.into()),
            active_form: None,
            status: Some("completed".into()),
            started_at: None,
            ended_at: None,
        };
        MightyGraphRun {
            id: Some("r1".into()),
            input: Some("fix it".into()),
            status: Some("completed".into()),
            steps: Some(vec![step("1", "read"), step("2", "write"), step("3", "  ")]),
            root_entries: Some(vec![
                entry("system", "", Some("read")),
                entry("assistant", "Reading first.", None),
                entry("system", "", Some("edit")),
                entry("system", "", Some("edit")),
                entry("assistant", "Done: both fixed.", None),
            ]),
            final_output: Some("Done: both fixed.".into()),
            checkpoints: Some(vec![
                checkpoint("start", "t0", None, vec![]),
                checkpoint("step", "t1", Some("1"), vec![file("new.rs", "A", 10, 0), file("gone.rs", "A", 3, 0)]),
                checkpoint("end", "t2", None, vec![file("new.rs", "M", 2, 1), file("gone.rs", "D", 0, 3), file("old.rs", "M", 4, 4)]),
            ]),
            ..MightyGraphRun::default()
        }
    }

    #[test]
    fn a_turn_reads_as_its_plan_its_words_its_answer_and_what_is_left_of_its_changes() {
        let round = read(&run(), false);
        assert_eq!(round.plan.iter().map(|s| (s.text.as_str(), s.files)).collect::<Vec<_>>(), [("read", 2), ("write", 0)]);
        assert_eq!(round.said.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Reading first."], "the answer is not said twice");
        assert_eq!((round.uses.get("read"), round.uses.get("edit")), (Some(&1), Some(&2)));
        assert_eq!(round.answer, "Done: both fixed.");
        assert_eq!((round.base.as_deref(), round.tree.as_deref()), (Some("t0"), Some("t2")));
        let files: Vec<_> = round.files.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.added, f.removed)).collect();
        assert_eq!(files, [("new.rs", "A", Some(12), Some(1)), ("old.rs", "M", Some(4), Some(4))], "made and taken away: not a change");
        let live = read(&run(), true);
        assert!(live.live && live.answer.is_empty(), "no answer while it works");
    }

    #[test]
    fn a_turn_another_agent_went_on_with_shows_what_both_changed() {
        let made =
            |path: &str, status: &str, added| File { path: path.into(), status: status.into(), added: Some(added), ..File::default() };
        let limited = Round {
            base: Some("t0".into()),
            tree: Some("t1".into()),
            files: vec![made("a.rs", "A", 4), made("gone.rs", "A", 1)],
            ..Round::default()
        };
        let mut round = Round {
            base: Some("t1".into()),
            tree: Some("t2".into()),
            files: vec![made("a.rs", "M", 2), made("gone.rs", "D", 0), made("b.rs", "M", 1)],
            ..Round::default()
        };
        let alone = round.clone();
        go_on(&mut round, &[]);
        assert_eq!(round, alone);
        go_on(&mut round, &[limited]);
        assert_eq!((round.base.as_deref(), round.tree.as_deref()), (Some("t0"), Some("t2")));
        assert_eq!(round.files, [made("a.rs", "A", 6), made("b.rs", "M", 1)]);
    }

    #[test]
    fn secrets_are_redacted_and_a_check_run_again_keeps_its_last_result() {
        let mut run = run();
        run.final_output = Some("the key is ghp_abcdefghijklmnopqrstuvwxyz0123456789".into());
        let mut round = read(&run, false);
        assert!(!round.answer.contains("ghp_abcdefghij"), "{}", round.answer);
        let result = |passed: bool, summary: &str| CheckResult {
            id: "c1".into(),
            passed: Some(passed),
            commands: vec![],
            browser: None,
            summary: summary.into(),
            duration_ms: 5,
        };
        checked(&mut round, &[result(false, "1 failed")]);
        checked(&mut round, &[result(true, "all passed")]);
        assert_eq!(round.checks.iter().map(|c| (c.passed, c.summary.as_str())).collect::<Vec<_>>(), [(Some(true), "all passed")]);
    }

    #[test]
    fn a_file_touched_twice_is_listed_as_it_first_and_last_was() {
        let renamed = |path: &str, old: &str| CheckpointFile {
            path: path.into(),
            old_path: Some(old.into()),
            status: "R".into(),
            added: Some(0),
            removed: Some(0),
        };
        let listed = |first: CheckpointFile, then: CheckpointFile| {
            let mut run = run();
            run.checkpoints = Some(vec![
                checkpoint("start", "t0", None, vec![]),
                checkpoint("step", "t1", Some("1"), vec![first]),
                checkpoint("end", "t2", None, vec![then]),
            ]);
            read(&run, false).files.into_iter().map(|f| (f.path, f.old_path, f.status)).collect::<Vec<_>>()
        };
        let is = |path: &str, old: Option<&str>, status: &str| vec![(path.to_string(), old.map(str::to_string), status.to_string())];
        assert_eq!(listed(file("lib.rs", "D", 0, 40), file("lib.rs", "A", 42, 0)), is("lib.rs", None, "M"));
        assert_eq!(listed(renamed("b.rs", "a.rs"), renamed("a.rs", "b.rs")), []);
        assert_eq!(listed(renamed("b.rs", "a.rs"), file("b.rs", "D", 0, 10)), is("a.rs", None, "D"));
        assert_eq!(listed(renamed("b.rs", "a.rs"), file("b.rs", "M", 2, 1)), is("b.rs", Some("a.rs"), "R"));
        assert_eq!(listed(file("n.rs", "A", 3, 0), renamed("m.rs", "n.rs")), is("m.rs", None, "A"));
    }

    #[test]
    fn a_turn_that_went_on_after_a_restart_is_found_and_a_persons_request_is_not_its() {
        let run = |id: &str, input: &str, status: &str, at: &str| MightyGraphRun {
            id: Some(id.into()),
            input: Some(input.into()),
            status: Some(status.into()),
            checkpoints: Some(vec![RunCheckpoint { at: Some(at.into()), ..checkpoint("start", "t", None, vec![]) }]),
            ..MightyGraphRun::default()
        };
        let mut runs = vec![
            run("old", "hello", "completed", "2026-12-04T07:00"),
            run("goal", "the goal", "stopped", "2026-12-04T08:07"),
            run("on", TAKEN_BACK, "stopped", "2026-12-04T08:20"),
            run("end", TAKEN_BACK, "completed", "2026-12-04T08:40"),
            run("thanks", "thanks", "completed", "2026-12-04T09:30"),
        ];
        assert_eq!(went_on(&runs, "2026-12-04T08:06", "2026-12-04T08:19"), ["goal", "on", "end"]);
        // Another turn's.
        assert!(went_on(&runs, "2026-12-04T09:00", "2026-12-04T09:10").is_empty());
        runs[3].status = Some("running".into());
        assert!(went_on(&runs, "2026-12-04T08:06", "2026-12-04T08:19").is_empty(), "not before it ended");
        assert_eq!(one_turn(&runs, 4), ["thanks"]);
    }
}
