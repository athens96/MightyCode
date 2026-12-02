//! Correctness (edge-case) regression tests for Rust live-progress extraction:
//! 1. Empty/missing session IDs are filtered out so unparseable push messages are never emitted.
//! 2. Stale all-completed `todo_progress` from a prior resumed turn is ignored when a new turn has just
//!    started (no current activity and zero activity entries since the last user message).
//! 3. `todo_metrics` bounds its scan at 1000 items to match the capped `total` (preventing `completed > total`).

use mighty_core::model::{AgentActivity, LogEntry, RunSession, TodoItem, TodoProgress, Workspace};
use mighty_remote::push::progress::{self, PHASE_STARTING};

#[test]
fn extract_progress_snapshots_skips_empty_ids_and_ignores_stale_completed_todos_on_new_turn() {
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("mightycode".into()), ..Workspace::default() }];

    let missing_id = RunSession {
        id: None,
        workspace_id: Some("ws-1".into()),
        status: Some("running".into()),
        ..RunSession::default()
    };
    let empty_id = RunSession {
        id: Some(String::new()),
        workspace_id: Some("ws-1".into()),
        status: Some("running".into()),
        ..RunSession::default()
    };

    // Resumed session starting Turn 2: Turn 1's todos are still 100% completed, user just sent a new prompt,
    // and no tool activity has happened in Turn 2 yet.
    let stale_resumed_turn = RunSession {
        id: Some("pane-resumed".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 1".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        current_activity: None,
        logs: Some(vec![
            LogEntry::new("l1".into(), "assistant", "Done with turn 1".into(), "t1".into(), None),
            LogEntry::new("l2".into(), "user", "Start turn 2".into(), "t2".into(), None),
        ]),
        todo_progress: Some(TodoProgress {
            run_id: Some("run-1".into()),
            items: Some(vec![
                TodoItem { content: Some("Old step 1".into()), status: Some("completed".into()), active_form: None, id: None },
                TodoItem { content: Some("Old step 2".into()), status: Some("completed".into()), active_form: None, id: None },
                TodoItem { content: Some("Old step 3".into()), status: Some("completed".into()), active_form: None, id: None },
            ]),
        }),
        ..RunSession::default()
    };

    // Active turn that HAS done work and just finished its 3/3 checklist right before wrapping up.
    let active_finishing_turn = RunSession {
        id: Some("pane-finishing".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 2".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        current_activity: Some(AgentActivity {
            id: "a1".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            state: "running".into(),
            summary: "git commit summary".into(),
            tool_name: Some("Bash".into()),
            output: None,
            duration_ms: None,
        }),
        todo_progress: stale_resumed_turn.todo_progress.clone(),
        ..RunSession::default()
    };

    // Oversized todo list (>1000 items): `total` and `step` must stay bounded within 1..=1000.
    let mut big_items = Vec::with_capacity(1200);
    for i in 0..1200 {
        big_items.push(TodoItem {
            content: Some(format!("Step {i}")),
            status: Some(if i < 1100 { "completed" } else { "pending" }.into()),
            active_form: None,
            id: None,
        });
    }
    let oversized_todos = RunSession {
        id: Some("pane-big".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 3".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        current_activity: Some(AgentActivity {
            id: "a2".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            state: "running".into(),
            summary: "Editing file".into(),
            tool_name: Some("Edit".into()),
            output: None,
            duration_ms: None,
        }),
        todo_progress: Some(TodoProgress { run_id: Some("run-big".into()), items: Some(big_items) }),
        ..RunSession::default()
    };

    let snapshots = progress::extract_progress_snapshots(
        &[&missing_id, &empty_id, &stale_resumed_turn, &active_finishing_turn, &oversized_todos],
        &workspaces,
        &|_| false,
    );

    // Empty/missing IDs must be filtered out completely.
    assert_eq!(snapshots.len(), 3);
    assert_eq!(snapshots[0].session_id, "pane-resumed");
    assert_eq!(snapshots[1].session_id, "pane-finishing");
    assert_eq!(snapshots[2].session_id, "pane-big");

    // Fresh Turn 2 must start at PHASE_STARTING (10%), NOT stale 3/3 (95%).
    let p_resumed = snapshots[0].progress.as_ref().expect("progress present");
    assert_eq!(p_resumed.phase, PHASE_STARTING);
    assert_eq!(p_resumed.percent, 10);
    assert_eq!(p_resumed.step, None);
    assert_eq!(p_resumed.total, None);

    // Active turn finishing its own checklist still keeps 3/3 (95%).
    let p_finishing = snapshots[1].progress.as_ref().expect("progress present");
    assert_eq!(p_finishing.step, Some(3));
    assert_eq!(p_finishing.total, Some(3));
    assert_eq!(p_finishing.percent, 95);

    // Oversized todo list caps total at 1000 and step <= total.
    let p_big = snapshots[2].progress.as_ref().expect("progress present");
    assert_eq!(p_big.total, Some(1000));
    assert!(p_big.step.unwrap() <= 1000);
}
