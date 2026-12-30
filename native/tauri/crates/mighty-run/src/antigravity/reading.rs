//! MC-575: what the app starts `agy` for only to read something (its quota, its model list, whether it is signed in).
//!
//! agy loads the person's MCP servers on every start, also for `agy usage` and `agy models`, and has no switch, setting or folder variable
//! to leave them out (1.6.6). A server reached through `npx mcp-remote` with no saved sign-in then opens the browser, and agy is gone a few
//! seconds later with the port the sign-in answers to: the page ends in an error and comes back at the next read. So on the Mac such a read
//! runs where it may start no other program than itself and the keychain's tool (its own sign-in); its settings and network stay as they
//! are. A run of the agent is not touched: it needs its servers, and lives long enough to sign in.

use std::io::Read;
use std::path::Path;

use crate::sandbox::{SANDBOX_EXEC, profile};

/// The keychain's command line tool, which agy may read its own sign-in with.
const KEYCHAIN_TOOL: &str = "/usr/bin/security";

/// `binary` with `arguments`, started so that it can start no helper. Unchanged where that cannot be done: off the Mac, without
/// `sandbox-exec`, or for an `agy` that is a script (it has to start the real one).
pub fn alone(binary: &str, arguments: Vec<String>) -> (String, Vec<String>) {
    if !cfg!(target_os = "macos") || !Path::new(SANDBOX_EXEC).is_file() {
        return (binary.to_string(), arguments);
    }
    let Some(profile) = profile_text(Path::new(binary)) else { return (binary.to_string(), arguments) };
    let mut all = vec!["-p".to_string(), profile, binary.to_string()];
    all.extend(arguments);
    (SANDBOX_EXEC.to_string(), all)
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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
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
        for binary in ["/bin/zsh", link.to_str().unwrap()] {
            // Without the wrapping the helper runs: the check below can fail.
            assert!(std::process::Command::new(binary).args(["-fc", &script]).output().unwrap().status.success());
            assert!(opened.exists(), "{binary}: the helper runs in a plain start");
            std::fs::remove_file(&opened).unwrap();

            let (program, arguments) = alone(binary, words(&["-fc", &script]));
            assert_eq!(program, SANDBOX_EXEC);
            let output = std::process::Command::new(program).args(arguments).output().unwrap();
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
            assert_eq!(alone(binary, words(&["models"])), (binary.to_string(), words(&["models"])));
        }
    }
}
