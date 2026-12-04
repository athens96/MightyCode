//! MC-224: Usage-limit failure detection, reset-time extraction, transient-429 filtering, and handoff summary construction.

use mighty_core::graph::{FlowStep, MightyGraphRun};
use mighty_core::model::{AgentActivity, FORK_HANDOFF_LIMIT, LogEntry, PlanRecord, RunSession, TodoItem, TodoProgress};
use mighty_run::failure;
use mighty_run::fork;
use serde_json::json;

#[test]
fn claude_rate_limit_frame_and_reset_time_are_detected_distinct_from_auth() {
    let frame = json!({
        "type": "assistant",
        "error": "rate_limit",
        "message": {
            "content": [
                {"type": "text", "text": "You've hit your 5-hour limit · resets 3:10pm (Asia/Seoul)"}
            ]
        }
    });
    assert!(!failure::claude(&frame), "rate_limit must never be treated as auth failure");
    assert!(failure::claude_failure_text(&frame).is_none());

    let limit = failure::claude_usage_limit_frame(&frame).expect("claude rate_limit detected");
    assert_eq!(limit.resets_at.as_deref(), Some("3:10pm (Asia/Seoul)"));

    let repeating_text = failure::claude_usage_limit_failure_text(&frame).expect("repeating text captured");
    let result_frame = json!({
        "type": "result",
        "is_error": true,
        "result": repeating_text
    });
    assert!(failure::claude_usage_limit_repeating(&result_frame, Some(&repeating_text)).is_some());
}

#[test]
fn claude_rate_limit_event_extracts_exact_reset_epoch() {
    let event = json!({
        "type": "rate_limit_event",
        "rate_limit_info": {
            "status": "rejected",
            "rateLimitType": "five_hour",
            "utilization": 1.0,
            "resetsAt": 1_796_281_800
        }
    });
    let (iso, epoch) = failure::claude_rate_limit_event_reset(&event).expect("reset extracted");
    assert_eq!(epoch, Some(1_796_281_800));
    assert!(iso.as_deref().is_some_and(|s| s.ends_with('Z')));
}

#[test]
fn codex_and_antigravity_usage_limits_parse_reset_times() {
    let codex_msg = "You've hit your usage limit. Try again at 2026-12-03T15:10:00Z.";
    assert!(!failure::codex(codex_msg));
    let codex = failure::usage_limit_text("codex", codex_msg).expect("codex usage limit");
    assert!(codex.resets_at_epoch.is_some());
    assert_eq!(codex.resets_at.as_deref(), Some("2026-12-03T15:10:00Z"));

    let agy_msg = "Quota exceeded: You have exhausted your quota on this model. Quota will reset after 2 hours 15 minutes.";
    assert!(!failure::antigravity(agy_msg));
    let agy = failure::usage_limit_text("gemini", agy_msg).expect("antigravity usage limit");
    assert!(agy.resets_at.as_deref().is_some_and(|s| s.contains("2 hours 15 minutes")));
    assert!(agy.resets_at_epoch.is_some());
}

#[test]
fn transient_429_and_auth_and_bedrock_are_not_usage_limits() {
    for (provider, text) in [
        ("claude", "HTTP 429 Too Many Requests: requests per minute limit exceeded, retry in a few seconds"),
        ("claude", "529 overloaded: please try again in a moment"),
        ("claude", "Please run /login — OAuth token has expired"),
        ("claude", "API Error: 403 Bedrock explicit deny in a service control policy"),
        ("codex", "Reconnecting... 429 too many requests (tokens per minute)"),
        ("codex", "401 Unauthorized: please log in again"),
        ("gemini", "429 Too Many Requests: requests per minute exceeded"),
        ("gemini", "Authentication required. Run 'agy' to sign in"),
    ] {
        assert!(failure::usage_limit_text(provider, text).is_none(), "provider={provider} text={text:?} must NOT match as usage limit");
    }

    // Claude assistant frame marked rate_limit with explicit transient RPM text must be ignored.
    let transient_frame = json!({
        "type": "assistant",
        "error": "rate_limit",
        "message": {"content": [{"type": "text", "text": "Rate limit: requests per minute exceeded, try again in a few seconds"}]}
    });
    assert!(failure::claude_usage_limit_frame(&transient_frame).is_none());
}

#[test]
fn reset_time_sanitizes_control_chars_ansi_and_bidi_overrides() {
    let hostile = "You've hit your 5-hour limit · resets \x1b[31m3:10pm\u{202E}\r\n(Asia/Seoul)\x07";
    let limit = failure::usage_limit_text("claude", hostile).expect("limit detected");
    let display = limit.resets_at.expect("reset extracted");
    assert!(!display.contains('\x1b'));
    assert!(!display.contains('\u{202E}'));
    assert!(!display.contains('\n'));
    assert!(!display.contains('\x07'));
    assert!(display.contains("3:10pm"));
}

#[test]
fn usage_limit_handoff_excludes_limit_error_and_includes_partial_work_with_redaction() {
    let pane = RunSession {
        graph_runs: Some(vec![
            MightyGraphRun {
                id: Some("r1".into()),
                input: Some("Add login handler".into()),
                status: Some("completed".into()),
                final_output: Some("Implemented auth route and passed unit tests.".into()),
                ..MightyGraphRun::default()
            },
            MightyGraphRun {
                id: Some("r2".into()),
                input: Some("Now add OAuth refresh flow".into()),
                status: Some("error".into()),
                final_output: Some("You've hit your 5-hour limit · resets 3:10pm (Asia/Seoul)".into()),
                steps: Some(vec![
                    FlowStep {
                        key: None,
                        content: Some("Updated src/oauth.rs token parser".into()),
                        active_form: None,
                        status: Some("completed".into()),
                        started_at: None,
                        ended_at: None,
                    },
                    FlowStep {
                        key: None,
                        content: Some("Write refresh tests".into()),
                        active_form: None,
                        status: Some("in_progress".into()),
                        started_at: None,
                        ended_at: None,
                    },
                ]),
                ..MightyGraphRun::default()
            },
        ]),
        plan_history: Some(vec![PlanRecord {
            id: Some("p1".into()),
            run_id: None,
            plan: Some("1. Parse refresh token\n2. Add retry test (secret=sk-ant-12345)".into()),
            received_at: None,
            decided_at: None,
            outcome: None,
            feedback: None,
            plan_truncated: None,
            graph_run_id: Some("r2".into()),
            launch_override: None,
        }]),
        todo_progress: Some(TodoProgress {
            items: Some(vec![
                TodoItem { content: Some("Wire refresh endpoint".into()), status: Some("completed".into()), active_form: None, id: None },
                TodoItem { content: Some("Add regression test".into()), status: Some("pending".into()), active_form: None, id: None },
            ]),
            run_id: Some("r2".into()),
        }),
        logs: Some(vec![
            LogEntry::new("l1".into(), "user", "Now add OAuth refresh flow".into(), String::new(), Some("claude".into())),
            LogEntry {
                id: Some("l2".into()),
                kind: Some("activity".into()),
                text: Some(String::new()),
                activity: Some(AgentActivity {
                    id: "a1".into(),
                    provider: "claude".into(),
                    kind: "edit".into(),
                    state: "completed".into(),
                    summary: "Edit src/oauth.rs".into(),
                    tool_name: Some("Edit".into()),
                    output: Some("RAW_SENSITIVE_FILE_CONTENT_SHOULD_NOT_LEAK".into()),
                    duration_ms: None,
                }),
                ..LogEntry::default()
            },
            LogEntry::new(
                "l3".into(),
                "assistant",
                "I finished updating src/oauth.rs and am writing tests next.".into(),
                String::new(),
                Some("claude".into()),
            ),
            LogEntry::new(
                "l4".into(),
                "assistant",
                "You've hit your 5-hour limit · resets 3:10pm (Asia/Seoul)".into(),
                String::new(),
                Some("claude".into()),
            ),
        ]),
        ..RunSession::default()
    };

    let redact = |s: &str| s.replace("sk-ant-12345", "[REDACTED]");
    let summary = fork::usage_limit_handoff_summary(
        "Auth feature",
        &pane,
        "claude",
        Some("Now add OAuth refresh flow"),
        &["src/oauth.rs".to_string()],
        &redact,
    );

    assert!(summary.chars().count() <= FORK_HANDOFF_LIMIT);
    assert!(!summary.contains("5-hour limit"), "usage-limit error must NEVER become last result");
    assert!(!summary.contains("sk-ant-12345"), "secrets must be redacted");
    assert!(!summary.contains("RAW_SENSITIVE_FILE_CONTENT_SHOULD_NOT_LEAK"), "raw tool output must not leak");
    assert!(summary.contains("[REDACTED]"));
    assert!(summary.contains("Implemented auth route"), "prior completed result preserved");
    assert!(summary.contains("Updated src/oauth.rs token parser"), "interrupted step preserved");
    assert!(summary.contains("Edit src/oauth.rs"), "interrupted activity summary preserved");
    assert!(summary.contains("I finished updating src/oauth.rs"), "partial assistant progress preserved");
    assert!(summary.contains("src/oauth.rs"), "changed file preserved");
}

/// A brief 429 the CLI gets over by itself is not a limit to leave the agent for, however its frame is marked.
#[test]
fn a_brief_wait_is_not_a_usage_limit() {
    for text in [
        "API Error: Server is temporarily limiting requests (not your usage limit) · Rate limited",
        "API Error: Request rejected (429) · this may be a temporary capacity issue",
        "API Error: 429 rate_limit_error: Number of request tokens has exceeded your per-minute rate limit",
        "Rate limit reached. Please try again in 1.2s",
    ] {
        let frame = json!({"type": "assistant", "error": "rate_limit", "message": {"content": [{"type": "text", "text": text}]}});
        assert_eq!(failure::claude_usage_limit_frame(&frame), None, "{text}");
        assert_eq!(failure::usage_limit_text("claude", text), None, "{text}");
    }
    let retry = "You have exhausted your capacity on this model. Your quota will reset after 3s. Retrying after 3000ms...";
    assert_eq!(failure::usage_limit_text("gemini", retry), None);
    let hours = "You have exhausted your capacity on this model. Your quota will reset after 3h12m5s.";
    assert!(failure::usage_limit_text("gemini", hours).is_some());
}

fn two_requests(answer: &str, step: &str) -> RunSession {
    RunSession {
        graph_runs: Some(vec![
            MightyGraphRun {
                id: Some("r1".into()),
                input: Some("로그인 버그 고쳐 줘".into()),
                status: Some("completed".into()),
                final_output: Some(answer.into()),
                ..MightyGraphRun::default()
            },
            MightyGraphRun {
                id: Some("r2".into()),
                input: Some("now this".into()),
                status: Some("error".into()),
                steps: Some(vec![FlowStep {
                    key: None,
                    content: Some(step.into()),
                    active_form: None,
                    status: Some("completed".into()),
                    started_at: None,
                    ended_at: None,
                }]),
                ..MightyGraphRun::default()
            },
        ]),
        ..RunSession::default()
    }
}

/// Lines whose 18th byte is inside a character (Korean, an em dash) once stopped the handoff.
#[test]
fn a_conversation_in_any_language_is_handed_off() {
    for answer in ["로그인 버그를 고쳤습니다. 테스트도 통과했습니다.", "Fixed the parser — all tests pass.", "짧음"]
    {
        let summary =
            fork::usage_limit_handoff_summary("t", &two_requests(answer, "x"), "claude", Some("now this"), &[], &|t| t.to_string());
        assert!(summary.contains(answer), "{summary}");
    }
}

/// A secret is taken out before its text is cut: half of it would no longer be found.
#[test]
fn a_secret_at_a_cut_does_not_leave() {
    let secret = "Zq7vN2mXw9LkT4rB8sYd3HfJ6gPc1AeU";
    let redact = |text: &str| text.replace(secret, "[redacted]");
    let step = format!("{} DEPLOY_KEY={secret} ./deploy.sh", "a".repeat(160));
    let answer = format!("{} {secret}", "b".repeat(3_980));
    let summary = fork::usage_limit_handoff_summary("t", &two_requests(&answer, &step), "claude", Some("now this"), &[], &redact);
    assert!(!summary.contains(&secret[..8]), "{summary}");
}
