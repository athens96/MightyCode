//! MC-195: Claude Code's Code Mode is used or not by one decision per launch (`mighty_run::code_mode`), and every Claude run the
//! app starts itself carries `CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=0`: here over a real child, in the one-shot reads' environment and
//! in the script an SSH run sends to the far side.

mod common;

use std::collections::BTreeMap;

use mighty_run::code_mode::{Decision, ENV, Launch, Reason, Surface};

fn terminal(chosen: bool, version: Option<&str>) -> Launch<'_> {
    Launch { surface: Surface::Terminal, chosen, version }
}

#[test]
fn a_headless_launch_never_uses_code_mode() {
    assert_eq!(ENV, "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE");
    assert_eq!(Launch::headless().decide(), Decision::Skip(Reason::Headless));
    let chosen = Launch { surface: Surface::Headless, chosen: true, version: Some("2.1.334 (Claude Code)") };
    assert_eq!(chosen.decide(), Decision::Skip(Reason::Headless), "not even when the person chose it and the CLI has it");
}

#[test]
fn a_terminal_launch_uses_it_when_the_person_chose_it_and_the_cli_has_it() {
    assert_eq!(terminal(true, Some("2.1.334 (Claude Code)")).decide(), Decision::Use);
    assert_eq!(terminal(true, Some("2.1.323")).decide(), Decision::Use, "the first version with Code Mode");
    assert_eq!(terminal(true, Some("2.1.322 (Claude Code)")).decide(), Decision::Skip(Reason::VersionTooOld));
    assert_eq!(terminal(true, Some("2.0.999")).decide(), Decision::Skip(Reason::VersionTooOld));
    assert_eq!(terminal(true, Some("3.0.0")).decide(), Decision::Use);
    // The app found no CLI or has not looked yet: the terminal's own PATH may have one, and an older CLI ignores the variable.
    assert_eq!(terminal(true, None).decide(), Decision::Use);
    assert_eq!(terminal(true, Some("claude")).decide(), Decision::Use);
    assert_eq!(terminal(false, Some("2.1.334")).decide(), Decision::Skip(Reason::NotChosen), "never on by itself");
}

#[test]
fn the_environment_says_one_to_use_it_and_zero_only_where_the_app_must_keep_it_off() {
    let own = || BTreeMap::from([(ENV.to_string(), "1".to_string()), ("PATH".to_string(), "/bin".to_string())]);

    let mut environment = own();
    assert_eq!(Launch::headless().apply(&mut environment), Decision::Skip(Reason::Headless));
    assert_eq!(environment.get(ENV).map(String::as_str), Some("0"), "the person's own 1 does not reach an app run");
    assert_eq!(environment.get("PATH").map(String::as_str), Some("/bin"));

    let mut environment = BTreeMap::new();
    assert_eq!(terminal(true, Some("2.1.334")).apply(&mut environment), Decision::Use);
    assert_eq!(environment.get(ENV).map(String::as_str), Some("1"));

    // A terminal is the person's own shell: where the app does not turn Code Mode on, what they set themselves stands.
    for launch in [terminal(false, Some("2.1.334")), terminal(true, Some("2.1.300")), terminal(false, None)] {
        let mut environment = own();
        assert!(matches!(launch.apply(&mut environment), Decision::Skip(_)));
        assert_eq!(environment.get(ENV).map(String::as_str), Some("1"), "{launch:?}");
        let mut environment = BTreeMap::new();
        launch.apply(&mut environment);
        assert!(!environment.contains_key(ENV), "{launch:?}");
    }
}

/// MC-204: a new session the person starts in an agent pane uses Code Mode once they chose it and the CLI has it; otherwise it carries
/// `0` as every launch the app makes itself does, and a CLI known to be too old keeps its own reason (the switch's row names it).
#[test]
fn a_pane_launch_uses_it_when_the_person_chose_it_and_carries_zero_otherwise() {
    let pane = |chosen, version| Launch::pane(chosen, version);
    assert_eq!(pane(true, None).surface, Surface::Pane);
    assert_eq!(pane(true, Some("2.1.334 (Claude Code)")).decide(), Decision::Use);
    assert_eq!(pane(true, Some("2.1.323")).decide(), Decision::Use, "the first version with Code Mode");
    assert_eq!(pane(true, Some("3.0.0")).decide(), Decision::Use);
    assert_eq!(pane(true, None).decide(), Decision::Use, "a version the app has not read yet is no reason to skip");
    assert_eq!(pane(true, Some("2.1.322 (Claude Code)")).decide(), Decision::Skip(Reason::VersionTooOld));
    assert_eq!(pane(false, Some("2.1.334")).decide(), Decision::Skip(Reason::NotChosen), "never on by itself");
    assert_eq!(pane(false, Some("2.1.300")).decide(), Decision::Skip(Reason::NotChosen));

    assert_eq!(pane(true, Some("2.1.334")).value(), Some("1"));
    for launch in [pane(false, Some("2.1.334")), pane(false, None), pane(true, Some("2.1.300"))] {
        assert_eq!(launch.value(), Some("0"), "{launch:?}: an app run keeps the person's own 1 out");
        let mut environment = BTreeMap::from([(ENV.to_string(), "1".to_string())]);
        assert!(matches!(launch.apply(&mut environment), Decision::Skip(_)));
        assert_eq!(environment.get(ENV).map(String::as_str), Some("0"), "{launch:?}");
    }
    let mut environment = BTreeMap::from([(ENV.to_string(), "0".to_string())]);
    assert_eq!(pane(true, Some("2.1.334")).apply(&mut environment), Decision::Use);
    assert_eq!(environment.get(ENV).map(String::as_str), Some("1"));

    // The other surfaces' values are as they were.
    assert_eq!((Launch::headless().value(), Launch::continued().value()), (Some("0"), Some("1")));
    assert_eq!((terminal(false, None).value(), terminal(true, Some("2.1.300")).value()), (None, None));
    assert_eq!(terminal(true, Some("2.1.334")).value(), Some("1"));
}

#[test]
fn the_one_shot_reads_keep_code_mode_off() {
    let inherited = mighty_platform::fake::FakeShellEnvironment::new(BTreeMap::from([(ENV.to_string(), "1".to_string())]));
    let claude = mighty_run::providers::claude_headless_environment(&inherited);
    assert_eq!(claude.get(ENV).map(String::as_str), Some("0"));
    let quiet = mighty_run::providers::quiet_environment(&inherited);
    assert_eq!(quiet.get(ENV).map(String::as_str), Some("1"), "the other CLIs' environment is not touched");
}

#[test]
fn an_ssh_run_takes_the_zero_to_the_far_side() {
    use mighty_core::ssh::{Mux, Target};
    let launch = mighty_run::ssh::SshLaunch {
        program: "/usr/bin/ssh".into(),
        target: Target::parse("devbox").unwrap(),
        mux: Mux::Shared("/data/ssh".into()),
        dir: "~/app".into(),
        local: "/data/ssh/workspaces/w1".into(),
    };
    let mut environment = BTreeMap::from([(ENV.to_string(), "1".to_string())]);
    Launch::headless().apply(&mut environment);
    let script = launch.run_script("claude", &[], &environment).unwrap();
    assert!(script.contains(&format!("{ENV}=0")), "{script}");
    assert!(mighty_run::ssh::FORWARDED_ENV.contains(&ENV));
}

/// MC-197: a terminal pane's shell reads the person's choice as it starts.
#[test]
fn a_terminal_panes_shell_starts_with_code_mode_once_the_person_switched_it_on() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use mighty_platform::ShellEnvironment as _;
    use mighty_run::code_mode::TerminalShell;

    let own = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(BTreeMap::from([("PATH".to_string(), "/bin".to_string())])));
    let chosen = Arc::new(AtomicBool::new(false));
    let read = chosen.clone();
    let shell = TerminalShell::new(own, Arc::new(move || (read.load(Ordering::SeqCst), Some("2.1.334 (Claude Code)".to_string()))));
    assert!(!shell.current().values.contains_key(ENV), "off until the person turns it on");
    assert_eq!(shell.current().values.get("PATH").map(String::as_str), Some("/bin"));
    chosen.store(true, Ordering::SeqCst);
    assert_eq!(shell.current().values.get(ENV).map(String::as_str), Some("1"), "the next shell that starts has it");
    chosen.store(false, Ordering::SeqCst);
    assert!(!shell.current().values.contains_key(ENV));

    let old = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(BTreeMap::new()));
    let shell = TerminalShell::new(old, Arc::new(|| (true, Some("2.1.300".to_string()))));
    assert!(!shell.current().values.contains_key(ENV), "a CLI known to have no Code Mode is left alone");
}

/// Over real children: a stand-in CLI (a `/bin/sh` script) writes down the value it was started with. The person's environment has
/// `1`; the Claude run gets `0`, and the Codex run and the shell pane's command keep the person's own value.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_claude_run_starts_with_code_mode_off_whatever_the_person_set() {
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::Arc;

    use mighty_core::model::Workspace;
    use mighty_run::manager::ResolveWorkspace;
    use mighty_run::model::{CliCommand, StartRunRequest};
    use mighty_run::providers::{Finder, ProviderCatalog};
    use mighty_run::{RunManager, RunManagerOptions};

    common::korean();
    let directory = common::temp("code-mode");
    let cli = directory.join("cli");
    std::fs::write(
        &cli,
        format!(
            "#!/bin/sh\nprintf '%s' \"${{{ENV}-unset}}\" > '{root}/'\"$MIGHTY_STAND_IN\"\ncat > /dev/null\n\
             printf '%s\\n' '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'\n",
            root = directory.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();

    let mut values: BTreeMap<String, String> = std::env::vars().collect();
    values.insert(ENV.into(), "1".into());
    let command = cli.to_string_lossy().into_owned();
    let finder: Finder = Arc::new(move |provider: String| {
        // `env NAME=value program`: the stand-in is told which CLI it stands for, and writes its value under that name.
        let found = CliCommand::new("/usr/bin/env", vec![format!("MIGHTY_STAND_IN={provider}"), command.clone()], Some("2.1.334"));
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

    manager.start(StartRunRequest::new("claude", id, "claude", "hello")).await.unwrap();
    common::until(|| !written("claude").is_empty(), 20000, "the Claude run starts").await;
    assert_eq!(written("claude"), "0");

    manager.start(StartRunRequest::new("codex", id, "claude", "hello").with_provider("codex")).await.unwrap();
    common::until(|| !written("codex").is_empty(), 20000, "the Codex run starts").await;
    assert_eq!(written("codex"), "1", "another CLI's run is not touched");

    let shell = format!("printf '%s' \"${{{ENV}-unset}}\" > '{}/shell'", directory.display());
    manager.start(StartRunRequest::new("shell", id, "shell", &shell)).await.unwrap();
    common::until(|| !written("shell").is_empty(), 20000, "the shell command runs").await;
    assert_eq!(written("shell"), "1", "a shell pane's command is the person's own");

    manager.dispose().await;
    common::remove_when_free(&directory).await;
}
