//! MC-212: in a run that uses Claude Code's Code Mode, a plan the person cancels stops Claude's code, and a plan the person sends
//! back is written again and asked for again: what the plan card answers is taken as it is in a run without Code Mode.
//!
//! The two fixtures are what Claude Code 2.1.334 printed for `claude --print --permission-mode plan` with Code Mode on and the app's
//! own approval channel, shortened. Claude was asked to present a plan and, once it was approved, to create a file. The answers
//! below are the frames that were written back to it in those runs. A run without Code Mode, cancelled the same way, ended the same
//! way (the same tool result, the same last frame).

mod common;

use std::sync::{Arc, Mutex};

use mighty_core::model::PlanRecord;
use mighty_run::code_mode::TOOL;
use mighty_run::permissions::{ChannelHooks, ClaudePermissionChannel, ToolPermissionRequest};
use mighty_run::plan_mode::{CANCEL_MESSAGE, PlanDecision, REVISE_MESSAGE, outcome};
use serde_json::{Value, json};

#[derive(Default)]
struct Lists {
    writes: Vec<String>,
    displays: Vec<ToolPermissionRequest>,
    records: Vec<PlanRecord>,
}

/// The approval channel of a run in a pane whose own mode is plan, with what it wrote and showed kept in lists.
struct Channel {
    lists: Arc<Mutex<Lists>>,
    value: ClaudePermissionChannel,
}

impl Channel {
    fn new() -> Channel {
        common::korean();
        let lists = Arc::new(Mutex::new(Lists::default()));
        let (w, e, p) = (lists.clone(), lists.clone(), lists.clone());
        let hooks = ChannelHooks {
            write: Arc::new(move |text| {
                w.lock().unwrap().writes.push(text.to_string());
                Ok(())
            }),
            emit: Arc::new(move |value| e.lock().unwrap().displays.push(value)),
            activity: Arc::new(|_, _| {}),
            warning: Arc::new(|message| panic!("a warning: {message}")),
            fail: Arc::new(|message| panic!("the channel failed: {message}")),
            plan: Arc::new(move |record| p.lock().unwrap().records.push(record)),
            clock: Arc::new(mighty_core::time::DateTimeOffset::now),
        };
        Channel { lists, value: ClaudePermissionChannel::new("run", "", hooks, "plan") }
    }

    fn writes(&self) -> Vec<Value> {
        self.lists.lock().unwrap().writes.iter().map(|line| common::json(line)).collect()
    }
    fn shown(&self) -> ToolPermissionRequest {
        self.lists.lock().unwrap().displays.last().cloned().expect("a card")
    }
    fn records(&self) -> Vec<PlanRecord> {
        self.lists.lock().unwrap().records.clone()
    }
}

/// A recording's frames. Code Mode's own tool is nowhere in what a `--print` run prints, and every call is one Claude's code made.
fn recorded(name: &str) -> Vec<Value> {
    let lines = common::recording(name);
    assert!(!lines.iter().any(|line| line.contains(&format!("\"name\":\"{TOOL}\""))), "{name}");
    let frames: Vec<Value> = lines.iter().map(|line| common::json(line)).collect();
    assert_eq!((&frames[0]["subtype"], &frames[0]["permissionMode"]), (&json!("init"), &json!("plan")), "{name}");
    assert!(calls(&frames).iter().all(|(id, _, _)| id.starts_with("toolu_cc_")), "{name}");
    frames
}

/// The calls of the stream, as (id, name, the file or plan the call names).
fn calls(frames: &[Value]) -> Vec<(String, String, String)> {
    frames
        .iter()
        .filter(|frame| frame["type"] == "assistant")
        .flat_map(|frame| frame["message"]["content"].as_array().cloned().unwrap_or_default())
        .filter(|block| block["type"] == "tool_use")
        .map(|block| {
            let about = block["input"]["file_path"].as_str().or(block["input"]["plan"].as_str()).unwrap_or_default().to_string();
            (block["id"].as_str().unwrap().to_string(), block["name"].as_str().unwrap().to_string(), about)
        })
        .collect()
}

/// The approval requests of the stream, as (the frame's line, its id, the call's id).
fn requests(frames: &[Value]) -> Vec<(String, String, String)> {
    frames
        .iter()
        .filter(|frame| frame["type"] == "control_request")
        .map(|frame| {
            assert_eq!(frame["request"]["tool_name"], "ExitPlanMode");
            (
                frame.to_string(),
                frame["request_id"].as_str().unwrap().to_string(),
                frame["request"]["tool_use_id"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// The result the stream gives the call `id`.
fn result_of<'a>(frames: &'a [Value], id: &str) -> &'a Value {
    frames
        .iter()
        .filter(|frame| frame["type"] == "user")
        .filter_map(|frame| frame["message"]["content"].as_array())
        .flatten()
        .find(|block| block["tool_use_id"] == id)
        .unwrap_or_else(|| panic!("the result of {id}"))
}

#[test]
fn a_cancelled_plan_stops_claudes_code() {
    let frames = recorded("claude-stream-code-mode-plan-cancelled");
    let asked = requests(&frames);
    assert_eq!(asked.len(), 1);
    let (request, request_id, call) = &asked[0];

    let channel = Channel::new();
    channel.value.receive(request).unwrap();
    assert!(channel.shown().can_answer_plan && channel.shown().state == "pending");
    let record = channel.value.answer_plan(request_id, &PlanDecision::cancel()).unwrap();
    // The frame Claude Code 2.1.334 was answered with in the recorded run.
    let taken = json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": {
        "behavior": "deny", "message": CANCEL_MESSAGE, "interrupt": true, "toolUseID": call,
    }}});
    assert_eq!(channel.writes(), [taken]);
    assert_eq!(record.outcome.as_deref(), Some(outcome::CANCELLED));
    assert_eq!(channel.shown().state, "denied");

    // Claude Code took it as a stop: the call failed, and nothing of Claude's code ran after it. The file the code was to write
    // once the plan was approved is never named; the one file written is the plan's own, before the plan was presented.
    assert_eq!(result_of(&frames, call)["is_error"], true);
    let made = calls(&frames);
    assert_eq!(made.iter().map(|(_, name, _)| name.as_str()).collect::<Vec<_>>(), ["Write", "ExitPlanMode"]);
    assert!(made[0].2.contains("/.claude/plans/") && !made.iter().any(|(_, _, about)| about.ends_with("/hello.txt")), "{made:?}");
    assert_eq!(made[1].0, *call);
    let at = frames.iter().position(|frame| frame["type"] == "control_request").unwrap();
    assert!(!frames[at..].iter().any(|frame| frame["type"] == "assistant"), "Claude said and did nothing more");
    // The run ends as a stopped turn does, which the app reads as the run it was told to stop.
    let last = frames.last().unwrap();
    assert_eq!((&last["type"], &last["subtype"], &last["is_error"]), (&json!("result"), &json!("error_during_execution"), &json!(true)));
    assert_eq!(last["permission_denials"][0]["tool_use_id"], call.as_str());
}

#[test]
fn a_plan_sent_back_is_written_again_and_asked_for_again() {
    let frames = recorded("claude-stream-code-mode-plan-revised");
    let asked = requests(&frames);
    assert_eq!(asked.len(), 2, "the plan, and the plan written again");
    let (first, second) = (&asked[0], &asked[1]);

    let channel = Channel::new();
    channel.value.receive(&first.0).unwrap();
    channel.value.answer_plan(&first.1, &PlanDecision::revise("Name the file hi.txt instead.")).unwrap();
    channel.value.receive(&second.0).unwrap();
    assert!(channel.shown().can_answer_plan && channel.shown().tool_use_id == second.2);
    channel.value.answer_plan(&second.1, &PlanDecision::approve_auto_edit()).unwrap();
    // The two frames Claude Code 2.1.334 was answered with in the recorded run.
    let said = format!("{REVISE_MESSAGE}Name the file hi.txt instead.");
    let taken = [
        json!({"type": "control_response", "response": {"subtype": "success", "request_id": first.1, "response": {
            "behavior": "deny", "message": said, "toolUseID": first.2,
        }}}),
        json!({"type": "control_response", "response": {"subtype": "success", "request_id": second.1, "response": {
            "behavior": "allow",
            "updatedInput": {},
            "updatedPermissions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}],
            "toolUseID": second.2,
        }}}),
    ];
    assert_eq!(channel.writes(), taken);
    let records = channel.records();
    assert_eq!(
        records.iter().map(|r| r.outcome.as_deref().unwrap_or_default()).collect::<Vec<_>>(),
        [outcome::REVISED, outcome::APPROVED_AUTO]
    );
    assert_eq!(records[0].feedback.as_deref(), Some("Name the file hi.txt instead."));
    assert!(records[0].plan.as_deref().unwrap_or_default().contains("/work/sample/hello.txt"), "{:?}", records[0].plan);
    assert!(records[1].plan.as_deref().unwrap_or_default().contains("/work/sample/hi.txt"), "{:?}", records[1].plan);

    // Claude read what the person said as the first call's result, stayed in plan mode and wrote the plan again; only after the
    // second plan was approved did the session leave plan mode and Claude's code write the file, under the name asked for.
    assert_eq!(result_of(&frames, &first.2)["content"], said.as_str());
    let made = calls(&frames);
    assert_eq!(
        made.iter().map(|(_, name, _)| name.as_str()).collect::<Vec<_>>(),
        ["Write", "ExitPlanMode", "Write", "ExitPlanMode", "Write", "Read"]
    );
    assert!(made[0].2.contains("/.claude/plans/") && made[2].2.contains("/.claude/plans/"), "the plan's own file: {made:?}");
    assert_eq!(made[4].2, "/work/sample/hi.txt");
    let modes: Vec<usize> = frames.iter().enumerate().filter(|(_, frame)| frame["subtype"] == "status").map(|(at, _)| at).collect();
    let approved = frames.iter().rposition(|frame| frame["type"] == "control_request").unwrap();
    assert_eq!(modes, [approved + 1], "the mode changes once, at the approval");
    assert_eq!(frames[approved + 1]["permissionMode"], "acceptEdits");
    assert_eq!((&frames.last().unwrap()["subtype"], &frames.last().unwrap()["is_error"]), (&json!("success"), &json!(false)));
}
