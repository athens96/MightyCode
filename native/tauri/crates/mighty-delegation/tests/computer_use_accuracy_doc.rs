//! MC-161: what `docs/computer-use.md` and `docs/computer-use-research.md` left out or said too broadly: when the browser check cannot be
//! used or sees less, the addresses at the rule's edges, and what the research really read.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mighty_delegation::agent_io::binding::CODEX_APPROVED_IN_ACCEPT_EDITS;
use mighty_delegation::agent_io::tools::{BROWSER_CHECK, BROWSER_CHECK_PATHS, validate};
use mighty_delegation::verify::{BrowserScope, allowed_browser_url};
use serde_json::json;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).unwrap().to_path_buf()
}

fn doc(name: &str) -> String {
    std::fs::read_to_string(repo().join("docs").join(name)).unwrap()
}

fn code(path: &str) -> String {
    std::fs::read_to_string(repo().join("native/tauri").join(path)).unwrap()
}

/// The cells of the rows of the table under the document's `## heading`.
fn rows(name: &str, heading: &str) -> Vec<Vec<String>> {
    let text = doc(name);
    let section = text.split("\n## ").find(|part| part.lines().next() == Some(heading)).unwrap_or_else(|| panic!("{name}: no '{heading}'"));
    let mut table = section.lines().filter(|line| line.starts_with('|'));
    let (_header, _rule) = (table.next(), table.next());
    table.map(|line| line.trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect()).collect()
}

/// The row whose first cell holds `what`.
fn row(name: &str, heading: &str, what: &str) -> Vec<String> {
    rows(name, heading).into_iter().find(|row| row[0].contains(what)).unwrap_or_else(|| panic!("{name}, '{heading}': no row on '{what}'"))
}

const LIMITS: &str = "브라우저 점검을 쓸 수 없거나 덜 보는 때";

#[test]
fn the_codex_modes_that_refuse_the_check_are_written() {
    // A Codex run that cannot ask is given no approval ahead for the check in acceptEdits (nor for anything in manual).
    let approved = CODEX_APPROVED_IN_ACCEPT_EDITS.contains(&BROWSER_CHECK);
    let listed = rows("computer-use.md", LIMITS);
    let refused = |mode: &str| listed.iter().any(|row| row[0].contains("Codex") && row[0].contains(mode) && row[1].contains("거절"));
    assert_eq!(refused("acceptEdits"), !approved, "acceptEdits");
    assert!(refused("manual"), "manual approves nothing ahead");
}

#[test]
fn the_places_and_states_without_the_check_are_written() {
    let tool = code("src-tauri/src/verify/mod.rs");
    // The app's own refusals, each with its row.
    for (reason, what) in [("verify.tool.localOnly", "SSH"), ("verify.tool.localOnly", "원격"), ("verify.tool.noAddress", "주소가 없음")]
    {
        assert!(tool.contains(reason), "{reason} is gone from the tool: correct the document and this check");
        assert!(row("computer-use.md", LIMITS, what)[1].contains("거절"), "{what}");
    }
    assert!(code("src-tauri/src/verify/browser.rs").contains("BrowserReport::unavailable"));
    assert!(row("computer-use.md", LIMITS, "브라우저가 설치되지 않음")[1].contains("`available: false`"));
    // A picture the page did not give is left out of the answer, not an error.
    assert!(row("computer-use.md", LIMITS, "스크린샷을 찍지 못함")[1].contains("빠짐"));
}

#[test]
fn the_limit_of_paths_is_the_tools() {
    let said = row("computer-use.md", LIMITS, "경로");
    assert!(said[0].contains(&format!("{BROWSER_CHECK_PATHS}개")) && said[1].contains("거절"), "{said:?}");
    let paths = |count: usize| (0..count).map(|n| format!("/{n}")).collect::<Vec<_>>();
    assert!(validate(BROWSER_CHECK, &json!({ "paths": paths(BROWSER_CHECK_PATHS) })).is_ok());
    assert!(validate(BROWSER_CHECK, &json!({ "paths": paths(BROWSER_CHECK_PATHS + 1) })).is_err());
}

/// The preview holds its top frame on the pane's ports; a frame inside the page may go anywhere. The document must not say more.
#[test]
fn the_previews_stop_is_said_of_the_top_frame_only() {
    let top_only = code("src-tauri/src/preview/session.rs").contains("!top_frame ||");
    let said = row("computer-use.md", "빈 곳", "라이브 프리뷰의 이동 차단");
    assert_eq!(said[0].contains("맨 위 프레임만"), top_only, "{}", said[0]);
}

#[test]
fn the_addresses_at_the_rules_edges_are_shown() {
    let scope = BrowserScope { block: Some((4100, 10)), detected: Some("http://localhost:5173".into()) };
    let shown: BTreeSet<String> =
        rows("computer-use.md", "브라우저 점검의 처음 주소").iter().map(|row| row[0].trim_matches('`').to_string()).collect();
    for (url, allowed) in [
        ("http://[::1]:4100/", true),
        ("HTTP://LOCALHOST:4100/", true),
        ("https://localhost:4100/", true),
        ("http://2130706433:4100/", true), // 127.0.0.1 as one number: the same address once parsed
        ("http://localhost:4099/", false),
        ("http://localhost/", false),
        ("http://localhost.:4100/", false),
        ("http://0.0.0.0:4100/", false),
        ("http://localhost:65536/", false),
        ("localhost:4100", false),
    ] {
        assert_eq!(allowed_browser_url(url, &scope).is_ok(), allowed, "{url}");
        assert!(shown.contains(url), "{url} is not among the addresses shown");
    }
}

/// A pane with no ports of its own and nothing running has no address it may open, and the document says so.
#[test]
fn a_pane_without_ports_opens_nothing() {
    let none = BrowserScope { block: None, detected: None };
    let empty = BrowserScope { block: Some((4100, 0)), detected: Some("not an address".into()) };
    for url in ["http://localhost:4100/", "http://localhost:5173/", "http://127.0.0.1/"] {
        assert!(allowed_browser_url(url, &none).is_err() && allowed_browser_url(url, &empty).is_err(), "{url}");
    }
    assert!(row("computer-use.md", LIMITS, "포트 범위도 실행 액션도 없음")[1].contains("거절"));
}

#[test]
fn the_research_links_and_claims_are_what_was_read() {
    let text = doc("computer-use-research.md");
    // Renamed since: GitHub answers for them under another name (read on 2026-12-01).
    for old in ["iFurySt/open-codex-computer-use", "sh3ll3x3c/native-devtools-mcp", "getsentry/XcodeBuildMCP"] {
        assert!(!text.contains(&format!("github.com/{old}")), "{old} is an old name");
    }
    let has_pushes = text.lines().any(|line| line.starts_with('|') && line.contains("마지막 푸시"));
    assert_eq!(text.contains("마지막 푸시"), has_pushes, "a last push is said to be read and none is shown");
    let skill = row("computer-use-research.md", "스킬·MCP·CLI: 브라우저", "webapp-testing");
    assert_eq!(skill[2], "Apache-2.0");
    // No recommendation rests on a licence that was not read.
    for heading in ["스킬·MCP·CLI: 브라우저", "스킬·MCP·CLI: 데스크톱", "스킬·MCP·CLI: 우리 앱과 휴대폰"] {
        for row in rows("computer-use-research.md", heading) {
            assert!(row[2] != "읽지 않음" || !row[6].contains("MC-172"), "{}: {}", row[0], row[6]);
        }
    }
}
