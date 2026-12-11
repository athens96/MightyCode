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
fn a_run_is_its_record_s_whatever_an_earlier_app_left() {
    let record = |id: &str, state: &str, pane: &str| -> RunRecord {
        serde_json::from_value(serde_json::json!({
            "id": id, "workspace": "w", "name": id, "origin": "app", "kind": "schedule", "firedAt": "2026-11-30T09:00:00Z",
            "state": state, "pane": pane
        }))
        .unwrap()
    };
    let set = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<std::collections::HashSet<_>>();
    let records = [
        record("stale", "running", "p"),
        record("kept", "blocked", "p"),
        record("over", "done", "p"),
        record("a", "running", "p"),
        record("b", "running", "p"),
        record("elsewhere", "running", "q"),
    ];
    let of = |waiting: &[&str], left: &[&str]| engine::active(&records, "p", &set(waiting), &set(left)).map(|r| r.id.as_str());
    assert_eq!(of(&["b"], &["stale", "kept"]), Some("a"), "this app's, not one left");
    assert_eq!(of(&["a"], &["stale", "kept"]), Some("b"), "the first one ended and is being settled");
    assert_eq!(of(&["a", "b"], &["stale", "kept"]), Some("kept"), "a run the daemon kept, with others queued behind it");
    assert_eq!(of(&[], &[]), Some("stale"), "the oldest of this app's");
    assert!(engine::active(&records, "none", &set(&[]), &set(&[])).is_none());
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
        steps: vec![],
        times: 0,
        retry_of: None,
        snapshot: None,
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
