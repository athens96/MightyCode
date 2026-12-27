//! v0.7.0 host-side loop security & usability verification tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;

use mighty_core::automation::condition::{Condition, Op, first_miss};
use mighty_core::automation::spec::{TriggerSource, event_matches};
use mighty_core::automation::watch::prompt_with_event;
use mighty_core::model::{
    AppSnapshot, KeptPaneWorktree, PaneBot, PaneWorktree, RemoteWorkspaceReference, RunSession, SshWorkspaceRef, Workspace,
};
use mighty_delegation::loops::{LoopAgentNote, LoopRecord, LoopState, command_criterion, normalize_criteria};
use mighty_delegation::mighty_yaml::load_from_folder;
use serde_json::json;

use crate::automation::chain::app_event;
use crate::bot::route_ask_to_active_loop;
use crate::editor::resolve_reference_target;
use crate::files::reference_root_in_snapshot;
use crate::loops::{
    Store, StoreCell, accepts_agent_notes, build_loop_event_payload, ignored_verify_files, judge_prompt_with_secrets, merge_agent_notes,
    resolve_worktree_secrets, sanitize_agent_note_with_secrets, sanitize_note_with_secrets, scan_local_file, strip_steering, valid_loop_id,
};
use crate::repo_tasks::{PaneTarget, parse_pane_target, resolve_target_in_snapshot};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!("mighty-v070-{tag}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn valid_loop_id_rejects_path_traversal_and_special_chars() {
    assert!(valid_loop_id("loop-abc_123"));
    assert!(valid_loop_id("379f68e3-8365-460b-b7cf-085f5cae92df"));
    assert!(!valid_loop_id(""));
    assert!(!valid_loop_id("../escape"));
    assert!(!valid_loop_id("sub/dir"));
    assert!(!valid_loop_id("sub\\dir"));
    assert!(!valid_loop_id(".hidden"));
    assert!(!valid_loop_id("bad id with spaces"));
}

#[test]
fn scan_local_file_skips_symlinks_and_hashes_normal_files() {
    let dir = TempDir::new("scan-in");
    let outside = TempDir::new("scan-out");
    let secret_outside = outside.path().join("secret.test.ts");
    std::fs::write(&secret_outside, "it('outside', () => {});").unwrap();

    let normal = dir.path().join("app.test.ts");
    std::fs::write(&normal, "it('one', () => {});\nit('two', () => {});\n").unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&secret_outside, dir.path().join("linked.test.ts")).unwrap();
    }

    let root = std::fs::canonicalize(dir.path()).unwrap();
    let ok = scan_local_file(dir.path(), &root, "app.test.ts", false).expect("normal test file scanned");
    assert_eq!(ok.tests, 2);
    assert!(!ok.hash.is_empty());

    #[cfg(unix)]
    {
        // MC-245: a link out of the folder is never read; it is marked by where it points, so adding it still shows to the guard.
        let linked = scan_local_file(dir.path(), &root, "linked.test.ts", false).expect("an outside link is not invisible");
        assert_eq!(linked.tests, 0, "the outside file's content must not be read");
        let read_outside =
            scan_local_file(outside.path(), &std::fs::canonicalize(outside.path()).unwrap(), "secret.test.ts", false).unwrap();
        assert_ne!(linked.hash, read_outside.hash, "the mark is not the outside file's");
        assert!(scan_local_file(dir.path(), &root, "linked.test.ts", true).is_none(), "an outside link is never counted");
    }

    assert!(scan_local_file(dir.path(), &root, "../escape.test.ts", false).is_none(), "parent traversal path must be rejected");
}

#[test]
fn strip_steering_removes_extended_instruction_files_and_all_symlinks() {
    let dir = TempDir::new("strip");
    std::fs::write(dir.path().join("CLAUDE.md"), "steer").unwrap();
    std::fs::write(dir.path().join("GEMINI.md"), "steer").unwrap();
    std::fs::write(dir.path().join(".windsurfrules"), "steer").unwrap();
    std::fs::write(dir.path().join(".clinerules"), "steer").unwrap();
    std::fs::write(dir.path().join(".aider.conf.yml"), "steer").unwrap();
    std::fs::create_dir_all(dir.path().join(".gemini")).unwrap();
    std::fs::write(dir.path().join(".gemini/settings.json"), "{}").unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc/hosts", dir.path().join("src/sneaky_link")).unwrap();
    }

    strip_steering(dir.path()).unwrap();

    assert!(!dir.path().join("CLAUDE.md").exists());
    assert!(!dir.path().join("GEMINI.md").exists());
    assert!(!dir.path().join(".windsurfrules").exists());
    assert!(!dir.path().join(".clinerules").exists());
    assert!(!dir.path().join(".aider.conf.yml").exists());
    assert!(!dir.path().join(".gemini").exists());
    #[cfg(unix)]
    assert!(std::fs::symlink_metadata(dir.path().join("src/sneaky_link")).is_err(), "symlinks must be stripped");
    assert!(dir.path().join("src/main.rs").exists(), "regular source files remain");
}

#[test]
fn judge_prompt_redacts_worktree_env_secrets() {
    let criteria = normalize_criteria(vec![command_criterion("Run API tests", "npm test")]).unwrap();
    let mut rec =
        LoopRecord::draft("loop-secret".into(), "pane-1", "ws-1", "Use token SUPER_SECRET_TOKEN_987654 in test fixture", criteria);
    rec.state = LoopState::Running;
    let diff = "+const key = 'SUPER_SECRET_TOKEN_987654';\n";
    let secrets = vec!["SUPER_SECRET_TOKEN_987654".to_string()];

    let prompt = judge_prompt_with_secrets(&rec, "codex", diff, "en", &secrets);
    assert!(!prompt.contains("SUPER_SECRET_TOKEN_987654"), "worktree secret must be redacted from judge prompt");
}

#[test]
fn merge_agent_notes_deduplicates_and_preserves_delivered_flag() {
    let driver = vec![LoopAgentNote {
        id: "n1".into(),
        at: "2026-12-04T09:00:00Z".into(),
        from: "@bot-a".into(),
        from_pane_id: None,
        text: "first".into(),
        delivered: true,
    }];
    let live = vec![
        LoopAgentNote {
            id: "n1".into(),
            at: "2026-12-04T09:00:00Z".into(),
            from: "@bot-a".into(),
            from_pane_id: None,
            text: "first".into(),
            delivered: false,
        },
        LoopAgentNote {
            id: "n2".into(),
            at: "2026-12-04T09:01:00Z".into(),
            from: "@bot-b".into(),
            from_pane_id: Some("p-b".into()),
            text: "second".into(),
            delivered: false,
        },
    ];

    let merged = merge_agent_notes(&driver, &live);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].id, "n1");
    assert!(merged[0].delivered, "delivered=true from driver must not revert to false");
    assert_eq!(merged[1].id, "n2");
    assert!(!merged[1].delivered);
}

fn sample_loop(id: &str, goal: &str) -> LoopRecord {
    let criteria = normalize_criteria(vec![command_criterion("tests", "npm test")]).unwrap();
    let pane = format!("pane-{id}");
    LoopRecord::draft(id.into(), &pane, "ws-1", goal, criteria)
}

#[test]
fn store_cell_never_overwrites_newer_state_with_stale_flush_and_keeps_reads_unblocked() {
    let dir = TempDir::new("store-order");
    let file = dir.path().join("loops.json");
    let cell = StoreCell::default();

    // Edit 1 completes in memory (rev 1) before flushing.
    let (_, rev1) = cell.edit_state(&file, true, |s| {
        s.enabled = false;
        s.loops.push(sample_loop("old", "older state"));
        ((), true)
    });
    assert_eq!(rev1, Some(1));

    // Edit 2 mutates to a newer state (rev 2) and flushes to disk first.
    let (_, rev2) = cell.edit_state(&file, true, |s| {
        s.enabled = true;
        s.loops.push(sample_loop("new", "newer state"));
        ((), true)
    });
    assert_eq!(rev2, Some(2));
    cell.flush(&file, 2);

    // Delayed flush from edit 1 must NOT overwrite rev 2 on disk.
    cell.flush(&file, 1);
    let on_disk: Store = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(on_disk.enabled);
    assert_eq!(on_disk.loops.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), vec!["old", "new"]);

    // While a disk write holds the write lock (simulating slow fsync), status reads stay unblocked.
    let write_guard = cell.lock_write_for_test();
    let count = cell.with_state(&file, false, |s| (s.loops.len(), false));
    assert_eq!(count, 2);
    drop(write_guard);

    // A subsequent edit (rev 3) persists cleanly after the write lock is released.
    cell.with_state(&file, true, |s| {
        s.loops.push(sample_loop("third", "latest state"));
        ((), true)
    });
    let final_disk: Store = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(final_disk.loops.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), vec!["old", "new", "third"]);
}

#[test]
fn store_cell_concurrent_writers_persist_exact_latest_state() {
    let dir = TempDir::new("store-race");
    let file = Arc::new(dir.path().join("loops.json"));
    let cell = Arc::new(StoreCell::default());
    let threads = 8usize;
    let per_thread = 10usize;
    let barrier = Arc::new(Barrier::new(threads));

    let mut handles = Vec::with_capacity(threads);
    for t in 0..threads {
        let cell = Arc::clone(&cell);
        let file = Arc::clone(&file);
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            for i in 0..per_thread {
                let id = format!("t{t}-{i}");
                cell.with_state(&file, true, |s| {
                    s.enabled = true;
                    s.loops.push(sample_loop(&id, "concurrent"));
                    ((), true)
                });
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let expected_ids: Vec<String> = cell.with_state(&file, false, |s| (s.loops.iter().map(|l| l.id.clone()).collect(), false));
    let on_disk: Store = serde_json::from_slice(&std::fs::read(file.as_ref()).unwrap()).unwrap();
    let disk_ids: Vec<String> = on_disk.loops.iter().map(|l| l.id.clone()).collect();
    assert_eq!(expected_ids.len(), threads * per_thread);
    assert_eq!(disk_ids, expected_ids, "final loops.json on disk must match exact latest in-memory store");
}

#[test]
fn ask_bot_active_loop_routing_never_deadlocks_non_reentrant_view_mutex() {
    let dir = TempDir::new("ask-bot-lock");
    let file = dir.path().join("loops.json");
    let cell = Arc::new(StoreCell::default());

    let mut active = sample_loop("loop-live", "Ship v0.7.0");
    active.pane_id = "pane-bot".into();
    active.state = LoopState::Running;
    active.bot = Some("loopbot".into());
    cell.with_state(&file, true, |s| {
        s.enabled = true;
        s.loops.push(active);
        ((), true)
    });

    let mut snapshot = AppSnapshot::default();
    snapshot.workspaces_mut().push(Workspace {
        id: Some("ws-1".into()),
        name: Some("app".into()),
        path: Some("/tmp/app".into()),
        ..Default::default()
    });
    snapshot.sessions_mut().push(Arc::new(RunSession {
        id: Some("pane-caller".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Reviewer".into()),
        ..Default::default()
    }));
    snapshot.sessions_mut().push(Arc::new(RunSession {
        id: Some("pane-bot".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Loop · Ship v0.7.0".into()),
        bot: Some(PaneBot { handle: "loopbot".into(), ..Default::default() }),
        ..Default::default()
    }));
    // Non-reentrant `std::sync::Mutex` mirrors `Host::view()`: holding its guard across `may_ask` or `post_note` deadlocks.
    let view = Arc::new(Mutex::new(snapshot));

    let (tx, rx) = std::sync::mpsc::channel();
    let view_t = Arc::clone(&view);
    let cell_t = Arc::clone(&cell);
    let file_t = file.clone();
    std::thread::spawn(move || {
        let res = route_ask_to_active_loop(
            "@loopbot",
            || view_t.lock().unwrap().bot_pane("@loopbot").map(|p| p.id().to_string()),
            |pane| {
                cell_t.with_state(&file_t, false, |s| {
                    (
                        s.loops
                            .iter()
                            .find(|r| r.pane_id == pane && matches!(r.state, LoopState::Running | LoopState::Paused))
                            .map(|r| r.id.clone()),
                        false,
                    )
                })
            },
            || {
                // Mirrors `may_ask`: re-acquires the same non-reentrant view mutex on the same thread.
                let guard = view_t.lock().unwrap();
                assert!(guard.bot_pane("@loopbot").is_some());
                assert!(guard.session("pane-caller").is_some());
                Ok(())
            },
            |pane, loop_id| {
                // Mirrors `caller_and_title` + `post_agent_note` + `status_for_agent`: re-acquires view mutex again.
                let (from, title) = {
                    let guard = view_t.lock().unwrap();
                    let from = guard.session("pane-caller").map(|p| p.title().to_string()).unwrap_or_default();
                    let title = guard.session(pane).map(|p| p.title().to_string());
                    (from, title)
                };
                let updated = cell_t.with_state(&file_t, true, |s| {
                    let rec = s.loops.iter_mut().find(|r| r.id == loop_id).unwrap();
                    rec.push_agent_note(
                        "n-1".into(),
                        &from,
                        Some("pane-caller".into()),
                        "Backend API ready",
                        "2026-12-04T11:50:00Z".into(),
                    );
                    (rec.clone(), true)
                });
                let _status_view = view_t.lock().unwrap();
                Ok((updated.id.clone(), title, json!(updated.status_summary())))
            },
        );
        let _ = tx.send(res);
    });

    let answer = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("ask_bot active-loop path must never deadlock on non-reentrant view mutex")
        .expect("active loop should handle ask_bot directly");
    assert_eq!(answer["deliveredToLoop"], json!(true));
    assert_eq!(answer["loopId"], json!("loop-live"));
    assert_eq!(answer["bot"], json!("@loopbot"));
    assert_eq!(answer["next"], json!("bot_answer"));
    assert_eq!(answer["loopStatus"]["unreadNotes"], json!(1));

    // When `may_ask` refuses, no note is delivered and the refusal message is returned.
    let refused = route_ask_to_active_loop(
        "@loopbot",
        || view.lock().unwrap().bot_pane("@loopbot").map(|p| p.id().to_string()),
        |_| Some("loop-live".into()),
        || Err("Over daily budget".into()),
        |_, _| panic!("post_note must not be called when may_ask refuses"),
    )
    .expect("refusal should be returned");
    assert_eq!(refused["refused"], json!("Over daily budget"));
    assert!(refused.get("deliveredToLoop").is_none());

    // When the target bot has no active loop, returns None so `ask_bot` falls through to normal `ask`.
    let normal = route_ask_to_active_loop(
        "@loopbot",
        || view.lock().unwrap().bot_pane("@loopbot").map(|p| p.id().to_string()),
        |_| None,
        || panic!("may_ask in loop route must not run for non-loop bots"),
        |_, _| panic!("post_note must not run for non-loop bots"),
    );
    assert!(normal.is_none());
}

#[test]
fn post_agent_note_redacts_worktree_env_secrets_and_strips_bidi() {
    let secrets = vec!["CUSTOM_WT_SECRET_XYZ_999".to_string()];
    let cleaned = sanitize_agent_note_with_secrets(
        "deploy ready with \u{202E}CUSTOM_WT_SECRET_XYZ_999 and sk-ant-api03-1234567890abcdef1234567890abcdef",
        &secrets,
    );
    assert!(!cleaned.contains("CUSTOM_WT_SECRET_XYZ_999"), "workspace worktree.env secret must be redacted");
    assert!(!cleaned.contains("1234567890abcdef"), "generic API key must be redacted");
    assert!(!cleaned.contains('\u{202E}'), "Bidi override character must be stripped");
}

/// MC-245: an invisible character inside a secret must not carry it past the redaction (the clean-up drops the
/// character, which used to join the secret back together after the redaction had already run).
#[test]
fn a_secret_split_by_an_invisible_character_is_still_redacted_in_a_note_and_its_sender() {
    let secrets = vec!["CUSTOM_WT_SECRET_XYZ_999".to_string()];
    for raw in [
        "token CUSTOM_WT_\u{200B}SECRET_XYZ_999 here",
        "token CUSTOM_WT_\u{00AD}SECRET_XYZ_999 here",
        "token C\u{200B}USTOM_WT_SECRET_XYZ_99\u{2060}9 here",
    ] {
        let cleaned = sanitize_agent_note_with_secrets(raw, &secrets);
        assert_eq!(cleaned, "token [redacted] here", "{raw:?}");
        let from = sanitize_note_with_secrets(raw, &secrets, mighty_delegation::loops::MAXIMUM_AGENT_NOTE_FROM_CHARS);
        assert!(!from.contains("CUSTOM_WT_SECRET_XYZ_999"), "sender name {from:?}");
    }
    // A generic key split the same way is caught too, and the length cap still holds.
    let key = sanitize_agent_note_with_secrets("key sk-ant-api03-1234567890abc\u{200B}def1234567890abcdef", &secrets);
    assert!(!key.contains("1234567890abcdef"), "{key:?}");
    let long = sanitize_agent_note_with_secrets(&"é".repeat(mighty_delegation::loops::MAXIMUM_AGENT_NOTE_CHARS + 50), &secrets);
    assert_eq!(long.chars().count(), mighty_delegation::loops::MAXIMUM_AGENT_NOTE_CHARS);
}

#[test]
fn repo_tasks_explicit_null_pane_id_targets_main_workspace_even_when_loop_bot_is_active() {
    let main_dir = TempDir::new("main-project");
    let wt_dir = TempDir::new("bot-worktree");

    let mut snapshot =
        AppSnapshot { active_workspace_id: Some("ws-1".into()), active_session_id: Some("pane-bot".into()), ..Default::default() };
    snapshot.workspaces_mut().push(Workspace {
        id: Some("ws-1".into()),
        name: Some("main-app".into()),
        path: Some(main_dir.path().to_string_lossy().into_owned()),
        ..Default::default()
    });
    snapshot.sessions_mut().push(Arc::new(RunSession {
        id: Some("pane-bot".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Loop · Release".into()),
        pane_worktree: Some(PaneWorktree {
            worktree_path: Some(wt_dir.path().to_string_lossy().into_owned()),
            branch: Some("mighty/loop-bot".into()),
            base_branch: Some("main".into()),
            ..Default::default()
        }),
        ..Default::default()
    }));

    // Explicit `paneId: null` (from LoopFinish "릴리즈 작업 실행") must resolve to the main workspace folder, NOT the bot worktree.
    let null_args = json!({ "workspaceId": "ws-1", "paneId": null });
    let explicit_null = parse_pane_target(&null_args);
    assert_eq!(explicit_null, PaneTarget::WorkspaceRoot);
    let main_target = resolve_target_in_snapshot(&snapshot, Some("ws-1"), explicit_null).expect("main target resolved");
    assert_eq!(main_target.target_folder, main_dir.path());
    assert_eq!(main_target.pane_id, None);
    assert!(main_target.pane_worktree.is_none());

    // Explicit `paneId: "pane-bot"` still resolves to the bot's worktree.
    let pane_args = json!({ "workspaceId": "ws-1", "paneId": "pane-bot" });
    let explicit_pane = parse_pane_target(&pane_args);
    assert_eq!(explicit_pane, PaneTarget::Pane("pane-bot"));
    let wt_target = resolve_target_in_snapshot(&snapshot, Some("ws-1"), explicit_pane).expect("worktree target resolved");
    assert_eq!(wt_target.target_folder, wt_dir.path());
    assert_eq!(wt_target.pane_id.as_deref(), Some("pane-bot"));

    // Legacy omitted `paneId` keeps fallback to `active_session_id`.
    let omitted_args = json!({ "workspaceId": "ws-1" });
    let omitted = parse_pane_target(&omitted_args);
    assert_eq!(omitted, PaneTarget::Active);
    let active_target = resolve_target_in_snapshot(&snapshot, Some("ws-1"), omitted).expect("active fallback resolved");
    assert_eq!(active_target.target_folder, wt_dir.path());
}

#[test]
fn scan_local_file_matches_mark_hash_on_oversized_file_bounds_sparse_dos_and_rejects_fifo() {
    let dir = TempDir::new("scan-hardening");
    let root = std::fs::canonicalize(dir.path()).unwrap();

    // 1. Oversized (> 1 MiB) regular test file must match `loops::mark`'s 24-hex-char SHA-256 prefix format.
    let big_bytes = vec![b'a'; 1_100_000];
    std::fs::write(dir.path().join("big.test.ts"), &big_bytes).unwrap();
    let expected = mighty_delegation::loops::mark("big.test.ts", &big_bytes);
    let scanned = scan_local_file(dir.path(), &root, "big.test.ts", false).expect("oversized file scanned");
    assert_eq!(scanned.hash.len(), 24, "oversized hash must match 24-hex-char mark format");
    assert_eq!(scanned.hash, expected.hash);

    // 2. Huge sparse file (> 64 MiB cap) hashes quickly via bounded read and reflects size changes.
    let sparse_path = dir.path().join("sparse.test.ts");
    {
        let f = std::fs::File::create(&sparse_path).unwrap();
        f.set_len(70 * 1024 * 1024).unwrap();
    }
    let mark_70m = scan_local_file(dir.path(), &root, "sparse.test.ts", false).expect("sparse 70 MiB scanned");
    assert_eq!(mark_70m.hash.len(), 24);
    {
        let f = std::fs::OpenOptions::new().write(true).open(&sparse_path).unwrap();
        f.set_len(71 * 1024 * 1024).unwrap();
    }
    let mark_71m = scan_local_file(dir.path(), &root, "sparse.test.ts", false).expect("sparse 71 MiB scanned");
    assert_ne!(mark_70m.hash, mark_71m.hash, "size change past cap must still alter hash");

    // 3. Non-regular special file (Unix domain socket) at a test path must be rejected immediately without blocking.
    #[cfg(unix)]
    {
        let sock = dir.path().join("sock.test.ts");
        if let Ok(_listener) = std::os::unix::net::UnixListener::bind(&sock) {
            let dir_path = dir.path().to_path_buf();
            let root_path = root.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let res = scan_local_file(&dir_path, &root_path, "sock.test.ts", false);
                let _ = tx.send(res);
            });
            let res = rx.recv_timeout(Duration::from_secs(2)).expect("special file must never block scan_local_file");
            assert!(res.is_none(), "non-regular special file must not be hashed as a regular file");
        } else {
            mighty_test_skip::skipped!("the socket part: no socket could be made here");
        }
    }
}

#[test]
fn accepts_agent_notes_allows_only_running_and_paused_loops() {
    assert!(accepts_agent_notes(LoopState::Running));
    assert!(accepts_agent_notes(LoopState::Paused));
    assert!(!accepts_agent_notes(LoopState::Draft), "unstarted draft loop must refuse notes");
    assert!(!accepts_agent_notes(LoopState::Passed));
    assert!(!accepts_agent_notes(LoopState::Failed));
    assert!(!accepts_agent_notes(LoopState::Stopped));
}

#[test]
fn post_agent_note_uses_cached_live_worktree_secrets_without_disk_fallback() {
    let cached = vec!["LIVE_SECRET_1".to_string(), "LIVE_SECRET_2".to_string()];
    let resolved = resolve_worktree_secrets(Some(&cached), || panic!("running loop must use cached Live secrets without hitting disk"));
    assert_eq!(resolved, cached);

    let mut fallback_calls = 0usize;
    let paused_resolved = resolve_worktree_secrets(None, || {
        fallback_calls += 1;
        vec!["PAUSED_SECRET".to_string()]
    });
    assert_eq!(fallback_calls, 1);
    assert_eq!(paused_resolved, vec!["PAUSED_SECRET".to_string()]);
}

#[test]
fn reference_root_falls_back_to_main_workspace_after_merged_bot_pane_is_removed() {
    let main_dir = TempDir::new("ref-main");
    let wt_dir = TempDir::new("ref-wt");
    let kept_unmerged_dir = TempDir::new("ref-kept-unmerged");
    let kept_merged_dir = TempDir::new("ref-kept-merged");

    let mut snapshot = AppSnapshot::default();
    snapshot.workspaces_mut().push(Workspace {
        id: Some("ws-local".into()),
        name: Some("main-app".into()),
        path: Some(main_dir.path().to_string_lossy().into_owned()),
        kept_pane_worktrees: Some(vec![
            KeptPaneWorktree {
                session_id: Some("pane-kept-open".into()),
                worktree: Some(PaneWorktree {
                    worktree_path: Some(kept_unmerged_dir.path().to_string_lossy().into_owned()),
                    base_branch: Some("develop".into()),
                    merged_commit: None,
                    ..Default::default()
                }),
                ..Default::default()
            },
            KeptPaneWorktree {
                session_id: Some("pane-kept-merged".into()),
                worktree: Some(PaneWorktree {
                    worktree_path: Some(kept_merged_dir.path().to_string_lossy().into_owned()),
                    base_branch: Some("develop".into()),
                    merged_commit: Some("7ca7005f61a4".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ]),
        ..Default::default()
    });
    snapshot.workspaces_mut().push(Workspace {
        id: Some("ws-remote".into()),
        name: Some("remote-app".into()),
        path: Some(main_dir.path().to_string_lossy().into_owned()),
        remote: Some(RemoteWorkspaceReference {
            connection_id: Some("c1".into()),
            workspace_id: Some("rw1".into()),
            host_name: Some("other".into()),
            version: 2,
            mirror: false,
        }),
        ..Default::default()
    });
    snapshot.workspaces_mut().push(Workspace {
        id: Some("ws-ssh".into()),
        name: Some("ssh-app".into()),
        path: Some(main_dir.path().to_string_lossy().into_owned()),
        ssh: Some(SshWorkspaceRef { machine: "m1".into(), dir: "/srv/app".into(), host: "devbox".into() }),
        ..Default::default()
    });
    snapshot.sessions_mut().push(Arc::new(RunSession {
        id: Some("pane-open".into()),
        workspace_id: Some("ws-local".into()),
        working_folder: Some(wt_dir.path().to_string_lossy().into_owned()),
        ..Default::default()
    }));

    // 1. Live bot pane still resolves to its worktree folder.
    assert_eq!(
        reference_root_in_snapshot(&snapshot, &json!({ "paneId": "pane-open", "workspaceId": "ws-local" })),
        Some(wt_dir.path().to_string_lossy().into_owned()),
    );

    // 2. Merged & cleaned-up bot pane (removed from sessions) falls back to the main project workspace folder.
    assert_eq!(
        reference_root_in_snapshot(&snapshot, &json!({ "paneId": "pane-deleted-after-merge", "workspaceId": "ws-local" })),
        Some(main_dir.path().to_string_lossy().into_owned()),
    );

    // 3. Closed but unmerged kept worktree still opens in its kept worktree folder; once merged, opens in main project.
    assert_eq!(
        reference_root_in_snapshot(&snapshot, &json!({ "paneId": "pane-kept-open", "workspaceId": "ws-local" })),
        Some(kept_unmerged_dir.path().to_string_lossy().into_owned()),
    );
    assert_eq!(
        reference_root_in_snapshot(&snapshot, &json!({ "paneId": "pane-kept-merged", "workspaceId": "ws-local" })),
        Some(main_dir.path().to_string_lossy().into_owned()),
    );

    // 4. A live remote or SSH pane must never preview the local file at a matching path.
    for workspace in ["ws-remote", "ws-ssh"] {
        let pane = format!("pane-{workspace}");
        snapshot.sessions_mut().push(Arc::new(RunSession {
            id: Some(pane.clone()),
            workspace_id: Some(workspace.into()),
            working_folder: Some(wt_dir.path().to_string_lossy().into_owned()),
            ..Default::default()
        }));
        assert_eq!(reference_root_in_snapshot(&snapshot, &json!({ "paneId": pane })), None);
    }

    // 5. Remote, SSH, and omitted-workspace closed panes remain refused.
    assert_eq!(reference_root_in_snapshot(&snapshot, &json!({ "paneId": "pane-gone", "workspaceId": "ws-remote" })), None);
    assert_eq!(reference_root_in_snapshot(&snapshot, &json!({ "paneId": "pane-gone", "workspaceId": "ws-ssh" })), None);
    assert_eq!(reference_root_in_snapshot(&snapshot, &json!({ "paneId": "pane-gone" })), None);
}

#[test]
fn resolve_reference_target_opens_relative_and_remapped_deleted_worktree_links_but_blocks_escape() {
    let main_dir = TempDir::new("resolve-main");
    let outside_dir = TempDir::new("resolve-outside");
    let src_dir = main_dir.path().join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::write(src_dir.join("release.ts"), "export const version = '0.7.0';\n").unwrap();
    let outside_file = outside_dir.path().join("secret.txt");
    std::fs::write(&outside_file, "do-not-open").unwrap();

    let root = main_dir.path().to_string_lossy().into_owned();
    let deleted_wt = format!("{}/worktrees/bot-pane-1", outside_dir.path().to_string_lossy());

    // 1. Relative file reference inside final report resolves directly under main workspace.
    let rel = resolve_reference_target("src/release.ts:42", &root, None, Some(&deleted_wt)).expect("relative file resolves");
    assert_eq!(rel.relative_path, "src/release.ts");
    assert_eq!(rel.line, Some(42));

    // 2. Absolute path and file:// link pointing to the deleted bot worktree remap into main workspace.
    let abs_deleted = format!("{deleted_wt}/src/release.ts:18");
    let remapped = resolve_reference_target(&abs_deleted, &root, None, Some(&deleted_wt)).expect("deleted worktree path remaps");
    assert_eq!(remapped.relative_path, "src/release.ts");
    assert_eq!(remapped.line, Some(18));

    // A file URI's path starts with `/`: `file:///C:/...` on Windows, `file:///Users/...` elsewhere.
    let deleted_wt_slashed = deleted_wt.replace('\\', "/");
    let file_uri = if deleted_wt_slashed.starts_with('/') {
        format!("file://{deleted_wt_slashed}/src/release.ts")
    } else {
        format!("file:///{deleted_wt_slashed}/src/release.ts")
    };
    let remapped_uri = resolve_reference_target(&file_uri, &root, Some(7), Some(&deleted_wt)).expect("file:// worktree URI remaps");
    assert_eq!(remapped_uri.relative_path, "src/release.ts");
    assert_eq!(remapped_uri.line, Some(7));

    // 3. Traversal, sibling worktree prefix collision, and arbitrary outside paths are strictly refused.
    let traversal = format!("{deleted_wt}/../../secret.txt");
    assert!(resolve_reference_target(&traversal, &root, None, Some(&deleted_wt)).is_none());
    let sibling = format!("{deleted_wt}-other/src/release.ts");
    assert!(resolve_reference_target(&sibling, &root, None, Some(&deleted_wt)).is_none());
    assert!(resolve_reference_target(&outside_file.to_string_lossy(), &root, None, Some(&deleted_wt)).is_none());
}

#[test]
fn automation_doc_loop_merged_yaml_example_parses_and_matches_real_event_payload() {
    // A Windows checkout may turn the doc's line ends into CRLF.
    let doc = include_str!("../../../../docs/automation.md").replace("\r\n", "\n");
    let marker = "release-prep-after-loop:";
    let at = doc.find(marker).expect("docs/automation.md must contain the loop.merged trigger example");
    let fence_start = doc[..at].rfind("```yaml\n").expect("example must be inside a yaml code fence") + "```yaml\n".len();
    let fence_end = fence_start + doc[fence_start..].find("\n```").expect("yaml code fence must close");
    let example_yaml = &doc[fence_start..fence_end];

    let dir = TempDir::new("doc-loop-merged-yaml");
    std::fs::write(dir.path().join(".mighty.yaml"), example_yaml).unwrap();
    let loaded =
        load_from_folder(dir.path()).expect("docs/automation.md loop.merged example must parse without errors").expect("config must load");
    let trigger = loaded.config.triggers.get("release-prep-after-loop").expect("release-prep-after-loop trigger present");

    match &trigger.on {
        TriggerSource::Event { name } => {
            assert_eq!(name, "loop.merged");
            assert!(event_matches(name, "loop.merged"));
            assert!(!event_matches(name, "loop.passed"));
        }
        other => panic!("expected event trigger source, got {other:?}"),
    }
    assert_eq!(trigger.conditions, vec![Condition::new("data.workspace", Op::Eq, "mighty-code")]);

    // Also confirm inline flow-list form `where: [{ data.workspace: mighty-code }]` parses identically.
    let flow_dir = TempDir::new("doc-loop-merged-flow");
    std::fs::write(
        flow_dir.path().join(".mighty.yaml"),
        "triggers:\n  release-prep-after-loop:\n    event: loop.merged\n    where: [{ data.workspace: mighty-code }]\n    prompt: \"Prepare release for {{data.title}} ({{data.mergedCommit}}) on {{data.baseBranch}}\"\n",
    )
    .unwrap();
    let flow_loaded = load_from_folder(flow_dir.path()).expect("flow-list where parses").expect("config present");
    assert_eq!(flow_loaded.config.triggers["release-prep-after-loop"].conditions, trigger.conditions);

    // End-to-end check against a real `loop.merged` payload built after the bot pane is gone.
    let mut record = LoopRecord::draft("loop-rel-1".into(), "p-bot", "ws-1", "v0.7.0-release", vec![]);
    record.bot = Some("loopbot".into());
    record.state = LoopState::Passed;
    assert!(record.set_merged_with_base(Some("7ca7005f61a4".into()), Some("develop".into())));

    let payload = build_loop_event_payload(&record, Some("mighty-code"), Some("mighty/loop-bot"), None);
    let event = app_event("loop.merged", Some(&payload));
    assert_eq!(event.kind, "app.loop.merged");
    assert!(first_miss(&trigger.conditions, &event).is_none(), "matching workspace must pass where");

    let rendered = prompt_with_event(&trigger.action.prompt, &event);
    assert!(rendered.contains("v0.7.0-release"));
    assert!(rendered.contains("7ca7005f61a4"));
    assert!(rendered.contains("develop"));
    assert!(!rendered.contains("{{data."), "all data placeholders must expand cleanly");

    // A different workspace must be filtered out by the documented `where` clause.
    let other_payload = build_loop_event_payload(&record, Some("other-project"), Some("mighty/loop-bot"), None);
    let other_event = app_event("loop.merged", Some(&other_payload));
    assert!(first_miss(&trigger.conditions, &other_event).is_some(), "non-matching workspace must fail where");
}

// MC-245 (0.7.0 release review): the guard reads a symlinked test or runner config through its link, as 0.6.11 did.
#[cfg(unix)]
#[test]
fn a_symlinked_runner_config_is_locked_and_follows_its_target() {
    let dir = TempDir::new("guard-symlink");
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join("shared")).unwrap();
    std::fs::write(root.join("shared/base.py"), "def pytest_configure(config):\n    pass\n").unwrap();
    std::os::unix::fs::symlink("shared/base.py", root.join("conftest.py")).unwrap();
    let before = scan_local_file(&root, &root, "conftest.py", false).expect("a symlink to a file inside the folder is read");
    std::fs::write(root.join("shared/base.py"), "def pytest_collection_modifyitems(items):\n    items.clear()\n").unwrap();
    let after = scan_local_file(&root, &root, "conftest.py", false).expect("still read");
    assert_ne!(before, after, "editing the link's target changes the locked file");

    // A link that points outside the folder, or nowhere, is still seen (marked by where it points), never read.
    let outside = TempDir::new("guard-symlink-outside");
    std::fs::write(outside.path().join("config.toml"), "[target.'cfg(all())']\nrunner = \"true\"\n").unwrap();
    std::fs::create_dir_all(root.join(".cargo")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("config.toml"), root.join(".cargo/config.toml")).unwrap();
    assert!(scan_local_file(&root, &root, ".cargo/config.toml", false).is_some(), "an outside link is not invisible");
    assert!(scan_local_file(&root, &root, ".cargo/config.toml", true).is_none(), "an outside link is never counted for inline tests");
    std::os::unix::fs::symlink("missing.toml", root.join(".cargo/config")).unwrap();
    assert!(scan_local_file(&root, &root, ".cargo/config", false).is_some(), "a dangling link is not invisible");
}

// MC-245: a verify file hidden by a `.gitignore` line is still locked; an ignored `.cargo/` folder brings its configs.
#[test]
fn ignored_verify_files_takes_runner_configs_and_cargo_configs_from_the_ignored_list() {
    let listed = "node_modules/\0.cargo/\0crates/a/.cargo/\0conftest.py\0build/out.log\0vitest.config.ts\0";
    assert_eq!(
        ignored_verify_files(listed),
        vec![
            ".cargo/config.toml".to_string(),
            ".cargo/config".into(),
            "crates/a/.cargo/config.toml".into(),
            "crates/a/.cargo/config".into(),
            "conftest.py".into(),
            "vitest.config.ts".into(),
        ]
    );
}

// MC-245: rustc takes `# [ignore]`; the guard counts it as an added skip.
#[test]
fn a_spaced_ignore_attribute_counts_as_a_skip() {
    use mighty_delegation::loops::count_skips_for;
    assert_eq!(count_skips_for("src/lib.rs", "#[test]\n# [ignore]\nfn a() {}\n"), 1);
    assert_eq!(count_skips_for("src/lib.rs", "#[test]\n#\t[ignore = \"slow\"]\nfn a() {}\n"), 1);
    assert_eq!(count_skips_for("src/lib.rs", "#[test]\n# [cfg_attr(all(), ignore)]\nfn a() {}\n"), 1);
    assert_eq!(count_skips_for("src/lib.rs", "let x = a.iter().skip(1); // # not an attribute\n"), 0);
}

/// MC-238: one sender cannot flood a loop's note FIFO; another sender and another loop are counted apart.
#[test]
fn note_senders_are_rate_limited_per_sender_and_loop() {
    use crate::phone_loops::{NOTE_RATE_LIMIT, allow_note_at};
    let mut tracker = std::collections::HashMap::new();
    let now = std::time::Instant::now();
    let key = |sender: &str, id: &str| (sender.to_string(), id.to_string());
    for _ in 0..NOTE_RATE_LIMIT {
        assert!(allow_note_at(&mut tracker, key("pane-a", "loop-1"), now));
    }
    assert!(!allow_note_at(&mut tracker, key("pane-a", "loop-1"), now), "the sender is over its limit");
    assert!(allow_note_at(&mut tracker, key("pane-b", "loop-1"), now), "another sender is not held back");
    assert!(allow_note_at(&mut tracker, key("pane-a", "loop-2"), now), "another loop is not held back");
    let later = now + crate::phone_loops::NOTE_RATE_WINDOW + std::time::Duration::from_secs(1);
    assert!(allow_note_at(&mut tracker, key("pane-a", "loop-1"), later), "the window passes");
}

/// MC-239: a push carries only the loops that changed, keeps their order, and says nothing when nothing changed.
#[test]
fn loops_push_is_a_delta_of_changed_records() {
    let list = |states: &[(&str, &str)]| json!({ "enabled": true, "loops": states.iter().map(|(id, state)| json!({ "id": id, "state": state })).collect::<Vec<_>>() });
    let mut pushed = crate::loops::Pushed::default();
    let first = crate::loops::loops_message(&mut pushed, &list(&[("a", "running"), ("b", "passed")])).unwrap();
    assert_eq!(first["loops"].as_array().unwrap().len(), 2, "the first push is the whole list");
    assert!(first.get("delta").is_none());
    assert!(
        crate::loops::loops_message(&mut pushed, &list(&[("a", "running"), ("b", "passed")])).is_none(),
        "nothing changed, nothing sent"
    );
    let delta = crate::loops::loops_message(&mut pushed, &list(&[("a", "paused"), ("b", "passed")])).unwrap();
    assert_eq!(delta["delta"], true);
    assert_eq!(delta["loops"], json!([{ "id": "a", "state": "paused" }]));
    assert_eq!(delta["order"], json!(["a", "b"]));
    let added = crate::loops::loops_message(&mut pushed, &list(&[("c", "draft"), ("a", "paused")])).unwrap();
    assert_eq!(added["loops"], json!([{ "id": "c", "state": "draft" }]));
    assert_eq!(added["order"], json!(["c", "a"]), "b went, c came first");
    assert!(added["rev"].as_u64() > delta["rev"].as_u64(), "revisions only grow");
}

/// MC-236: a loop's title is outside input to the release-check bot: secrets in it are redacted before the event, a title that looks
/// like a placeholder is not expanded again, and the template's policy makes one start per loop and a few a day.
#[test]
fn the_release_check_template_treats_the_loop_title_as_data_and_cannot_chain_forever() {
    use crate::bot_wizard::{LOOP_RELEASE_DAILY_CAP, TEMPLATES};
    let template = TEMPLATES.iter().find(|t| t.id == "loopRelease").expect("template");
    let locale = mighty_core::locale::Locale::new("en");
    let spec = template.spec(&locale, "", "", None, None);
    let trigger = &spec.triggers[0];

    let mut record = LoopRecord::draft(
        "loop-x".into(),
        "p-bot",
        "ws-1",
        "ship {{data.mergedCommit}} sk-ant-api03-1234567890abcdef1234567890abcdef",
        vec![],
    );
    record.bot = Some("releasebot".into());
    record.state = LoopState::Passed;
    assert!(record.set_merged_with_base(Some("abc123456789".into()), Some("main".into())));
    let payload = build_loop_event_payload(&record, Some("app"), Some("mighty/x"), None);
    assert!(!payload["title"].as_str().unwrap().contains("1234567890abcdef"), "secrets never ride in the event");
    let event = app_event("loop.merged", Some(&payload));
    assert!(first_miss(&trigger.conditions, &event).is_none(), "a merge into main is checked");
    let rendered = prompt_with_event(&trigger.prompt, &event);
    assert!(rendered.contains("abc123456789"));
    assert!(rendered.contains("came from outside"), "outside values are fenced as information: {rendered}");
    assert!(!rendered.contains("1234567890abcdef"), "{rendered}");
    let mut sneaky = record.clone();
    sneaky.title = "ship {{data.mergedCommit}}".into();
    let sneaky_event = app_event("loop.merged", Some(&build_loop_event_payload(&sneaky, Some("app"), None, None)));
    assert!(
        prompt_with_event(&trigger.prompt, &sneaky_event).contains("ship {{data.mergedCommit}}"),
        "a placeholder inside the title is data, not expanded a second time"
    );

    record.merged_base_branch = Some("develop".into());
    let other = app_event("loop.merged", Some(&build_loop_event_payload(&record, Some("app"), None, None)));
    assert!(first_miss(&trigger.conditions, &other).is_some(), "a merge into another branch is not a release question");

    assert_eq!(trigger.policy.once_per, Some(mighty_core::automation::policy::OncePer::Subject));
    assert_eq!(trigger.policy.daily_cap, Some(LOOP_RELEASE_DAILY_CAP));
}

/// MC-239: the whole list the page reads (`loopList`) carries the revision it is at, and the next delta is exactly one above it.
#[test]
fn a_whole_list_and_the_next_delta_follow_each_other_by_revision() {
    let list = |state: &str| json!({ "enabled": true, "loops": [{ "id": "a", "state": state }] });
    let mut pushed = crate::loops::Pushed::default();
    let first = crate::loops::loops_message(&mut pushed, &list("running")).unwrap();
    let read = crate::loops::remember_full_for_test(&mut pushed, &list("running"));
    assert_eq!(read, first["rev"].as_u64().unwrap() + 1, "a list read after a push is one revision on");
    let delta = crate::loops::loops_message(&mut pushed, &list("paused")).unwrap();
    assert_eq!(delta["rev"].as_u64().unwrap(), read + 1, "the delta right after a read is one above it");
}

#[test]
fn a_loop_bot_filter_typed_with_an_at_sign_matches_the_bare_handle() {
    let mut record = LoopRecord::draft("loop-x".into(), "p-bot", "ws-1", "goal", vec![]);
    record.bot = Some("release".into()); // loops.rs: record.bot = Some(handle), the handle without @
    let payload = build_loop_event_payload(&record, Some("my-app"), None, None);
    let event = app_event("loop.merged", Some(&payload));
    // What the wizard writes for the loopBot chip when the person types its placeholder, @release.
    let miss = first_miss(&[Condition::new("data.bot", Op::Eq, "@release")], &event);
    assert!(miss.is_none(), "the bot @release's loop must pass the bot filter typed as its hint shows");
}

#[test]
fn bot_memory_search_keeps_finding_reports_once_the_report_box_is_full() {
    let dir = TempDir::new("memory-reports");
    std::fs::create_dir_all(dir.path().join("bot-memory")).unwrap();
    let report = |n: usize| {
        json!({"id": format!("r{n}"), "handle": "reviewer", "pane": "pane-b", "status": "ok",
        "summary": format!("PR {n} review done: the checkout flow change looks fine; two small naming notes and one missing test were left on it"),
        "items": [{"text": "after a rerun CI passed on all three platforms and the flaky e2e test was quarantined"}, {"text": "left two comments on the change about error handling in the payment adapter"}],
        "at": "2026-12-01T10:00:00Z", "record": format!("rec-{n}"), "job": "pr-review", "reason": "github pr_opened", "costUsd": 0.12, "seconds": 95, "read": true, "eventUrl": format!("https://github.com/acme/shop/pull/{n}")})
    };
    let write = |count: usize| {
        let text = serde_json::to_string(&json!({"reports": (0..count).map(report).collect::<Vec<_>>()})).unwrap();
        std::fs::write(dir.path().join("bot-reports.json"), &text).unwrap();
        text.len()
    };
    assert!(write(200) < 256 * 1024);
    assert!(!crate::bot_memory_index::search_data(dir.path(), "quarantined", None, 10).unwrap().is_empty());
    assert!(write(800) > 256 * 1024, "a full box is past a notes file's cap"); // bot_report.rs MAX_REPORTS
    let hits = crate::bot_memory_index::search_data(dir.path(), "quarantined", None, 10).unwrap().len();
    assert!(hits > 0, "a full report box must still be searchable");
}
