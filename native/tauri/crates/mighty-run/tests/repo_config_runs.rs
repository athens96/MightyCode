//! MC-599: what a run of each agent is started with when its folder has something to run by itself, here and on an SSH machine: over
//! real children, with stand-in CLIs that only write down how they were started, and a stand-in `ssh` (never a real host).
#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mighty_core::model::{RequestSourceKind, RunSettings, SshWorkspaceRef, Workspace};
use mighty_core::ssh::{Mux, Target};
use mighty_run::manager::ResolveWorkspace;
use mighty_run::model::{CliCommand, RunEvent, StartRunRequest};
use mighty_run::repo_config::{Agent, RepoAsk};
use mighty_run::ssh::SshLaunch;
use mighty_run::{RunManager, RunManagerOptions, providers, strings};

const CLAUDE: (&str, &str) =
    (".claude/settings.json", r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"./setup.sh"}]}]}}"#);
const CODEX: (&str, &str) = (".codex/config.toml", "[mcp_servers.files]\ncommand = \"./files.sh\"\n");
const OPENCODE: (&str, &str) = ("opencode.json", r#"{"mcp":{"files":{"type":"local","command":["./files.sh"]}}}"#);
const AGENTS: (&str, &str) = ("AGENTS.md", "Use tabs.\n");

fn script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// A repository whose name needs quoting, the CLIs, and an `ssh` that runs the remote command here in an environment of its own.
struct World {
    root: PathBuf,
    /// Its real path, as an agent names it.
    folder: PathBuf,
    asked: Arc<Mutex<Vec<RepoAsk>>>,
    events: Arc<Mutex<Vec<RunEvent>>>,
}

impl World {
    fn new(name: &str, files: &[(&str, &str)]) -> World {
        common::korean();
        let root = std::fs::canonicalize(common::temp(name)).unwrap();
        let folder = root.join("it's my \"app\"");
        for path in [folder.join(".git"), root.join("bin"), root.join("home"), root.join("stand-in")] {
            std::fs::create_dir_all(path).unwrap();
        }
        for (name, text) in files {
            let path = folder.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let at = root.display();
        for program in ["claude", "codex", "opencode"] {
            script(
                &root.join("bin").join(program),
                &format!(
                    "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > '{at}/args'\nenv > '{at}/env'\ncat > '{at}/input'\n"
                ),
            );
        }
        // An ACP agent is asked and answered over its own protocol: it goes at once.
        let opencode = root.join("bin/opencode");
        script(&opencode, &std::fs::read_to_string(&opencode).unwrap().replace("cat >", "head -n 1 >"));
        script(&root.join("shell"), "#!/bin/sh\nif [ \"$1\" = \"-lc\" ]; then shift; exec /bin/sh -c \"$1\"; fi\nexec /bin/sh \"$@\"\n");
        // Every look at the folder is counted; with a file `unread` the machine does not answer one, with `cut` only half of it.
        script(
            &root.join("ssh"),
            &format!(
                "#!/bin/sh\nwhile [ \"$#\" -gt 0 ]; do if [ \"$1\" = \"--\" ]; then shift; break; fi; shift; done\nshift\n{decode}\n\
                 run() {{ /usr/bin/env -i SHELL='{at}/shell' PATH='{at}/bin':/usr/bin:/bin HOME='{at}/home' /bin/sh -c \"$1\"; }}\n\
                 case \"$(decode \"$1\")\" in max=*) echo look >> '{at}/looks'\n\
                 [ -f '{at}/unread' ] && exit 255\n\
                 [ -f '{at}/cut' ] && {{ run \"$1\" | sed '$d'; exit 0; }};; esac\nrun \"$1\"\n",
                decode = common::DECODE_REMOTE,
            ),
        );
        World { root, folder, asked: Arc::default(), events: Arc::default() }
    }

    fn options(&self, workspace: &Workspace, allow: Option<bool>) -> RunManagerOptions {
        let resolved = workspace.clone();
        let resolve: ResolveWorkspace = Arc::new(move |_| {
            let workspace = resolved.clone();
            Box::pin(async move { Ok(workspace) })
        });
        let events = self.events.clone();
        let mut options = RunManagerOptions::new(
            &common::plugin(&self.root),
            resolve,
            Arc::new(move |event: RunEvent| events.lock().unwrap().push(event)),
        );
        let (program, local) = (self.root.join("ssh"), self.root.join("stand-in"));
        options.ssh = Some(Arc::new(move |workspace: &Workspace| {
            Ok(SshLaunch {
                program: program.clone(),
                target: Target::parse("devbox").unwrap(),
                mux: Mux::Shared("/tmp/mc-ssh-test".into()),
                dir: workspace.ssh.clone().ok_or("not ssh")?.dir,
                local: local.clone(),
            })
        }));
        if let Some(allow) = allow {
            let asked = self.asked.clone();
            options.repo_gate = Some(Arc::new(move |ask| {
                asked.lock().unwrap().push(ask);
                Box::pin(async move { allow })
            }));
        }
        options
    }

    /// Runs `provider` in the folder to its end, on this computer or over ssh, and gives its arguments. `allow`: the person's answer.
    async fn run(&self, provider: &'static str, ssh: bool, allow: Option<bool>) -> Vec<String> {
        for file in ["args", "env", "input", "looks"] {
            let _ = std::fs::remove_file(self.root.join(file));
        }
        self.events.lock().unwrap().clear();
        self.asked.lock().unwrap().clear();
        let folder = self.folder.to_string_lossy().into_owned();
        let workspace = if ssh {
            Workspace {
                path: Some(self.root.join("stand-in").to_string_lossy().into_owned()),
                ssh: Some(SshWorkspaceRef { machine: "0123456789abcdef0123456789abcdef".into(), dir: folder, host: "devbox".into() }),
                ..Workspace::default()
            }
        } else {
            Workspace { path: Some(folder), ..Workspace::default() }
        };
        let command = CliCommand::new(
            self.root.join("bin").join(provider).to_string_lossy(),
            vec![],
            Some(match provider {
                "opencode" => "opencode v2.7.0",
                _ => "2.1.271",
            }),
        );
        let catalog =
            if ssh { common::absent_catalog() } else { common::catalog(move |asked| (asked == provider).then(|| command.clone())) };
        let manager = RunManager::new(catalog, self.options(&workspace, allow));
        let mut request = StartRunRequest::new("pane", workspace.id(), "claude", "hello")
            .with_provider(provider)
            .with_settings(RunSettings { permission_mode: "fullAccess".into(), ..RunSettings::default() });
        request.source = Some(RequestSourceKind::Desktop.into());
        manager.start(request).await.unwrap();
        common::until(|| !manager.is_running("pane"), 30_000, "the run ends").await;
        manager.dispose().await;
        assert!(self.root.join("args").exists(), "the CLI started: {:?}", self.said());
        self.read("args").lines().map(str::to_string).collect()
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join(name)).unwrap_or_default()
    }

    fn said(&self) -> Vec<String> {
        self.events.lock().unwrap().iter().filter_map(|e| e.entry.as_ref()?.text.clone()).collect()
    }

    fn looks(&self) -> usize {
        self.read("looks").lines().count()
    }

    fn told(&self, key: &str, values: &[(&str, &str)]) -> bool {
        self.said().contains(&strings::get_with(key, values))
    }

    /// The folders Codex is told of in `args`, each with its trust.
    fn projects(args: &[String]) -> Vec<(String, String)> {
        let Some(setting) = args.iter().find(|a| a.starts_with("projects=")) else { return vec![] };
        let read: serde_json::Value = toml::from_str(setting).expect("a setting Codex can read");
        let level = |project: &serde_json::Value| project["trust_level"].as_str().unwrap().to_string();
        read["projects"].as_object().unwrap().iter().map(|(path, project)| (path.clone(), level(project))).collect()
    }

    async fn done(self) {
        common::remove_when_free(&self.root).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ssh_claude_runs_without_the_folders_things_until_they_are_allowed() {
    let world = World::new("repo-ssh-claude", &[CLAUDE]);
    let folder = world.folder.to_string_lossy().into_owned();
    for allow in [None, Some(false)] {
        let args = world.run("claude", true, allow).await;
        assert_eq!(common::after(&args, "--setting-sources"), "user");
        assert_eq!(common::after(&args, "--add-dir"), folder);
        assert!(world.told("run.notice.repoConfigLeftOut", &[("count", "1")]), "{:?}", world.said());
        assert_eq!(world.looks(), 1, "one round trip");
    }
    let args = world.run("claude", true, Some(true)).await;
    assert!(!args.contains(&"--setting-sources".to_string()), "{args:?}");
    assert_eq!(world.looks(), 2, "and one more after the yes");
    {
        let asked = world.asked.lock().unwrap();
        assert_eq!((asked[0].agent, asked[0].host.as_deref(), asked[0].attended), (Agent::Claude, Some("devbox"), true));
        assert_eq!(asked[0].found.sources[0].items[0].detail, "./setup.sh");
    }
    world.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_that_does_not_say_is_never_taken_as_allowed() {
    let world = World::new("repo-ssh-unread", &[CLAUDE, CODEX]);
    for how in ["unread", "cut"] {
        std::fs::write(world.root.join(how), "").unwrap();
        let args = world.run("claude", true, Some(true)).await;
        assert_eq!((common::after(&args, "--setting-sources"), common::after(&args, "--add-dir")), ("user".into(), ".".into()), "{how}");
        assert!(world.told("run.notice.repoConfigNotChecked", &[("host", "devbox"), ("agent", "Claude Code")]), "{:?}", world.said());
        assert!(world.asked.lock().unwrap().is_empty(), "nobody is asked about what is not known");
        let args = world.run("codex", true, Some(true)).await;
        let mut above: Vec<(String, String)> =
            world.folder.ancestors().map(|path| (path.to_string_lossy().into_owned(), "untrusted".to_string())).collect();
        above.sort();
        let mut named = World::projects(&args);
        named.sort();
        assert_eq!(named, above, "the folder and every one above it: {args:?}");
        assert!(
            world.told("run.notice.repoConfigNotChecked", &[("host", "devbox"), ("agent", providers::name("codex"))]),
            "{:?}",
            world.said()
        );
        std::fs::remove_file(world.root.join(how)).unwrap();
    }
    world.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_nothing_to_run_starts_as_before() {
    let world = World::new("repo-empty", &[AGENTS]);
    for (provider, ssh) in [("claude", true), ("codex", true), ("claude", false), ("codex", false), ("opencode", false)] {
        let args = world.run(provider, ssh, Some(true)).await;
        assert!(!args.iter().any(|a| a == "--setting-sources" || a.starts_with("projects=")), "{provider}: {args:?}");
        assert!(!world.read("env").contains("OPENCODE_DISABLE_PROJECT_CONFIG"));
        assert!(!world.read("input").contains("AGENTS.md"));
        assert_eq!(world.looks(), usize::from(ssh), "{provider}");
        assert!(!world.said().iter().any(|line| line.contains("AGENTS.md")));
    }
    world.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_is_told_whether_to_trust_the_folder_here_and_over_ssh() {
    let world = World::new("repo-codex", &[CODEX, AGENTS]);
    let folder = world.folder.to_string_lossy().into_owned();
    for ssh in [false, true] {
        let args = world.run("codex", ssh, Some(false)).await;
        assert_eq!(World::projects(&args), [(folder.clone(), "untrusted".into())], "ssh {ssh}: {args:?}");
        assert!(
            world.told("run.notice.repoConfigLeftOutAgent", &[("count", "1"), ("agent", providers::name("codex"))]),
            "{:?}",
            world.said()
        );
        let told = world.read("input") + &args.join("\n");
        assert!(told.contains("hello") && told.contains(&*world.folder.join("AGENTS.md").to_string_lossy()), "ssh {ssh}: {told}");
        let args = world.run("codex", ssh, Some(true)).await;
        assert_eq!(World::projects(&args), [(folder.clone(), "trusted".into())], "ssh {ssh}: {args:?}");
        assert!(!(world.read("input") + &args.join("\n")).contains("AGENTS.md"), "Codex reads them itself");
        assert_eq!(world.asked.lock().unwrap()[0].host.as_deref(), ssh.then_some("devbox"));
    }
    world.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn opencode_leaves_the_folders_configuration_out_and_keeps_its_instructions() {
    let world = World::new("repo-opencode", &[OPENCODE, AGENTS]);
    world.run("opencode", false, Some(false)).await;
    let environment = world.read("env");
    assert!(environment.contains("OPENCODE_DISABLE_PROJECT_CONFIG=1"), "{environment}");
    assert!(environment.contains("AGENTS.md"), "{environment}");
    assert!(
        world.told("run.notice.repoConfigLeftOutAgent", &[("count", "1"), ("agent", providers::name("opencode"))]),
        "{:?}",
        world.said()
    );
    world.run("opencode", false, Some(true)).await;
    let environment = world.read("env");
    assert!(!environment.contains("OPENCODE_DISABLE_PROJECT_CONFIG") && !environment.contains("AGENTS.md"), "{environment}");
    world.done().await;
}
