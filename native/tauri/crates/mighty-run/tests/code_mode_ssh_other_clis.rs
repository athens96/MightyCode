//! What a run of an SSH workspace gets of Claude Code's Code Mode variable when the person's shell on this computer sets it: a Codex
//! run keeps the far side's own value (the app's switch is for Claude runs only), a Claude run is headless (`0`).
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::{Arc, Mutex};

use mighty_core::model::{SshWorkspaceRef, Workspace};
use mighty_core::ssh::{Mux, Target};
use mighty_run::code_mode::ENV;
use mighty_run::manager::ResolveWorkspace;
use mighty_run::model::{RunEvent, StartRunRequest};
use mighty_run::providers::{Finder, ProviderCatalog};
use mighty_run::ssh::SshLaunch;
use mighty_run::{RunManager, RunManagerOptions};

fn script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// The variable the far side's CLI of `provider` started with, when this computer's shell has `local` and the far side's own
/// environment has `far`.
async fn far_value(name: &str, provider: &str, local: Option<&str>, far: Option<&str>) -> String {
    common::korean();
    let root = common::temp(name);
    let (home, bin, dir, stand_in) = (root.join("home"), root.join("bin"), root.join("work"), root.join("stand-in"));
    for folder in [&home, &bin, &dir, &stand_in] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let cli = format!("#!/bin/sh\nprintf '%s' \"${{{ENV}-unset}}\" > '{root}/variable'\ncat > /dev/null\n", root = root.display());
    for program in ["claude", "codex", "pi", "agy"] {
        script(&bin.join(program), &cli);
    }
    script(&root.join("shell"), "#!/bin/sh\nif [ \"$1\" = \"-lc\" ]; then shift; exec /bin/sh -c \"$1\"; fi\nexec /bin/sh \"$@\"\n");
    // The far side: an environment of its own, as a real machine has.
    let own = far.map(|value| format!("{ENV}='{value}' ")).unwrap_or_default();
    let ssh = root.join("ssh");
    script(
        &ssh,
        &format!(
            "#!/bin/sh\nwhile [ \"$#\" -gt 0 ]; do if [ \"$1\" = \"--\" ]; then shift; break; fi; shift; done\nshift\n\
             exec /usr/bin/env -i {own}SHELL='{root}/shell' PATH='{bin}':/usr/bin:/bin HOME='{home}' /bin/sh -c \"$1\"\n",
            root = root.display(),
            bin = bin.display(),
            home = home.display()
        ),
    );
    let workspace = Workspace {
        path: Some(stand_in.to_string_lossy().into_owned()),
        ssh: Some(SshWorkspaceRef {
            machine: "0123456789abcdef0123456789abcdef".into(),
            dir: dir.to_string_lossy().into_owned(),
            host: "devbox".into(),
        }),
        ..Workspace::default()
    };
    let resolved = workspace.clone();
    let resolve: ResolveWorkspace = Arc::new(move |_| {
        let workspace = resolved.clone();
        Box::pin(async move { Ok(workspace) })
    });
    let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let list = events.clone();
    let mut options = RunManagerOptions::new("", resolve, Arc::new(move |event: RunEvent| list.lock().unwrap().push(event)));
    let (program, folder) = (ssh.clone(), stand_in.clone());
    options.ssh = Some(Arc::new(move |workspace: &Workspace| {
        let reference = workspace.ssh.clone().ok_or("not ssh")?;
        Ok(SshLaunch {
            program: program.clone(),
            target: Target::parse("devbox").unwrap(),
            mux: Mux::Shared("/tmp/mc-ssh-test".into()),
            dir: reference.dir,
            local: folder.clone(),
        })
    }));
    // This computer's shell, as the app reads it.
    let mut values: BTreeMap<String, String> = std::env::vars().filter(|(name, _)| name != ENV).collect();
    if let Some(local) = local {
        values.insert(ENV.into(), local.into());
    }
    let finder: Finder = Arc::new(|_provider: String| Box::pin(async { None }));
    let environment = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(values));
    let manager = RunManager::new(Arc::new(ProviderCatalog::new(common::processes(), environment, Some(finder))), options);
    manager.start(StartRunRequest::new("pane", workspace.id(), "claude", "hello").with_provider(provider)).await.unwrap();
    common::until(|| !manager.is_running("pane"), 30_000, "the run ends").await;
    let value = std::fs::read_to_string(root.join("variable")).unwrap_or_else(|_| {
        format!("the far CLI never started: {:?}", events.lock().unwrap().iter().filter_map(|e| e.entry.clone()).collect::<Vec<_>>())
    });
    manager.dispose().await;
    common::remove_when_free(&root).await;
    value
}

#[tokio::test(flavor = "multi_thread")]
async fn a_codex_run_on_an_ssh_machine_keeps_that_machines_own_value() {
    // Nothing set on this computer: the far side's own value stands (this is how it was before the change, and still is).
    assert_eq!(far_value("code-mode-ssh-codex-a", "codex", None, Some("0")).await, "0");
    assert_eq!(far_value("code-mode-ssh-codex-b", "codex", None, None).await, "unset");
    // The person's shell on this computer has 1 (how Claude Code's own documentation says to opt in).
    let (kept, unset) = (
        far_value("code-mode-ssh-codex-c", "codex", Some("1"), Some("0")).await,
        far_value("code-mode-ssh-codex-d", "codex", Some("1"), None).await,
    );
    assert_eq!((kept.as_str(), unset.as_str()), ("0", "unset"), "this computer's value went to the far side's Codex");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_claude_run_on_an_ssh_machine_is_headless() {
    assert_eq!(far_value("code-mode-ssh-claude-a", "claude", Some("1"), Some("1")).await, "0");
}
