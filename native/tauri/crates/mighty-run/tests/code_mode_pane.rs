//! MC-204: 실험실's "에이전트 창의 새 세션을 코드 모드로 시작 (실험)". A new Claude session the person starts in an agent pane on this
//! computer starts in Claude Code's Code Mode once they switched it on (off by default), and the pane says so once. Every other run
//! keeps the `0` it had: a pane while the switch is off, a run that continues a session without Code Mode, a loop's or a bot's, a
//! scheduled one, a delegated child's, an SSH workspace's, and every run while the CLI the app found is too old.

mod common;

use mighty_core::model::{ContinuationLink, PaneBot, RemoteWorkspaceReference, RunSession, Workspace};
use mighty_run::code_mode::starts_pane_session;
use mighty_run::model::StartRunRequest;

fn new_session() -> StartRunRequest {
    StartRunRequest::new("pane", "w", "claude", "hello")
}

fn pane() -> RunSession {
    RunSession { id: Some("pane".into()), kind: Some("claude".into()), provider: Some("claude".into()), ..RunSession::default() }
}

/// The pane's line, in every language: experimental, and nothing a person cannot do in a pane.
#[test]
fn the_started_words_are_in_every_language() {
    let mut seen = std::collections::BTreeSet::new();
    for (language, experimental) in [("ko", "(실험)"), ("en", "(experimental)"), ("zh", "（实验性）"), ("ja", "（実験的）")] {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../locales").join(format!("{language}.json"));
        let words = common::json(&std::fs::read_to_string(&file).unwrap());
        let text = words["run.notice.codeModeStarted"].as_str().unwrap_or_else(|| panic!("{language} has no words")).to_string();
        assert!(text.contains("Claude Code") && text.contains(experimental), "{language}: {text}");
        assert!(!text.contains("--settings") && !text.contains(mighty_run::code_mode::ENV), "{language}: {text}");
        assert_ne!(text, words["run.notice.codeModeContinued"].as_str().unwrap(), "{language}: not the continued run's line");
        assert!(seen.insert(text), "{language} has words of its own");
    }
}

/// Which runs the switch is for, by the marks the run and its pane carry.
#[test]
fn only_a_new_claude_session_the_person_starts_in_a_pane_here_is_the_switchs() {
    let local = Workspace { path: Some("/work/sample".into()), ..Workspace::default() };
    assert!(starts_pane_session(&new_session(), &pane(), &local, false));

    let runs: [(&str, StartRunRequest); 6] = [
        ("a run that continues a session (its record decides)", StartRunRequest { resume_id: Some("s1".into()), ..new_session() }),
        ("a forked pane's first run", StartRunRequest { resume_id: Some("s1".into()), fork_session: true, ..new_session() }),
        ("a scheduled or triggered run", StartRunRequest { unattended: true, ..new_session() }),
        ("a run taken back from the daemon", StartRunRequest { adopted: true, ..new_session() }),
        ("another CLI's", new_session().with_provider("codex")),
        ("a shell pane's command", StartRunRequest::new("pane", "w", "shell", "ls")),
    ];
    for (what, request) in runs {
        assert!(!starts_pane_session(&request, &pane(), &local, false), "{what}");
    }

    let panes: [(&str, RunSession); 4] = [
        ("a bot's (a loop's pane is one too)", RunSession { bot: Some(PaneBot::default()), ..pane() }),
        ("a delegated child's", RunSession { parent_session_id: Some("parent".into()), ..pane() }),
        ("a compare run's child", RunSession { compare_member: Some(Default::default()), ..pane() }),
        ("a terminal pane", RunSession { kind: Some("shell".into()), ..pane() }),
    ];
    for (what, pane) in panes {
        assert!(!starts_pane_session(&new_session(), &pane, &local, false), "{what}");
    }

    let ssh = Workspace { ssh: Some(Default::default()), ..local.clone() };
    assert!(!starts_pane_session(&new_session(), &pane(), &ssh, false), "an SSH workspace's");
    let reference = RemoteWorkspaceReference {
        connection_id: Some("c".into()),
        workspace_id: Some("w".into()),
        host_name: None,
        version: 2,
        mirror: false,
    };
    let remote = Workspace { remote: Some(reference), ..local.clone() };
    assert!(!starts_pane_session(&new_session(), &pane(), &remote, false), "a remote computer's workspace");
    assert!(!starts_pane_session(&new_session(), &pane(), &local, true), "the run the app sends itself after a usage limit");
    let continued = RunSession { continued_from: Some(ContinuationLink::default()), ..pane() };
    assert!(starts_pane_session(&new_session(), &continued, &local, false), "the continuation pane's later new sessions are the person's");
}

/// Over real children: a stand-in CLI (a `/bin/sh` script) writes down, in the folder it runs in, the variable and the arguments it
/// was started with, answers with the session it was given (the folder's `session` file, or the one it continues), and records that
/// session as Claude Code does when Code Mode was on. The person's shell has `1`.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_new_pane_session_starts_in_code_mode_once_the_person_switched_it_on() {
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use mighty_core::model::AppSnapshot;
    use mighty_run::code_mode::ENV;
    use mighty_run::model::CliCommand;
    use mighty_run::providers::{Finder, ProviderCatalog};
    use mighty_run::service::{RunService, RunServiceOptions};

    common::korean();
    let directory = common::temp("code-mode-pane");
    let home = directory.join("home");
    let records = home.join(".claude").join("projects").join("-work");
    std::fs::create_dir_all(&records).unwrap();
    let cli = directory.join("cli");
    std::fs::write(
        &cli,
        format!(
            "#!/bin/sh\nsession=$(cat session)\nprevious=\nfor a in \"$@\"; do [ \"$previous\" = --resume ] && session=$a; previous=$a; done\n\
             printf '%s\\n' \"$@\" > args\nprintf '%s' \"${{{ENV}-unset}}\" > code-mode\n\
             [ \"${{{ENV}-}}\" = 1 ] && printf '%s\\n' \"{{\\\"type\\\":\\\"repl-mode\\\",\\\"replMode\\\":true,\\\"sessionId\\\":\\\"$session\\\"}}\" > '{records}/'\"$session.jsonl\"\n\
             cat > /dev/null\n\
             printf '%s\\n' \"{{\\\"type\\\":\\\"result\\\",\\\"subtype\\\":\\\"success\\\",\\\"is_error\\\":false,\\\"result\\\":\\\"ok\\\",\\\"session_id\\\":\\\"$session\\\"}}\"\n",
            records = records.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();

    let mut values: BTreeMap<String, String> = std::env::vars().collect();
    values.insert(ENV.into(), "1".into());
    values.insert("HOME".into(), home.to_string_lossy().into_owned());
    values.remove("CLAUDE_CONFIG_DIR");
    let catalog_for = |command: &Path, version: Option<&str>| {
        let found = CliCommand::new(command.to_string_lossy().into_owned(), vec![], version);
        let finder: Finder = Arc::new(move |_provider: String| {
            let found = found.clone();
            Box::pin(async move { Some(found) })
        });
        let environment = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(values.clone()));
        Arc::new(ProviderCatalog::new(common::processes(), environment, Some(finder)))
    };
    let catalog = catalog_for(&cli, Some("2.1.334 (Claude Code)"));
    catalog.find("claude").await;
    let options = || RunServiceOptions {
        plugin_directory: common::plugin(&directory),
        permission_card: false,
        remote: None,
        configure: None,
        admitting: None,
        binding: None,
        delegation: None,
    };
    let (service, _events) = RunService::new(AppSnapshot::default(), catalog, options());

    // One workspace and one folder each, so each pane's run writes in a folder of its own; a delegated child works in its own.
    let folder = |name: &str, session: &str| -> PathBuf {
        let folder = directory.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("session"), session).unwrap();
        folder
    };
    let names = ["chosen", "off", "plain", "scheduled", "bot", "child"];
    let sessions = [
        "a0000000-0000-4000-8000-000000000001",
        "a0000000-0000-4000-8000-000000000002",
        "a0000000-0000-4000-8000-000000000003",
        "a0000000-0000-4000-8000-000000000004",
        "a0000000-0000-4000-8000-000000000005",
        "a0000000-0000-4000-8000-000000000006",
    ];
    let mut workspaces = vec![];
    let mut panes = vec![];
    for (name, session) in names.iter().zip(sessions) {
        let folder = folder(name, session);
        let workspace = Workspace { path: Some(folder.to_string_lossy().into_owned()), ..Workspace::default() };
        let mut pane = RunSession { id: Some((*name).into()), workspace_id: workspace.id.clone(), ..pane() };
        match *name {
            "bot" => pane.bot = Some(PaneBot { handle: "helper".into(), ..PaneBot::default() }),
            "child" => {
                let worktree = folder.join("worktree");
                std::fs::create_dir_all(&worktree).unwrap();
                std::fs::write(worktree.join("session"), session).unwrap();
                pane.parent_session_id = Some("chosen".into());
                pane.working_folder = Some(worktree.to_string_lossy().into_owned());
            }
            _ => {}
        }
        workspaces.push(workspace);
        panes.push(Arc::new(pane));
    }
    let snapshot = AppSnapshot { workspaces: Some(workspaces.clone()), sessions: Some(panes.clone()), ..AppSnapshot::default() };
    service.update(|_| snapshot.clone()).unwrap();
    assert!(!service.snapshot().pane_code_mode_on(), "off until the person turns it on");

    let place = |name: &str| -> PathBuf {
        let at = names.iter().position(|n| *n == name).unwrap();
        let folder = PathBuf::from(workspaces[at].path.clone().unwrap());
        if name == "child" { folder.join("worktree") } else { folder }
    };
    let read = |name: &str, file: &str| std::fs::read_to_string(place(name).join(file)).unwrap_or_default();
    let settings_env = |name: &str| -> Option<String> {
        let arguments = read(name, "args");
        let arguments: Vec<&str> = arguments.lines().collect();
        let at = arguments.iter().position(|a| *a == "--settings")?;
        common::json(arguments[at + 1])["env"][ENV].as_str().map(str::to_string)
    };
    let started = mighty_run::strings::get("run.notice.codeModeStarted");
    let continued = mighty_run::strings::get("run.notice.codeModeContinued");
    assert!(started.starts_with("이 세션은 Claude Code의 코드 모드(실험)로 시작했습니다"), "{started}");
    let told = |service: &RunService, name: &str, words: &str| {
        let pane = service.snapshot().session(name).unwrap().as_ref().clone();
        pane.logs().iter().filter(|entry| entry.kind() == "system" && entry.text() == words).count()
    };
    let ask = |name: &str, resume: Option<&str>| {
        let at = names.iter().position(|n| *n == name).unwrap();
        StartRunRequest {
            resume_id: resume.map(str::to_string),
            ..StartRunRequest::new(name, workspaces[at].id.as_deref().unwrap(), "claude", "hello")
        }
    };

    // The switch off (the default): a new session keeps Code Mode off.
    run_once(&service, place("off"), "off".into(), ask("off", None)).await;
    assert_eq!(read("off", "code-mode"), "0", "the person's own 1 does not reach an app run");
    assert_eq!(settings_env("off"), None);
    assert_eq!(told(&service, "off", &started), 0);

    service.update(|s| AppSnapshot { pane_code_mode: Some(true), ..s.clone() }).unwrap();

    // The switch on: the new session starts in Code Mode, through `--settings` (all a `--print` run reads) and the environment.
    run_once(&service, place("chosen"), "chosen".into(), ask("chosen", None)).await;
    assert_eq!(read("chosen", "code-mode"), "1");
    assert_eq!(settings_env("chosen").as_deref(), Some("1"));
    assert_eq!(told(&service, "chosen", &started), 1, "the pane is told as the session starts");
    let session = service.snapshot().session("chosen").unwrap().resume_id.clone();
    assert_eq!(session.as_deref(), Some(sessions[0]), "the pane keeps the session the run started");

    // The pane's next run continues that session in Code Mode (its record says so, MC-196), without telling it again.
    run_once(&service, place("chosen"), "chosen".into(), ask("chosen", session.as_deref())).await;
    assert_eq!(read("chosen", "code-mode"), "1");
    assert_eq!(settings_env("chosen").as_deref(), Some("1"));
    assert_eq!((told(&service, "chosen", &started), told(&service, "chosen", &continued)), (1, 0), "told once for the session");

    // Another Code Mode session the pane then continues is told of as any continued one: the pane was told of its own session only.
    let other = "c0000000-0000-4000-8000-000000000001";
    let line = format!("{{\"type\":\"repl-mode\",\"replMode\":true,\"sessionId\":\"{other}\"}}\n");
    std::fs::write(records.join(format!("{other}.jsonl")), line).unwrap();
    run_once(&service, place("chosen"), "chosen".into(), ask("chosen", Some(other))).await;
    assert_eq!(read("chosen", "code-mode"), "1");
    assert_eq!((told(&service, "chosen", &started), told(&service, "chosen", &continued)), (1, 1), "the other session's own notice");

    // The pane closed, and one with its id opened again: what the closed pane was told went with it.
    service
        .update(|s| AppSnapshot { sessions: Some(s.sessions().iter().filter(|p| p.id() != "chosen").cloned().collect()), ..s.clone() })
        .unwrap();
    service
        .update(|s| AppSnapshot { sessions: Some(s.sessions().iter().cloned().chain([panes[0].clone()]).collect()), ..s.clone() })
        .unwrap();
    run_once(&service, place("chosen"), "chosen".into(), ask("chosen", session.as_deref())).await;
    assert_eq!(read("chosen", "code-mode"), "1");
    assert_eq!(told(&service, "chosen", &continued), 1, "the new pane is told its session goes on in Code Mode");

    // A pane that continues a session that ran without Code Mode keeps it off: the switch is for new sessions alone.
    run_once(&service, place("plain"), "plain".into(), ask("plain", Some("b0000000-0000-4000-8000-000000000003"))).await;
    assert_eq!(read("plain", "code-mode"), "0");
    assert_eq!(settings_env("plain"), None);

    // A scheduled run, a bot's (a loop's pane is a bot's) and a delegated child's keep it off.
    run_once(&service, place("scheduled"), "scheduled".into(), StartRunRequest { unattended: true, ..ask("scheduled", None) }).await;
    run_once(&service, place("bot"), "bot".into(), ask("bot", None)).await;
    run_once(&service, place("child"), "child".into(), ask("child", None)).await;
    for name in ["scheduled", "bot", "child"] {
        assert_eq!(read(name, "code-mode"), "0", "{name}");
        assert_eq!(settings_env(name), None, "{name}");
        assert_eq!(told(&service, name, &started), 0, "{name}");
    }
    service.dispose().await;

    let on = AppSnapshot { pane_code_mode: Some(true), ..snapshot.clone() };

    // A CLI the app found too old: the switch stays on, the run keeps Code Mode off.
    let old = catalog_for(&cli, Some("2.1.300 (Claude Code)"));
    old.find("claude").await;
    let (service, _events) = RunService::new(on.clone(), old, options());
    run_once(&service, place("off"), "off".into(), ask("off", None)).await;
    assert_eq!(read("off", "code-mode"), "0");
    assert_eq!(settings_env("off"), None);
    assert_eq!(told(&service, "off", &started), 0);
    service.dispose().await;

    // A CLI whose version the app had not read yet as the run was accepted: the run has Code Mode on (a CLI without it ignores it),
    // but once it turns out too old the pane is not told that its session goes on only in Code Mode.
    let (service, _events) = RunService::new(on.clone(), catalog_for(&cli, Some("2.1.300 (Claude Code)")), options());
    run_once(&service, place("off"), "off".into(), ask("off", None)).await;
    assert_eq!(read("off", "code-mode"), "1");
    assert_eq!(settings_env("off").as_deref(), Some("1"));
    assert_eq!(told(&service, "off", &started), 0);
    service.dispose().await;

    // A CLI that does not start: no session was made, and nothing is said of one.
    let (service, _events) = RunService::new(on.clone(), catalog_for(&directory.join("missing"), Some("2.1.334")), options());
    service.start(ask("off", None)).await.unwrap();
    let ended = || {
        !service.is_session_running("off")
            && service.snapshot().session("off").and_then(|s| s.status.clone()).is_some_and(|status| status != "running")
    };
    common::until(ended, 30_000, "the run that cannot start ends").await;
    assert_eq!(told(&service, "off", &started), 0);
    service.dispose().await;
    common::remove_when_free(&directory).await;
}

/// Starts `request` and waits for its end: the stand-in wrote down its variable in `folder` and the pane no longer runs.
#[cfg(unix)]
async fn run_once(service: &mighty_run::service::RunService, folder: std::path::PathBuf, name: String, request: StartRunRequest) {
    let _ = std::fs::remove_file(folder.join("code-mode"));
    service.start(request).await.unwrap();
    let ended = || {
        folder.join("code-mode").exists()
            && !service.is_session_running(&name)
            && service.snapshot().session(&name).and_then(|s| s.status.clone()).as_deref() != Some("running")
    };
    let started = std::time::Instant::now();
    while !ended() {
        // What the pane said, when the run does not end as it should.
        let said = || service.snapshot().session(&name).map(|pane| pane.logs().iter().map(|e| e.text().to_string()).collect::<Vec<_>>());
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "{name}'s run ends: {:?}", said());
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}
