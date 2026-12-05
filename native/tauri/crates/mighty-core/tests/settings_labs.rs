//! MC-228 & MC-224: Settings › Labs registration, state persistence, and input sanitization.

use mighty_core::json::{JsonOut, Wire};
use mighty_core::locale::Locale;
use mighty_core::model::{AppSnapshot, USAGE_LIMIT_PROVIDERS};
use mighty_core::normalize;
use mighty_core::settings_sections::{self as sections, available};
use serde_json::Value;

fn read(text: &str) -> AppSnapshot {
    let value: Value = serde_json::from_str(text).unwrap();
    AppSnapshot::read(&value).unwrap()
}

fn saved(snapshot: &AppSnapshot) -> Value {
    let mut out = JsonOut::new();
    snapshot.write_with(&mut out, false, false);
    serde_json::from_str(&out.finish()).unwrap()
}

#[test]
fn labs_is_at_the_very_bottom_after_about_in_all_locales() {
    for lang in ["ko", "en", "ja", "zh"] {
        let locale = Locale::new(lang);
        let categories = available(&locale);
        assert!(categories.len() >= 2);
        let last = categories.last().unwrap();
        let before_last = &categories[categories.len() - 2];
        assert_eq!(before_last.id, "about", "{lang}: about precedes labs");
        assert_eq!(last.id, "labs", "{lang}: labs is the last category");
        assert_eq!(last.sections, vec![sections::LABS]);
        assert!(!last.title.trim().is_empty(), "{lang}: labs title is non-empty");
        assert_eq!(sections::title_of(&locale, sections::LABS), Some(last.title.clone()));
    }
}

#[test]
fn settings_pane_labs_survives_normalization() {
    let snapshot = AppSnapshot { settings_pane: Some("labs".into()), ..AppSnapshot::default() };
    let normalized = normalize::normalize(&snapshot, false).unwrap();
    assert_eq!(normalized.settings_pane.as_deref(), Some("labs"));
}

#[test]
fn labs_flags_defaults_and_round_trip() {
    let fresh = AppSnapshot::default();
    assert!(fresh.bots_enabled_on(), "bots (beta) defaults to ON so existing bots keep showing");
    assert!(!fresh.usage_limit_handoff_on(), "usage-limit handoff defaults to OFF");
    assert_eq!(fresh.usage_limit_agent_order(), USAGE_LIMIT_PROVIDERS.iter().map(|s| (*s).to_string()).collect::<Vec<_>>());
    let fresh_json = saved(&fresh);
    assert!(fresh_json.get("botsEnabled").is_none(), "unset botsEnabled is omitted");
    assert!(fresh_json.get("usageLimitHandoff").is_none(), "unset usageLimitHandoff is omitted");
    assert!(fresh_json.get("usageLimitAgents").is_none(), "unset usageLimitAgents is omitted");

    let configured = read(
        r#"{"version":1,"botsEnabled":false,"usageLimitHandoff":true,"usageLimitAgents":["codex","claude","codex","unknown","gemini"]}"#,
    );
    assert!(!configured.bots_enabled_on());
    assert!(configured.usage_limit_handoff_on());
    let normalized = normalize::normalize(&configured, false).unwrap();
    assert_eq!(normalized.usage_limit_agents.as_deref(), Some(&["codex".to_string(), "claude".to_string(), "gemini".to_string()][..]));
    let out = saved(&normalized);
    assert_eq!(out["botsEnabled"], false);
    assert_eq!(out["usageLimitHandoff"], true);
    assert_eq!(out["usageLimitAgents"], serde_json::json!(["codex", "claude", "gemini"]));

    // Explicit empty agent selection stays distinct from None.
    let empty = read(r#"{"version":1,"usageLimitHandoff":true,"usageLimitAgents":[]}"#);
    let normalized_empty = normalize::normalize(&empty, false).unwrap();
    assert_eq!(normalized_empty.usage_limit_agents, Some(vec![]));
    assert!(normalized_empty.usage_limit_agent_order().is_empty());
}

/// MC-244: loops are official from 0.7.0. The switch is in 일반 › 에이전트 창, so the error names that place and neither the label nor
/// the error calls loops a beta or sends anyone to 실험실.
#[test]
fn loop_off_error_points_to_general_settings_and_loops_are_not_called_beta() {
    for (lang, labs, beta) in [("ko", "실험실", "베타"), ("en", "Labs", "beta"), ("ja", "実験室", "ベータ"), ("zh", "实验室", "测试版")]
    {
        let locale = Locale::new(lang);
        let msg = locale.get("loop.host.error.off");
        let general = locale.get("settings.nav.general");
        let agents = locale.get("settings.agents.sectionTitle");
        assert!(msg.contains(&general) && msg.contains(&agents), "{lang}: expected '{general}' and '{agents}' in '{msg}'");
        let label = locale.get("loop.host.settings.toggle");
        for text in [&msg, &label] {
            assert!(!text.contains(labs), "{lang}: '{text}' still points to {labs}");
            assert!(!text.to_lowercase().contains(beta), "{lang}: '{text}' still says {beta}");
        }
    }
}
