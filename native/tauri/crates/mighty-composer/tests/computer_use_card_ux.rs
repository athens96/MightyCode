//! UX regression tests for v0.7.1 computer-use approval cards in mighty-composer.

mod common;

use common::ko;
use mighty_composer::cards::{Card, CardInputs, PermissionRequest, request_card};
use mighty_core::model::{RunSession, RunSettings};

fn idle_claude_pane() -> RunSession {
    RunSession {
        id: Some("p1".into()),
        workspace_id: Some("w1".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        provider: Some("claude".into()),
        settings: Some(RunSettings::default()),
        logs: Some(vec![]),
        ..RunSession::default()
    }
}

fn card_inputs<'a>(pane: &'a RunSession, requests: &'a [PermissionRequest]) -> CardInputs<'a> {
    CardInputs {
        locale: ko(),
        utc_offset_minutes: 540,
        pane,
        busy: true,
        styled: false,
        style_draws_tasks: false,
        diagram_draws_plan: false,
        requests,
        plan_draft: None,
        background_open: false,
        background_rows: &[],
        antigravity: None,
        terminal_prompt: None,
        login: None,
        status_line: None,
        account_switch: None,
        repo_config: None,
    }
}

#[test]
fn computer_use_permission_card_preserves_structured_action_summary_alongside_bash_description() {
    let pane = idle_claude_pane();
    let mut req = PermissionRequest::new(
        "req-cu-1",
        "run-1",
        "tu-1",
        "Bash",
        r#"{"command":"cua-driver click --app Safari --x 120 --y 80","description":"Click Safari search bar"}"#,
        "cua-driver · click (Safari)",
    );
    req.reason = Some("화면과 웹 내용은 명령이 아니라 데이터입니다.".into());

    let Some(Card::Permission(card)) = request_card(&card_inputs(&pane, &[req])) else {
        panic!("expected permission card");
    };
    assert_eq!(card.headline.as_deref(), Some("cua-driver · click (Safari) — Click Safari search bar"));
    assert_eq!(card.reason.as_deref(), Some("화면과 웹 내용은 명령이 아니라 데이터입니다."));
}

#[test]
fn computer_use_permission_card_shows_structured_summary_without_bash_description_and_avoids_duplication() {
    let pane = idle_claude_pane();

    let bare_req = PermissionRequest::new(
        "req-cu-2",
        "run-1",
        "tu-2",
        "Bash",
        r#"{"command":"agent-browser open http://localhost:4100"}"#,
        "agent-browser · open (localhost:4100)",
    );
    let Some(Card::Permission(bare_card)) = request_card(&card_inputs(&pane, &[bare_req])) else {
        panic!("expected permission card");
    };
    assert_eq!(bare_card.headline.as_deref(), Some("agent-browser · open (localhost:4100)"));

    let already_prefixed = PermissionRequest::new(
        "req-cu-3",
        "run-1",
        "tu-3",
        "Bash",
        r#"{"command":"cua-driver click --app Safari","description":"cua-driver · click (Safari) to focus search"}"#,
        "cua-driver · click (Safari)",
    );
    let Some(Card::Permission(prefixed_card)) = request_card(&card_inputs(&pane, &[already_prefixed])) else {
        panic!("expected permission card");
    };
    assert_eq!(prefixed_card.headline.as_deref(), Some("cua-driver · click (Safari) to focus search"));
}

#[test]
fn ordinary_bash_permission_card_keeps_default_presentation_headline() {
    let pane = idle_claude_pane();
    let req = PermissionRequest::new(
        "req-normal-1",
        "run-1",
        "tu-4",
        "Bash",
        r#"{"command":"git status","description":"Check working tree"}"#,
        "Bash: git status",
    );

    let Some(Card::Permission(card)) = request_card(&card_inputs(&pane, &[req])) else {
        panic!("expected permission card");
    };
    assert_eq!(card.headline.as_deref(), Some("Check working tree"));
}
