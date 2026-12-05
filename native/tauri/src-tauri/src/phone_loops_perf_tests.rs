//! Performance regression tests for mobile loop digest short-circuiting and hot-path work avoidance.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mighty_core::model::{AppSnapshot, PaneWorktree, RunSession, Workspace};
use mighty_delegation::loops::{Check, CheckKind, Criterion, CriterionStatus, Level, LoopRecord, LoopState};
use serde_json::json;

use crate::phone_loops;

fn sample_loop(id: &str, pane: &str, workspace: &str, state: LoopState) -> LoopRecord {
    let mut rec = LoopRecord::draft(
        id.into(),
        pane,
        workspace,
        "Perf test",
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
fn digest_short_circuits_in_o1_when_loops_switch_is_off() {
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
        pane_worktree: Some(PaneWorktree { branch: Some("mighty/p1".into()), base_branch: Some("main".into()), ..PaneWorktree::default() }),
        ..RunSession::default()
    }));

    let mut records = vec![sample_loop("l1", "p1", "ws-1", LoopState::Running), sample_loop("l2", "p2", "ws-1", LoopState::Paused)];

    let progress_reads = AtomicUsize::new(0);
    let off_before = phone_loops::digest(false, &records, &snap, None, |_| {
        progress_reads.fetch_add(1, Ordering::SeqCst);
        Some(json!({ "step": "turn" }))
    });
    assert_eq!(progress_reads.load(Ordering::SeqCst), 0, "disabled switch must not inspect running loop progress");

    // Mutating records while disabled must not churn the digest or trigger spurious loopsRevision bumps.
    records[0].title = "Changed while disabled".into();
    records[0].cost_usd = 9.99;
    let off_after = phone_loops::digest(false, &records, &snap, None, |_| {
        progress_reads.fetch_add(1, Ordering::SeqCst);
        Some(json!({ "step": "check" }))
    });
    assert_eq!(off_before, off_after, "disabled digest stays stable regardless of hidden record mutations");
    assert_eq!(progress_reads.load(Ordering::SeqCst), 0);

    // Enabling the switch produces a distinct digest and reads progress only for visible running loops.
    let on_empty = phone_loops::digest(true, &[], &snap, None, |_| {
        progress_reads.fetch_add(1, Ordering::SeqCst);
        None
    });
    assert_ne!(off_before, on_empty, "enabled=true with empty list must still differ from enabled=false");

    let _on_active = phone_loops::digest(true, &records, &snap, None, |_| {
        progress_reads.fetch_add(1, Ordering::SeqCst);
        Some(json!({ "step": "check" }))
    });
    assert_eq!(progress_reads.load(Ordering::SeqCst), 1, "only the single visible Running loop reads progress");
}
