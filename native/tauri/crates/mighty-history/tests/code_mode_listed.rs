//! MC-211: "창 추가" → "이어가기…" says which of a folder's Claude sessions ran in Claude Code's Code Mode, since the pane that
//! continues one runs with Code Mode on (MC-196) and every other pane does not.
//!
//! The records are the two Code Mode fixtures (Claude Code 2.1.334, shortened): a session's `repl-mode` line is written again each
//! turn, and the newest one stands.

mod common;

use common::*;
use mighty_core::time::DateTimeOffset;
use mighty_history::resumable::{self, ResumableSession, ResumableSessionQuery};
use mighty_history::{Never, ResumableSessionListing};
use mighty_run::code_mode;
use serde_json::Value;

const TOOLS: (&str, &str) = ("claude-code-mode-record.jsonl", "bbd103dc-ad9a-4eeb-9986-e5116246a307");
const SUBAGENT: (&str, &str) = ("claude-code-mode-agent-record.jsonl", "2c0ad9cb-dafe-4e04-b462-7b1768e2a1ac");
/// A session of the same folder that Claude Code ran with Code Mode off.
const PLAIN: &str = "0817e5e9-3c0b-4a51-9d0e-6f7a1b2c3d4e";

fn now() -> DateTimeOffset {
    plus_days(base(), 2.0)
}

/// The fixture's lines, as written in `workspace`.
fn record(name: &str, workspace: &str) -> Vec<String> {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../contracts/fixtures").join(name);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    // The path goes inside the record's JSON strings: escaped, so a Windows path's backslashes stay a path.
    let quoted = serde_json::to_string(workspace).unwrap();
    let escaped = &quoted[1..quoted.len() - 1];
    text.lines().filter(|line| !line.trim().is_empty()).map(|line| line.replace("/work/sample", escaped)).collect()
}

fn query(fixture: &Fixture) -> ResumableSessionQuery {
    let mut query = ResumableSessionQuery::new(&fixture.workspace_text());
    query.home = fixture.home();
    query.now = now();
    query
}

fn row<'a>(listing: &'a ResumableSessionListing, session: &str) -> &'a ResumableSession {
    listing.items.iter().find(|item| item.session_id == session).unwrap_or_else(|| panic!("{session} is listed: {listing:?}"))
}

/// A folder with the two Code Mode sessions and an ordinary one, each last written an hour, two and three hours ago.
fn folder(name: &str) -> Fixture {
    let fixture = Fixture::new(name);
    let cwd = fixture.workspace_text();
    fixture.claude_record(TOOLS.1, &record(TOOLS.0, &cwd), None, Some(plus_hours(now(), -1.0)));
    fixture.claude_record(SUBAGENT.1, &record(SUBAGENT.0, &cwd), None, Some(plus_hours(now(), -2.0)));
    let plain = [claude_user("add a login page", base(), "u1", &cwd, Value::Null), claude_answer("done", plus_seconds(base(), 3.0), "a1")];
    fixture.claude_record(PLAIN, &plain, None, Some(plus_hours(now(), -3.0)));
    fixture
}

#[test]
fn a_line_of_a_record_says_whether_the_session_ran_in_code_mode() {
    let line = |text: &str| code_mode::record_line(text.as_bytes());
    assert_eq!(line(r#"{"type":"repl-mode","replMode":true,"sessionId":"bbd103dc-ad9a-4eeb-9986-e5116246a307"}"#), Some(true));
    assert_eq!(line(r#"{"type":"repl-mode","replMode":false,"sessionId":"bbd103dc-ad9a-4eeb-9986-e5116246a307"}"#), Some(false));
    assert_eq!(line(r#"{"type":"repl-mode","sessionId":"bbd103dc-ad9a-4eeb-9986-e5116246a307"}"#), Some(false));
    // What a person said about it is no such line, nor is a line cut short, nor any other line of a record.
    assert_eq!(line(r#"{"type":"user","message":{"role":"user","content":"is \"repl-mode\" replMode true here?"}}"#), None);
    assert_eq!(line(r#"{"type":"repl-mode","replMode":tr"#), None);
    assert_eq!(line(r#"{"type":"permission-mode","permissionMode":"auto"}"#), None);
    assert_eq!(line(""), None);
    // Every line of the fixtures that says so is one Claude Code wrote as the app's far side looks for it (MC-205).
    for name in [TOOLS.0, SUBAGENT.0] {
        let lines = record(name, "/work/sample");
        let said: Vec<&String> = lines.iter().filter(|line| code_mode::record_line(line.as_bytes()) == Some(true)).collect();
        assert!(said.len() >= 2 && said.iter().all(|line| line.contains(code_mode::RECORD_LINE)), "{name}: {said:?}");
    }
}

#[test]
fn the_list_marks_the_sessions_that_ran_in_code_mode() {
    let fixture = folder("code-mode-listed");
    let listing = resumable::listing_of(&query(&fixture), "claude", &Never);
    assert_eq!(listing.items.iter().map(|item| item.session_id.as_str()).collect::<Vec<_>>(), [TOOLS.1, SUBAGENT.1, PLAIN]);
    assert_eq!(listing.code_mode, [TOOLS.1.to_string(), SUBAGENT.1.to_string()].into_iter().collect());
    assert!(listing.ran_in_code_mode(row(&listing, TOOLS.1)) && listing.ran_in_code_mode(row(&listing, SUBAGENT.1)));
    assert!(!listing.ran_in_code_mode(row(&listing, PLAIN)));

    // The row's second line: when, how many requests, which model, and for a Code Mode session that it was one.
    let model = mighty_core::model_label::text("claude-opus-5-5", None, None);
    assert_eq!(resumable::details_in(&listing, row(&listing, TOOLS.1), now(), &ko()), format!("1시간 전 · 요청 1개 · {model} · 코드 모드"));
    assert_eq!(
        resumable::details_in(&listing, row(&listing, SUBAGENT.1), now(), &ko()),
        format!("2시간 전 · 요청 1개 · {model} · 코드 모드")
    );
    let plain = resumable::details_in(&listing, row(&listing, PLAIN), now(), &ko());
    assert!(plain.starts_with("3시간 전 · 요청 1개 · ") && !plain.contains("코드 모드"), "{plain}");
    assert_eq!(plain, resumable::details(row(&listing, PLAIN), now(), &ko()));
    // What `details` alone says of a row is as it was.
    assert_eq!(resumable::details(row(&listing, TOOLS.1), now(), &ko()), format!("1시간 전 · 요청 1개 · {model}"));
    // The words in each language.
    for (language, words) in [("en", "Code Mode"), ("zh", "代码模式"), ("ja", "コードモード")] {
        let said = resumable::details_in(&listing, row(&listing, TOOLS.1), now(), &mighty_core::locale::Locale::new(language));
        assert!(said.ends_with(&format!(" · {words}")), "{language}: {said}");
    }

    // Every agent's sessions together keep the marks, and a session of another agent's with the same id has none.
    let all = resumable::listing(&query(&fixture), &Never);
    assert_eq!(all.code_mode, listing.code_mode);
    let other = ResumableSession { provider: "codex".into(), ..row(&all, TOOLS.1).clone() };
    assert!(all.ran_in_code_mode(row(&all, TOOLS.1)) && !all.ran_in_code_mode(&other));

    // "창 추가" only asks whether there is a session to continue: the records' ends are not read, so nothing is marked.
    let head_only = resumable::listing_of(&ResumableSessionQuery { head_only: true, ..query(&fixture) }, "claude", &Never);
    assert_eq!(head_only.items.len(), 3);
    assert!(head_only.code_mode.is_empty());
}

/// The newest `repl-mode` line stands, wherever in a long record's last lines it is.
#[test]
fn the_newest_line_of_the_record_decides() {
    let fixture = Fixture::new("code-mode-listed-newest");
    let cwd = fixture.workspace_text();
    let session = |n: u32| format!("{n:08x}-1111-4222-8333-444455556666");
    let said = |id: &str, on: bool| format!(r#"{{"type":"repl-mode","replMode":{on},"sessionId":"{id}"}}"#);
    let turn = |n: usize| {
        [
            claude_user(&format!("request {n}"), plus_seconds(base(), n as f64), &format!("u{n}"), &cwd, Value::Null),
            claude_answer(&"answer ".repeat(4_000), plus_seconds(base(), n as f64 + 0.5), &format!("a{n}")),
        ]
    };
    // 1: Code Mode from the start and still, with more behind its last such line than the first look at the record's end reads.
    let mut long = vec![said(&session(1), true)];
    for n in 0..40 {
        long.extend(turn(n));
    }
    long.push(said(&session(1), true));
    long.extend((0..3).flat_map(|n| turn(100 + n)));
    assert!(long[long.len() - 6..].iter().map(String::len).sum::<usize>() > 64 * 1024, "past the first look");
    fixture.claude_record(&session(1), &long, None, Some(plus_hours(now(), -1.0)));
    // 2: its first lines say Code Mode and its newest says not.
    let mut turned = vec![said(&session(2), true)];
    turned.extend(turn(0));
    turned.push(said(&session(2), false));
    turned.extend(turn(1));
    fixture.claude_record(&session(2), &turned, None, Some(plus_hours(now(), -2.0)));
    // 3: the other way round.
    let mut later = vec![said(&session(3), false)];
    later.extend(turn(0));
    later.push(said(&session(3), true));
    later.extend(turn(1));
    fixture.claude_record(&session(3), &later, None, Some(plus_hours(now(), -3.0)));

    let listing = resumable::listing_of(&query(&fixture), "claude", &Never);
    assert_eq!(listing.items.len(), 3, "{listing:?}");
    assert_eq!(listing.code_mode, [session(1), session(3)].into_iter().collect());
    // The run that continues a session reads the record the same way (MC-196).
    for item in &listing.items {
        assert_eq!(code_mode::ran_in_code_mode(&item.path), listing.ran_in_code_mode(item), "{}", item.session_id);
    }
}
