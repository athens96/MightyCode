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
    assert!(can_control("paused", "proposal") && can_control("running", "proposal"));
    assert!(!can_control("running", "resume"));
    for state in ["failed", "passed", "stopped", "draft", "unknown"] {
        for op in ["pause", "stop", "resume", "note", "merge", "forget", "proposal"] {
            assert!(!can_control(state, op));
        }
    }
    // MC-578: only what an ended loop taught is answered after it.
    for (state, open) in [("passed", true), ("failed", true), ("stopped", true), ("running", false), ("paused", false), ("draft", false)] {
        assert_eq!(can_control(state, "point"), open, "{state}");
    }
}

/// MC-522: the browser draws the desktop's loop report from this, so it gets the report's figures and verdicts, and still no command,
/// folder, output, rubric or host error.
#[test]
fn the_loop_report_carries_figures_and_verdicts_but_nothing_of_the_computer() {
    let secret = "/Users/me/shop SECRET";
    let mut record = json!({
        "id":"l","workspaceId":"w","paneId":"p","title":"t","goal":"g","state":"failed","phase":"done","bot":"fixer",
        "criteria":[{"id":"c1","text":"tests","status":"failed","check":{"kind":"command","command":secret,"cwd":secret}}],
        "guard":{"protectedFiles":3,"testsAtStart":1,"testsNow":2,"skipsAdded":0,"flags":["testsRemoved"],"secret":secret,
            "touched":["src/a.test.ts","/Users/me/shop SECRET","C:\\Users\\me SECRET","../SECRET","~/SECRET","\\\\host\\SECRET"]},
        "baseline":{"at":"2026-12-01T00:00:00Z","passed":[],"failed":["c1"],"output":secret},
        "improve":{"lenses":["security"],"rounds":1,"extra":secret},
        "improvements":[{"round":1,"lens":"security","runId":"r","outcome":"kept","changedFiles":1,"added":2,"removed":0,"costUsd":0.1,
            "startedAt":"2026-12-01T00:00:00Z","earlierRuns":[secret],"revertedTree":secret}],
        "judge":"auto","rubric":secret,
        "judgements":[
            {"at":"a","verdict":"notMet","reason":"no tests","agent":"codex","costUsd":0.1,"extra":secret},
            {"at":"b","verdict":"unavailable","reason":secret,"costUsd":0.0}
        ],
        "proposals":{"autoAccept":true,"research":secret,"judgedTree":secret,
            "items":[{"id":"p1","stage":"direction","round":0,"title":"Recent first","status":"waiting","extra":secret}],
            "asks":[{"stage":"direction","round":0,"outcome":"unavailable","reason":secret,"agent":"codex"}]},
        "nextLoopPoint":{"at":"a","state":"proposed","situation":"when x","action":"do y","agent":"codex","entryId":secret,"extra":secret,
            "evidence":[{"kind":"criterion","n":1,"criterion":"c1","text":"tests","times":2,"extra":secret}]},
        "usedPoints":[{"id":"e0","text":"when a","extra":secret}],
        "stopReason":"sameFailure",
        "stopDetail":{"reason":"sameFailure","phase":"iteration","iteration":2,"command":secret,"message":secret,"output":secret,
            "criteria":[{"id":"c1","title":"tests","command":secret,"cwd":secret,"said":secret,"output":secret}]},
        "agentNotes":[{"id":"n","from":"dev","fromPaneId":secret,"text":"hi","at":"a"}],
        "mergeStep":{"stage":"stuck","note":secret},"cutOff":{"runs":[secret]},"usageLimitFallback":secret,"branch":secret
    });
    project(&mut record);
    assert!(!record.to_string().contains("SECRET"), "{record}");
    assert_eq!(record["guard"]["touched"], json!(["src/a.test.ts"]));
    assert_eq!(record["guard"]["testsNow"], 2);
    assert_eq!(record["stopDetail"], json!({"reason":"sameFailure","phase":"iteration","iteration":2}));
    assert_eq!(record["judgements"][0]["reason"], "no tests");
    assert_eq!(record["proposals"]["items"][0]["title"], "Recent first");
    assert_eq!(record["proposals"]["asks"][0], json!({"stage":"direction","round":0,"outcome":"unavailable","agent":"codex"}));
    assert_eq!(record["nextLoopPoint"]["evidence"], json!([{"kind":"criterion","n":1,"criterion":"c1","text":"tests","times":2}]));
    assert_eq!((record["nextLoopPoint"]["action"].as_str(), record["usedPoints"][0]["text"].as_str()), (Some("do y"), Some("when a")));
    assert_eq!(record["judgements"][1], json!({"at":"b","verdict":"unavailable","costUsd":0.0}));
    assert_eq!((record["bot"].as_str(), record["improvements"][0]["outcome"].as_str()), (Some("fixer"), Some("kept")));
}
