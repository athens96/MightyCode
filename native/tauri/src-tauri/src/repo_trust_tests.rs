//! MC-592, over a real host: who is asked, what is kept, what is moved over once.

use std::time::Duration;

use mighty_core::model::{RequestSourceKind, Workspace};
use serde_json::{Value, json};

use super::*;
use crate::test_host::{World, host_test, until};

const HOOK: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"./setup.sh"}]}]}}"#;

fn write(folder: &Path, name: &str, text: &str) {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A workspace over a new folder with one hook, and a Claude pane `p` in it.
fn repository(world: &World) -> (PathBuf, Workspace) {
    let folder = world.root.join("repo");
    write(&folder, ".claude/settings.json", HOOK);
    let workspace = world.workspace(&folder);
    world.add_pane(world.pane(&workspace, "p"));
    crate::panes::ensure(&mut world.host.view(), Some("p")).unwrap();
    (folder, workspace)
}

fn ask(folder: &Path, workspace: &Workspace, attended: bool) -> RepoAsk {
    let found = repo_config::scan(Agent::Claude, folder, &Own::default());
    RepoAsk { agent: Agent::Claude, host: None, session_id: "p".into(), workspace: workspace.clone(), found, attended }
}

async fn shown(world: &World) -> RepoConfigCard {
    until("the card", || input(&world.host, "p").is_some()).await;
    input(&world.host, "p").unwrap()
}

fn check_wait(world: &World, waiting: bool) {
    let mut view = world.host.view();
    view.sync();
    view.shows_dashboard = true;
    let shell = world.host.shell_model(&mut view);
    let pane = shell.panes.iter().find(|p| p.id == "p").unwrap();
    assert_eq!(pane.pending_repo_config, waiting);
    assert_eq!(pane.waiting, usize::from(waiting));
    assert_eq!(shell.dashboard.unwrap().waiting, pane.waiting);
    assert_eq!(pane.tone == "wait", waiting);
    assert_eq!((pane.pending_permissions, pane.pending_questions, &pane.pending_request_id), (0, 0, &None));
}

async fn answers(world: &World, card: &RepoConfigCard, allow: bool) {
    let args = json!({"paneId": "p", "id": card.id, "allow": allow});
    world.page.call("repoConfigAnswer", args).await.unwrap();
}

host_test!(a_yes_is_kept_by_content_under_the_workspace, |world| {
    let (folder, workspace) = repository(&world);
    let host = world.host.clone();
    assert!(!decide(&host, ask(&folder, &workspace, false)).await, "nobody is there to ask");
    assert!(input(&host, "p").is_none());

    let run = tokio::spawn({
        let (host, ask) = (host.clone(), ask(&folder, &workspace, true));
        async move { decide(&host, ask).await }
    });
    let card = shown(&world).await;
    assert!(!card.changed && card.can_allow);
    // The card shows the path as the system writes it.
    let path = card.sources[0].path.replace('\\', "/");
    assert_eq!((path.as_str(), card.sources[0].items[0].detail.as_str()), (".claude/settings.json", "./setup.sh"));
    // An answer to another card is no answer.
    world.page.call("repoConfigAnswer", json!({"paneId": "p", "id": "older", "allow": true})).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!run.is_finished());
    answers(&world, &card, true).await;
    assert!(run.await.unwrap());
    assert!(input(&host, "p").is_none());

    // From now on without a person too, in a worktree of the workspace too, and after a restart.
    assert!(decide(&host, ask(&folder, &workspace, false)).await);
    let tree = world.root.join("tree");
    write(&tree, ".claude/settings.json", HOOK);
    assert!(decide(&host, ask(&tree, &workspace, false)).await);
    assert!(
        load(&host.data_dir).holds(&canonical_workspace_key(workspace.path()), &repo_config::scan(Agent::Claude, &folder, &Own::default()))
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(host.data_dir.join(FILE_NAME)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // Another workspace's yes is not this one's, and changed content is asked about as changed.
    let other = Workspace { path: Some(tree.to_string_lossy().into_owned()), ..workspace.clone() };
    assert!(!decide(&host, ask(&tree, &other, false)).await);
    write(&folder, ".claude/settings.json", &HOOK.replace("setup", "other"));
    assert!(!decide(&host, ask(&folder, &workspace, false)).await);
    let run = tokio::spawn({
        let (host, ask) = (host.clone(), ask(&folder, &workspace, true));
        async move { decide(&host, ask).await }
    });
    let card = shown(&world).await;
    assert!(card.changed && !card.sources[0].allowed);
    // A stopped run takes its card with it.
    check_wait(&world, true);
    run.abort();
    until("the card gone", || input(&host, "p").is_none()).await;
    check_wait(&world, false);
});

host_test!(a_no_is_not_asked_about_again_in_its_pane, |world| {
    let (folder, workspace) = repository(&world);
    let host = world.host.clone();
    let run = tokio::spawn({
        let (host, ask) = (host.clone(), ask(&folder, &workspace, true));
        async move { decide(&host, ask).await }
    });
    let card = shown(&world).await;
    answers(&world, &card, false).await;
    assert!(!run.await.unwrap());
    check_wait(&world, false);
    assert!(!decide(&host, ask(&folder, &workspace, true)).await, "answered at once");
    assert!(!lock(&of(&host).allowed).has(&canonical_workspace_key(workspace.path()), None));
    let advisor = left_out_arguments(&host, "claude", folder.to_str().unwrap()).await.unwrap();
    assert_eq!(advisor[0], "--setting-sources", "an advisor leaves them out as well");
});

host_test!(what_cannot_be_read_cannot_be_allowed, |world| {
    let (folder, workspace) = repository(&world);
    std::fs::create_dir_all(folder.join(".mcp.json")).unwrap();
    let host = world.host.clone();
    let run = tokio::spawn({
        let (host, ask) = (host.clone(), ask(&folder, &workspace, true));
        async move { decide(&host, ask).await }
    });
    let card = shown(&world).await;
    assert!(!card.can_allow);
    answers(&world, &card, true).await;
    assert!(!run.is_finished() && input(&host, "p").is_some());
    answers(&world, &card, false).await;
    assert!(!run.await.unwrap());
});

host_test!(a_desktop_request_waits_for_the_card_and_a_loops_goes_on, |world| {
    let (folder, workspace) = repository(&world);
    let host = world.host.clone();
    let left_out = || world.agent_log(&folder).unwrap_or_default().matches("--setting-sources").count();
    let send = |source: RequestSourceKind| {
        let mut request = mighty_run::StartRunRequest::new("p", workspace.id(), "claude", "hello");
        request.source = Some(source.into());
        let service = host.engine().unwrap().service.clone();
        async move { service.start(request).await.unwrap() }
    };
    let said = |key: &str| {
        let words = host.locale.get_with(key, &[("count", "1")]);
        host.view().snapshot.session("p").unwrap().logs().iter().filter(|entry| entry.text() == words).count()
    };
    let ended = || !host.engine().unwrap().service.is_session_running("p");
    send(RequestSourceKind::Desktop).await;
    let card = shown(&world).await;
    let pushed = |m: &Value| m["kind"] == "cards" && m["cards"].as_array().is_some_and(|c| c.iter().any(|c| c["kind"] == "repoConfig"));
    crate::panes::flush(&host);
    let pushed = world.page.message("the card on the page", pushed).await;
    assert!(pushed.to_string().contains("./setup.sh"));
    assert!(!ended(), "the run waits");
    check_wait(&world, true);
    answers(&world, &card, true).await;
    check_wait(&world, false);
    until("the allowed run's end", ended).await;
    assert_eq!((said("run.notice.repoConfigLeftOut"), left_out()), (0, 0));
    assert!(world.agent_log(&folder).is_some(), "it ran");

    // The same folder with other content: a loop's run is not stopped by it, and says what it left out.
    write(Path::new(workspace.path()), ".claude/settings.json", &HOOK.replace("setup", "other"));
    send(RequestSourceKind::Loop).await;
    until("the loop's run's end", ended).await;
    until("its line", || {
        host.view().sync();
        said("run.notice.repoConfigLeftOut") == 1
    })
    .await;
    assert_eq!(left_out(), 1);
    assert!(input(&host, "p").is_none());
});

host_test!(what_ran_before_is_allowed_once, |world| {
    let (folder, workspace) = repository(&world);
    let host = world.host.clone();
    let snapshot = host.view().snapshot.clone();
    assert!(earlier_folders(&snapshot, &|_| None).is_empty(), "a pane that ran nothing is no record");
    host.view()
        .update(|state| {
            let pane = Arc::make_mut(&mut state.sessions_mut()[0]);
            pane.resume_id = Some("0817e5e9-3c0b-4a51-9d0e-6f7a1b2c3d4e".into());
        })
        .unwrap();
    let earlier = earlier_folders(&host.view().snapshot, &|_| None);
    let key = canonical_workspace_key(workspace.path());
    assert_eq!(earlier, [Earlier { agent: Agent::Claude, key: key.clone(), folder: Some(folder.clone()) }]);

    // As a start of the app finds the profile: first without the file, then with it.
    // The host's own first read, begun as it started, writes the file too: it ends before the file is touched here.
    loaded(&host).await;
    let _ = std::fs::remove_file(host.data_dir.join(FILE_NAME));
    let trust =
        Trust { earlier, loaded: OnceCell::new(), allowed: Mutex::default(), waiting: Mutex::default(), left_out: Mutex::default() };
    let found = repo_config::scan(Agent::Claude, &folder, &Own::default());
    read_first(&trust, &host.data_dir, true).1.unwrap();
    assert!(lock(&trust.allowed).holds(&key, &found));
    write(&folder, ".claude/settings.json", &HOOK.replace("setup", "other"));
    let changed = repo_config::scan(Agent::Claude, &folder, &Own::default());
    assert_eq!(read_first(&trust, &host.data_dir, true).0, None, "only once");
    assert!(lock(&trust.allowed).holds(&key, &found) && !lock(&trust.allowed).holds(&key, &changed));
    // A damaged file allows nothing, and does not start the moving over again.
    std::fs::write(host.data_dir.join(FILE_NAME), "{").unwrap();
    assert_eq!(read_first(&trust, &host.data_dir, true).0, None);
    assert!(!lock(&trust.allowed).holds(&key, &changed) && !lock(&trust.allowed).holds(&key, &found));
});

/// An SSH workspace `app` on `host`, and the run's question about `found` there.
fn remote_ask(host: &str, agent: Agent, found: Found, attended: bool) -> RepoAsk {
    let reference = mighty_core::model::SshWorkspaceRef { machine: "m".into(), dir: "/srv/app".into(), host: host.into() };
    let workspace = Workspace { id: Some("w-ssh".into()), ssh: Some(reference), ..Workspace::default() };
    RepoAsk { agent, host: Some(host.into()), session_id: "p".into(), workspace, found, attended }
}

host_test!(a_yes_belongs_to_the_machine_the_folder_and_the_agent, |world| {
    let (folder, workspace) = repository(&world);
    let host = world.host.clone();
    let found = repo_config::scan(Agent::Claude, &folder, &Own::default());
    let run = tokio::spawn({
        let (host, ask) = (host.clone(), remote_ask("devbox", Agent::Claude, found.clone(), true));
        async move { decide(&host, ask).await }
    });
    let card = shown(&world).await;
    assert_eq!((card.provider, card.agent.as_str(), card.host.as_deref()), ("claude", "Claude Code", Some("devbox")));
    answers(&world, &card, true).await;
    assert!(run.await.unwrap());
    assert!(decide(&host, remote_ask("devbox", Agent::Claude, found.clone(), false)).await);
    assert!(!decide(&host, remote_ask("other", Agent::Claude, found.clone(), false)).await, "another machine's");
    assert!(!decide(&host, ask(&folder, &workspace, false)).await, "nor this computer's");
    assert!(!decide(&host, remote_ask("devbox", Agent::Opencode, found, false)).await, "nor another agent's");

    write(&folder, "opencode.json", r#"{"mcp":{"files":{"type":"local","command":["./files.sh"]}}}"#);
    let found = repo_config::scan(Agent::Opencode, &folder, &Own::default());
    let run = tokio::spawn({
        let (host, ask) = (host.clone(), RepoAsk { agent: Agent::Opencode, found, ..ask(&folder, &workspace, true) });
        async move { decide(&host, ask).await }
    });
    let card = shown(&world).await;
    assert_eq!((card.provider, card.host.as_deref(), card.changed), ("opencode", None, false));
    assert!(card.sources.iter().any(|s| s.path == "opencode.json"), "{card:?}");
    answers(&world, &card, false).await;
    assert!(!run.await.unwrap());
});

host_test!(a_machines_folder_used_before_is_allowed_as_first_read, |world| {
    let (folder, _) = repository(&world);
    let host = world.host.clone();
    let trust = loaded(&host).await;
    let found = repo_config::scan(Agent::Claude, &folder, &Own::default());
    let empty = || Found { sources: vec![], ..found.clone() };
    let question = |agent, found: &Found| remote_ask("devbox", agent, found.clone(), false);
    let used_before = |agent, until: u64| {
        let key = folder_key(agent, Some("devbox"), &question(agent, &found).workspace);
        let mut allowed = lock(&trust.allowed);
        allowed.approved.clear();
        allowed.carry = [key].into();
        allowed.carry_until = until;
    };
    // The first look counts, once.
    used_before(Agent::Claude, now() + 60);
    assert!(decide(&host, question(Agent::Claude, &found)).await);
    assert!(load(&host.data_dir).carry.is_empty(), "kept as used up");
    write(&folder, ".claude/settings.json", &HOOK.replace("setup", "other"));
    let changed = repo_config::scan(Agent::Claude, &folder, &Own::default());
    assert!(!decide(&host, question(Agent::Claude, &changed)).await);
    // One that found nothing uses it up too, and so does time.
    used_before(Agent::Claude, now() + 60);
    decide(&host, question(Agent::Claude, &empty())).await;
    assert!(!decide(&host, question(Agent::Claude, &found)).await);
    used_before(Agent::Claude, now());
    assert!(!decide(&host, question(Agent::Claude, &found)).await);
    // Codex left an untrusted folder's out before, so there is nothing to keep going.
    used_before(Agent::Codex, now() + 60);
    assert!(!decide(&host, question(Agent::Codex, &found)).await);
    used_before(Agent::Codex, now() + 60);
    assert!(decide(&host, question(Agent::Codex, &Found { trusted: true, ..found.clone() })).await);
});

host_test!(a_file_of_the_version_before_is_moved_on_once, |world| {
    let (folder, workspace) = repository(&world);
    let host = world.host.clone();
    write(&folder, "opencode.json", r#"{"mcp":{"files":{"type":"local","command":["./files.sh"]}}}"#);
    write(&folder, ".codex/config.toml", "[mcp_servers.files]\ncommand = \"./files.sh\"\n");
    let earlier = |agent| Earlier { agent, key: folder_key(agent, None, &workspace), folder: Some(folder.clone()) };
    let remote = Earlier { agent: Agent::Claude, key: "ssh:devbox:/srv/app".into(), folder: None };
    let trust = Trust {
        earlier: vec![earlier(Agent::Claude), earlier(Agent::Codex), earlier(Agent::Opencode), remote],
        loaded: OnceCell::new(),
        allowed: Mutex::default(),
        waiting: Mutex::default(),
        left_out: Mutex::default(),
    };
    // After the host's own first read, which writes the file too.
    loaded(&host).await;
    std::fs::write(host.data_dir.join(FILE_NAME), r#"{"version":1,"approved":{"/kept":["h"]}}"#).unwrap();
    let (count, saved) = read_first(&trust, &host.data_dir, true);
    saved.unwrap();
    assert_eq!(count, Some(2), "opencode's folder and the machine's");
    let holds = |agent| {
        let found = repo_config::scan(agent, &folder, &Own::default());
        assert!(!found.is_empty());
        lock(&trust.allowed).holds(&folder_key(agent, None, &workspace), &found)
    };
    assert!(!holds(Agent::Claude), "version 1 asked about it already");
    assert!(!holds(Agent::Codex), "Codex itself did not trust it");
    assert!(holds(Agent::Opencode));
    let kept = load(&host.data_dir);
    assert!(kept.version == VERSION && kept.approved.contains_key("/kept") && kept.carry.contains("ssh:devbox:/srv/app"));
    assert_eq!(read_first(&trust, &host.data_dir, true).0, None, "only once");
});

// MC-604: every folder used before is moved over by what the file's version asked about already.
host_test!(antigravitys_earlier_folders_are_moved_over_from_every_version, |world| {
    let (folder, workspace) = repository(&world);
    let host = world.host.clone();
    write(&folder, "opencode.json", r#"{"mcp":{"files":{"type":"local","command":["./files.sh"]}}}"#);
    write(&folder, ".agents/mcp_config.json", r#"{"mcpServers":{"files":{"command":"./files.sh"}}}"#);
    let agents = [Agent::Claude, Agent::Opencode, Agent::Antigravity];
    let here = |agent| Earlier { agent, key: folder_key(agent, None, &workspace), folder: Some(folder.clone()) };
    let there = |agent| Earlier { agent, key: of_agent(agent, "ssh:devbox:/srv/app".into()), folder: None };
    let file = host.data_dir.join(FILE_NAME);
    let claude_there = "ssh:devbox:/srv/other";
    // After the host's own first read, which writes the file too.
    loaded(&host).await;
    for (version, moved) in [(None, vec![true, true, true]), (Some(1), vec![false, true, true]), (Some(2), vec![false, false, true])] {
        let trust = Trust {
            earlier: agents.into_iter().flat_map(|agent| [here(agent), there(agent)]).collect(),
            loaded: OnceCell::new(),
            allowed: Mutex::default(),
            waiting: Mutex::default(),
            left_out: Mutex::default(),
        };
        let _ = std::fs::remove_file(&file);
        if let Some(version) = version {
            let carry = if version == 2 { vec![claude_there] } else { vec![] };
            let kept = json!({"version": version, "approved": {"/kept": ["h"]}, "carry": carry, "carry_until": 7});
            std::fs::write(&file, kept.to_string()).unwrap();
        }
        assert!(read_first(&trust, &host.data_dir, true).0.is_some());
        let kept = load(&host.data_dir);
        for (agent, moved) in agents.into_iter().zip(moved) {
            let found = repo_config::scan(agent, &folder, &Own::default());
            assert!(!found.is_empty());
            assert_eq!(kept.holds(&folder_key(agent, None, &workspace), &found), moved, "{version:?} {agent:?}");
            let carried = version != Some(2) || agent == Agent::Antigravity;
            assert_eq!(kept.carry.contains(&there(agent).key), carried, "{version:?} {agent:?}");
        }
        assert_eq!((kept.version, kept.approved.contains_key("/kept")), (3, version.is_some()));
        let days = |until: u64| until.saturating_sub(now()).div_ceil(24 * 60 * 60);
        assert_eq!(days(kept.antigravity_until), CARRY_DAYS);
        // Version 2's own machines keep the time they had.
        assert_eq!((kept.carry_until == 7, kept.carry.contains(claude_there)), (version == Some(2), version == Some(2)));
        assert_eq!(read_first(&trust, &host.data_dir, true).0, None, "only once");
    }
    // A newer version's file moves nothing.
    std::fs::write(&file, r#"{"version":4,"approved":{}}"#).unwrap();
    let trust = Trust {
        earlier: vec![here(Agent::Antigravity)],
        loaded: OnceCell::new(),
        allowed: Mutex::default(),
        waiting: Mutex::default(),
        left_out: Mutex::default(),
    };
    assert_eq!(read_first(&trust, &host.data_dir, true).0, None);
    assert!(lock(&trust.allowed).approved.is_empty());
});

host_test!(antigravity_is_asked_about_again_after_a_no_and_starts_after_a_yes, |world| {
    let folder = world.root.join("repo");
    write(&folder, ".agents/mcp_config.json", r#"{"mcpServers":{"files":{"command":"./files.sh"}}}"#);
    let workspace = world.workspace(&folder);
    world.add_pane(mighty_core::model::RunSession { provider: Some("gemini".into()), ..world.pane(&workspace, "p") });
    crate::panes::ensure(&mut world.host.view(), Some("p")).unwrap();
    let host = world.host.clone();
    // Started for nobody in a test: an attempt is seen.
    let agy = world.root.join("agy");
    let command = mighty_run::model::CliCommand::new(agy.to_string_lossy(), vec![], Some("1.6.7"));
    host.runs().unwrap().catalog.set_override("gemini", Some(command));
    let send = |source: RequestSourceKind| {
        let mut request = mighty_run::StartRunRequest::new("p", workspace.id(), "claude", "hello").with_provider("gemini");
        request.source = Some(source.into());
        let service = host.engine().unwrap().service.clone();
        async move { service.start(request).await.unwrap() }
    };
    let ended = || !host.engine().unwrap().service.is_session_running("p");
    let said = |key: &str| {
        host.view().sync();
        let words = host.locale.get_with(key, &[("count", "1"), ("agent", "Antigravity")]);
        host.view().snapshot.session("p").unwrap().logs().iter().filter(|entry| entry.text() == words).count()
    };
    for times in 1..=2 {
        send(RequestSourceKind::Desktop).await;
        let card = shown(&world).await;
        assert!(!card.can_leave_out && card.can_allow && card.provider == "gemini", "{card:?}");
        answers(&world, &card, false).await;
        until("the end of the run that was not wanted", ended).await;
        until("its line", || said("run.notice.repoConfigDeclined") == times).await;
        assert!(host.view().snapshot.session("p").unwrap().status() != "error");
    }
    // A phone's request asks nobody, and its answer says why.
    send(RequestSourceKind::Phone).await;
    until("the end of the phone's", ended).await;
    until("its reason", || said("run.error.repoConfigNotAllowed") == 1).await;
    let why = host.locale.get_with("run.error.repoConfigNotAllowed", &[("count", "1"), ("agent", "Antigravity")]);
    assert_eq!(crate::bot::answer(&host, "p").await["answer"], json!(why));
    // An app's own one-off run, and a bot's dry run, neither.
    let path = folder.to_str().unwrap();
    let limit = Duration::from_secs(5);
    let asked = crate::advisor::ask_within(&host, "gemini", None, "hello", path, limit).await;
    assert_eq!(asked.err(), Some(why.clone()));
    let dry = crate::bot_dry_run::run_dry_run(&host, None, "gemini", None, "hello", &folder).await;
    assert_eq!(dry.err(), Some(why));
    assert_eq!(world.refused_starts(&agy), [], "never started");

    send(RequestSourceKind::Desktop).await;
    let card = shown(&world).await;
    answers(&world, &card, true).await;
    until("the allowed run's end", ended).await;
    assert_eq!(world.refused_starts(&agy).len(), 1, "started once");
    assert!(input(&host, "p").is_none());
});
