//! Security regression tests for mobile loop control routes (`POST /m1/loops/start|draft`, `note`, `forget`).

use mighty_delegation::loops::{Check, CheckKind, Criterion, CriterionStatus, Level, LoopRecord, LoopState};
use mighty_remote::phone::desk::MobileError;
use serde_json::{Map, Value, json};

use crate::{loops, phone_loops};

fn en() -> mighty_core::locale::Locale {
    mighty_core::locale::Locale::new("en")
}

fn status(result: Result<impl std::fmt::Debug, MobileError>) -> u16 {
    match result {
        Err(MobileError::Request { status, .. }) => status,
        other => panic!("expected request error, got: {other:?}"),
    }
}

fn valid_start_body() -> Map<String, Value> {
    json!({
        "workspaceId": "ws-1",
        "agent": "claude",
        "model": "claude-sonnet-4-5",
        "goal": "Implement secure mobile loop screen",
        "criteria": [
            {
                "id": "c1",
                "text": "Tests pass",
                "check": { "kind": "command", "command": "npm test" },
                "level": "L2",
                "status": "pending"
            }
        ],
        "limits": { "maxIterations": 10, "maxMinutes": 60, "maxCostUsd": 5 }
    })
    .as_object()
    .cloned()
    .unwrap()
}

fn sample_record(id: &str, state: LoopState) -> LoopRecord {
    let mut rec = LoopRecord::draft(
        id.into(),
        "pane-1",
        "ws-1",
        "Ship mobile loops",
        vec![Criterion {
            id: "c1".into(),
            text: "Tests".into(),
            check: Check { kind: CheckKind::Command, name: None, command: Some("npm test".into()), cwd: None },
            level: Level::L2,
            status: CriterionStatus::Pending,
            evidence: None,
        }],
    );
    rec.state = state;
    rec
}

#[test]
fn start_rejects_unknown_agent_cli_flag_models_and_nul_bytes() {
    // Unknown or injected provider names must be refused at parse time (matching POST /m1/workspaces/{id}/sessions).
    for bad_agent in ["../evil", "bash", "claude\ninjected", "sh -c id", "claude\0"] {
        let mut body = valid_start_body();
        body.insert("agent".into(), json!(bad_agent));
        assert_eq!(status(phone_loops::parse("", "start", &body)), 400, "agent {bad_agent:?} must be rejected");
    }

    // Valid wire providers and omitted/blank agent remain accepted.
    for provider in mighty_core::wire::PROVIDERS {
        let mut body = valid_start_body();
        body.insert("agent".into(), json!(provider));
        assert!(phone_loops::parse("", "start", &body).is_ok(), "provider {provider} should be accepted");
    }
    let mut blank_agent = valid_start_body();
    blank_agent.insert("agent".into(), json!("   "));
    assert!(phone_loops::parse("", "start", &blank_agent).is_ok());

    // Malformed / CLI-option-like model names must be rejected via wire::model().
    for bad_model in
        ["--dangerously-skip-permissions", "-m evil", "sonnet\ninjected", "sonnet\0extra", "sonnet; rm -rf /", &"m".repeat(201)]
    {
        let mut body = valid_start_body();
        body.insert("model".into(), json!(bad_model));
        assert_eq!(status(phone_loops::parse("", "start", &body)), 400, "model {bad_model:?} must be rejected");
    }

    // Legitimate provider/model identifiers remain accepted.
    for ok_model in ["sonnet", "claude-sonnet-4-5", "anthropic/claude-3.7-sonnet:thinking", "gpt-5.4"] {
        let mut body = valid_start_body();
        body.insert("model".into(), json!(ok_model));
        assert!(phone_loops::parse("", "start", &body).is_ok(), "model {ok_model} should be accepted");
    }

    // Blank goal or NUL-byte goal/note payloads are refused before touching workspace or rate limiter.
    let mut blank_goal = valid_start_body();
    blank_goal.insert("goal".into(), json!("   \n\t  "));
    assert_eq!(status(phone_loops::parse("", "start", &blank_goal)), 400);

    let mut nul_start_goal = valid_start_body();
    nul_start_goal.insert("goal".into(), json!("fix bug\0hidden"));
    assert_eq!(status(phone_loops::parse("", "start", &nul_start_goal)), 400);

    let nul_draft = json!({ "workspaceId": "ws-1", "goal": "draft\0evil" }).as_object().cloned().unwrap();
    assert_eq!(status(phone_loops::parse("", "draft", &nul_draft)), 400);

    let nul_note = json!({ "text": "keep going\0injected" }).as_object().cloned().unwrap();
    assert_eq!(status(phone_loops::parse("loop-1", "note", &nul_note)), 400);

    // Legacy paired devices cannot launch new loops.
    let start_action = phone_loops::parse("", "start", &valid_start_body()).unwrap();
    let legacy = mighty_platform::pairing::identity_file::LEGACY;
    match phone_loops::check(&start_action, &["ws-1".to_string()], legacy, &en()) {
        Err(MobileError::Request { status: 403, code, .. }) => assert_eq!(code.as_deref(), Some("legacyClient")),
        other => panic!("legacy start must be rejected with 403 legacyClient: {other:?}"),
    }
}

#[test]
fn phone_forget_refuses_to_complete_record_that_resumed_concurrently() {
    let mut records = vec![sample_record("l1", LoopState::Passed), sample_record("l2", LoopState::Stopped)];
    assert!(loops::phone_forget_record_ready(&records, "l1").is_ok());

    // Simulate a concurrent resume moving l1 back to Running (or Paused) between work_left().await and the store.
    records[0].state = LoopState::Running;
    assert_eq!(loops::complete_finished_loop_record(&mut records, "l1", "t1"), Err("loop.host.error.notFinished"));
    assert!(records[0].completed_at.is_none(), "running loop must never be completed by a racing phone forget");

    records[0].state = LoopState::Paused;
    assert_eq!(loops::complete_finished_loop_record(&mut records, "l1", "t1"), Err("loop.host.error.notFinished"));
    assert!(records[0].completed_at.is_none(), "paused loop must never be completed by a racing phone forget");

    // MC-249: a finished loop is completed and kept with its report, as the desktop's 루프 완료; a second call keeps the first time.
    assert_eq!(loops::complete_finished_loop_record(&mut records, "l2", "t1"), Ok(true));
    assert_eq!(records.len(), 2, "the phone's complete keeps the record");
    assert_eq!(records[1].completed_at.as_deref(), Some("t1"));
    assert_eq!(loops::complete_finished_loop_record(&mut records, "l2", "t2"), Ok(false));
    assert_eq!(records[1].completed_at.as_deref(), Some("t1"));
    assert_eq!(loops::complete_finished_loop_record(&mut records, "gone", "t1"), Err("loop.host.error.notFound"));
}
