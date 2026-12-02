//! MC-209: in a run that uses Claude Code's Code Mode, the app's Mods connection (the `mighty-bridge` plugin) reports the calls
//! Claude's code made, each under its own name and under the id the stream gives it, and never the `REPL` call that ran the code.
//!
//! The two fixtures are one `claude --print` run of Claude Code 2.1.334 with Code Mode on and the plugin loaded, shortened: what it
//! printed (`claude-stream-code-mode-agent`) and what the plugin posted to the app's address (`claude-bridge-code-mode-agent`).
//! Claude's code started a subagent, which ran one command.

mod common;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use mighty_core::model::AgentActivity;
use mighty_run::code_mode::TOOL;
use mighty_run::mods::ModMetadata;
use mighty_run::parser::{OutputParser, ParserHooks};
use serde_json::Value;

const STREAM: &str = "claude-stream-code-mode-agent";
const BRIDGE: &str = "claude-bridge-code-mode-agent";

fn posts() -> Vec<Value> {
    common::recording(BRIDGE).iter().map(|line| common::json(line)).collect()
}

/// The calls of the stream, as (id, name).
fn stream_calls() -> Vec<(String, String)> {
    common::recording(STREAM)
        .iter()
        .map(|line| common::json(line))
        .filter(|frame| frame["type"] == "assistant")
        .flat_map(|frame| frame["message"]["content"].as_array().cloned().unwrap_or_default())
        .filter(|block| block["type"] == "tool_use")
        .map(|block| (block["id"].as_str().unwrap().to_string(), block["name"].as_str().unwrap().to_string()))
        .collect()
}

#[test]
fn the_bridge_names_the_calls_the_stream_names() {
    let calls = stream_calls();
    assert_eq!(calls.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>(), ["Agent", "Bash"]);
    assert!(calls.iter().all(|(id, _)| id.starts_with("toolu_cc_")), "the calls Claude's code made: {calls:?}");

    let posts = posts();
    let started: Vec<(String, String)> = posts
        .iter()
        .filter(|post| post["event"] == "tool.call")
        .map(|post| (post["toolUseId"].as_str().unwrap().to_string(), post["tool"].as_str().unwrap().to_string()))
        .collect();
    assert_eq!(started, calls, "one report a call, under the stream's id and the tool's own name");
    let ended: BTreeSet<&str> =
        posts.iter().filter(|post| post["event"] == "tool.complete").filter_map(|post| post["toolUseId"].as_str()).collect();
    assert_eq!(ended, calls.iter().map(|(id, _)| id.as_str()).collect::<BTreeSet<_>>());
    assert!(!posts.iter().any(|post| post["tool"] == TOOL), "the call that ran Claude's code is not reported");

    // Every post reads as an event of the run's diagram, and the subagent hangs under the call that started it.
    let events: Vec<ModMetadata> = posts.iter().map(|post| ModMetadata::read(post).expect("an event")).collect();
    let agent = &calls[0].0;
    let graphs: Vec<_> = events.iter().filter_map(|event| event.graph.as_ref().map(|graph| (event.event.as_str(), graph))).collect();
    assert_eq!(graphs.iter().map(|(event, _)| *event).collect::<Vec<_>>(), ["agent.spawn", "agent.spawn", "agent.complete"]);
    assert!(graphs.iter().all(|(_, graph)| graph.parent_tool_use_id.as_deref() == Some(agent.as_str())), "{graphs:?}");
    assert_eq!(graphs[2].1.phase, "completed");
    let subagent = graphs[2].1.agent_id.clone().expect("the subagent's id");
    let inner = events.iter().find(|event| event.event == "tool.call" && event.tool.as_deref() == Some("Bash")).unwrap();
    assert_eq!(inner.agent_id.as_deref(), Some(subagent.as_str()), "the subagent's command is told as the subagent's");
}

/// The last state of each tool call the pane's activity holds after `feed` gave the parser its frames and posts.
fn activity(feed: impl FnOnce(&OutputParser)) -> Vec<(String, String)> {
    common::korean();
    let seen: Arc<Mutex<Vec<AgentActivity>>> = Arc::default();
    let activities = seen.clone();
    let hooks = ParserHooks { activity: Some(Arc::new(move |value| activities.lock().unwrap().push(value))), ..ParserHooks::default() };
    let parser = OutputParser::new("claude", "run", hooks);
    feed(&parser);
    parser.flush();
    assert!(!parser.failed());
    let mut calls: Vec<AgentActivity> = Vec::new();
    for activity in seen.lock().unwrap().iter().filter(|activity| activity.tool_name.is_some()) {
        match calls.iter_mut().find(|call| call.id == activity.id) {
            Some(call) => *call = activity.clone(),
            None => calls.push(activity.clone()),
        }
    }
    calls.into_iter().map(|call| (call.tool_name.unwrap_or_default(), call.state)).collect()
}

/// The stream and the bridge tell of the same calls, so the pane has one row a call whichever of the two it hears first: no second
/// row for a call, and no row for `REPL`.
#[test]
fn the_pane_has_one_row_a_call_with_the_bridge_connected() {
    let (frames, posts) = (common::recording(STREAM), posts());
    let stream_only = activity(|parser| frames.iter().for_each(|frame| parser.parse(frame)));
    assert!(!stream_only.is_empty() && stream_only.iter().all(|(_, state)| state == "completed"), "{stream_only:?}");
    assert_eq!(stream_only[0].0, "Agent");
    assert!(!stream_only.iter().any(|(name, _)| name == TOOL));

    let bridge_first = activity(|parser| {
        posts.iter().for_each(|post| parser.receive_mod(post));
        frames.iter().for_each(|frame| parser.parse(frame));
    });
    let stream_first = activity(|parser| {
        frames.iter().for_each(|frame| parser.parse(frame));
        posts.iter().for_each(|post| parser.receive_mod(post));
    });
    // As a run has them: the bridge's word of a call around the stream's frame of it.
    let mixed = activity(|parser| {
        let mut rest = posts.iter();
        for frame in &frames {
            if frame.contains("\"type\":\"tool_use\"") {
                // Up to and with the bridge's word that a call began, then the stream's frame of a call.
                for post in rest.by_ref() {
                    parser.receive_mod(post);
                    if post["event"] == "tool.call" {
                        break;
                    }
                }
            }
            parser.parse(frame);
        }
        rest.for_each(|post| parser.receive_mod(post));
    });
    for (order, rows) in [("bridge first", &bridge_first), ("stream first", &stream_first), ("mixed", &mixed)] {
        let names: BTreeSet<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, BTreeSet::from(["Agent", "Bash"]), "{order}: {rows:?}");
        assert_eq!(rows.len(), 2, "{order}: one row a call: {rows:?}");
        assert!(rows.iter().all(|(_, state)| state == "completed"), "{order}: {rows:?}");
    }
}
