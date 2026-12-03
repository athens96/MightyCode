//! Performance review of MC-219: the far side finds a long record's newest `repl-mode` line in the record's end, so continuing a long
//! Code Mode session does not read all of it before the CLI starts. The whole record is read only when its end holds no such line.
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use mighty_core::ssh::{Mux, Target};
use mighty_run::code_mode::ENV;
use mighty_run::ssh::SshLaunch;

const SESSION: &str = "bbd103dc-ad9a-4eeb-9986-e5116246a308";
const PROGRAM: &str = "mighty-far-cli";
/// How much of a record's end the far side reads first.
const END: usize = 1024 * 1024;

fn script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

fn said(on: bool) -> String {
    format!("{{\"type\":\"repl-mode\",\"replMode\":{on},\"sessionId\":\"{SESSION}\"}}\n")
}

/// Other lines of a session, `bytes` long at least.
fn talk(bytes: usize) -> String {
    let line = format!("{{\"type\":\"assistant\",\"text\":\"{}\"}}\n", "가나다 abc ".repeat(60));
    line.repeat(bytes / line.len() + 1)
}

/// The far side's decision for `record`: the variable its CLI started with, and how many times a `grep` was given the record itself.
fn decide(name: &str, record: &str) -> (String, usize) {
    let root: PathBuf = common::temp(name);
    let (home, bin) = (root.join("home"), root.join("bin"));
    let projects = home.join(".claude/projects/-work");
    for folder in [&bin, &root.join("work"), &projects] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(projects.join(format!("{SESSION}.jsonl")), record).unwrap();
    script(&bin.join(PROGRAM), &format!("#!/bin/sh\nprintf '%s' \"${{{ENV}-unset}}\" > '{}/variable'\n", root.display()));
    script(&root.join("shell"), "#!/bin/sh\nif [ \"$1\" = \"-lc\" ]; then shift; exec /bin/sh -c \"$1\"; fi\nexec /bin/sh \"$@\"\n");
    // The machine's own grep, its last argument written down first.
    let grep = format!(
        "#!/bin/sh\nfor last; do :; done\nprintf '%s\\n' \"$last\" >> '{}/greps'\nPATH=/usr/bin:/bin exec grep \"$@\"\n",
        root.display()
    );
    script(&bin.join("grep"), &grep);
    let launch = SshLaunch {
        program: "/usr/bin/ssh".into(),
        target: Target::parse("devbox").unwrap(),
        mux: Mux::Shared("/tmp/mc-ssh-test".into()),
        dir: root.join("work").to_string_lossy().into_owned(),
        local: root.clone(),
    };
    let args: Vec<String> = ["--print", "--resume", SESSION].map(String::from).to_vec();
    let text = launch.continuing_script(PROGRAM, &args, &BTreeMap::new(), SESSION).unwrap();
    #[allow(clippy::disallowed_methods, reason = "a check runs the far side's script as its /bin/sh would")]
    let mut command = std::process::Command::new("/bin/sh");
    command.arg("-c").arg(&text).env_clear().stdin(std::process::Stdio::null());
    command.env("HOME", &home).env("SHELL", root.join("shell")).env("PATH", format!("{}:/usr/bin:/bin", bin.display()));
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let variable = std::fs::read_to_string(root.join("variable")).unwrap();
    let greps = std::fs::read_to_string(root.join("greps")).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    (variable, greps.lines().filter(|last| last.ends_with(".jsonl")).count())
}

#[test]
fn a_long_records_newest_line_is_found_in_its_end() {
    // The one `grep` given the record is the first, which stops at the first line found.
    let record = [said(true), talk(3 * END), said(false), said(true), talk(4096)].concat();
    assert_eq!(decide("code-mode-far-long-on", &record), ("1".into(), 1));
    let record = [said(true), talk(3 * END), said(true), said(false), talk(4096)].concat();
    assert_eq!(decide("code-mode-far-long-off", &record), ("0".into(), 1));
}

#[test]
fn a_newest_line_before_the_end_is_still_found() {
    let record = [said(false), said(true), talk(2 * END)].concat();
    assert_eq!(decide("code-mode-far-long-early-on", &record).0, "1");
    let record = [said(true), said(false), talk(2 * END)].concat();
    assert_eq!(decide("code-mode-far-long-early-off", &record).0, "0");
    // A record of that one line.
    assert_eq!(decide("code-mode-far-long-short", &said(true)).0, "1");
}

#[test]
fn a_line_cut_by_the_ends_edge_is_no_line_of_the_record() {
    // The end begins exactly at an object inside a tool's input: it must not read as the record's own line.
    let inner = "{\"type\":\"repl-mode\",\"replMode\":false}}\n";
    let mut after = inner.to_string();
    while after.len() < END - 2000 {
        after.push_str(&talk(1));
    }
    after.push_str(&format!(
        "{{\"type\":\"user\",\"text\":\"{}\"}}\n",
        "x".repeat(END - after.len() - "{\"type\":\"user\",\"text\":\"\"}\n".len())
    ));
    assert_eq!(after.len(), END);
    let record = [said(true), talk(END), "{\"type\":\"assistant\",\"input\":".to_string(), after].concat();
    assert_eq!(decide("code-mode-far-long-cut", &record).0, "1");
}
