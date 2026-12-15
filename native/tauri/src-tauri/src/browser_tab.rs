//! MC-416: a browser tab the person shares with the Mighty Code extension (docs/computer-use.md "사람이 공유한 탭", the pure parts in
//! mighty-core `browser_tab`).
//!
//! - The Native Messaging host ([`run_host`]): Chrome starts it as `<app exe> chrome-extension://<id>/` on the Mac and as
//!   `bin\mighty.exe chrome-extension://<id>/ --parent-window=…` on Windows (mighty-cli routes that to `MightyCode.exe --cli
//!   browser-host …`). It reads the extension's one framed message from standard input, hands the tab to the running app over the
//!   control API (its socket or pipe and its token, as every `mighty` command does) and answers the extension; no port, no window.
//! - The app keeps the newest [`KEPT`] shared tabs in memory only ([`receive`]): a notification says a tab was shared, Settings ›
//!   구성 요소' browser extension row lists them and clears them.
//! - The host's manifest for each Chromium browser found ([`install`]): the Mac's `NativeMessagingHosts` folders; on Windows a file in
//!   the app's data folder that each browser's `HKCU\…\NativeMessagingHosts\dev.mightycode.browser` names. The extension's folder is
//!   copied to `<data>/browser-extension`, where it stays put across updates, for chrome://extensions' Load unpacked.
//! - The agent's read is `mighty_browser_shared_tab` (agent_io/computer/shared_tab.rs): the person's yes every time.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mighty_core::browser_tab::{
    self as pure, Browser, KEPT, MAX_MESSAGE_BYTES, SharedTab, TabShare, allowed_origin, read_message, write_message,
};
use mighty_core::control::protocol::{Command, ControlError, ErrorCode, MAX_LINE_BYTES, Request};
use mighty_tools::view::components::{BrowserExtensionActions, BrowserExtensionView, BrowserLine, SharedLine};
use serde_json::{Value, json};

use crate::host::Host;

/// `mighty browser-host` (`MightyCode --cli browser-host …`): the Native Messaging host.
pub const ARGUMENT: &str = "browser-host";
/// The folder the builds put the extension in (beside the exe on Windows, in `Contents/Resources` on the Mac) and the copy's folder in
/// the app's data folder.
pub const EXTENSION_FOLDER: &str = "browser-extension";
/// Where the Windows manifest file goes, under the app's data folder.
const WINDOWS_MANIFEST_FOLDER: &str = "native-messaging";
/// How long the host waits for the app's answer.
const APP_WAIT: Duration = Duration::from_secs(10);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ── The tabs kept ───────────────────────────────────────────────────────────────────────────────────────────────────────

static TABS: LazyLock<Mutex<VecDeque<SharedTab>>> = LazyLock::new(Default::default);

/// What the last install, repair, folder opening or clearing said (the row shows it).
static NOTE: LazyLock<Mutex<Option<String>>> = LazyLock::new(Default::default);

fn keep(tab: SharedTab) {
    let mut tabs = lock(&TABS);
    tabs.push_front(tab);
    tabs.truncate(KEPT);
}

/// The tab `id`, or the newest when None.
pub fn find(id: Option<&str>) -> Option<SharedTab> {
    let tabs = lock(&TABS);
    match id {
        Some(id) => tabs.iter().find(|tab| tab.id == id).cloned(),
        None => tabs.front().cloned(),
    }
}

/// The tabs kept, newest first.
pub fn list() -> Vec<SharedTab> {
    lock(&TABS).iter().cloned().collect()
}

/// Every shared tab forgotten.
pub fn clear(host: &Host) {
    lock(&TABS).clear();
    *lock(&NOTE) = Some(host.locale.get("browserExtension.cleared"));
    crate::setup::redraw(host);
}

/// The tab kept for `share`. MC-417: a token in the title or the address (a secret query value is already replaced) never reaches
/// the notification, the sheet or the agent.
fn shared(share: TabShare) -> SharedTab {
    let mut tab = SharedTab::new(mighty_core::wire::new_id(), chrono::Utc::now().to_rfc3339(), share);
    tab.title = crate::verify::redact(&tab.title);
    tab.url = crate::verify::redact(&tab.url);
    tab
}

/// `browser.share` from the control API: the tab checked, kept, and the person told.
pub fn receive(host: &Arc<Host>, title: &str, url: &str, text: &str, truncated: bool) -> Result<Value, ControlError> {
    let share = TabShare::new(title, url, text, truncated).map_err(ControlError::bad)?;
    let tab = shared(share);
    let answer = json!({ "id": tab.id, "origin": tab.origin, "kept": KEPT });
    host.log.line(&format!("browser tab: shared from {} ({} characters)", tab.origin, tab.chars()));
    let shown_title = if tab.title.is_empty() { tab.origin.clone() } else { tab.title.chars().take(80).collect() };
    let body = host.locale.get_with("browserExtension.notice.body", &[("title", &shown_title), ("origin", &tab.origin)]);
    keep(tab);
    crate::notifications::notify_custom(host, host.locale.get("browserExtension.notice.title"), body);
    crate::setup::redraw(host);
    Ok(answer)
}

// ── The Native Messaging host ───────────────────────────────────────────────────────────────────────────────────────────

/// Whether Chrome started this program as our extension's host: the extension's origin among its arguments, and ours.
pub fn started_by_our_extension(args: &[String]) -> bool {
    let wanted = allowed_origin();
    let mut origins = args.iter().filter(|arg| arg.starts_with("chrome-extension://"));
    origins.next().is_some_and(|origin| *origin == wanted) && origins.next().is_none()
}

/// The control request for a share, its text cut until the request line fits the control API's limit.
pub fn share_command(share: &TabShare) -> Command {
    let mut text = share.text.clone();
    let mut truncated = share.truncated;
    loop {
        let command = Command::BrowserShare { title: share.title.clone(), url: share.url.clone(), text: text.clone(), truncated };
        let line = Request { id: 1, token: "0".repeat(mighty_core::control::protocol::TOKEN_CHARS), command: command.clone() }.line();
        if line.len() < MAX_LINE_BYTES || text.is_empty() {
            return command;
        }
        let keep = text.len() * 3 / 4;
        text = pure::cut(&text, keep).0;
        truncated = true;
    }
}

/// The reply to one message of the extension. `send` hands a share to the app.
pub fn answer_message(message: &Value, send: impl FnOnce(Command) -> Result<Value, ControlError>) -> Value {
    if message["type"] == "ping" {
        return json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") });
    }
    let share = match TabShare::from_message(message) {
        Ok(share) => share,
        Err(why) => return json!({ "ok": false, "error": "refused", "message": why }),
    };
    match send(share_command(&share)) {
        Ok(result) => json!({ "ok": true, "id": result["id"], "origin": result["origin"] }),
        Err(error) if crate::control::client::is_not_running(&error) => {
            json!({ "ok": false, "error": "not_running", "message": error.message })
        }
        Err(error) if error.code == ErrorCode::BadRequest => json!({ "ok": false, "error": "refused", "message": error.message }),
        Err(error) => json!({ "ok": false, "error": "failed", "message": error.message }),
    }
}

/// The host's whole run over `input` and `output`: each message answered in turn until the input ends.
pub fn serve(
    args: &[String],
    input: &mut impl std::io::Read,
    output: &mut impl std::io::Write,
    send: &mut dyn FnMut(Command) -> Result<Value, ControlError>,
) -> i32 {
    if !started_by_our_extension(args) {
        let _ = write_message(
            output,
            &json!({ "ok": false, "error": "refused", "message": "only the Mighty Code extension starts this host" }),
        );
        return 1;
    }
    loop {
        match read_message(input, MAX_MESSAGE_BYTES) {
            Ok(None) => return 0,
            Ok(Some(message)) => {
                let reply = answer_message(&message, &mut *send);
                if write_message(output, &reply).is_err() {
                    return 1;
                }
            }
            Err(error) => {
                let _ = write_message(output, &json!({ "ok": false, "error": "bad_message", "message": error.to_string() }));
                return 1;
            }
        }
    }
}

/// The exe's host mode (`args`: what Chrome passed, the extension's origin first). Writes nothing but framed replies to standard
/// output: Chrome reads every byte there as a message.
pub fn run_host(args: &[String]) -> i32 {
    let data_dir = match crate::platform::data_dir(None) {
        Ok(dir) => dir,
        Err(error) => {
            let _ = write_message(&mut std::io::stdout(), &json!({ "ok": false, "error": "failed", "message": error }));
            return 1;
        }
    };
    let connector = crate::platform::control_connector();
    let mut send = |command: Command| {
        tauri::async_runtime::block_on(crate::control::client::request(&data_dir, connector.as_ref(), command, APP_WAIT))
    };
    serve(args, &mut std::io::stdin().lock(), &mut std::io::stdout().lock(), &mut send)
}

// ── The manifests ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// The program each manifest names: on the Mac this exe (Chrome passes the origin, which [`crate`]'s `exe_mode` reads), on Windows
/// the `mighty` command beside it (`bin\mighty.exe`), else this exe.
pub fn host_program(exe: &Path) -> PathBuf {
    if cfg!(windows) {
        let command = exe.parent().unwrap_or(Path::new("")).join("bin").join("mighty.exe");
        if command.is_file() {
            return command;
        }
    }
    exe.to_path_buf()
}

/// Whether the manifest file at `path` is ours for `program`.
fn manifest_is_ours(path: &Path, program: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| pure::manifest_matches(&text, program))
}

/// Writes the manifest for `program` at `path`: staged beside it, then moved in place.
fn write_manifest(path: &Path, program: &Path) -> Result<(), String> {
    let manifest = pure::host_manifest(program)?;
    let folder = path.parent().ok_or("no folder")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let staged = folder.join(format!(".{}.{}.tmp", pure::manifest_file_name(), std::process::id()));
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    std::fs::write(&staged, format!("{text}\n")).map_err(|e| e.to_string())?;
    std::fs::rename(&staged, path).map_err(|error| {
        let _ = std::fs::remove_file(&staged);
        error.to_string()
    })
}

/// A browser, whether it is on this computer, and whether our host manifest is installed for it.
pub type BrowserState = (Browser, bool, bool);

/// Each browser's state on the Mac under `home`: found (its folder is there) and connected (our manifest is there).
#[cfg(not(windows))]
pub fn mac_state(home: &Path, program: &Path) -> Vec<BrowserState> {
    pure::mac_manifest_folders(home)
        .into_iter()
        .map(|(browser, folder)| {
            let found = browser.mac_folder(home).is_dir();
            (browser, found, manifest_is_ours(&folder.join(pure::manifest_file_name()), program))
        })
        .collect()
}

/// The manifests written for every browser found on the Mac under `home`: how many, or the first error.
#[cfg(not(windows))]
pub fn install_mac(home: &Path, program: &Path) -> Result<usize, String> {
    let mut written = 0;
    for (browser, folder) in pure::mac_manifest_folders(home) {
        if browser.mac_folder(home).is_dir() {
            write_manifest(&folder.join(pure::manifest_file_name()), program).map_err(|e| format!("{}: {e}", browser.name()))?;
            written += 1;
        }
    }
    Ok(written)
}

#[cfg(windows)]
mod windows_registry {
    use super::*;
    use mighty_platform_windows::registry::CurrentUserRegistry;

    /// The key's default value, when it is text.
    pub fn default_value(registry: &CurrentUserRegistry, key: &str) -> Option<String> {
        let values = registry.values(key).ok()?;
        let value = values.into_iter().find(|value| value.name.is_empty())?;
        let units: Vec<u16> = value.data.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
    }

    pub fn state(local: &Path, manifest: &Path, program: &Path) -> Vec<BrowserState> {
        let registry = CurrentUserRegistry::new();
        let ours = manifest_is_ours(manifest, program);
        pure::windows_registry_keys()
            .into_iter()
            .map(|(browser, key)| {
                let named = default_value(&registry, &key).is_some_and(|value| Path::new(&value) == manifest);
                (browser, browser.windows_folder(local).is_dir(), ours && named)
            })
            .collect()
    }

    pub fn install(local: &Path, manifest: &Path, program: &Path) -> Result<usize, String> {
        write_manifest(manifest, program)?;
        let registry = CurrentUserRegistry::new();
        let mut written = 0;
        for (browser, key) in pure::windows_registry_keys() {
            if browser.windows_folder(local).is_dir() {
                registry.set_os_text(&key, "", manifest.as_os_str()).map_err(|e| format!("{}: {e}", browser.name()))?;
                written += 1;
            }
        }
        Ok(written)
    }
}

/// Each browser's state on this computer.
fn state(host: &Host) -> Vec<BrowserState> {
    let program = host_program(&std::env::current_exe().unwrap_or_default());
    #[cfg(windows)]
    {
        let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return vec![] };
        let manifest = host.data_dir.join(WINDOWS_MANIFEST_FOLDER).join(pure::manifest_file_name());
        windows_registry::state(&local, &manifest, &program)
    }
    #[cfg(not(windows))]
    {
        let _ = (host, WINDOWS_MANIFEST_FOLDER);
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return vec![] };
        mac_state(&home, &program)
    }
}

/// The extension as shipped: beside the exe, in the Mac bundle's resources, else (a development build only) the repository's.
fn bundled_extension() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let beside = exe.as_ref().and_then(|exe| exe.parent().map(|dir| dir.join(EXTENSION_FOLDER)));
    let in_bundle = exe
        .as_deref()
        .and_then(mighty_updates::app_update::stage_mac::bundle_of)
        .map(|bundle| bundle.join("Contents").join("Resources").join(EXTENSION_FOLDER));
    #[cfg(debug_assertions)]
    let repository = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("..").join(EXTENSION_FOLDER));
    #[cfg(not(debug_assertions))]
    let repository: Option<PathBuf> = None;
    [beside, in_bundle, repository].into_iter().flatten().find(|dir| dir.join("manifest.json").is_file())
}

/// `from`'s files and folders copied into `to` (made new: what was there is replaced), links skipped.
pub fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// The extension's folder the person loads: the shipped one copied to `<data>/browser-extension` (made anew when this app's differs).
fn extension_folder(host: &Host) -> Result<PathBuf, String> {
    let shipped = bundled_extension().ok_or("the app has no browser extension folder")?;
    let copy = host.data_dir.join(EXTENSION_FOLDER);
    let same = std::fs::read(copy.join("manifest.json")).ok() == std::fs::read(shipped.join("manifest.json")).ok()
        && std::fs::read(copy.join("popup.js")).ok() == std::fs::read(shipped.join("popup.js")).ok()
        && std::fs::read(copy.join("share.js")).ok() == std::fs::read(shipped.join("share.js")).ok();
    if !same {
        if !host.may_change_machine() {
            return Ok(shipped);
        }
        copy_folder(&shipped, &copy).map_err(|e| e.to_string())?;
    }
    Ok(copy)
}

/// 연결 설치 / 연결 복구: the extension's folder copied and the host's manifest written for each browser found.
pub fn install(host: &Host) -> Result<usize, String> {
    if !host.may_change_machine() {
        return Err(host.locale.get("browserExtension.refused"));
    }
    extension_folder(host)?;
    let program = host_program(&std::env::current_exe().map_err(|e| e.to_string())?);
    #[cfg(windows)]
    let written = {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).ok_or("LOCALAPPDATA is not set")?;
        let manifest = host.data_dir.join(WINDOWS_MANIFEST_FOLDER).join(pure::manifest_file_name());
        windows_registry::install(&local, &manifest, &program)?
    };
    #[cfg(not(windows))]
    let written = install_mac(&PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?), &program)?;
    Ok(written)
}

// ── Settings › 구성 요소 ─────────────────────────────────────────────────────────────────────────────────────────────────

/// The browsers' state, read at most every few seconds (the row is drawn often).
type Cached = Option<(Instant, Vec<BrowserState>)>;
static STATE: LazyLock<Mutex<Cached>> = LazyLock::new(Default::default);
const STATE_FOR: Duration = Duration::from_secs(5);

fn state_now(host: &Host, fresh: bool) -> Vec<BrowserState> {
    let mut cached = lock(&STATE);
    if !fresh && let Some((_, state)) = cached.as_ref().filter(|(at, _)| at.elapsed() < STATE_FOR) {
        return state.clone();
    }
    let state = state(host);
    *cached = Some((Instant::now(), state.clone()));
    state
}

/// The local time a tab was shared, as the row and the approval show it.
pub fn shown_time(at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(at).map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default()
}

/// The row's view: the browsers' state, the tabs kept and the last note.
pub fn view(host: &Host) -> BrowserExtensionView {
    BrowserExtensionView {
        browsers: state_now(host, false)
            .into_iter()
            .map(|(browser, found, connected)| BrowserLine { name: browser.name().to_string(), found, connected })
            .collect(),
        shared: list()
            .into_iter()
            .map(|tab| SharedLine {
                title: if tab.title.is_empty() { tab.origin.clone() } else { tab.title.chars().take(80).collect() },
                origin: tab.origin.clone(),
                when: shown_time(&tab.at),
            })
            .collect(),
        note: lock(&NOTE).clone(),
    }
}

/// The row's buttons.
pub struct Actions(pub Arc<Host>);

impl BrowserExtensionActions for Actions {
    fn install(&self) {
        let host = self.0.clone();
        tauri::async_runtime::spawn(async move {
            let task = host.clone();
            let result = tauri::async_runtime::spawn_blocking(move || install(&task)).await.unwrap_or_else(|e| Err(e.to_string()));
            let l = &host.locale;
            let note = match result {
                Ok(0) => l.get("browserExtension.noBrowserFound"),
                Ok(count) => l.get_with("browserExtension.installed", &[("count", &count.to_string())]),
                Err(error) => l.get_with("browserExtension.installFailed", &[("error", &error)]),
            };
            host.log.line(&format!("browser extension: {note}"));
            *lock(&NOTE) = Some(note);
            let _ = state_now(&host, true);
            crate::setup::redraw(&host);
        });
    }

    fn open_folder(&self) {
        let host = self.0.clone();
        tauri::async_runtime::spawn(async move {
            let task = host.clone();
            let opened = tauri::async_runtime::spawn_blocking(move || {
                let folder = extension_folder(&task)?;
                crate::platform::show_in_explorer(&folder)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            *lock(&NOTE) = opened.err().map(|error| host.locale.get_with("browserExtension.folderFailed", &[("error", &error)]));
            crate::setup::redraw(&host);
        });
    }

    fn clear(&self) {
        clear(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mc-browser-tab-{label}-{}", mighty_core::wire::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn frame(value: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        write_message(&mut out, value).unwrap();
        out
    }

    fn replies(mut bytes: &[u8]) -> Vec<Value> {
        let mut out = vec![];
        while let Some(value) = read_message(&mut bytes, pure::MAX_REPLY_BYTES).unwrap() {
            out.push(value);
        }
        out
    }

    fn origin_args() -> Vec<String> {
        vec![allowed_origin(), "--parent-window=0".into()]
    }

    /// Chrome starts the host with our extension's origin; anything else (another extension, a terminal) is refused at once.
    #[test]
    fn only_our_extension_starts_the_host() {
        assert!(started_by_our_extension(&origin_args()));
        assert!(started_by_our_extension(&[allowed_origin()]));
        assert!(!started_by_our_extension(&[]));
        assert!(!started_by_our_extension(&["chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/".into()]));
        assert!(!started_by_our_extension(&[allowed_origin(), "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/".into()]));
        let mut out = Vec::new();
        let mut never = |_: Command| -> Result<Value, ControlError> { panic!("nothing is sent") };
        let code = serve(&["chrome-extension://other/".into()], &mut &frame(&json!({"type":"ping"}))[..], &mut out, &mut never);
        assert_eq!(code, 1);
        assert_eq!(replies(&out)[0]["error"], "refused");
    }

    /// A share goes to the app as one `browser.share`; the extension hears its origin. Each message gets its answer in turn.
    #[test]
    fn a_share_reaches_the_app_and_the_extension_hears_back() {
        let share = json!({"type":"share","title":"Docs","url":"https://example.org/a","text":"body","truncated":false});
        let input = [frame(&json!({"type":"ping"})), frame(&share)].concat();
        let mut sent = vec![];
        let mut send = |command: Command| {
            sent.push(command);
            Ok(json!({"id":"t-1","origin":"https://example.org","kept":5}))
        };
        let mut out = Vec::new();
        assert_eq!(serve(&origin_args(), &mut &input[..], &mut out, &mut send), 0);
        let answers = replies(&out);
        assert_eq!(answers[0]["ok"], true);
        assert_eq!(answers[1], json!({"ok":true,"id":"t-1","origin":"https://example.org"}));
        assert_eq!(
            sent,
            [Command::BrowserShare { title: "Docs".into(), url: "https://example.org/a".into(), text: "body".into(), truncated: false }]
        );
    }

    /// No app on the profile: the extension is told so plainly, by its code.
    #[test]
    fn a_closed_app_is_said_plainly() {
        let share = json!({"type":"share","title":"Docs","url":"https://example.org/","text":"body"});
        let answer =
            answer_message(&share, |_| Err(ControlError::new(ErrorCode::Failed, "Mighty Code is not running for this profile (x)")));
        assert_eq!(answer["error"], "not_running");
        let answer = answer_message(&json!({"type":"share","url":"file:///etc/passwd"}), |_| panic!("never sent"));
        assert_eq!(answer["error"], "refused");
    }

    /// Garbage, an oversized message or a cut one ends the host with an answer the extension can read.
    #[test]
    fn garbage_ends_the_host() {
        let mut never = |_: Command| -> Result<Value, ControlError> { panic!("nothing is sent") };
        for input in [
            [8u8, 0, 0, 0, b'{', b'x'].to_vec(),
            (MAX_MESSAGE_BYTES as u32 + 1).to_le_bytes().to_vec(),
            [3u8, 0, 0, 0, b'n', b'o', b'!'].to_vec(),
        ] {
            let mut out = Vec::new();
            assert_eq!(serve(&origin_args(), &mut &input[..], &mut out, &mut never), 1);
            assert_eq!(replies(&out)[0]["error"], "bad_message");
        }
    }

    /// MC-417: a token in the title or the address is redacted before the tab is kept.
    #[test]
    fn a_kept_tab_carries_no_token() {
        let token = format!("ghp_{}", "a".repeat(36));
        let share = TabShare::new(&format!("Token {token}"), &format!("https://example.org/{token}/x"), "x", false).unwrap();
        let tab = shared(share);
        assert!(!tab.title.contains(&token) && !tab.url.contains(&token), "{} {}", tab.title, tab.url);
        assert_eq!(tab.origin, "https://example.org");
    }

    /// A page whose text would not fit the control API's line is cut until it does, and says so.
    #[test]
    fn a_long_page_is_cut_to_fit_the_request_line() {
        let text = "\"\n".repeat(pure::MAX_TEXT_BYTES / 2);
        let share = TabShare::new("t", "https://example.org/", &text, false).unwrap();
        let Command::BrowserShare { text: sent, truncated, .. } = share_command(&share) else { panic!() };
        assert!(truncated && sent.len() < text.len());
        let line = Request { id: 1, token: "0".repeat(64), command: share_command(&share) }.line();
        assert!(line.len() < MAX_LINE_BYTES);
        assert!(mighty_core::control::protocol::parse_request(line.as_bytes()).is_ok());
    }

    /// The Mac's manifests go only to the browsers found, each naming the program by its absolute path and our extension alone.
    #[test]
    #[cfg(not(windows))]
    fn the_mac_manifests_go_to_the_browsers_found() {
        let home = temp("home");
        let program = Path::new("/Applications/Mighty Code.app/Contents/MacOS/MightyCode");
        assert_eq!(install_mac(&home, program).unwrap(), 0, "no browser: nothing written");
        std::fs::create_dir_all(Browser::Chrome.mac_folder(&home)).unwrap();
        std::fs::create_dir_all(Browser::Brave.mac_folder(&home)).unwrap();
        assert_eq!(install_mac(&home, program).unwrap(), 2);
        let state = mac_state(&home, program);
        assert_eq!(state.iter().filter(|(_, found, connected)| *found && *connected).count(), 2);
        assert!(!state.iter().any(|(b, found, _)| *b == Browser::Edge && *found));
        let written =
            std::fs::read_to_string(Browser::Chrome.mac_folder(&home).join("NativeMessagingHosts").join("dev.mightycode.browser.json"))
                .unwrap();
        let manifest: Value = serde_json::from_str(&written).unwrap();
        assert_eq!(manifest["path"], program.to_string_lossy().as_ref());
        assert_eq!(manifest["allowed_origins"], json!([allowed_origin()]));
        assert!(mac_state(&home, Path::new("/elsewhere/MightyCode")).iter().all(|(_, _, connected)| !connected), "another app's");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_extension_folder_is_copied_whole() {
        let from = temp("from");
        std::fs::create_dir_all(from.join("icons")).unwrap();
        std::fs::write(from.join("manifest.json"), "{}").unwrap();
        std::fs::write(from.join("icons").join("a.png"), [1u8, 2]).unwrap();
        let to = temp("to");
        std::fs::write(to.join("stale.txt"), "x").unwrap();
        copy_folder(&from, &to).unwrap();
        assert!(to.join("manifest.json").is_file() && to.join("icons").join("a.png").is_file() && !to.join("stale.txt").exists());
        let _ = (std::fs::remove_dir_all(&from), std::fs::remove_dir_all(&to));
        assert!(bundled_extension().is_some(), "a development build finds the repository's extension");
    }

    #[test]
    fn the_newest_tabs_are_kept() {
        let share = |n: usize| TabShare::new(&format!("t{n}"), &format!("https://example.org/{n}"), "x", false).unwrap();
        let before = list().len();
        for n in 0..KEPT + 2 {
            keep(SharedTab::new(format!("browser-tab-test-{n}"), "2026-12-15T00:00:00Z".into(), share(n)));
        }
        let kept = list();
        assert_eq!(kept.len(), KEPT.max(before.min(KEPT)));
        assert_eq!(kept[0].id, format!("browser-tab-test-{}", KEPT + 1), "newest first");
        assert_eq!(find(None).unwrap().id, kept[0].id);
        assert!(find(Some("browser-tab-test-0")).is_none(), "the oldest went");
    }
}
