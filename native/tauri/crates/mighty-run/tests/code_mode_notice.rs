//! MC-214: a pane whose run continues a session in Claude Code's Code Mode says so, once for the session.
//!
//! The app turns Code Mode on for that run alone (MC-196), and nothing else in the pane tells: the stream of a Code Mode run has no
//! `REPL` call, so its cards read as any run's. The record is Claude Code 2.1.334's own, cut down (`claude-code-mode-record.jsonl`).

mod common;

/// The session of `claude-code-mode-record.jsonl`.
#[cfg(unix)]
const CODE_MODE_SESSION: &str = "bbd103dc-ad9a-4eeb-9986-e5116246a307";
#[cfg(unix)]
const PLAIN_SESSION: &str = "0817e5e9-3c0b-4a51-9d0e-6f7a1b2c3d4e";

#[test]
fn the_words_are_in_every_language() {
    let mut seen = std::collections::BTreeSet::new();
    for (language, experimental) in [("ko", "(실험)"), ("en", "(experimental)"), ("zh", "（实验性）"), ("ja", "（実験的）")] {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../locales").join(format!("{language}.json"));
        let words = common::json(&std::fs::read_to_string(&file).unwrap());
        let text = words["run.notice.codeModeContinued"].as_str().unwrap_or_else(|| panic!("{language} has no words")).to_string();
        assert!(text.contains("Claude Code") && text.contains(experimental), "{language}: {text}");
        // What a person cannot do in a pane is not asked of them.
        assert!(!text.contains("--settings") && !text.contains(mighty_run::code_mode::ENV), "{language}: {text}");
        assert!(seen.insert(text), "{language} has words of its own");
    }
}

/// Over real children: a stand-in CLI (a `/bin/sh` script) answers each run. The pane that continues the Code Mode session is told
/// on its first run and not on its next; another pane that continues the same session is told once too; a pane that continues
/// another session, and one that continues none, are told nothing. The app opened again tells once more.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_pane_is_told_once_that_its_session_goes_on_in_code_mode() {
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::{Arc, Mutex};

    use mighty_core::model::Workspace;
    use mighty_run::manager::ResolveWorkspace;
    use mighty_run::model::{CliCommand, RunEvent, StartRunRequest};
    use mighty_run::providers::{Finder, ProviderCatalog};
    use mighty_run::{RunManager, RunManagerOptions};

    common::korean();
    let directory = common::temp("code-mode-notice");
    let home = directory.join("home");
    let projects = home.join(".claude").join("projects");
    for (folder, session, record) in [
        ("-work-sample", CODE_MODE_SESSION, common::fixture("claude-code-mode-record.jsonl")),
        ("-work-elsewhere", PLAIN_SESSION, "{\"type\":\"permission-mode\",\"permissionMode\":\"default\"}\n".to_string()),
    ] {
        std::fs::create_dir_all(projects.join(folder)).unwrap();
        std::fs::write(projects.join(folder).join(format!("{session}.jsonl")), record).unwrap();
    }
    let cli = directory.join("cli");
    let answer = r#"{"type":"result","subtype":"success","is_error":false,"result":"ok"}"#;
    std::fs::write(&cli, format!("#!/bin/sh\ncat > /dev/null\nprintf '%s\\n' '{answer}'\n")).unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();

    let mut values: BTreeMap<String, String> = std::env::vars().collect();
    values.insert("HOME".into(), home.to_string_lossy().into_owned());
    values.remove("CLAUDE_CONFIG_DIR");
    let workspace = Workspace { path: Some(directory.to_string_lossy().into_owned()), ..Workspace::default() };
    let id = workspace.id.clone().unwrap();
    let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    // A manager as the app has one, over the same folder and the same events.
    let opened = || {
        let command = cli.to_string_lossy().into_owned();
        let finder: Finder = Arc::new(move |_provider: String| {
            let found = CliCommand::new(command.clone(), vec![], Some("2.1.334"));
            Box::pin(async move { Some(found) })
        });
        let environment = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(values.clone()));
        let catalog = Arc::new(ProviderCatalog::new(common::processes(), environment, Some(finder)));
        let resolved = workspace.clone();
        let resolve: ResolveWorkspace = Arc::new(move |_| {
            let workspace = resolved.clone();
            Box::pin(async move { Ok(workspace) })
        });
        let list = events.clone();
        let emit = Arc::new(move |event: RunEvent| list.lock().unwrap().push(event));
        RunManager::new(catalog, RunManagerOptions::new(&common::plugin(&directory), resolve, emit))
    };

    let words = mighty_run::strings::get("run.notice.codeModeContinued");
    assert!(words.starts_with("이 세션은 Claude Code의 코드 모드(실험)로"), "{words}");
    // How often the pane was told, and how many of its runs ended.
    let told = |pane: &str| {
        let events = events.lock().unwrap();
        let entries = events.iter().filter(|event| event.session_id == pane).filter_map(|event| event.entry.as_ref());
        entries.filter(|entry| entry.kind() == "system" && entry.text() == words).count()
    };
    let ended = |pane: &str| {
        let events = events.lock().unwrap();
        let of_pane = events.iter().filter(|event| event.session_id == pane && event.kind == "status");
        of_pane.filter(|event| event.status.as_deref() == Some("completed")).count()
    };
    let request = |pane: &str, session: Option<&str>| StartRunRequest {
        resume_id: session.map(str::to_string),
        ..StartRunRequest::new(pane, &id, "claude", "go on")
    };

    let manager = opened();
    manager.start(request("one", Some(CODE_MODE_SESSION))).await.unwrap();
    common::until(|| ended("one") == 1, 20000, "the pane's first run ends").await;
    assert_eq!(told("one"), 1, "{:?}", events.lock().unwrap());
    // Told before the run's end, as the run starts.
    {
        let events = events.lock().unwrap();
        let at = |found: &dyn Fn(&RunEvent) -> bool| events.iter().position(found).unwrap();
        let notice = at(&|event| event.entry.as_ref().is_some_and(|entry| entry.text() == words));
        assert!(notice < at(&|event| event.status.as_deref() == Some("completed")));
    }

    manager.start(request("one", Some(CODE_MODE_SESSION))).await.unwrap();
    common::until(|| ended("one") == 2, 20000, "the pane's next run ends").await;
    assert_eq!(told("one"), 1, "not at every turn");

    manager.start(request("two", Some(CODE_MODE_SESSION))).await.unwrap();
    common::until(|| ended("two") == 1, 20000, "another pane's run ends").await;
    assert_eq!((told("two"), told("one")), (1, 1), "each pane is told of its own");

    manager.start(request("three", Some(PLAIN_SESSION))).await.unwrap();
    manager.start(request("four", None)).await.unwrap();
    common::until(|| ended("three") == 1 && ended("four") == 1, 20000, "the runs without Code Mode end").await;
    assert_eq!((told("three"), told("four")), (0, 0), "a run without Code Mode says nothing of it");
    manager.dispose().await;

    // The app opened again: the pane goes on with its session, and is told once more.
    let manager = opened();
    manager.start(request("one", Some(CODE_MODE_SESSION))).await.unwrap();
    common::until(|| ended("one") == 3, 20000, "the pane's run in the app opened again ends").await;
    assert_eq!(told("one"), 2);
    manager.dispose().await;
    common::remove_when_free(&directory).await;
}
