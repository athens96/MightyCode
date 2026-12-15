//! MC-161: `docs/computer-use.md` says what the app's agents can see and do on a screen today and what is planned. These checks hold its
//! tables against the code, so the document is corrected together with the feature that makes one of them untrue.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mighty_delegation::agent_io::tools::ALL;
use mighty_delegation::verify::{BrowserScope, allowed_browser_url};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).unwrap().to_path_buf()
}

/// The cells of the table's rows under the `## heading`, without its header and its rule.
fn rows(heading: &str) -> Vec<Vec<String>> {
    let doc = std::fs::read_to_string(repo().join("docs/computer-use.md")).unwrap();
    let section = doc.split("\n## ").find(|part| part.lines().next() == Some(heading)).unwrap_or_default();
    let mut table = section.lines().filter(|line| line.starts_with('|'));
    let (_header, _rule) = (table.next(), table.next());
    let rows: Vec<Vec<String>> =
        table.map(|line| line.trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect()).collect();
    assert!(!rows.is_empty(), "the table under '{heading}' is gone");
    rows
}

/// The texts between backticks.
fn quoted(cell: &str) -> Vec<&str> {
    cell.split('`').enumerate().filter(|(at, _)| at % 2 == 1).map(|(_, text)| text).collect()
}

/// The text of the file, or of every Rust file under the folder.
fn source(path: &Path) -> String {
    if path.is_file() {
        return std::fs::read_to_string(path).unwrap();
    }
    let mut out = String::new();
    for entry in std::fs::read_dir(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())) {
        let entry = entry.unwrap().path();
        if entry.is_dir() || entry.extension().is_some_and(|e| e == "rs") {
            out.push_str(&source(&entry));
        }
    }
    out
}

#[test]
fn the_tools_listed_are_the_ones_the_agents_get() {
    let listed: BTreeSet<String> = rows("에이전트가 쓰는 웹·화면 도구").iter().map(|row| quoted(&row[0])[0].to_string()).collect();
    let words = ["url", "browser", "web", "screen", "desktop", "computer", "window"];
    let real: BTreeSet<String> =
        ALL.iter().map(|tool| tool.name).filter(|name| words.iter().any(|word| name.contains(word))).map(str::to_string).collect();
    assert_eq!(listed, real, "docs/computer-use.md lists the tools that reach the web or a screen");
}

#[test]
fn each_gap_is_as_the_code_has_it() {
    for row in rows("빈 곳") {
        let [what, state, place, task] = row.as_slice() else { panic!("{row:?}") };
        let names = quoted(place);
        let [path, text] = names.as_slice() else { panic!("{what}: a path and a text to find, not {place}") };
        let found = source(&repo().join(path)).contains(text);
        let expected = match state.as_str() {
            "있음" => true,
            "없음" => false,
            other => panic!("{what}: '{other}' is neither 있음 nor 없음"),
        };
        assert_eq!(found, expected, "{what}: the document says {state}; looked for {text} in {path}");
        assert!(task.starts_with("MC-"), "{what}: {task}");
    }
}

#[test]
fn the_addresses_are_allowed_and_refused_as_written() {
    let scope = BrowserScope { block: Some((4100, 10)), detected: Some("http://localhost:5173".into()) };
    let mut seen = BTreeSet::new();
    for row in rows("브라우저 점검의 처음 주소") {
        let url = quoted(&row[0])[0].to_string();
        let allowed = allowed_browser_url(&url, &scope).is_ok();
        assert_eq!(if allowed { "허용" } else { "거절" }, row[1], "{url}");
        seen.insert(allowed);
    }
    assert_eq!(seen.len(), 2, "the table shows both an allowed and a refused address");
}

/// Every planned piece of work has its own task, a size, and waits only for tasks listed above it (so no two wait for each other).
#[test]
fn the_plan_can_be_worked_through_from_the_top() {
    let mut above = BTreeSet::new();
    for row in rows("할 일") {
        let [task, what, size, after] = row.as_slice() else { panic!("{row:?}") };
        let number = task.strip_prefix("MC-").unwrap_or_default();
        assert!(!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()), "'{task}' is no task");
        assert!(!what.is_empty(), "{task} says what it is");
        assert!(!size.is_empty() && size.split('–').all(|s| matches!(s, "S" | "M" | "L")), "{task}: size {size}");
        if after != "—" {
            for before in after.split(", ") {
                assert!(above.contains(before), "{task} waits for {before}, which is not listed above it");
            }
        }
        assert!(above.insert(task.clone()), "{task} is listed twice");
    }
    for row in rows("빈 곳") {
        if row[1] == "없음" {
            assert!(above.contains(&row[3]), "the gap '{}' names {}, which the plan does not list", row[0], row[3]);
        }
    }
}
