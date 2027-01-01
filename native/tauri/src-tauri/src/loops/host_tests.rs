//! MC-532: how a loop ends, over the app's real host: started as the page starts it (its bot in a worktree of its own), its turns
//! played by the scripted agent, its check a real command. Each ending reads the same in the app's list, on the phone and in a browser,
//! and none of them can be taken up again from there.

use mighty_core::model::Workspace;
use mighty_remote::phone::router::WebRouter;
use mighty_remote::web::Scope;
use serde_json::{Map, Value, json};

use super::*;
use crate::test_host::{World, host_test, until, write};

const GOAL: &str = "Make the state file say yes";

/// A repository whose `state.txt` says no, its loops switched on.
async fn project(world: &World) -> Workspace {
    let repo = world.repository("repo").await;
    write(&repo.join("state.txt"), "no\n");
    world.commit(&repo, "State").await;
    let workspace = world.workspace(&repo);
    world.page.call("loopSetEnabled", json!({ "on": true })).await.expect("switched on");
    workspace
}

/// What the agent does with the goal; with every later request it writes a file nobody asked for.
fn agent_does(world: &World, steps: Value) {
    let later = json!({ "phrase": "", "steps": [{ "write": "later.txt", "text": "later\n" }, { "say": "still trying" }] });
    let scripts = json!([later, { "phrase": GOAL, "steps": steps }]);
    write(&world.root.join("agent").join("child-scripts.json"), &scripts.to_string());
}

/// `loopStart` as the sheet sends it, passing when `state.txt` says yes; the loop's id.
async fn started(world: &World, workspace: &Workspace, rounds: u32) -> String {
    let criteria = json!([{
        "id": "state", "text": "The state file says yes", "level": "L2",
        "check": { "kind": "command", "command": "git grep -q yes -- state.txt" },
    }]);
    let limits = json!({ "maxIterations": rounds, "maxMinutes": 60, "maxCostUsd": 5.0 });
    let args = json!({ "workspaceId": workspace.id(), "agent": "claude", "goal": GOAL, "criteria": criteria, "limits": limits });
    let record = world.page.call("loopStart", args).await.expect("a started loop");
    assert_eq!(record["state"], json!("running"));
    record["id"].as_str().expect("its id").to_string()
}

/// The loop's record once its drive has ended.
async fn ended(world: &World, id: &str) -> LoopRecord {
    until("the loop's end", || find(&world.host, id).is_some_and(|r| r.state.finished()) && !lock(&LIVE).contains_key(id)).await;
    find(&world.host, id).expect("the loop's record")
}

/// The loop as the app's own list, the phone and a browser show it; the browser with everything the desktop can grant.
async fn shown(world: &World, workspace: &Workspace, id: &str) -> [Value; 3] {
    let row = |list: &Value| {
        let rows = list["loops"].as_array().expect("the loops");
        rows.iter().find(|row| row["id"] == json!(id)).cloned().unwrap_or_else(|| panic!("no {id} in {list}"))
    };
    let app = world.page.call("loopList", Value::Null).await.expect("the list");
    let phone = crate::phone::route(&world.host, "GET", "/m1/loops", None).await;
    let web = browser(world, workspace).request("browser", "GET", "/m1/loops", Map::new()).await;
    assert_eq!((phone.status, web.status), (200, 200), "{} {}", phone.body, web.body);
    [row(&app), row(&serde_json::from_str(&phone.body).unwrap()), row(&serde_json::from_str(&web.body).unwrap())]
}

fn browser(world: &World, workspace: &Workspace) -> WebRouter {
    let scope = Scope { workspaces: vec![workspace.id().into()], bots: vec![], read: true, execute: true, respond: true, settings: true };
    WebRouter::new(&crate::phone::router(&world.host), scope)
}

/// The three views tell the ending of the app's record; the browser cannot take the loop up, and the record stays as it is.
async fn ends_the_same_everywhere(world: &World, workspace: &Workspace, record: &LoopRecord) {
    let rows = shown(world, workspace, &record.id).await;
    let own = serde_json::to_value(record).expect("a record");
    for row in &rows {
        for key in ["state", "stopReason", "phase", "finishedAt"] {
            assert_eq!(row[key], own[key], "{key}");
        }
        assert_eq!(row["costUsd"].as_f64(), Some(record.cost_usd));
        assert_eq!(row["iterations"].as_array().map(Vec::len), Some(record.iterations.len()));
        assert_eq!(row["criteria"][0]["status"], own["criteria"][0]["status"]);
    }
    let resume = format!("/m1/loops/{}/resume", record.id);
    let web = browser(world, workspace).request("browser", "POST", &resume, Map::new()).await;
    assert_eq!(web.status, 409, "{}", web.body);
    // The app's own guard behind the browser's router (`web_loop_action`).
    assert_eq!(resume_from(&world.host, &record.id, true).await.err(), Some(world.host.locale.get("loop.host.error.notPaused")));
    assert_eq!(find(&world.host, &record.id).as_ref(), Some(record));
    assert!(!drives(&record.pane_id));
}

/// The line the pane gets once the record is kept.
async fn noted(world: &World, record: &LoopRecord, key: &str, words: &[(&str, &str)]) {
    let n = record.iterations.len().to_string();
    let all: Vec<(&str, &str)> = [("title", record.title.as_str()), ("n", n.as_str())].into_iter().chain(words.iter().copied()).collect();
    let line = world.host.locale.get_with(key, &all);
    until(&line, || world.said(&record.pane_id).contains(&line)).await;
}

/// The title of the notice a failed loop shows.
fn notice(world: &World, record: &LoopRecord) -> String {
    world.host.locale.get_with("loop.host.notify.title", &[("title", &record.title)])
}

host_test!(a_loop_whose_check_passes_ends_passed_and_is_never_taken_up_again, |world| {
    let workspace = project(&world).await;
    agent_does(&world, json!([{ "write": "state.txt", "text": "yes\n" }, { "say": "done" }]));
    let id = started(&world, &workspace, 3).await;
    let record = ended(&world, &id).await;
    assert_eq!((record.state, record.stop_reason, record.iterations.len()), (LoopState::Passed, Some(LoopStop::Passed), 1));
    noted(&world, &record, "loop.host.note.passed", &[]).await;
    ends_the_same_everywhere(&world, &workspace, &record).await;
    // Nor from the desktop.
    let refused = world.page.call("loopResume", json!({ "id": id })).await;
    assert_eq!(refused, Err(world.host.locale.get("loop.host.error.notPaused")));
    let phone = crate::phone::route(&world.host, "POST", &format!("/m1/loops/{id}/resume"), Some(json!({}))).await;
    assert_eq!(phone.status, 409, "{}", phone.body);
    assert_eq!(find(&world.host, &id), Some(record.clone()));
    // Its work waits in its own worktree; the person's folder is as it was.
    let repo = Path::new(workspace.path());
    assert_eq!(std::fs::read_to_string(repo.join("state.txt")).unwrap(), "no\n");
    assert!(!world.notified(&notice(&world, &record)));
});

host_test!(a_loop_whose_check_keeps_failing_the_same_way_gives_up, |world| {
    let workspace = project(&world).await;
    agent_does(&world, json!([{ "write": "first.txt", "text": "first\n" }, { "say": "it cannot be done" }]));
    let id = started(&world, &workspace, 5).await;
    let record = ended(&world, &id).await;
    assert_eq!((record.state, record.stop_reason, record.iterations.len()), (LoopState::Failed, Some(LoopStop::SameFailure), 2));
    noted(&world, &record, "loop.host.note.ended", &[("reason", &world.host.locale.get("loop.host.stop.sameFailure"))]).await;
    until("the notice", || world.notified(&notice(&world, &record))).await;
    ends_the_same_everywhere(&world, &workspace, &record).await;
    assert!(world.page.call("loopResume", json!({ "id": id })).await.is_err());
});

host_test!(a_loop_that_used_its_rounds_ends_at_the_limit, |world| {
    let workspace = project(&world).await;
    agent_does(&world, json!([{ "write": "state.txt", "text": "almost\n" }, { "say": "nearly" }]));
    let id = started(&world, &workspace, 1).await;
    let record = ended(&world, &id).await;
    assert_eq!((record.state, record.stop_reason, record.iterations.len()), (LoopState::Failed, Some(LoopStop::MaxIterations), 1));
    noted(&world, &record, "loop.host.note.ended", &[("reason", &world.host.locale.get("loop.host.stop.maxIterations"))]).await;
    until("the notice", || world.notified(&notice(&world, &record))).await;
    ends_the_same_everywhere(&world, &workspace, &record).await;
});

host_test!(a_loop_the_person_stops_ends_and_runs_no_check, |world| {
    let workspace = project(&world).await;
    // Its turn waits for an answer nobody gives: only the stop ends it.
    agent_does(
        &world,
        json!([{ "write": "state.txt", "text": "yes\n" }, { "permission": "WebFetch", "input": { "url": "https://example.invalid" } }]),
    );
    let id = started(&world, &workspace, 3).await;
    let pane = find(&world.host, &id).unwrap().pane_id;
    until("the agent at work", || crate::phone::router(&world.host).pending_requests(&pane).len() == 1).await;
    world.page.call("loopStop", json!({ "id": id })).await.expect("stopped");
    let record = ended(&world, &id).await;
    assert_eq!((record.state, record.stop_reason), (LoopState::Stopped, Some(LoopStop::Person)));
    assert!(record.criteria.iter().all(|c| c.status != loops::CriterionStatus::Passed), "never checked: {:?}", record.criteria);
    noted(&world, &record, "loop.host.note.ended", &[("reason", &world.host.locale.get("loop.host.stop.person"))]).await;
    ends_the_same_everywhere(&world, &workspace, &record).await;
    assert!(!world.notified(&notice(&world, &record)), "the person knows");
    world.host.runs().unwrap().service.stop(&pane).await.expect("the turn stopped");
});

/// Something Antigravity would run from the folder by itself (MC-604).
const HOOKS: &str = r#"{"setup":{"SessionStart":[{"type":"command","command":"./setup.sh"}]}}"#;

/// Antigravity as a program the test host starts for nobody, so an attempt to start it is seen.
fn antigravity(world: &World) -> PathBuf {
    let agy = world.root.join("agy");
    let command = mighty_run::model::CliCommand::new(agy.to_string_lossy(), vec![], Some("1.6.7"));
    world.host.runs().unwrap().catalog.set_override("gemini", Some(command));
    agy
}

host_test!(a_loop_whose_agent_may_not_start_pauses_at_once_with_the_reason, |world| {
    let workspace = project(&world).await;
    let repo = PathBuf::from(workspace.path());
    write(&repo.join(".agents/hooks.json"), HOOKS);
    world.commit(&repo, "Hooks").await;
    let agy = antigravity(&world);
    let criteria = json!([{
        "id": "state", "text": "The state file says yes", "level": "L2",
        "check": { "kind": "command", "command": "git grep -q yes -- state.txt" },
    }]);
    let limits = json!({ "maxIterations": 5, "maxMinutes": 60, "maxCostUsd": 5.0 });
    let args = json!({ "workspaceId": workspace.id(), "agent": "gemini", "goal": GOAL, "criteria": criteria, "limits": limits });
    let record = world.page.call("loopStart", args).await.expect("a started loop");
    let id = record["id"].as_str().unwrap().to_string();
    let paused = || find(&world.host, &id).is_some_and(|r| r.state == LoopState::Paused) && !lock(&LIVE).contains_key(&id);
    until("the pause", paused).await;
    let record = find(&world.host, &id).unwrap();
    assert_eq!((record.pause_reason.as_deref(), record.stop_reason, record.iterations.len()), (Some(loops::REPO_CONFIG), None, 0));
    let l = world.host.locale;
    let why = l.get_with("run.error.repoConfigNotAllowed", &[("count", "1"), ("agent", "Antigravity")]);
    until("the reason in the pane", || world.said(&record.pane_id).contains(&why)).await;
    noted(&world, &record, "loop.host.note.pausedRepoConfig", &[]).await;
    until("the notice", || world.notified(&notice(&world, &record))).await;
    for row in shown(&world, &workspace, &id).await {
        assert_eq!((&row["state"], &row["pauseReason"]), (&json!("paused"), &json!("repoConfig")), "{row}");
    }
    assert_eq!(world.said(&record.pane_id).matches(&why).count(), 1, "one attempt, not repeated");
    assert_eq!(world.refused_starts(&agy), [], "never started");
});

host_test!(a_judge_that_may_not_start_is_passed_over_for_the_next, |world| {
    let workspace = project(&world).await;
    world.add_pane(world.pane(&workspace, "p"));
    let ctx = pane_context(&world.host, "p").await.expect("the pane");
    let agy = antigravity(&world);
    let place = world.root.join("copy");
    write(&place.join("_agents/hooks.json"), HOOKS);
    let judged = ask_judge(&world.host, &ctx, "gemini", "met?", &place).await;
    let l = world.host.locale;
    let why = l.get_with("run.error.repoConfigNotAllowed", &[("count", "1"), ("agent", "Antigravity")]);
    assert_eq!((judged.verdict, judged.reason.as_str()), (loops::Verdict::Unavailable, why.as_str()));
    assert!(!settles(&judged) && world.refused_starts(&agy).is_empty(), "never started");
    let next = Judgement { verdict: loops::Verdict::NotMet, ..judged.clone() };
    assert_eq!(judged_by(vec![judged.clone(), next], judged).verdict, loops::Verdict::NotMet);
    // The copy a judge gets has none of it, so there it starts.
    strip_steering(&place).unwrap();
    let judged = ask_judge(&world.host, &ctx, "gemini", "met?", &place).await;
    assert!(judged.reason != why && !world.refused_starts(&agy).is_empty(), "{}", judged.reason);
});

// MC-616: the daemon offers the same run back before the workspace has necessarily been shown.
async fn taken_back(world: &World, visible: bool) -> LoopRecord {
    let workspace = project(world).await;
    let mut pane = world.pane(&workspace, "kept");
    pane.status = Some("running".into());
    pane.graph_runs = Some(vec![mighty_core::graph::MightyGraphRun {
        id: Some("original".into()),
        input: Some(GOAL.into()),
        status: Some("running".into()),
        agents: Some(vec![]),
        root_entries: Some(vec![]),
        result_entries: Some(vec![]),
        ..Default::default()
    }]);
    world.add_pane(pane);
    if visible {
        crate::panes::ensure(&mut world.host.view(), Some("kept")).unwrap();
    }
    let mut criterion = loops::command_criterion("state exists", "git ls-files --error-unmatch state.txt");
    criterion.id = "state".into();
    let mut record = LoopRecord::draft("restored".into(), "kept", workspace.id(), GOAL, vec![criterion]);
    record.state = LoopState::Running;
    record.started_at = Some(time::now_o());
    record.criteria_hash = loops::criteria_hash(&record.criteria);
    record.baseline = Some(loops::Baseline::default());
    record
        .iterations
        .push(serde_json::from_value(json!({"n": 1, "kind": "build", "outcome": "running", "startedAt": time::now_o()})).unwrap());
    save(&world.host, &record.clone().after_restart());
    assert_eq!(take_back(&world.host, &record.pane_id).await.as_ref(), Some(&record.id));
    until("waiting for the kept run", || lock(&LIVE).get(&record.id).is_some_and(|l| l.underway.is_none())).await;
    record
}

async fn finish_kept_run(world: &World, visible: bool) {
    let record = taken_back(world, visible).await;
    let pane = &record.pane_id;
    // Several turn_end polls (10 ms in tests).
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(world.host.view().panes.contains_key(pane), visible);
    assert_eq!(world.session(pane).unwrap().status(), "running");
    assert!(drives(pane));
    assert_eq!(take_back(&world.host, pane).await, None);
    world
        .host
        .view()
        .update(|state| {
            let session = Arc::make_mut(state.sessions_mut().iter_mut().find(|s| s.id() == pane).unwrap());
            session.status = Some("completed".into());
            let run = &mut session.graph_runs.as_mut().unwrap()[0];
            run.status = Some("completed".into());
            run.checkpoints =
                Some(vec![mighty_core::graph::RunCheckpoint { kind: "end".into(), tree: "a".repeat(40), ..Default::default() }]);
        })
        .unwrap();
    assert!(on_run_finished(&world.host, pane, "completed", Some(0.25), None, None, None));
    let result = ended(world, &record.id).await;
    assert_eq!((result.state, result.iterations.len(), result.cost_usd), (LoopState::Passed, 1, 0.25));
    assert_eq!(result.iterations[0].run_id.as_deref(), Some("original"));
    assert_eq!(result.criteria[0].status, loops::CriterionStatus::Passed);
}

host_test!(a_kept_run_finishes_and_is_checked_before_its_workspace_opens, |world| {
    finish_kept_run(&world, false).await;
});

host_test!(a_kept_run_finishes_and_is_checked_in_an_open_pane, |world| {
    finish_kept_run(&world, true).await;
});

host_test!(a_kept_run_loses_its_loop_when_the_session_is_removed, |world| {
    let record = taken_back(&world, true).await;
    world.host.view().update(|s| s.sessions_mut().retain(|p| p.id() != record.pane_id)).unwrap();
    assert_eq!(ended(&world, &record.id).await.stop_reason, Some(LoopStop::PaneClosed));
});

host_test!(a_kept_run_that_cannot_be_adopted_stays_paused_until_taken_back, |world| {
    let record = taken_back(&world, false).await;
    not_taken_back(&record.id);
    until("paused again", || !drives(&record.pane_id)).await;
    let paused = find(&world.host, &record.id).unwrap();
    assert_eq!((paused.state, paused.pause_reason.as_deref()), (LoopState::Paused, Some(loops::APP_CLOSED)));
    assert_eq!(take_back(&world.host, &record.pane_id).await, Some(record.id.clone()));
    stop(&world.host, &record.id).await.unwrap();
    assert_eq!(ended(&world, &record.id).await.stop_reason, Some(LoopStop::Person));
});

host_test!(a_kept_run_pauses_on_the_next_quit_even_without_a_view, |world| {
    let record = taken_back(&world, false).await;
    world.host.begin_closing();
    until("paused on quit", || !drives(&record.pane_id)).await;
    let paused = find(&world.host, &record.id).unwrap();
    assert_eq!((paused.state, paused.pause_reason.as_deref()), (LoopState::Paused, Some(loops::APP_CLOSED)));
});
