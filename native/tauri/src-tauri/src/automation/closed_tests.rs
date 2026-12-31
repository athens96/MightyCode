//! MC-103: what is kept at a quit for the triggers looked at while the app is closed, through the real start, watcher and quit.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mighty_core::automation::folder_watch::{FolderBaseline, LoopGuard, fingerprint_file};
use mighty_core::model::{PaneBot, RunSession};
use serde_json::{Value, json};

use super::*;
use crate::test_host::{World, host_test, until, write};

fn trigger(name: &str, on: Value, bot: bool) -> TriggerSpec {
    let mut spec = json!({"name": name, "on": on, "prompt": "look", "policy": {"approve": true}});
    if bot {
        spec["mode"] = json!("heartbeat");
        spec["pane"] = json!("@helper");
    }
    serde_json::from_value(spec).unwrap()
}

fn folder_on(path: &Path, recursive: bool, debounce: u32) -> Value {
    json!({"type": "folder", "path": path, "recursive": recursive, "debounceSecs": debounce, "debounce_secs": debounce})
}

/// A workspace, and a folder on a "drive" of its own to watch, holding `old.md`.
async fn workspace(world: &World) -> (Workspace, PathBuf) {
    let repo = world.repository("repo").await;
    let inbox = world.root.join("drive").join("inbox");
    write(&inbox.join("old.md"), "old");
    (world.workspace(&repo), inbox)
}

fn put(world: &World, workspace: &Workspace, trigger: TriggerSpec) {
    let mut settings = store::Settings { wake_when_closed: true, ..Default::default() };
    settings.workspaces.insert(workspace.id().into(), store::WorkspaceJobs { schedules: vec![], triggers: vec![trigger] });
    store::save_settings(&world.host.data_dir, &settings).unwrap();
}

fn bot(world: &World, workspace: &Workspace, asleep: Option<bool>) {
    let bot = PaneBot { handle: "helper".into(), auto: Some(false), asleep, ..Default::default() };
    world.add_pane(RunSession { bot: Some(bot), ..world.pane(workspace, "helper") });
}

fn key(workspace: &Workspace, name: &str) -> String {
    Job::key_of(workspace.id(), Origin::App, true, name)
}

fn kept_path(world: &World) -> PathBuf {
    store::folder(&world.host.data_dir).join("folders.json")
}

/// The list an earlier quit kept, holding `names`.
fn keep_before(world: &World, workspace: &Workspace, inbox: &Path, names: &[&str]) {
    let files = names.iter().map(|name| (name.to_string(), fingerprint_file(&inbox.join(name)).unwrap().1)).collect();
    let root = std::fs::canonicalize(inbox).unwrap();
    let kept = FolderBaseline { root, files, ..Default::default() };
    write(&kept_path(world), &json!({ key(workspace, "in"): kept }).to_string());
}

/// What the next start would find arrived, from the list this quit kept. None without a list.
fn arrives_next(world: &World, inbox: &Path, recursive: bool) -> Option<Vec<String>> {
    let kept: BTreeMap<String, FolderBaseline> = serde_json::from_slice(&std::fs::read(kept_path(world)).ok()?).unwrap();
    let root = std::fs::canonicalize(inbox).unwrap();
    let mut guard = LoopGuard::default();
    folder::seed_baseline(&root, recursive, &mut guard);
    let arrived = folder::arrived_while_closed(kept.values().next()?, &root, recursive, &mut guard);
    Some(arrived.iter().map(|(path, _)| path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/")).collect())
}

/// Whether the folder watch runs (its line in the log).
fn watching(world: &World) -> bool {
    let logs = std::fs::read_dir(world.root.join("logs")).into_iter().flatten().flatten();
    logs.filter_map(|log| std::fs::read_to_string(log.path()).ok()).any(|text| text.contains("' watching "))
}

async fn events(world: &World) -> usize {
    world.page.call("automationEvents", Value::Null).await.unwrap()["events"].as_array().map_or(0, Vec::len)
}

/// The names of the files the folder's events are about.
async fn told(world: &World) -> Vec<String> {
    let events = world.page.call("automationEvents", Value::Null).await.unwrap();
    let name = |event: &Value| event["event"]["fields"]["file.name"].as_str().unwrap().to_string();
    let mut names: Vec<String> = events["events"].as_array().unwrap().iter().map(name).collect();
    names.sort();
    names
}

host_test!(a_file_that_came_while_closed_starts_the_trigger_once, |world| {
    let (workspace, inbox) = workspace(&world).await;
    keep_before(&world, &workspace, &inbox, &["old.md"]);
    write(&inbox.join("new.md"), "new");
    put(&world, &workspace, trigger("in", folder_on(&inbox, false, 1), false));
    start(&world.host, &world.platform);
    until("watching", || watching(&world)).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(events(&world).await, 1);
    shutdown(&world.host);
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec![]), "and is known at the next start");
});

host_test!(a_folder_that_was_away_keeps_its_list, |world| {
    let (workspace, inbox) = workspace(&world).await;
    keep_before(&world, &workspace, &inbox, &["old.md"]);
    write(&inbox.join("new.md"), "new");
    put(&world, &workspace, trigger("in", folder_on(&inbox, false, 1), false));
    let (drive, away) = (world.root.join("drive"), world.root.join("away"));
    std::fs::rename(&drive, &away).unwrap();
    start(&world.host, &world.platform);
    until("the jobs read", jobs_read).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    shutdown(&world.host);
    std::fs::rename(&away, &drive).unwrap();
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec!["new.md".to_string()]));
});

host_test!(a_quit_right_after_the_start_keeps_the_list, |world| {
    let (workspace, inbox) = workspace(&world).await;
    keep_before(&world, &workspace, &inbox, &["old.md"]);
    write(&inbox.join("new.md"), "new");
    put(&world, &workspace, trigger("in", folder_on(&inbox, false, 1), false));
    start(&world.host, &world.platform);
    shutdown(&world.host);
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec!["new.md".to_string()]));
});

#[cfg(unix)]
host_test!(a_folder_refused_once_does_not_come_back_as_new, |world| {
    use std::os::unix::fs::PermissionsExt;
    let (workspace, inbox) = workspace(&world).await;
    keep_before(&world, &workspace, &inbox, &["old.md"]);
    write(&inbox.join("new.md"), "new");
    put(&world, &workspace, trigger("in", folder_on(&inbox, false, 1), false));
    let mode = |mode| std::fs::set_permissions(&inbox, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    if std::fs::read_dir(&inbox).is_ok() {
        mode(0o755);
        mighty_test_skip::skipped!("this user reads every folder");
        return;
    }
    start(&world.host, &world.platform);
    until("watching", || watching(&world)).await;
    shutdown(&world.host);
    mode(0o755);
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec!["new.md".to_string()]), "only what came");
});

host_test!(what_the_bot_wrote_just_before_the_quit_is_not_the_persons, |world| {
    let (workspace, inbox) = workspace(&world).await;
    bot(&world, &workspace, None);
    // Its events settle long after the bot's own time is over.
    put(&world, &workspace, trigger("in", folder_on(&inbox, false, 30), true));
    start(&world.host, &world.platform);
    until("watching", || watching(&world)).await;
    folder::on_bot_run_started(&world.host, "helper");
    // Running when the quit begins (in the daemon it goes on): no list.
    before_shutdown(&world.host);
    folder::keep_baselines(&world.host);
    assert_eq!(arrives_next(&world, &inbox, false), None, "running");
    write(&inbox.join("summary.md"), "the bot's own");
    tokio::time::sleep(Duration::from_secs(1)).await;
    folder::on_bot_run_finished(&world.host, "helper");
    before_shutdown(&world.host);
    folder::keep_baselines(&world.host);
    assert_eq!(arrives_next(&world, &inbox, false), None, "ended a moment ago");
    tokio::time::sleep(Duration::from_secs(5)).await;
    write(&inbox.join("mine.md"), "the person's");
    tokio::time::sleep(Duration::from_secs(1)).await;
    before_shutdown(&world.host);
    shutdown(&world.host);
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec!["mine.md".to_string()]));
});

/// MC-602: one of the bot's tool calls, that names no file, writes `name`.
fn bot_writes(inbox: &Path, name: &str) {
    let tool = |state: &str| {
        let call = mighty_core::model::AgentActivity {
            id: name.into(),
            provider: "claude".into(),
            kind: "tool".into(),
            summary: "python3 make.py".into(),
            state: state.into(),
            tool_name: Some("Bash".into()),
            output: None,
            duration_ms: None,
        };
        folder::on_run_activity("helper", &call);
    };
    tool("running");
    write(&inbox.join(name), &format!("the bot's {name}"));
    tool("completed");
}

/// MC-602: a watch with a bot, its folder quiet, whose file notices are held back from here on; the bot's run has begun.
async fn late_notices(world: &World, debounce: u32) -> PathBuf {
    let (workspace, inbox) = workspace(world).await;
    bot(world, &workspace, None);
    put(world, &workspace, trigger("in", folder_on(&inbox, false, debounce), true));
    start(&world.host, &world.platform);
    until("watching", || watching(world)).await;
    folder::notices::hold();
    folder::on_bot_run_started(&world.host, "helper");
    tokio::time::sleep(Duration::from_millis(50)).await;
    inbox
}

/// Once the bot's time is over: its files and what follows clearly on their side of it.
async fn after_the_run() {
    tokio::time::sleep(Duration::from_millis(50)).await;
    folder::notices::end_run("helper");
    tokio::time::sleep(Duration::from_millis(50)).await;
}

host_test!(the_bots_file_does_not_wake_it_when_its_notice_comes_late, |world| {
    let inbox = late_notices(&world, 1).await;
    bot_writes(&inbox, "summary.md");
    bot_writes(&inbox, "shared.md");
    after_the_run().await;
    until("the notices", || ["summary.md", "shared.md"].iter().all(|name| folder::notices::held(name))).await;
    folder::notices::let_go();
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(told(&world).await, [""; 0], "the bot's own");
    // The person goes on in the same folder, in a file of the bot's too.
    write(&inbox.join("mine.md"), "the person's");
    write(&inbox.join("shared.md"), "the person's edit");
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(told(&world).await, ["mine.md", "shared.md"], "the person's");
    shutdown(&world.host);
});

host_test!(the_persons_change_right_after_the_bots_counts_when_both_notices_come_late, |world| {
    let inbox = late_notices(&world, 1).await;
    bot_writes(&inbox, "summary.md");
    bot_writes(&inbox, "shared.md");
    after_the_run().await;
    write(&inbox.join("mine.md"), "the person's");
    write(&inbox.join("shared.md"), "the person's edit");
    until("the notices", || ["summary.md", "shared.md", "mine.md"].iter().all(|name| folder::notices::held(name))).await;
    folder::notices::let_go();
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(told(&world).await, ["mine.md", "shared.md"], "the person's, not the bot's");
    shutdown(&world.host);
});

host_test!(a_quit_with_the_bots_notice_come_late_does_not_tell_its_file_as_the_persons, |world| {
    let inbox = late_notices(&world, 30).await;
    bot_writes(&inbox, "summary.md");
    after_the_run().await;
    write(&inbox.join("mine.md"), "the person's");
    until("the notices", || ["summary.md", "mine.md"].iter().all(|name| folder::notices::held(name))).await;
    folder::notices::let_go();
    tokio::time::sleep(Duration::from_secs(1)).await;
    before_shutdown(&world.host);
    shutdown(&world.host);
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec!["mine.md".to_string()]));
});

host_test!(a_quit_before_the_bots_notice_came_does_not_tell_its_file_as_the_persons, |world| {
    let inbox = late_notices(&world, 1).await;
    bot_writes(&inbox, "summary.md");
    bot_writes(&inbox, "old.md");
    after_the_run().await;
    write(&inbox.join("mine.md"), "the person's");
    before_shutdown(&world.host);
    shutdown(&world.host);
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec!["mine.md".to_string()]));
});

host_test!(a_file_of_the_bots_the_person_edits_while_closed_is_the_persons, |world| {
    let inbox = late_notices(&world, 1).await;
    folder::notices::let_go();
    bot_writes(&inbox, "summary.md");
    after_the_run().await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    before_shutdown(&world.host);
    shutdown(&world.host);
    write(&inbox.join("summary.md"), "the person's edit");
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec!["summary.md".to_string()]));
});

/// MC-605: a watch with a bot, its folder quiet, its files settling five seconds after their last notice.
async fn quiet_watch(world: &World) -> PathBuf {
    let (workspace, inbox) = workspace(world).await;
    write(&inbox.join("shared.md"), "shared");
    bot(world, &workspace, None);
    put(world, &workspace, trigger("in", folder_on(&inbox, false, 5), true));
    start(&world.host, &world.platform);
    until("watching", || watching(world)).await;
    inbox
}

/// MC-605: the files the person puts into the folder, their notices come; a moment later the bot's run starts.
async fn persons_files_then_the_run(world: &World, inbox: &Path, names: &[&str]) {
    for name in names {
        write(&inbox.join(name), &format!("the person's {name}"));
    }
    until("the notices", || names.iter().all(|name| folder::notices::came(name))).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    folder::on_bot_run_started(&world.host, "helper");
}

/// Waits for the events about `names`, then long enough for one too many.
async fn told_in_the_end(world: &World, names: &[&str]) {
    let end = tokio::time::Instant::now() + Duration::from_secs(30);
    while told(world).await.len() < names.len() && tokio::time::Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(told(world).await, names);
}

host_test!(a_file_put_in_just_before_the_run_is_told_once_after_it, |world| {
    let inbox = quiet_watch(&world).await;
    // A new file, a changed one, and one the bot changes again.
    persons_files_then_the_run(&world, &inbox, &["mine.md", "old.md", "shared.md"]).await;
    bot_writes(&inbox, "shared.md");
    bot_writes(&inbox, "summary.md");
    until("all settled", || folder::notices::settled(4)).await;
    assert_eq!(told(&world).await, [""; 0], "not while the bot runs");
    folder::notices::end_run("helper");
    told_in_the_end(&world, &["mine.md", "old.md"]).await;
    shutdown(&world.host);
});

host_test!(a_file_waiting_through_several_runs_is_told_once_after_the_last, |world| {
    let inbox = quiet_watch(&world).await;
    persons_files_then_the_run(&world, &inbox, &["mine.md"]).await;
    until("settled", || folder::notices::settled(1)).await;
    for name in ["first.md", "second.md"] {
        // The bot's own, at the very end of a run; the next one starts in its grace period.
        bot_writes(&inbox, name);
        folder::on_bot_run_finished(&world.host, "helper");
        folder::on_bot_run_started(&world.host, "helper");
    }
    until("all settled", || folder::notices::settled(3)).await;
    assert_eq!(told(&world).await, [""; 0], "not while the bot runs");
    folder::notices::end_run("helper");
    told_in_the_end(&world, &["mine.md"]).await;
    shutdown(&world.host);
});

// The watch still counts the bot as busy for a while after its grace period when it holds files.
host_test!(a_file_put_in_right_after_the_bots_time_is_told, |world| {
    let (workspace, inbox) = workspace(&world).await;
    bot(&world, &workspace, None);
    put(&world, &workspace, trigger("in", folder_on(&inbox, false, 1), true));
    start(&world.host, &world.platform);
    until("watching", || watching(&world)).await;
    folder::on_bot_run_started(&world.host, "helper");
    tokio::time::sleep(Duration::from_millis(50)).await;
    bot_writes(&inbox, "summary.md");
    until("held", || folder::notices::settled(1)).await;
    after_the_run().await;
    write(&inbox.join("mine.md"), "the person's");
    write(&inbox.join("old.md"), "the person's edit");
    told_in_the_end(&world, &["mine.md", "old.md"]).await;
    shutdown(&world.host);
});

/// MC-605: the bot's `summary.md`, only its attributes changed after the run (as a tag or a sync client's mark does), and what the
/// person made elsewhere while the bot's tool ran and put in after the run, moved and copied with its own time. No notice came yet.
#[cfg(unix)]
async fn attributes_changed_after_the_run(world: &World, debounce: u32) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let inbox = late_notices(world, debounce).await;
    let desk = world.root.join("desk");
    bot_writes(&inbox, "summary.md");
    for name in ["moved.md", "copied.md"] {
        write(&desk.join(name), &format!("the person's {name}"));
    }
    after_the_run().await;
    std::fs::set_permissions(inbox.join("summary.md"), std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::rename(desk.join("moved.md"), inbox.join("moved.md")).unwrap();
    std::fs::copy(desk.join("copied.md"), inbox.join("copied.md")).unwrap();
    let modified = std::fs::metadata(desk.join("copied.md")).unwrap().modified().unwrap();
    std::fs::File::options().write(true).open(inbox.join("copied.md")).unwrap().set_modified(modified).unwrap();
    inbox
}

#[cfg(unix)]
host_test!(a_file_of_the_bots_whose_attributes_change_before_its_late_notice_is_its_own, |world| {
    attributes_changed_after_the_run(&world, 1).await;
    until("the notices", || ["summary.md", "moved.md", "copied.md"].iter().all(|name| folder::notices::held(name))).await;
    folder::notices::let_go();
    told_in_the_end(&world, &["copied.md", "moved.md"]).await;
    shutdown(&world.host);
});

#[cfg(unix)]
host_test!(a_quit_after_the_bots_file_had_its_attributes_changed_does_not_tell_it, |world| {
    let inbox = attributes_changed_after_the_run(&world, 1).await;
    before_shutdown(&world.host);
    shutdown(&world.host);
    assert_eq!(arrives_next(&world, &inbox, false), Some(vec!["copied.md".to_string(), "moved.md".to_string()]));
});

host_test!(a_folder_the_bot_moved_in_is_known_as_its_own, |world| {
    let (workspace, inbox) = workspace(&world).await;
    bot(&world, &workspace, None);
    put(&world, &workspace, trigger("in", folder_on(&inbox, true, 1), true));
    start(&world.host, &world.platform);
    until("watching", || watching(&world)).await;
    let out = world.root.join("out");
    write(&out.join("a.md"), "a");
    write(&out.join("deep").join("b.md"), "b");
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    folder::on_bot_run_started(&world.host, "helper");
    // Files from before the run, moved by a command that names only their folder.
    let tool = |state: &str| {
        let call = mighty_core::model::AgentActivity {
            id: "t1".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            summary: "mv ../out drive/inbox/done".into(),
            state: state.into(),
            tool_name: Some("Bash".into()),
            output: None,
            duration_ms: None,
        };
        folder::on_run_activity("helper", &call);
    };
    tool("running");
    std::fs::rename(&out, inbox.join("done")).unwrap();
    tool("completed");
    tokio::time::sleep(Duration::from_secs(1)).await;
    folder::on_bot_run_finished(&world.host, "helper");
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(events(&world).await, 0);
    before_shutdown(&world.host);
    shutdown(&world.host);
    assert_eq!(arrives_next(&world, &inbox, true), Some(vec![]));
});

host_test!(a_sleeping_bots_triggers_do_not_wake_the_computer, |world| {
    let (workspace, inbox) = workspace(&world).await;
    bot(&world, &workspace, Some(true));
    let github = json!({"type": "github", "events": ["pr_opened"], "repo": "o/r"});
    let standing = json!({"type": "standing", "command": "true", "everyMinutes": 5, "dailyCap": 5});
    for (on, bot, wakes) in [
        (folder_on(&inbox, false, 1), true, false),
        (github.clone(), true, false),
        (standing.clone(), true, false),
        (github, false, true),
        (standing, false, true),
    ] {
        put(&world, &workspace, trigger("t", on.clone(), bot));
        *lock(&automation().settings) = store::load_settings(&world.host.data_dir);
        reload(&world.host).await;
        assert!(jobs()[0].runnable());
        assert_eq!(triggers::closed_look(&world.host, Utc::now()).is_some(), wakes, "{on}");
    }
});

host_test!(a_shortened_interval_is_looked_at_at_its_new_pace, |world| {
    let (workspace, _) = workspace(&world).await;
    let every = |minutes: u32| json!({"type": "standing", "command": "true", "everyMinutes": minutes, "dailyCap": 5});
    put(&world, &workspace, trigger("st", every(1_440), false));
    let next = Some(Utc::now() + chrono::Duration::hours(24));
    let mut state = store::State::default();
    state.looks.insert(key(&workspace, "st"), mighty_core::automation::wake::Look { next, ..Default::default() });
    store::save_state(&world.host.data_dir, &state).unwrap();
    start(&world.host, &world.platform);
    until("the jobs read", || !jobs().is_empty()).await;
    put_trigger(&world.host, workspace.id(), None, trigger("st", every(30), false)).unwrap();
    let minutes = || {
        let now = Utc::now();
        triggers::closed_look(&world.host, now).map(|at| (at - now).num_minutes())
    };
    until("the new pace", || minutes().is_some_and(|minutes| minutes <= 30)).await;
});

host_test!(a_quit_before_the_jobs_are_read_knows_it, |world| {
    let (workspace, inbox) = workspace(&world).await;
    put(&world, &workspace, trigger("in", folder_on(&inbox, false, 1), false));
    start(&world.host, &world.platform);
    assert!(!jobs_read());
    until("the jobs read", jobs_read).await;
    assert!(!jobs().is_empty());
});
