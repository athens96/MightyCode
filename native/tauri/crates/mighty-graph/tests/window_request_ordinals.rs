//! MC-346: the Mighty view's 32-run window, as mighty.rs `projection` builds it, keeps each request's number in the whole pane.
mod common;
use common::ko;
use mighty_core::graph::{MightyGraphAgent, MightyGraphRun, node_id};
use mighty_core::model::RunSession;
use mighty_graph::images::AgentImageLocation;
use mighty_graph::support;
use mighty_graph::view::*;
use serde_json::{Value, json};
use std::collections::HashMap;

struct Dashboard;

impl ExecutionDashboard for Dashboard {
    fn block_status(&self, key: &str) -> String {
        if key == "live" { "running".into() } else { "starting".into() }
    }
    fn card(&self, key: &str, list_open: bool) -> Option<Value> {
        Some(json!({"key": key, "listOpen": list_open}))
    }
}

fn refused(_: &str, _: Option<&str>) -> AgentImageLocation {
    AgentImageLocation::Refused
}

struct World {
    tails: HashMap<String, Vec<String>>,
    definitions: HashMap<String, mighty_graph::flow::roles::AgentDefinition>,
    executions: Vec<(String, String)>,
}

impl World {
    fn new() -> World {
        World { tails: HashMap::new(), definitions: HashMap::new(), executions: vec![] }
    }

    fn sources<'a>(&'a self, older: &'a [MightyGraphRun]) -> Sources<'a> {
        Sources {
            older,
            history: Some(WebMightyHistory { text: "이전 요청 불러오기".into(), acts: true, phase: "idle".into() }),
            pending_plan: false,
            executions: &self.executions,
            dashboard: &Dashboard,
            root: None,
            images: &refused,
            tails: &self.tails,
            definitions: &self.definitions,
            catalog: None,
            style: None,
            animations: true,
            zone: None,
            earlier_requests: 0,
        }
    }
}

fn run(id: &str, status: &str, final_output: Option<&str>, agents: Vec<MightyGraphAgent>) -> MightyGraphRun {
    let mut run = MightyGraphRun {
        id: Some(id.into()),
        input: Some(format!("do {id}")),
        status: Some(status.into()),
        root_entries: Some(vec![]),
        result_entries: Some(vec![]),
        agents: Some(agents),
        final_output: final_output.map(str::to_string),
        provider: Some("claude".into()),
        ..MightyGraphRun::default()
    };
    support::refresh_result(&mut run);
    run
}

fn pane(provider: &str, runs: Vec<MightyGraphRun>, status: &str) -> RunSession {
    RunSession {
        id: Some("pane".into()),
        kind: Some("claude".into()),
        provider: Some(provider.into()),
        status: Some(status.into()),
        resume_id: Some("session-1".into()),
        graph_runs: Some(runs),
        ..RunSession::default()
    }
}

#[test]
fn windowed_requests_keep_their_numbers() {
    let ko = ko();
    let world = World::new();
    let runs: Vec<_> = (0..40).map(|i| run(&format!("r{i}"), "completed", Some("done"), vec![])).collect();
    let whole = pane("claude", runs, "idle");
    // mighty.rs `projection` with `start = view.bridge.graph_start(pane)` = 40 - 32 = 8 (delta.rs graph_start's default window).
    let start = 8;
    let window = whole.with_windows(0, start);
    let mut sources = world.sources(&[]);
    sources.earlier_requests = start;
    sources.history = Some(WebMightyHistory { text: "이전 요청 불러오기".into(), acts: true, phase: "window".into() });
    let windowed = project(&window, &mut MightyPane::new(), &sources, &ko);
    let full = project(&whole, &mut MightyPane::new(), &world.sources(&[]), &ko);
    for id in ["r8", "r39"] {
        assert_eq!(windowed.blocks[&node_id(id, "request")].title, full.blocks[&node_id(id, "request")].title, "{id} keeps its number");
    }
    assert_eq!(
        windowed.blocks[&node_id("r39", "request")].title,
        full.blocks[&node_id("r39", "request")].title,
        "the 40th request is still 요청 40"
    );
}
