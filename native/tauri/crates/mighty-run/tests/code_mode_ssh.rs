//! MC-205: a Claude run of an SSH workspace that continues a session lets the far side say whether that session ran in Code Mode
//! (its record is over there) and starts with Code Mode on only then. The far side's script is run here for real, by `/bin/sh` and
//! by the login shells this computer has, against a stand-in home; then a whole run goes through a stand-in `ssh`.
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mighty_core::model::{SshWorkspaceRef, Workspace};
use mighty_core::ssh::command::{self, Continued};
use mighty_core::ssh::{Mux, Target};
use mighty_run::code_mode::{ENV, RECORD_LINE};
use mighty_run::manager::ResolveWorkspace;
use mighty_run::model::{RunEvent, StartRunRequest};
use mighty_run::ssh::SshLaunch;
use mighty_run::{RunManager, RunManagerOptions};
use serde_json::{Value, json};

/// The session of `claude-code-mode-record.jsonl`, and one that did not run in Code Mode.
const CODE_MODE_SESSION: &str = "bbd103dc-ad9a-4eeb-9986-e5116246a307";
const PLAIN_SESSION: &str = "0817e5e9-3c0b-4a51-9d0e-6f7a1b2c3d4e";
const NO_SESSION: &str = "11111111-2222-3333-4444-555555555555";
/// The far side's CLI in these checks: a name of its own, so no real `claude` on a login shell's `PATH` is ever run.
const PROGRAM: &str = "mighty-far-cli";

fn script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// The stand-in far side: a home with Claude's records of the two sessions, a folder to work in and a `PATH` whose CLI writes down
/// the variable and the arguments it was started with.
struct FarSide {
    root: PathBuf,
    home: PathBuf,
    bin: PathBuf,
    dir: PathBuf,
}

impl FarSide {
    fn new(name: &str) -> FarSide {
        let root = common::temp(name);
        let (home, bin, dir) = (root.join("home"), root.join("bin"), root.join("it's my \"app\""));
        for folder in [&bin, &dir] {
            std::fs::create_dir_all(folder).unwrap();
        }
        Self::records(&home.join(".claude"));
        let cli = format!(
            "#!/bin/sh\nprintf '%s' \"${{{ENV}-unset}}\" > '{root}/variable'\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > '{root}/args'\n\
             cat > /dev/null\nprintf '%s\\n' '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'\n",
            root = root.display()
        );
        script(&bin.join(PROGRAM), &cli);
        script(&bin.join("claude"), &cli);
        // `$SHELL -lc <command>`, as a login shell takes it, without reading any profile.
        script(&root.join("shell"), "#!/bin/sh\nif [ \"$1\" = \"-lc\" ]; then shift; exec /bin/sh -c \"$1\"; fi\nexec /bin/sh \"$@\"\n");
        FarSide { root, home, bin, dir }
    }

    /// Claude's folder with a Code Mode session's record (Claude Code's own, cut down) and another session's.
    fn records(config: &Path) {
        let (one, other) = (config.join("projects").join("-work-sample"), config.join("projects").join("-work elsewhere"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(one.join(format!("{CODE_MODE_SESSION}.jsonl")), common::fixture("claude-code-mode-record.jsonl")).unwrap();
        let plain = format!(
            "{{\"type\":\"permission-mode\",\"permissionMode\":\"default\",\"sessionId\":\"{PLAIN_SESSION}\"}}\n\
             {{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"is \\\"type\\\":\\\"repl-mode\\\",\\\"replMode\\\":true a line?\"}}}}\n"
        );
        std::fs::write(other.join(format!("{PLAIN_SESSION}.jsonl")), plain).unwrap();
    }

    fn launch(&self) -> SshLaunch {
        SshLaunch {
            program: "/usr/bin/ssh".into(),
            target: Target::parse("devbox").unwrap(),
            mux: Mux::Shared("/tmp/mc-ssh-test".into()),
            dir: self.dir.to_string_lossy().into_owned(),
            local: self.root.clone(),
        }
    }

    /// Runs `script` as the far side would, with `shell` as the person's login shell there; what the CLI was started with.
    fn run(&self, script: &str, shell: &Path, more: &[(&str, &str)]) -> (String, Vec<String>) {
        for name in ["variable", "args"] {
            let _ = std::fs::remove_file(self.root.join(name));
        }
        #[allow(clippy::disallowed_methods, reason = "a check runs the far side's script as its /bin/sh would")]
        let mut command = std::process::Command::new("/bin/sh");
        command.arg("-c").arg(script).env_clear().stdin(std::process::Stdio::null());
        command.env("HOME", &self.home).env("SHELL", shell).env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()));
        for (name, value) in more {
            command.env(name, value);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{shell:?}: {}", String::from_utf8_lossy(&output.stderr));
        let read = |name: &str| std::fs::read_to_string(self.root.join(name)).unwrap_or_default();
        (read("variable"), read("args").lines().map(str::to_string).collect())
    }
}

fn environment() -> BTreeMap<String, String> {
    // What a headless run of the app's carries, and a value that stays on this computer.
    BTreeMap::from([(ENV.to_string(), "0".to_string()), ("SECRET_TOKEN".to_string(), "must-not-travel".to_string())])
}

fn arguments(session: &str, settings: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = ["--print", "--verbose", "--output-format", "stream-json"].map(String::from).to_vec();
    if let Some(settings) = settings {
        args.extend(["--settings".to_string(), settings.to_string()]);
    }
    args.extend(["--append-system-prompt", "it's a \"prompt\" with $HOME and `ticks`", "--resume", session].map(String::from));
    args
}

/// The login shells the script is run under: the stand-in that reads no profile, and the real ones this computer has.
fn shells(far: &FarSide) -> Vec<PathBuf> {
    let mut shells = vec![far.root.join("shell")];
    shells.extend(["/bin/sh", "/bin/bash", "/bin/zsh", "/bin/dash"].map(PathBuf::from).into_iter().filter(|shell| shell.is_file()));
    shells
}

#[test]
fn the_far_side_turns_code_mode_on_only_for_a_session_that_ran_in_it() {
    let far = FarSide::new("code-mode-far");
    let launch = far.launch();
    let effort = r#"{"env":{"CLAUDE_CODE_EFFORT_LEVEL":"low"}}"#;
    for shell in shells(&far) {
        // A Code Mode session: the variable is 1 and `--settings` has it too, beside what the run already set there.
        let args = arguments(CODE_MODE_SESSION, Some(effort));
        let script = launch.continuing_script(PROGRAM, &args, &environment(), CODE_MODE_SESSION).unwrap();
        assert!(!script.contains("must-not-travel"), "the local environment stays here");
        let (variable, started) = far.run(&script, &shell, &[]);
        assert_eq!(variable, "1", "{shell:?}");
        let at = args.iter().position(|a| a == "--settings").unwrap();
        assert_eq!(started.len(), args.len(), "{shell:?}: {started:?}");
        assert_eq!(started[at], "--settings");
        assert_eq!(common::json(&started[at + 1]), json!({"env": {"CLAUDE_CODE_EFFORT_LEVEL": "low", ENV: "1"}}), "{shell:?}");
        let rest =
            |words: &[String]| -> Vec<String> { words.iter().enumerate().filter(|(i, _)| *i != at + 1).map(|(_, a)| a.clone()).collect() };
        assert_eq!(rest(&started), rest(&args), "{shell:?}: every other word reaches the CLI unchanged");

        // A run that set no `--settings` of its own gets one, before `--resume`.
        let args = arguments(CODE_MODE_SESSION, None);
        let script = launch.continuing_script(PROGRAM, &args, &environment(), CODE_MODE_SESSION).unwrap();
        let (variable, started) = far.run(&script, &shell, &[]);
        assert_eq!(variable, "1", "{shell:?}");
        let at = started.iter().position(|a| a == "--settings").expect("--settings");
        assert_eq!(common::json(&started[at + 1]), json!({"env": {ENV: "1"}}), "{shell:?}");
        assert_eq!(&started[at + 2..], ["--resume", CODE_MODE_SESSION], "{shell:?}");
        assert_eq!(started.len(), args.len() + 2);

        // Any other session, and one the far side has no record of: exactly the run it would have been, Code Mode off.
        for session in [PLAIN_SESSION, NO_SESSION] {
            for settings in [Some(effort), None] {
                let args = arguments(session, settings);
                let script = launch.continuing_script(PROGRAM, &args, &environment(), session).unwrap();
                let (variable, started) = far.run(&script, &shell, &[]);
                assert_eq!(variable, "0", "{shell:?} {session}");
                assert_eq!(started, args, "{shell:?} {session}");
            }
        }
    }
    std::fs::remove_dir_all(&far.root).unwrap();
}

#[test]
fn the_far_sides_own_claude_folder_is_the_one_read() {
    let far = FarSide::new("code-mode-far-folder");
    let elsewhere = far.root.join("another claude");
    std::fs::create_dir_all(elsewhere.join("projects")).unwrap();
    let args = arguments(CODE_MODE_SESSION, None);
    let script = far.launch().continuing_script(PROGRAM, &args, &environment(), CODE_MODE_SESSION).unwrap();
    let shell = far.root.join("shell");
    let config = elsewhere.to_string_lossy().into_owned();
    assert_eq!(far.run(&script, &shell, &[("CLAUDE_CONFIG_DIR", &config)]).0, "0", "that folder has no such session");
    FarSide::records(&elsewhere);
    assert_eq!(far.run(&script, &shell, &[("CLAUDE_CONFIG_DIR", &config)]).0, "1");
    // No home folder of Claude's at all.
    std::fs::remove_dir_all(far.home.join(".claude")).unwrap();
    let (variable, started) = far.run(&script, &shell, &[]);
    assert_eq!((variable.as_str(), started), ("0", args));
    std::fs::remove_dir_all(&far.root).unwrap();
}

#[test]
fn the_script_is_made_only_of_what_the_far_side_may_be_given() {
    let far = FarSide::new("code-mode-far-words");
    let launch = far.launch();
    let args = arguments(CODE_MODE_SESSION, None);
    assert!(launch.continuing_script(PROGRAM, &args, &environment(), "../../etc/passwd").is_err(), "an id never names another file");
    assert!(launch.continuing_script(PROGRAM, &args, &environment(), "").is_err());
    assert!(launch.continuing_script("../bin/claude", &args, &environment(), CODE_MODE_SESSION).is_err());

    let script = launch.continuing_script(PROGRAM, &args, &environment(), CODE_MODE_SESSION).unwrap();
    assert!(script.contains(&format!("grep -qsF -e '{RECORD_LINE}'")), "{script}");
    assert!(script.contains(&format!("/projects/*/'{CODE_MODE_SESSION}.jsonl'")), "{script}");
    // The remote command it travels in is read back as the same script.
    assert_eq!(command::unwrap_sh(&command::sh(&script)).unwrap(), script);
    let request = launch.script_request(&script, &environment());
    assert_eq!(command::unwrap_sh(request.args.last().unwrap()).unwrap(), script);
    assert_eq!(request.program, Path::new("/usr/bin/ssh"));

    let env = BTreeMap::new();
    let continued = Continued { record: "a/b.jsonl", line: RECORD_LINE, variable: ENV, at: 0, settings: "", settings_found: "{}" };
    assert_eq!(command::run_script_continuing("/x", "claude", &[], &env, &continued), Err("session"));
    let continued = Continued { record: "a.jsonl", at: 1, ..continued };
    assert_eq!(command::run_script_continuing("/x", "claude", &[], &env, &continued), Err("session"));
    let continued = Continued { at: 0, variable: "NOT A NAME", ..continued };
    assert_eq!(command::run_script_continuing("/x", "claude", &[], &env, &continued), Err("environment"));
    std::fs::remove_dir_all(&far.root).unwrap();
}

/// A whole run through a stand-in `ssh` (a `/bin/sh` script that runs the remote command here, with an environment of its own as a
/// real far side has): a pane of an SSH workspace continues the Code Mode session with Code Mode on, another session with it off,
/// and a new conversation as it always started.
#[tokio::test(flavor = "multi_thread")]
async fn a_pane_of_an_ssh_workspace_continues_a_code_mode_session_with_code_mode_on() {
    common::korean();
    let far = FarSide::new("code-mode-far-run");
    let ssh = far.root.join("ssh");
    script(
        &ssh,
        &format!(
            "#!/bin/sh\nwhile [ \"$#\" -gt 0 ]; do if [ \"$1\" = \"--\" ]; then shift; break; fi; shift; done\nshift\n{decode}\n\
             script=$(decode \"$1\")\ncase \"$script\" in *MIGHTY_CODE_MODE*) echo looked >> '{root}/looked';; esac\n\
             exec /usr/bin/env -i SHELL='{root}/shell' PATH='{bin}':/usr/bin:/bin HOME='{home}' /bin/sh -c \"$1\"\n",
            decode = common::DECODE_REMOTE,
            root = far.root.display(),
            bin = far.bin.display(),
            home = far.home.display()
        ),
    );
    let local = far.root.join("stand-in");
    std::fs::create_dir_all(&local).unwrap();
    let workspace = Workspace {
        path: Some(local.to_string_lossy().into_owned()),
        ssh: Some(SshWorkspaceRef {
            machine: "0123456789abcdef0123456789abcdef".into(),
            dir: far.dir.to_string_lossy().into_owned(),
            host: "devbox".into(),
        }),
        ..Workspace::default()
    };
    let resolved = workspace.clone();
    let resolve: ResolveWorkspace = Arc::new(move |_| {
        let workspace = resolved.clone();
        Box::pin(async move { Ok(workspace) })
    });
    let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let list = events.clone();
    let mut options = RunManagerOptions::new("", resolve, Arc::new(move |event: RunEvent| list.lock().unwrap().push(event)));
    let (program, folder) = (ssh.clone(), local.clone());
    options.ssh = Some(Arc::new(move |workspace: &Workspace| {
        let reference = workspace.ssh.clone().ok_or("not ssh")?;
        Ok(SshLaunch {
            program: program.clone(),
            target: Target::parse("devbox").unwrap(),
            mux: Mux::Shared("/tmp/mc-ssh-test".into()),
            dir: reference.dir,
            local: folder.clone(),
        })
    }));
    let manager = RunManager::new(common::absent_catalog(), options);
    let read = |name: &str| std::fs::read_to_string(far.root.join(name)).unwrap_or_default();
    let settings = |args: &str| -> Option<Value> {
        let words: Vec<&str> = args.lines().collect();
        words.iter().position(|a| *a == "--settings").map(|at| common::json(words[at + 1]))
    };
    let run = async |pane: &str, session: Option<&str>| -> (String, String) {
        for name in ["variable", "args"] {
            let _ = std::fs::remove_file(far.root.join(name));
        }
        let request =
            StartRunRequest { resume_id: session.map(str::to_string), ..StartRunRequest::new(pane, workspace.id(), "claude", "go on") };
        manager.start(request).await.unwrap();
        common::until(|| !manager.is_running(pane), 30_000, "the run ends").await;
        (read("variable"), read("args"))
    };

    let (variable, args) = run("one", Some(CODE_MODE_SESSION)).await;
    assert_eq!(variable, "1", "{:?}", events.lock().unwrap());
    assert_eq!(settings(&args).unwrap()["env"][ENV], "1");
    assert!(args.lines().any(|a| a == CODE_MODE_SESSION) && args.lines().any(|a| a == "--print"), "{args}");

    let (variable, args) = run("two", Some(PLAIN_SESSION)).await;
    assert_eq!(variable, "0");
    assert!(!args.contains(ENV), "{args}");

    // A new conversation has no record to look at: its script is the one it always was.
    let looked = read("looked").lines().count();
    assert!(looked >= 2);
    let (variable, args) = run("three", None).await;
    assert_eq!(variable, "0");
    assert!(!args.contains(ENV), "{args}");
    assert_eq!(read("looked").lines().count(), looked, "no look without a session to continue");

    manager.dispose().await;
    common::remove_when_free(&far.root).await;
}
