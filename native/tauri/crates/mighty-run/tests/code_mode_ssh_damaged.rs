//! MC-219: a record a crash left damaged (zeroed bytes, a last line cut short) is read on an SSH machine as on this computer.
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;

use mighty_core::ssh::{Mux, Target};
use mighty_run::code_mode::{ENV, ran_in_code_mode};
use mighty_run::ssh::SshLaunch;

const SESSION: &str = "bbd103dc-ad9a-4eeb-9986-e5116246a307";
const ON: &str = r#"{"type":"repl-mode","replMode":true,"sessionId":"x"}"#;
const USER: &str = r#"{"type":"user","message":{"role":"user","content":"go"}}"#;

fn decide(name: &str, record: &[u8]) -> (bool, String) {
    let root = common::temp(name);
    let (home, bin) = (root.join("home"), root.join("bin"));
    for folder in [&bin, &root.join("work"), &home.join(".claude/projects/-work")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let script = |path: std::path::PathBuf, text: String| {
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    };
    script(bin.join("far-cli"), format!("#!/bin/sh\nprintf '%s' \"${{{ENV}-unset}}\" > '{}/variable'\n", root.display()));
    script(root.join("shell"), "#!/bin/sh\nshift\nexec /bin/sh -c \"$1\"\n".into());
    let file = home.join(format!(".claude/projects/-work/{SESSION}.jsonl"));
    std::fs::write(&file, record).unwrap();
    let launch = SshLaunch {
        program: "/usr/bin/ssh".into(),
        target: Target::parse("devbox").unwrap(),
        mux: Mux::Shared("/tmp/mc-ssh-test".into()),
        dir: root.join("work").to_string_lossy().into_owned(),
        local: root.clone(),
    };
    let args: Vec<String> = ["--print", "--resume", SESSION].map(String::from).to_vec();
    let text = launch.continuing_script("far-cli", &args, &BTreeMap::new(), SESSION).unwrap();
    #[allow(clippy::disallowed_methods, reason = "runs the far side's script as its /bin/sh would")]
    let output = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(&text)
        .env_clear()
        .env("HOME", &home)
        .env("SHELL", root.join("shell"))
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    assert!(output.status.success());
    let result = (ran_in_code_mode(&file), std::fs::read_to_string(root.join("variable")).unwrap());
    std::fs::remove_dir_all(&root).unwrap();
    result
}

#[test]
fn a_record_with_zeroed_bytes_still_continues_in_code_mode() {
    let mut record = format!("{ON}\n{USER}\n").into_bytes();
    record.extend([0u8; 512]);
    record.extend(format!("\n{USER}\n{ON}\n{USER}\n").into_bytes());
    assert_eq!(decide("zeroed", &record), (true, "1".into()));
}

#[test]
fn a_record_whose_last_line_was_cut_still_continues_in_code_mode() {
    let record = format!("{ON}\n{USER}\n{ON}\n{USER}\n{}", &ON[..30]);
    assert_eq!(decide("cut", record.as_bytes()), (true, "1".into()));
}

#[test]
fn control_a_whole_record() {
    assert_eq!(decide("whole", format!("{ON}\n{USER}\n").as_bytes()), (true, "1".into()));
}
