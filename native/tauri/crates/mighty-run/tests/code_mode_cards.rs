//! MC-209: in a run that uses Claude Code's Code Mode (a continued Code Mode session, MC-196), Claude's question and Claude's plan
//! still reach the pane as the question card and the plan card, and what the cards answer is what Claude Code takes.
//!
//! The two fixtures are what Claude Code 2.1.334 printed for `claude --print` with Code Mode on and the app's own approval channel
//! (`--permission-prompt-tool stdio`), shortened: Claude's code called `AskUserQuestion` in one and `ExitPlanMode` (under
//! `--permission-mode plan`) in the other. The answers below are the frames that were written back to it in those runs, after which it
//! went on: the question's tool result names the answer, and the plan's approval switched the session to `acceptEdits`.

mod common;

use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use mighty_core::model::{AgentActivity, PlanRecord};
use mighty_run::code_mode::TOOL;
use mighty_run::parser::{OutputParser, ParserHooks};
use mighty_run::permissions::{ChannelHooks, ClaudePermissionChannel, ToolPermissionRequest};
use mighty_run::plan_mode::{PlanDecision, outcome};
use mighty_run::questionnaire::{UserQuestionAnswer, UserQuestionnaire};
use serde_json::{Value, json};

#[derive(Default)]
struct Lists {
    writes: Vec<String>,
    warnings: Vec<String>,
    displays: Vec<ToolPermissionRequest>,
    records: Vec<PlanRecord>,
}

/// The approval channel of a run, with what it wrote and showed kept in lists instead of going to a CLI and a pane.
struct Channel {
    lists: Arc<Mutex<Lists>>,
    value: ClaudePermissionChannel,
}

impl Channel {
    fn new(pane_mode: &str) -> Channel {
        common::korean();
        let lists = Arc::new(Mutex::new(Lists::default()));
        let (w, e, warn, p) = (lists.clone(), lists.clone(), lists.clone(), lists.clone());
        let hooks = ChannelHooks {
            write: Arc::new(move |text| {
                w.lock().unwrap().writes.push(text.to_string());
                Ok(())
            }),
            emit: Arc::new(move |value| e.lock().unwrap().displays.push(value)),
            activity: Arc::new(|_, _| {}),
            warning: Arc::new(move |message| warn.lock().unwrap().warnings.push(message.to_string())),
            fail: Arc::new(|message| panic!("the channel failed: {message}")),
            plan: Arc::new(move |record| p.lock().unwrap().records.push(record)),
            clock: Arc::new(mighty_core::time::DateTimeOffset::now),
        };
        Channel { lists, value: ClaudePermissionChannel::new("run", "", hooks, pane_mode) }
    }

    fn writes(&self) -> Vec<Value> {
        self.lists.lock().unwrap().writes.iter().map(|line| common::json(line)).collect()
    }
    fn shown(&self) -> ToolPermissionRequest {
        self.lists.lock().unwrap().displays.last().cloned().expect("a card")
    }
    fn warnings(&self) -> Vec<String> {
        self.lists.lock().unwrap().warnings.clone()
    }
    fn records(&self) -> Vec<PlanRecord> {
        self.lists.lock().unwrap().records.clone()
    }
}

/// A recording's frames, with the one approval request Claude Code made in it.
fn recorded(name: &str) -> (Vec<Value>, String) {
    let lines = common::recording(name);
    let frames: Vec<Value> = lines.iter().map(|line| common::json(line)).collect();
    // Code Mode's own tool is nowhere in what a `--print` run prints: not among the tools it starts with, not as a call.
    assert_eq!(frames[0]["subtype"], "init");
    assert!(!frames[0]["tools"].as_array().unwrap().iter().any(|tool| tool == TOOL), "{name}");
    assert!(!lines.iter().any(|line| line.contains(&format!("\"name\":\"{TOOL}\""))), "{name}");
    let asked: Vec<&String> = lines.iter().filter(|line| line.contains("\"type\":\"control_request\"")).collect();
    assert_eq!(asked.len(), 1, "{name}: one approval request");
    (frames, asked[0].clone())
}

/// The last state of each tool call the stream names, in the order the calls were made.
fn calls(name: &str) -> Vec<AgentActivity> {
    let seen: Arc<Mutex<Vec<AgentActivity>>> = Arc::default();
    let activities = seen.clone();
    let hooks = ParserHooks { activity: Some(Arc::new(move |value| activities.lock().unwrap().push(value))), ..ParserHooks::default() };
    let parser = OutputParser::new("claude", "run", hooks);
    for line in common::recording(name) {
        parser.parse(&line);
    }
    parser.flush();
    assert!(!parser.failed(), "{name}");
    let mut calls: Vec<AgentActivity> = Vec::new();
    for activity in seen.lock().unwrap().iter().filter(|activity| activity.tool_name.is_some()) {
        match calls.iter_mut().find(|call| call.id == activity.id) {
            Some(call) => *call = activity.clone(),
            None => calls.push(activity.clone()),
        }
    }
    calls
}

fn names(calls: &[AgentActivity]) -> Vec<&str> {
    calls.iter().map(|call| call.tool_name.as_deref().unwrap_or_default()).collect()
}

#[test]
fn a_question_claudes_code_asks_is_the_question_card() {
    const NAME: &str = "claude-stream-code-mode-question";
    let (frames, request) = recorded(NAME);
    let asked = common::json(&request);
    let (request_id, call) = (asked["request_id"].as_str().unwrap(), asked["request"]["tool_use_id"].as_str().unwrap());
    // The call is one Claude's code made (`toolu_cc_…`), asked for under the tool's own name.
    assert!(call.starts_with("toolu_cc_"), "{call}");
    assert_eq!(asked["request"]["tool_name"], "AskUserQuestion");

    let channel = Channel::new("default");
    channel.value.receive(&request).unwrap();
    let card = channel.shown();
    assert_eq!((card.tool_name.as_str(), card.tool_use_id.as_str(), card.state.as_str()), ("AskUserQuestion", call, "pending"));
    assert!(card.can_answer_questions && !card.can_allow, "answered on the question card, never by a plain allow");
    let questions = UserQuestionnaire::parse(&card.input_json).expect("the card reads the questions whole");
    assert_eq!(questions.questions.len(), 1);
    assert!(channel.writes().is_empty() && channel.warnings().is_empty());

    let answers: IndexMap<String, UserQuestionAnswer> =
        IndexMap::from([("Which color do you prefer?".to_string(), UserQuestionAnswer::new(&["Blue"], None))]);
    channel.value.answer_questions(request_id, &answers).unwrap();
    // The frame Claude Code 2.1.334 was answered with in the recorded run.
    let taken = json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": {
        "behavior": "allow",
        "updatedInput": {
            "questions": [{"question": "Which color do you prefer?", "header": "Color", "multiSelect": false,
                "options": [{"label": "Red", "description": "The color red"}, {"label": "Blue", "description": "The color blue"}]}],
            "answers": {"Which color do you prefer?": "Blue"},
        },
        "toolUseID": call,
    }}});
    assert_eq!(channel.writes(), [taken]);
    assert_eq!(channel.shown().state, "answered");

    // And Claude Code went on with that answer.
    let result = frames.iter().find(|frame| frame["type"] == "user").expect("the call's result");
    assert_eq!(result["message"]["content"][0]["tool_use_id"], call);
    assert!(result["message"]["content"][0]["content"].as_str().unwrap().contains("\"Which color do you prefer?\"=\"Blue\""));
    assert_eq!(frames.last().unwrap()["result"], "Blue");

    // In the pane's activity the call is Claude's question, waiting for the person until it is answered.
    let calls = calls(NAME);
    assert_eq!(names(&calls), ["AskUserQuestion"]);
    assert_eq!(calls[0].state, "completed");
}

#[test]
fn a_plan_claudes_code_presents_is_the_plan_card() {
    const NAME: &str = "claude-stream-code-mode-plan";
    let (frames, request) = recorded(NAME);
    assert_eq!(frames[0]["permissionMode"], "plan");
    let asked = common::json(&request);
    let (request_id, call) = (asked["request_id"].as_str().unwrap(), asked["request"]["tool_use_id"].as_str().unwrap());
    assert!(call.starts_with("toolu_cc_"), "{call}");
    assert_eq!(asked["request"]["tool_name"], "ExitPlanMode");

    let channel = Channel::new("plan");
    channel.value.receive(&request).unwrap();
    let card = channel.shown();
    assert_eq!((card.tool_name.as_str(), card.tool_use_id.as_str(), card.state.as_str()), ("ExitPlanMode", call, "pending"));
    assert!(card.can_answer_plan && !card.can_allow && card.reason.is_none(), "answered on the plan card: {:?}", card.reason);
    assert!(channel.value.respond(request_id, true).is_err(), "a plan is never allowed as a tool call");

    let record = channel.value.answer_plan(request_id, &PlanDecision::approve_auto_edit()).unwrap();
    // The frame Claude Code 2.1.334 was answered with in the recorded run.
    let taken = json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": {
        "behavior": "allow",
        "updatedInput": {},
        "updatedPermissions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}],
        "toolUseID": call,
    }}});
    assert_eq!(channel.writes(), [taken]);
    assert_eq!(record.outcome.as_deref(), Some(outcome::APPROVED_AUTO));
    assert!(record.plan.as_deref().unwrap_or_default().starts_with("1. Create /work/sample/hello.txt"), "{:?}", record.plan);
    assert_eq!(channel.records(), [record]);
    assert_eq!(channel.shown().state, "allowed");

    // Claude Code took it: the session left plan mode for the mode the approval named, and Claude's code went on to write the file.
    let at = frames.iter().position(|frame| frame["type"] == "control_request").unwrap();
    assert_eq!((&frames[at + 1]["subtype"], &frames[at + 1]["permissionMode"]), (&json!("status"), &json!("acceptEdits")));
    assert!(frames[at + 2]["message"]["content"][0]["content"].as_str().unwrap().starts_with("User has approved your plan."));

    let calls = calls(NAME);
    assert_eq!(names(&calls), ["Write", "ExitPlanMode", "Write", "Bash", "Bash"]);
    assert!(calls.iter().all(|call| call.state == "completed"), "{calls:?}");
    assert_eq!(calls[2].summary, "/work/sample/hello.txt");
}
