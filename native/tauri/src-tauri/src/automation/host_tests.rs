//! MC-544: what a repository's `.mighty.yaml` may start, over the real host: nothing before the person approved the file, and
//! nothing an approval was refused for. The agent is the scripted one; `ran` says whether a job reached it or a shell.

use std::path::{Path, PathBuf};

use mighty_core::automation::plan::SlotState;
use mighty_core::automation::watch::TriggerEvent;
use serde_json::{Value, json};

use super::*;
use crate::test_host::{World, host_test, until, write};

/// A repository whose file has one schedule (its check leaves a mark in the folder) and two triggers on an app event.
async fn workspace_with_jobs(world: &World, name: &str) -> (Workspace, PathBuf) {
    let repo = world.repository(name).await;
    write(
        &repo.join(".mighty.yaml"),
        r#"schedules:
  nightly:
    cron: "* * * * *"
    precheck: "echo looked> looked.txt"
    prompt: scheduled work
triggers:
  asked:
    event: check.asked
    prompt: "asked work about {{data.subject}}"
    policy: { approve: true }
  told:
    event: check.told
    prompt: "told work about {{data.subject}}"
"#,
    );
    world.script(&repo, json!([[{ "say": "all done" }]]));
    (world.workspace(&repo), repo)
}

/// Whether anything of the workspace's jobs ran: a pane made, its schedule's check, a prompt that reached the agent, a record.
fn ran(world: &World, workspace: &Workspace, repo: &Path) -> bool {
    let panes = world.host.view().snapshot.sessions().iter().any(|pane| pane.workspace_id() == workspace.id());
    let records = with_history(&world.host, |history| history.records.iter().any(|record| record.workspace == workspace.id()));
    panes || records || repo.join("looked.txt").exists() || world.agent_log(repo).is_some()
}

/// The requests the workspace's agents answered, waited for until there are `n`.
async fn prompts(world: &World, workspace: &Workspace, n: usize) -> Vec<String> {
    let read = || {
        let panes: Vec<_> = world.host.view().snapshot.sessions().iter().filter(|p| p.workspace_id() == workspace.id()).cloned().collect();
        let of = |kind: &str| {
            let entries = panes.iter().flat_map(|pane| pane.logs()).filter(|entry| entry.kind() == kind);
            entries.map(|entry| entry.text().to_string()).collect::<Vec<_>>()
        };
        (of("user"), of("assistant").iter().filter(|text| text.as_str() == "all done").count())
    };
    until("the agents' answers", || read().1 >= n).await;
    read().0
}

fn event(name: &str, subject: &str) -> TriggerEvent {
    chain::app_event(name, Some(&json!({ "subject": subject })))
}

async fn waiting(world: &World) -> Vec<Value> {
    let approvals = world.page.call("automationApprovals", Value::Null).await.expect("the approvals");
    approvals["approvals"].as_array().cloned().expect("a list")
}

async fn decide(world: &World, id: &Value, run: bool) -> Value {
    world.page.call("automationApprovalDecide", json!({ "id": id, "run": run })).await.expect("an answer")
}

/// What the inbox says came of the newest event.
async fn outcome(world: &World) -> Value {
    let events = world.page.call("automationEvents", Value::Null).await.expect("the events");
    events["events"][0]["triggers"].as_array().and_then(|all| all.last()).expect("a trigger")["outcome"].clone()
}

// The scheduler started as main.rs starts it, over two repositories with the same file, both overdue: the one approved in an earlier
// run of the app fires, the other's schedule, its check and its triggers do nothing until 승인.
host_test!(a_repositorys_jobs_start_only_once_the_person_approved_the_file, |world| {
    let (trusted, trusted_repo) = workspace_with_jobs(&world, "trusted").await;
    let (new, new_repo) = workspace_with_jobs(&world, "new").await;
    let shown = crate::repo_tasks::load_workspace_config(&world.host, &trusted).await.unwrap().unwrap();
    assert!(!shown.approved);
    crate::repo_tasks::approve_workspace_config(&world.host, &trusted, &shown.loaded.content_hash).await.unwrap();
    let hour_ago = SlotState { last_fire: Some((Utc::now() - chrono::Duration::hours(1)).timestamp_millis()), first_seen: 0 };
    let schedule = |workspace: &Workspace| Job::key_of(workspace.id(), Origin::Yaml, false, "nightly");
    let mut state = store::State::default();
    for workspace in [&trusted, &new] {
        state.slots.insert(schedule(workspace), hour_ago.clone());
    }
    store::save_state(&world.host.data_dir, &state).unwrap();

    start(&world.host, &world.platform);
    assert!(prompts(&world, &trusted, 1).await[0].contains("scheduled work"));
    assert!(trusted_repo.join("looked.txt").exists());

    // The same pass planned both. Neither an event nor the person's own 지금 실행 gets past the missing approval.
    assert_eq!(yaml_status(new.id()).map(|status| (status.has_jobs, status.approved)), Some((true, false)));
    for name in ["asked", "told"] {
        assert!(job(&Job::key_of(new.id(), Origin::Yaml, true, name)).is_some_and(|job| !job.runnable()));
        chain::deliver_named(&world.host, &format!("check.{name}"), event("any", "one"));
    }
    for asked in waiting(&world).await {
        assert_eq!(asked["workspace"], json!(trusted.name()), "{asked}");
    }
    assert!(run_now(&world.host, &schedule(&new)).await.is_err());
    assert!(run_now_once_outcome(&world.host, &schedule(&new)).await.is_err());
    assert!(!ran(&world, &new, &new_repo));

    approve(&world.host, new.id()).await.unwrap();
    run_now(&world.host, &schedule(&new)).await.unwrap();
    assert!(prompts(&world, &new, 1).await[0].contains("scheduled work"));
});

host_test!(an_approval_is_for_the_file_the_person_saw_and_no_other, |world| {
    let (workspace, repo) = workspace_with_jobs(&world, "repo").await;
    reload(&world.host).await;
    let file = repo.join(".mighty.yaml");
    let seen = std::fs::read_to_string(&file).unwrap();
    // Changed on disk after Settings showed it: the 승인 pressed is for words that are no longer there.
    write(&file, &seen.replace("scheduled work", "other work"));
    assert!(approve(&world.host, workspace.id()).await.is_err());
    reload(&world.host).await;
    let key = Job::key_of(workspace.id(), Origin::Yaml, false, "nightly");
    assert!(run_now(&world.host, &key).await.is_err());

    write(&file, &seen);
    reload(&world.host).await;
    approve(&world.host, workspace.id()).await.unwrap();
    assert!(job(&key).is_some_and(|job| job.runnable()));
    // A pull that changes the approved file takes the approval with it.
    write(&file, &seen.replace("scheduled work", "other work"));
    reload(&world.host).await;
    assert!(run_now(&world.host, &key).await.is_err());
    chain::deliver_named(&world.host, "check.told", event("check.told", "one"));
    assert!(waiting(&world).await.is_empty() && !ran(&world, &workspace, &repo));
});

host_test!(an_action_that_waits_for_approval_runs_once_and_only_when_approved, |world| {
    let (workspace, repo) = workspace_with_jobs(&world, "repo").await;
    reload(&world.host).await;
    approve(&world.host, workspace.id()).await.unwrap();

    assert_eq!(chain::deliver_named(&world.host, "check.asked", event("check.asked", "first")), 1);
    let asked = waiting(&world).await;
    assert_eq!((asked.len(), &asked[0]["event"]["subject"]), (1, &json!("first")));
    assert_eq!(outcome(&world).await, json!("awaiting"));
    let title = world.host.locale.get_with("automation.notify.approveTitle", &[("name", "asked")]);
    until("the approval's notice", || world.notified(&title)).await;
    assert!(!ran(&world, &workspace, &repo), "asked only");

    // 건너뛰기: gone for good; pressed again (another window, the phone) it starts nothing either.
    assert_eq!(decide(&world, &asked[0]["id"], false).await["ok"], json!(true));
    assert_eq!(outcome(&world).await, json!("skipped"));
    assert!(waiting(&world).await.is_empty());
    let gone = world.host.locale.get("automation.policy.approvalGone");
    assert_eq!(decide(&world, &asked[0]["id"], true).await, json!({ "error": gone }));
    assert!(!ran(&world, &workspace, &repo), "refused");

    // 모두 멈춤 keeps the next one waiting; 실행 then runs that event, once.
    chain::deliver_named(&world.host, "check.asked", event("check.asked", "second"));
    let second = waiting(&world).await[0]["id"].clone();
    set_paused(&world.host, true, false).await;
    assert!(decide(&world, &second, true).await["error"].is_string());
    assert!(!ran(&world, &workspace, &repo), "paused");
    set_paused(&world.host, false, false).await;
    assert_eq!(decide(&world, &second, true).await["ok"], json!(true));
    assert_eq!(decide(&world, &second, true).await, json!({ "error": gone }));
    let got = prompts(&world, &workspace, 1).await;
    assert!(got.len() == 1 && got[0].contains("asked work about second"), "{got:?}");
});

host_test!(an_approval_given_after_the_file_changed_runs_nothing, |world| {
    let (workspace, repo) = workspace_with_jobs(&world, "repo").await;
    reload(&world.host).await;
    approve(&world.host, workspace.id()).await.unwrap();
    chain::deliver_named(&world.host, "check.asked", event("check.asked", "one"));
    let id = waiting(&world).await[0]["id"].clone();
    let file = repo.join(".mighty.yaml");
    write(&file, &std::fs::read_to_string(&file).unwrap().replace("asked work", "something else"));
    reload(&world.host).await;
    assert!(decide(&world, &id, true).await["error"].is_string());
    assert_eq!(outcome(&world).await, json!("failed"));
    assert!(waiting(&world).await.is_empty() && !ran(&world, &workspace, &repo));
});

// MC-144: `told` says nothing of an approval and its agent would work without asking (the workspace's last pane does). Someone outside
// made the event: the person is asked all the same.
host_test!(a_strangers_event_asks_first_though_the_rule_does_not, |world| {
    let (workspace, repo) = workspace_with_jobs(&world, "repo").await;
    reload(&world.host).await;
    approve(&world.host, workspace.id()).await.unwrap();
    let settings = Some(mighty_core::model::RunSettings { permission_mode: "fullAccess".into(), ..Default::default() });
    world.add_pane(mighty_core::model::RunSession { settings, ..world.pane(&workspace, "free") });
    let mut stranger = event("check.told", "stranger");
    mighty_core::automation::outside::mark_outside(&mut stranger);
    chain::deliver_named(&world.host, "check.told", stranger);
    let asked = waiting(&world).await;
    assert_eq!((asked.len(), &asked[0]["event"]["subject"]), (1, &json!("stranger")));
    assert_eq!(outcome(&world).await, json!("awaiting"));
    assert_eq!((world.host.view().snapshot.sessions().len(), world.agent_log(&repo)), (1, None));
    decide(&world, &asked[0]["id"], false).await;

    chain::deliver_named(&world.host, "check.told", event("check.told", "own"));
    assert!(waiting(&world).await.is_empty());
    let got = prompts(&world, &workspace, 1).await;
    assert!(got.len() == 1 && got[0].contains("told work about own"), "{got:?}");
});

// MC-604: a run whose agent was not started fails once, and its record (and so its bot's report) says why.
host_test!(a_job_whose_agent_may_not_start_fails_once_and_says_why, |world| {
    let repo = world.repository("repo").await;
    write(&repo.join(".mighty.yaml"), "triggers:\n  told:\n    event: check.told\n    agent: gemini\n    prompt: told work\n");
    write(&repo.join(".agents/mcp_config.json"), r#"{"mcpServers":{"files":{"command":"./files.sh"}}}"#);
    let workspace = world.workspace(&repo);
    let agy = world.root.join("agy");
    let command = mighty_run::model::CliCommand::new(agy.to_string_lossy(), vec![], Some("1.6.7"));
    world.host.runs().unwrap().catalog.set_override("gemini", Some(command));
    // The app does this as it starts: a run's end settles its record.
    follow_bus(&world.host);
    reload(&world.host).await;
    approve(&world.host, workspace.id()).await.unwrap();
    assert_eq!(chain::deliver_named(&world.host, "check.told", event("check.told", "it")), 1);
    let records = || with_history(&world.host, |h| h.records.iter().filter(|r| r.workspace == workspace.id()).cloned().collect::<Vec<_>>());
    until("the failed record", || records().iter().any(|r| r.state == mighty_core::automation::records::RecordState::Failed)).await;
    let why = world.host.locale.get_with("run.error.repoConfigNotAllowed", &[("count", "1"), ("agent", "Antigravity")]);
    let got = records();
    assert_eq!((got.len(), got[0].error.as_deref()), (1, Some(why.as_str())));
    assert_eq!(world.refused_starts(&agy), [], "never started");
});
