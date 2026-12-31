//! MC-544: what the run service checks before a request becomes a run, and what it puts back when the run never starts. A refused
//! start leaves the pane as it was: no line in its transcript, no status, no route, nothing spawned. Over the fake process host, so it
//! runs everywhere; no agent CLI is started.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use mighty_core::attachment::RunAttachment;
use mighty_core::model::{
    AppSnapshot, ContinuationLink, ForkedFrom, MirrorReference, PaneWorktree, RemoteWorkspaceReference, RunSession, RunSettings, Workspace,
};
use mighty_platform::fake::{FakeProcessHost, FakeScript};
use mighty_run::antigravity::permissions::AllowGrant;
use mighty_run::antigravity::{AntigravityRuleLeases, leases};
use mighty_run::computer_use::LocalChat;
use mighty_run::model::{CliCommand, StartRunRequest};
use mighty_run::providers::{Finder, ProviderCatalog};
use mighty_run::service::{Configure, RunService, RunServiceOptions};
use mighty_run::strings;
use tokio::sync::oneshot;

const PANE: &str = "pane";
const SOURCE: &str = "8cc9f04d-1f6e-487a-a773-41586e4f7f12";

/// A folder of the check's own with one workspace in it, and the fake children its runs start.
struct Desk {
    folder: PathBuf,
    workspace: Workspace,
    processes: Arc<FakeProcessHost>,
}

impl Desk {
    fn new(name: &str) -> Desk {
        common::korean();
        let folder = common::temp(name);
        let checkout = folder.join("workspace");
        std::fs::create_dir_all(&checkout).unwrap();
        let workspace = Workspace { name: Some("w".into()), path: Some(text(&checkout)), ..Workspace::default() };
        Desk { folder, workspace, processes: Arc::default() }
    }

    fn pane(&self) -> RunSession {
        RunSession { id: Some(PANE.into()), workspace_id: self.workspace.id.clone(), ..RunSession::default() }
    }

    fn request(&self, input: &str) -> StartRunRequest {
        StartRunRequest::new(PANE, self.workspace.id(), "claude", input)
    }

    /// The service holding `panes`, every agent found at once.
    fn service(&self, panes: Vec<RunSession>) -> RunService {
        let binary = text(&self.folder.join("agent-cli"));
        let finder: Finder = Arc::new(move |_: String| {
            let binary = binary.clone();
            Box::pin(async move { Some(CliCommand::new(binary, vec![], Some("2.1.300"))) })
        });
        self.service_with(panes, finder, None)
    }

    fn service_with(&self, panes: Vec<RunSession>, finder: Finder, configure: Option<Configure>) -> RunService {
        let snapshot = AppSnapshot {
            workspaces: Some(vec![self.workspace.clone()]),
            sessions: Some(panes.into_iter().map(Arc::new).collect()),
            active_workspace_id: self.workspace.id.clone(),
            ..AppSnapshot::default()
        };
        let catalog = Arc::new(ProviderCatalog::new(self.processes.clone(), common::environment(), Some(finder)));
        let options = RunServiceOptions {
            plugin_directory: common::plugin(&self.folder),
            permission_card: true,
            remote: None,
            configure,
            admitting: None,
            binding: None,
            delegation: None,
        };
        RunService::new(snapshot, catalog, options).0
    }

    /// `result` is the refusal `key`, and the pane is as if it had never been asked.
    fn refused<T: std::fmt::Debug>(&self, service: &RunService, result: mighty_run::Result<T>, key: &str, what: &str) {
        let error = result.expect_err(what);
        assert_eq!(error.message(), strings::get(key), "{what}");
        self.untouched(service, what);
    }

    fn untouched(&self, service: &RunService, what: &str) {
        let pane = pane_of(service);
        assert!(pane.logs().is_empty(), "{what}: nothing in the transcript: {:?}", pane.logs());
        assert_eq!(pane.status(), "idle", "{what}: the pane's status stays");
        assert!(!service.has_route(PANE) && !service.is_session_running(PANE), "{what}: no run of the pane");
        assert!(self.processes.spawned().is_empty(), "{what}: nothing was started");
    }

    async fn close(self, service: &RunService) {
        service.dispose().await;
        common::remove_when_free(&self.folder).await;
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn pane_of(service: &RunService) -> Arc<RunSession> {
    service.snapshot().session(PANE).unwrap().clone()
}

fn asked(service: &RunService) -> Vec<String> {
    pane_of(service).logs().iter().filter(|l| l.kind() == "user").map(|l| l.text().to_string()).collect()
}

/// A second request (or a run taken back from the daemon) for a pane whose run is going is refused by the service itself, before it
/// writes anything: the running one's status, route and transcript stay.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_run_on_a_running_pane_changes_nothing_of_the_first() {
    let desk = Desk::new("second-run");
    desk.processes.push(FakeScript { hang: true, ..FakeScript::default() });
    let service = desk.service(vec![desk.pane()]);
    assert_eq!(service.start_reached(desk.request("first")).await.unwrap(), Some(()));

    let busy = strings::get("run.error.alreadyRunning");
    let second = service.start(desk.request("second")).await;
    assert_eq!(second.expect_err("a second request").message(), busy);
    assert_eq!(asked(&service), ["first"], "the refused request is not in the transcript");
    let taken_back = service.adopt(desk.request("(continue)")).await;
    assert_eq!(taken_back.expect_err("a run taken back").message(), busy);

    assert_eq!(pane_of(&service).status(), "running", "the first run goes on");
    assert!(pane_of(&service).logs().iter().all(|l| l.kind() != "error"), "no error of the refusals in the pane");
    assert!(service.has_route(PANE) && service.is_session_running(PANE));
    assert_eq!(desk.processes.spawned().len(), 1);
    // Its route is still its own: a stop finds the run.
    service.stop(PANE).await.unwrap();
    assert_eq!(pane_of(&service).status(), "stopped");
    desk.close(&service).await;
}

/// A pane whose worktree folder is gone, and a delegated child that names no folder, never run in the workspace's own checkout instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_pane_without_its_worktree_is_refused_before_anything_is_written() {
    let desk = Desk::new("worktree-gone");
    let gone = RunSession { working_folder: Some(text(&desk.folder.join("gone"))), ..desk.pane() };
    let child = RunSession { parent_session_id: Some("parent".into()), ..desk.pane() };
    for (pane, what) in [(gone, "a worktree that is gone"), (child, "a child without a folder")] {
        let service = desk.service(vec![pane]);
        desk.refused(&service, service.start(desk.request("go")).await, "run.blocked.worktreeMissing", what);
        desk.refused(&service, service.adopt(desk.request("(continue)")).await, "run.blocked.worktreeMissing", what);
        service.dispose().await;
    }
    // The same pane runs once its folder is there.
    let tree = desk.folder.join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    let service = desk.service(vec![RunSession { working_folder: Some(text(&tree)), ..desk.pane() }]);
    service.start_reached(desk.request("go")).await.unwrap();
    assert_eq!(desk.processes.spawned()[0].cwd, tree, "and in that folder");
    desk.close(&service).await;
}

/// The agents that only work on this computer are refused for another computer's workspace, by name, before the request is recorded.
#[tokio::test(flavor = "multi_thread")]
async fn local_only_agents_are_refused_on_a_remote_workspace() {
    let mut desk = Desk::new("local-only");
    desk.workspace.remote = Some(RemoteWorkspaceReference {
        connection_id: Some("connection".into()),
        workspace_id: Some("there".into()),
        host_name: Some("other".into()),
        version: 2,
        mirror: false,
    });
    for provider in ["pi", "opencode", "hermes"] {
        let service = desk.service(vec![RunSession { provider: Some(provider.into()), ..desk.pane() }]);
        let started = service.start(desk.request("go").with_provider(provider)).await;
        desk.refused(&service, started, &format!("run.blocked.{provider}Remote"), provider);
        service.dispose().await;
    }
    common::remove_when_free(&desk.folder).await;
}

/// A request naming another workspace than the pane's, or another kind of pane, is no request of that pane; a closing service takes none.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_for_another_workspace_or_kind_and_one_while_closing_are_refused() {
    let desk = Desk::new("not-its-pane");
    let elsewhere = RunSession { workspace_id: Some("another".into()), ..desk.pane() };
    let shell = RunSession { kind: Some("shell".into()), ..desk.pane() };
    for (pane, what) in [(elsewhere, "another workspace's pane"), (shell, "a terminal")] {
        let service = desk.service(vec![pane]);
        desk.refused(&service, service.start(desk.request("go")).await, "run.error.sessionNotInWorkspace", what);
        desk.refused(&service, service.adopt(desk.request("(continue)")).await, "run.error.sessionNotInWorkspace", what);
        service.dispose().await;
    }
    let service = desk.service(vec![desk.pane()]);
    service.dispose().await;
    assert!(service.start(desk.request("go")).await.is_err() && service.adopt(desk.request("(continue)")).await.is_err());
    assert!(service.try_update(|_| panic!("a closing service asks for no change")).is_err());
    assert!(service.update_draft(PANE, "typed late").is_err());
    desk.untouched(&service, "a closing service");
    common::remove_when_free(&desk.folder).await;
}

/// A run kept in the background daemon goes back only to a pane of this computer that has the agent it was started with.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_run_goes_back_only_to_a_local_pane_of_its_own_agent() {
    let mut desk = Desk::new("adopt-whose");
    let service = desk.service(vec![desk.pane()]);
    assert!(service.adopt(desk.request("(continue)").with_provider("codex")).await.is_err(), "another agent's run");
    desk.untouched(&service, "another agent's run");
    service.dispose().await;
    desk.workspace.remote = Some(RemoteWorkspaceReference {
        connection_id: Some("connection".into()),
        workspace_id: Some("there".into()),
        host_name: None,
        version: 2,
        mirror: false,
    });
    let service = desk.service(vec![desk.pane()]);
    assert!(service.adopt(desk.request("(continue)")).await.is_err(), "another computer's pane");
    desk.untouched(&service, "another computer's pane");
    desk.close(&service).await;
}

/// The settings a computer-use chat may run with, and the request that carries it, resuming the pane's session.
fn chatting(desk: &Desk) -> (RunSession, StartRunRequest) {
    let settings = RunSettings { permission_mode: "acceptEdits".into(), ..RunSettings::default() };
    let pane = RunSession { settings: Some(settings.clone()), resume_id: Some(SOURCE.into()), ..desk.pane() };
    let mut request = desk.request("look at the page").with_settings(settings);
    request.resume_id = Some(SOURCE.into());
    request.local_computer_actions = LocalChat::capture(&pane, &desk.workspace, None);
    assert!(request.local_computer_actions.is_some());
    (pane, request)
}

/// A computer-use chat was allowed for the pane as it was when the person sent it. By the time it is admitted the pane is asked again:
/// one that resumes another session, has another permission mode or agent, or is no longer the person's own pane, is refused, and so is
/// a request that did not come from the editor.
#[tokio::test(flavor = "multi_thread")]
async fn a_computer_use_chat_is_checked_again_when_it_resumes_the_pane() {
    let desk = Desk::new("chat-recheck");
    let (pane, request) = chatting(&desk);
    let with = |change: &dyn Fn(&mut StartRunRequest)| {
        let mut request = request.clone();
        change(&mut request);
        request
    };
    let requests = [
        ("another session", with(&|r| r.resume_id = Some("11111111-2222-4333-8444-555555555555".into()))),
        ("no session", with(&|r| r.resume_id = None)),
        ("another permission mode", with(&|r| r.settings.as_mut().unwrap().permission_mode = "fullAccess".into())),
        ("another agent", with(&|r| r.provider = "codex".into())),
        ("an automatic run", with(&|r| r.unattended = true)),
        ("a run taken back", with(&|r| r.adopted = true)),
        ("a handoff", with(&|r| r.handoff_prefix = Some("summary".into()))),
        ("a mode of the run's own", with(&|r| r.permission_mode_override = Some("plan".into()))),
        ("a style's allowed tools", with(&|r| r.style_auto_allow = Some(["ToolSearch".to_string()].into_iter().collect()))),
    ];
    for (what, request) in requests {
        let service = desk.service(vec![pane.clone()]);
        desk.refused(&service, service.start(request).await, "computerUse.start.blocked", what);
        service.dispose().await;
    }
    // The pane became another's meanwhile.
    let owned = RunSession { owner_session_id: Some("owner".into()), ..pane.clone() };
    let service = desk.service(vec![owned]);
    desk.refused(&service, service.start(request.clone()).await, "computerUse.start.blocked", "a pane another one owns");
    service.dispose().await;
    // A mirrored pane runs on its host, which was asked nothing.
    let mirrored = RunSession {
        mirror: Some(MirrorReference {
            connection_id: "connection".into(),
            host_session_id: "there".into(),
            host_workspace_id: "workspace".into(),
            host_name: "other".into(),
        }),
        ..pane.clone()
    };
    let service = desk.service(vec![mirrored]);
    desk.refused(&service, service.start(request.clone()).await, "computerUse.start.blocked", "a mirrored pane");
    service.dispose().await;
    // Nothing changed: it runs.
    let service = desk.service(vec![pane]);
    service.start_reached(request).await.unwrap();
    assert_eq!(desk.processes.spawned().len(), 1);
    desk.close(&service).await;
}

/// A pane whose first request is due everything a first run takes: the worktree's note, the fork's session and summary, the
/// continuation's summary.
fn first_time(desk: &Desk, provider: &str) -> RunSession {
    let tree = desk.folder.join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    RunSession {
        provider: Some(provider.into()),
        working_folder: Some(text(&tree)),
        pane_worktree: Some(PaneWorktree {
            worktree_path: Some(text(&tree)),
            branch: Some("mighty/pane".into()),
            base_branch: Some("main".into()),
            base_commit: Some("0123456789abcdef0123456789abcdef01234567".into()),
            checkout: desk.workspace.path.clone(),
            port: 4141,
            ..PaneWorktree::default()
        }),
        resume_id: Some(SOURCE.into()),
        forked_from: Some(ForkedFrom {
            pane_id: "source".into(),
            mode: Some(ForkedFrom::CLI.into()),
            fork_pending: Some(true),
            handoff: Some("what the source did".into()),
            ..ForkedFrom::default()
        }),
        continued_from: Some(ContinuationLink {
            pane_id: "before".into(),
            title: None,
            provider: None,
            handoff: Some("what was left".into()),
        }),
        ..desk.pane()
    }
}

/// The first run's request: agy cannot fork a session, so the source's is let go of and both summaries are taken.
fn first_request(desk: &Desk) -> StartRunRequest {
    let mut request = desk.request("go on").with_provider("gemini");
    request.resume_id = Some(SOURCE.into());
    request
}

/// What the start took from the pane.
fn taken(service: &RunService) -> bool {
    let pane = pane_of(service);
    pane.pane_worktree.as_ref().unwrap().note_given == Some(true)
        && pane.forked_from.as_ref().unwrap().handoff.is_none()
        && pane.resume_id.is_none()
        && pane.continued_from.as_ref().unwrap().handoff.is_none()
}

/// The pane is due all of it again, as `before` was.
fn given_back(service: &RunService, before: &RunSession) {
    let pane = pane_of(service);
    assert_eq!(pane.pane_worktree, before.pane_worktree, "the worktree's note is still to come");
    assert_eq!(pane.forked_from, before.forked_from, "the fork is still pending");
    assert_eq!(pane.resume_id, before.resume_id, "with the session it forks");
    assert_eq!(pane.continued_from, before.continued_from, "the continuation still carries its summary");
}

/// The rules of a check's own agy settings; never the person's.
fn rules(folder: &Path, replace: leases::Replace) -> AntigravityRuleLeases {
    let settings = folder.join("agy").join("settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, "{}").unwrap();
    let probe: Arc<dyn mighty_platform::PathProbe> = Arc::new(mighty_platform::unsupported::Unsupported);
    let ledger = folder.join("app").join("antigravity-temporary-rules.json");
    // A removal is tried again: on Windows another process may hold the settings just written for a second or so.
    let retries = [1, 2].map(Duration::from_secs).to_vec();
    AntigravityRuleLeases::with_ports(&settings, Some(&ledger), Some(retries), Some(Duration::ZERO), replace, probe)
}

/// Waits until the ended run's `rule` is out of agy's settings: another thread takes it out, and the ledger lets go of it only once the
/// settings are seen without it. The last look may still write the settings after that, so it is waited for too.
async fn rule_gone(service: &RunService, rule: &str) {
    let rules = service.antigravity_rules().clone();
    let ledger = rules.ledger_path().expect("a ledger").to_path_buf();
    let recorded = || match std::fs::read_to_string(&ledger) {
        Ok(text) => text.contains(rule),
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    };
    common::until(|| !recorded(), 20_000, "the ended run's rule gone").await;
    tokio::task::spawn_blocking(move || rules.settled()).await.unwrap();
}

fn with_rules(rules: AntigravityRuleLeases) -> Option<Configure> {
    Some(Box::new(move |options| options.antigravity_rules = Some(rules)))
}

/// A run that ends before its process is up gives the pane back what its first request had taken, whether it failed or was stopped.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_run_that_never_got_up_gives_back_what_it_took() {
    let desk = Desk::new("never-up");
    // The agent's CLI is looked for until the check says what was found.
    for (stopped, waits) in [(false, true), (true, true), (false, false), (true, false)] {
        let (looking, reached) = oneshot::channel::<()>();
        let (found, answer) = oneshot::channel::<()>();
        let gate = Arc::new(Mutex::new(Some((looking, answer))));
        let finder: Finder = Arc::new(move |_: String| {
            let gate = gate.lock().unwrap().take();
            Box::pin(async move {
                if let Some((looking, answer)) = gate {
                    let _ = looking.send(());
                    let _ = answer.await;
                }
                None
            })
        });
        let before = first_time(&desk, "gemini");
        let folder = desk.folder.join(format!("stopped-{stopped}-waits-{waits}"));
        let service = Arc::new(desk.service_with(vec![before.clone()], finder, with_rules(rules(&folder, leases::portable_replace))));
        let starting = tokio::spawn({
            let (service, request) = (service.clone(), first_request(&desk));
            async move { if waits { service.start_reached(request).await } else { service.start(request).await } }
        });
        tokio::time::timeout(Duration::from_secs(20), reached).await.expect("the CLI is looked for").unwrap();
        assert!(taken(&service), "the start took them: {:?}", pane_of(&service));
        if stopped {
            service.stop(PANE).await.unwrap();
        }
        let _ = found.send(());
        let started = starting.await.unwrap();
        let (cancelled, status) = (matches!(started, Err(mighty_run::RunError::Cancelled(_))), if stopped { "stopped" } else { "error" });
        if waits {
            assert!(started.is_err() && cancelled == stopped, "{started:?}");
        } else {
            // MC-552: a phone's send returns before the process is up; its pane gets them back with the run's end.
            assert_eq!(started.unwrap(), Some(()));
            common::until(|| pane_of(&service).status() == status, 20_000, "the run ends").await;
        }
        assert_eq!(pane_of(&service).status(), status);
        given_back(&service, &before);
        service.dispose().await;
    }
    common::remove_when_free(&desk.folder).await;
}

/// A run whose process was up was told all of it: a stop or a failure after that gives nothing back, whether or not the send waited.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_run_that_was_up_keeps_what_it_took() {
    let desk = Desk::new("was-up");
    let binary = text(&desk.folder.join("agent-cli"));
    // A stop needs a send that waited: nothing else says the process is up.
    for (stopped, waits) in [(false, true), (true, true), (false, false)] {
        let what = format!("stopped {stopped}, waits {waits}");
        desk.processes.push(FakeScript { hang: stopped, exit_code: 7, ..FakeScript::default() });
        let binary = binary.clone();
        let finder: Finder = Arc::new(move |_: String| {
            let binary = binary.clone();
            Box::pin(async move { Some(CliCommand::new(binary, vec![], Some("1.0.0"))) })
        });
        let folder = desk.folder.join(format!("up-{stopped}-{waits}"));
        let service = desk.service_with(vec![first_time(&desk, "gemini")], finder, with_rules(rules(&folder, leases::portable_replace)));
        let before = desk.processes.spawned().len();
        let request = first_request(&desk);
        let started = if waits { service.start_reached(request).await } else { service.start(request).await };
        assert_eq!(started.unwrap(), Some(()), "{what}");
        if stopped {
            service.stop(PANE).await.unwrap();
        }
        let status = if stopped { "stopped" } else { "error" };
        common::until(|| pane_of(&service).status() == status, 20_000, "the run ends").await;
        assert_eq!(desk.processes.spawned().len(), before + 1, "{what}: its process was started");
        assert!(taken(&service), "{what}: {:?}", pane_of(&service));
        service.dispose().await;
    }
    common::remove_when_free(&desk.folder).await;
}

/// A swap of agy's settings held shut until the check lets it go.
static SWAPPING: AtomicBool = AtomicBool::new(false);
static OPEN: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

fn held_swap(temporary: &Path, target: &Path) -> std::io::Result<()> {
    SWAPPING.store(true, Ordering::SeqCst);
    let open = OPEN.0.lock().unwrap();
    drop(OPEN.1.wait_timeout_while(open, Duration::from_secs(30), |open| !*open).unwrap());
    leases::portable_replace(temporary, target)
}

/// A stop while the rules of an allowed Antigravity card go in comes before the runner has the request: nothing starts, the pane gets
/// back what the request had taken, and one with attachments says it was cancelled, so the composer keeps them.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_before_the_runner_has_the_request_gives_back_what_it_took() {
    const RULE: &str = "command(echo hi)";
    let desk = Desk::new("before-admission");
    let finder: Finder = Arc::new(|_: String| Box::pin(async { None }));
    let before = first_time(&desk, "gemini");
    let rules = rules(&desk.folder, held_swap);
    let service = Arc::new(desk.service_with(vec![before.clone()], finder, with_rules(rules)));
    for attached in [false, true] {
        SWAPPING.store(false, Ordering::SeqCst);
        *OPEN.0.lock().unwrap() = false;
        let mut request = first_request(&desk);
        request.antigravity_grant = Some(AllowGrant::new("agy-1", &[RULE], true));
        if attached {
            request.attachments = Some(vec![RunAttachment {
                id: "note".into(),
                name: "note.txt".into(),
                media_type: "text/plain".into(),
                data_base64: "aGk=".into(),
            }]);
        }
        let starting = tokio::spawn({
            let service = service.clone();
            async move { service.start(request).await }
        });
        common::until(|| SWAPPING.load(Ordering::SeqCst), 20_000, "the rules going in").await;
        assert!(taken(&service), "the start took them: {:?}", pane_of(&service));
        service.stop(PANE).await.unwrap();
        *OPEN.0.lock().unwrap() = true;
        OPEN.1.notify_all();
        let started = starting.await.unwrap();
        if attached {
            assert_eq!(started.expect_err("cancelled").message(), strings::get("run.error.attachmentSendCancelled"));
        } else {
            assert_eq!(started.unwrap(), None, "stopped, not failed");
        }
        assert_eq!(pane_of(&service).status(), "stopped");
        assert!(!service.has_route(PANE) && !service.is_session_running(PANE), "the runner never had it");
        assert!(pane_of(&service).logs().iter().all(|l| l.kind() != "error"));
        given_back(&service, &before);
        // Taking the rule out is a swap as well: a late one would be seen as the next start's, which finds its rule still there.
        rule_gone(&service, RULE).await;
    }
    desk.close(&service).await;
}
