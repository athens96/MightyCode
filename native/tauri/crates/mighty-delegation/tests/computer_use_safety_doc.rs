//! MC-161: the computer use plan (`docs/computer-use.md`) and research (`docs/computer-use-research.md`) read for safety: no work that
//! gives an agent hands comes before the safety layer, the ways around that layer which the code has today are written down, and a tool
//! is recommended only with the settings that make its defaults safe.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The safety layer: allow lists, approvals, stopping, the record.
const SAFETY: &str = "MC-166";

/// The browser the app starts is driven over a pipe, not a DevTools port: taken out of the safety layer on 2026-12-04 (MC-240) so that
/// it is done first, with the work that only looks.
const PIPE: &str = "MC-241";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).unwrap().to_path_buf()
}

fn doc(name: &str) -> String {
    std::fs::read_to_string(repo().join("docs").join(name)).unwrap()
}

fn code(path: &str) -> String {
    std::fs::read_to_string(repo().join("native/tauri").join(path)).unwrap()
}

/// The text under the document's `## heading`.
fn section(name: &str, heading: &str) -> String {
    let text = doc(name);
    text.split("\n## ").find(|part| part.lines().next() == Some(heading)).unwrap_or_else(|| panic!("{name}: no '{heading}'")).to_string()
}

/// The cells of the rows of the table under the document's `## heading`.
fn rows(name: &str, heading: &str) -> Vec<Vec<String>> {
    let text = section(name, heading);
    let mut table = text.lines().filter(|line| line.starts_with('|'));
    let (_header, _rule) = (table.next(), table.next());
    table.map(|line| line.trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect()).collect()
}

/// The row whose first cell holds `what`.
fn row(name: &str, heading: &str, what: &str) -> Vec<String> {
    rows(name, heading).into_iter().find(|row| row[0].contains(what)).unwrap_or_else(|| panic!("{name}, '{heading}': no row on '{what}'"))
}

/// The tasks in `text`, in its order.
fn tasks(text: &str) -> Vec<String> {
    let parts: Vec<&str> = text.split("MC-").collect();
    parts[1..].iter().map(|part| format!("MC-{}", part.chars().take_while(char::is_ascii_digit).collect::<String>())).collect()
}

#[test]
fn no_hands_come_before_the_safety_layer() {
    let plan = rows("computer-use.md", "할 일");
    let after: BTreeMap<String, Vec<String>> = plan.iter().map(|row| (row[0].clone(), tasks(&row[3]))).collect();
    // Pressing and typing, outside pages with a sign-in, handing a page over, the screen, replaying what was shown.
    for hands in ["MC-165", "MC-167", "MC-168", "MC-170", "MC-174"] {
        let (mut todo, mut waits_for) = (vec![hands.to_string()], BTreeSet::new());
        while let Some(task) = todo.pop() {
            for before in after.get(&task).unwrap_or_else(|| panic!("{task} is not in the plan")) {
                if waits_for.insert(before.clone()) {
                    todo.push(before.clone());
                }
            }
        }
        assert!(waits_for.contains(SAFETY), "{hands} gives an agent hands and does not wait for {SAFETY}: {waits_for:?}");
    }
}

/// The bundle recommended first can be worked in its own order: nothing in it waits for work that is later in it or left out.
#[test]
fn the_first_bundle_is_in_the_order_the_plan_asks_for() {
    let after: BTreeMap<String, Vec<String>> =
        rows("computer-use.md", "할 일").iter().map(|row| (row[0].clone(), tasks(&row[3]))).collect();
    let bundles = [
        section("computer-use.md", "할 일").lines().find(|line| line.starts_with("첫 묶음 추천")).unwrap().to_string(),
        section("computer-use-research.md", "사용자가 정할 것").lines().find(|line| line.contains("첫 묶음")).unwrap().to_string(),
    ];
    assert_eq!(tasks(&bundles[0]), tasks(&bundles[1]), "the two documents recommend the same bundle");
    let bundle = tasks(&bundles[0]);
    assert!(!bundle.is_empty());
    for (at, task) in bundle.iter().enumerate() {
        for before in &after[task] {
            assert!(bundle[..at].contains(before), "{task} waits for {before}, which is not before it in the bundle {bundle:?}");
        }
    }
}

/// While the browser the app starts opens a DevTools port, any program of the same user (an agent's shell command too) can drive it past
/// every approval: that is a gap and a risk with a task of its own, which the work that gives an agent hands on a page waits for.
#[test]
fn the_way_around_the_tools_is_a_gap_while_the_code_has_it() {
    let open = code("src-tauri/src/verify/browser.rs").contains("--remote-debugging-port=");
    let gap = row("computer-use.md", "빈 곳", "DevTools 포트");
    assert_eq!(gap[1], if open { "있음" } else { "없음" }, "the document and the browser's arguments differ");
    if open {
        assert_eq!(gap[3], PIPE);
        let risk = row("computer-use-research.md", "위험", "DevTools 포트");
        assert!(tasks(&risk[2]).contains(&PIPE.to_string()), "{risk:?}");
        assert!(risk[2].contains("pipe"), "the risk says what replaces the port: {risk:?}");
        // Hands on a page, and a browser that holds a sign-in, come after the port is closed.
        let plan = rows("computer-use.md", "할 일");
        for hands in ["MC-165", "MC-167"] {
            let waits = plan.iter().find(|row| row[0] == hands).map(|row| tasks(&row[3])).unwrap_or_default();
            assert!(waits.contains(&PIPE.to_string()), "{hands} does not wait for {PIPE}: {waits:?}");
        }
    }
}

/// Every pane's screenshots lie in one folder whose path the tool's answer gives: the document says so, and does not say that only a
/// file's name goes out.
#[test]
fn the_shared_screenshot_folder_is_a_gap_while_the_code_has_it() {
    let given = code("src-tauri/src/verify/mod.rs").contains("\"screenshotFolder\"");
    let gap = row("computer-use.md", "빈 곳", "스크린샷 폴더");
    assert_eq!(gap[1], if given { "있음" } else { "없음" }, "the document and the tool's answer differ");
    if given {
        let tool = row("computer-use.md", "에이전트가 쓰는 웹·화면 도구", "mighty_browser_check");
        assert!(tool[3].contains("폴더") && !tool[3].contains("이름만"), "the answer gives the folder too: {}", tool[3]);
        assert!(!tasks(&row("computer-use-research.md", "위험", "스크린샷")[2]).is_empty());
    }
}

/// A tool that is recommended says the version is pinned, and each weakness its row names has a setting or a warning beside it.
#[test]
fn a_recommended_tool_says_its_safe_settings() {
    let mut recommended = 0;
    for heading in ["스킬·MCP·CLI: 브라우저", "스킬·MCP·CLI: 데스크톱", "스킬·MCP·CLI: 우리 앱과 휴대폰"] {
        for row in rows("computer-use-research.md", heading) {
            let (tool, careful, decision) = (&row[0], &row[5], &row[6]);
            if !decision.contains("MC-172") {
                continue;
            }
            recommended += 1;
            assert!(decision.contains("버전 고정"), "{tool} is recommended without a pinned version: {decision}");
            for (weakness, answer) in
                [("통계", "통계 끔"), ("원격 측정", "원격 측정 끔"), ("허용 목록", "허용 목록"), ("실제 커서", "경고"), ("직접 켜야", "켠")]
            {
                assert!(!careful.contains(weakness) || decision.contains(answer), "{tool}: '{weakness}' has no answer in '{decision}'");
            }
        }
    }
    assert!(recommended >= 3, "the recommended tools are found ({recommended})");
}
