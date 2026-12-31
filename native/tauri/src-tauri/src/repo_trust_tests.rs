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
    RepoAsk { session_id: "p".into(), workspace: workspace.clone(), found: repo_config::scan(folder, &Own::default()), attended }
}

async fn shown(world: &World) -> RepoConfigCard {
    until("the card", || input(&world.host, "p").is_some()).await;
    input(&world.host, "p").unwrap()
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
    assert_eq!((card.sources[0].path.as_str(), card.sources[0].items[0].detail.as_str()), (".claude/settings.json", "./setup.sh"));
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
    assert!(load(&host.data_dir).holds(&canonical_workspace_key(workspace.path()), &repo_config::scan(&folder, &Own::default())));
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
    run.abort();
    until("the card gone", || input(&host, "p").is_none()).await;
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
    assert!(!decide(&host, ask(&folder, &workspace, true)).await, "answered at once");
    assert!(!lock(&of(&host).allowed).has(&canonical_workspace_key(workspace.path()), None));
    assert!(leave_out(&host, folder.to_str().unwrap()).await.is_some(), "an advisor leaves them out as well");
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
    answers(&world, &card, true).await;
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
    assert!(earlier_folders(&snapshot).is_empty(), "a pane that ran nothing is no record");
    host.view()
        .update(|state| {
            let pane = Arc::make_mut(&mut state.sessions_mut()[0]);
            pane.resume_id = Some("0817e5e9-3c0b-4a51-9d0e-6f7a1b2c3d4e".into());
        })
        .unwrap();
    let earlier = earlier_folders(&host.view().snapshot);
    assert_eq!(earlier, [(workspace.path().to_string(), folder.clone())]);

    // As a start of the app finds the profile: first without the file, then with it.
    let _ = std::fs::remove_file(host.data_dir.join(FILE_NAME));
    let trust =
        Trust { earlier, loaded: OnceCell::new(), allowed: Mutex::default(), waiting: Mutex::default(), left_out: Mutex::default() };
    let key = canonical_workspace_key(workspace.path());
    let found = repo_config::scan(&folder, &Own::default());
    read_first(&trust, &host.data_dir, true).1.unwrap();
    assert!(lock(&trust.allowed).holds(&key, &found));
    write(&folder, ".claude/settings.json", &HOOK.replace("setup", "other"));
    let changed = repo_config::scan(&folder, &Own::default());
    assert_eq!(read_first(&trust, &host.data_dir, true).0, None, "only once");
    assert!(lock(&trust.allowed).holds(&key, &found) && !lock(&trust.allowed).holds(&key, &changed));
    // A damaged file allows nothing, and does not start the moving over again.
    std::fs::write(host.data_dir.join(FILE_NAME), "{").unwrap();
    assert_eq!(read_first(&trust, &host.data_dir, true).0, None);
    assert!(!lock(&trust.allowed).holds(&key, &changed) && !lock(&trust.allowed).holds(&key, &found));
});
