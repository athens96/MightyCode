//! Regression tests for audit fixes in src-tauri.

use std::path::Path;

use mighty_core::shared_memory::{
    CachedRemoteState, MemoryScope, SharedMemoryBook, SharedMemoryEntry, write_cached_remote_state,
};

#[test]
fn voice_apply_code_term_hints_handles_utf8_case_expansion_without_panicking() {
    // `İ` (U+0130, 2 bytes) lowercases to `i\u{0307}` (3 bytes); `K` (U+212A, 3 bytes) lowercases to `k` (1 byte).
    let out1 = crate::voice::apply_code_term_hints("İ dot tsx", &[], "점");
    assert_eq!(out1, "İ.tsx");

    let out2 = crate::voice::apply_code_term_hints("K dot rs and app 점 json", &[], "점");
    assert_eq!(out2, "K.rs and app.json");
}

#[test]
fn git_workbench_detect_hosting_checks_hostname_not_repo_path() {
    assert_eq!(crate::git_workbench::detect_hosting(Some("https://github.com/org/gitlab-sync.git")), "github");
    assert_eq!(crate::git_workbench::detect_hosting(Some("git@github.com:org/gitlab-mirror.git")), "github");
    assert_eq!(crate::git_workbench::detect_hosting(Some("https://gitlab.example.com:8443/team/github-bridge.git")), "gitlab");
    assert_eq!(crate::git_workbench::detect_hosting(Some("ssh://git@gitlab.com/org/repo.git")), "gitlab");
}

#[test]
fn repo_tasks_output_ring_keeps_last_4096_bytes_of_long_partial_line() {
    let mut ring = crate::repo_tasks::OutputRing::default();
    let long = "a".repeat(5000);
    ring.push_text(&long);
    ring.push_text("\n");
    let joined = ring.text();
    assert_eq!(joined.len(), 4096, "must retain trailing 4096 bytes, not a single character");
}

#[test]
fn github_tracker_checked_number_rejects_cli_flag_injection() {
    assert_eq!(crate::trackers::github::checked_number("#42").unwrap(), "42");
    assert_eq!(crate::trackers::github::checked_number("12345").unwrap(), "12345");
    assert!(crate::trackers::github::checked_number("--web").is_err());
    assert!(crate::trackers::github::checked_number("-R").is_err());
    assert!(crate::trackers::github::checked_number("12 --force").is_err());
    assert!(crate::trackers::github::checked_number("").is_err());
}

#[test]
fn jira_adf_from_markdown_preserves_brackets_before_links_and_skips_empty_labels() {
    let doc = crate::trackers::adf::from_markdown("[tag] see [PR](https://example.com/pr/1)");
    let content = doc["content"][0]["content"].as_array().unwrap();
    assert_eq!(content[0]["text"], "[tag] see ");
    assert_eq!(content[1]["text"], "PR");
    assert_eq!(content[1]["marks"][0]["attrs"]["href"], "https://example.com/pr/1");

    // Empty label `[](https://...)` must not produce an invalid empty text node.
    let empty_doc = crate::trackers::adf::from_markdown("[](https://example.com/x)");
    let nodes = empty_doc["content"][0]["content"].as_array().unwrap();
    assert!(nodes.iter().all(|n| n["text"].as_str().is_none_or(|t| !t.is_empty())));
}

#[test]
fn workspace_mcp_blocks_worktree_dot_git_leaf_file() {
    assert!(crate::workspace_mcp::is_sensitive_relative_path(Path::new(".git")));
    assert!(crate::workspace_mcp::is_sensitive_relative_path(Path::new("sub/.git")));
    assert!(crate::workspace_mcp::is_sensitive_relative_path(Path::new(".ssh")));
    assert!(!crate::workspace_mcp::is_sensitive_relative_path(Path::new("src/main.rs")));
}

#[test]
fn shared_memory_deleted_entry_is_not_resurrected_from_remote_cache() {
    let dir = std::env::temp_dir().join(format!("mighty-sm-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let scope = MemoryScope::User;
    let cached_entry = SharedMemoryEntry {
        id: "e1".into(),
        scope: scope.clone(),
        key: "note".into(),
        title: "Old".into(),
        content: "cached".into(),
        tags: vec![],
        auto_inject: true,
        pinned: false,
        revision: 1,
        seq: 1,
        content_hash: "h1".into(),
        updated_at: "2026-11-01T00:00:00Z".into(),
        updated_by_device_id: "remote".into(),
        updated_by_device_name: "Remote".into(),
        deleted: false,
    };
    let tombstone = SharedMemoryEntry {
        updated_at: "2026-11-02T00:00:00Z".into(),
        deleted: true,
        ..cached_entry.clone()
    };

    write_cached_remote_state(
        &dir,
        CachedRemoteState {
            connection_id: "conn-1".into(),
            host_name: "Remote".into(),
            cached_at: "2026-11-01T00:00:00Z".into(),
            workspaces: vec![],
            sessions: vec![],
            memory_entries: vec![cached_entry],
        },
    )
    .unwrap();

    let mut book = SharedMemoryBook::default();
    book.settings.share_user_memory = true;
    book.entries.push(tombstone);

    let merged = crate::shared_memory::merged_entries_from_book_and_cache(&book, Some(&dir), "", None, None, Some("conn-1"), true);
    assert!(merged.is_empty(), "tombstoned entry must not be resurrected from stale remote cache");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn voice_state_defers_stop_and_cancel_arriving_during_port_start() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use crate::voice::{StartFinishOutcome, StopAction, VoiceState};

    struct FakeSession {
        stops: Arc<AtomicUsize>,
        cancels: Arc<AtomicUsize>,
    }

    impl mighty_platform::SpeechSession for FakeSession {
        fn stop(&self) {
            self.stops.fetch_add(1, Ordering::SeqCst);
        }
        fn cancel(&self) {
            self.cancels.fetch_add(1, Ordering::SeqCst);
        }
    }

    // Case 1: voiceStop(cancel: false) arrives while port.start() is still running.
    let mut state = VoiceState::new();
    let (seq1, prev) = state.begin_start("pane-1".into());
    assert!(prev.is_none());
    assert!(matches!(state.request_stop(Some("pane-1"), false), StopAction::DeferredToStart));

    let stops = Arc::new(AtomicUsize::new(0));
    let cancels = Arc::new(AtomicUsize::new(0));
    let session = Box::new(FakeSession { stops: stops.clone(), cancels: cancels.clone() });
    match state.finish_start(seq1, "pane-1".into(), session) {
        StartFinishOutcome::StopImmediately(active) => active.stop(),
        _ => panic!("expected StopImmediately when voiceStop arrived during start"),
    }
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    assert_eq!(cancels.load(Ordering::SeqCst), 0);

    // Case 2: voiceStop(cancel: true) arrives while port.start() is still running.
    let (seq2, prev) = state.begin_start("pane-2".into());
    assert!(prev.is_some(), "starting new session cancels previous active session");
    assert!(matches!(state.request_stop(Some("pane-2"), true), StopAction::DeferredToStart));

    let stops2 = Arc::new(AtomicUsize::new(0));
    let cancels2 = Arc::new(AtomicUsize::new(0));
    let session2 = Box::new(FakeSession { stops: stops2.clone(), cancels: cancels2.clone() });
    match state.finish_start(seq2, "pane-2".into(), session2) {
        StartFinishOutcome::Cancelled(cancelled) => cancelled.cancel(),
        _ => panic!("expected Cancelled when voiceStop(cancel: true) arrived during start"),
    }
    assert_eq!(stops2.load(Ordering::SeqCst), 0);
    assert_eq!(cancels2.load(Ordering::SeqCst), 1);

    // Case 3: superseded voiceStart must cancel its session instead of overwriting the newer one.
    let (seq3, _) = state.begin_start("pane-3".into());
    let (_seq4, _) = state.begin_start("pane-4".into());
    let cancels3 = Arc::new(AtomicUsize::new(0));
    let session3 = Box::new(FakeSession { stops: Arc::new(AtomicUsize::new(0)), cancels: cancels3.clone() });
    match state.finish_start(seq3, "pane-3".into(), session3) {
        StartFinishOutcome::Cancelled(cancelled) => cancelled.cancel(),
        _ => panic!("superseded voiceStart must be cancelled"),
    }
    assert_eq!(cancels3.load(Ordering::SeqCst), 1);
}

#[test]
fn usage_report_normalize_budget_usd_never_overflows_to_infinity() {
    assert_eq!(crate::usage_report::normalize_budget_usd(12.345), 12.35);
    assert_eq!(crate::usage_report::normalize_budget_usd(-5.0), 0.0);
    assert_eq!(crate::usage_report::normalize_budget_usd(f64::NAN), 0.0);
    assert_eq!(crate::usage_report::normalize_budget_usd(f64::INFINITY), 0.0);
    let huge = crate::usage_report::normalize_budget_usd(1e307);
    assert!(huge.is_finite(), "huge finite budget must clamp instead of overflowing to infinity");
    assert_eq!(huge, 1_000_000_000.0);
}

#[test]
fn app_update_launch_helper_fails_closed_when_staged_dir_exists_without_package() {
    use chrono::Utc;
    use mighty_core::locale::Locale;
    use mighty_platform::fake::FakeProcessHost;
    use mighty_updates::app_update::plan::InstallPlan;

    let dir = std::env::temp_dir().join(format!("mighty-launch-fail-closed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let staged = dir.join("staged");
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join("MightyCode.exe"), b"tampered").unwrap();

    let plan = InstallPlan::create(
        &staged,
        &dir.join("install"),
        &dir.join("MightyCode-windows.zip"),
        &"a".repeat(64),
        1024,
        4242,
        None,
        Utc::now(),
    );
    let processes = FakeProcessHost::default();
    let result = crate::app_update::launch_helper(&processes, &Locale::new("en"), &plan, &|| {});
    assert!(result.is_err(), "launch_helper must fail closed when staged dir exists without package_path");
    assert!(processes.detached().is_empty(), "tampered helper must not be launched");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn styled_card_requests_prioritizes_question_before_approval() {
    use mighty_composer::cards::card_requests;
    use mighty_run::permissions::ToolPermissionRequest;

    let mut approval = ToolPermissionRequest::new("req-approval", "pane-1", "tu-1", "Bash", "{}", "run test");
    approval.can_allow = true;

    let mut question = ToolPermissionRequest::new(
        "req-question",
        "pane-1",
        "tu-2",
        "AskUserQuestion",
        r#"{"questions":[{"question":"Which?","header":"Q","options":[{"label":"A","description":"a"},{"label":"B","description":"b"}],"multiSelect":false}]}"#,
        "Pick one",
    );
    question.can_allow = false;
    question.can_answer_questions = true;

    let list = vec![approval, question];
    let styled_order = card_requests(&list, true);
    assert_eq!(styled_order[0].id, "req-question");
    let unstyled_order = card_requests(&list, false);
    assert_eq!(unstyled_order[0].id, "req-approval");
}

#[test]
fn shell_command_script_routes_inline_profile_flag_to_cli() {
    assert!(crate::shell_command::SCRIPT.contains("--profile=*"));
}
