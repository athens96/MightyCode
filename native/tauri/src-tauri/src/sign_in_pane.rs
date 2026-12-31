//! Mac stage M-J, `PlatformProfile::agent_sign_in` = `TerminalPane`: a CLI's sign-in opens as a shell pane of a local workspace with
//! its login command typed and run there (Swift `AppStore.startCLILogin`, AppStore+CLIAccounts.swift:66-101), where Windows opens a
//! console window of its own (the platform's `TerminalLauncher`). It is the accounts coordinator's `TerminalLauncher` on the Mac
//! (accounts.rs `sign_in_launcher`), so the sign-in's flow (the status read until it says signed in) is the same code.
//!
//! The setup screen's install runs the same way on the Mac ([`SetupPane`], Swift's setup terminal): its script typed into a shell pane,
//! where the user watches it and answers what a step asks. Without a local workspace to hold the pane, setup.rs hands the script to
//! Terminal.app instead (the platform's `TerminalLauncher`), and a sign-in goes there the same way (MC-593: the setup screen comes
//! before the first folder), its command in a script of its own.

use std::sync::Arc;

use mighty_platform::{AgentSignIn, BoxFuture, PlatformError, TerminalLaunch, TerminalLauncher, TerminalWindow};
use tauri::Manager;

use crate::host::Host;

/// Where a sign-in opens: the platform's terminal window (Windows, and any smoke, whose launcher records instead of opening), or a
/// pane of the window (the Mac).
pub fn sign_in_launcher(
    sign_in: AgentSignIn,
    smoke: bool,
    window: Arc<dyn TerminalLauncher>,
    pane: impl FnOnce() -> Arc<dyn TerminalLauncher>,
) -> Arc<dyn TerminalLauncher> {
    match sign_in {
        AgentSignIn::TerminalPane if !smoke => pane(),
        _ => window,
    }
}

/// A word as a POSIX shell reads it back unchanged: as it is when it is plain, else in single quotes.
fn quoted(word: &str) -> String {
    // `=`, `%` and `~` are plain inside a word only: first, they would make an assignment, a job or a home folder of it.
    let plain = !word.is_empty()
        && !word.starts_with(['=', '%', '~'])
        && word.chars().all(|c| c.is_ascii_alphanumeric() || "_./:@%+=,-~".contains(c));
    if plain { word.to_string() } else { format!("'{}'", word.replace('\'', r"'\''")) }
}

/// The line typed into the pane (Swift `CLIAccountSupport.loginCommand`): the command and its arguments, quoted for the shell, with
/// Bedrock's provider switch in front of its setup (`CLAUDE_CODE_USE_BEDROCK=1 claude /setup-bedrock`). None for no command.
pub fn command_line(launch: &TerminalLaunch) -> Option<String> {
    if launch.argv.first().is_none_or(|first| first.is_empty()) {
        return None;
    }
    let line = launch.argv.iter().map(|word| quoted(word)).collect::<Vec<_>>().join(" ");
    let bedrock = launch.argv.iter().any(|a| a == "/setup-bedrock")
        && launch.environment.get("CLAUDE_CODE_USE_BEDROCK").is_some_and(|value| value == "1");
    Some(if bedrock { format!("CLAUDE_CODE_USE_BEDROCK=1 {line}") } else { line })
}

const AGY: &str = "agy";

/// [`command_line`] as a workspace's pane gets it. MC-604: agy runs what the folder it starts in holds, and nobody was asked about the
/// workspace's here, so it signs in from the home folder.
fn pane_line(launch: &TerminalLaunch) -> Option<String> {
    let line = command_line(launch)?;
    let program = std::path::Path::new(launch.argv.first()?).file_stem()?;
    Some(if program == AGY { format!("cd ~ && {line}") } else { line })
}

/// The pane's title: the caller's, else Swift's ("{provider} sign-in", Bedrock's setup its own).
fn title(launch: &TerminalLaunch, locale: &mighty_core::locale::Locale) -> String {
    if let Some(title) = &launch.title {
        return title.clone();
    }
    if launch.argv.iter().any(|a| a == "/setup-bedrock") {
        return locale.get("settings.cliAccounts.bedrockTerminalTitle");
    }
    let program =
        launch.argv.first().map(|first| std::path::Path::new(first).file_stem().unwrap_or_default().to_string_lossy().into_owned());
    let provider = match program.as_deref() {
        Some(AGY) => "gemini",
        Some(name) => name,
        None => "claude",
    };
    let label = mighty_updates::cli_update::CliUpdateService::provider_label(provider);
    locale.get_with("loginRecovery.terminalTitle", &[("provider", label)])
}

/// The Mac's sign-in "window": a shell pane of the window, or a Terminal.app window while no local workspace can hold the pane.
pub struct PaneSignIn {
    pub app: crate::host::AppHandle,
    /// The platform's terminal window (Terminal.app).
    pub window: Arc<dyn TerminalLauncher>,
}

/// The Mac's setup install "window": a shell pane of the window with the setup script typed into it (the setup screen's
/// `TerminalLauncher` on the Mac, setup.rs `start_install`).
pub struct SetupPane {
    pub app: crate::host::AppHandle,
}

/// The pane holds no process of the launcher's: the sign-in is seen by its status, as a Windows Terminal tab's is.
pub struct Opened;

impl TerminalWindow for Opened {
    fn holds_command(&self) -> bool {
        false
    }
    fn wait(&self) -> BoxFuture<'_, mighty_platform::Result<i32>> {
        Box::pin(async { Ok(0) })
    }
}

/// Where the sign-in pane goes: the active workspace when it is on this computer, else the first that is (Swift `startCLILogin`);
/// None when there is none.
pub fn local_workspace(snapshot: &mighty_core::AppSnapshot) -> Option<String> {
    let local = |id: &str| snapshot.workspace(id).is_some_and(|w| w.is_local());
    let active = snapshot.active_workspace_id.clone().filter(|id| local(id));
    active.or_else(|| snapshot.workspaces().iter().find(|w| w.is_local()).map(|w| w.id().to_string()))
}

impl TerminalLauncher for PaneSignIn {
    fn open(&self, launch: TerminalLaunch) -> mighty_platform::Result<Box<dyn TerminalWindow>> {
        if let Some(host) = self.app.try_state::<Arc<Host>>().map(|host| host.inner().clone()) {
            let homeless = local_workspace(&host.view().snapshot).is_none();
            if homeless {
                return in_terminal_app(&host, self.window.as_ref(), launch).map_err(|error| {
                    host.log.line(&format!("sign-in: Terminal.app did not open: {error}"));
                    // What the person can do about it: a folder opened gives the sign-in its pane.
                    PlatformError::Refused(host.locale.get("settings.cliAccounts.noWorkspace"))
                });
            }
        }
        open_pane(&self.app, launch)
    }
}

/// The sign-in in Terminal.app, as setup.rs opens the install there: the line a pane would get, in a script in the setup's own folder
/// (this user's alone). Of the launch's environment only Bedrock's switch is written ([`command_line`]), never a value that could be
/// a secret; the rest is the login shell's own. Settings and the setup screen stay open: the person comes back to them.
fn in_terminal_app(host: &Host, window: &dyn TerminalLauncher, launch: TerminalLaunch) -> mighty_platform::Result<Box<dyn TerminalWindow>> {
    use mighty_tools::setup::{files, mac};
    let command = command_line(&launch).ok_or_else(|| PlatformError::Invalid("no command".into()))?;
    let folder = crate::setup::script_folder(host).ok_or_else(|| PlatformError::unsupported("setup folder", "open"))?;
    files::prepare_directory(crate::setup::of(host).files.as_ref(), &folder).map_err(PlatformError::Refused)?;
    let script = files::write_sign_in_script(&mac::sign_in_script(&command, &mac::home(&launch.environment)), &folder)?;
    let argv = mac::launch_arguments(&script.to_string_lossy());
    let opened = crate::setup::in_terminal_app(window, TerminalLaunch { argv, ..launch });
    if opened.is_err() {
        let _ = std::fs::remove_file(&script);
    }
    opened
}

impl TerminalLauncher for SetupPane {
    fn open(&self, launch: TerminalLaunch) -> mighty_platform::Result<Box<dyn TerminalWindow>> {
        open_pane(&self.app, launch)
    }
}

/// Settings and the setup screen close (Swift closes its sheet so the pane can be added); the chosen local workspace becomes the
/// active one and gets the shell pane now, so a refusal (no local workspace, the 128-pane limit) is the caller's error; then the
/// command is typed into it once its shell is up (styles.rs `type_into_pane`, Swift's `autoRun`).
fn open_pane(app: &crate::host::AppHandle, launch: TerminalLaunch) -> mighty_platform::Result<Box<dyn TerminalWindow>> {
    let Some(host) = app.try_state::<Arc<Host>>().map(|host| host.inner().clone()) else {
        return Err(PlatformError::unsupported("terminal pane", "open"));
    };
    let command = pane_line(&launch).ok_or_else(|| PlatformError::Invalid("no command".into()))?;
    let refused = |key: &str| PlatformError::Refused(host.locale.get(key));
    let workspace = {
        let mut view = host.view();
        let workspace = local_workspace(&view.snapshot).ok_or_else(|| refused("settings.cliAccounts.noWorkspace"))?;
        if !mighty_core::add_pane::has_room(&view.snapshot) {
            return Err(refused("settings.cliAccounts.tooManyPanes"));
        }
        if view.snapshot.active_workspace_id.as_deref() != Some(workspace.as_str()) {
            crate::frame::select_workspace(&mut view, &workspace).map_err(PlatformError::Refused)?;
        }
        workspace
    };
    crate::settings::close(&host);
    crate::native::close(&host, mighty_tools::view::SETUP_SURFACE);
    let pane_id = mighty_core::wire::new_id();
    let (made, named) = (pane_id.clone(), title(&launch, &host.locale));
    let added = crate::frame::add_pane_to(&host, Some(&workspace), "shell", "claude", None, move |pane| mighty_core::model::RunSession {
        id: Some(made),
        title: Some(named),
        ..pane
    });
    match added {
        Ok(true) => {}
        Ok(false) => return Err(refused("settings.cliAccounts.terminalFailed")),
        Err(error) => return Err(PlatformError::Refused(error)),
    }
    host.schedule();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = crate::styles::type_into_pane(&host, &pane_id, &command, true).await {
            host.log.line(&format!("terminal pane: {error}"));
        }
    });
    Ok(Box::new(Opened))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_platform::fake::RecordingTerminalLauncher;
    use std::collections::BTreeMap;

    /// `PlatformProfile::agent_sign_in` over both values: Windows' console window, the Mac's pane; a smoke keeps its recording window.
    #[test]
    fn the_sign_in_opens_where_the_profile_says() {
        let window: Arc<dyn TerminalLauncher> = Arc::new(RecordingTerminalLauncher::default());
        let pane: Arc<dyn TerminalLauncher> = Arc::new(RecordingTerminalLauncher::default());
        let windows = sign_in_launcher(mighty_platform::PlatformProfile::windows().agent_sign_in, false, window.clone(), || pane.clone());
        let mac = sign_in_launcher(mighty_platform::PlatformProfile::macos().agent_sign_in, false, window.clone(), || pane.clone());
        let smoke = sign_in_launcher(AgentSignIn::TerminalPane, true, window.clone(), || pane.clone());
        assert!(Arc::ptr_eq(&windows, &window) && Arc::ptr_eq(&mac, &pane) && Arc::ptr_eq(&smoke, &window));
    }

    /// The typed line is Swift's login command, each word read back as given by the shell; Bedrock's setup carries its switch.
    #[test]
    fn the_typed_line_is_the_login_command() {
        let launch = |argv: &[&str], environment: &[(&str, &str)]| TerminalLaunch {
            argv: argv.iter().map(|a| a.to_string()).collect(),
            environment: environment.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>(),
            ..TerminalLaunch::default()
        };
        assert_eq!(command_line(&launch(&["claude", "auth", "login"], &[])).as_deref(), Some("claude auth login"));
        assert_eq!(
            command_line(&launch(&["/Users/me/.local/bin/claude", "/setup-bedrock"], &[("CLAUDE_CODE_USE_BEDROCK", "1")])).as_deref(),
            Some("CLAUDE_CODE_USE_BEDROCK=1 /Users/me/.local/bin/claude /setup-bedrock")
        );
        assert_eq!(command_line(&launch(&["/Users/me/my tools/agy", "it's"], &[])).as_deref(), Some(r"'/Users/me/my tools/agy' 'it'\''s'"));
        assert_eq!(command_line(&launch(&["agy", "~x", "=y", "%1", "a=b"], &[])).as_deref(), Some("agy '~x' '=y' '%1' a=b"));
        assert_eq!(command_line(&launch(&[], &[])), None);
        assert_eq!(pane_line(&launch(&["/Users/me/.local/bin/agy"], &[])).as_deref(), Some("cd ~ && /Users/me/.local/bin/agy"));
        assert_eq!(pane_line(&launch(&["claude", "auth", "login"], &[])).as_deref(), Some("claude auth login"));
        let l = mighty_core::locale::Locale::new("en");
        assert_eq!(title(&launch(&["/opt/bin/agy"], &[]), &l), "Antigravity sign-in");
        assert_eq!(title(&launch(&["claude", "/setup-bedrock"], &[]), &l), "Claude Bedrock setup");
    }

    /// Mac integration review 16: the typed line through M-A's real PTY host, as the sign-in pane types it into a zsh pane (Swift
    /// `startCLILogin` runs its `loginCommand` there): every word arrives as given, the quoted ones included.
    #[cfg(target_os = "macos")]
    #[tokio::test(flavor = "multi_thread")]
    async fn the_typed_line_reaches_a_real_shell_word_for_word() {
        let words = ["it's", "~x", "=y", "%1", "a b", "a=b"];
        let mut argv = vec!["/usr/bin/printf".to_string(), "[%s]".to_string()];
        argv.extend(words.iter().map(|w| w.to_string()));
        let line = command_line(&TerminalLaunch { argv, ..TerminalLaunch::default() }).unwrap();
        let host = crate::platform::pty_host();
        let shell = std::path::PathBuf::from("/bin/zsh");
        let request = mighty_platform::PtyRequest {
            args: host.shell_arguments(&shell, None, true),
            program: shell,
            cwd: std::fs::canonicalize(std::env::temp_dir()).unwrap(),
            env: BTreeMap::from([("PATH".to_string(), "/usr/bin:/bin".to_string()), ("TERM".to_string(), "xterm-256color".to_string())]),
            size: mighty_platform::PtySize { columns: 200, rows: 24 },
        };
        let mut session = host.open(request).await.unwrap();
        assert!(session.control.write(format!("{line}\r").as_bytes()));
        let expected: String = words.iter().map(|w| format!("[{w}]")).collect();
        let mut seen = String::new();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        // The terminal's echo of the typed line holds the words quoted; only the command's own output holds them bracketed.
        while !seen.contains(&expected) && std::time::Instant::now() < until {
            match tokio::time::timeout(std::time::Duration::from_millis(500), session.output.recv()).await {
                Ok(Some(chunk)) => seen.push_str(&String::from_utf8_lossy(&chunk)),
                Ok(None) => break,
                Err(_) => {}
            }
        }
        session.control.close().await.unwrap();
        assert!(seen.contains(&expected), "every word as given: {seen:?}");
    }

    #[cfg(target_os = "macos")]
    fn sign_in(host: &Host, window: &Arc<RecordingTerminalLauncher>) -> PaneSignIn {
        PaneSignIn { app: host.app.clone(), window: window.clone() }
    }

    #[cfg(target_os = "macos")]
    fn scripts(host: &Host) -> usize {
        std::fs::read_dir(crate::setup::script_folder(host).unwrap()).map_or(0, |entries| entries.count())
    }

    #[cfg(target_os = "macos")]
    crate::test_host::host_test!(
        /// MC-593: before the first folder the sign-in opens in Terminal.app, as one script in the setup's own folder: every word
        /// reaches the command as given, no value of the environment but Bedrock's switch is written, and the script is gone once it ran.
        a_sign_in_without_a_workspace_opens_in_terminal_app,
        |world| {
            use std::os::unix::fs::PermissionsExt as _;
            let home = world.root.join("it's home");
            std::fs::create_dir_all(&home).unwrap();
            let words = ["it's", "~x", "=y", "%1", "a b", "$HOME", "`id`", "/setup-bedrock"];
            let mut argv =
                vec!["/bin/sh".to_string(), "-c".into(), r#"printf '[%s]' "$CLAUDE_CODE_USE_BEDROCK" "$PWD" "$@""#.into(), "sh".into()];
            argv.extend(words.iter().map(ToString::to_string));
            let environment = BTreeMap::from([
                ("HOME".to_string(), home.to_string_lossy().into_owned()),
                ("CLAUDE_CODE_USE_BEDROCK".to_string(), "1".to_string()),
                ("ANTHROPIC_API_KEY".to_string(), "sk-secret-value".to_string()),
            ]);
            let window = Arc::new(RecordingTerminalLauncher::default());
            sign_in(&world.host, &window).open(TerminalLaunch { argv, environment, ..TerminalLaunch::default() }).expect("Terminal.app");

            let opened = window.opened();
            assert_eq!((opened.len(), opened[0].argv.len()), (1, 1), "one script, no arguments");
            let script = std::path::PathBuf::from(&opened[0].argv[0]);
            let folder = script.parent().unwrap();
            assert!(folder.starts_with(&world.root) && script.extension().is_some_and(|e| e == "command"));
            assert_eq!(std::fs::metadata(folder).unwrap().permissions().mode() & 0o777, 0o700);
            assert!(!std::fs::read_to_string(&script).unwrap().contains("sk-secret-value"));
            let processes = crate::platform::process_host();
            let values = BTreeMap::from([("HOME".to_string(), home.to_string_lossy().into_owned())]);
            let bash = std::path::Path::new(mighty_tools::setup::mac::BASH);
            let request = processes.cli_request(bash, &[script.to_string_lossy().into_owned()], &world.root, &values).unwrap();
            let limit = std::time::Duration::from_secs(20);
            let ran = mighty_tools::process::run(processes.as_ref(), request, None, limit, 1 << 16).await.unwrap();
            let place = std::fs::canonicalize(&home).unwrap();
            let expected: String = ["1", &place.to_string_lossy()].iter().chain(&words).map(|w| format!("[{w}]")).collect();
            assert_eq!(ran.output.replace(&*home.to_string_lossy(), &place.to_string_lossy()), expected);
            assert!(!script.exists(), "the script removed itself");
        }
    );

    #[cfg(target_os = "macos")]
    crate::test_host::host_test!(
        /// MC-593: Terminal.app that does not open either says why in the person's words, and leaves no script behind.
        a_sign_in_nothing_can_open_says_why,
        |world| {
            let window = Arc::new(RecordingTerminalLauncher::default());
            window.refuse();
            let launch = TerminalLaunch { argv: vec!["claude".into(), "auth".into(), "login".into()], ..TerminalLaunch::default() };
            let refused = sign_in(&world.host, &window).open(launch).err();
            let sentence = world.host.locale.get("settings.cliAccounts.noWorkspace");
            assert!(matches!(refused, Some(PlatformError::Refused(said)) if said == sentence));
            assert_eq!(scripts(&world.host), 0);
        }
    );

    #[cfg(target_os = "macos")]
    crate::test_host::host_test!(
        /// With a local workspace the sign-in is a shell pane of the window, and Terminal.app is not asked.
        a_sign_in_with_a_workspace_opens_in_a_pane,
        |world| {
            let repo = world.repository("repo").await;
            world.workspace(&repo);
            let window = Arc::new(RecordingTerminalLauncher::default());
            let launch = TerminalLaunch { argv: vec!["claude".into(), "auth".into(), "login".into()], ..TerminalLaunch::default() };
            sign_in(&world.host, &window).open(launch).expect("a pane");
            assert!(window.opened().is_empty() && scripts(&world.host) == 0);
            let view = world.host.view();
            assert!(view.snapshot.sessions().iter().any(|pane| pane.kind() == "shell" && pane.title() == "Claude sign-in"));
        }
    );

    /// The pane goes to the active workspace when it is local, else the first local one; none when every workspace is remote.
    #[test]
    fn the_pane_goes_to_a_local_workspace() {
        use mighty_core::model::{RemoteWorkspaceReference, Workspace};
        let remote = |id: &str| Workspace {
            id: Some(id.into()),
            remote: Some(RemoteWorkspaceReference {
                connection_id: Some("c".into()),
                workspace_id: Some("w".into()),
                host_name: None,
                version: 2,
                mirror: false,
            }),
            ..Workspace::default()
        };
        let local = |id: &str| Workspace { id: Some(id.into()), path: Some(format!("/w/{id}")), ..Workspace::default() };
        let state = |workspaces: Vec<Workspace>, active: &str| mighty_core::AppSnapshot {
            workspaces: Some(workspaces),
            active_workspace_id: Some(active.into()),
            ..mighty_core::AppSnapshot::default()
        };
        assert_eq!(local_workspace(&state(vec![local("a"), local("b")], "b")).as_deref(), Some("b"));
        assert_eq!(local_workspace(&state(vec![remote("r"), local("b")], "r")).as_deref(), Some("b"));
        assert_eq!(local_workspace(&state(vec![remote("r")], "r")), None);
    }
}
