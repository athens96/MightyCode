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
fn shell_command_script_routes_inline_profile_flag_to_cli() {
    assert!(crate::shell_command::SCRIPT.contains("--profile=*"));
}
