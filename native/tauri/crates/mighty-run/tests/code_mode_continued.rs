//! MC-196: a session that ran in Claude Code's Code Mode is continued with Code Mode on, and no other run of the app's has it on.
//!
//! The two fixtures are Claude Code 2.1.334's own, cut down: `claude-code-mode-record.jsonl` is the record of an interactive Code Mode
//! session (`~/.claude/projects/<folder>/<session>.jsonl`), `claude-stream-code-mode.jsonl` is the stream of a `--print` run that had
//! Code Mode on through `--settings`' `env`.

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use mighty_core::model::{AgentActivity, RunSettings};
use mighty_run::code_mode::{self, Decision, ENV, Launch, Reason, Surface, TOOL};
use mighty_run::model::StartRunRequest;
use mighty_run::parser::{OutputParser, ParserHooks};
use serde_json::Value;

/// The session of `claude-code-mode-record.jsonl`.
const CODE_MODE_SESSION: &str = "bbd103dc-ad9a-4eeb-9986-e5116246a307";
const PLAIN_SESSION: &str = "0817e5e9-3c0b-4a51-9d0e-6f7a1b2c3d4e";

/// A record as Claude Code writes one for a session without Code Mode: no `repl-mode` line.
fn plain_record() -> String {
    [
        format!(r#"{{"type":"permission-mode","permissionMode":"default","sessionId":"{PLAIN_SESSION}"}}"#),
        format!(r#"{{"type":"user","sessionId":"{PLAIN_SESSION}","cwd":"/work/sample","message":{{"role":"user","content":"hello"}}}}"#),
        // The words alone are not the line: this is what a person said, not what Claude Code recorded about the session.
        format!(
            r#"{{"type":"user","sessionId":"{PLAIN_SESSION}","message":{{"role":"user","content":"what is \"repl-mode\" and replMode true?"}}}}"#
        ),
    ]
    .join("\n")
        + "\n"
}

/// Claude's folder under `home` with the two sessions' records, each in a project folder of its own.
fn claude_folder(home: &Path) -> std::path::PathBuf {
    let config = home.join(".claude");
    let (one, other) = (config.join("projects").join("-work-sample"), config.join("projects").join("-work-elsewhere"));
    std::fs::create_dir_all(&one).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(one.join(format!("{CODE_MODE_SESSION}.jsonl")), common::fixture("claude-code-mode-record.jsonl")).unwrap();
    std::fs::write(other.join(format!("{PLAIN_SESSION}.jsonl")), plain_record()).unwrap();
    config
}

#[test]
fn a_run_that_continues_a_code_mode_session_uses_code_mode() {
    assert_eq!(Launch::continued().decide(), Decision::Use);
    assert_eq!(Launch::continued().surface, Surface::Continued);
    // Whatever the person's shell says: the session is continued in Code Mode or not at all.
    let mut environment = BTreeMap::from([(ENV.to_string(), "0".to_string())]);
    assert_eq!(Launch::continued().apply(&mut environment), Decision::Use);
    assert_eq!(environment.get(ENV).map(String::as_str), Some("1"));
    // Every other run of the app's stays as it was.
    assert_eq!(Launch::headless().decide(), Decision::Skip(Reason::Headless));
}

#[test]
fn the_record_says_whether_a_session_ran_in_code_mode() {
    let directory = common::temp("code-mode-record");
    let config = claude_folder(&directory);

    let recorded = code_mode::records(&config, CODE_MODE_SESSION);
    assert_eq!(recorded.len(), 1, "found without naming the folder it was made in: {recorded:?}");
    assert!(code_mode::ran_in_code_mode(&recorded[0]));
    let plain = code_mode::records(&config, PLAIN_SESSION);
    assert_eq!(plain.len(), 1);
    assert!(!code_mode::ran_in_code_mode(&plain[0]), "a person's words about it are not Claude Code's line");

    // The real record names the tool and the calls the code made: what the app reads is the line Claude Code wrote for the session.
    let record = common::fixture("claude-code-mode-record.jsonl");
    let lines: Vec<Value> = record.lines().map(common::json).collect();
    assert_eq!(lines[1], common::json(&format!(r#"{{"type":"repl-mode","replMode":true,"sessionId":"{CODE_MODE_SESSION}"}}"#)));
    let calls: Vec<(&str, &str, bool)> = lines
        .iter()
        .filter(|line| line["type"] == "assistant")
        .flat_map(|line| line["message"]["content"].as_array().unwrap().iter().map(move |part| (line, part)))
        .filter(|(_, part)| part["type"] == "tool_use")
        .map(|(line, part)| (part["name"].as_str().unwrap(), part["id"].as_str().unwrap(), line["isVirtual"] == true))
        .collect();
    assert_eq!(calls[0].0, TOOL, "Claude's code goes through one tool");
    assert!(!calls[0].2 && calls[0].1.starts_with("toolu_"));
    assert!(calls.len() > 1 && calls[1..].iter().all(|(name, id, inner)| *name != TOOL && id.starts_with("repl_") && *inner), "{calls:?}");

    // No session, an id that is no session's, a record that is gone.
    assert!(code_mode::records(&config, "11111111-2222-3333-4444-555555555555").is_empty());
    assert!(code_mode::records(&config, "../-work-sample/x").is_empty(), "an id never names another file");
    assert!(!code_mode::ran_in_code_mode(&directory.join("missing.jsonl")));
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_long_record_is_read_from_its_two_ends_and_the_last_line_stands() {
    let directory = common::temp("code-mode-long");
    let line = |on: bool| format!(r#"{{"type":"repl-mode","replMode":{on},"sessionId":"{CODE_MODE_SESSION}"}}"#);
    let other = format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{}"}}]}}}}"#, "x".repeat(4000));
    let filler = |megabytes: usize| vec![other.as_str(); megabytes * 1024 * 1024 / other.len() + 1].join("\n");
    let write = |name: &str, parts: &[&str]| {
        let path = directory.join(name);
        std::fs::write(&path, parts.join("\n") + "\n").unwrap();
        path
    };
    let (on, off, long) = (line(true), line(false), filler(3));

    assert!(code_mode::ran_in_code_mode(&write("head.jsonl", &[&on, &long])), "the session's first lines");
    assert!(code_mode::ran_in_code_mode(&write("tail.jsonl", &[&long, &on, &other])), "written again as the session goes on");
    assert!(!code_mode::ran_in_code_mode(&write("none.jsonl", &[&long])));
    assert!(!code_mode::ran_in_code_mode(&write("off.jsonl", &[&on, &long, &off])), "the last one read stands");
    assert!(code_mode::ran_in_code_mode(&write("on-again.jsonl", &[&off, &on])));
    // A line the end's edge cut, and a record with no line break at its end.
    assert!(!code_mode::ran_in_code_mode(&write("cut.jsonl", &[&on[..on.len() - 9]])));
    let unfinished = directory.join("unfinished.jsonl");
    std::fs::write(&unfinished, &on).unwrap();
    assert!(code_mode::ran_in_code_mode(&unfinished));
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn the_runs_environment_names_claudes_folder() {
    let directory = common::temp("code-mode-folder");
    claude_folder(&directory.join("home"));
    let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = directory.join("home").to_string_lossy().into_owned();
    let mut environment = BTreeMap::from([(home_key.to_string(), home.clone())]);
    assert!(code_mode::recorded(&environment, CODE_MODE_SESSION));
    assert!(!code_mode::recorded(&environment, PLAIN_SESSION));
    assert!(!code_mode::recorded(&environment, "11111111-2222-3333-4444-555555555555"));

    // Another config folder (`CLAUDE_CONFIG_DIR`) has its own sessions.
    let elsewhere = directory.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    environment.insert("CLAUDE_CONFIG_DIR".into(), elsewhere.to_string_lossy().into_owned());
    assert!(!code_mode::recorded(&environment, CODE_MODE_SESSION));
    environment.insert("CLAUDE_CONFIG_DIR".into(), directory.join("home").join(".claude").to_string_lossy().into_owned());
    assert!(code_mode::recorded(&environment, CODE_MODE_SESSION));
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn the_arguments_turn_code_mode_on_in_settings_only_for_that_run() {
    let settings = |request: &StartRunRequest| -> Option<Value> {
        let arguments = mighty_run::providers::arguments(request, "plugin", None).unwrap();
        arguments.iter().position(|a| a == "--settings").map(|at| common::json(&arguments[at + 1]))
    };
    let plain = StartRunRequest { resume_id: Some(PLAIN_SESSION.into()), ..StartRunRequest::new("s", "w", "claude", "hello") };
    assert_eq!(settings(&plain), None, "a run that continues any other session carries no settings of the app's");

    let continued = StartRunRequest { code_mode: true, resume_id: Some(CODE_MODE_SESSION.into()), ..plain.clone() };
    assert_eq!(settings(&continued), Some(serde_json::json!({"env": {ENV: "1"}})));
    let arguments = mighty_run::providers::arguments(&continued, "plugin", None).unwrap();
    assert_eq!(common::after(&arguments, "--resume"), CODE_MODE_SESSION);

    // Beside what the run's own settings already put there.
    let effort = StartRunRequest { settings: Some(RunSettings { effort: "low".into(), ..RunSettings::default() }), ..continued.clone() };
    assert_eq!(settings(&effort), Some(serde_json::json!({"env": {"CLAUDE_CODE_EFFORT_LEVEL": "low", ENV: "1"}})));
    let effort = StartRunRequest { code_mode: false, ..effort };
    assert_eq!(settings(&effort), Some(serde_json::json!({"env": {"CLAUDE_CODE_EFFORT_LEVEL": "low"}})));

    // Claude Code's variable is Claude's alone.
    let codex = StartRunRequest { code_mode: true, ..plain.clone() }.with_provider("codex");
    assert!(!mighty_run::providers::arguments(&codex, "plugin", None).unwrap().iter().any(|a| a.contains(ENV)));
}

/// What a `--print` run in Code Mode streams (Claude Code 2.1.334, the variable in `--settings`' `env`): the calls Claude's code made,
/// each under its own name with its own result, and no `REPL` call. The parser reads them into the same tool cards as any run's.
#[test]
fn a_code_mode_runs_stream_is_read_as_any_runs() {
    common::korean();
    let recording = common::recording("claude-stream-code-mode");
    assert!(!recording.iter().any(|line| line.contains(&format!("\"name\":\"{TOOL}\""))), "the stream has no REPL call");
    let init = common::json(&recording[0]);
    assert!(!init["tools"].as_array().unwrap().iter().any(|tool| tool == TOOL), "nor does the run's tool list name it");

    let seen: Arc<Mutex<Vec<AgentActivity>>> = Arc::default();
    let logs: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let (activities, entries) = (seen.clone(), logs.clone());
    let hooks = ParserHooks {
        activity: Some(Arc::new(move |value| activities.lock().unwrap().push(value))),
        log: Some(Arc::new(move |kind, text| entries.lock().unwrap().push((kind.to_string(), text.to_string())))),
        ..ParserHooks::default()
    };
    let parser = OutputParser::new("claude", "run", hooks);
    for line in &recording {
        parser.parse(line);
    }
    parser.flush();

    // The last state of each tool call, in the order the calls were made.
    let mut calls: Vec<AgentActivity> = Vec::new();
    for activity in seen.lock().unwrap().iter().filter(|activity| activity.tool_name.is_some()) {
        match calls.iter_mut().find(|call| call.id == activity.id) {
            Some(call) => *call = activity.clone(),
            None => calls.push(activity.clone()),
        }
    }
    let read: Vec<(Option<&str>, &str, &str)> =
        calls.iter().map(|c| (c.tool_name.as_deref(), c.state.as_str(), c.summary.as_str())).collect();
    assert_eq!(
        read,
        [
            (Some("Bash"), "completed", "ls"),
            (Some("Bash"), "completed", "wc -l a.txt"),
            (Some("Read"), "completed", "/work/sample/a.txt"),
            (Some("Write"), "completed", "/work/sample/a.txt"),
        ]
    );
    assert_eq!(calls[0].kind, "command");
    assert_eq!(calls[0].output.as_deref(), Some("a.txt\nb.txt\nc.txt"));
    assert!(!parser.failed());
    let logs = logs.lock().unwrap();
    assert!(logs.iter().any(|(kind, text)| kind == "assistant" && text.contains("`wc -l` counted 2 lines")), "{logs:?}");
}

/// Over real children: a stand-in CLI (a `/bin/sh` script) writes down the variable and the arguments it was started with, under the
/// name of the session it was asked to continue. The person's shell has `0`; the run that continues the Code Mode session has `1`
/// and the variable in `--settings`, and the run that continues another session keeps Code Mode off.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_pane_continues_a_code_mode_session_with_code_mode_on() {
    use std::os::unix::fs::PermissionsExt as _;

    use mighty_core::model::Workspace;
    use mighty_run::manager::ResolveWorkspace;
    use mighty_run::model::CliCommand;
    use mighty_run::providers::{Finder, ProviderCatalog};
    use mighty_run::{RunManager, RunManagerOptions};

    common::korean();
    let directory = common::temp("code-mode-continued");
    let home = directory.join("home");
    claude_folder(&home);
    let cli = directory.join("cli");
    std::fs::write(
        &cli,
        format!(
            "#!/bin/sh\nname=new\nprevious=\nfor a in \"$@\"; do [ \"$previous\" = --resume ] && name=$a; previous=$a; done\n\
             printf '%s\\n' \"$@\" > '{root}/'\"$name.args\"\nprintf '%s' \"${{{ENV}-unset}}\" > '{root}/'\"$name\"\ncat > /dev/null\n\
             printf '%s\\n' '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'\n",
            root = directory.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();

    let mut values: BTreeMap<String, String> = std::env::vars().collect();
    values.insert(ENV.into(), "0".into());
    values.insert("HOME".into(), home.to_string_lossy().into_owned());
    values.remove("CLAUDE_CONFIG_DIR");
    let command = cli.to_string_lossy().into_owned();
    let finder: Finder = Arc::new(move |_provider: String| {
        let found = CliCommand::new(command.clone(), vec![], Some("2.1.334"));
        Box::pin(async move { Some(found) })
    });
    let environment = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(values));
    let catalog = Arc::new(ProviderCatalog::new(common::processes(), environment, Some(finder)));

    let workspace = Workspace { path: Some(directory.to_string_lossy().into_owned()), ..Workspace::default() };
    let resolved = workspace.clone();
    let resolve: ResolveWorkspace = Arc::new(move |_| {
        let workspace = resolved.clone();
        Box::pin(async move { Ok(workspace) })
    });
    let manager = RunManager::new(catalog, RunManagerOptions::new(&common::plugin(&directory), resolve, Arc::new(|_| {})));
    let id = workspace.id.as_deref().unwrap();
    let written = |name: &str| std::fs::read_to_string(directory.join(name)).unwrap_or_default();
    let arguments = |name: &str| written(&format!("{name}.args"));
    let continuing = |pane: &str, session: &str| StartRunRequest {
        resume_id: Some(session.into()),
        ..StartRunRequest::new(pane, id, "claude", "go on")
    };

    manager.start(continuing("one", CODE_MODE_SESSION)).await.unwrap();
    common::until(|| !written(CODE_MODE_SESSION).is_empty(), 20000, "the run that continues the Code Mode session starts").await;
    assert_eq!(written(CODE_MODE_SESSION), "1", "not the person's 0: the session is continued no other way");
    let settings = arguments(CODE_MODE_SESSION);
    let settings: Vec<&str> = settings.lines().collect();
    let at = settings.iter().position(|a| *a == "--settings").expect("the run carries --settings");
    assert_eq!(common::json(settings[at + 1])["env"][ENV], "1", "a --print run takes Code Mode from --settings");
    assert!(settings.contains(&"--print") && settings.contains(&CODE_MODE_SESSION));

    manager.start(continuing("two", PLAIN_SESSION)).await.unwrap();
    common::until(|| !written(PLAIN_SESSION).is_empty(), 20000, "the run that continues another session starts").await;
    assert_eq!(written(PLAIN_SESSION), "0");
    assert!(!arguments(PLAIN_SESSION).contains(ENV), "{}", arguments(PLAIN_SESSION));

    manager.start(StartRunRequest::new("three", id, "claude", "hello")).await.unwrap();
    common::until(|| !written("new").is_empty(), 20000, "a run that continues nothing starts").await;
    assert_eq!(written("new"), "0");
    assert!(!arguments("new").contains(ENV));

    manager.dispose().await;
    common::remove_when_free(&directory).await;
}
