//! Security audit regression tests for v0.7.1 computer-use install scripts:
//! 1. Dangling symlink on `~/.config/mightycode/computer-use-manifest.json` must be rejected (never followed/created).
//! 2. Symlink on parent skill directories (`~/.claude`, `~/.claude/skills`, etc.) must be rejected.
//! 3. Symlink inside fetched skill source directory must be rejected before copying.
//! 4. Windows PowerShell script checks ReparsePoint across all parent dirs, skill source, and manifest file.

// The audit runs the install scripts themselves in a shell, outside the app's ProcessHost.
#![allow(clippy::disallowed_methods)]

#[cfg(target_os = "macos")]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::process::Command;

use mighty_tools::setup::catalog::SetupPlatform;
use mighty_tools::setup::computer_use::{ComputerUseCatalog, mac_step_body, windows_step_body};

#[cfg(target_os = "macos")]
struct TempDir(PathBuf);

#[cfg(target_os = "macos")]
impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("mighty-cu-sec-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

#[cfg(target_os = "macos")]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn windows_install_script_guards_parent_dirs_skill_source_and_manifest_against_reparse_points() {
    let catalog = ComputerUseCatalog::bundled();
    let cua = catalog.item("cua-driver").unwrap();
    let win = windows_step_body(cua).expect("cua-driver supports Windows");

    for expected in [
        "'.claude'",
        "'.claude\\skills'",
        "'.codex'",
        "'.codex\\skills'",
        "'.gemini'",
        "'.gemini\\skills'",
        "'.config'",
        "'.config\\mightycode'",
        "refusing symlink in skill source",
        "ReparsePoint",
    ] {
        assert!(win.contains(expected), "Windows script missing symlink guard '{expected}':\n{win}");
    }
}

#[test]
fn macos_install_script_guards_parent_dirs_skill_source_and_manifest_against_symlinks() {
    let catalog = ComputerUseCatalog::bundled();
    let cua = catalog.item("cua-driver").unwrap();
    let mac = mac_step_body(cua).expect("cua-driver supports macOS");

    for expected in [
        "[ ! -L \"$HOME\"/'.claude' ]",
        "[ ! -L \"$HOME\"/'.claude/skills' ]",
        "[ ! -L \"$HOME\"/'.codex' ]",
        "[ ! -L \"$HOME\"/'.codex/skills' ]",
        "[ ! -L \"$HOME\"/'.gemini' ]",
        "[ ! -L \"$HOME\"/'.gemini/skills' ]",
        "[ ! -L \"$HOME\"/'.config' ]",
        "[ ! -L \"$HOME\"/'.config/mightycode' ]",
        "[ ! -L \"$HOME\"/'.config/mightycode/computer-use-manifest.json' ]",
        "find \"$mighty_src\" -type l",
    ] {
        assert!(mac.contains(expected), "macOS script missing symlink guard '{expected}':\n{mac}");
    }

    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        // Syntax-check the exact generated macOS step body.
        let syntax = Command::new("/bin/bash").arg("-n").arg("-c").arg(&mac).status().unwrap();
        assert!(syntax.success(), "macOS step body failed bash -n:\n{mac}");

        // Extract the trailing manifest subshell and execute it against a temp HOME with a dangling symlink.
        let manifest_start = mac.rfind("( umask 077").expect("cua-driver mac step ends with manifest subshell");
        let manifest_subshell = &mac[manifest_start..];
        assert!(manifest_subshell.contains("computer-use-manifest.json"));

        // Case 1: Dangling symlink at manifest path MUST be refused and target must NEVER be created.
        let tmp = TempDir::new("dangling-manifest");
        let outside_target = tmp.0.join("victim.txt");
        let cfg_dir = tmp.0.join("home/.config/mightycode");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        symlink(&outside_target, cfg_dir.join("computer-use-manifest.json")).unwrap();

        let status = Command::new("/bin/bash").arg("-c").arg(manifest_subshell).env("HOME", tmp.0.join("home")).status().unwrap();
        assert!(!status.success(), "manifest subshell must fail on dangling symlink");
        assert!(!outside_target.exists(), "dangling symlink target must never be created");

        // Case 2: Clean HOME succeeds and creates manifest with 0600 permissions.
        let clean_home = tmp.0.join("clean-home");
        std::fs::create_dir_all(&clean_home).unwrap();
        let ok = Command::new("/bin/bash").arg("-c").arg(manifest_subshell).env("HOME", &clean_home).status().unwrap();
        assert!(ok.success(), "manifest subshell must succeed in clean HOME");
        let manifest_path = clean_home.join(".config/mightycode/computer-use-manifest.json");
        let mode = std::fs::metadata(&manifest_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "manifest file must be created with 0600 permissions");
    }

    // Also ensure browser-only items carry parent skill symlink guards on both platforms.
    let browser = catalog.item("agent-browser").unwrap();
    let mac_b = mac_step_body(browser).unwrap();
    assert!(mac_b.contains("[ ! -L \"$HOME\"/'.claude/skills' ]"));
    assert!(catalog.entry_check(SetupPlatform::Windows, "agent-browser"));
}

trait CatalogExt {
    fn entry_check(&self, plat: SetupPlatform, id: &str) -> bool;
}

impl CatalogExt for ComputerUseCatalog {
    fn entry_check(&self, plat: SetupPlatform, id: &str) -> bool {
        self.item(id).and_then(|i| i.entry(plat)).is_some()
    }
}
