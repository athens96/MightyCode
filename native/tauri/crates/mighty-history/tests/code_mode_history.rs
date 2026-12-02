//! MC-198: a session Claude Code ran in its Code Mode is read from its record like any other session.
//!
//! The record holds what an ordinary one does not (MC-199, Claude Code 2.1.334): a `repl-mode` line per turn, one `REPL` call whose
//! input is the code Claude wrote, and after its result the calls that code made, each on a line marked `isVirtual` under a model
//! named `<synthetic>`. The two fixtures are such records, shortened: one whose code ran Bash and Read, one whose code started a
//! subagent. A pane that loads them shows what it shows of an ordinary session, and the list of sessions to continue names them alike.

mod common;

use common::*;
use mighty_core::graph::MightyGraphRun;
use mighty_history::Never;
use mighty_history::history::{self, SessionHistoryRequest};
use mighty_history::resumable::{self, ResumableSessionQuery};
use serde_json::Value;

const TOOLS: (&str, &str) = ("claude-code-mode-record.jsonl", "bbd103dc-ad9a-4eeb-9986-e5116246a307");
const SUBAGENT: (&str, &str) = ("claude-code-mode-agent-record.jsonl", "2c0ad9cb-dafe-4e04-b462-7b1768e2a1ac");

/// The fixture's lines, as written in `workspace`.
fn record(name: &str, workspace: &str) -> Vec<String> {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../contracts/fixtures").join(name);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    // The path goes inside the record's JSON strings: escaped, so a Windows path's backslashes stay a path.
    let quoted = serde_json::to_string(workspace).unwrap();
    let escaped = &quoted[1..quoted.len() - 1];
    text.lines().filter(|line| !line.trim().is_empty()).map(|line| line.replace("/work/sample", escaped)).collect()
}

fn blocks(line: &Value) -> Vec<&Value> {
    line.pointer("/message/content").and_then(Value::as_array).map(|blocks| blocks.iter().collect()).unwrap_or_default()
}

/// The same session as Claude Code writes it with Code Mode off: no `repl-mode` line, no `REPL` call or its result, and the calls
/// Claude's code made as calls of Claude's own.
fn ordinary(lines: &[String]) -> Vec<String> {
    let parsed: Vec<Value> = lines.iter().map(|line| serde_json::from_str(line).unwrap()).collect();
    let outer: Vec<&str> = parsed
        .iter()
        .flat_map(blocks)
        .filter(|block| block["type"] == "tool_use" && block["name"] == "REPL")
        .filter_map(|block| block["id"].as_str())
        .collect();
    assert!(!outer.is_empty(), "the fixture is a Code Mode record");
    parsed
        .iter()
        .filter(|line| line["type"] != "repl-mode")
        .filter(|line| {
            !blocks(line).iter().any(|block| {
                outer.contains(&block["id"].as_str().unwrap_or_default())
                    || outer.contains(&block["tool_use_id"].as_str().unwrap_or_default())
            })
        })
        .map(|line| {
            let mut line = line.clone();
            let fields = line.as_object_mut().unwrap();
            fields.remove("isVirtual");
            line.to_string()
        })
        .collect()
}

fn loaded(fixture: &Fixture, session: &str, lines: &[String]) -> Vec<MightyGraphRun> {
    fixture.claude_record(session, lines, None, None);
    let request = SessionHistoryRequest::new("claude", session, &fixture.workspace_text()).home(fixture.home());
    history::load(&request, &ko(), &Never).unwrap().runs
}

#[test]
fn a_code_mode_record_loads_as_its_request_and_answer() {
    let fixture = Fixture::new("code-mode-tools");
    let lines = record(TOOLS.0, &fixture.workspace_text());
    assert!(lines.iter().filter(|line| line.contains("\"isVirtual\":true")).count() >= 2, "the calls Claude's code made are in it");

    let runs = loaded(&fixture, TOOLS.1, &lines);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let run = &runs[0];
    assert!(run.input().starts_with("Count the lines of every .txt file"), "{:?}", run.input);
    assert_eq!(run.status.as_deref(), Some("completed"));
    let entries = run.root_entries.clone().unwrap_or_default();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].kind.as_deref(), Some("assistant"));
    assert!(entries[0].text.as_deref().unwrap_or_default().contains("6 lines in total"), "{entries:?}");
    assert!(run.agents.clone().unwrap_or_default().is_empty(), "{:?}", run.agents);
    // Neither the code Claude wrote nor the name of the tool that ran it is shown as if a person had to read it.
    let shown = format!("{run:?}");
    assert!(!shown.contains("REPL") && !shown.contains("repl_") && !shown.contains("<synthetic>"), "{shown}");

    // Loaded, it is what the same session reads as with Code Mode off (written over the record, in the same folder).
    let same = ordinary(&lines);
    assert!(same.len() < lines.len() && !same.iter().any(|line| line.contains("REPL") || line.contains("isVirtual")));
    assert_eq!(format!("{:?}", loaded(&fixture, TOOLS.1, &same)), format!("{runs:?}"));
}

/// The subagent Claude's code started (`tools.Agent(…)`) is on a virtual line of the record; the loaded run has it as its block, with
/// the title, kind and model an ordinary session's subagent has.
#[test]
fn a_subagent_claudes_code_started_is_a_block_of_the_loaded_run() {
    let fixture = Fixture::new("code-mode-agent");
    let lines = record(SUBAGENT.0, &fixture.workspace_text());
    let call = lines.iter().find(|line| line.contains("\"name\":\"Agent\"")).expect("the fixture has the subagent's call");
    assert!(call.contains("\"isVirtual\":true") && call.contains("toolu_cc_"), "{call}");

    let runs = loaded(&fixture, SUBAGENT.1, &lines);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let run = &runs[0];
    assert_eq!(run.status.as_deref(), Some("completed"));
    assert_eq!(run.final_output.as_deref(), Some("The subagent counted 2 lines in notes.txt."));
    let agents = run.agents.clone().unwrap_or_default();
    assert_eq!(agents.len(), 1, "{agents:?}");
    let agent = &agents[0];
    assert_eq!(agent.title.as_deref(), Some("Count lines in notes.txt"));
    assert_eq!(agent.status.as_deref(), Some("completed"));
    assert!(agent.input.as_deref().unwrap_or_default().starts_with("Read the file "), "{:?}", agent.input);
    let identity = agent.identity.clone().expect("who the subagent was");
    assert_eq!(identity.kind.as_deref(), Some("general-purpose"));
    assert_eq!(identity.resolved_model.as_deref(), Some("claude-opus-5-5"));
    assert!(!format!("{run:?}").contains("REPL"), "{run:?}");

    let same = ordinary(&lines);
    assert!(same.iter().any(|line| line.contains("\"name\":\"Agent\"")) && !same.iter().any(|line| line.contains("\"name\":\"REPL\"")));
    assert_eq!(format!("{:?}", loaded(&fixture, SUBAGENT.1, &same)), format!("{runs:?}"));
}

/// "창 추가" → "이어가기…": a Code Mode session is listed by its first request, with its one request counted once and the model
/// Claude answered with, also when the record ends on the calls Claude's code made (their lines name the model `<synthetic>`).
#[test]
fn the_list_of_sessions_to_continue_names_a_code_mode_session_like_any_other() {
    let now = plus_days(base(), 2.0);
    let listed = |name: &str, session: &str, lines: &[String]| {
        let fixture = Fixture::new(name);
        let quoted = serde_json::to_string(&fixture.workspace_text()).unwrap();
        let lines: Vec<String> = lines.iter().map(|line| line.replace("/work/sample", &quoted[1..quoted.len() - 1])).collect();
        fixture.claude_record(session, &lines, None, Some(plus_hours(now, -1.0)));
        let mut query = ResumableSessionQuery::new(&fixture.workspace_text());
        query.home = fixture.home();
        query.now = now;
        let found = resumable::listing_of(&query, "claude", &Never);
        assert_eq!((found.items.len(), found.hidden), (1, 0), "{found:?}");
        found.items[0].clone()
    };

    for (name, session, title) in [(TOOLS.0, TOOLS.1, "Count the lines of every .txt file"), (SUBAGENT.0, SUBAGENT.1, "Start one subagent")]
    {
        let lines = record(name, "/work/sample");
        let whole = listed("code-mode-listed", session, &lines);
        assert_eq!(whole.session_id, session);
        assert!(whole.title.as_deref().unwrap_or_default().starts_with(title), "{:?}", whole.title);
        assert_eq!(whole.requests, Some(1), "{name}: the calls Claude's code made are no requests");
        assert_eq!(whole.model.as_deref(), Some("claude-opus-5-5"), "{name}");
        assert!(!whole.automated, "{name}");

        // Stopped before Claude answered: the record's last lines are the virtual ones.
        let last = lines.iter().rposition(|line| line.contains("\"isVirtual\":true")).unwrap();
        assert!(lines[last - 1].contains("<synthetic>"), "{name}: {}", lines[last - 1]);
        let stopped = listed("code-mode-listed-stopped", session, &lines[..=last]);
        assert_eq!(stopped.model.as_deref(), Some("claude-opus-5-5"), "{name}");
        assert_eq!(stopped.requests, Some(1), "{name}");
    }
}
