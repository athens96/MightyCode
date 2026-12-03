//! Correctness regression tests for relative reset-duration parsing (Fix 1):
//! - Hours-only ("Try again in 2 hours"), days-only ("Quota will reset in 1 day"), and compound phrases with "and"/","
//!   ("Resets in 2 hours and 30 minutes", "Resets in 1d 2h 15m") must extract accurate future epoch seconds.
//! - Quota window labels like "You've hit your 5-hour limit" or "5 hour limit" must NOT be mistaken for a reset duration.

use mighty_run::failure::{codex_usage_limit_text, extract_reset_time, usage_limit_text};

#[test]
fn parses_hours_only_days_only_and_compound_relative_reset_durations() {
    let now = chrono::Utc::now().timestamp();

    // Previously returned epoch = None because minutes were required by the regex.
    let codex_hours = codex_usage_limit_text("You've hit your usage limit. Try again in 2 hours.").expect("codex limit");
    assert_eq!(codex_hours.resets_at.as_deref(), Some("2 hours"));
    let epoch = codex_hours.resets_at_epoch.expect("2 hours must produce an epoch");
    assert!((epoch - (now + 2 * 3_600)).abs() <= 15, "expected ~2h from now, got delta {}", epoch - now);

    let antigravity_days =
        usage_limit_text("gemini", "Quota exceeded. Quota will reset in 1 day.").expect("antigravity limit");
    assert_eq!(antigravity_days.resets_at.as_deref(), Some("1 day"));
    let epoch = antigravity_days.resets_at_epoch.expect("1 day must produce an epoch");
    assert!((epoch - (now + 86_400)).abs() <= 15, "expected ~1d from now, got delta {}", epoch - now);

    // Compound phrases with "and" or commas previously dropped the leading hours component.
    let (display, epoch) = extract_reset_time("Usage limit reached. Resets in 2 hours and 30 minutes.");
    assert_eq!(display.as_deref(), Some("2 hours and 30 minutes"));
    let epoch = epoch.expect("2h30m must produce an epoch");
    assert!((epoch - (now + 2 * 3_600 + 30 * 60)).abs() <= 15, "expected ~2h30m from now, got delta {}", epoch - now);

    let (_, epoch_dhm) = extract_reset_time("Quota exhausted; available again in 1d, 2h 15m.");
    let epoch_dhm = epoch_dhm.expect("1d 2h 15m must produce an epoch");
    let expected = 86_400 + 2 * 3_600 + 15 * 60;
    assert!((epoch_dhm - (now + expected)).abs() <= 15, "expected ~{expected}s, got delta {}", epoch_dhm - now);

    // Short form hours without minutes ("3h").
    let (_, epoch_short_h) = extract_reset_time("Rate limit reached. Resets in 3h.");
    let epoch_short_h = epoch_short_h.expect("3h must produce an epoch");
    assert!((epoch_short_h - (now + 3 * 3_600)).abs() <= 15);
}

#[test]
fn does_not_confuse_quota_window_labels_or_clock_times_with_relative_durations() {
    // "5-hour limit" and "5 hour limit" describe the quota window, NOT "resets in 5 hours".
    let (d1, e1) = extract_reset_time("You've hit your 5-hour limit.");
    assert_eq!(d1, None);
    assert_eq!(e1, None);

    let (d2, e2) = extract_reset_time("You've hit your 5 hour limit.");
    assert_eq!(d2, None);
    assert_eq!(e2, None);

    // Human clock time ("3:10pm (Asia/Seoul)") keeps its display string without fabricating a bogus relative epoch.
    let (d3, e3) = extract_reset_time("You've hit your 5-hour limit · resets 3:10pm (Asia/Seoul)");
    assert_eq!(d3.as_deref(), Some("3:10pm (Asia/Seoul)"));
    assert_eq!(e3, None);

    // Unstructured fallback scan still catches explicit "in <duration>" phrases without a "resets" keyword.
    let now = chrono::Utc::now().timestamp();
    let (_, e4) = extract_reset_time("Quota exceeded; retry in 45 minutes.");
    let e4 = e4.expect("explicit `in 45 minutes` must parse");
    assert!((e4 - (now + 45 * 60)).abs() <= 15);
}
