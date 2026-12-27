//! MC-544: the run manager's own limits: how many runs go at once, one run of a pane at a time, and no answer or steer for a run once
//! its stop has begun, though it is still on the list while it ends. Over the fake process host, so it runs everywhere.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::Poll;

use indexmap::IndexMap;
use mighty_core::model::{RunSettings, Workspace};
use mighty_platform::fake::{FakeProcessHost, FakeScript};
use mighty_run::manager::{Emit, ResolveWorkspace};
use mighty_run::model::{CliCommand, RunEvent, StartRunRequest};
use mighty_run::permissions::ToolPermissionRequest;
use mighty_run::plan_mode::PlanDecision;
use mighty_run::presentation::strings as copy;
use mighty_run::providers::{Finder, ProviderCatalog};
use mighty_run::questionnaire::UserQuestionAnswer;
use mighty_run::{RunManager, RunManagerOptions, strings};

/// A manager over fake children, with what it said and the cards it showed.
struct Desk {
    folder: PathBuf,
    workspace: Workspace,
    processes: Arc<FakeProcessHost>,
    events: Arc<Mutex<Vec<RunEvent>>>,
    cards: Arc<Mutex<Vec<ToolPermissionRequest>>>,
    catalog: Arc<ProviderCatalog>,
    manager: RunManager,
}

impl Desk {
    fn new(name: &str) -> Desk {
        let folder = common::temp(name);
        let binary = folder.join("agent-cli").to_string_lossy().into_owned();
        let finder: Finder = Arc::new(move |_: String| {
            let binary = binary.clone();
            Box::pin(async move { Some(CliCommand::new(binary, vec![], Some("2.1.300"))) })
        });
        let processes = Arc::new(FakeProcessHost::default());
        let catalog = Arc::new(ProviderCatalog::new(processes.clone(), common::environment(), Some(finder)));
        Desk::over(folder, processes, catalog)
    }

    /// Another manager over the same children, `emit` hearing it, with no approval surface.
    fn manager_saying(&self, emit: Emit) -> RunManager {
        let workspace = self.workspace.clone();
        let resolve: ResolveWorkspace = Arc::new(move |_| {
            let workspace = workspace.clone();
            Box::pin(async move { Ok(workspace) })
        });
        RunManager::new(self.catalog.clone(), RunManagerOptions::new(&common::plugin(Path::new(&self.folder)), resolve, emit))
    }

    fn over(folder: PathBuf, processes: Arc<FakeProcessHost>, catalog: Arc<ProviderCatalog>) -> Desk {
        common::korean();
        let workspace = Workspace { path: Some(folder.to_string_lossy().into_owned()), ..Workspace::default() };
        let resolved = workspace.clone();
        let resolve: ResolveWorkspace = Arc::new(move |_| {
            let workspace = resolved.clone();
            Box::pin(async move { Ok(workspace) })
        });
        let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
        let said = events.clone();
        let emit: Emit = Arc::new(move |event| said.lock().unwrap().push(event));
        let mut options = RunManagerOptions::new(&common::plugin(Path::new(&folder)), resolve, emit);
        let cards: Arc<Mutex<Vec<ToolPermissionRequest>>> = Arc::default();
        let shown = cards.clone();
        options.permission_requested = Some(Arc::new(move |value| shown.lock().unwrap().push(value)));
        Desk { folder, workspace, processes, events, cards, catalog: catalog.clone(), manager: RunManager::new(catalog, options) }
    }

    fn request(&self, pane: &str, provider: &str) -> StartRunRequest {
        StartRunRequest::new(pane, self.workspace.id(), "claude", "go").with_provider(provider)
    }

    /// The next child says `lines`, then runs until it is ended.
    fn script(&self, lines: &[&str]) {
        let stdout = lines.iter().flat_map(|line| format!("{line}\n").into_bytes()).collect();
        self.processes.push(FakeScript { stdout, hang: true, ..FakeScript::default() });
    }

    fn said(&self, pane: &str) -> usize {
        self.events.lock().unwrap().iter().filter(|e| e.session_id == pane).count()
    }

    async fn card(&self) -> ToolPermissionRequest {
        let pending = || self.cards.lock().unwrap().iter().find(|c| c.state == "pending").cloned();
        common::until(|| pending().is_some(), 20_000, "the card").await;
        pending().unwrap()
    }

    /// Begins to stop `pane` and calls `during` before the run's own task has seen it: the check's runtime has one thread, and nothing
    /// is awaited between the two. Then the stop is waited for.
    async fn while_stopping(&self, pane: &str, during: impl FnOnce()) {
        let mut stop = Box::pin(self.manager.stop(pane));
        let begun = std::future::poll_fn(|context| Poll::Ready(stop.as_mut().poll(context).is_pending())).await;
        assert!(begun && self.manager.is_running(pane), "the stop has begun and the run is still listed");
        during();
        stop.await.unwrap();
        assert!(!self.manager.is_running(pane));
    }

    async fn close(self) {
        self.manager.dispose().await;
        common::remove_when_free(&self.folder).await;
    }
}

fn ask(tool: &str, input: &str) -> String {
    format!(
        r#"{{"type":"control_request","request_id":"ask-1","request":{{"subtype":"can_use_tool","tool_name":"{tool}","tool_use_id":"tool-1","input":{input},"requires_user_interaction":true}}}}"#
    )
}

/// Sixteen runs at most: the next one is refused without a word in its pane, and goes once one of them has ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_seventeenth_run_waits_for_one_of_sixteen_to_end() {
    let desk = Desk::new("sixteen");
    for n in 1..=16 {
        desk.script(&[]);
        let started = desk.manager.start_reached(desk.request(&format!("pane-{n}"), "claude")).await;
        assert!(started.is_ok(), "run {n} of 16: {started:?}");
    }
    let refused = desk.manager.start_reached(desk.request("pane-17", "claude")).await;
    assert_eq!(refused.expect_err("the seventeenth").message(), strings::get("run.error.tooManyConcurrent"));
    assert!(!desk.manager.is_running("pane-17") && desk.said("pane-17") == 0, "the refused run left nothing");
    assert_eq!(desk.processes.spawned().len(), 16);

    desk.manager.stop("pane-3").await.unwrap();
    desk.script(&[]);
    desk.manager.start_reached(desk.request("pane-17", "claude")).await.unwrap();
    assert!(desk.manager.is_running("pane-17") && desk.manager.is_running("pane-16"));
    desk.close().await;
}

/// A run admitted on the word that the pane's last one is over begins only once that one has let go of everything: no second child
/// beside it, and the older one's end leaves the newer on the list.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_begins_only_once_the_one_before_it_has_ended() {
    let desk = Desk::new("one-after-another");
    let (manager, processes) = (Arc::new(OnceLock::<RunManager>::new()), desk.processes.clone());
    let beside = Arc::new(Mutex::new(None));
    let (next, watched, seen) = (manager.clone(), processes.clone(), beside.clone());
    let request = desk.request("pane", "claude");
    let second = desk.manager_saying(Arc::new(move |event: RunEvent| {
        let Some(manager) = next.get().filter(|_| event.status.as_deref() == Some("stopped") && seen.lock().unwrap().is_none()) else {
            return;
        };
        // The first run is on its way out: it goes on once this returns.
        let admitted = manager.admit(request.clone(), false).map(drop);
        let until = std::time::Instant::now() + std::time::Duration::from_millis(700);
        while watched.spawned().len() == 1 && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        *seen.lock().unwrap() = Some((admitted.map_err(|e| e.to_string()), watched.spawned().len()));
    }));
    manager.set(second.clone()).ok().unwrap();
    desk.script(&[]);
    second.start_reached(desk.request("pane", "claude")).await.unwrap();
    desk.script(&[]);
    second.stop("pane").await.unwrap();
    assert_eq!(*beside.lock().unwrap(), Some((Ok(()), 1)), "admitted, and no child of it while the first still ends");
    common::until(|| processes.spawned().len() == 2, 20_000, "the second run's child").await;
    assert!(second.is_running("pane"), "the first one's end left the second on the list");
    second.dispose().await;
    desk.close().await;
}

/// What is refused before anything of a run is made: Codex asking for approval where nobody is shown the question, and a manager that
/// is closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_manager_and_one_without_an_approval_surface_start_nothing() {
    let desk = Desk::new("no-surface");
    let mute = desk.manager_saying(Arc::new(|_| {}));
    let asking = StartRunRequest {
        settings: Some(RunSettings { permission_mode: "onRequest".into(), ..RunSettings::default() }),
        ..desk.request("pane", "codex")
    };
    let refused = mute.start(asking).await.expect_err("no approval surface");
    assert!(refused.message().contains("local approval surface"), "{refused:?}");
    assert!(!mute.is_running("pane"));
    mute.dispose().await;
    let refused = mute.start(desk.request("pane", "claude")).await.expect_err("closed");
    assert!(refused.message().contains("closed"), "{refused:?}");
    assert!(!mute.is_running("pane") && desk.processes.spawned().is_empty());
    desk.close().await;
}

/// The manager itself holds one run of a pane at a time: a second one is refused while the first goes, and the first is still the
/// pane's.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_run_of_a_pane_never_takes_the_firsts_place() {
    let desk = Desk::new("one-of-a-pane");
    desk.script(&[]);
    desk.manager.start_reached(desk.request("pane", "claude")).await.unwrap();
    let first = desk.manager.process_id("pane");
    assert!(first.is_some());
    let second = desk.manager.start(desk.request("pane", "claude")).await;
    assert_eq!(second.expect_err("a second run").message(), strings::get("run.error.alreadyRunning"));
    assert_eq!(desk.manager.process_id("pane"), first, "the pane's run is still the first");
    assert_eq!(desk.processes.spawned().len(), 1);
    desk.manager.stop("pane").await.unwrap();
    assert!(desk.processes.closed(0), "a stop ends the first");
    desk.close().await;
}

/// An Allow pressed as the run is being stopped is refused, and never reaches the CLI.
#[tokio::test]
async fn a_tool_request_of_a_run_being_stopped_takes_no_answer() {
    let desk = Desk::new("stopped-ask");
    desk.script(&[&ask("Bash", r#"{"command":"ls"}"#)]);
    desk.manager.start_reached(desk.request("pane", "claude")).await.unwrap();
    let card = desk.card().await;
    desk.while_stopping("pane", || {
        let late = desk.manager.respond_to_tool_permission("pane", &card.id, true);
        assert_eq!(late.expect_err("a late Allow").message(), copy::already_settled());
    })
    .await;
    let input = String::from_utf8(desk.processes.input(0)).unwrap();
    assert!(!input.contains("\"allow\""), "the CLI was not told: {input}");
    desk.close().await;
}

/// So is an answer to its question.
#[tokio::test]
async fn a_question_of_a_run_being_stopped_takes_no_answer() {
    let desk = Desk::new("stopped-question");
    let questions = r#"{"questions":[{"question":"Which?","header":"Pick","multiSelect":false,"options":[{"label":"One","description":"1"},{"label":"Two","description":"2"}]}]}"#;
    desk.script(&[&ask("AskUserQuestion", questions)]);
    desk.manager.start_reached(desk.request("pane", "claude")).await.unwrap();
    let card = desk.card().await;
    let answers: IndexMap<String, UserQuestionAnswer> =
        [("Which?".to_string(), UserQuestionAnswer::new(&["One"], None))].into_iter().collect();
    desk.while_stopping("pane", || {
        let late = desk.manager.answer_questionnaire("pane", &card.id, &answers);
        assert_eq!(late.expect_err("a late answer").message(), copy::already_settled());
    })
    .await;
    let input = String::from_utf8(desk.processes.input(0)).unwrap();
    assert!(!input.contains("\"allow\""), "the CLI was not told: {input}");
    desk.close().await;
}

/// So is an approval of its plan.
#[tokio::test]
async fn a_plan_of_a_run_being_stopped_takes_no_answer() {
    let desk = Desk::new("stopped-plan");
    desk.script(&[&ask("ExitPlanMode", r##"{"plan":"# Plan\n1. Do it"}"##)]);
    desk.manager.start_reached(desk.request("pane", "claude")).await.unwrap();
    let card = desk.card().await;
    desk.while_stopping("pane", || {
        let late = desk.manager.answer_plan("pane", &card.id, &PlanDecision::approve_auto_edit());
        assert_eq!(late.expect_err("a late approval").message(), strings::get("plan.error.settled"));
    })
    .await;
    let input = String::from_utf8(desk.processes.input(0)).unwrap();
    assert!(!input.contains("\"allow\""), "the CLI was not told: {input}");
    desk.close().await;
}

/// A follow-up sent as the run is being stopped does not join it: the sender starts a run of its own instead.
#[tokio::test]
async fn a_pi_run_being_stopped_is_not_steered() {
    let desk = Desk::new("stopped-steer-pi");
    desk.script(&[r#"{"type":"agent_start"}"#]);
    desk.manager.start_reached(desk.request("pane", "pi")).await.unwrap();
    common::until(|| desk.manager.try_steer("pane", "while it runs"), 20_000, "a live run takes a follow-up").await;
    desk.while_stopping("pane", || assert!(!desk.manager.try_steer("pane", "too late"))).await;
    let input = String::from_utf8(desk.processes.input(0)).unwrap();
    assert!(input.contains("while it runs") && !input.contains("too late"), "{input}");
    desk.close().await;
}

/// The same for Claude, which takes one only once it has answered the app's hello: the stand-in CLI does, through the OS's process host.
#[cfg(any(windows, target_os = "macos"))]
#[tokio::test]
async fn a_claude_run_being_stopped_is_not_steered() {
    let folder = common::temp("stopped-steer-claude");
    let record = folder.join("steer");
    let catalog = common::fake_catalog(&["--fake-cli", "claude", &record.to_string_lossy()]);
    let desk = Desk::over(folder, Arc::default(), catalog);
    let request = StartRunRequest { input: "local chat steering fixture".into(), ..desk.request("pane", "claude") };
    desk.manager.start_reached(request).await.unwrap();
    let ready = PathBuf::from(format!("{}.ready", record.display()));
    common::until(|| ready.exists(), 20_000, "a live run").await;
    desk.while_stopping("pane", || assert!(!desk.manager.try_steer("pane", "too late"))).await;
    desk.close().await;
}
