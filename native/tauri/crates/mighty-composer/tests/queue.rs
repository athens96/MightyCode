//! C# `QueueRunNowVerification` (Verification.cs:690-691), held to `native/contracts/fixtures/queue-run-now.json`, and
//! `QueuedComposerVerification.QueuePreservesOrderBoundsAndSettlementPolicy` (Verification.cs:428).

mod common;

use std::collections::HashSet;

use mighty_composer::queue::{self, ComposerSecondSend, QueueRunNowPath, QueuedComposerInput, QueuedInputBuffer, RunNowPane};
use mighty_core::graph::MightyGraphRun;

/// Verification.cs:690 "queue: 바로 실행 follows native/contracts/fixtures/queue-run-now.json" (EveryCaseDecidesAsTheFixtureSays).
/// The phone rows' part (`DelegationQueueRows.MobileItems`) is the remote crate's (W8) and is not ported here.
#[test]
fn every_case_decides_as_the_fixture_says() {
    let fixture = common::fixture("queue-run-now.json");
    let mut seen = HashSet::new();
    for item in fixture["cases"].as_array().unwrap() {
        let (row, p, label) = (&item["row"], &item["pane"], item["name"].as_str().unwrap());
        let flag = |key: &str| p[key].as_bool().unwrap();
        let text = |key: &str| p[key].as_str().unwrap();
        let second = queue::choose_second_send(
            text("kind"),
            text("provider"),
            text("mode"),
            flag("isChild"),
            flag("delegationOn"),
            flag("canHostWorktree"),
        );
        // DelegationChildChoice[] choices = otherAgentReady ? [one unblocked agent] : []
        let menu_only = queue::menu_only(
            text("kind"),
            text("provider"),
            text("mode"),
            flag("isChild"),
            flag("delegationOn"),
            flag("canHostWorktree"),
            flag("otherAgentReady"),
        );
        let pane = RunNowPane {
            busy: flag("busy"),
            held_for_update: flag("heldForUpdate"),
            second_send: second,
            menu_only,
            waits_on_background_only: flag("waitsOnBackgroundOnly"),
            held: p["held"].as_u64().unwrap() as usize,
            notice_turn_running: flag("noticeTurnRunning"),
        };
        let held_index = row["heldIndex"].as_u64().map(|i| i as usize);
        let path = queue::decide(
            held_index,
            row["text"].as_str().unwrap_or(""),
            row["attachments"].as_u64().unwrap() as usize,
            &pane,
            row["continuation"].as_bool().unwrap(),
        );
        assert_eq!(path.name(), item["expect"].as_str().unwrap(), "queue run now: {label}");
        let wire = &item["wire"];
        let expected =
            if wire.is_null() { None } else { Some((wire["runNow"].as_str().unwrap(), wire.get("runNowReason").and_then(|r| r.as_str()))) };
        assert_eq!(path.wire(), expected, "queue run now wire: {label}");
        if let Some((run_now, reason)) = path.wire() {
            assert_eq!(reason.is_none(), run_now != "unavailable", "queue run now reason: {label}");
        }
        seen.insert(path.name());
    }
    for path in QueueRunNowPath::ALL {
        assert!(seen.contains(path.name()), "the fixture has a case for {}", path.name());
    }
    let runs: Vec<&str> = QueueRunNowPath::ALL.iter().filter(|p| p.runs()).map(|p| p.name()).collect();
    assert_eq!(runs, ["worktree", "agentMenu", "here", "steer", "held"]);
    let busy = RunNowPane {
        busy: true,
        held_for_update: false,
        second_send: ComposerSecondSend::Worktree,
        menu_only: false,
        waits_on_background_only: true,
        held: 0,
        notice_turn_running: false,
    };
    assert_eq!(queue::decide(None, "Go on", 0, &busy, true), QueueRunNowPath::WaitsForTurn);
    assert_eq!(queue::decide(None, "Go on", 0, &RunNowPane { busy: false, ..busy }, true), QueueRunNowPath::Here);
    assert_eq!(
        queue::decide(None, "Go on", 0, &RunNowPane { second_send: ComposerSecondSend::Queue, menu_only: true, ..busy }, true),
        QueueRunNowPath::WaitsForTurn
    );
    let row = |continuation| QueuedComposerInput {
        source: None,
        id: "q".into(),
        text: "Go on".into(),
        attachments: vec![],
        permission_mode_override: None,
        prepared: false,
        continuation,
    };
    assert!(queue::is_continuation(&row(true)) && !queue::is_continuation(&row(false)));
    let l = common::ko();
    let mut buffer = QueuedInputBuffer::new();
    let earlier = buffer.add("First", vec![], None, false, false, &l).unwrap();
    let later = buffer.add("Second", vec![], None, false, false, &l).unwrap();
    assert!(buffer.move_to_front(&later.id));
    assert_eq!(buffer.items().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), [later.id.as_str(), earlier.id.as_str()]);
    assert!(!buffer.move_to_front("missing"));
    buffer.remove(&earlier.id);
    buffer.insert(0, earlier.clone());
    buffer.insert(0, earlier.clone());
    assert_eq!(buffer.items().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), [earlier.id.as_str(), later.id.as_str()]);
}

fn run(id: &str, status: &str, notice: bool) -> MightyGraphRun {
    MightyGraphRun { id: Some(id.into()), status: Some(status.into()), notice_run: notice.then_some(true), ..MightyGraphRun::default() }
}

/// Verification.cs:691 "queue: 바로 실행 never steers into a running notice turn" (ARunningNoticeTurnTakesNoSteer).
#[test]
fn a_running_notice_turn_takes_no_steer() {
    let request = run("r", "completed", false);
    let running = run("r~notice~1", "running", true);
    let answered = run("r~notice~1", "completed", true);
    assert!(queue::notice_turn_running(&[request.clone(), running.clone()]));
    assert!(!queue::notice_turn_running(&[request.clone(), answered.clone()]));
    assert!(!queue::notice_turn_running(std::slice::from_ref(&request)) && !queue::notice_turn_running(&[]));
    assert!(!queue::notice_turn_running(&[request.clone(), running.clone(), run("r2", "completed", false)]));
    assert!(queue::notice_turn_ended(&[request.clone(), running.clone()], &[request.clone(), answered.clone()]));
    assert!(!queue::notice_turn_ended(&[request.clone(), running.clone()], &[request.clone(), running.clone()]));
    assert!(!queue::notice_turn_ended(&[request.clone(), answered.clone()], &[request.clone(), answered]));
    assert!(!queue::notice_turn_ended(std::slice::from_ref(&request), &[request.clone(), running.clone()]));
    let pane = RunNowPane {
        busy: true,
        held_for_update: false,
        second_send: ComposerSecondSend::Queue,
        menu_only: false,
        waits_on_background_only: true,
        held: 0,
        notice_turn_running: queue::notice_turn_running(&[request, running]),
    };
    assert_eq!(queue::decide(None, "Next", 0, &pane, false), QueueRunNowPath::WaitsForTurn);
    assert_eq!(queue::decide(Some(0), "", 0, &pane, false), QueueRunNowPath::WaitsForTurn);
    assert_eq!(queue::decide(Some(1), "", 0, &pane, false), QueueRunNowPath::Hidden);
    let quiet = RunNowPane { notice_turn_running: false, ..pane };
    assert_eq!(queue::decide(None, "Next", 0, &quiet, false), QueueRunNowPath::Steer);
    assert_eq!(queue::decide(Some(0), "", 0, &quiet, false), QueueRunNowPath::Held);
    assert_eq!(queue::decide(Some(0), "", 0, &RunNowPane { busy: false, ..pane }, false), QueueRunNowPath::Held);
}

/// Verification.cs:428 "QueuedComposerVerification QueuePreservesOrderBoundsAndSettlementPolicy".
#[test]
fn queue_preserves_order_bounds_and_settlement_policy() {
    let l = common::ko();
    let mut queue = QueuedInputBuffer::new();
    let first = queue.add("첫 번째", vec![], None, false, false, &l).unwrap();
    let second = queue.add("second", vec![], None, false, false, &l).unwrap();
    assert!(queue.add(" ", vec![], None, false, false, &l).is_err());
    assert_eq!(queue.items().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), [first.id.as_str(), second.id.as_str()]);
    assert!(!queue.settle("running", false) && !queue.settle("error", false) && queue.items().len() == 2);
    assert!(queue.settle("completed", false) && queue.settle("idle", false));
    assert!(queue.remove(&first.id) && !queue.remove(&first.id) && queue.items()[0].id == second.id);
    let prepared = queue.add("/ouroboros:interview goal", vec![], None, true, false, &l).unwrap();
    assert!(!second.prepared && prepared.prepared && queue.remove(&prepared.id));
    while queue.items().len() < queue::MAXIMUM_ITEMS {
        queue.add("queued", vec![], None, false, false, &l).unwrap();
    }
    assert!(matches!(queue.add("overflow", vec![], None, false, false, &l), Err(queue::QueueError::Full(_))));
    assert_eq!(queue.items().len(), queue::MAXIMUM_ITEMS);
    assert!(!queue.settle("stopped", false) && queue.items().is_empty());
}

/// C# `QueuedInputBuffer.SettleNotice` (QueuedInputBuffer.cs:51), as `ComposerParityVerification.QueueSaysWhatBecameOfIt` reads it:
/// a stop cancels what waited and an error holds it, each said once; nothing for an empty queue or another end.
#[test]
fn the_queue_says_what_became_of_it() {
    let l = common::ko();
    assert_eq!(queue::settle_notice("stopped", 2, false, &l), Some(l.get_with("queue.log.cancelledOnStop", &[("count", "2")])));
    assert_eq!(queue::settle_notice("error", 1, false, &l), Some(l.get_with("queue.log.heldAfterError", &[("count", "1")])));
    assert_eq!(queue::settle_notice("stopped", 2, true, &l), None);
    assert_eq!(queue::settle_notice("completed", 2, false, &l), None);
    assert_eq!(queue::settle_notice("stopped", 0, false, &l), None);
}

/// A busy pane's send: ⌘Enter / Ctrl+Enter always asks for the pane's own agent's worktree (or queues where none is offered); Enter
/// follows 실행 중 보내기 — the queue, or a new worktree of the chosen agent (the pane's own agent asked for as the second send asks).
/// Files alone always queue.
#[test]
fn a_busy_send_goes_where_the_choice_says() {
    use queue::BusyRoute::{Queue, Worktree};
    let route = queue::busy_route;
    // Enter with 대기열.
    assert_eq!(route(false, ComposerSecondSend::Worktree, None, "claude", "fix it"), Queue);
    // Enter with 워크트리 · Codex, and with the pane's own agent.
    assert_eq!(route(false, ComposerSecondSend::Worktree, Some("codex"), "claude", "fix it"), Worktree(Some("codex".into())));
    assert_eq!(route(false, ComposerSecondSend::Worktree, Some("claude"), "claude", "fix it"), Worktree(None));
    // Another agent on a pane whose own agent offers no worktree (the old menu-only state).
    assert_eq!(route(false, ComposerSecondSend::Queue, Some("gemini"), "codex", "fix it"), Worktree(Some("gemini".into())));
    // The second send ignores the choice: the pane's own agent, or the queue.
    assert_eq!(route(true, ComposerSecondSend::Worktree, Some("codex"), "claude", "fix it"), Worktree(None));
    assert_eq!(route(true, ComposerSecondSend::Queue, Some("codex"), "codex", "fix it"), Queue);
    // No written words: the queue.
    assert_eq!(route(false, ComposerSecondSend::Worktree, Some("codex"), "claude", "  \n"), Queue);
    assert_eq!(route(true, ComposerSecondSend::Worktree, None, "claude", ""), Queue);
}

/// A queued row's agent pick: the pane's own agent (or none) asks for the second send's child, another agent for its own.
#[test]
fn a_queued_rows_agent_pick_names_the_child() {
    assert_eq!(queue::worktree_agent(None, "claude"), None);
    assert_eq!(queue::worktree_agent(Some("claude"), "claude"), None);
    assert_eq!(queue::worktree_agent(Some("codex"), "claude").as_deref(), Some("codex"));
    assert_eq!(queue::worktree_agent(Some("gemini"), "codex").as_deref(), Some("gemini"));
}

/// MC-49: a queued request's words change in place (its files, mode, prepared mark and place kept) by `add`'s rules, and a request
/// moves to any place; the queue starts them in the new order. A continuation's words and a request no longer queued are refused.
#[test]
fn a_queued_request_is_edited_and_moved_in_place() {
    let l = common::ko();
    let mut queue = QueuedInputBuffer::new();
    let first = queue.add("first", vec![], Some("plan"), false, false, &l).unwrap();
    let second = queue.add("second", vec![], None, true, false, &l).unwrap();
    let third = queue.add("third", vec![], None, false, false, &l).unwrap();
    let card = queue.add("go on", vec![], None, false, true, &l).unwrap();
    let ids = |q: &QueuedInputBuffer| q.items().iter().map(|i| i.id.clone()).collect::<Vec<_>>();

    assert_eq!(queue.edit(&first.id, "first, but better", &l), Ok(true));
    let edited = queue.items()[0].clone();
    assert!(edited.text == "first, but better" && edited.permission_mode_override.as_deref() == Some("plan") && edited.id == first.id);
    assert_eq!(queue.edit(&second.id, "second words", &l), Ok(true));
    assert!(queue.items()[1].prepared, "a prepared row stays prepared");
    for bad in ["", "   \n", "a\0b"] {
        assert!(matches!(queue.edit(&third.id, bad, &l), Err(queue::QueueError::Invalid(_))), "refused: {bad:?}");
    }
    assert!(matches!(queue.edit(&third.id, &"x".repeat(100_001), &l), Err(queue::QueueError::Invalid(_))));
    assert_eq!(queue.items()[2].text, "third", "a refused edit changes nothing");
    assert!(matches!(queue.edit(&card.id, "something else", &l), Err(queue::QueueError::Invalid(_))), "a continuation keeps its words");
    assert_eq!(queue.edit("gone", "x", &l), Ok(false));

    assert!(queue.move_to(&third.id, 0));
    assert_eq!(ids(&queue), [third.id.clone(), first.id.clone(), second.id.clone(), card.id.clone()]);
    assert!(queue.move_to(&third.id, 99), "past the end is the end");
    assert_eq!(ids(&queue), [first.id.clone(), second.id.clone(), card.id.clone(), third.id.clone()]);
    assert!(queue.move_to(&first.id, 1));
    assert_eq!(ids(&queue), [second.id.clone(), first.id.clone(), card.id.clone(), third.id.clone()]);
    assert!(!queue.move_to("gone", 0));
    assert_eq!(queue.items()[0].id, second.id, "the head is what starts next");
}

/// MC-523: a request that waited keeps where it was sent from, across an edit and a move.
#[test]
fn a_queued_request_keeps_where_it_was_sent_from() {
    use mighty_core::model::{RequestSource, RequestSourceKind};
    let l = common::ko();
    let mut queue = QueuedInputBuffer::new();
    let first = queue.add("first", vec![], None, false, false, &l).unwrap();
    let second = queue.add("second", vec![], None, false, false, &l).unwrap();
    let web = Some(RequestSource::named(RequestSourceKind::Web, "Chrome"));
    queue.sent_from(&second.id, web.clone());
    queue.sent_from("no such item", web.clone());
    assert_eq!(queue.items().iter().map(|i| i.source.clone()).collect::<Vec<_>>(), [None, web.clone()]);
    assert!(queue.remove(&first.id));
    assert_eq!(queue.items()[0].source, web);
}
