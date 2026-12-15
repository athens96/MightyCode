//! MC-406. Read the same installation as Settings, even if it has changed since
//! the components tab was opened. The probe never starts a shell, npm or Node.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mighty_tools::setup::{SetupPlatform, computer_use};

use crate::host::Host;

#[derive(Debug)]
pub(crate) struct Runtime {
    pub(crate) node: PathBuf,
    pub(crate) playwright: PathBuf,
    pub(crate) browser: PathBuf,
}

pub(crate) fn resolve(host: &Host) -> Result<Runtime, &'static str> {
    if host.smoke.is_some() || host.runs().is_none() {
        return Err("unavailable");
    }
    probe(&super::environment(host))
}

pub(crate) fn probe(env: &BTreeMap<String, String>) -> Result<Runtime, &'static str> {
    let platform = SetupPlatform::of(crate::platform::profile().os);
    let env = computer_use::probe_environment(platform, env);
    let playwright = playwright(&crate::platform::cli_copies("playwright-cli", &env), platform).ok_or("playwright")?;
    let node = crate::platform::cli_copies("node", &env)
        .into_iter()
        .map(PathBuf::from)
        .find(|path| global_command(path) && (!cfg!(windows) || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))))
        .ok_or("node")?;
    let browser = browser(&env).ok_or("browser")?;
    Ok(Runtime { node, playwright, browser })
}

#[cfg(target_os = "macos")]
fn browser(env: &BTreeMap<String, String>) -> Option<PathBuf> {
    // Never accept the pane's browser override or fall back to regular Chrome.
    crate::verify::browser::chrome_for_testing(&super::home_folder(env)?)
}

#[cfg(windows)]
fn browser(env: &BTreeMap<String, String>) -> Option<PathBuf> {
    use mighty_delegation::verify::{browser_candidates, find_browser};
    let roots: Vec<_> = ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"]
        .into_iter()
        .filter_map(|key| mighty_tools::setup::windows::variable(env, key))
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect();
    find_browser(&browser_candidates("windows", None, &roots), Path::is_file).map(|(_, path)| path)
}

// The host CLI search already excludes relative PATH entries and, on macOS,
// non-executable files. Never take a project's npm scripts from node_modules/.bin.
pub(super) fn global_command(path: &Path) -> bool {
    let local = |path: &Path| path.iter().any(|part| part == ".." || part.eq_ignore_ascii_case("node_modules"));
    if !path.is_absolute() || local(path) || !path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
        return false;
    }
    // Check the real folder too. npm's global CLI itself is normally a link into node_modules.
    let Some(folder) = path.parent().and_then(|p| p.canonicalize().ok()) else { return false };
    !local(&folder) && std::env::current_dir().and_then(|cwd| cwd.canonicalize()).is_ok_and(|cwd| cwd != folder)
}

pub(super) fn playwright(copies: &[String], platform: SetupPlatform) -> Option<PathBuf> {
    copies.iter().find_map(|copy| package(Path::new(copy), platform))
}

fn package(command: &Path, platform: SetupPlatform) -> Option<PathBuf> {
    if !global_command(command) {
        return None;
    }
    let cli = match platform {
        // npm links prefix/bin/playwright-cli to the script in its global package.
        SetupPlatform::MacOS => {
            let script = command.canonicalize().ok()?;
            if !script.ends_with("lib/node_modules/@playwright/cli/playwright-cli.js") {
                return None;
            }
            script.parent()?.to_path_buf()
        }
        // Windows installs .cmd shims beside node_modules. Never execute or parse the shim.
        SetupPlatform::Windows => command.parent()?.join("node_modules/@playwright/cli"),
    };
    let modules = cli.join("node_modules");
    let playwright = modules.join("playwright");
    (installed(&cli, "@playwright/cli", "playwright-cli.js")
        && installed(&playwright, "playwright", "index.js")
        && installed(&modules.join("playwright-core"), "playwright-core", "index.js"))
    .then_some(playwright)
}

fn installed(directory: &Path, name: &str, entry: &str) -> bool {
    let manifest = directory.join("package.json");
    if !manifest.metadata().is_ok_and(|m| m.is_file() && m.len() <= 64 * 1024)
        || !directory.join(entry).metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return false;
    }
    fs::read(manifest)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|json| json["name"] == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(PathBuf);

    impl Home {
        fn new() -> Self {
            let path = std::env::temp_dir().canonicalize().unwrap().join(format!("mighty web test {}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn install_cli(root: &Path) -> PathBuf {
        let cli = root.join("node_modules/@playwright/cli");
        write(&cli.join("package.json"), r#"{"name":"@playwright/cli"}"#);
        write(&cli.join("playwright-cli.js"), "throw Error('must not run')");
        for name in ["playwright", "playwright-core"] {
            let dir = cli.join("node_modules").join(name);
            write(&dir.join("package.json"), &format!(r#"{{"name":"{name}"}}"#));
            write(&dir.join("index.js"), "throw Error('must not run')");
        }
        cli
    }

    #[test]
    fn windows_npm_shim_needs_real_dependencies_at_the_same_prefix() {
        let home = Home::new();
        let prefix = home.0.join("AppData/Roaming/npm");
        let shim = prefix.join("playwright-cli.CMD");
        write(&shim, "exit /b 1");
        assert!(package(&shim, SetupPlatform::Windows).is_none());
        let cli = install_cli(&prefix);
        assert_eq!(package(&shim, SetupPlatform::Windows), Some(cli.join("node_modules/playwright")));
        write(&cli.join("node_modules/playwright-core/package.json"), r#"{"name":"unrelated"}"#);
        assert!(package(&shim, SetupPlatform::Windows).is_none());
        for path in [Path::new("playwright-cli.cmd"), Path::new("./node.exe"), &prefix.join("node_modules/.bin/node.exe")] {
            assert!(!global_command(path));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_finds_installer_folders_even_before_path_is_updated() {
        let home = Home::new();
        let roaming = home.0.join("AppData/Roaming");
        let programs = home.0.join("Program Files");
        let env =
            BTreeMap::from([("AppData".into(), roaming.display().to_string()), ("PROGRAMFILES".into(), programs.display().to_string())]);
        let cli = install_cli(&roaming.join("npm"));
        write(&roaming.join("npm/playwright-cli.cmd"), "exit /b 1");
        write(&programs.join("nodejs/node.cmd"), "exit /b 1");
        assert_eq!(probe(&env).unwrap_err(), "node", "a batch shim cannot run the Node worker directly");
        let node = programs.join("nodejs/node.exe");
        write(&node, "node");
        assert_eq!(probe(&env).unwrap_err(), "browser");
        let browser = programs.join("Microsoft/Edge/Application/msedge.exe");
        write(&browser, "edge");
        let runtime = probe(&env).unwrap();
        assert_eq!(runtime.node.canonicalize().unwrap(), node.canonicalize().unwrap());
        assert_eq!(runtime.browser, browser);
        assert_eq!(runtime.playwright, cli.join("node_modules/playwright"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires npm_config_prefix with @playwright/cli and MIGHTY_CHROME_FOR_TESTING"]
    fn installed_npm_cli_resolves_its_own_playwright_and_the_testing_browser() {
        let prefix = PathBuf::from(std::env::var_os("npm_config_prefix").unwrap());
        let expected = prefix.join("lib/node_modules/@playwright/cli/node_modules/playwright").canonicalize().unwrap();
        let env = BTreeMap::from([
            ("HOME".into(), std::env::var("HOME").unwrap()),
            ("PATH".into(), std::env::var("PATH").unwrap()),
            ("npm_config_prefix".into(), prefix.display().to_string()),
        ]);
        let runtime = probe(&env).unwrap();
        assert_eq!(runtime.playwright, expected);
        assert_eq!(runtime.browser, PathBuf::from(std::env::var_os("MIGHTY_CHROME_FOR_TESTING").unwrap()));
        assert!(runtime.node.is_absolute());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_rechecks_tools_without_executing_them_or_requiring_skill_copies() {
        use std::os::unix::fs::symlink;

        let home = Home::new();
        let bin = home.0.join("npm/bin");
        let marker = home.0.join("ran");
        let executable = |file: &Path| {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::copy("/usr/bin/true", file).unwrap();
            fs::write(file, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        };
        let local = home.0.join("project/node_modules/.bin");
        executable(&local.join("node"));
        let alias = home.0.join("path-link");
        symlink(&local, &alias).unwrap();
        let env = BTreeMap::from([
            ("HOME".into(), home.0.display().to_string()),
            ("PATH".into(), format!(".:node_modules/.bin:{}:{}:{}", local.display(), alias.display(), bin.display())),
            ("MIGHTY_CHROME_FOR_TESTING".into(), "/usr/bin/true".into()),
        ]);
        executable(&bin.join("npm"));
        assert_eq!(probe(&env).unwrap_err(), "playwright");
        let cli = install_cli(&home.0.join("npm/lib"));
        let script = cli.join("playwright-cli.js");
        executable(&script);
        symlink(&script, bin.join("playwright-cli")).unwrap();
        write(&bin.join("node"), "not executable");
        assert_eq!(probe(&env).unwrap_err(), "node");
        executable(&bin.join("node"));
        assert_eq!(probe(&env).unwrap_err(), "browser");
        let app = home.0.join(".agent-browser/browsers/chrome-123.0.0.0/Google Chrome for Testing.app/Contents");
        let browser = app.join("MacOS/Google Chrome for Testing");
        executable(&browser);
        assert_eq!(probe(&env).unwrap_err(), "browser", "an incomplete browser is unusable");
        write(&app.join("Info.plist"), "complete");
        let runtime = probe(&env).unwrap();
        assert_eq!(runtime.node, bin.join("node"));
        assert_eq!(runtime.browser, browser);
        assert_eq!(runtime.playwright, cli.join("node_modules/playwright"));
        fs::remove_file(runtime.playwright.join("index.js")).unwrap();
        assert_eq!(probe(&env).unwrap_err(), "playwright");
        assert!(!marker.exists());
    }
}
