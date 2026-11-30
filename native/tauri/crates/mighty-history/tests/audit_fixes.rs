//! Regression tests for audit fixes in mighty-history.

use std::io::Write as _;

use mighty_core::time::DateTimeOffset;
use mighty_history::Never;
use mighty_history::codex_sessions::{CodexSessionWatcher, Limits};
use mighty_history::conversation_search::{search_lines, terms};
use serde_json::json;

#[test]
fn conversation_search_finds_unicode_escaped_non_ascii_terms() {
    // `\ub9c8\uc774\uadf8\ub808\uc774\uc158` is "마이그레이션".
    let line = r#"{"type":"user","message":{"role":"user","content":"\ub9c8\uc774\uadf8\ub808\uc774\uc158 계획"}}"#;
    let query_terms = terms("마이그레이션");
    let found = search_lines([line], &query_terms, &Never);
    assert!(found.is_some(), "search_lines must match \\uXXXX-escaped non-ASCII terms");
    assert_eq!(found.unwrap().1, 1);
}

#[test]
fn codex_session_watcher_does_not_discard_valid_line_at_exact_maximum_line_bytes() {
    let dir = std::env::temp_dir().join(format!("mighty-history-codex-limit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let now = DateTimeOffset::now();
    let local = now.to_chrono().with_timezone(&chrono::Local).date_naive();
    let day_dir = dir
        .join("sessions")
        .join(local.format("%Y").to_string())
        .join(local.format("%m").to_string())
        .join(local.format("%d").to_string());
    std::fs::create_dir_all(&day_dir).unwrap();

    let parent_id = "10000000-0000-4000-8000-000000000001";
    let child_id = "10000000-0000-4000-8000-000000000002";
    let file = day_dir.join(format!("rollout-2026-11-30T00-00-00-{child_id}.jsonl"));
    let meta = json!({
        "timestamp": now.to_o(),
        "ordinal": 10,
        "type": "session_meta",
        "payload": {
            "id": child_id,
            "parent_thread_id": parent_id,
            "agent_nickname": "Worker",
            "agent_path": "/root/worker",
            "forked_from_id": null,
            "subagent_history_start_ordinal": null,
            "source": { "subagent": { "thread_spawn": { "parent_thread_id": parent_id } } }
        }
    })
    .to_string();
    let start = json!({
        "timestamp": now.to_o(),
        "ordinal": 11,
        "type": "event_msg",
        "payload": { "type": "task_started" }
    })
    .to_string();
    let msg = json!({
        "timestamp": now.to_o(),
        "ordinal": 12,
        "type": "event_msg",
        "payload": {
            "type": "item_completed",
            "item": {
                "type": "AgentMessage",
                "id": "m1",
                "phase": "commentary",
                "content": [{ "type": "Text", "text": "exact-limit-ok" }]
            }
        }
    })
    .to_string();
    let limit = meta.len().max(msg.len());

    // Pad `msg` to exact `limit` bytes without trailing newline yet.
    let padded_msg = if msg.len() < limit {
        let pad = "x".repeat(limit - msg.len());
        msg.replacen("exact-limit-ok", &format!("exact-limit-ok{pad}"), 1)
    } else {
        msg
    };
    assert_eq!(padded_msg.len(), limit);
    std::fs::write(&file, format!("{meta}\n{start}\n{padded_msg}")).unwrap();

    let mut watcher = CodexSessionWatcher::new(
        &dir,
        parent_id,
        now,
        "run-1",
        None,
        Some(Limits { maximum_line_bytes: limit, ..Limits::default() }),
    )
    .expect("watcher");
    let _ = watcher.poll();

    // Now flush the trailing newline.
    let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
    f.write_all(b"\n").unwrap();
    drop(f);

    let children = watcher.finish();
    assert_eq!(children.len(), 1);
    assert!(
        children[0].entries.iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("exact-limit-ok"))),
        "valid line of exact length maximum_line_bytes must not be discarded"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
