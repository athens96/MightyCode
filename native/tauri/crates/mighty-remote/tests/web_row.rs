//! MC-524: what a browser gets of the desktop's sidebar row and composer pills, and what it never gets.
mod support;
use mighty_composer::composer::Pills;
use mighty_core::graph::MightyGraphRun;
use mighty_core::model::{AgentActivity, AgentRunTiming, ForkedFrom, LogEntry, PaneBot, RequestSource, RequestSourceKind};
use mighty_core::shell::{ChildState, DelegationChildRow};
use mighty_remote::{phone::router::WebRouter, web::Scope};
use serde_json::{Value, json};
use support::desk::{World, pane, workspace};

fn router(world: &World, workspaces: &[&str]) -> WebRouter {
    WebRouter::new(&world.router, Scope { workspaces: workspaces.iter().map(|w| w.to_string()).collect(), ..Scope::read_only() })
}

async fn get(router: &WebRouter, path: &str) -> Value {
    let reply = router.request("browser", "GET", path, Default::default()).await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    serde_json::from_str(&reply.body).unwrap()
}

fn child(id: &str, parent: &str) -> DelegationChildRow {
    DelegationChildRow {
        id: id.into(),
        parent_session_id: parent.into(),
        state: ChildState::Reported,
        task: Some("Write the parser".into()),
        parent_branch: "secret-branch".into(),
        parent_checkout: Some("/Users/someone/secret-checkout".into()),
        can_undo: false,
        held_notices: 0,
        started_by_human: false,
        agent: "claude".into(),
    }
}

fn keys(value: &Value) -> Vec<&str> {
    value.as_object().unwrap().keys().map(String::as_str).collect()
}

fn world() -> World {
    let world = World::new("web-row");
    world.desk.update(|s| {
        let other = workspace("other", world.temp.path());
        s.workspaces_mut().push(other);
    });
    let mut fork = pane("fork", "w");
    fork.forked_from = Some(ForkedFrom { pane_id: "hidden".into(), title: Some("Private plan".into()), ..Default::default() });
    let mut hidden = pane("hidden", "other");
    hidden.title = Some("Private plan".into());
    world.desk.set_sessions(vec![pane("parent", "w"), pane("child", "w"), fork, hidden, pane("orphan", "w")]);
    world.desk.calls().children = vec![child("child", "parent"), child("orphan", "hidden")];
    world
}

#[tokio::test]
async fn a_row_names_a_parent_or_a_forks_source_only_when_this_browser_sees_it() {
    let world = world();
    let state = get(&router(&world, &["w"]), "/m1/state").await;
    let row = |state: &Value, id: &str| state["sessions"].as_array().unwrap().iter().find(|s| s["id"] == id).unwrap()["row"].clone();
    let child = row(&state, "child")["child"].clone();
    assert_eq!(child["parent"], "parent");
    assert_eq!(keys(&child).len(), 3, "{child}");
    assert!(row(&state, "orphan").get("child").is_none());
    assert!(row(&state, "fork").get("forkedFrom").is_none());
    let text = state.to_string();
    for private in ["hidden", "Private plan", "secret-", "Write the parser"] {
        assert!(!text.contains(private), "{private}");
    }
    // The same desk, both workspaces shared.
    let all = get(&router(&world, &["w", "other"]), "/m1/state").await;
    assert_eq!(row(&all, "fork")["forkedFrom"], "hidden");
    assert_eq!(row(&all, "orphan")["child"]["parent"], "hidden");
    assert!(!all.to_string().contains("secret-"));
}

#[tokio::test]
async fn a_row_carries_only_named_fields_and_no_error_text() {
    let world = World::new("web-row-error");
    let mut failed = pane("p", "w");
    failed.status = Some("error".into());
    let mut entry = LogEntry::new("e".into(), "tool", "x".into(), mighty_core::time::now_o(), None);
    entry.activity = Some(AgentActivity {
        id: "a".into(),
        provider: "claude".into(),
        kind: "tool".into(),
        output: Some("secret output".into()),
        duration_ms: None,
        tool_name: Some("SecretTool".into()),
        summary: "cat /etc/private failed".into(),
        state: "error".into(),
    });
    failed.logs = Some(vec![entry]);
    world.desk.set_sessions(vec![failed]);
    let state = get(&router(&world, &["w"]), "/m1/state").await;
    let row = &state["sessions"][0]["row"];
    assert_eq!(row["tone"], "err");
    assert!(row["meta"].as_str().unwrap().starts_with("· "), "{row}");
    let allowed = ["tone", "settled", "beta", "meta", "agent", "agentLabel", "wait", "worktree", "bot", "forkedFrom", "child"];
    assert!(keys(row).iter().all(|key| allowed.contains(key)), "{row}");
    assert!(
        !state.to_string().contains("SecretTool")
            && !state.to_string().contains("/etc/private")
            && !state.to_string().contains("secret output")
    );
}

#[tokio::test]
async fn a_running_clock_alone_moves_no_revision() {
    let world = World::new("web-row-clock");
    let mut running = pane("p", "w");
    running.status = Some("running".into());
    let started = mighty_core::time::DateTimeOffset::now();
    running.run_timing = Some(AgentRunTiming { started_at: started, last_observed_at: started, finished_at: None, is_approximate: false });
    world.desk.set_sessions(vec![running]);
    let web = router(&world, &["w"]);
    let first = get(&web, "/m1/state").await;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let second = get(&web, "/m1/state").await;
    assert_ne!(first["sessions"][0]["row"]["meta"], second["sessions"][0]["row"]["meta"], "the reply holds the clock");
    assert_eq!(first["revision"], second["revision"]);
}

#[tokio::test]
async fn the_composers_values_are_read_only_labels() {
    let world = World::new("web-pills");
    world.desk.set_sessions(vec![pane("p", "w")]);
    let web = router(&world, &["w"]);
    assert!(get(&web, "/m1/sessions/p").await.get("composer").is_none(), "a desk that sends none");
    world.desk.calls().pills = Some(Pills {
        provider: "claude".into(),
        model: "Opus".into(),
        model_tip: "a private description".into(),
        shows_effort: true,
        effort: "High".into(),
        effort_enabled: true,
        effort_tip: "tip".into(),
        permission: "Full access".into(),
        permission_help: "help".into(),
        unlocked: true,
        shows_fast: false,
        fast: false,
        fast_enabled: true,
        more_on: true,
        context_percent: Some(42.0),
        resuming: true,
    });
    let detail = get(&web, "/m1/sessions/p").await;
    assert_eq!(
        detail["composer"],
        json!({"model":"Opus","permission":"Full access","unlocked":true,"showsEffort":true,"effort":"High",
            "showsFast":false,"fast":false,"contextPercent":42})
    );
    assert!(detail.get("settings").is_none(), "seeing the values grants no change");
    // An older page of history carries neither.
    assert!(get(&web, "/m1/sessions/p/entries?limit=1").await.get("composer").is_none());
}

/// MC-523: a request another agent sent names that agent's pane, which this browser may not see. The device of a phone is no pane.
#[tokio::test]
async fn a_request_names_the_agent_that_sent_it_only_when_this_browser_sees_its_pane() {
    let world = world();
    let from = |kind, name: &str| Some(RequestSource::named(kind, name));
    let entry =
        |id: &str, source| LogEntry { source, ..LogEntry::new(id.into(), "user", "do it".into(), mighty_core::time::now_o(), None) };
    let sources = [
        from(RequestSourceKind::Agent, "Private plan"),
        from(RequestSourceKind::Agent, "@secretbot"),
        from(RequestSourceKind::Phone, "Galaxy"),
    ];
    let mut asked = pane("asked", "w");
    asked.logs = Some(sources.iter().enumerate().map(|(n, source)| entry(&format!("e{n}"), source.clone())).collect());
    asked.graph_runs = Some(
        sources
            .iter()
            .enumerate()
            .map(|(n, source)| MightyGraphRun {
                id: Some(format!("r{n}")),
                status: Some("completed".into()),
                input: Some("do it".into()),
                source: source.clone(),
                agents: Some(vec![]),
                root_entries: Some(vec![]),
                result_entries: Some(vec![]),
                ..Default::default()
            })
            .collect(),
    );
    let mut hidden = pane("hidden", "other");
    hidden.title = Some("Private plan".into());
    let mut bot = pane("bot", "other");
    bot.bot = Some(PaneBot { handle: "secretbot".into(), ..Default::default() });
    world.desk.set_sessions(vec![asked, hidden, bot]);
    world.desk.calls().web_flow = true;
    let read = async |workspaces: &[&str]| {
        let web = router(&world, workspaces);
        let detail = get(&web, "/m1/sessions/asked").await["entries"].clone();
        let flow = get(&web, "/m1/sessions/asked/mighty").await["session"]["graphRuns"].clone();
        [detail, flow].map(|list| list.as_array().unwrap().iter().map(|item| item["source"].clone()).collect::<Vec<_>>())
    };
    let phone = json!({"kind":"phone","name":"Galaxy"});
    for seen in read(&["w"]).await {
        assert_eq!(seen, [json!({"kind":"agent"}), json!({"kind":"agent"}), phone.clone()]);
    }
    for seen in read(&["w", "other"]).await {
        assert_eq!(seen[0], json!({"kind":"agent","name":"Private plan"}));
        // Another workspace's grant does not show its bots.
        assert_eq!(seen[2], phone);
    }
}
