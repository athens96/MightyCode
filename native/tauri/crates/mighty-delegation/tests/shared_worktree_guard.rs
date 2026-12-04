//! MC-225: Shared worktree protection when a usage-limit continuation pane shares an existing worktree folder.

use mighty_core::locale::Locale;
use mighty_core::model::{PaneWorktree, RunSession};
use mighty_delegation::pane_worktree::{discard_blocker, path_uses_worktree, shared_worktree_panes};

fn session_with_worktree(id: &str, wt_path: &str) -> RunSession {
    RunSession {
        id: Some(id.into()),
        workspace_id: Some("ws1".into()),
        kind: Some("claude".into()),
        working_folder: Some(wt_path.into()),
        pane_worktree: Some(PaneWorktree {
            worktree_path: Some(wt_path.into()),
            branch: Some(format!("mighty/{id}")),
            base_branch: Some("main".into()),
            checkout: Some("/repo".into()),
            ..PaneWorktree::default()
        }),
        ..RunSession::default()
    }
}

fn continuation_pane(id: &str, working_folder: &str) -> RunSession {
    RunSession {
        id: Some(id.into()),
        workspace_id: Some("ws1".into()),
        kind: Some("claude".into()),
        working_folder: Some(working_folder.into()),
        ..RunSession::default()
    }
}

#[test]
fn path_uses_worktree_handles_exact_nested_and_prefix_collisions() {
    assert!(path_uses_worktree("/Users/a/.mightycode/worktrees/p1", "/Users/a/.mightycode/worktrees/p1"));
    assert!(path_uses_worktree("/Users/a/.mightycode/worktrees/p1/", "/Users/a/.mightycode/worktrees/p1"));
    assert!(path_uses_worktree("/Users/a/.mightycode/worktrees/p1/packages/app", "/Users/a/.mightycode/worktrees/p1"));
    assert!(path_uses_worktree("C:\\wt\\p1\\sub", "C:/wt/p1"));
    // Prefix collision must NOT match!
    assert!(!path_uses_worktree("/Users/a/.mightycode/worktrees/p10", "/Users/a/.mightycode/worktrees/p1"));
    assert!(!path_uses_worktree("/Users/a/.mightycode/worktrees/p1/../p2", "/Users/a/.mightycode/worktrees/p1"));
    assert!(!path_uses_worktree("/Users/a/project", "/"));
    assert!(!path_uses_worktree("", "/Users/a/.mightycode/worktrees/p1"));
}

#[test]
fn discard_blocker_refuses_while_continuation_pane_shares_worktree_and_allows_once_closed() {
    let locale = Locale::new("ko");
    let orig = session_with_worktree("pane-orig", "/wt/pane-orig");
    let peer = continuation_pane("pane-next", "/wt/pane-orig");
    let unrelated = continuation_pane("pane-other", "/wt/pane-orig2");

    let shared = shared_worktree_panes("pane-orig", "/wt/pane-orig", [&orig, &peer, &unrelated]);
    assert_eq!(shared, vec!["pane-next".to_string()]);

    let blocked = discard_blocker("pane-orig", [&orig, &peer, &unrelated], &[], &locale);
    assert!(blocked.is_some(), "original worktree pane cannot be discarded while continuation pane uses it");
    assert!(blocked.unwrap().contains('1'));

    // Once the continuation pane is closed, discard is allowed again.
    let unblocked = discard_blocker("pane-orig", [&orig, &unrelated], &[], &locale);
    assert!(unblocked.is_none());
}

/// The worktree bar's own terminal is a pane in the worktree too: it never keeps the worktree from being discarded.
#[test]
fn a_terminal_in_the_worktree_does_not_share_it() {
    let own = RunSession {
        id: Some("pane-a".into()),
        kind: Some("claude".into()),
        working_folder: Some("/wt/pane-a".into()),
        pane_worktree: Some(PaneWorktree { worktree_path: Some("/wt/pane-a".into()), ..PaneWorktree::default() }),
        ..RunSession::default()
    };
    let terminal = RunSession {
        id: Some("shell-1".into()),
        kind: Some("shell".into()),
        working_folder: Some("/wt/pane-a".into()),
        ..RunSession::default()
    };
    assert_eq!(discard_blocker("pane-a", [&own, &terminal], &[], &Locale::new("en")), None);
}
