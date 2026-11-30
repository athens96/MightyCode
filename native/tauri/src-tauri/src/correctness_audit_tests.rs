//! Regression tests for correctness (edge cases and error handling) audit fixes.

#[test]
fn voice_state_cancel_immediately_invalidates_session_seq_for_trailing_callbacks() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use crate::voice::{StartFinishOutcome, StopAction, VoiceState};

    struct FakeSession {
        cancels: Arc<AtomicUsize>,
    }

    impl mighty_platform::SpeechSession for FakeSession {
        fn stop(&self) {}
        fn cancel(&self) {
            self.cancels.fetch_add(1, Ordering::SeqCst);
        }
    }

    // Active session cancelled -> seq must advance immediately so trailing SpeechEvent::Final
    // from the cancelled audio thread fails `is_current(seq)` and never injects cancelled text.
    let mut state = VoiceState::new();
    let (seq_active, _) = state.begin_start("pane-1".into());
    let cancels = Arc::new(AtomicUsize::new(0));
    let session = Box::new(FakeSession { cancels: cancels.clone() });
    assert!(matches!(state.finish_start(seq_active, "pane-1".into(), session), StartFinishOutcome::Recording));
    assert!(state.is_current(seq_active));

    match state.request_stop(Some("pane-1"), true) {
        StopAction::CancelNow(s) => s.cancel(),
        _ => panic!("expected CancelNow for active session"),
    }
    assert_eq!(cancels.load(Ordering::SeqCst), 1);
    assert!(
        !state.is_current(seq_active),
        "cancelled active voice session must no longer match is_current(seq)"
    );

    // Starting session cancelled -> seq must advance immediately before finish_start runs,
    // and finish_start must still cancel the session when port.start() returns.
    let (seq_starting, _) = state.begin_start("pane-2".into());
    assert!(state.is_current(seq_starting));
    assert!(matches!(state.request_stop(Some("pane-2"), true), StopAction::DeferredToStart));
    assert!(
        !state.is_current(seq_starting),
        "cancelled starting voice session must immediately stop matching is_current(seq)"
    );

    let cancels2 = Arc::new(AtomicUsize::new(0));
    let session2 = Box::new(FakeSession { cancels: cancels2.clone() });
    match state.finish_start(seq_starting, "pane-2".into(), session2) {
        StartFinishOutcome::Cancelled(s) => s.cancel(),
        _ => panic!("expected Cancelled when starting session was cancelled before finish_start"),
    }
    assert_eq!(cancels2.load(Ordering::SeqCst), 1);
}

#[test]
fn jira_adf_from_markdown_handles_empty_unclosed_fence_and_hostless_urls() {
    use serde_json::json;

    // An unclosed fenced code block with no body lines must not emit an invalid empty text node.
    let empty_fence = crate::trackers::adf::from_markdown("```rust");
    assert_eq!(
        empty_fence,
        json!({
            "type": "doc",
            "version": 1,
            "content": [{ "type": "codeBlock", "attrs": { "language": "rust" }, "content": [] }]
        })
    );

    // Scheme-only URLs (bare or markdown link) must remain plain text rather than emitting invalid link marks,
    // while real URLs with hosts still become link marks.
    let doc = crate::trackers::adf::from_markdown("Use https://. or [bad](https://) and https://example.com/ok.");
    let content = doc["content"][0]["content"].as_array().expect("paragraph content");
    let links: Vec<(&str, &str)> = content
        .iter()
        .filter_map(|node| {
            let href = node.get("marks")?.as_array()?.first()?.get("attrs")?.get("href")?.as_str()?;
            Some((node.get("text")?.as_str()?, href))
        })
        .collect();
    assert_eq!(links, vec![("https://example.com/ok", "https://example.com/ok")]);
    assert_eq!(
        crate::trackers::adf::to_markdown(&doc),
        "Use https://. or [bad](https://) and https://example.com/ok."
    );
}
