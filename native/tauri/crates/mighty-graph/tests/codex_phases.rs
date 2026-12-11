//! MC-326: a Codex run's output is the message Codex marked as its final answer, not commentary after it; without phases it is the last
//! message, as before.

mod common;

use mighty_graph::ExecutionGraphNode;
use mighty_graph::tracker::ExecutionGraphTracker;
use serde_json::{Value, json};

fn output(messages: &[(&str, Option<&str>)]) -> Option<String> {
    let mut tracker =
        ExecutionGraphTracker::new("c1", Some("go"), "codex", None, Box::new(|_: &ExecutionGraphNode| {}), None, None, common::ko());
    tracker.consume(&json!({"type": "thread.started", "thread_id": "019a0000-0000-7000-8000-000000000001"}));
    tracker.consume(&json!({"type": "turn.started"}));
    for (index, (text, phase)) in messages.iter().enumerate() {
        let mut item = json!({"id": format!("m{index}"), "type": "agent_message", "text": text});
        if let Some(phase) = phase {
            item["phase"] = Value::from(*phase);
        }
        tracker.consume(&json!({"type": "item.completed", "item": item}));
    }
    tracker.build_run(true).and_then(|run| run.final_output)
}

#[test]
fn the_final_answer_is_the_runs_output() {
    let looking = ("Looking at the tests.", Some("commentary"));
    let fixed = ("Fixed both tests.", Some("final_answer"));
    let after = ("Cleaning up.", Some("commentary"));
    assert_eq!(output(&[looking, fixed]).as_deref(), Some("Fixed both tests."), "commentary, then the final answer");
    assert_eq!(output(&[fixed, after]).as_deref(), Some("Fixed both tests."), "commentary after the final answer leaves it");
    assert_eq!(output(&[looking, after]).as_deref(), Some("Cleaning up."), "no final answer: the last message");
    assert_eq!(output(&[("First.", None), ("Second.", None)]).as_deref(), Some("Second."), "no phases: the last message, as before");
}
