//! MC-503: a pane's Mighty diagram for the browser (`GET /m1/sessions/{id}/mighty`): only a pane the browser sees, only an agent pane,
//! only on a host that offers it (`flow` in the web `/m1/info`), never on the phone's router; the desktop page's fields and first
//! `mighty` message without the draft, the transcript or the record's private fields; one relay frame at most. The sample reply the
//! web client's parser is checked against (native/contracts/fixtures/web-flow.json) is written from here:
//! `MIGHTY_WEB_FLOW_BLESS=1 cargo test -p mighty-remote --test web_flow` writes it afresh.

mod support;

use std::path::PathBuf;

use mighty_core::graph::MightyGraphRun;
use mighty_core::json::Wire;
use mighty_core::model::RunSession;
use mighty_remote::phone::router::{FLOW_LIMIT, WebRouter};
use mighty_remote::web::Scope;
use serde_json::{Value, json};
use support::desk::{World, pane};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../contracts/fixtures/web-flow.json")
}

fn run(value: Value) -> MightyGraphRun {
    let mut run = MightyGraphRun::read(&value).expect("a graph run");
    mighty_core::normalize::refresh_result(&mut run);
    run
}

/// A pane as a person leaves it: one request done (a sub-agent looked, the lead read a file and answered) and one still running.
fn sample() -> RunSession {
    let done = run(json!({
        "id": "r1", "input": "Find where the login fails", "status": "completed", "provider": "claude",
        "finalOutput": "The token check in src/login.ts compares the wrong field.",
        "rootEntries": [
            {"id": "r1-read", "kind": "output", "text": "", "timestamp": "2026-12-01T09:00:20Z",
             "activity": {"id": "t-read", "provider": "claude", "kind": "read", "state": "completed", "toolName": "Read", "summary": "src/login.ts"}}
        ],
        "agents": [{
            "id": "explore", "title": "Find the login code", "input": "Find the code that handles login", "status": "completed",
            "identity": {"type": "Explore"},
            "entries": [{"id": "explore-answer", "kind": "assistant", "text": "src/login.ts handles it.", "timestamp": "2026-12-01T09:00:15Z"}]
        }],
        "resultEntries": [
            {"id": "r1-answer", "kind": "assistant", "text": "The token check in src/login.ts compares the wrong field.", "timestamp": "2026-12-01T09:00:30Z"}
        ]
    }));
    let running = run(json!({
        "id": "r2", "input": "Fix it and add a test", "status": "running", "provider": "claude",
        "rootEntries": [
            {"id": "r2-edit", "kind": "output", "text": "", "timestamp": "2026-12-01T09:01:10Z",
             "activity": {"id": "t-edit", "provider": "claude", "kind": "edit", "state": "running", "toolName": "Edit", "summary": "src/login.ts"}}
        ],
        "agents": [], "resultEntries": []
    }));
    RunSession {
        title: Some("Login fix".into()),
        status: Some("running".into()),
        created_at: Some("2026-12-01T09:00:00.0000000+00:00".into()),
        resume_id: Some("private-resume".into()),
        draft: Some("private-draft".into()),
        working_folder: Some("/private/folder".into()),
        graph_runs: Some(vec![done, running]),
        ..pane("p", "w")
    }
}

fn browser(world: &World) -> WebRouter {
    WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], ..Scope::read_only() })
}

async fn get(router: &WebRouter, path: &str) -> (u16, Value) {
    let reply = router.request("browser", "GET", path, Default::default()).await;
    assert!(reply.body.len() <= FLOW_LIMIT || reply.status != 200, "{} bytes", reply.body.len());
    (reply.status, serde_json::from_str(&reply.body).unwrap_or(Value::Null))
}

fn world(tag: &str, panes: Vec<RunSession>) -> World {
    let world = World::new(tag);
    world.desk.set_sessions(panes);
    world.desk.calls().web_flow = true;
    world
}

#[tokio::test]
async fn the_browser_draws_the_pane_the_desktop_draws() {
    let world = world("web-flow-shape", vec![sample()]);
    let router = browser(&world);
    let (status, info) = get(&router, "/m1/info").await;
    assert_eq!(status, 200);
    assert!(info["capabilities"].as_array().unwrap().contains(&json!("flow")), "{info}");
    assert!(info["capabilities"].as_array().unwrap().contains(&json!("flowTimeline")), "{info}");
    let (_, state) = get(&router, "/m1/state").await;
    let (status, flow) = get(&router, "/m1/sessions/p/mighty").await;
    assert_eq!(status, 200, "{flow}");
    let mut keys: Vec<&str> = flow.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["mighty", "protocol", "revision", "session", "trimmed"]);
    assert_eq!(flow["revision"], state["sessions"][0]["revision"], "the revision /m1/state shows");
    assert_eq!(flow["trimmed"], 0);
    let session = &flow["session"];
    assert_eq!((session["draft"].clone(), session["logs"].clone()), (json!(""), json!([])));
    assert_eq!(session["graphRuns"].as_array().map(Vec::len), Some(2));
    assert_eq!(session["graphRuns"][0]["agents"][0]["id"], "explore");
    for key in ["resumeId", "workingFolder", "askTarget", "paneWorktree", "linkedTask", "settings"] {
        assert!(session.get(key).is_none(), "{key}");
    }
    assert!(!flow.to_string().contains("private-"), "nothing private: {flow}");
    let mighty = &flow["mighty"];
    for key in ["blocks", "inputs", "older", "timeline"] {
        assert!(mighty.get(key).is_some(), "mighty.{key}");
    }
    assert!(mighty.get("kind").is_none() && mighty.get("paneId").is_none());
    let blocks = mighty["blocks"].as_object().unwrap();
    assert!(blocks.values().any(|b| b["kind"] == "agent"), "the sub-agent's block: {:?}", blocks.keys().collect::<Vec<_>>());
    assert!(blocks.values().any(|b| b["kind"] == "result"), "the result's block");
    assert!(blocks.values().all(|b| b["kind"] != "draft"), "the desktop's draft is not drawn");
    // The phone's router has no such route.
    assert_eq!(world.route("GET", "/m1/sessions/p/mighty", None).await.0, 404);
    // The sample the web client's parser is checked against.
    let path = fixture();
    let written = serde_json::to_string_pretty(&flow).unwrap() + "\n";
    if std::env::var_os("MIGHTY_WEB_FLOW_BLESS").is_some() {
        std::fs::write(&path, &written).expect("web-flow.json");
    }
    let committed: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("web-flow.json (MIGHTY_WEB_FLOW_BLESS=1 writes it)"))
            .expect("web-flow.json is JSON");
    assert_eq!(committed, flow, "web-flow.json is stale: run with MIGHTY_WEB_FLOW_BLESS=1");
}

#[tokio::test]
async fn the_browser_asks_for_the_view_it_shows_and_the_pane_keeps_its_own() {
    let world = world("web-flow-view", vec![sample()]);
    let router = browser(&world);
    // The desktop shows the diagram, so the reply without a view has no timeline (MC-538).
    let (_, own) = get(&router, "/m1/sessions/p/mighty").await;
    assert_eq!(own["mighty"]["timeline"], Value::Null);
    let (status, asked) = get(&router, "/m1/sessions/p/mighty?view=timeline").await;
    assert_eq!(status, 200, "{asked}");
    assert_eq!(asked["session"]["graphViewMode"], "timeline");
    let groups = asked["mighty"]["timeline"].as_array().expect("the timeline's groups");
    assert_eq!(groups.iter().map(|g| g["runId"].as_str().unwrap()).collect::<Vec<_>>(), ["r1", "r2"]);
    let rows = groups[0]["rows"].as_array().unwrap();
    assert!(rows.iter().any(|row| row.to_string().contains("Find the login code")), "the sub-agent's row: {rows:?}");
    let pane = world.desk.service.snapshot().session("p").cloned().unwrap();
    assert_eq!(pane.graph_view_mode, None, "the pane itself still shows what the desktop chose");

    // And the other way round: the desktop on the timeline, the browser on the diagram.
    world.desk.set_sessions(vec![RunSession { graph_view_mode: Some("timeline".into()), ..sample() }]);
    assert!(get(&router, "/m1/sessions/p/mighty").await.1["mighty"]["timeline"].is_array());
    let (_, diagram) = get(&router, "/m1/sessions/p/mighty?view=diagram").await;
    assert_eq!((&diagram["session"]["graphViewMode"], &diagram["mighty"]["timeline"]), (&json!("diagram"), &Value::Null));
    let seen: Vec<_> = world.desk.calls().web_mighty.iter().map(|(_, view)| view.clone()).collect();
    assert_eq!(seen, [None, Some("timeline".into()), None, Some("diagram".into())]);
    for query in ["view=", "view=list", "view=timeline&since=1", "view=%74imeline", "timeline"] {
        assert_eq!(get(&router, &format!("/m1/sessions/p/mighty?{query}")).await.0, 400, "{query}");
    }
    assert_eq!(get(&router, "/m1/sessions/p?view=timeline").await.0, 400, "only the flow has views");
}

#[tokio::test]
async fn a_pane_the_browser_does_not_see_is_not_found() {
    let mut shell = pane("shell", "w");
    shell.kind = Some("shell".into());
    let mut other = sample();
    other.id = Some("other".into());
    other.workspace_id = Some("elsewhere".into());
    let world = world("web-flow-scope", vec![sample(), shell, other]);
    let router = browser(&world);
    for id in ["shell", "other", "missing"] {
        assert_eq!(get(&router, &format!("/m1/sessions/{id}/mighty")).await.0, 404, "{id}");
    }
    assert_eq!(get(&router, "/m1/sessions/p/mighty?since=1").await.0, 400);
    let none = WebRouter::new(&world.router, Scope { workspaces: vec!["elsewhere".into()], ..Scope::read_only() });
    assert_eq!(get(&none, "/m1/sessions/p/mighty").await.0, 404);
    assert_eq!(world.desk.calls().web_mighty, [], "never projected for a pane out of reach");
    // A host that does not offer it neither says so nor answers.
    world.desk.calls().web_flow = false;
    let (_, info) = get(&router, "/m1/info").await;
    assert!(!info["capabilities"].as_array().unwrap().iter().any(|c| c == "flow" || c == "flowTimeline"));
    assert_eq!(get(&router, "/m1/sessions/p/mighty").await.0, 404);
}

#[tokio::test]
async fn a_pane_too_big_for_one_frame_sends_its_newest_runs() {
    let mut big = sample();
    let template = big.graph_runs()[0].clone();
    big.graph_runs = Some(
        (0..30)
            .map(|n| {
                let mut run = template.clone();
                run.id = Some(format!("big{n}"));
                run.final_output = Some(format!("answer {n} ") + &"words ".repeat(12_000));
                run
            })
            .collect(),
    );
    let world = world("web-flow-trim", vec![big]);
    let (status, flow) = get(&browser(&world), "/m1/sessions/p/mighty").await;
    assert_eq!(status, 200, "{flow}");
    let trimmed = flow["trimmed"].as_u64().unwrap() as usize;
    let runs = flow["session"]["graphRuns"].as_array().unwrap();
    // The state keeps the newest runs of a long pane (the rest go to its history): those are what the diagram draws.
    let kept = world.desk.service.snapshot().session("p").map(|p| p.graph_runs().len()).unwrap();
    assert!(trimmed > 0 && trimmed + runs.len() == kept, "{trimmed} + {} of {kept}", runs.len());
    assert_eq!(runs.last().unwrap()["id"], "big29");
    let first = mighty_core::graph::node_id("big0", "");
    assert!(flow["mighty"]["blocks"].as_object().unwrap().keys().all(|id| !id.starts_with(&first)), "the blocks follow the runs");
}
