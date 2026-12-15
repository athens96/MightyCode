//! MC-48: the browser check — a Chromium-family browser already installed on this computer (Chrome, Edge, Chromium, Brave, found at
//! their known places; never downloaded), started headless on a private profile folder with DevTools over a pipe pair (MC-241),
//! visiting each address of this worktree's dev server ([`mighty_delegation::verify::allowed_browser_url`]: localhost within the pane's
//! port block or its run action's address, nothing else) and stopped afterwards with everything it started. The screenshots are kept
//! in `<data>/verify-screenshots/<pane>` (the newest [`SCREENSHOTS_KEPT`] of each window).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mighty_delegation::verify::{self, BrowserReport, BrowserScope, PageFindings};
use mighty_platform::SpawnRequest;

use super::cdp::{self, Allows, Cdp, Look, PageLimits};
use crate::host::Host;

/// The screenshots kept for each window.
pub const SCREENSHOTS_KEPT: usize = 100;
/// How long the browser may take to answer its first DevTools call.
const START_LIMIT: Duration = Duration::from_secs(10);

/// The time limits of one check: the agent's tool must answer within the MCP call's 30 s.
#[derive(Debug, Clone, Copy)]
pub struct CheckLimits {
    pub start: Duration,
    pub page: PageLimits,
}

impl CheckLimits {
    pub const VERIFY: CheckLimits =
        CheckLimits { start: START_LIMIT, page: PageLimits { load: Duration::from_secs(20), settle: Duration::from_millis(1500) } };
    pub const TOOL: CheckLimits = CheckLimits {
        start: Duration::from_secs(8),
        page: PageLimits { load: Duration::from_secs(5), settle: Duration::from_millis(700) },
    };
}

// macOS attributes regular Chrome's bundle writes to the app that launched it.
// Preview, verification and local agents all use the same complete installation.
#[cfg(target_os = "macos")]
pub(crate) fn chrome_for_testing(home: &Path) -> Option<PathBuf> {
    if !home.is_absolute() {
        return None;
    }
    // The folder itself may be a link (to another volume, say); only links inside an installed browser are refused.
    let browsers = home.join(".agent-browser/browsers").canonicalize().ok()?;
    std::fs::read_dir(browsers)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let mut parts = name.to_str()?.strip_prefix("chrome-")?.split('.');
            let mut version = [0u32; 4];
            for part in &mut version {
                let digits = parts.next().filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))?;
                *part = digits.parse().ok()?;
            }
            if parts.next().is_some() || !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let app = entry.path().join("Google Chrome for Testing.app/Contents");
            let path = app.join("MacOS/Google Chrome for Testing");
            // `agent-browser install` unzips in place and writes Info.plist last: without it the extraction stopped part way.
            let complete = app.join("Info.plist").symlink_metadata().is_ok_and(|m| m.is_file());
            (complete && browser_executable(&path)).then_some((version, path))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, path)| path)
}

// A link disguised as a testing or alternative browser could start ordinary Chrome.
#[cfg(target_os = "macos")]
fn browser_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.symlink_metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        && path.canonicalize().is_ok_and(|real| real == path)
}

/// The browser installed here: its name and program.
pub fn installed() -> Option<(String, PathBuf)> {
    let os = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    let home = std::env::home_dir();
    #[cfg(target_os = "macos")]
    if let Some(path) = home.as_deref().and_then(chrome_for_testing) {
        return Some(("Google Chrome for Testing".into(), path));
    }
    let windows_dirs: Vec<PathBuf> =
        ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    let candidates = verify::browser_candidates(os, home.as_deref(), &windows_dirs);
    #[cfg(target_os = "macos")]
    let available = browser_executable;
    #[cfg(not(target_os = "macos"))]
    let available = Path::is_file;
    verify::find_browser(&candidates, available)
}

/// The screenshot folder of a pane (MC-164): one folder for each window, so what a window's agent can read never holds another
/// window's screen. The agent is never told this path.
pub fn screenshot_dir(host: &Host, pane: &str) -> PathBuf {
    host.data_dir.join("verify-screenshots").join(pane_folder(pane))
}

/// A pane's id as a folder name: letters, digits, `-` and `_` only (anything else is `_`), at most 64 characters, never empty.
pub fn pane_folder(pane: &str) -> String {
    let name: String = pane.chars().take(64).map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if name.is_empty() { "pane".to_string() } else { name }
}

/// The screenshots earlier versions kept loose in the shared folder, removed (they belong to no window).
fn remove_shared_screenshots(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(screenshot_name_ok) && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Whether `name` is a screenshot name this check writes (`<letters, digits, -, _>.png`, no folder).
pub fn screenshot_name_ok(name: &str) -> bool {
    name.len() <= 120
        && name.ends_with(".png")
        && name.len() > 4
        && name[..name.len() - 4].chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn keep_newest(dir: &Path, kept: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(screenshot_name_ok))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, path) in files.into_iter().skip(kept) {
        let _ = std::fs::remove_file(path);
    }
}

/// MC-241: the DevTools client over the pipe pair of a browser started with [`private_args`] and `devtools_pipe` (a start that made
/// none says so).
pub(crate) fn attach_devtools(child: &mut mighty_platform::Child) -> Result<Cdp, String> {
    let (reader, writer) = child.devtools.take().ok_or_else(|| "no DevTools pipe".to_string())?;
    Ok(Cdp::over_pipe(reader, writer))
}

/// The browser's start: headless, its own profile, DevTools on loopback only, nothing of the person's browser used.
fn launch_request(program: &Path, profile: &Path) -> SpawnRequest {
    let mut args = vec!["--headless=new".to_string()];
    args.extend(private_args(profile));
    args.extend(["--mute-audio".to_string(), "--hide-scrollbars".into(), "--window-size=1280,800".into(), "about:blank".into()]);
    let mut request = SpawnRequest::new(program, args, profile);
    request.devtools_pipe = true;
    request
}

/// What every browser this app starts gets (MC-48's check, MC-7's preview): DevTools over a pipe pair only this app holds
/// (`--remote-debugging-pipe`, MC-241: no port is opened, so no web page and no other program of the person can drive the browser)
/// and its own profile folder, no extensions, sync, first-run pages or background traffic.
pub(crate) fn private_args(profile: &Path) -> Vec<String> {
    vec![
        "--remote-debugging-pipe".to_string(),
        format!("--user-data-dir={}", profile.display()),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-extensions".into(),
        "--disable-background-networking".into(),
        "--disable-component-update".into(),
        "--disable-default-apps".into(),
        "--disable-sync".into(),
        "--metrics-recording-only".into(),
    ]
}

/// A started browser's output read and dropped, so a full pipe never stops it; its input closed.
pub(crate) fn drop_output(child: &mut mighty_platform::Child) {
    drop(child.stdin.take());
    for reader in [child.stdout.take(), child.stderr.take()].into_iter().flatten() {
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt as _;
            let mut reader = reader;
            let mut buffer = [0u8; 4096];
            while matches!(reader.read(&mut buffer).await, Ok(n) if n > 0) {}
        });
    }
}

/// Removes a browser's profile folder once it let go of it (a moment after it ends).
pub(crate) async fn remove_profile(profile: &Path) {
    for _ in 0..10 {
        if std::fs::remove_dir_all(profile).is_ok() || !profile.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// What a browser check is asked: where, for whom and how the pages are shown.
pub struct CheckSpec<'a> {
    /// The window the screenshots belong to.
    pub pane: &'a str,
    pub targets: &'a [url::Url],
    /// Where a page's top frame may go (MC-164); None lets it go anywhere (never used by the app).
    pub allows: Option<Allows>,
    pub limits: CheckLimits,
    pub look: Look,
    /// Screenshots are saved as `<prefix>-<n>.png`.
    pub prefix: &'a str,
}

/// A picture for the agent: base64 of a PNG (or of a JPEG when the PNG was large).
pub struct Picture {
    pub mime: &'static str,
    pub data: String,
}

/// [`check_with_pictures`] without the pictures.
pub async fn check(host: &Arc<Host>, spec: CheckSpec<'_>) -> BrowserReport {
    check_with_pictures(host, spec).await.0
}

// Even if a tool is cancelled while waiting for a paused request, its browser must not live on.
pub(crate) struct ChildGuard {
    pub(crate) profile: PathBuf,
    pub(crate) control: Option<Arc<dyn mighty_platform::ChildControl>>,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.profile.as_os_str().is_empty() {
            return;
        }
        let control = self.control.take();
        if let Some(child) = &control {
            child.kill()
        }
        kill_profile_users(&self.profile);
        let profile = std::mem::take(&mut self.profile);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if let Some(child) = control {
                    let _ = child.close().await;
                }
                remove_profile(&profile).await;
            });
        } else {
            let _ = std::fs::remove_dir_all(&profile);
        }
    }
}

/// MC-417: Playwright starts the browser in a process group of its own, so killing the runner's group leaves it running. Every
/// process whose command line names this private folder (the browser and its helpers, started for this run alone) is killed too.
/// Windows needs nothing more: the runner's job object holds everything it started.
fn kill_profile_users(profile: &Path) {
    #[cfg(unix)]
    if let Some(path) = profile.to_str().filter(|path| path.contains("mighty-web-")) {
        let pattern: String = path
            .chars()
            .flat_map(|c| if c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_') { vec![c] } else { vec!['\\', c] })
            .collect();
        let pkill = if std::path::Path::new("/usr/bin/pkill").exists() { "/usr/bin/pkill" } else { "pkill" };
        #[allow(clippy::disallowed_methods)] // the system's `pkill`, run to the end here: no child of the app's outlives the call
        let _ = std::process::Command::new(pkill)
            .args(["-KILL", "-f", &pattern])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(not(unix))]
    let _ = profile;
}

impl ChildGuard {
    /// The profile and any child-created temporary files share a private directory.
    pub(crate) fn temporary() -> std::io::Result<Self> {
        let profile = std::env::temp_dir().join(format!("mighty-web-{}", mighty_core::wire::new_id()));
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&profile)?;
        #[cfg(not(unix))]
        std::fs::create_dir(&profile)?;
        Ok(Self { profile, control: None })
    }

    /// The caller has closed the child. Keep the drop guard armed throughout cleanup.
    pub(crate) async fn remove(&mut self) -> bool {
        kill_profile_users(&self.profile);
        remove_profile(&self.profile).await;
        if self.profile.exists() {
            return false;
        }
        self.profile.clear();
        true
    }
}

/// Keeps total base64 image payloads safely inside `AgentIo`'s 1 MiB packet limit across multi-path checks.
const TOTAL_PICTURES_BASE64_LIMIT: usize = 750 * 1024;

/// Visits `spec.targets` (already checked against the pane's ports) in the installed browser. A browser that is not installed or does
/// not start is said plainly in `unavailable`. Screenshots are saved in the pane's folder as `<prefix>-<n>.png`; each comes back as a
/// [`Picture`] too.
pub async fn check_with_pictures(host: &Arc<Host>, spec: CheckSpec<'_>) -> (BrowserReport, Vec<Picture>) {
    let mut pictures = Vec::new();
    let mut total_pic_bytes = 0usize;
    let Some((name, program)) = installed() else {
        let message = if cfg!(target_os = "macos") {
            host.locale.get_with("verify.browser.noneMac", &[("install", &host.locale.get("browser.installMac"))])
        } else {
            host.locale.get("verify.browser.none")
        };
        return (BrowserReport::unavailable(message), pictures);
    };
    let profile = host.data_dir.join("verify-browser").join(mighty_core::wire::new_id());
    if let Err(error) = std::fs::create_dir_all(&profile) {
        return (BrowserReport::unavailable(error.to_string()), pictures);
    }
    let mut child = match host.processes.spawn(launch_request(&program, &profile)).await {
        Ok(child) => child,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&profile);
            let words = host.locale.get_with("verify.browser.startFailed", &[("reason", &error.to_string())]);
            return (BrowserReport::unavailable(words), pictures);
        }
    };
    let control = child.control();
    let mut guard = ChildGuard { control: Some(control.clone()), profile: profile.clone() };
    drop_output(&mut child);
    let mut report = BrowserReport { browser: Some(name), pages: Vec::new(), unavailable: None };
    let started = tokio::time::Instant::now() + spec.limits.start;
    match attach_devtools(&mut child) {
        Err(error) => report.unavailable = Some(host.locale.get_with("verify.browser.startFailed", &[("reason", &error)])),
        Ok(mut client) => match client.call(None, "Browser.getVersion", serde_json::json!({}), started).await {
            Err(error) => report.unavailable = Some(host.locale.get_with("verify.browser.startFailed", &[("reason", &error)])),
            Ok(_) => {
                let dir = screenshot_dir(host, spec.pane);
                let _ = std::fs::create_dir_all(&dir);
                if let Some(root) = dir.parent() {
                    remove_shared_screenshots(root);
                }
                for (index, target) in spec.targets.iter().enumerate() {
                    let (mut page, shot): (PageFindings, _) =
                        cdp::check_page(&mut client, target.as_str(), spec.limits.page, spec.look, spec.allows.clone()).await;
                    if let Some(shot) = shot {
                        use base64::Engine as _;
                        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
                        let pic = match &shot.jpeg {
                            Some(jpeg) => Picture { mime: "image/jpeg", data: encode(jpeg) },
                            None => Picture { mime: "image/png", data: encode(&shot.png) },
                        };
                        if total_pic_bytes + pic.data.len() <= TOTAL_PICTURES_BASE64_LIMIT {
                            total_pic_bytes += pic.data.len();
                            pictures.push(pic);
                        }
                        let file = format!("{}-{}.png", spec.prefix, index + 1);
                        if screenshot_name_ok(&file) && std::fs::write(dir.join(&file), &shot.png).is_ok() {
                            page.screenshot = Some(file);
                        }
                    }
                    report.pages.push(page);
                }
                client.close().await;
                keep_newest(&dir, SCREENSHOTS_KEPT);
            }
        },
    }
    control.kill();
    let _ = control.close().await;
    guard.remove().await;
    (report, pictures)
}

/// The addresses the browser may visit for `base` and `paths` in `scope`; Err with the reason (said to the agent or on the card).
pub fn targets(base: &str, paths: &[String], scope: &BrowserScope) -> Result<Vec<url::Url>, String> {
    verify::browser_targets(base, paths, scope)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MC-417: a process in a group of its own whose command line names the private folder (as Playwright's browser does) is
    /// killed when the guard is dropped, and the folder goes with it.
    #[cfg(unix)]
    #[test]
    #[allow(clippy::disallowed_methods)] // a stand-in browser, started outside the app's process host as Playwright's is
    fn dropping_the_guard_kills_the_browser_in_its_own_group() {
        use std::os::unix::process::CommandExt as _;
        let guard = ChildGuard::temporary().unwrap();
        let profile = guard.profile.clone();
        // Block the stand-in itself. A separate sleep would outlive the shell and hold the test's output pipes open.
        let mut browser = std::process::Command::new("/bin/sh")
            .args(["-c", "read -r line; exit 0", &format!("--user-data-dir={}/browser", profile.display())])
            .stdin(std::process::Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(guard);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let status = loop {
            if let Some(status) = browser.try_wait().unwrap() {
                break Some(status);
            }
            if std::time::Instant::now() > deadline {
                let _ = browser.kill();
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert!(status.is_some_and(|status| !status.success()), "the browser was left running");
        assert!(!profile.exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn prefer_the_latest_complete_testing_browser_on_mac() {
        use std::os::unix::fs::symlink;

        let home = std::env::temp_dir().canonicalize().unwrap().join(format!("mighty-browser-{}", uuid::Uuid::new_v4()));
        let browsers = home.join(".agent-browser/browsers");
        assert_eq!(chrome_for_testing(&home), None);
        let executable = |version: &str| {
            browsers.join(format!("chrome-{version}/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"))
        };
        std::fs::create_dir_all(browsers.join("chrome-101.0.0.0")).unwrap();
        for version in ["99.0.0.0", "100.0.0.0", "102.0.0.0-partial", "+200.0.0.0", "103.0.0.0"] {
            let path = executable(version);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::copy("/usr/bin/true", &path).unwrap();
            // 103 stopped part way through its extraction: no Info.plist yet.
            if version != "103.0.0.0" {
                std::fs::write(path.parent().unwrap().parent().unwrap().join("Info.plist"), "").unwrap();
            }
        }
        let valid = executable("100.0.0.0");
        let linked = executable("104.0.0.0");
        let contents = linked.parent().unwrap().parent().unwrap();
        std::fs::create_dir_all(contents).unwrap();
        std::fs::write(contents.join("Info.plist"), "").unwrap();
        symlink(valid.parent().unwrap(), linked.parent().unwrap()).unwrap();
        assert!(!browser_executable(&linked), "a redirected bundle must not qualify");
        let alias = home.join("Microsoft Edge");
        symlink(&valid, &alias).unwrap();
        assert!(!browser_executable(&alias), "a symlink in the alternative browser list must not qualify");
        let partial = executable("105.0.0.0");
        std::fs::create_dir_all(partial.parent().unwrap()).unwrap();
        std::fs::write(partial.parent().unwrap().parent().unwrap().join("Info.plist"), "").unwrap();
        std::fs::write(&partial, "").unwrap();
        assert!(!browser_executable(&partial), "the browser must be executable");
        assert_eq!(chrome_for_testing(&home), Some(valid.clone()));

        // ~/.agent-browser itself may be a link to another volume; the browser inside still counts.
        let other = home.join("other-home");
        std::fs::create_dir_all(&other).unwrap();
        symlink(home.join(".agent-browser"), other.join(".agent-browser")).unwrap();
        let found = chrome_for_testing(&other).expect("a browser reached through a linked ~/.agent-browser");
        assert_eq!(found.canonicalize().unwrap(), valid);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn screenshot_names_never_name_a_folder() {
        assert!(screenshot_name_ok("abc-1.png") && screenshot_name_ok("A_b-2.png"));
        for bad in ["../x.png", "x/y.png", "x.jpg", ".png", "x\\y.png", "x y.png"] {
            assert!(!screenshot_name_ok(bad), "{bad}");
        }
    }

    #[test]
    fn a_panes_screenshots_have_a_folder_of_its_own_that_names_no_other_place() {
        assert_eq!(pane_folder("pane-1_A"), "pane-1_A");
        assert_ne!(pane_folder("a"), pane_folder("b"), "two windows, two folders");
        for hostile in ["../x", "a/b", "a\\b", "..", ""] {
            let folder = pane_folder(hostile);
            assert!(!folder.is_empty() && !folder.contains(['/', '\\', '.']), "{hostile:?} -> {folder:?}");
        }
        assert!(pane_folder(&"x".repeat(500)).len() <= 64);
    }

    #[test]
    fn the_browser_starts_headless_on_its_own_profile_with_devtools_on_a_pipe_and_no_port() {
        let request = launch_request(Path::new("/Applications/Chrome"), Path::new("/tmp/profile"));
        assert!(request.args.contains(&"--headless=new".to_string()));
        assert!(request.args.contains(&"--remote-debugging-pipe".to_string()));
        assert!(request.devtools_pipe, "the host makes the pipe pair");
        assert!(!request.args.iter().any(|a| a.starts_with("--remote-debugging-port") || a.starts_with("--remote-debugging-address")));
        assert!(request.args.iter().any(|a| a == "--user-data-dir=/tmp/profile"));
    }
}
