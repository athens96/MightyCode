//! Unit tests for mobile loop control extensions (`note`, `forget`, `draft`, `start`, rate limiting, `baseBranch`, `loopControl`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use mighty_core::model::{AppSnapshot, PaneWorktree, RunSession, Workspace};
use mighty_delegation::loops::{Check, CheckKind, Criterion, CriterionStatus, Level, LoopAgentNote, LoopRecord, LoopState};
use mighty_remote::phone::desk::MobileError;
use serde_json::{Map, json};

use crate::phone_loops::{self, LoopAction, NOTE_RATE_LIMIT, NOTE_RATE_WINDOW};

fn en() -> mighty_core::locale::Locale {
    mighty_core::locale::Locale::new("en")
}

fn status(result: Result<impl std::fmt::Debug, MobileError>) -> u16 {
    match result {
        Err(MobileError::Request { status, .. }) => status,
        other => panic!("expected request error, got: {other:?}"),
    }
}

fn sample_record(id: &str, pane: &str, workspace: &str, state: LoopState) -> LoopRecord {
    let mut r = LoopRecord::draft(
        id.into(),
        pane,
        workspace,
        "Make mobile loop screen",
        vec![Criterion {
            id: "c1".into(),
            text: "Tests pass".into(),
            check: Check { kind: CheckKind::Command, name: None, command: Some("npm test".into()), cwd: None },
            level: Level::L2,
            status: CriterionStatus::Pending,
            evidence: None,
        }],
    );
    r.state = state;
    r
}

#[test]
fn parses_note_forget_draft_and_start_payloads_strictly() {
    let note_body = json!({ "text": "Please preserve dark theme contrast" }).as_object().cloned().unwrap();
    assert_eq!(
        phone_loops::parse("l1", "note", &note_body).unwrap(),
        LoopAction::Note { id: "l1".into(), text: "Please preserve dark theme contrast".into() }
    );
    // Rejects blank text, extra keys, or oversized payload.
    assert_eq!(status(phone_loops::parse("l1", "note", &json!({ "text": "   " }).as_object().cloned().unwrap())), 400);
    assert_eq!(status(phone_loops::parse("l1", "note", &json!({ "text": "hi", "from": "spoof" }).as_object().cloned().unwrap())), 400);
    let too_big = json!({ "text": "a".repeat(3000) }).as_object().cloned().unwrap();
    assert_eq!(status(phone_loops::parse("l1", "note", &too_big)), 400);

    // Forget allows empty body or `{ "discard": bool }` only.
    assert_eq!(phone_loops::parse("l1", "forget", &Map::new()).unwrap(), LoopAction::Forget { id: "l1".into(), discard: false });
    let discard_true = json!({ "discard": true }).as_object().cloned().unwrap();
    assert_eq!(phone_loops::parse("l1", "forget", &discard_true).unwrap(), LoopAction::Forget { id: "l1".into(), discard: true });
    assert_eq!(status(phone_loops::parse("l1", "forget", &json!({ "discard": "yes" }).as_object().cloned().unwrap())), 400);
    assert_eq!(status(phone_loops::parse("l1", "forget", &json!({ "force": true }).as_object().cloned().unwrap())), 400);

    // MC-573: the person's word on a proposal, and nothing else beside it.
    let word = |body: serde_json::Value| phone_loops::parse("l1", "proposal", &body.as_object().cloned().unwrap());
    let Ok(LoopAction::Proposal { id, answer }) = word(json!({ "proposalId": "p1", "accept": true })) else { panic!("a word on p1") };
    assert_eq!((id.as_str(), answer.proposal.as_deref(), answer.accept, answer.auto), ("l1", Some("p1"), Some(true), None));
    assert!(word(json!({ "auto": true })).is_ok());
    for bad in [json!({}), json!({ "proposalId": "p1" }), json!({ "accept": 1 }), json!({ "accept": true, "goal": "other" })] {
        assert_eq!(status(word(bad.clone())), 400, "{bad}");
    }

    // MC-578: a next-loop point is saved with its words as the person left them, or dropped, and nothing else beside it.
    let point = |body: serde_json::Value| phone_loops::parse("l1", "point", &body.as_object().cloned().unwrap());
    assert_eq!(
        point(json!({ "save": true, "situation": " when x ", "action": "do y" })).unwrap(),
        LoopAction::Point { id: "l1".into(), save: Some(("when x".into(), "do y".into())) }
    );
    assert_eq!(point(json!({ "save": false })).unwrap(), LoopAction::Point { id: "l1".into(), save: None });
    for bad in [
        json!({}),
        json!({ "save": "yes" }),
        json!({ "save": true }),
        json!({ "save": true, "situation": "when x", "action": "  " }),
        json!({ "save": true, "situation": "when x", "action": "a".repeat(401) }),
        json!({ "save": true, "situation": "when x", "action": "do\u{0}y" }),
        json!({ "save": true, "situation": "when x", "action": "do y", "entryId": "e" }),
        json!({ "save": false, "action": "do y" }),
    ] {
        assert_eq!(status(point(bad.clone())), 400, "{bad}");
    }

    // Draft and start only route with empty id (3-segment route).
    let draft_body = json!({ "workspaceId": "ws-1", "goal": "Ship mobile loop UI" }).as_object().cloned().unwrap();
    assert_eq!(
        phone_loops::parse("", "draft", &draft_body).unwrap(),
        LoopAction::Draft { workspace_id: "ws-1".into(), goal: "Ship mobile loop UI".into() }
    );
    assert_eq!(status(phone_loops::parse("l1", "draft", &draft_body)), 404);
    assert_eq!(status(phone_loops::parse("", "draft", &json!({ "workspaceId": "" }).as_object().cloned().unwrap())), 400);

    let start_body = json!({
        "workspaceId": "ws-1",
        "agent": "claude",
        "model": "sonnet",
        "goal": "Ship mobile loop UI",
        "criteria": [{ "id": "c1", "text": "Tests", "check": { "kind": "command", "command": "npm test" }, "level": "L2", "status": "pending" }],
        "limits": { "maxIterations": 10, "maxMinutes": 60, "maxCostUsd": 5 },
        "improve": { "lenses": ["ux"], "rounds": 1 },
        "judge": "auto",
        "propose": "auto",
        "usePoints": false
    })
    .as_object()
    .cloned()
    .unwrap();
    let parsed_start = phone_loops::parse("", "start", &start_body).unwrap();
    match parsed_start {
        LoopAction::Start(args) => {
            assert_eq!(args.workspace_id, "ws-1");
            assert_eq!(args.agent, "claude");
            assert_eq!(args.model.as_deref(), Some("sonnet"));
            assert_eq!(args.goal, "Ship mobile loop UI");
            assert_eq!((&args.after_raw["propose"], &args.after_raw["usePoints"]), (&json!("auto"), &json!(false)));
        }
        other => panic!("expected Start, got {other:?}"),
    }
    assert_eq!(status(phone_loops::parse("l1", "start", &start_body)), 404);
    let bad_start = json!({ "workspaceId": "ws-1", "goal": "x", "criteria": [], "extra": 1 }).as_object().cloned().unwrap();
    assert_eq!(status(phone_loops::parse("", "start", &bad_start)), 400);
}

#[test]
fn enforces_legacy_device_and_workspace_visibility_for_control_actions() {
    let l = en();
    let legacy = mighty_platform::pairing::identity_file::LEGACY;
    let visible = vec!["l1".to_string()];

    // Mutating actions require a non-legacy device.
    for action in
        [LoopAction::Note { id: "l1".into(), text: "status update".into() }, LoopAction::Forget { id: "l1".into(), discard: false }]
    {
        match phone_loops::check(&action, &visible, legacy, &l) {
            Err(MobileError::Request { status: 403, code, .. }) => assert_eq!(code.as_deref(), Some("legacyClient")),
            other => panic!("legacy control action must be rejected with 403 legacyClient: {other:?}"),
        }
        assert!(phone_loops::check(&action, &visible, "phone-2", &l).is_ok());
        assert_eq!(status(phone_loops::check(&action, &[], "phone-2", &l)), 404);
    }

    // Draft is read-only and allowed for legacy devices within visible workspaces.
    let draft = LoopAction::Draft { workspace_id: "ws-1".into(), goal: String::new() };
    assert!(phone_loops::check(&draft, &["ws-1".to_string()], legacy, &l).is_ok());
    assert_eq!(status(phone_loops::check(&draft, &["ws-2".to_string()], "phone-2", &l)), 404);
}

#[test]
fn rate_limits_mobile_loop_notes_per_device_and_loop() {
    let mut tracker = HashMap::new();
    let start = Instant::now();
    let key = ("phone-1".to_string(), "loop-1".to_string());
    for _ in 0..NOTE_RATE_LIMIT {
        assert!(phone_loops::allow_note_at(&mut tracker, key.clone(), start));
    }
    // Exceeding the burst limit within the window is rejected.
    assert!(!phone_loops::allow_note_at(&mut tracker, key.clone(), start));
    // Another loop on the same device keeps its own quota.
    assert!(phone_loops::allow_note_at(&mut tracker, ("phone-1".to_string(), "loop-2".to_string()), start));
    // After the sliding window passes, notes are accepted again.
    assert!(phone_loops::allow_note_at(&mut tracker, key, start + NOTE_RATE_WINDOW));
}

#[test]
fn enriches_base_branch_and_hashes_all_note_delivery_transitions() {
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
        pane_worktree: Some(PaneWorktree {
            branch: Some("mighty/p1".into()),
            base_branch: Some("develop".into()),
            ..PaneWorktree::default()
        }),
        ..RunSession::default()
    }));

    let mut rec = sample_record("l1", "p1", "ws-1", LoopState::Running);
    rec.agent_notes = vec![
        LoopAgentNote {
            id: "n1".into(),
            at: "2026-12-05T00:00:00Z".into(),
            from: "user".into(),
            from_pane_id: None,
            text: "first".into(),
            delivered: false,
        },
        LoopAgentNote {
            id: "n2".into(),
            at: "2026-12-05T00:01:00Z".into(),
            from: "user".into(),
            from_pane_id: None,
            text: "second".into(),
            delivered: false,
        },
    ];
    let val = phone_loops::loop_value(&rec, &snap, None);
    assert_eq!(val["baseBranch"], "develop");

    let d1 = phone_loops::digest(true, std::slice::from_ref(&rec), &snap, None, |_| None);
    // Marking an earlier (non-last) note as delivered must still advance the digest.
    rec.agent_notes[0].delivered = true;
    let d2 = phone_loops::digest(true, std::slice::from_ref(&rec), &snap, None, |_| None);
    assert_ne!(d1, d2, "digest must move when an earlier agent note becomes delivered");

    // Host advertises the loopControl capability alongside loops.
    let caps = crate::phone::host_capabilities();
    assert!(caps.iter().any(|c| c == phone_loops::CAPABILITY));
    assert!(caps.iter().any(|c| c == phone_loops::CONTROL_CAPABILITY));
}

/// MC-578: a finished loop's point reaches the phone without the host's own marks, and its digest moves when the person answers.
#[test]
fn a_next_loop_point_is_told_without_the_hosts_marks() {
    use mighty_delegation::loop_points::{Fact, FactKind, NextLoopPoint, PointState, UsedPoint};
    let mut rec = sample_record("l1", "p1", "ws-1", LoopState::Passed);
    rec.used_points = vec![UsedPoint { id: "e0".into(), text: "when a\n→ do b".into() }];
    rec.next_loop_point = Some(NextLoopPoint {
        at: "2026-12-31T00:00:00Z".into(),
        state: PointState::Proposed,
        asked_rounds: 3,
        situation: "when x".into(),
        action: "do y".into(),
        evidence: vec![Fact { kind: FactKind::Criterion, n: 1, criterion: Some("c1".into()), text: "Tests pass".into(), times: 2 }],
        agent: Some("codex".into()),
        cost_usd: 0.2,
        entry_id: Some("e1".into()),
    });
    let snap = AppSnapshot::default();
    let value = phone_loops::loop_value(&rec, &snap, None);
    assert_eq!(
        value["nextLoopPoint"],
        json!({
            "at": "2026-12-31T00:00:00Z", "state": "proposed", "situation": "when x", "action": "do y", "agent": "codex",
            "evidence": [{ "kind": "criterion", "n": 1, "criterion": "c1", "text": "Tests pass", "times": 2 }]
        })
    );
    assert_eq!(value["usedPoints"], json!([{ "id": "e0", "text": "when a\n→ do b" }]));

    let digest = |rec: &LoopRecord| phone_loops::digest(true, std::slice::from_ref(rec), &snap, None, |_| None);
    let waiting = digest(&rec);
    rec.next_loop_point.as_mut().unwrap().state = PointState::Saved;
    assert_ne!(waiting, digest(&rec), "a phone that shows the card reads the loop again");
    assert!(crate::phone::host_capabilities().iter().any(|c| c == phone_loops::IMPROVE_CAPABILITY));
}

#[test]
fn start_refuses_l5_without_a_judge_as_a_validation_error() {
    let body = json!({
        "workspaceId": "ws-1",
        "goal": "g",
        "criteria": [{ "id": "c1", "text": "t", "check": { "kind": "command", "command": "npm test" }, "level": "L5", "status": "pending" }],
        "judge": null
    })
    .as_object()
    .cloned()
    .unwrap();
    let LoopAction::Start(args) = phone_loops::parse("", "start", &body).unwrap() else { panic!("start") };
    // MC-248 review: a 400 before the start is attempted, not the runtime's 409.
    assert_eq!(status(phone_loops::validate_start_args(&args, &en()).map(|_| ())), 400);
}

#[test]
fn merge_step_and_completion_move_the_digest_and_checking_sends_progress() {
    use mighty_delegation::loops::{MergeStage, MergeStep};
    let mut snap = AppSnapshot::default();
    snap.workspaces_mut().push(Workspace {
        id: Some("ws-1".into()),
        name: Some("App".into()),
        path: Some("/tmp/app".into()),
        ..Workspace::default()
    });
    let mut rec = sample_record("l1", "p1", "ws-1", LoopState::Passed);
    rec.bot = Some("bot".into());
    let base = phone_loops::digest(true, std::slice::from_ref(&rec), &snap, None, |_| None);
    rec.merge_step = Some(MergeStep {
        stage: MergeStage::Resolving,
        attempt: 1,
        started_at: "2026-12-06T00:00:00Z".into(),
        at: None,
        note: None,
        failed: vec![],
    });
    let resolving = phone_loops::digest(true, std::slice::from_ref(&rec), &snap, None, |_| None);
    rec.merge_step.as_mut().unwrap().stage = MergeStage::Stuck;
    let stuck = phone_loops::digest(true, std::slice::from_ref(&rec), &snap, None, |_| None);
    rec.completed_at = Some("2026-12-06T01:00:00Z".into());
    let completed = phone_loops::digest(true, std::slice::from_ref(&rec), &snap, None, |_| None);
    assert!(base != resolving && resolving != stuck && stuck != completed, "the phone's revision follows mergeStep and completedAt");

    // While the merge step checks the criteria again, the phone sees the live progress, as the desktop does.
    rec.merge_step.as_mut().unwrap().stage = MergeStage::Checking;
    let value = phone_loops::loop_value(&rec, &snap, Some(json!({ "step": "check" })));
    assert_eq!(value["progress"], json!({ "step": "check" }));
    rec.merge_step = None;
    let value = phone_loops::loop_value(&rec, &snap, Some(json!({ "step": "check" })));
    assert!(value.get("progress").is_none_or(|p| p.is_null()), "a passed loop without a merge step sends no progress");
}
