//! MC-325: a shell pane's Codex resume (OSC 7577) against the fake terminal (a loopback, so what the test types comes back as the
//! shell's output): the token each fresh shell gets, the reports read against it, the registration kept and cleared, and a restored
//! pane reopening the chat only when its program is still the one registered.
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::*;
use mighty_core::locale::Locale;
use mighty_platform::fake::{FakePtyHost, FakeShellEnvironment};
use mighty_platform::{BoxFuture, PtyHost, PtyRequest, PtySession};
use mighty_terminal::resume::{self, Registration, Report, ResumeCommand, ResumeToken, TOKEN_ENV};
use mighty_terminal::{PaneKind, PaneOptions, Ports, RemoteShell, TerminalPane};
use serde_json::json;

/// The fake terminals with a login shell [`resume::restore_line`] writes for.
struct Zsh(Arc<FakePtyHost>);

impl PtyHost for Zsh {
    fn default_shell(&self) -> PathBuf {
        PathBuf::from("/bin/zsh")
    }
    fn shell_arguments(&self, shell: &Path, command: Option<&str>, no_profile: bool) -> Vec<String> {
        self.0.shell_arguments(shell, command, no_profile)
    }
    fn open(&self, request: PtyRequest) -> BoxFuture<'_, mighty_platform::Result<PtySession>> {
        self.0.open(request)
    }
}

fn ports(fixture: &Fixture, environment: Arc<FakeShellEnvironment>) -> Ports {
    Ports {
        ptys: Arc::new(Zsh(fixture.ptys.clone())),
        environment,
        clipboard: fixture.clipboard.clone(),
        locale: Locale::new("en"),
        engine: "Ghostty".into(),
    }
}

fn shell_pane(fixture: &Fixture, remote: Option<RemoteShell>) -> Arc<TerminalPane> {
    let options = PaneOptions {
        id: "pane".into(),
        kind: PaneKind::Shell,
        folder: Some(fixture.folder.clone()),
        enabled: true,
        no_profile: true,
        remote,
    };
    TerminalPane::new(options, ports(fixture, fixture.environment.clone()), fixture.window.clone())
}

/// A `codex` the checks take: an executable in a private folder (0700) outside the pane's project; None where the temp folder's
/// own chain is world-writable (`/tmp` on Linux), as the check refuses that.
fn installed_codex(name: &str) -> Option<(tempfile::TempDir, PathBuf)> {
    let bin = tempfile::Builder::new()
        .prefix(&format!("mighty-resume-bin-{name}-"))
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let dir = bin.path().canonicalize().unwrap();
    if !dir.ancestors().all(|d| std::fs::metadata(d).is_ok_and(|m| m.permissions().mode() & 0o002 == 0)) {
        return None;
    }
    let program = dir.join("codex");
    std::fs::write(&program, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Some((bin, program))
}

fn token_of(fixture: &Fixture, index: usize) -> String {
    fixture.ptys.opened()[index].env.get(TOKEN_ENV).cloned().expect("the shell's token")
}

/// Types `report` into the loopback, so it comes back as the shell's output (what Codex writes to its terminal).
async fn send(pane: &TerminalPane, report: &str) {
    pane.handle_message(&json!({"type": "input", "text": report})).await;
}

fn resumes(fixture: &Fixture) -> Vec<Option<Registration>> {
    fixture.window.resumes.lock().unwrap().clone()
}

#[test]
fn a_failed_fixture_removes_only_its_own_folder() {
    let existing = Fixture::new("cleanup");
    let kept = existing.folder.join("keep");
    std::fs::write(&kept, "untouched").unwrap();
    let outside = existing.folder.clone();
    let scratch = std::sync::OnceLock::new();
    let failure = std::panic::catch_unwind(|| {
        let fixture = Fixture::new("cleanup");
        let nested = fixture.folder.join("sub");
        std::fs::create_dir(&nested).unwrap();
        std::os::unix::fs::symlink(&outside, nested.join("link")).unwrap();
        scratch.set(fixture.folder.clone()).unwrap();
        panic!("simulated test failure");
    });
    assert!(failure.is_err());
    assert!(!scratch.get().unwrap().try_exists().unwrap());
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "untouched");
}

#[tokio::test(flavor = "multi_thread")]
async fn each_fresh_local_shell_gets_its_own_token_and_no_inherited_one() {
    let fixture = Fixture::new("resume-token");
    let environment = Arc::new(FakeShellEnvironment::new(BTreeMap::from([
        ("PATH".to_string(), "/fake/bin".to_string()),
        (TOKEN_ENV.to_string(), "inherited-token-from-the-apps-terminal".to_string()),
        (resume::LEGACY_TOKEN_ENV.to_string(), "legacy-token-from-the-apps-terminal".to_string()),
    ])));
    let options = PaneOptions {
        id: "pane".into(),
        kind: PaneKind::Shell,
        folder: Some(fixture.folder.clone()),
        enabled: true,
        no_profile: true,
        remote: None,
    };
    let pane = TerminalPane::new(options, ports(&fixture, environment.clone()), fixture.window.clone());
    pane.handle_message(&json!({"type": "ready", "columns": 80, "rows": 24})).await;
    let first = token_of(&fixture, 0);
    assert!(ResumeToken::valid(&first) && first.len() == 43, "{}", first.len());
    assert_ne!(first, "inherited-token-from-the-apps-terminal");
    assert!(!fixture.ptys.opened()[0].env.contains_key(resume::LEGACY_TOKEN_ENV), "the legacy name is never passed on");

    fixture.ptys.exit(0, 0);
    until(|| pane.footer().restart_enabled, 5_000, "the exit").await;
    pane.restart().await;
    assert_ne!(token_of(&fixture, 1), first, "a restarted shell has a new token");

    // An SSH pane's shell runs on another computer: no token, and none inherited.
    let remote = RemoteShell { program: "/usr/bin/ssh".into(), args: vec![], title: "ssh".into(), directory: "devbox:~".into() };
    let options = PaneOptions {
        id: "ssh".into(),
        kind: PaneKind::Shell,
        folder: Some(fixture.folder.clone()),
        enabled: true,
        no_profile: true,
        remote: Some(remote),
    };
    let ssh = TerminalPane::new(options, ports(&fixture, environment.clone()), fixture.window.clone());
    ssh.handle_message(&json!({"type": "ready", "columns": 80, "rows": 24})).await;
    let opened = fixture.ptys.opened();
    let env = &opened.last().unwrap().env;
    assert!(!env.contains_key(TOKEN_ENV) && !env.contains_key(resume::LEGACY_TOKEN_ENV));

    // An agent's terminal runs the agent's commands, never an interactive pane's shell: no token.
    let agent = AgentTerminalProbe::run(&fixture, environment).await;
    assert!(!agent.contains_key(TOKEN_ENV), "an agent's command has no token");
    pane.dispose().await;
    ssh.dispose().await;
}

/// The environment an agent terminal's command starts with.
struct AgentTerminalProbe;

impl AgentTerminalProbe {
    async fn run(fixture: &Fixture, environment: Arc<FakeShellEnvironment>) -> BTreeMap<String, String> {
        let agent = mighty_terminal::AgentTerminal::new(fixture.folder.clone(), Arc::new(Zsh(fixture.ptys.clone())), environment);
        let before = fixture.ptys.opened().len();
        let _ = agent.start("echo hi", None).await;
        let opened = fixture.ptys.opened();
        agent.dispose().await;
        opened.get(before).map(|request| request.env.clone()).unwrap_or_default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_with_the_shells_token_register_and_clear_and_others_are_ignored() {
    let Some((_bin, program)) = installed_codex("reports") else {
        mighty_test_skip::skipped!("a folder over the temporary one is writable by everyone");
        return;
    };
    let fixture = Fixture::new("resume-reports");
    let pane = shell_pane(&fixture, None);
    pane.handle_message(&json!({"type": "ready", "columns": 80, "rows": 24})).await;
    let token_text = token_of(&fixture, 0);
    let token = token_for(&token_text);
    let command = ResumeCommand {
        program: program.clone(),
        thread_id: "0199a213-81c0-7800-8aa1-bbab2a035a53".into(),
        no_daemon: false,
        cwd: Some(fixture.folder.clone()),
    };

    send(&pane, &resume::encode_report(10, 100, &Report::Register(command.clone()), &token)).await;
    until(|| resumes(&fixture).len() == 1, 5_000, "the registration").await;
    let registration = resumes(&fixture)[0].clone().expect("kept");
    assert_eq!(registration.command, command);
    assert_eq!(registration.sha256, resume::file_sha256(&program).unwrap(), "the program's hash is recorded");

    // Another pane's token, an older report and a forged MAC change nothing.
    let other = token_for("another-pane-token-0123456789");
    send(&pane, &resume::encode_report(10, 200, &Report::Clear, &other)).await;
    send(&pane, &resume::encode_report(10, 50, &Report::Clear, &token)).await;
    let forged = resume::encode_report(10, 300, &Report::Clear, &token).replace("clear=1", "clear=2");
    send(&pane, &forged).await;
    until(|| fixture.window.notes.lock().unwrap().len() >= 2, 5_000, "the refusals noted").await;
    // A report split across the shell's output still counts: the clear lands after the ignored ones.
    let clear = resume::encode_report(10, 400, &Report::Clear, &token);
    let (head, tail) = clear.split_at(clear.len() / 2);
    send(&pane, head).await;
    send(&pane, tail).await;
    until(|| resumes(&fixture).len() == 2, 5_000, "the clear").await;
    assert_eq!(resumes(&fixture), [Some(registration.clone()), None]);

    // A program inside the project is refused, and the registration before it goes.
    send(&pane, &resume::encode_report(10, 500, &Report::Register(command.clone()), &token)).await;
    until(|| resumes(&fixture).len() == 3, 5_000, "registered again").await;
    let inside = fixture.folder.join("codex");
    std::fs::write(&inside, "x").unwrap();
    std::fs::set_permissions(&inside, std::fs::Permissions::from_mode(0o755)).unwrap();
    let inside = std::fs::canonicalize(inside).unwrap();
    let project = ResumeCommand { program: inside, ..command.clone() };
    send(&pane, &resume::encode_report(10, 600, &Report::Register(project), &token)).await;
    until(|| resumes(&fixture).len() == 4, 5_000, "the refusal").await;
    assert_eq!(resumes(&fixture).last(), Some(&None));
    assert!(fixture.window.notes.lock().unwrap().iter().any(|n| n.contains("inside the project")));

    // The person ends the shell: nothing is left to reopen.
    send(&pane, &resume::encode_report(10, 700, &Report::Register(command), &token)).await;
    until(|| resumes(&fixture).len() == 5, 5_000, "registered once more").await;
    fixture.ptys.exit(0, 0);
    until(|| resumes(&fixture).len() == 6, 5_000, "cleared by the exit").await;
    assert_eq!(resumes(&fixture).last(), Some(&None));

    // The token never leaves the host: not in anything posted to the page, its footer, its diagnostics or what was kept.
    let posted = serde_json::to_string(&fixture.window.posts()).unwrap();
    let footer = serde_json::to_string(&pane.footer()).unwrap();
    let kept = serde_json::to_string(&resumes(&fixture)).unwrap();
    let notes = fixture.window.notes.lock().unwrap().join("\n");
    for text in [&posted, &footer, &pane.diagnostics().to_string(), &kept, &notes] {
        assert!(!text.contains(&token_text), "the token leaked: {text}");
    }
    pane.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restored_pane_reopens_its_chat_only_with_the_same_program() {
    let Some((_bin, program)) = installed_codex("restore") else {
        mighty_test_skip::skipped!("a folder over the temporary one is writable by everyone");
        return;
    };
    let fixture = Fixture::new("resume-restore");
    let command = ResumeCommand {
        program: program.clone(),
        thread_id: "0199a213-81c0-7800-8aa1-bbab2a035a53".into(),
        no_daemon: false,
        cwd: Some(fixture.folder.clone()),
    };
    let registration = Registration { command: command.clone(), sha256: resume::file_sha256(&program).unwrap() };
    *fixture.window.saved_resume.lock().unwrap() = Some(registration.clone());
    let pane = shell_pane(&fixture, None);
    pane.handle_message(&json!({"type": "ready", "columns": 80, "rows": 24})).await;
    // The shell's prompt (its first output), then the chat's command typed after it.
    send(&pane, "$ ").await;
    let line = resume::restore_line(&registration, Some(&fixture.folder), Path::new("/bin/zsh")).unwrap();
    until(
        || {
            pane.tick();
            fixture.window.output().contains(&format!("{line}\r"))
        },
        5_000,
        "the chat's command typed",
    )
    .await;
    assert!(line.contains(&format!("{} resume '0199a213-81c0-7800-8aa1-bbab2a035a53'", resume::shell_quote(program.to_str().unwrap()))));
    assert_eq!(resumes(&fixture).first(), Some(&None), "the registration is used up");
    pane.dispose().await;

    // The program changed since it was registered: nothing is typed.
    let fixture = Fixture::new("resume-changed");
    *fixture.window.saved_resume.lock().unwrap() = Some(Registration { command, sha256: "0".repeat(64) });
    let pane = shell_pane(&fixture, None);
    pane.handle_message(&json!({"type": "ready", "columns": 80, "rows": 24})).await;
    send(&pane, "$ ").await;
    until(|| !fixture.window.notes.lock().unwrap().is_empty(), 5_000, "the skip noted").await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    pane.tick();
    assert!(!fixture.window.output().contains("resume"), "{}", fixture.window.output());
    assert!(fixture.window.notes.lock().unwrap()[0].contains("changed"));
    assert_eq!(resumes(&fixture), [None], "used up all the same");
    pane.dispose().await;
}

fn token_for(text: &str) -> ResumeToken {
    ResumeToken::parse(text).expect("a valid token")
}

/// The fake terminals as the background daemon gives back a shell an earlier app left running.
struct GivenBack(Arc<FakePtyHost>);

struct GivenBackControl(Arc<dyn mighty_platform::PtyControl>);

impl mighty_platform::PtyControl for GivenBackControl {
    fn write(&self, bytes: &[u8]) -> bool {
        self.0.write(bytes)
    }
    fn resize(&self, size: mighty_platform::PtySize) -> mighty_platform::Result<()> {
        self.0.resize(size)
    }
    fn process_ids(&self) -> Option<Vec<u32>> {
        self.0.process_ids()
    }
    fn reattached(&self) -> bool {
        true
    }
    fn wait(&self) -> BoxFuture<'_, mighty_platform::Result<i32>> {
        self.0.wait()
    }
    fn close(&self) -> BoxFuture<'_, mighty_platform::Result<()>> {
        self.0.close()
    }
}

impl PtyHost for GivenBack {
    fn default_shell(&self) -> PathBuf {
        PathBuf::from("/bin/zsh")
    }
    fn shell_arguments(&self, shell: &Path, command: Option<&str>, no_profile: bool) -> Vec<String> {
        self.0.shell_arguments(shell, command, no_profile)
    }
    fn open(&self, request: PtyRequest) -> BoxFuture<'_, mighty_platform::Result<PtySession>> {
        Box::pin(async move {
            let session = self.0.open(request).await?;
            Ok(PtySession { id: session.id, output: session.output, control: Arc::new(GivenBackControl(session.control)) })
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_the_daemon_gives_back_keeps_its_registration_and_types_nothing() {
    let fixture = Fixture::new("resume-given-back");
    let registration = Registration {
        command: ResumeCommand { program: "/opt/codex".into(), thread_id: "abc".into(), no_daemon: false, cwd: None },
        sha256: "0".repeat(64),
    };
    *fixture.window.saved_resume.lock().unwrap() = Some(registration.clone());
    let options = PaneOptions {
        id: "pane".into(),
        kind: PaneKind::Shell,
        folder: Some(fixture.folder.clone()),
        enabled: true,
        no_profile: true,
        remote: None,
    };
    let ports = Ports { ptys: Arc::new(GivenBack(fixture.ptys.clone())), ..ports(&fixture, fixture.environment.clone()) };
    let pane = TerminalPane::new(options, ports, fixture.window.clone());
    pane.handle_message(&json!({"type": "ready", "columns": 80, "rows": 24})).await;
    send(&pane, "$ ").await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    pane.tick();
    assert!(!fixture.window.output().contains("resume"), "{}", fixture.window.output());
    assert!(resumes(&fixture).is_empty() && fixture.window.notes.lock().unwrap().is_empty(), "nothing used up, nothing noted");
    assert_eq!(fixture.window.saved_resume.lock().unwrap().clone(), Some(registration));
    pane.dispose().await;
}
