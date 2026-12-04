//! MC-224: Usage-limit fallback policy — eligibility, agent order, sign-in & cooldown gates, permission narrowing, attempt tracking.

use std::collections::HashSet;

use mighty_delegation::usage_limit::{
    AttemptBook, CandidateStatus, EligibilityContext, FallbackChoice, FallbackTarget, choose_fallback, display_order,
    validate_fallback_setting,
};

fn eligible() -> EligibilityContext {
    EligibilityContext { labs_enabled: true, is_ssh: false, is_remote_mirror: false, is_delegation_child: false, is_compare_member: false }
}

fn ready_all() -> Vec<CandidateStatus> {
    vec![
        CandidateStatus { provider: "claude".into(), installed: true, signed_in: true, exhausted_until_epoch: None },
        CandidateStatus { provider: "codex".into(), installed: true, signed_in: true, exhausted_until_epoch: None },
        CandidateStatus { provider: "gemini".into(), installed: true, signed_in: true, exhausted_until_epoch: None },
    ]
}

fn default_order() -> Vec<String> {
    vec!["claude".into(), "codex".into(), "gemini".into()]
}

#[test]
fn master_switch_and_structural_exclusions_block_handoff() {
    let tried = HashSet::new();
    let cases = [
        EligibilityContext { labs_enabled: false, ..eligible() },
        EligibilityContext { is_ssh: true, ..eligible() },
        EligibilityContext { is_remote_mirror: true, ..eligible() },
        EligibilityContext { is_delegation_child: true, ..eligible() },
        EligibilityContext { is_compare_member: true, ..eligible() },
    ];
    for ctx in cases {
        assert!(
            choose_fallback(&ctx, &FallbackTarget::Auto, &default_order(), "claude", "acceptEdits", &tried, &ready_all(), 1000).is_none(),
            "ineligible context {ctx:?} must not hand off"
        );
    }
    assert!(
        choose_fallback(&eligible(), &FallbackTarget::Off, &default_order(), "claude", "acceptEdits", &tried, &ready_all(), 1000).is_none()
    );
}

#[test]
fn selects_only_installed_signed_in_non_exhausted_agent_in_order() {
    let tried = HashSet::new();
    let statuses = vec![
        CandidateStatus { provider: "claude".into(), installed: true, signed_in: true, exhausted_until_epoch: None },
        // Codex is installed but NOT signed in -> must skip!
        CandidateStatus { provider: "codex".into(), installed: true, signed_in: false, exhausted_until_epoch: None },
        CandidateStatus { provider: "gemini".into(), installed: true, signed_in: true, exhausted_until_epoch: None },
    ];
    let choice = choose_fallback(&eligible(), &FallbackTarget::Auto, &default_order(), "claude", "acceptEdits", &tried, &statuses, 1000);
    assert_eq!(choice, Some(FallbackChoice { provider: "gemini".into(), permission_mode: "acceptEdits".into() }));

    // Cooldown optimization: if codex is known exhausted until future epoch, skip it and pick gemini.
    let cooldown_statuses = vec![
        CandidateStatus { provider: "claude".into(), installed: true, signed_in: true, exhausted_until_epoch: None },
        CandidateStatus { provider: "codex".into(), installed: true, signed_in: true, exhausted_until_epoch: Some(5000) },
        CandidateStatus { provider: "gemini".into(), installed: true, signed_in: true, exhausted_until_epoch: None },
    ];
    let skipped =
        choose_fallback(&eligible(), &FallbackTarget::Auto, &default_order(), "claude", "acceptEdits", &tried, &cooldown_statuses, 1000);
    assert_eq!(skipped, Some(FallbackChoice { provider: "gemini".into(), permission_mode: "acceptEdits".into() }));

    // Once cooldown passes (now == 5000), codex is selectable again.
    let recovered =
        choose_fallback(&eligible(), &FallbackTarget::Auto, &default_order(), "claude", "acceptEdits", &tried, &cooldown_statuses, 5000);
    assert_eq!(recovered, Some(FallbackChoice { provider: "codex".into(), permission_mode: "onRequest".into() }));
}

#[test]
fn permissions_never_widen_and_non_editable_candidates_are_skipped() {
    let tried = HashSet::new();
    // Claude `manual` cannot map to an edit-capable mode on Codex or Antigravity without widening -> None.
    assert!(
        choose_fallback(&eligible(), &FallbackTarget::Auto, &default_order(), "claude", "manual", &tried, &ready_all(), 1000).is_none()
    );
    assert!(choose_fallback(&eligible(), &FallbackTarget::Auto, &default_order(), "claude", "plan", &tried, &ready_all(), 1000).is_none());

    // Claude `acceptEdits` -> Codex `onRequest` (no wider!).
    assert_eq!(
        choose_fallback(&eligible(), &FallbackTarget::Auto, &default_order(), "claude", "acceptEdits", &tried, &ready_all(), 1000),
        Some(FallbackChoice { provider: "codex".into(), permission_mode: "onRequest".into() })
    );
    // Claude `fullAccess` -> Codex `fullAccess`.
    assert_eq!(
        choose_fallback(&eligible(), &FallbackTarget::Auto, &default_order(), "claude", "fullAccess", &tried, &ready_all(), 1000),
        Some(FallbackChoice { provider: "codex".into(), permission_mode: "fullAccess".into() })
    );
    // Codex `acceptEdits` -> Claude `auto` (with reversed order preferring claude).
    assert_eq!(
        choose_fallback(&eligible(), &FallbackTarget::Auto, &default_order(), "codex", "acceptEdits", &tried, &ready_all(), 1000),
        Some(FallbackChoice { provider: "claude".into(), permission_mode: "auto".into() })
    );
}

#[test]
fn attempt_book_prevents_ping_pong_and_bounds_memory() {
    let mut book = AttemptBook::new();
    assert!(book.record("req-1", "claude", 1000));
    assert!(!book.record("req-1", "claude", 1001), "duplicate record returns false");

    // Hop 1: claude -> codex
    let first = choose_fallback(
        &eligible(),
        &FallbackTarget::Auto,
        &default_order(),
        "claude",
        "fullAccess",
        &book.tried("req-1"),
        &ready_all(),
        1001,
    )
    .expect("hop 1 picks codex");
    assert_eq!(first.provider, "codex");
    book.inherit("req-1", "req-2", &first.provider, 1002);

    // Hop 2: codex -> gemini (never back to claude!)
    let second = choose_fallback(
        &eligible(),
        &FallbackTarget::Auto,
        &default_order(),
        "codex",
        "fullAccess",
        &book.tried("req-2"),
        &ready_all(),
        1003,
    )
    .expect("hop 2 picks gemini");
    assert_eq!(second.provider, "gemini");
    book.inherit("req-2", "req-3", &second.provider, 1004);

    // Hop 3: all 3 providers tried -> stops cleanly.
    assert!(
        choose_fallback(
            &eligible(),
            &FallbackTarget::Auto,
            &default_order(),
            "gemini",
            "fullAccess",
            &book.tried("req-3"),
            &ready_all(),
            1005
        )
        .is_none()
    );

    // Memory bound & TTL eviction.
    for i in 0..300 {
        book.record(&format!("chain-{i}"), "claude", 2000 + i);
    }
    assert!(book.len() <= 256, "attempt book stays bounded");
    book.prune(2000 + 300 + 10_000);
    assert!(book.is_empty(), "stale chains expire after TTL");
}

#[test]
fn validate_fallback_setting_and_display_order_behave_strictly() {
    assert_eq!(validate_fallback_setting(None, "claude", false), Ok(None));
    assert_eq!(validate_fallback_setting(Some("off"), "claude", false), Ok(None));
    assert_eq!(validate_fallback_setting(Some("auto"), "claude", false), Ok(Some("auto".into())));
    assert_eq!(validate_fallback_setting(Some("codex"), "claude", false), Ok(Some("codex".into())));
    assert_eq!(validate_fallback_setting(Some("claude"), "claude", false), Err("same_as_primary"));
    assert_eq!(validate_fallback_setting(Some("pi"), "claude", false), Err("unknown_provider"));
    assert_eq!(validate_fallback_setting(Some("auto"), "claude", true), Err("workspace_bot_not_allowed"));
    assert_eq!(validate_fallback_setting(Some("off"), "claude", true), Ok(None));

    assert_eq!(display_order(Some(&["gemini".into()])), vec!["gemini", "claude", "codex"]);
    assert_eq!(display_order(None), vec!["claude", "codex", "gemini"]);
}
