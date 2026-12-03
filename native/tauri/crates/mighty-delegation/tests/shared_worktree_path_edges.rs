//! Correctness regression tests for shared worktree path matching edge cases (Fix 2):
//! - Windows mixed-case drive letters & paths (`C:\...` vs `c:\...`), `\\?\` verbatim prefixes, and UNC paths must match so
//!   shared worktrees are never deleted out from under a continuation pane.
//! - `..` traversal must not pop a Windows drive root, bare roots (`C:\`, `/`) must never match, and sibling prefixes
//!   (`C:\wt\abc` vs `C:\wt\abc2`) must never collide.

use mighty_core::locale::Locale;
use mighty_core::model::{PaneWorktree, RunSession};
use mighty_delegation::pane_worktree::{discard_blocker, path_uses_worktree, shared_worktree_panes};

#[test]
fn windows_mixed_case_drive_and_verbatim_prefix_match_shared_worktree() {
    assert!(path_uses_worktree(r"c:\Users\Dev\.mightycode\worktrees\wt-1", r"C:\Users\Dev\.mightycode\worktrees\wt-1"));
    assert!(path_uses_worktree(
        r"\\?\C:\Users\Dev\.mightycode\worktrees\wt-1\packages\web",
        r"c:\users\dev\.mightycode\worktrees\wt-1"
    ));
    assert!(path_uses_worktree(
        r"C:/Users/Dev/.mightycode/worktrees/wt-1/",
        r"\\?\c:\Users\Dev\.mightycode\worktrees\wt-1"
    ));
    // Sibling prefix must NEVER collide.
    assert!(!path_uses_worktree(
        r"c:\Users\Dev\.mightycode\worktrees\wt-10",
        r"C:\Users\Dev\.mightycode\worktrees\wt-1"
    ));
    // `..` climbing past drive root must preserve the drive root and never falsely match another folder or root.
    assert!(!path_uses_worktree(r"C:\wt\..\..\other", r"C:\wt"));
    assert!(!path_uses_worktree(r"C:\Users\Dev\repo", r"C:\"));
    assert!(!path_uses_worktree(r"C:\Users\Dev\repo", r"\\?\C:\"));
    assert!(!path_uses_worktree("/Users/dev/repo", "/"));
}

#[test]
fn discard_blocker_protects_windows_worktree_with_mixed_case_continuation_pane() {
    let orig = RunSession {
        id: Some("pane-orig".into()),
        pane_worktree: Some(PaneWorktree {
            worktree_path: Some(r"C:\Users\Dev\.mightycode\worktrees\wt-alpha".into()),
            branch: Some("mighty/wt-alpha".into()),
            ..PaneWorktree::default()
        }),
        ..RunSession::default()
    };
    let cont = RunSession {
        id: Some("pane-cont".into()),
        working_folder: Some(r"\\?\c:\users\dev\.mightycode\worktrees\wt-alpha".into()),
        ..RunSession::default()
    };
    let sessions = [orig, cont];
    let shared = shared_worktree_panes(
        "pane-orig",
        r"C:\Users\Dev\.mightycode\worktrees\wt-alpha",
        sessions.iter(),
    );
    assert_eq!(shared, vec!["pane-cont".to_string()]);

    let locale = Locale::new("en");
    let blocker = discard_blocker("pane-orig", sessions.iter(), &[], &locale);
    assert!(blocker.is_some(), "shared Windows worktree with different drive case must block discard");
}
