//! MC-406. Read the same installation as Settings, even if it has changed since
//! the components tab was opened. The probe never starts a shell, npm or Node.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mighty_tools::setup::{SetupPlatform, SetupProbeState, computer_use};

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
    let playwright = playwright(&crate::platform::cli_copies("playwright-cli", &env), platform).map_err(|_| "playwright")?;
    let node = node(&env).ok_or("node")?;
    let browser = browser(&env).ok_or("browser")?;
    Ok(Runtime { node, playwright, browser })
}

fn node(env: &BTreeMap<String, String>) -> Option<PathBuf> {
    let mut unverified = None;
    for path in crate::platform::cli_copies("node", env).into_iter().map(PathBuf::from) {
        if !global_command(&path) || (cfg!(windows) && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))) {
            continue;
        }
        let Ok(program) = path.canonicalize() else { continue };
        if program != path && !global_command(&program) {
            continue;
        }
        match node_major(&program) {
            Some(20..) => return Some(path),
            Some(_) => continue,
            None if unverified.is_none() => unverified = Some(path),
            None => {}
        }
    }
    // Shims and some Windows distributions ship no headers. The worker checks
    // the actual Node version before loading the library.
    unverified
}

// Settings caches one version string across all PATH copies without recording
// which executable supplied it. Only trust a header from this binary's prefix.
fn node_major(program: &Path) -> Option<u32> {
    let folder = program.parent()?;
    let prefix = if cfg!(windows) {
        folder
    } else {
        if !program.ends_with("bin/node") {
            return None;
        }
        folder.parent()?
    };
    let header = prefix.join("include/node/node_version.h").canonicalize().ok()?;
    if !header.starts_with(prefix) {
        return None;
    }
    let text = read_small(&header)?;
    text.lines().find_map(|line| {
        let mut words = line.split_ascii_whitespace();
        if words.next()? == "#define" && words.next()? == "NODE_MAJOR_VERSION" {
            return words.next()?.parse().ok();
        }
        None
    })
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

pub(super) fn playwright(copies: &[String], platform: SetupPlatform) -> Result<PathBuf, SetupProbeState> {
    let catalog = computer_use::ComputerUseCatalog::bundled();
    let entry = catalog.item("playwright-cli").and_then(|item| item.entry(platform)).ok_or(SetupProbeState::Missing)?;
    let mut state = SetupProbeState::Missing;
    for copy in copies {
        let Some((library, manifest)) = package(Path::new(copy), platform) else { continue };
        state = entry.probe.package_version(manifest["version"].as_str());
        if state == SetupProbeState::Installed {
            return Ok(library);
        }
    }
    Err(state)
}

/// MC-414: agent-browser's catalog minimum, read from the package.json of each global npm copy (nothing is run).
/// None when one copy meets it, or when no copy is an npm package whose version can be read.
pub(super) fn agent_browser(copies: &[String], platform: SetupPlatform) -> Option<SetupProbeState> {
    let catalog = computer_use::ComputerUseCatalog::bundled();
    let entry = catalog.item("agent-browser").and_then(|item| item.entry(platform))?;
    let mut issue = None;
    for copy in copies {
        let command = Path::new(copy);
        if !global_command(command) {
            continue;
        }
        let folder = match platform {
            // npm links prefix/bin/agent-browser to the native binary in the package's bin folder.
            SetupPlatform::MacOS => {
                let Ok(binary) = command.canonicalize() else { continue };
                let Some(bin) = binary.parent().filter(|bin| bin.ends_with("node_modules/agent-browser/bin")) else { continue };
                bin.parent().map(Path::to_path_buf)
            }
            SetupPlatform::Windows => command.parent().map(|prefix| prefix.join("node_modules/agent-browser")),
        };
        let Some(manifest) = folder.and_then(|folder| read_small(&folder.join("package.json"))) else { continue };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&manifest) else { continue };
        if json["name"] != "agent-browser" {
            continue;
        }
        match entry.probe.package_version(json["version"].as_str()) {
            SetupProbeState::Installed => return None,
            state => issue = Some(state),
        }
    }
    issue
}

fn package(command: &Path, platform: SetupPlatform) -> Option<(PathBuf, serde_json::Value)> {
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
    let manifest = installed(&cli, "@playwright/cli", "playwright-cli.js")?;
    installed(&playwright, "playwright", "index.js")?;
    installed(&modules.join("playwright-core"), "playwright-core", "index.js")?;
    Some((playwright, manifest))
}

fn read_small(path: &Path) -> Option<String> {
    let info = path.metadata().ok()?;
    if !info.is_file() || info.len() > 64 * 1024 {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn installed(directory: &Path, name: &str, entry: &str) -> Option<serde_json::Value> {
    let script = directory.join(entry).metadata().ok()?;
    if !script.is_file() || script.len() == 0 {
        return None;
    }
    let manifest = read_small(&directory.join("package.json"))?;
    serde_json::from_str::<serde_json::Value>(&manifest).ok().filter(|json| json["name"] == name)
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
        write(&cli.join("package.json"), r#"{"name":"@playwright/cli","version":"0.1.26"}"#);
        write(&cli.join("playwright-cli.js"), "throw Error('must not run')");
        for name in ["playwright", "playwright-core"] {
            let dir = cli.join("node_modules").join(name);
            write(&dir.join("package.json"), &format!(r#"{{"name":"{name}"}}"#));
            write(&dir.join("index.js"), "throw Error('must not run')");
        }
        cli
    }

    #[test]
    fn only_supported_releases_of_the_cli_can_supply_playwright() {
        let home = Home::new();
        let shim = home.0.join("playwright-cli.cmd");
        write(&shim, "exit /b 1");
        let manifest = install_cli(&home.0).join("package.json");
        let copies = [shim.display().to_string()];
        for version in ["0.1.25", "0.1.26-beta.1", "0.1", "text 1.1.1", "0.01.26", "1.2.3.4", ""] {
            write(&manifest, &format!(r#"{{"name":"@playwright/cli","version":"{version}"}}"#));
            let issue = if version == "0.1.25" { SetupProbeState::Outdated } else { SetupProbeState::Unverified };
            assert_eq!(playwright(&copies, SetupPlatform::Windows).unwrap_err(), issue, "version {version:?}");
        }
        for version in ["0.1.26", "0.1.100", "0.2.0", "1.0.0"] {
            write(&manifest, &format!(r#"{{"name":"@playwright/cli","version":"{version}"}}"#));
            assert!(playwright(&copies, SetupPlatform::Windows).is_ok(), "rejected {version:?}");
        }
        write(&manifest, r#"{"name":"@playwright/cli"}"#);
        assert_eq!(playwright(&copies, SetupPlatform::Windows), Err(SetupProbeState::Unverified));
        let second = home.0.join("second npm");
        let second_cli = install_cli(&second);
        let second_shim = second.join("playwright-cli.cmd");
        write(&second_shim, "exit /b 1");
        let copies = [copies[0].clone(), second_shim.display().to_string()];
        assert_eq!(playwright(&copies, SetupPlatform::Windows), Ok(second_cli.join("node_modules/playwright")));
    }

    #[test]
    fn agent_browser_below_the_catalog_minimum_is_outdated() {
        let home = Home::new();
        let shim = home.0.join("agent-browser.cmd");
        write(&shim, "exit /b 1");
        let copies = [shim.display().to_string()];
        // No package beside the command: an install npm did not make keeps its earlier state.
        assert_eq!(agent_browser(&copies, SetupPlatform::Windows), None);
        let manifest = home.0.join("node_modules/agent-browser/package.json");
        for (version, state) in [
            ("0.45.0", Some(SetupProbeState::Outdated)),
            ("0.44.9", Some(SetupProbeState::Outdated)),
            ("text", Some(SetupProbeState::Unverified)),
            ("0.45.1", None),
            ("0.46.0", None),
        ] {
            write(&manifest, &format!(r#"{{"name":"agent-browser","version":"{version}"}}"#));
            assert_eq!(agent_browser(&copies, SetupPlatform::Windows), state, "version {version}");
        }
        write(&manifest, r#"{"name":"other","version":"0.1.0"}"#);
        assert_eq!(agent_browser(&copies, SetupPlatform::Windows), None);
    }

    #[cfg(unix)]
    #[test]
    fn agent_browser_on_a_mac_is_read_through_the_npm_link() {
        let home = Home::new();
        let package = home.0.join("lib/node_modules/agent-browser");
        write(&package.join("bin/agent-browser-darwin-arm64"), "binary");
        write(&package.join("package.json"), r#"{"name":"agent-browser","version":"0.45.0"}"#);
        let link = home.0.join("bin/agent-browser");
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(package.join("bin/agent-browser-darwin-arm64"), &link).unwrap();
        let copies = [link.display().to_string()];
        assert_eq!(agent_browser(&copies, SetupPlatform::MacOS), Some(SetupProbeState::Outdated));
        write(&package.join("package.json"), r#"{"name":"agent-browser","version":"0.45.1"}"#);
        assert_eq!(agent_browser(&copies, SetupPlatform::MacOS), None);
    }

    #[test]
    fn windows_npm_shim_needs_real_dependencies_at_the_same_prefix() {
        let home = Home::new();
        let prefix = home.0.join("AppData/Roaming/npm");
        let shim = prefix.join("playwright-cli.CMD");
        write(&shim, "exit /b 1");
        assert!(package(&shim, SetupPlatform::Windows).is_none());
        let cli = install_cli(&prefix);
        assert_eq!(package(&shim, SetupPlatform::Windows).unwrap().0, cli.join("node_modules/playwright"));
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
        let executable_link = home.0.join("alias/bin");
        fs::create_dir_all(&executable_link).unwrap();
        symlink(local.join("node"), executable_link.join("node")).unwrap();
        let mut env = BTreeMap::from([
            ("HOME".into(), home.0.display().to_string()),
            (
                "PATH".into(),
                format!(".:node_modules/.bin:{}:{}:{}:{}", local.display(), alias.display(), executable_link.display(), bin.display()),
            ),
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
        write(&home.0.join("npm/include/node/node_version.h"), "#define NODE_MAJOR_VERSION 18\n");
        assert_eq!(probe(&env).unwrap_err(), "node", "an old Node must not count as ready");
        let alternate = home.0.join("another/bin/node");
        executable(&alternate);
        write(&home.0.join("another/include/node/node_version.h"), "#define NODE_MAJOR_VERSION 20\n");
        let links = home.0.join("linked/bin");
        fs::create_dir_all(&links).unwrap();
        symlink(&alternate, links.join("node")).unwrap();
        write(&home.0.join("linked/include/node/node_version.h"), "#define NODE_MAJOR_VERSION 16\n");
        env.insert("PATH".into(), format!("{}:{}", bin.display(), links.display()));
        assert_eq!(probe(&env).unwrap().node.canonicalize().unwrap(), alternate);
        write(&home.0.join("npm/include/node/node_version.h"), "not a Node version header");
        assert_eq!(probe(&env).unwrap().node.canonicalize().unwrap(), alternate);
        fs::remove_file(runtime.playwright.join("index.js")).unwrap();
        assert_eq!(probe(&env).unwrap_err(), "playwright");
        assert!(!marker.exists());
    }
}
