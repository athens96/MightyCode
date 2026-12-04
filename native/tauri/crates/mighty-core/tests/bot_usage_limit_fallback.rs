//! MC-226: Standalone bot usage-limit fallback serialization, normalization, and BotSpec validation.

use std::sync::Arc;

use mighty_core::bot_spec::BotSpec;
use mighty_core::json::{JsonOut, Wire};
use mighty_core::model::{AppSnapshot, BotFallbackOrigin, PaneBot, RunSession, Workspace};
use mighty_core::normalize;
use serde_json::Value;

#[test]
fn pane_bot_fallback_and_origin_round_trip_and_normalize() {
    let ws = Workspace {
        id: Some("bots".into()),
        name: Some("Bots".into()),
        path: Some(if cfg!(windows) { r"C:\bots".into() } else { "/bots".into() }),
        bot_home: Some(true),
        ..Workspace::default()
    };
    let pane = RunSession {
        id: Some("b1".into()),
        workspace_id: Some("bots".into()),
        kind: Some("claude".into()),
        provider: Some("codex".into()),
        bot: Some(PaneBot {
            handle: "helper".into(),
            instructions: Some("Watch issues".into()),
            auto: Some(false),
            asleep: None,
            budget_per_day: Some(5.0),
            usage_limit_fallback: Some("AUTO".into()),
            fallback_origin: Some(BotFallbackOrigin {
                provider: "claude".into(),
                model: Some("claude-sonnet-4-5".into()),
                permission_mode: Some("acceptEdits".into()),
                given_mode: Some("onRequest".into()),
                resets_at: Some("3:10pm (Asia/Seoul)".into()),
                resets_at_epoch: Some(1_796_281_800),
                switched_at_epoch: Some(1_796_270_000),
            }),
        }),
        ..RunSession::default()
    };
    let snap = AppSnapshot { workspaces: Some(vec![ws]), sessions: Some(vec![Arc::new(pane)]), ..AppSnapshot::default() };
    let normalized = normalize::normalize(&snap, false).unwrap();
    let bot = normalized.session("b1").unwrap().bot.as_ref().unwrap();
    assert_eq!(bot.usage_limit_fallback.as_deref(), Some("auto"));
    let origin = bot.fallback_origin.as_ref().unwrap();
    assert_eq!(origin.provider, "claude");
    assert_eq!(origin.permission_mode.as_deref(), Some("acceptEdits"));
    assert_eq!(origin.resets_at_epoch, Some(1_796_281_800));

    let mut out = JsonOut::new();
    normalized.write_with(&mut out, true, false);
    let parsed: Value = serde_json::from_str(&out.finish()).unwrap();
    let reloaded = AppSnapshot::read(&parsed).unwrap();
    assert_eq!(reloaded.session("b1").unwrap().bot, normalized.session("b1").unwrap().bot);
}

#[test]
fn bot_spec_validates_usage_limit_fallback_strictly() {
    let providers = &mighty_core::wire::PROVIDERS;
    let perms = normalize::permission_modes;

    let ok_auto = BotSpec::parse(r#"{"name":"watcher","agent":"claude","usageLimitFallback":"auto"}"#).unwrap();
    assert!(ok_auto.validate(providers, perms).is_ok());

    let ok_specific = BotSpec::parse(r#"{"name":"watcher","agent":"claude","usageLimitFallback":"codex"}"#).unwrap();
    assert!(ok_specific.validate(providers, perms).is_ok());

    let ok_off = BotSpec::parse(r#"{"name":"watcher","agent":"claude","workspace":"my-repo","usageLimitFallback":"off"}"#).unwrap();
    assert!(ok_off.validate(providers, perms).is_ok());

    // Workspace bot cannot set usageLimitFallback.
    let bad_workspace = BotSpec::parse(r#"{"name":"watcher","agent":"claude","workspace":"my-repo","usageLimitFallback":"auto"}"#).unwrap();
    assert!(bad_workspace.validate(providers, perms).is_err());

    // Self-fallback rejected.
    let bad_self = BotSpec::parse(r#"{"name":"watcher","agent":"claude","usageLimitFallback":"claude"}"#).unwrap();
    assert!(bad_self.validate(providers, perms).is_err());

    // Unsupported provider rejected.
    let bad_provider = BotSpec::parse(r#"{"name":"watcher","agent":"claude","usageLimitFallback":"pi"}"#).unwrap();
    assert!(bad_provider.validate(providers, perms).is_err());
}
