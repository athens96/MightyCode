//! MC-575: what the app starts `agy` for only to read something (its quota, its model list, whether it is signed in).
//!
//! agy loads the person's MCP servers on every start, also for `agy usage` and `agy models`, and has no switch, setting or folder variable
//! to leave them out (1.6.6). A server reached through `npx mcp-remote` with no saved sign-in then opens the browser, and agy is gone a few
//! seconds later with the port the sign-in answers to: the page ends in an error and comes back at the next read. So on the Mac such a read
//! runs where it may start no other program than itself and the keychain's tool (its own sign-in); its settings and network stay as they
//! are. A run of the agent is not touched: it needs its servers, and lives long enough to sign in.
//!
//! MC-600: OpenCode's reads are the same (`opencode models` and `opencode auth list` start the MCP servers, 2.7.0). On Windows the read's
//! job holds no more processes than the CLI itself needs ([`own_processes`]), so a server never runs and shows no window. Where a read
//! held so fails, [`read`] asks once more as before.
//!
//! MC-604: no answer of agy's here depends on the folder it is asked in, so it is asked in an empty one of its own ([`Neutral`]), never in
//! a workspace.

use std::collections::HashMap;
use std::future::Future;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::sandbox::{SANDBOX_EXEC, profile};

/// The keychain's command line tool, which agy may read its own sign-in with.
const KEYCHAIN_TOOL: &str = "/usr/bin/security";

/// A new, empty folder a read runs in, removed with it.
pub struct Neutral(PathBuf);

impl Neutral {
    pub fn new() -> std::io::Result<Neutral> {
        let folder = std::env::temp_dir().join(format!("mighty-read-{}", mighty_core::wire::new_id()));
        std::fs::create_dir(&folder)?;
        Ok(Neutral(folder))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Neutral {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How a read starts its CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub binary: String,
    pub arguments: Vec<String>,
    /// `SpawnRequest::process_limit`.
    pub process_limit: Option<u32>,
}

/// What a read came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Read,
    /// The CLI's own words that it is signed out.
    SignedOut,
    Failed,
}

/// The processes `provider`'s CLI is made of while it reads: agy is one; OpenCode starts itself again as its server
/// (`opencode serve --stdio`). None: a CLI whose reads start nothing else, and run as they are.
fn own_processes(provider: &str) -> Option<u32> {
    match provider {
        "gemini" => Some(1),
        "opencode" => Some(2),
        _ => None,
    }
}

/// Whether the reads of a binary (by what they read) work without helpers: true once one did, false once only a plain start did.
fn verdicts() -> &'static Mutex<HashMap<(String, &'static str), bool>> {
    static VERDICTS: OnceLock<Mutex<HashMap<(String, &'static str), bool>>> = OnceLock::new();
    VERDICTS.get_or_init(Mutex::default)
}

/// Reads `what` with `run`, started so that it can start no helper ([`alone`]). While no such read of this binary has worked yet, one
/// that fails is asked again as a plain start, so a CLI that needs a helper is still read; which of the two works is kept until the app
/// ends. On the Mac agy is never asked again: that would open the browser (MC-575).
pub async fn read<T, F: Future<Output = T>>(
    provider: &str,
    what: &'static str,
    binary: &str,
    arguments: Vec<String>,
    run: impl Fn(Start) -> F,
    answer: impl Fn(&T) -> Answer,
) -> T {
    let plain = Start { binary: binary.to_string(), arguments, process_limit: None };
    let Some(alone) = alone(provider, &plain) else { return run(plain).await };
    let again = provider != "gemini" || alone.process_limit.is_some();
    settle((binary.to_string(), what), alone, plain, again, run, answer).await
}

async fn settle<T, F: Future<Output = T>>(
    key: (String, &'static str),
    alone: Start,
    plain: Start,
    again: bool,
    run: impl Fn(Start) -> F,
    answer: impl Fn(&T) -> Answer,
) -> T {
    let keep = |works: bool| verdicts().lock().unwrap_or_else(PoisonError::into_inner).insert(key.clone(), works);
    let known = verdicts().lock().unwrap_or_else(PoisonError::into_inner).get(&key).copied();
    if known == Some(false) {
        return run(plain).await;
    }
    let first = run(alone).await;
    let said = answer(&first);
    if said == Answer::Read {
        keep(true);
    }
    if said == Answer::Read || known == Some(true) || !again {
        return first;
    }
    let second = run(plain).await;
    match (said, answer(&second)) {
        (_, Answer::Read) => _ = keep(false),
        // Signed out either way: the missing helpers were not why.
        (Answer::SignedOut, Answer::SignedOut) => _ = keep(true),
        _ => {}
    }
    second
}

/// `plain` started so that it can start no helper, or None where that cannot be done: a provider that needs none of this, off the Mac and
/// Windows, without `sandbox-exec`, or for a script (it has to start the real program) whose program is not known for certain.
fn alone(provider: &str, plain: &Start) -> Option<Start> {
    let processes = own_processes(provider)?;
    if cfg!(windows) {
        let binary = windows_program(Path::new(&plain.binary))?;
        return Some(Start { binary, arguments: plain.arguments.clone(), process_limit: Some(processes) });
    }
    if !cfg!(target_os = "macos") || !Path::new(SANDBOX_EXEC).is_file() {
        return None;
    }
    let profile = profile_text(Path::new(&plain.binary))?;
    let mut all = vec!["-p".to_string(), profile, plain.binary.clone()];
    all.extend(plain.arguments.iter().cloned());
    Some(Start { binary: SANDBOX_EXEC.to_string(), arguments: all, process_limit: None })
}

/// The profile for `binary`: everything as usual but starting a program. None for a file that is not a Mac program, or a path a profile
/// cannot hold.
fn profile_text(binary: &Path) -> Option<String> {
    let real = std::fs::canonicalize(binary).ok()?;
    if !mac_program(&real) {
        return None;
    }
    let mut allowed = vec![profile::literal(binary).ok()?, profile::literal(&real).ok()?, profile::literal(Path::new(KEYCHAIN_TOOL)).ok()?];
    allowed.dedup();
    Some(format!("(version 1)\n(allow default)\n(deny process-exec*)\n(allow process-exec* {})\n", allowed.join(" ")))
}

/// The file starts as a Mach-O program does (one architecture, or several in one file).
fn mac_program(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut magic)).is_ok()
        && matches!(magic, [0xCF, 0xFA, 0xED, 0xFE] | [0xCA, 0xFE, 0xBA, 0xBE] | [0xCA, 0xFE, 0xBA, 0xBF])
}

/// The .exe that `binary` is, or that the batch file `binary` does nothing but start ([`shim_target`]).
fn windows_program(binary: &Path) -> Option<String> {
    let batch = binary.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let program = if batch {
        let text = std::fs::read(binary).ok().filter(|bytes| bytes.len() <= 4096).and_then(|bytes| String::from_utf8(bytes).ok())?;
        shim_target(&text, &binary.parent()?.to_string_lossy())?
    } else {
        binary.to_string_lossy().into_owned()
    };
    let mut magic = [0u8; 2];
    let read = std::fs::File::open(&program).and_then(|mut file| file.read_exact(&mut magic));
    (read.is_ok() && magic == *b"MZ").then_some(program)
}

/// The full path of the .exe a batch file in `folder` hands all its arguments to, when that is all it does: npm's shim of a program, or
/// one line `"C:\…\x.exe" %*`. None for anything else.
fn shim_target(text: &str, folder: &str) -> Option<String> {
    // The lines npm's cmd-shim writes around the start; they only work out the shim's own folder.
    const AROUND: [&str; 8] = ["echo off", "goto start", ":find_dp0", "set dp0=%~dp0", "exit /b", ":start", "setlocal", "call :find_dp0"];
    let mut starts = text.lines().map(|line| line.trim().trim_start_matches('@').trim()).filter(|line| {
        let lower = line.to_lowercase();
        !(lower.is_empty() || lower.starts_with("rem ") || lower.starts_with("::") || AROUND.contains(&lower.as_str()))
    });
    let (start, None) = (starts.next()?, starts.next()) else { return None };
    let (program, rest) = start.strip_prefix('"')?.split_once('"')?;
    if rest.trim() != "%*" || !program.to_lowercase().ends_with(".exe") {
        return None;
    }
    let folder = folder.trim_end_matches('\\');
    let program = match program.strip_prefix(r"%dp0%\").or_else(|| program.strip_prefix("%~dp0")) {
        Some(inside) => format!(r"{folder}\{}", inside.trim_start_matches('\\')),
        None => program.to_string(),
    };
    let full = matches!(program.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic());
    (full && !program.contains('%')).then_some(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NPM: &str = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\"%dp0%\\node_modules\\@opencode\\cli\\bin\\opencode.exe\"   %*\r\n";

    #[test]
    fn a_shim_that_only_starts_a_program_names_it() {
        let folder = r"C:\Users\u\AppData\Roaming\npm";
        assert_eq!(shim_target(NPM, folder).unwrap(), format!(r"{folder}\node_modules\@opencode\cli\bin\opencode.exe"));
        assert_eq!(shim_target("@\"%~dp0agy.exe\" %*", r"C:\tools\").as_deref(), Some(r"C:\tools\agy.exe"));
        let scoop = "@rem C:\\agy\\agy.exe\r\n@\"C:\\agy\\agy.exe\" %*\r\n";
        assert_eq!(shim_target(scoop, folder).as_deref(), Some(r"C:\agy\agy.exe"));
    }

    #[test]
    fn a_shim_that_does_more_or_is_unclear_names_nothing() {
        let node = "@ECHO off\r\nSETLOCAL\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n)\r\n\"%_prog%\" \"%dp0%\\cli.js\" %*\r\n";
        for text in [
            "",
            node,
            "@set KEY=1\r\n@\"C:\\agy\\agy.exe\" %*",
            "@\"C:\\agy\\agy.exe\" --profile x %*",
            "@\"C:\\agy\\agy.exe\"",
            "@\"C:\\agy\\agy.exe\" %* & start calc",
            "@\"C:\\agy\\other.cmd\" %*",
            "@\"%LOCALAPPDATA%\\agy\\agy.exe\" %*",
            "@\"agy.exe\" %*",
            "@agy.exe %*",
        ] {
            assert_eq!(shim_target(text, r"C:\npm"), None, "{text}");
        }
    }

    #[test]
    fn a_windows_program_is_an_exe_or_what_a_shim_starts() {
        let folder = tempfile::tempdir().unwrap();
        let (exe, text, shim) = (folder.path().join("agy.exe"), folder.path().join("not.exe"), folder.path().join("agy.cmd"));
        std::fs::write(&exe, b"MZ\x90\x00").unwrap();
        std::fs::write(&text, "x").unwrap();
        assert_eq!(windows_program(&exe).as_deref(), exe.to_str());
        assert_eq!(windows_program(&text), None, "not a program");
        assert_eq!(windows_program(&shim), None, "no file");
        std::fs::write(&shim, "@node agy.js %*").unwrap();
        assert_eq!(windows_program(&shim), None, "a shim of something else");
    }

    /// Runs one read whose held start answers `alone` and whose plain start answers `plain`: the answer it gave and the starts it made.
    async fn ask(name: &str, again: bool, alone: Answer, plain: Answer) -> (Answer, Vec<Option<u32>>) {
        let starts = Mutex::new(vec![]);
        let start = |process_limit| Start { binary: name.into(), arguments: vec![], process_limit };
        let run = |start: Start| {
            starts.lock().unwrap().push(start.process_limit);
            async move { if start.process_limit.is_some() { alone } else { plain } }
        };
        let answer = settle((name.to_string(), "models"), start(Some(1)), start(None), again, run, |a| *a).await;
        (answer, starts.into_inner().unwrap())
    }

    #[tokio::test]
    async fn a_read_that_fails_without_helpers_is_asked_again_until_one_way_is_known_to_work() {
        use Answer::*;
        // It works without helpers: never a plain start, also when a later read fails.
        assert_eq!(ask("works", true, Read, Read).await, (Read, vec![Some(1)]));
        assert_eq!(ask("works", true, Failed, Read).await, (Failed, vec![Some(1)]));
        // It needs a helper: read by the plain start, and from then on by that alone.
        assert_eq!(ask("needs", true, Failed, Read).await, (Read, vec![Some(1), None]));
        assert_eq!(ask("needs", true, Failed, Read).await, (Read, vec![None]));
        // Signed out both ways is no fault of the missing helpers.
        assert_eq!(ask("out", true, SignedOut, SignedOut).await, (SignedOut, vec![Some(1), None]));
        assert_eq!(ask("out", true, SignedOut, SignedOut).await, (SignedOut, vec![Some(1)]));
        // Nothing is learnt while neither works (no network).
        assert_eq!(ask("offline", true, Failed, Failed).await, (Failed, vec![Some(1), None]));
        assert_eq!(ask("offline", true, Read, Read).await, (Read, vec![Some(1)]));
        // agy on the Mac is not asked again.
        assert_eq!(ask("mac", false, Failed, Read).await, (Failed, vec![Some(1)]));
    }

    #[test]
    fn only_the_clis_whose_reads_start_helpers_are_held() {
        assert_eq!((own_processes("gemini"), own_processes("opencode")), (Some(1), Some(2)));
        assert!(["claude", "codex", "pi", "hermes"].iter().all(|provider| own_processes(provider).is_none()));
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn start(binary: &str, list: &[&str]) -> Start {
        Start { binary: binary.into(), arguments: list.iter().map(|s| s.to_string()).collect(), process_limit: None }
    }

    #[test]
    #[allow(clippy::disallowed_methods)] // a test's own short-lived children
    fn a_read_runs_and_starts_no_helper() {
        if !Path::new(SANDBOX_EXEC).is_file() {
            mighty_test_skip::skipped!("sandbox-exec is not here");
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let opened = folder.path().join("opened");
        let helper = folder.path().join("npx");
        std::fs::write(&helper, format!("#!/bin/sh\n: > '{}'\n", opened.display())).unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let script = format!("echo read; '{}'; /usr/bin/touch '{}'; exit 0", helper.display(), opened.display());
        // A link to the program, as ~/.local/bin/agy can be one.
        let link = folder.path().join("agy");
        std::os::unix::fs::symlink("/bin/zsh", &link).unwrap();
        for (provider, binary) in [("gemini", "/bin/zsh"), ("gemini", link.to_str().unwrap()), ("opencode", "/bin/zsh")] {
            // Without the wrapping the helper runs: the check below can fail.
            assert!(std::process::Command::new(binary).args(["-fc", &script]).output().unwrap().status.success());
            assert!(opened.exists(), "{binary}: the helper runs in a plain start");
            std::fs::remove_file(&opened).unwrap();

            let held = alone(provider, &start(binary, &["-fc", &script])).unwrap();
            assert_eq!((held.binary.as_str(), held.process_limit), (SANDBOX_EXEC, None));
            let output = std::process::Command::new(held.binary).args(held.arguments).output().unwrap();
            assert!(output.status.success(), "{binary}: {}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8_lossy(&output.stdout), "read\n", "{binary}: what it reads still comes back");
            assert!(!opened.exists(), "{binary}: neither the helper nor another program was started");
        }
    }

    #[test]
    fn what_cannot_be_wrapped_starts_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("agy");
        std::fs::write(&script, "#!/bin/sh\nexec /opt/agy \"$@\"\n").unwrap();
        for binary in [script.to_str().unwrap(), "/nowhere/agy"] {
            assert_eq!(alone("gemini", &start(binary, &["models"])), None);
        }
        assert_eq!(alone("codex", &start("/bin/zsh", &["login", "status"])), None);
    }
}
