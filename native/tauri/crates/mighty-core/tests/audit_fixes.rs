//! Regression tests for audit fixes in mighty-core.

use std::collections::BTreeMap;

use chrono::Utc;
use mighty_core::automation::{
    action::fill_strict,
    engine,
    outside::unsafe_value,
    records::{History, RecordState, RunRecord},
    watch::TriggerEvent,
};
use mighty_core::model::PhaseModelsSnapshot;
use mighty_core::normalize;

fn empty_phase_models() -> PhaseModelsSnapshot {
    PhaseModelsSnapshot {
        claude_main: None,
        claude_opus_alias: None,
        claude_sonnet_alias: None,
        claude_haiku_alias: None,
        claude_subagent_default: None,
        codex_review_model: None,
        codex_subagent_default: None,
        codex_plan_mode_reasoning_effort: None,
        claude_main_effort: None,
        codex_main_effort: None,
        codex_subagent_effort: None,
    }
}

#[test]
fn literal_open_braces_cannot_bypass_command_injection_guard_or_fill_strict() {
    let mut fields = BTreeMap::new();
    fields.insert("pr.title".to_string(), "ok; rm -rf /".to_string());
    let event = TriggerEvent { fields: fields.clone(), ..TriggerEvent::default() };

    // A literal `{{` before `{{pr.title}}` previously made `placeholders` skip past `}}` and miss `pr.title`.
    let cmd = "echo '{{' {{pr.title}}";
    assert_eq!(unsafe_value(cmd, &event).map(|(name, _)| name), Some("pr.title".to_string()));

    // Missing placeholder after a literal `{{` must still be caught by `fill_strict`.
    let missing_cmd = "docker inspect -f '{{.Id' {{missing.field}}";
    assert_eq!(fill_strict(missing_cmd, &fields), Err("missing.field".to_string()));
}

#[test]
fn engine_record_targeted_transitions_update_exact_fifo_record_not_newest_queued() {
    let mut history = History::default();
    let now = Utc::now();
    let make = |id: &str| RunRecord {
        id: id.into(),
        workspace: "ws".into(),
        workspace_name: "ws".into(),
        origin: "app".into(),
        kind: "trigger".into(),
        name: id.into(),
        fired_at: now.to_rfc3339(),
        scheduled_for: None,
        finished_at: None,
        state: RecordState::Running,
        pane: Some("bot-pane".into()),
        reason: "test".into(),
        error: None,
        cost_usd: None,
        url: None,
        event_url: None,
        retry_of: None,
    };
    history.records.push(make("job-a"));
    history.records.push(make("job-b"));

    let blocked = engine::blocked_record(&mut history, "job-a").unwrap();
    assert_eq!(blocked.id, "job-a");
    assert_eq!(blocked.state, RecordState::Blocked);
    assert_eq!(history.get("job-b").unwrap().state, RecordState::Running);

    let resumed = engine::resumed_record(&mut history, "job-a").unwrap();
    assert_eq!(resumed.state, RecordState::Running);

    let finished = engine::finish_record(&mut history, "job-a", "completed", Some(0.25), "done", now).unwrap();
    assert_eq!(finished.id, "job-a");
    assert_eq!(finished.state, RecordState::Done);
    assert_eq!(history.get("job-b").unwrap().state, RecordState::Running);
}

#[test]
fn normalize_phase_models_keeps_codex_ultra_effort_and_rejects_claude_ultra() {
    let input = PhaseModelsSnapshot {
        codex_plan_mode_reasoning_effort: Some("ultra".into()),
        codex_main_effort: Some("ultra".into()),
        codex_subagent_effort: Some("ultra".into()),
        claude_main_effort: Some("ultra".into()),
        ..empty_phase_models()
    };
    let normalized = normalize::phase_models(Some(&input)).unwrap();
    assert_eq!(normalized.codex_plan_mode_reasoning_effort.as_deref(), Some("ultra"));
    assert_eq!(normalized.codex_main_effort.as_deref(), Some("ultra"));
    assert_eq!(normalized.codex_subagent_effort.as_deref(), Some("ultra"));
    assert_eq!(normalized.claude_main_effort, None);
}
