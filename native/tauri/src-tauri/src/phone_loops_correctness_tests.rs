//! Correctness and error-handling regression tests for mobile loop routes (`start` 400 validation, invisible notes, branch digest).

use std::sync::Arc;

use mighty_core::model::{AppSnapshot, PaneWorktree, RunSession, Workspace};
use mighty_delegation::loops::{Check, CheckKind, Criterion, CriterionStatus, Level, LoopRecord, LoopState};
use mighty_remote::phone::desk::MobileError;
use serde_json::{Map, Value, json};

use crate::phone_loops::{self, LoopAction};

fn en() -> mighty_core::locale::Locale {
    mighty_core::locale::Locale::new("en")
}

fn status<T>(result: Result<T, MobileError>) -> u16 {
    match result {
        Err(MobileError::Request { status, .. }) => status,
        Err(other) => panic!("expected request error, got: {other:?}"),
        Ok(_) => panic!("expected request error, got Ok"),
    }
}

fn start_body_with(overrides: &[(&str, Value)]) -> Map<String, Value> {
    let mut map = json!({
        "workspaceId": "ws-1",
        "agent": "claude",
        "goal": "Fix edge cases",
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
    .unwrap();
    for (k, v) in overrides {
        map.insert((*k).to_string(), v.clone());
    }
    map
}

#[test]
fn start_validation_maps_bad_limits_criteria_and_after_to_400_instead_of_409() {
    let l = en();

    // Out-of-bounds limits must fail with 400 Bad Request, not 409 Conflict inside start_in_workspace.
    for bad_limits in [
        json!({ "maxIterations": 0, "maxMinutes": 60, "maxCostUsd": 5 }),
        json!({ "maxIterations": 51, "maxMinutes": 60, "maxCostUsd": 5 }),
        json!({ "maxIterations": 5, "maxMinutes": 0, "maxCostUsd": 5 }),
        json!({ "maxIterations": 5, "maxMinutes": 60, "maxCostUsd": -1 }),
    ] {
        let LoopAction::Start(args) = phone_loops::parse("", "start", &start_body_with(&[("limits", bad_limits)])).unwrap() else {
            panic!("expected Start");
        };
        assert_eq!(status(phone_loops::validate_start_args(&args, &l)), 400);
    }

    // Empty criteria, checklist-only criteria, and escaping cwd must fail with 400 Bad Request.
    for bad_criteria in [
        json!([]),
        json!([{ "id": "c1", "text": "Only note", "check": { "kind": "checklist" }, "level": "L1", "status": "pending" }]),
        json!([{ "id": "c1", "text": "Escape", "check": { "kind": "command", "command": "npm test", "cwd": "../outside" }, "level": "L2", "status": "pending" }]),
        json!([{ "id": "c1", "text": "Missing cmd", "check": { "kind": "command" }, "level": "L2", "status": "pending" }]),
    ] {
        let LoopAction::Start(args) = phone_loops::parse("", "start", &start_body_with(&[("criteria", bad_criteria)])).unwrap() else {
            panic!("expected Start");
        };
        assert_eq!(status(phone_loops::validate_start_args(&args, &l)), 400);
    }

    // Invalid judge/improve settings fail with 400.
    let LoopAction::Start(bad_judge) = phone_loops::parse("", "start", &start_body_with(&[("judge", json!("not-an-agent"))])).unwrap()
    else {
        panic!("expected Start");
    };
    assert_eq!(status(phone_loops::validate_start_args(&bad_judge, &l)), 400);

    // Valid start payload passes cleanly.
    let LoopAction::Start(ok_args) = phone_loops::parse("", "start", &start_body_with(&[])).unwrap() else {
        panic!("expected Start");
    };
    let (criteria, limits, _) = phone_loops::validate_start_args(&ok_args, &l).unwrap();
    assert_eq!(criteria.len(), 1);
    assert_eq!(limits.max_iterations, 10);
}

#[test]
fn note_rejects_control_and_bidi_only_text_at_parse_time() {
    for invisible in ["\u{0007}\u{202E}", "\u{200B}\u{2066}   ", "\u{001B}\u{007F}"] {
        let body = json!({ "text": invisible }).as_object().cloned().unwrap();
        assert_eq!(
            status(phone_loops::parse("loop-1", "note", &body)),
            400,
            "invisible-only note {invisible:?} must fail with 400 before consuming rate-limit quota"
        );
    }
}

#[test]
fn digest_advances_when_worktree_branch_appears_without_base_branch() {
    let mut snap = AppSnapshot::default();
    snap.workspaces_mut().push(Workspace {
        id: Some("ws-1".into()),
        name: Some("App".into()),
        path: Some("/tmp/app".into()),
        ..Workspace::default()
    });
    snap.sessions_mut().push(Arc::new(RunSession {
        id: Some("p1".into()),
        workspace_id: Some("ws-1".into()),
        pane_worktree: None,
        ..RunSession::default()
    }));

    let mut rec = LoopRecord::draft(
        "l1".into(),
        "p1",
        "ws-1",
        "Goal",
        vec![Criterion {
            id: "c1".into(),
            text: "Tests".into(),
            check: Check { kind: CheckKind::Command, name: None, command: Some("npm test".into()), cwd: None },
            level: Level::L2,
            status: CriterionStatus::Pending,
            evidence: None,
        }],
    );
    rec.state = LoopState::Running;

    let d1 = phone_loops::digest(true, std::slice::from_ref(&rec), &snap, None, |_| None);

    snap.sessions_mut()[0] = Arc::new(RunSession {
        id: Some("p1".into()),
        workspace_id: Some("ws-1".into()),
        pane_worktree: Some(PaneWorktree { branch: Some("mighty/loop-branch".into()), base_branch: None, ..PaneWorktree::default() }),
        ..RunSession::default()
    });

    let d2 = phone_loops::digest(true, std::slice::from_ref(&rec), &snap, None, |_| None);
    assert_ne!(d1, d2, "digest must advance when worktree branch appears even without base_branch");
}
