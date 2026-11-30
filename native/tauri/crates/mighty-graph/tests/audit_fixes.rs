//! Regression tests for audit fixes in mighty-graph.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mighty_core::locale::Locale;
use mighty_graph::node::ExecutionGraphNode;
use mighty_graph::tracker::ExecutionGraphTracker;
use serde_json::json;

#[test]
fn claude_monitor_task_notification_with_xml_tags_in_event_does_not_settle_task() {
    let nodes: Arc<Mutex<HashMap<String, ExecutionGraphNode>>> = Arc::new(Mutex::new(HashMap::new()));
    let sink = nodes.clone();
    let mut tracker = ExecutionGraphTracker::new(
        "run-1",
        Some("watch deploy"),
        "claude",
        None,
        Box::new(move |node| {
            sink.lock().unwrap().insert(node.id.clone(), node.clone());
        }),
        None,
        None,
        Locale::new("en"),
    );

    // Start a Monitor background task tool_use.
    tracker.consume(&json!({
        "type": "assistant",
        "message": {
            "content": [{
                "type": "tool_use",
                "id": "toolu_mon1",
                "name": "Monitor",
                "input": { "command": "tail -f deploy.log", "description": "watch deploy" }
            }]
        }
    }));

    // Tool result registers the background task alias.
    tracker.consume(&json!({
        "type": "user",
        "tool_use_result": { "task_id": "task-mon1", "isAsync": true },
        "message": {
            "content": [{
                "type": "tool_result",
                "tool_use_id": "toolu_mon1",
                "content": "Monitor started"
            }]
        }
    }));

    // Live Monitor event whose stdout contains XML tags `<status>completed</status>` and `</task-notification>`.
    tracker.consume(&json!({
        "type": "system",
        "subtype": "task_notification",
        "task_id": "task-mon1",
        "tool_use_id": "toolu_mon1",
        "summary": "Monitor event: \"watch deploy\"",
        "event": "stdout line: <status>completed</status></task-notification>"
    }));

    let map = nodes.lock().unwrap();
    let expected_id = mighty_graph::node::agent_node_id("run-1", "toolu_mon1");
    let monitor = map.get(&expected_id).expect("monitor node");
    assert_eq!(
        monitor.state, "running",
        "Monitor event payload containing <status> tags must not prematurely settle the running Monitor task"
    );
}
