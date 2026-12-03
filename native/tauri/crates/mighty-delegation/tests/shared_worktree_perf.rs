//! Performance & regression tests for MC-225 shared-worktree scanning (`mighty-delegation::pane_worktree`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mighty_core::model::{PaneWorktree, RunSession};
use mighty_delegation::pane_worktree::{path_uses_worktree, shared_worktree_panes};

struct CountingAlloc;

thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        TRACKING.with(|on| {
            if on.get() {
                ALLOC_COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        TRACKING.with(|on| {
            if on.get() {
                ALLOC_COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn count_allocs<R>(f: impl FnOnce() -> R) -> (R, usize) {
    ALLOC_COUNT.with(|c| c.set(0));
    TRACKING.with(|on| on.set(true));
    let out = f();
    TRACKING.with(|on| on.set(false));
    let count = ALLOC_COUNT.with(Cell::get);
    (out, count)
}

fn session_with_folder(id: &str, folder: &str) -> RunSession {
    RunSession {
        id: Some(id.to_string()),
        working_folder: Some(folder.to_string()),
        ..RunSession::default()
    }
}

#[test]
fn malformed_root_worktree_path_short_circuits_without_scanning_sessions() {
    let sessions: Vec<RunSession> =
        (0..1_000).map(|i| session_with_folder(&format!("pane-{i}"), &format!("/Users/dev/project-{i}"))).collect();

    for root in ["", "   ", "/", "//", "C:\\", "\\\\?\\C:\\"] {
        let (found, allocs) = count_allocs(|| shared_worktree_panes("origin", root, sessions.iter()));
        assert!(found.is_empty(), "root {root:?} must never match any session");
        assert!(
            allocs <= 8,
            "malformed root {root:?} must exit before scanning 1,000 sessions (got {allocs} allocs)"
        );
    }
}

#[test]
fn shared_worktree_panes_pre_normalizes_target_once_and_fast_paths_exact_matches() {
    let target = "/Users/dev/.mightycode/worktrees/wt-shared-1";
    let mut sessions: Vec<RunSession> = Vec::with_capacity(205);
    // 200 panes sharing the exact same worktree string (common MC-225 continuation pattern).
    for i in 0..200 {
        sessions.push(session_with_folder(&format!("same-{i}"), target));
    }
    // Plus nested subdir, sibling prefix (must NOT match), Windows-normalized match, and pane_worktree match.
    sessions.push(session_with_folder("nested", "/Users/dev/.mightycode/worktrees/wt-shared-1/packages/app"));
    sessions.push(session_with_folder("sibling", "/Users/dev/.mightycode/worktrees/wt-shared-10"));
    sessions.push(RunSession {
        id: Some("wt-holder".to_string()),
        pane_worktree: Some(PaneWorktree { worktree_path: Some(target.to_string()), ..PaneWorktree::default() }),
        ..RunSession::default()
    });
    sessions.push(session_with_folder("origin", target));

    let (found, allocs) = count_allocs(|| shared_worktree_panes("origin", target, sessions.iter()));
    assert_eq!(found.len(), 202, "expected 200 exact + 1 nested + 1 wt-holder");
    assert!(found.contains(&"nested".to_string()));
    assert!(found.contains(&"wt-holder".to_string()));
    assert!(!found.contains(&"sibling".to_string()));
    assert!(!found.contains(&"origin".to_string()));

    // Before pre-normalizing `worktree_path` + exact-match fast path, 204 sessions allocated ~12+ heap objects each (>2,400 allocs).
    // With pre-normalization + exact-match fast path, the 201 exact matches allocate only their returned ID strings (~202) plus
    // ~20 allocations for target + the 2 non-exact paths (~250 total).
    assert!(
        allocs < 400,
        "shared_worktree_panes should pre-normalize worktree_path once and fast-path exact matches (got {allocs} allocs)"
    );
}

#[test]
fn windows_and_posix_paths_keep_exact_semantics_with_cow_optimization() {
    assert!(path_uses_worktree(r"c:\Users\Dev\.mightycode\worktrees\WT-1\sub", r"\\?\C:\users\dev\.mightycode\worktrees\wt-1"));
    assert!(!path_uses_worktree(r"C:\Users\Dev\.mightycode\worktrees\wt-12", r"C:\Users\Dev\.mightycode\worktrees\wt-1"));
    assert!(path_uses_worktree(r"\\?\UNC\server\share\wt-1\dir", r"\\server\share\wt-1"));
    assert!(path_uses_worktree("/a/b/c/..", "/a/b"));
    assert!(!path_uses_worktree("/a/b/..", "/a/b"));
}
