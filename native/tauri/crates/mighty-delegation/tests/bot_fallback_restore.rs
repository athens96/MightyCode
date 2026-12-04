//! MC-226: Standalone bot auto-restore decision after the primary provider's usage limit resets.

use mighty_core::model::BotFallbackOrigin;
use mighty_delegation::usage_limit::{DEFAULT_BOT_RESTORE_COOLDOWN_SECS, should_restore_bot_origin};

#[test]
fn restores_when_explicit_reset_epoch_has_passed_and_primary_is_ready() {
    let origin = BotFallbackOrigin {
        provider: "claude".into(),
        model: Some("default".into()),
        permission_mode: Some("acceptEdits".into()),
        given_mode: None,
        resets_at: Some("3:10pm".into()),
        resets_at_epoch: Some(5_000),
        switched_at_epoch: Some(1_000),
    };
    assert!(!should_restore_bot_origin(&origin, true, 4_999), "must wait until reset epoch");
    assert!(!should_restore_bot_origin(&origin, false, 6_000), "must not restore if primary is signed out / still exhausted");
    assert!(should_restore_bot_origin(&origin, true, 5_000), "restores once reset epoch reached and primary ready");
}

#[test]
fn restores_after_default_cooldown_when_reset_epoch_is_absent() {
    let origin = BotFallbackOrigin {
        provider: "codex".into(),
        model: None,
        permission_mode: Some("acceptEdits".into()),
        given_mode: None,
        resets_at: None,
        resets_at_epoch: None,
        switched_at_epoch: Some(10_000),
    };
    assert!(!should_restore_bot_origin(&origin, true, 10_000 + DEFAULT_BOT_RESTORE_COOLDOWN_SECS - 1));
    assert!(should_restore_bot_origin(&origin, true, 10_000 + DEFAULT_BOT_RESTORE_COOLDOWN_SECS));
}
