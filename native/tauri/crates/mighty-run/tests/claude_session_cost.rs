use std::sync::{Arc, Mutex};

use mighty_core::model::SessionUsage;
use mighty_run::usage::SessionUsageTracker;
use serde_json::json;

fn tracker() -> (SessionUsageTracker, Arc<Mutex<Vec<SessionUsage>>>) {
    let seen: Arc<Mutex<Vec<SessionUsage>>> = Arc::default();
    let sink = seen.clone();
    let tracker = SessionUsageTracker::new("claude", Some(Box::new(move |u| sink.lock().unwrap().push(u))));
    (tracker, seen)
}

fn result(cost: f64, input: i64) -> serde_json::Value {
    json!({"type":"result","session_id":"s1","total_cost_usd":cost,
        "modelUsage":{"claude-opus-5-5":{"inputTokens":input,"cacheReadInputTokens":0,"cacheCreationInputTokens":0,"outputTokens":100}}})
}

// MC-430: a steered follow-up ends with a second `result` in the same run; its grown session total replaces the first.
#[test]
fn a_second_result_in_the_same_run_carries_the_grown_session_cost() {
    let (mut t, seen) = tracker();
    t.consume(&json!({"type":"system","subtype":"init","session_id":"s1","model":"claude-opus-5-5"}));
    t.consume(&result(1.0, 1000));
    t.consume(&result(2.5, 3000));
    let last = seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(last.cost_usd, Some(2.5));
    assert_eq!(last.cost_scope.as_deref(), Some("session"));
    assert_eq!(last.total_tokens, Some(3100));
}

#[test]
fn the_cost_the_mods_reported_is_not_overridden_by_a_result() {
    let (mut t, seen) = tracker();
    t.consume(&json!({"type":"system","subtype":"init","session_id":"s1","model":"claude-opus-5-5"}));
    t.consume_mod(&json!({"event":"session.usage","claudeSessionId":"s1","sequence":1,
        "usage":{"provider":"claude","tokenScope":"run","providerSessionId":"s1","source":"claude.mods","costUSD":3.0,"costScope":"session","updatedAt":"2026-12-16T00:00:00Z"}}));
    t.consume(&result(2.5, 3000));
    let last = seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(last.cost_usd, Some(3.0));
}

fn mod_cost(sequence: i64, cost: f64) -> serde_json::Value {
    json!({"event":"session.usage","claudeSessionId":"s1","sequence":sequence,
        "usage":{"provider":"claude","tokenScope":"session","providerSessionId":"s1","source":"claude.mods","costUSD":cost,"costScope":"session","updatedAt":"2026-12-18T00:00:00Z"}})
}

// MC-474: the mods and the `result` report the same running total (Claude Code 2.1.352 restores it when a session resumes and
// both read it), but the mods post on their own: the highest reading of the run stands, whichever came first.
#[test]
fn the_run_ends_on_the_highest_session_cost_either_source_reported() {
    let (mut t, seen) = tracker();
    t.consume(&json!({"type":"system","subtype":"init","session_id":"s1","model":"claude-opus-5-5"}));
    t.consume_mod(&mod_cost(1, 5_300.0));
    t.consume(&result(5_306.99, 3000));
    assert_eq!(seen.lock().unwrap().last().unwrap().cost_usd, Some(5_306.99));
    // A late post with the reading from before the turn does not take it back.
    t.consume_mod(&mod_cost(2, 5_300.5));
    assert_eq!(seen.lock().unwrap().last().unwrap().cost_usd, Some(5_306.99));
    // A steered follow-up grows it again, from either source.
    t.consume_mod(&mod_cost(3, 5_310.0));
    assert_eq!(seen.lock().unwrap().last().unwrap().cost_usd, Some(5_310.0));
    assert_eq!(seen.lock().unwrap().last().unwrap().cost_scope.as_deref(), Some("session"));
}
