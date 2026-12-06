//! Reproducing correctness regression checks for 0.7.2 correctness pass.

use std::time::{Duration, Instant};

use crate::{bot_doctor, bot_memory};

#[test]
fn bot_doctor_overlapping_run_token_drop_keeps_running_true_until_all_tokens_drop() {
    let first = bot_doctor::acquire_run_token();
    assert!(bot_doctor::running());
    let second = bot_doctor::acquire_run_token();
    assert!(bot_doctor::running());

    drop(first);
    assert!(bot_doctor::running(), "running() must remain true while a second RunToken is active");

    drop(second);
    assert!(!bot_doctor::running(), "running() must become false once all active RunTokens drop");
}

#[test]
fn bot_memory_flush_before_reset_upgrades_context_full_flush_and_evicts_expired_entry() {
    let now = Instant::now();
    bot_memory::insert_flushing_for_test("pane-ctx-full", false, now);
    assert!(bot_memory::defer_reset_if_flushing_at("pane-ctx-full", now + Duration::from_secs(5)));
    assert_eq!(
        bot_memory::flushing_reset_after_for_test("pane-ctx-full"),
        Some(true),
        "an active ContextFull flush must be upgraded to reset_after = true when reset arrives"
    );
    bot_memory::clear_flushing_for_test("pane-ctx-full");

    bot_memory::insert_flushing_for_test("pane-expired", false, now);
    assert!(
        !bot_memory::defer_reset_if_flushing_at("pane-expired", now + bot_memory::FLUSH_WAIT_FOR_TEST + Duration::from_secs(1)),
        "a stale flush entry past FLUSH_WAIT must not block conversation reset"
    );
    assert_eq!(bot_memory::flushing_reset_after_for_test("pane-expired"), None, "expired flush entry must be evicted");
}
