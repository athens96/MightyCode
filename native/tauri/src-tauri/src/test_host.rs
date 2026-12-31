//! MC-544: the real [`Host`] for the crate's own tests, on Tauri's mock runtime (`host::Shell`), with no window, webview or event loop.
//!
//! [`host_test!`] writes a test whose body gets a [`World`]: the host started in main.rs's order over a new profile, the platform's
//! ports faked, and the page's side of the bridge ([`Page`]): what the host pushed, the calls the page makes, the dialogs it answers.
//!
//! - Every such test runs in a process of its own (this test executable again, that one test), because the app keeps one host's state
//!   in statics (`pane_worktree::STATE`, `automation`, `delegation::app`, `loops`): so it is the same under nextest and `cargo test`.
//! - That process's home, profile and temporary folders are all in one new folder, which goes with the test. [`World::new`] refuses to
//!   start anywhere else, so no test can reach the profile, the git settings or the worktrees of the person who runs it.
//! - The only programs it can start are git, a shell and itself ([`Programs`]): never an agent's CLI. The agent of a run is the
//!   scripted Claude (`mighty_delegation::fake_claude`), played by this executable ([`the_scripted_agent`]).

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mighty_core::locale::Locale;
use mighty_core::model::{RunSession, RunSettings, Workspace};
use mighty_core::store::Store;
use mighty_platform::fake::{self, FakeShellEnvironment, RecordingNotifier, RecordingTerminalLauncher};
use mighty_platform::{BoxFuture, Child, PlatformError, ProcessHost, SpawnRequest};
use serde_json::{Value, json};
use tauri::{Listener, Manager};

use crate::host::{EVENT, Host, Shell, lock};

/// Set for a test's own process: the folder everything it touches is in.
const HOME: &str = "MIGHTY_TEST_HOME";
/// How long a condition may take on a loaded machine before the test fails.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long a test's process may take at all.
const LIFETIME: Duration = Duration::from_secs(180);

/// `host_test!(name, |world| { … })`: a test over a [`World`], in a process of its own.
macro_rules! host_test {
    ($(#[$meta:meta])* $name:ident, |$world:ident| $body:block) => {
        $(#[$meta])*
        #[test]
        fn $name() {
            crate::test_host::run(concat!(module_path!(), "::", stringify!($name)), |$world| async move { $body });
        }
    };
}
pub(crate) use host_test;

/// The body in the test's own process; in the first one, that process started and waited for.
pub fn run<F: Future<Output = ()>>(test: &str, body: impl FnOnce(Arc<World>) -> F) {
    if let Some(home) = std::env::var_os(HOME) {
        let home = PathBuf::from(home);
        tauri::async_runtime::block_on(async {
            let world = World::new(&home);
            tokio::time::timeout(LIFETIME, body(world)).await.expect("the test ends in time");
        });
        std::fs::write(home.join("ended"), "").expect("the test's end noted");
        return;
    }
    // The harness names a test without its crate.
    let name = test.split_once("::").map_or(test, |(_, name)| name);
    let folder = Folder::new();
    let output = own_process(name, &folder.0).output().expect("the test's own process");
    let said = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success() && folder.0.join("ended").is_file(), "{name} failed in its own process ({}):\n{said}", output.status);
}

/// A new folder under the temporary one, gone with the value.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        // Short: a Unix socket's path in it has about 100 bytes.
        let name = format!("mh-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        // As the OS finally names it (`/private/var/…`, a long name for `RUNNER~1`): the paths git answers are compared with ours.
        let temp = mighty_core::workspace_files::real_path(&std::env::temp_dir()).unwrap_or_else(std::env::temp_dir);
        let folder = temp.join(name);
        for part in ["home", "tmp"] {
            std::fs::create_dir_all(folder.join(part)).expect("the test's folder");
        }
        Folder(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// This executable running the test `name` alone, everything a home or a profile is found by inside `folder`.
#[allow(clippy::disallowed_methods, reason = "the test harness starts itself: no child of the app")]
fn own_process(name: &str, folder: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(std::env::current_exe().expect("this executable"));
    command.args(["--exact", name, "--nocapture"]).env(HOME, folder).current_dir(folder);
    for (variable, _) in std::env::vars_os() {
        let known = variable.to_string_lossy().to_uppercase();
        if ["GIT_", "CLAUDE", "MIGHTY_", "ANTHROPIC_", "OPENAI_", "CODEX_", "XDG_"].iter().any(|start| known.starts_with(start))
            && known != HOME
        {
            command.env_remove(variable);
        }
    }
    let home = folder.join("home");
    for variable in ["HOME", "USERPROFILE", "CFFIXED_USER_HOME", "XDG_CONFIG_HOME", "APPDATA", "LOCALAPPDATA"] {
        command.env(variable, &home);
    }
    for variable in ["TMPDIR", "TEMP", "TMP"] {
        command.env(variable, folder.join("tmp"));
    }
    // The person's and the machine's git settings are no part of a check (a signing key, a hooks folder).
    command.env("GIT_CONFIG_GLOBAL", folder.join("gitconfig")).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_TERMINAL_PROMPT", "0");
    command
}

/// The OS's process host, held to the programs a check needs: git, a shell, and this executable (the scripted agent).
struct Programs {
    real: Arc<dyn ProcessHost>,
    refused: Mutex<Vec<SpawnRequest>>,
}

impl ProcessHost for Programs {
    fn spawn(&self, request: SpawnRequest) -> BoxFuture<'_, mighty_platform::Result<Child>> {
        let name = request.program.file_stem().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let own = std::env::current_exe().is_ok_and(|exe| exe == request.program);
        if own || ["git", "sh", "cmd"].contains(&name.as_str()) {
            return self.real.spawn(request);
        }
        lock(&self.refused).push(request.clone());
        Box::pin(async move { Err(PlatformError::Refused(format!("{} is not started in a unit test", request.program.display()))) })
    }
}

/// The page's side of the bridge.
pub struct Page {
    host: Arc<Host>,
    pushed: Arc<Mutex<Vec<Value>>>,
    calls: std::sync::atomic::AtomicU64,
}

impl Page {
    fn new(host: &Arc<Host>) -> Page {
        let pushed: Arc<Mutex<Vec<Value>>> = Arc::default();
        let into = pushed.clone();
        host.app.listen_any(EVENT, move |event| {
            let Ok(message) = serde_json::from_str::<Value>(event.payload()) else { return };
            let mut pushed = lock(&into);
            match message.get("messages").and_then(Value::as_array).filter(|_| message["kind"] == "batch") {
                Some(messages) => pushed.extend(messages.iter().cloned()),
                None => pushed.push(message),
            }
        });
        Page { host: host.clone(), pushed, calls: Default::default() }
    }

    /// The first message `matching` takes, waited for.
    pub async fn message(&self, what: &str, matching: impl Fn(&Value) -> bool) -> Value {
        let found = || lock(&self.pushed).iter().find(|message| matching(message)).cloned();
        until(what, || found().is_some()).await;
        found().expect("just seen")
    }

    /// The page's call of `method`, over the bridge's own dispatcher; its result as the page gets it.
    pub async fn call(&self, method: &str, args: Value) -> Result<Value, String> {
        let id = 1 + self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (first, _) = tokio::sync::oneshot::channel();
        self.host.clone().dispatch(json!({ "kind": "call", "id": id, "method": method, "args": args }), first).await;
        let result = self.message(&format!("{method}'s result"), |m| m["kind"] == "result" && m["id"] == json!(id)).await;
        if result["ok"] == json!(true) {
            Ok(result.get("value").cloned().unwrap_or(Value::Null))
        } else {
            Err(result["error"].as_str().unwrap_or_default().to_string())
        }
    }

    /// The `n`th dialog (from 0) the host asked, waited for: its id and what it shows.
    pub async fn dialog(&self, n: usize) -> (u64, Value) {
        let dialogs = || lock(&self.pushed).iter().filter(|m| m["kind"] == "dialog").cloned().collect::<Vec<_>>();
        until("a dialog", || dialogs().len() > n).await;
        let dialog = dialogs().swap_remove(n);
        (dialog["id"].as_u64().expect("a dialog's id"), dialog["dialog"].clone())
    }

    /// The answer the page gives the dialog `id`.
    pub async fn answer(&self, id: u64, answer: Value) {
        self.call("dialogAnswer", json!({ "id": id, "answer": answer })).await.expect("dialogAnswer");
    }

    /// What the native surface `id` shows now (its view as the page has it); None once it is closed.
    pub fn surface(&self, id: &str) -> Option<Value> {
        let pushed = lock(&self.pushed);
        pushed.iter().rfind(|m| m["kind"] == "native" && m["id"] == json!(id)).and_then(|m| m.get("view")).cloned()
    }

    /// The native dialogs shown now, as (surface id, view).
    pub fn native_dialogs(&self) -> Vec<(String, Value)> {
        let ids: std::collections::BTreeSet<String> = {
            let pushed = lock(&self.pushed);
            let ids = pushed.iter().filter(|m| m["kind"] == "native").filter_map(|m| m["id"].as_str());
            ids.filter(|id| id.starts_with("dialog-")).map(str::to_string).collect()
        };
        ids.into_iter().filter_map(|id| self.surface(&id).map(|view| (id, view))).collect()
    }

    /// The control `aid` of the surface `id`, once it shows, used as the page uses it.
    pub async fn press(&self, id: &str, aid: &str, op: &str, value: Value) {
        fn control(node: &Value, aid: &str) -> Option<Value> {
            match node {
                Value::Object(fields) if fields.get("aid").is_some_and(|a| a == aid) => fields.get("id").cloned(),
                Value::Object(fields) => fields.values().find_map(|child| control(child, aid)),
                Value::Array(items) => items.iter().find_map(|child| control(child, aid)),
                _ => None,
            }
        }
        let found = || self.surface(id).and_then(|view| control(&view, aid));
        until(aid, || found().is_some()).await;
        let args = json!({ "view": id, "id": found().expect("just seen"), "op": op, "value": value });
        assert_ne!(self.call("nativeAction", args).await.expect("its result"), json!(false), "{aid} took nothing");
    }

    /// How many dialogs the host asked so far.
    pub fn dialogs(&self) -> usize {
        lock(&self.pushed).iter().filter(|m| m["kind"] == "dialog").count()
    }
}

/// A host over a profile of its own, and what stands around it.
pub struct World {
    /// The folder everything of this test is in.
    pub root: PathBuf,
    pub host: Arc<Host>,
    pub page: Page,
    /// The OS notifications the app showed.
    pub notices: Arc<RecordingNotifier>,
    pub platform: mighty_platform::Platform,
    programs: Arc<Programs>,
    _app: Mutex<tauri::App<Shell>>,
}

impl World {
    /// The host started as main.rs's setup starts it, without what draws (the menu, the window, the pet) or keeps the machine's time
    /// (the clocks, the updates, the retention schedule): a check calls those itself.
    fn new(root: &Path) -> Arc<World> {
        let temp = root.parent().expect("a folder in the temporary one");
        let inside = |path: &Path| path.starts_with(root);
        assert!(
            root.file_name().is_some_and(|name| name.to_string_lossy().starts_with("mh-"))
                && temp.is_dir()
                && inside(&std::env::temp_dir())
                && std::env::home_dir().is_some_and(|home| inside(&home))
                && inside(&crate::composer::dirs_home()),
            "a test host starts only in a folder of its own"
        );
        let notices = Arc::new(RecordingNotifier::default());
        let programs = Arc::new(Programs { real: crate::platform::process_host(), refused: Mutex::default() });
        let mut platform = fake::platform(root, crate::platform::profile().os);
        platform.processes = programs.clone();
        platform.notifier = notices.clone();
        // What a run's CLI gets: this process's own, already held to the test's folder.
        let values: BTreeMap<String, String> = std::env::vars().collect();
        platform.environment = Arc::new(FakeShellEnvironment::new(values));

        let data_dir = platform.paths.data_dir().to_path_buf();
        assert!(inside(&data_dir) && inside(platform.paths.local_dir()));
        std::fs::create_dir_all(&data_dir).expect("the profile");
        let mut store = Store::new(data_dir.clone(), None, true);
        store.lazy = true;
        store.load(&Locale::new("en")).expect("an empty profile loads");
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_dialog::init())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("the mock app");
        let host = Host::new(
            app.handle().clone(),
            data_dir.clone(),
            platform.processes.clone(),
            store,
            Locale::new("en"),
            "0.0.0-test".into(),
            None,
            crate::logfile::LogFile::new(root.join("logs")),
            None,
            crate::methods::registry(),
        );
        // The person's own switches: an update's pass holds the panes of the agent it looks at.
        let mut settings = host.view();
        settings.update(|state| (state.auto_update_clis, state.auto_update_plugins) = (Some(false), Some(false))).expect("the switches");
        drop(settings);
        crate::automation::wake::leave_the_os_alone();
        crate::notifications::allow_in_a_test();
        crate::files::start(&host, platform.paths.file_originals_dir());
        let folders = crate::workmap::Folders::new(platform.paths.as_ref(), true);
        let hooks = folders.hooks.clone();
        crate::workmap::configure(&host, folders);
        let rules = crate::antigravity::rules(
            Some(&root.join("home").join("agy").join("settings.json")),
            &data_dir.join(crate::antigravity::LEDGER),
            None,
            &[data_dir.clone(), platform.paths.local_dir().to_path_buf()],
        );
        let runs = crate::runs::Runs::start(
            &host,
            platform.processes.clone(),
            platform.environment.clone(),
            None,
            platform.paths.image_cache_dir(),
            data_dir.clone(),
            rules,
        );
        let exe = std::env::current_exe().expect("this executable").to_string_lossy().into_owned();
        let own = ["--exact", "test_host::the_scripted_agent", "--nocapture", "--", mighty_delegation::fake_claude::ARGUMENT];
        let mut arguments: Vec<String> = own.iter().map(ToString::to_string).collect();
        arguments.push(root.join("agent").to_string_lossy().into_owned());
        let claude = mighty_run::model::CliCommand::new(exe, arguments, Some(mighty_delegation::fake_claude::VERSION));
        runs.catalog.set_override("claude", Some(claude));
        crate::runs::start_checkpoints(&host, data_dir.join("snapshots"), hooks);
        crate::delegation::start(&host);
        crate::pane_worktree::start(&host);
        app.manage(host.clone());
        app.manage(platform.prefs.clone());
        app.manage(crate::platform::Ports {
            terminals: Arc::new(RecordingTerminalLauncher::default()),
            fonts: Arc::new(fake::FakeFonts(vec![])),
            https: platform.https.clone(),
            notifier: notices.clone(),
        });
        app.manage(platform.paths.clone());
        let page = Page::new(&host);
        host.ready();
        // The switches above queued a save, and a save removes the files of panes the state does not list: on a slow machine it would
        // take a file the test has just written.
        host.saved();
        Arc::new(World { root: root.to_path_buf(), host, page, notices, platform, programs, _app: Mutex::new(app) })
    }

    /// The programs something tried to start that no test may.
    pub fn refused_programs(&self) -> Vec<PathBuf> {
        lock(&self.programs.refused).iter().map(|request| request.program.clone()).collect()
    }

    /// The folder and arguments of each start of `program` that was refused, but for the app's reads (`reading::Neutral`: each in a new
    /// folder of its own).
    pub fn refused_starts(&self, program: &Path) -> Vec<(PathBuf, Vec<String>)> {
        let refused = lock(&self.programs.refused);
        let read = |request: &SpawnRequest| request.cwd.file_name().is_some_and(|n| n.to_string_lossy().starts_with("mighty-read-"));
        let runs = refused.iter().filter(|request| request.program == program && !read(request));
        runs.map(|request| (request.cwd.clone(), request.args.clone())).collect()
    }

    /// `arguments` run by git in `folder`, which must be in the test's own; what it printed, or its complaint.
    pub async fn try_git(&self, folder: &Path, arguments: &[&str]) -> Result<String, String> {
        assert!(folder.starts_with(&self.root), "git only in the test's folder");
        let git = crate::pane_worktree::places().expect("the worktrees' place").git;
        let folder = folder.to_string_lossy();
        let ran = mighty_delegation::git::run(&git, arguments, &folder, 60.0).await.expect("git is installed and answers");
        if ran.exit_code == 0 { Ok(ran.stdout.trim().to_string()) } else { Err(ran.stderr) }
    }

    /// [`World::try_git`] that must work.
    pub async fn git(&self, folder: &Path, arguments: &[&str]) -> String {
        self.try_git(folder, arguments).await.unwrap_or_else(|error| panic!("git {arguments:?}: {error}"))
    }

    /// A repository `name` with one commit on `main`, its identity its own.
    pub async fn repository(&self, name: &str) -> PathBuf {
        let folder = self.root.join(name);
        std::fs::create_dir_all(&folder).expect("the repository's folder");
        self.git(&folder, &["init", "-q", "-b", "main"]).await;
        for (key, value) in [("user.name", "Mighty Test"), ("user.email", "test@example.invalid"), ("core.autocrlf", "false")] {
            self.git(&folder, &["config", key, value]).await;
        }
        write(&folder.join("README.md"), "start\n");
        self.commit(&folder, "Start").await;
        folder
    }

    /// Everything in `folder` committed; the commit.
    pub async fn commit(&self, folder: &Path, message: &str) -> String {
        self.git(folder, &["add", "--all"]).await;
        self.git(folder, &["commit", "-q", "-m", message]).await;
        self.git(folder, &["rev-parse", "HEAD"]).await
    }

    /// `folder` as the active workspace, allowed as opening it allows it.
    pub fn workspace(&self, folder: &Path) -> Workspace {
        assert!(folder.starts_with(&self.root), "a workspace only in the test's folder");
        let workspace = self.host.approve_local(folder).expect("an approved workspace");
        self.host
            .view()
            .update(|state| {
                state.workspaces_mut().push(workspace.clone());
                state.active_workspace_id = workspace.id.clone();
            })
            .expect("the workspace added");
        workspace
    }

    /// A Claude pane `id` in `workspace` that asks before nothing it does (its agent is the scripted one).
    pub fn pane(&self, workspace: &Workspace, id: &str) -> RunSession {
        RunSession {
            id: Some(id.into()),
            workspace_id: workspace.id.clone(),
            title: Some(id.into()),
            provider: Some("claude".into()),
            settings: Some(RunSettings { permission_mode: "acceptEdits".into(), ..RunSettings::default() }),
            ..RunSession::default()
        }
    }

    pub fn add_pane(&self, pane: RunSession) {
        self.host.view().update(|state| state.sessions_mut().push(Arc::new(pane))).expect("the pane added");
    }

    pub fn session(&self, id: &str) -> Option<RunSession> {
        self.host.view().snapshot.session(id).map(|pane| RunSession::clone(pane))
    }

    /// What the pane `id`'s log says, one line an entry.
    pub fn said(&self, id: &str) -> String {
        let session = self.session(id).expect("the pane");
        session.logs().iter().map(|entry| entry.text().to_string()).collect::<Vec<_>>().join("\n")
    }

    /// The banner's text now (the window's error line).
    pub fn banner(&self) -> Option<String> {
        self.host.view().error.clone()
    }

    /// Whether the app showed an OS notification titled `title`.
    pub fn notified(&self, title: &str) -> bool {
        self.notices.shown().iter().any(|notice| notice.title == title)
    }

    /// What the scripted agent saw and did in `folder` (`fake_claude`'s log); None when none ran there.
    pub fn agent_log(&self, folder: &Path) -> Option<String> {
        std::fs::read_to_string(self.root.join("agent").join("logs").join(format!("{}.jsonl", agent_key(folder)))).ok()
    }

    /// What the scripted agent does in `folder`: its n-th turn for the n-th prompt of one run (`fake_claude`'s steps).
    pub fn script(&self, folder: &Path, turns: Value) {
        write(&self.root.join("agent").join("scripts").join(format!("{}.json", agent_key(folder))), &json!({ "turns": turns }).to_string());
    }
}

/// The scripted agent's name for a folder (Claude Code's project folder name).
fn agent_key(folder: &Path) -> String {
    folder.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

pub fn write(file: &Path, text: &str) {
    std::fs::create_dir_all(file.parent().expect("a file in a folder")).expect("its folder");
    std::fs::write(file, text).expect("a written file");
}

/// Waits until `holds`, looked at again and again; the test fails when it never does.
#[track_caller]
pub fn until(what: &str, holds: impl Fn() -> bool) -> impl Future<Output = ()> {
    let (what, from) = (what.to_string(), std::panic::Location::caller());
    async move {
        let end = Instant::now() + PATIENCE;
        while !holds() {
            assert!(Instant::now() < end, "never came: {what} ({from})");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

/// The scripted Claude of a run, started by the app as the CLI: this executable, this test and, after `--fake-claude`, the CLI's own
/// arguments. Without them there is nothing to check.
#[test]
fn the_scripted_agent() {
    let arguments: Vec<String> = std::env::args().collect();
    let Some(at) = arguments.iter().position(|a| a == mighty_delegation::fake_claude::ARGUMENT) else { return };
    // The harness has begun a line of its own ("test … ") by now.
    println!();
    let code = mighty_delegation::fake_claude::run(Path::new(&arguments[at + 1]), &arguments[at + 2..], crate::platform::process_host());
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    host_test!(a_test_host_answers_the_page_and_stays_in_its_own_folder, |world| {
        let repo = world.repository("repo").await;
        world.workspace(&repo);
        let status = world.page.call("memoryPolicyStatus", Value::Null).await.expect("a result");
        assert_eq!(status["writes"], json!(true));
        assert!(world.page.call("noSuchMethod", Value::Null).await.is_err());
        assert!(world.host.data_dir.starts_with(&world.root));
        assert!(world.host.approve_local(&repo).is_ok());
    });

    host_test!(a_test_host_starts_no_agent_of_the_person, |world| {
        let program = world.root.join("claude");
        let asked = world.host.processes.spawn(SpawnRequest::new(&program, ["--version"], &world.root)).await;
        assert!(matches!(asked, Err(PlatformError::Refused(_))));
        assert_eq!(world.refused_programs(), [program]);
    });

    #[test]
    #[should_panic(expected = "a test host starts only in a folder of its own")]
    fn a_test_host_does_not_start_beside_a_real_profile() {
        World::new(&std::env::temp_dir().join("mh-elsewhere"));
    }
}
