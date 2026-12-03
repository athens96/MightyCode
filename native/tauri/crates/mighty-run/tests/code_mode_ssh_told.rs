//! MC-219: an SSH machine's script decides Code Mode by the record's newest `repl-mode` line, as this computer's
//! `code_mode::ran_in_code_mode` does. MC-215: when it continues a session in Code Mode it says so in a line of its own on standard
//! output, which the run keeps out of the pane and tells in the app's words, once for the pane and the session.
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mighty_core::model::{SshWorkspaceRef, Workspace};
use mighty_core::ssh::command::{CONTINUED_TOLD, Continued};
use mighty_core::ssh::{Mux, Target};
use mighty_run::code_mode::{ENV, RECORD_LINE, ran_in_code_mode};
use mighty_run::manager::ResolveWorkspace;
use mighty_run::model::{RunEvent, StartRunRequest};
use mighty_run::ssh::SshLaunch;
use mighty_run::{RunManager, RunManagerOptions};

const SESSION: &str = "bbd103dc-ad9a-4eeb-9986-e5116246a307";
const PROGRAM: &str = "mighty-far-cli";

fn script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

fn said(on: Option<bool>) -> String {
    match on {
        Some(on) => format!(r#"{{"type":"repl-mode","replMode":{on},"sessionId":"{SESSION}"}}"#),
        None => format!(r#"{{"type":"repl-mode","sessionId":"{SESSION}"}}"#),
    }
}

fn user(text: &str) -> String {
    format!(r#"{{"type":"user","sessionId":"{SESSION}","message":{{"role":"user","content":{}}}}}"#, serde_json::json!(text))
}

struct FarSide {
    root: PathBuf,
    home: PathBuf,
    bin: PathBuf,
    dir: PathBuf,
}

impl FarSide {
    fn new(name: &str) -> FarSide {
        let root = common::temp(name);
        let (home, bin, dir) = (root.join("home"), root.join("bin"), root.join("work"));
        for folder in [&bin, &dir, &home.join(".claude/projects/-work")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let cli = format!(
            "#!/bin/sh\nprintf '%s' \"${{{ENV}-unset}}\" > '{root}/variable'\ncat > /dev/null\n\
             printf '%s\\n' '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'\n",
            root = root.display()
        );
        script(&bin.join(PROGRAM), &cli);
        script(&bin.join("claude"), &cli);
        script(&root.join("shell"), "#!/bin/sh\nif [ \"$1\" = \"-lc\" ]; then shift; exec /bin/sh -c \"$1\"; fi\nexec /bin/sh \"$@\"\n");
        FarSide { root, home, bin, dir }
    }

    fn record(&self) -> PathBuf {
        self.home.join(format!(".claude/projects/-work/{SESSION}.jsonl"))
    }

    fn write(&self, lines: &[String]) {
        std::fs::write(self.record(), lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
    }

    fn launch(&self, program: PathBuf) -> SshLaunch {
        SshLaunch {
            program,
            target: Target::parse("devbox").unwrap(),
            mux: Mux::Shared("/tmp/mc-ssh-test".into()),
            dir: self.dir.to_string_lossy().into_owned(),
            local: self.root.clone(),
        }
    }

    /// The far side's script run here as its `/bin/sh` would: the variable the CLI got, and what the script itself wrote out.
    fn run(&self, script: &str) -> (String, String) {
        let _ = std::fs::remove_file(self.root.join("variable"));
        #[allow(clippy::disallowed_methods, reason = "a check runs the far side's script as its /bin/sh would")]
        let mut command = std::process::Command::new("/bin/sh");
        command.arg("-c").arg(script).env_clear().stdin(std::process::Stdio::null());
        command.env("HOME", &self.home).env("SHELL", self.root.join("shell")).env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()));
        let output = command.output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let variable = std::fs::read_to_string(self.root.join("variable")).unwrap_or_default();
        (variable, String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[test]
fn the_kind_of_the_record_line_is_its_first_member() {
    let continued = Continued { record: "a.jsonl", line: RECORD_LINE, variable: ENV, at: 0, settings: "", settings_found: "{}" };
    assert_eq!(continued.kind(), "\"type\":\"repl-mode\"");
    assert!(RECORD_LINE.starts_with(continued.kind()));
    assert_eq!(Continued { line: "plain", ..continued }.kind(), "plain");
}

#[test]
fn the_far_side_follows_the_newest_repl_mode_line_as_this_computer_does() {
    let far = FarSide::new("code-mode-far-newest");
    let launch = far.launch("/usr/bin/ssh".into());
    let args: Vec<String> = ["--print", "--resume", SESSION].map(String::from).to_vec();
    let script = launch.continuing_script(PROGRAM, &args, &BTreeMap::new(), SESSION).unwrap();
    let cases: [(&str, Vec<String>, bool); 6] = [
        ("on throughout", vec![said(Some(true)), user("go"), said(Some(true))], true),
        ("turned off last", vec![said(Some(true)), user("go"), said(Some(false)), user("more")], false),
        ("off, then on", vec![said(Some(false)), said(Some(true)), user("go")], true),
        ("a line without the value last", vec![said(Some(true)), said(None)], false),
        ("only words about it", vec![user(r#"is "type":"repl-mode","replMode":true a line?"#)], false),
        ("never", vec![user("go")], false),
    ];
    for (name, lines, on) in cases {
        far.write(&lines);
        assert_eq!(ran_in_code_mode(&far.record()), on, "{name}: this computer's reading");
        let (variable, out) = far.run(&script);
        assert_eq!(variable, if on { "1" } else { "0" }, "{name}");
        let told = out.lines().filter(|line| *line == CONTINUED_TOLD).count();
        assert_eq!(told, usize::from(on), "{name}: told only when on: {out:?}");
    }
    std::fs::remove_dir_all(&far.root).unwrap();
}

/// A whole run through a stand-in `ssh`: the pane is told once in the app's words, and never sees the far side's own line.
#[tokio::test(flavor = "multi_thread")]
async fn an_ssh_pane_is_told_once_that_its_session_continues_in_code_mode() {
    common::korean();
    let far = FarSide::new("code-mode-far-told");
    far.write(&[said(Some(true)), user("go"), said(Some(true))]);
    let ssh = far.root.join("ssh");
    script(
        &ssh,
        &format!(
            "#!/bin/sh\nwhile [ \"$#\" -gt 0 ]; do if [ \"$1\" = \"--\" ]; then shift; break; fi; shift; done\nshift\n\
             exec /usr/bin/env -i SHELL='{root}/shell' PATH='{bin}':/usr/bin:/bin HOME='{home}' /bin/sh -c \"$1\"\n",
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
    let launch = far.launch(ssh.clone());
    options.ssh = Some(Arc::new(move |workspace: &Workspace| {
        let reference = workspace.ssh.clone().ok_or("not ssh")?;
        Ok(SshLaunch { dir: reference.dir, local: local.clone(), ..launch.clone() })
    }));
    let manager = RunManager::new(common::absent_catalog(), options);
    let words = mighty_run::strings::get("run.notice.codeModeContinued");
    let count = |pane: &str, text: &str| {
        let events = events.lock().unwrap();
        let entries = events.iter().filter(|event| event.session_id == pane).filter_map(|event| event.entry.as_ref());
        entries.filter(|entry| entry.text().contains(text)).count()
    };
    let run = async |pane: &str, session: Option<&str>| {
        let request =
            StartRunRequest { resume_id: session.map(str::to_string), ..StartRunRequest::new(pane, workspace.id(), "claude", "go on") };
        manager.start(request).await.unwrap();
        common::until(|| !manager.is_running(pane), 30_000, "the run ends").await;
        std::fs::read_to_string(far.root.join("variable")).unwrap_or_default()
    };

    assert_eq!(run("one", Some(SESSION)).await, "1", "{:?}", events.lock().unwrap());
    assert_eq!(count("one", &words), 1, "{:?}", events.lock().unwrap());
    assert_eq!(run("one", Some(SESSION)).await, "1");
    assert_eq!(count("one", &words), 1, "not at every turn");
    assert_eq!(count("one", CONTINUED_TOLD), 0, "the far side's own line never reaches the pane");

    // The session turned Code Mode off last: the run starts without it and nothing is said.
    far.write(&[said(Some(true)), said(Some(false))]);
    assert_eq!(run("two", Some(SESSION)).await, "0");
    assert_eq!((count("two", &words), count("two", CONTINUED_TOLD)), (0, 0));

    manager.dispose().await;
    common::remove_when_free(&far.root).await;
}
