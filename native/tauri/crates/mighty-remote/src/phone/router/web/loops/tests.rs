use super::*;

fn preview() -> (Draft, Map<String, Value>) {
    let limits = json!({"maxIterations":10,"maxMinutes":360,"maxCostUsd":5.0});
    let draft = Draft {
        at: Instant::now(),
        value: json!({
            "id":"ticket","workspaceId":"w","goal":"fix the title","limits":limits,
            "criteria":[{"id":"c1","text":"app check","check":{"kind":"verifyConfig","name":"app"}},{"id":"c2","text":"tests","check":{"kind":"command","command":"npm test"}}]
        }),
    };
    let input = json!({"workspaceId":"w","goal":"fix the title","draftId":"ticket","criteria":["c2"],"limits":limits});
    (draft, input.as_object().unwrap().clone())
}

#[test]
fn only_the_host_can_supply_a_command() {
    let (draft, mut input) = preview();
    input.get_mut("limits").unwrap()["maxIterations"] = json!(1);
    draft.resolve(&mut input).unwrap();
    assert_eq!(input["criteria"][0]["check"]["command"], "npm test");
    assert_eq!(input["criteria"].as_array().unwrap().len(), 1);
    assert!(!input.contains_key("draftId"));
    let mut value = draft.value;
    project(&mut value);
    assert!(!value.to_string().contains("npm test"));
}

#[test]
fn reject_swaps_stale_drafts_limits_and_criteria_injection() {
    let (mut draft, mut input) = preview();
    for (field, value) in [
        ("criteria", json!([{"id":"c2","check":{"command":"changed"}}])),
        ("criteria", json!(["c2", "c2"])),
        ("criteria", json!([])),
        ("criteria", json!(["other"])),
        ("workspaceId", json!("other")),
        ("draftId", json!("other")),
        ("goal", json!("different goal")),
        ("limits", json!({"maxIterations":11,"maxMinutes":10,"maxCostUsd":5.0})),
        ("limits", json!({"maxIterations":1,"maxMinutes":361,"maxCostUsd":5.0})),
        ("limits", json!({"maxIterations":1,"maxMinutes":10,"maxCostUsd":5.1})),
        ("limits", json!({"maxIterations":0,"maxMinutes":10,"maxCostUsd":0.01})),
    ] {
        let mut changed = input.clone();
        changed.insert(field.to_string(), value);
        assert!(draft.resolve(&mut changed).is_err(), "{field}");
    }
    draft.at -= Duration::from_secs(601);
    assert!(draft.resolve(&mut input).is_err());
}

#[test]
fn a_finished_loop_cannot_be_restarted_by_a_browser() {
    assert!(can_control("paused", "resume"));
    assert!(can_control("running", "pause"));
    assert!(!can_control("running", "resume"));
    for state in ["failed", "passed", "stopped", "draft", "unknown"] {
        for op in ["pause", "stop", "resume", "note", "merge", "forget"] {
            assert!(!can_control(state, op));
        }
    }
}
