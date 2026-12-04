//! Security regression tests for standalone bot auto-restore permission non-escalation (Fix 2)
//! and async TOCTOU / sleep / budget revalidation before in-place fallback (Fix 3).

use mighty_delegation::usage_limit::{
    EligibilityContext, FallbackTarget, RevalidateFallbackInput, restored_bot_permission, revalidate_in_place_fallback,
};

#[test]
fn bot_restore_never_escalates_past_user_permission_downgrade() {
    // 1. Normal cross-provider narrowing (claude:auto -> gemini:acceptEdits) with no user downgrade restores losslessly.
    assert_eq!(restored_bot_permission("claude", Some("auto"), Some("acceptEdits"), "gemini", "acceptEdits").as_deref(), Some("auto"),);

    // 2. Normal symmetric fallback (claude:fullAccess -> codex:fullAccess) restores fullAccess when untouched.
    assert_eq!(
        restored_bot_permission("claude", Some("fullAccess"), Some("fullAccess"), "codex", "fullAccess").as_deref(),
        Some("fullAccess"),
    );

    // 3. User downgraded bot while on fallback (codex:fullAccess -> codex:onRequest [WritesUnasked]):
    //    restoring to Claude MUST cap at acceptEdits ([WritesUnasked]), NEVER escalating back to fullAccess or auto.
    assert_eq!(
        restored_bot_permission("claude", Some("fullAccess"), Some("fullAccess"), "codex", "onRequest").as_deref(),
        Some("acceptEdits"),
    );

    // 4. User downgraded bot to codex:manual ([RunsUnasked], no write access):
    //    Claude has plan ([]) which grants no extra capabilities; must never restore manual/acceptEdits/fullAccess.
    assert_eq!(restored_bot_permission("claude", Some("fullAccess"), Some("fullAccess"), "codex", "manual").as_deref(), Some("plan"),);

    // 5. User downgraded Codex-origin bot to claude:manual ([WritesAsking]):
    //    Every Codex mode grants RunsUnasked or WritesUnasked, which claude:manual does NOT allow.
    //    Must refuse auto-restore (`None`) instead of silently escalating capabilities.
    assert_eq!(restored_bot_permission("codex", Some("fullAccess"), Some("fullAccess"), "claude", "manual"), None,);

    // 6. Tampered/missing origin_mode must still be bounded strictly by current_mode.
    assert_eq!(restored_bot_permission("claude", None, Some("onRequest"), "codex", "onRequest").as_deref(), Some("acceptEdits"),);
    assert_eq!(
        restored_bot_permission("claude", Some("bogusMode"), Some("onRequest"), "codex", "onRequest").as_deref(),
        Some("acceptEdits"),
    );
}

/// The agents on the way may narrow the mode twice: untouched, the bot's own comes back; lowered by the person, it is capped, not refused.
#[test]
fn bot_restore_tells_a_lowered_permission_from_a_narrowed_one() {
    // codex:acceptEdits -> gemini:acceptEdits -> claude:acceptEdits, nobody touched it.
    let back = |given: &str, current: &str| restored_bot_permission("codex", Some("acceptEdits"), Some(given), "claude", current);
    assert_eq!(back("acceptEdits", "acceptEdits").as_deref(), Some("acceptEdits"));
    // claude:auto lowered by hand to claude:acceptEdits: no commands unasked on Codex either.
    assert_eq!(back("auto", "acceptEdits").as_deref(), Some("onRequest"));
    // codex:acceptEdits lowered to onRequest: Claude may not run commands unasked again.
    let claude = restored_bot_permission("claude", Some("auto"), Some("acceptEdits"), "codex", "onRequest");
    assert_eq!(claude.as_deref(), Some("acceptEdits"));
}

fn eligible() -> EligibilityContext {
    EligibilityContext { labs_enabled: true, is_ssh: false, is_remote_mirror: false, is_delegation_child: false, is_compare_member: false }
}

#[test]
fn in_place_fallback_revalidation_closes_toctou_sleep_budget_and_downgrade_races() {
    let auto = FallbackTarget::Auto;
    let base = RevalidateFallbackInput {
        eligibility: eligible(),
        target: &auto,
        expected_provider: "claude",
        live_provider: "claude",
        live_permission_mode: "fullAccess",
        planned_provider: "codex",
        is_running: false,
        bot_asleep: false,
        bot_budget_exceeded: false,
    };

    // Baseline passes with fullAccess preserved.
    let ok = revalidate_in_place_fallback(&base).expect("baseline eligible");
    assert_eq!(ok.provider, "codex");
    assert_eq!(ok.permission_mode, "fullAccess");

    // Concurrent permission downgrade during async git check narrows the fallback mode instead of using stale fullAccess.
    let downgraded = revalidate_in_place_fallback(&RevalidateFallbackInput { live_permission_mode: "acceptEdits", ..base })
        .expect("downgraded acceptEdits still maps safely to codex:onRequest");
    assert_eq!(downgraded.permission_mode, "onRequest");

    // Concurrent downgrade to non-editing mode (`plan`) aborts fallback cleanly.
    assert!(revalidate_in_place_fallback(&RevalidateFallbackInput { live_permission_mode: "plan", ..base }).is_none());

    // Bot put to sleep or daily spending cap exhausted blocks automatic switch to another paid provider.
    assert!(revalidate_in_place_fallback(&RevalidateFallbackInput { bot_asleep: true, ..base }).is_none());
    assert!(revalidate_in_place_fallback(&RevalidateFallbackInput { bot_budget_exceeded: true, ..base }).is_none());

    // Labs switch disabled, fallback toggled off, manual provider switch, or concurrent run started all abort cleanly.
    assert!(
        revalidate_in_place_fallback(&RevalidateFallbackInput {
            eligibility: EligibilityContext { labs_enabled: false, ..eligible() },
            ..base
        })
        .is_none()
    );
    assert!(revalidate_in_place_fallback(&RevalidateFallbackInput { target: &FallbackTarget::Off, ..base }).is_none());
    assert!(revalidate_in_place_fallback(&RevalidateFallbackInput { live_provider: "gemini", ..base }).is_none());
    assert!(revalidate_in_place_fallback(&RevalidateFallbackInput { is_running: true, ..base }).is_none());

    // Live target narrowed to a different specific provider than originally planned aborts cleanly.
    let other_specific = FallbackTarget::Specific("gemini".into());
    assert!(revalidate_in_place_fallback(&RevalidateFallbackInput { target: &other_specific, ..base }).is_none());
}
