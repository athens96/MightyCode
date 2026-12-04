//! MC-161: `docs/computer-use-research.md` holds what other AI apps' computer use does, the skills, MCP servers and CLIs there are, and the
//! record of the tasks and the wiki page made from them. These checks keep each claim beside a source and the record in step with the
//! plan in `docs/computer-use.md`. Whether the tracker still says the same is not checked here: no test goes on the network.

use std::collections::BTreeSet;
use std::path::Path;

fn doc(name: &str) -> String {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).unwrap();
    std::fs::read_to_string(repo.join("docs").join(name)).unwrap()
}

/// The cells of the first table under the document's `## heading`, without its header and its rule.
fn rows(name: &str, heading: &str) -> Vec<Vec<String>> {
    let text = doc(name);
    let section = text.split("\n## ").find(|part| part.lines().next() == Some(heading)).unwrap_or_default();
    let mut table = section.lines().filter(|line| line.starts_with('|'));
    let (header, _rule) = (table.next(), table.next());
    let columns = header.unwrap_or_default().trim_matches('|').split('|').count();
    let rows: Vec<Vec<String>> =
        table.map(|line| line.trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect()).collect();
    assert!(!rows.is_empty(), "{name}: the table under '{heading}' is gone");
    for row in &rows {
        assert!(row.len() == columns && row.iter().all(|cell| !cell.is_empty()), "{name}, '{heading}': a cell is missing in {row:?}");
    }
    rows
}

fn research(heading: &str) -> Vec<Vec<String>> {
    rows("computer-use-research.md", heading)
}

/// The tasks named in `text`.
fn tasks(text: &str) -> BTreeSet<String> {
    let number = |part: &str| part.chars().take_while(char::is_ascii_digit).collect::<String>();
    let parts: Vec<&str> = text.split("MC-").collect();
    parts[1..].iter().map(|part| number(part)).filter(|n| !n.is_empty()).map(|n| format!("MC-{n}")).collect()
}

/// The tasks the plan lists.
fn planned() -> BTreeSet<String> {
    rows("computer-use.md", "할 일").iter().map(|row| row[0].clone()).collect()
}

fn is_id(cell: &str) -> bool {
    let id = cell.trim_matches('`');
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[test]
fn each_app_says_what_it_does_where_it_stands_with_us_and_its_source() {
    let apps = research("다른 AI 앱");
    for name in ["Claude Code CLI", "Claude 데스크톱", "Codex", "Cursor", "Antigravity", "VS Code", "Copilot Studio", "Gemini"] {
        assert!(apps.iter().any(|row| row[0].starts_with(name)), "{name} is not in the comparison");
    }
    for row in &apps {
        let sources: Vec<&str> = row[5].split(' ').collect();
        assert!(sources.iter().all(|url| url.starts_with("https://")), "{}: {sources:?}", row[0]);
    }
}

#[test]
fn each_tool_has_its_shape_its_licence_its_link_and_our_decision() {
    let mut seen = BTreeSet::new();
    for heading in ["스킬·MCP·CLI: 브라우저", "스킬·MCP·CLI: 데스크톱", "스킬·MCP·CLI: 우리 앱과 휴대폰"] {
        for row in research(heading) {
            let [tool, shape, licence, stars, ..] = row.as_slice() else { panic!("{row:?}") };
            assert!(tool.starts_with('[') && tool.contains("](https://"), "{tool} has no link");
            assert!(shape.split('·').all(|s| matches!(s, "MCP" | "CLI" | "스킬" | "라이브러리")), "{tool}: {shape}");
            assert!(matches!(licence.as_str(), "MIT" | "Apache-2.0" | "읽지 않음"), "{tool}: {licence}");
            assert!(stars == "—" || stars.replace(',', "").parse::<u32>().is_ok(), "{tool}: {stars} stars");
            assert!(seen.insert(tool.clone()), "{tool} is compared twice");
        }
    }
    let all = seen.iter().cloned().collect::<String>();
    for tool in
        ["Playwright", "Chrome DevTools MCP", "agent-browser", "cua-driver", "Peekaboo", "Windows-MCP", "mobile-mcp", "webapp-testing"]
    {
        assert!(all.contains(tool), "{tool} is not compared");
    }
}

/// What the research concludes is the plan: no conclusion without a task, no task the research does not lead to.
#[test]
fn the_conclusions_and_the_plan_name_the_same_tasks() {
    let text = doc("computer-use-research.md");
    let section = text.split("\n## ").find(|part| part.starts_with("그래서 우리가 할 것")).unwrap();
    let mut concluded = tasks(section);
    concluded.insert("MC-163".into()); // the open questions, which the list of what could not be confirmed leads to
    assert_eq!(concluded, planned());
    let open = text.split("\n## ").find(|part| part.starts_with("확인하지 못한 것")).unwrap();
    assert!(tasks(open).contains("MC-163"));
    for row in research("위험") {
        assert!(row[1].contains("https://"), "'{}' has no source", row[0]);
        assert!(!tasks(&row[2]).is_empty() && tasks(&row[2]).is_subset(&planned()), "'{}' is answered by {}", row[0], row[2]);
    }
}

#[test]
fn the_record_names_every_task_and_the_wiki_page() {
    let record = research("일감 기록");
    let mut expected = planned();
    // The research, the bundle, and the second look of 2026-12-04 that changed the order.
    expected.extend(["MC-161".to_string(), "MC-162".to_string(), "MC-240".to_string()]);
    assert_eq!(record.iter().map(|row| row[0].clone()).collect::<BTreeSet<_>>(), expected);
    assert_eq!(record.len(), expected.len(), "a task is recorded twice");
    let ids: BTreeSet<&String> = record.iter().map(|row| &row[2]).collect();
    assert!(ids.len() == record.len() && ids.iter().all(|id| is_id(id)), "each task has its own id: {ids:?}");
    for row in &record {
        assert!(matches!(row[3].as_str(), "low" | "medium" | "high" | "urgent"), "{}: {}", row[0], row[3]);
        assert!(matches!(row[5].as_str(), "backlog" | "todo" | "in_progress" | "review" | "qa" | "done"), "{}: {}", row[0], row[5]);
    }
    let wiki = research("위키 기록");
    assert!(wiki.iter().any(|row| row[0] == "컴퓨터 유즈 조사와 할 일 (2026-12)" && is_id(&row[1]) && is_id(&row[2])), "{wiki:?}");
}
