//! MC-161: the computer use documents read by the people they are for: one who opens them for the answer, one whose browser check was
//! refused and wants to know what to do, and one who will watch an agent use a page and must be able to see it and stop it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const DOCS: [&str; 2] = ["computer-use.md", "computer-use-research.md"];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).unwrap().to_path_buf()
}

fn doc(name: &str) -> String {
    std::fs::read_to_string(repo().join("docs").join(name)).unwrap()
}

/// The text under the document's `## heading`, the heading's own line left out.
fn section(name: &str, heading: &str) -> String {
    let text = doc(name);
    let part = text.split("\n## ").find(|part| part.lines().next() == Some(heading)).unwrap_or_else(|| panic!("{name}: no '{heading}'"));
    part.split_once('\n').map(|(_, rest)| rest.trim().to_string()).unwrap_or_default()
}

/// The cells of the rows of the table under the document's `## heading`.
fn rows(name: &str, heading: &str) -> Vec<Vec<String>> {
    let text = section(name, heading);
    let mut table = text.lines().filter(|line| line.starts_with('|'));
    let (_header, _rule) = (table.next(), table.next());
    table.map(|line| line.trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect()).collect()
}

/// The tasks in `text`, in its order.
fn tasks(text: &str) -> Vec<String> {
    let parts: Vec<&str> = text.split("MC-").collect();
    parts[1..].iter().map(|part| format!("MC-{}", part.chars().take_while(char::is_ascii_digit).collect::<String>())).collect()
}

/// The places the text's links lead to.
fn links(text: &str) -> Vec<String> {
    let parts: Vec<&str> = text.split("](").collect();
    parts[1..].iter().filter_map(|part| part.split_once(')')).map(|(place, _)| place.to_string()).collect()
}

/// A heading's anchor, as GitHub makes it.
fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

#[test]
fn each_document_opens_with_its_answer() {
    for name in DOCS {
        let text = doc(name);
        let first = text.lines().find_map(|line| line.strip_prefix("## ")).unwrap_or_default().to_string();
        assert_eq!(first, "한눈에", "{name} starts with '{first}'");
        let short = section(name, "한눈에");
        let points: Vec<&str> = short.lines().filter(|line| line.starts_with("- ")).collect();
        assert!((3..=6).contains(&points.len()), "{name}: {} points", points.len());
        assert!(points.iter().all(|point| point.chars().count() <= 200), "{name}: a point too long to take in at once");
        assert!(short.contains("사용자가-정할-것"), "{name}: what waits for the person is not linked at the top");
    }
    let bundle = section("computer-use.md", "할 일").lines().find(|line| line.starts_with("첫 묶음 추천")).map(tasks).unwrap();
    let said = section("computer-use.md", "한눈에").lines().find(|line| line.contains("첫 묶음")).map(tasks).unwrap_or_default();
    assert_eq!(said, bundle, "the top and the plan recommend the same");
}

#[test]
fn every_link_between_the_documents_leads_somewhere() {
    for name in DOCS {
        let found = links(&doc(name));
        for place in found.iter().filter(|place| !place.starts_with("https://")) {
            let (file, heading) = place.split_once('#').unwrap_or((place.as_str(), ""));
            let file = if file.is_empty() { name } else { file };
            let path = repo().join("docs").join(file);
            assert!(path.is_file(), "{name}: {place}");
            if file.ends_with(".png") {
                assert!(heading.is_empty() && std::fs::read(&path).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"), "{name}: {place}");
                continue;
            }
            let headings: BTreeSet<String> =
                doc(file).lines().filter(|line| line.starts_with('#')).map(|line| anchor(line.trim_start_matches('#').trim())).collect();
            assert!(heading.is_empty() || headings.contains(heading), "{name}: no heading for {place}");
        }
    }
}

/// Who is refused learns what to do about it, in the words the screen uses.
#[test]
fn a_refusal_says_what_to_do_in_the_screens_words() {
    let listed = rows("computer-use.md", "브라우저 점검을 쓸 수 없거나 덜 보는 때");
    for row in &listed {
        assert!(row.len() == 3 && !row[2].is_empty(), "{row:?} does not say what to do");
        assert!(!row[1].contains("거절") || row[2] != "—", "{} is refused and says nothing to do", row[0]);
    }
    let locale: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(repo().join("locales/ko.json")).unwrap()).unwrap();
    for (mode, key) in [
        ("acceptEdits", "permission.label.acceptEditsCodex"),
        ("manual", "permission.label.defaultCodex"),
        ("onRequest", "permission.label.onRequest"),
        ("fullAccess", "permission.label.fullAccess"),
    ] {
        let label = locale[key].as_str().unwrap_or_else(|| panic!("{key} is gone"));
        let row = listed.iter().find(|row| row[0].contains("Codex") && row[0].contains(mode)).unwrap_or_else(|| panic!("no row on {mode}"));
        assert!(row[0].contains(label), "{} does not name the mode as the screen does: {label}", row[0]);
    }
}

/// While an agent has hands, the person sees it, on the phone too, and every state has something they can do.
#[test]
fn the_person_sees_each_state_and_can_act_on_it() {
    let states = rows("computer-use.md", "사람에게 보일 것 (제안)");
    for name in ["꺼짐", "묻는 중", "다루는 중", "넘겨받음", "멈춤", "거절", "끝남"] {
        let row = states.iter().find(|row| row[0].starts_with(name)).unwrap_or_else(|| panic!("what is seen when '{name}' is not said"));
        assert!(row.len() == 5 && row.iter().all(|cell| !cell.is_empty() && cell != "—"), "{row:?}");
    }
    let of = |name: &str| states.iter().find(|row| row[0].starts_with(name)).unwrap().clone();
    assert!(of("다루는 중")[3].contains("멈추기"), "what an agent does can be stopped");
    assert!(of("묻는 중")[1].contains("휴대폰"), "a question reaches the phone");
    assert!(of("거절")[2].contains("이유") && of("멈춤")[2].contains("이유"), "why is said");
    let plan: BTreeSet<String> = rows("computer-use.md", "할 일").iter().map(|row| row[0].clone()).collect();
    for row in &states {
        let named = tasks(&row[4]);
        assert!(!named.is_empty() && named.iter().all(|task| plan.contains(task)), "{}: {}", row[0], row[4]);
    }
    // The card rule of this repository, the four languages, and not asking so often that nobody reads the question.
    let text = section("computer-use.md", "사람에게 보일 것 (제안)");
    for word in ["네 언어", "ui-cards.md", "묻는 횟수"] {
        assert!(text.contains(word), "{word}");
    }
    assert!(repo().join(".claude/rules/ui-cards.md").is_file());
}
