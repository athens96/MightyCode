//! The run half of C# `DesktopService` (DesktopService.cs:97-127, 249-276, 299-416): starting a pane's request (`Launch`: the pane
//! retitled, its user entry and running state applied before the runner takes it), every run event applied to the state
//! (`Receive`: `AppSnapshot.Apply`, which runs `ClaudePlanMode.Record`), the routes that let a stop reach a run not started yet, the
//! answers to a run's requests, and the waiting tool-permission requests per pane (`ToolPermissionChanged`).
//!
//! Host-agnostic: no Tauri type. The service owns the state's copy it applies events to; what happened goes out through one
//! channel ([`ServiceEvent`]) in order — each applied event, each permission change, and when to save (at once at a run's end,
//! else on the host's save schedule, C#'s `QueueSave` and `ScheduleSave`).
//!
//! Antigravity's cards and the rules their continuations hold are [`antigravity`]'s (C# DesktopService.Antigravity.cs): each pane's
//! card ([`ServiceEvent::AntigravityCard`] when it changes), the rules a continuation puts in agy's settings before its run starts and
//! takes out when it ends, the card back with the reason when the continuation cannot start.
//!
//! Delegation (W7) hears every run's start and end and every closed pane through [`DelegationRunHooks`]; its ledger, merges and
//! notices are mighty-delegation's. A remote workspace's runs go through a [`RemoteRunner`] (C# DesktopService.Remote.cs, W8-D); the file
//! originals' pruning (W4), the style's own tool permissions (W6) and the known-session list (W4: [`ServiceEvent::RememberSession`]
//! hands the id to the host) are not here.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use mighty_core::graph::{GRAPH_PROVIDERS, MightyGraphRun};
use mighty_core::model::{AppSnapshot, PlanRecord, RequestSource, RunSession, Workspace};
use mighty_core::normalize;
use mighty_core::time::DateTimeOffset;
use mighty_core::wire;
use mighty_platform::BoxFuture;
use tokio::sync::mpsc;

use crate::antigravity::AntigravityRuleLeases;
use crate::apply;
use crate::attachments;
use crate::manager::{BindingFactory, RunManager, RunManagerOptions};
use crate::model::{RunEvent, StartRunRequest};
use crate::permissions::ToolPermissionRequest;
use crate::phase_models;
use crate::plan_mode::PlanDecision;
use crate::providers::{self, ProviderCatalog};
use crate::questionnaire::UserQuestionAnswer;
use crate::strings;
use crate::timing;
use crate::{Result, RunError, lock};

mod antigravity;

/// What the service tells its host, in order.
#[derive(Debug, Clone)]
pub enum ServiceEvent {
    /// An entry leaving the live 400-block window. Its successor anchors disk pagination.
    OlderLog { pane: String, before: String, entry: Box<mighty_core::model::LogEntry> },
    /// A run event as applied (C# `RunEventReceived`). `notice_turn_ended`: a notice turn ran before it and no longer does.
    Run { event: Box<RunEvent>, notice_turn_ended: bool },
    /// A request is about to start (C# `RequestStarting`).
    RequestStarting(Box<StartRunRequest>),
    /// A tool-permission request waiting in, or settled by, a local pane (C# `ToolPermissionChanged`): never a run event, never saved.
    ToolPermission(Box<ToolPermissionRequest>),
    /// Save the state now (a run's start and end: C# `QueueSave`).
    SaveNow,
    /// Save the state on the host's schedule (a streaming run: C# `ScheduleSave`).
    SaveSoon,
    /// A session id a pane started or resumed (C# `RememberSession`, the resume list's known sessions).
    RememberSession(String),
    /// A pane's Antigravity card came, went, or its answer moved (C# `AntigravityCardChanged`): the pane's id.
    AntigravityCard(String),
    /// In-memory session bodies changed without requiring an immediate disk save (e.g. idle bodies evicted to disk).
    Changed,
}

/// How a pane changed by [`RunService::update_pane`] is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneSave {
    /// At once (C# `QueueSave`: a shell exited or failed, a shell block's run ended).
    Now,
    /// On the host's schedule (C# `ScheduleSave`: a shell block's run streaming).
    Soon,
    /// With the next save anything else asks for (a shell's idle and running: a restart reads running as idle anyway).
    Later,
}

/// Where a remote runner hands its runs' events and tool requests (C# `AttachRemote`'s `Receive` and `ToolPermissionChanged`): they arrive
/// as a local run's do. Called from the runner's tasks while it applies a poll: each takes the service's lock briefly and never waits.
#[derive(Clone)]
pub struct RemoteSinks {
    pub event: Arc<dyn Fn(RunEvent) + Send + Sync>,
    pub permission: Arc<dyn Fn(ToolPermissionRequest) + Send + Sync>,
}

/// Another computer's runs, for a remote workspace's panes (C# `RemoteClientService`, W8-D's `RemoteClient`).
pub trait RemoteRunner: Send + Sync {
    /// Called once, as the service is made, with where the runs' events and tool requests go.
    fn attach(&self, sinks: RemoteSinks);
    /// C# `EnsureConnectedAsync` and `StartRemoteAsync`'s check: connected now (reconnecting first when it is not; the first send after
    /// launch reads the key from the vault), on a connection that still shares the workspace (else `remote.workspace.error.notShared`).
    fn connect(&self, workspace: Workspace) -> BoxFuture<'_, Result<()>>;
    /// C# `StartAsync(request, workspace)`: the host took the run (Ok), or it was stopped before (`RunError::Cancelled`).
    fn start(&self, request: StartRunRequest, workspace: Workspace) -> BoxFuture<'_, Result<()>>;
    fn stop(&self, session_id: String) -> BoxFuture<'_, Result<()>>;
    fn respond_to_tool_permission(&self, session_id: String, request_id: String, allow: bool) -> BoxFuture<'_, Result<()>>;
    fn answer_questions(
        &self,
        session_id: String,
        request_id: String,
        answers: IndexMap<String, UserQuestionAnswer>,
    ) -> BoxFuture<'_, Result<()>>;
    fn answer_plan(&self, session_id: String, request_id: String, decision: PlanDecision) -> BoxFuture<'_, Result<()>>;
    fn is_running(&self, session_id: &str) -> bool;
    /// C# `DisposeAsync`: the app quits; every run stops, on the host too.
    fn dispose(&self) -> BoxFuture<'_, ()>;
}

/// The remote mirror's panes (C# DesktopService.Mirror.cs, W9-J: mighty-remote's `remote::mirror::desk`): a pane that shows another
/// computer's pane (its `mirror` reference set). Its requests, stops and answers go to that computer; nothing of it runs here.
pub trait MirrorRunner: Send + Sync {
    /// C# `MirrorSubmitAsync`: the text and files as the host pane's next request; the host's word for what it did (`started`,
    /// `steered`, `queued`). A pane whose computer is not connected is refused before anything goes.
    fn submit(
        &self,
        session_id: String,
        text: String,
        attachments: Vec<mighty_core::attachment::RunAttachment>,
    ) -> BoxFuture<'_, Result<String>>;
    /// C# `MirrorStopAsync`.
    fn stop(&self, session_id: String) -> BoxFuture<'_, Result<()>>;
    /// C# `AnswerMirror` with `MirrorPermissionAsync`: sent without holding the caller; a failure is said by the mirror itself.
    fn respond_to_tool_permission(&self, session_id: String, request_id: String, allow: bool);
    /// C# `AnswerMirror` with `MirrorAnswersAsync`.
    fn answer_questions(&self, session_id: String, request_id: String, answers: IndexMap<String, UserQuestionAnswer>);
    /// C# `AnswerMirror` with `MirrorPlanAsync`.
    fn answer_plan(&self, session_id: String, request_id: String, decision: PlanDecision);
    /// C# `WakeMirrorFor`: the user looks at another workspace or pane (`UpdateAsync` moved the active ids). Never waits.
    fn looking_at(&self, workspace_id: &str);
}

/// What `Receive` learnt under the lock, for what follows it outside.
#[derive(Debug, Clone, Copy)]
struct Received {
    /// Delegation's ledger had a run of this launch going in the pane, and it ended now (C# `DelegationRunEnded`'s answer).
    delegation_ended: bool,
    /// A notice turn ran before the event and no longer does.
    notice_turn_ended: bool,
}

#[derive(Default)]
struct Route {
    started: bool,
    cancelled: bool,
    /// Which start this route is (C10): the temporary Antigravity rules it holds are released only by its own end.
    holder: u64,
    /// MC-552: what the request took from its pane, given back when the run ends before its process was up.
    taken: Option<Taken>,
}

/// What a pane's first request takes from it: told, forked or handed over once.
struct Taken {
    /// The pane worktree's `note_given` as it was.
    note_given: Option<Option<bool>>,
    /// The fork and the session it was to fork.
    forked: Option<(Option<mighty_core::model::ForkedFrom>, Option<String>)>,
    continued: Option<Option<mighty_core::model::ContinuationLink>>,
    /// Set once the run's process is up ([`crate::manager::Admitted::up`]); None before the runner has the request.
    up: Option<Arc<std::sync::atomic::AtomicBool>>,
}

impl Taken {
    fn give_back(self, state: &mut State, session_id: &str) {
        if self.up.is_some_and(|up| up.load(std::sync::atomic::Ordering::SeqCst)) {
            return;
        }
        for session in state.snapshot.sessions_mut().iter_mut().filter(|session| session.id() == session_id) {
            let mut held = RunSession::clone(session);
            if let (Some(note_given), Some(worktree)) = (self.note_given, held.pane_worktree.as_mut()) {
                worktree.note_given = note_given;
            }
            if let Some((forked, resume_id)) = &self.forked {
                held.forked_from = forked.clone();
                held.resume_id = resume_id.clone();
            }
            if let Some(continued) = &self.continued {
                held.continued_from = continued.clone();
            }
            *session = Arc::new(held);
        }
    }
}

struct State {
    snapshot: AppSnapshot,
    routes: HashMap<String, Route>,
    closing: bool,
    /// MC-38: the app quits keeping its work ([`RunService::letting_go`]): a run that ends now ends as the quit's.
    letting_go: bool,
}

/// What a service the host gave no Antigravity settings has (C5): leases that refuse every grant.
fn refusing_rules() -> AntigravityRuleLeases {
    AntigravityRuleLeases::refusing(&AntigravityRuleLeases::default_settings_path(None))
}

struct Shared {
    state: Mutex<State>,
    events: mpsc::UnboundedSender<ServiceEvent>,
    /// The waiting tool-permission requests of each pane, in the order they came.
    pending: Mutex<HashMap<String, IndexMap<String, ToolPermissionRequest>>>,
    /// Every pane's Antigravity card and the rules its continuation holds.
    antigravity: Mutex<antigravity::Desk>,
    /// agy's settings (`AntigravityRules`), set once the runner's options are made.
    antigravity_rules: OnceLock<AntigravityRuleLeases>,
    /// State of startup leftover cleanup in agy's settings (C# `InitializeAsync` awaits `RemoveLeftovers`): no agy run starts
    /// before cleanup succeeds, and if cleanup exhausts retries agy runs fail closed (P1-SEC-3).
    leftovers_removed: tokio::sync::watch::Receiver<antigravity::LeftoversState>,
    /// Delegation's hooks ([`RunServiceOptions::delegation`]).
    delegation: Option<Arc<dyn DelegationRunHooks>>,
    /// The snapshots of the runs' folders ([`RunService::set_checkpoints`]); none until the app sets them.
    checkpoints: OnceLock<crate::checkpoints::Checkpoints>,
}

impl Shared {
    /// `AntigravityRules`: the ones the host gave (`RunManagerOptions::antigravity_rules`), else leases that refuse every grant (C5): no
    /// rule ever lands in the user's real settings without a ledger.
    fn rules(&self) -> &AntigravityRuleLeases {
        self.antigravity_rules.get_or_init(refusing_rules)
    }

    fn send(&self, event: ServiceEvent) {
        let _ = self.events.send(event);
    }

    /// `Receive`: a valid event applied; a run's end saved at once, anything else on the schedule.
    fn receive(&self, value: RunEvent) {
        if !value.valid() {
            return;
        }
        let received = {
            let mut state = lock(&self.state);
            self.receive_locked(&mut state, &value)
        };
        self.after_receive(value, received);
    }

    /// `Receive` under the lock: the event applied, the route of a run that ended removed and its end told to delegation
    /// (`DelegationRunEnded`), the save asked for.
    fn receive_locked(&self, state: &mut State, value: &RunEvent) -> Received {
        let before = state.snapshot.session(&value.session_id).map(|s| s.graph_runs().to_vec()).unwrap_or_default();
        let prior = state.snapshot.session(&value.session_id).cloned();
        state.snapshot = apply::apply(&state.snapshot, value, DateTimeOffset::now());
        for event in older_logs(prior.as_deref(), state.snapshot.session(&value.session_id).map(|s| &**s)) {
            self.send(event);
        }
        let after = state.snapshot.session(&value.session_id).map(|s| s.graph_runs().to_vec()).unwrap_or_default();
        // A step's end comes with the checklist's events, a run's with its graph run's.
        if value.kind != "checkpoint" {
            self.ask_checkpoints(state, &value.session_id, &before, &after);
        }
        let ended = value.kind == "status" && matches!(value.status.as_deref(), Some("stopped" | "completed" | "error"));
        let mut delegation_ended = false;
        if ended {
            let taken = state.routes.remove(&value.session_id).and_then(|route| route.taken);
            // Under the lock that ends the run: the pane's next request finds all of it again.
            if let Some(taken) = taken.filter(|_| value.status.as_deref() != Some("completed")) {
                taken.give_back(state, &value.session_id);
            }
            delegation_ended = self.delegation.as_ref().is_some_and(|hooks| {
                hooks.ended(&value.session_id, value.status.as_deref().unwrap_or_default(), state.closing || state.letting_go)
            });
            self.send(ServiceEvent::SaveNow);
        } else {
            self.send(ServiceEvent::SaveSoon);
        }
        Received { delegation_ended, notice_turn_ended: apply::notice_turn_ended(&before, &after) }
    }

    /// The snapshots a run's step, turn or end just done is due (checkpoints.rs), asked of the worker with the folder the pane works in.
    fn ask_checkpoints(&self, state: &State, session_id: &str, before: &[MightyGraphRun], after: &[MightyGraphRun]) {
        let Some(checkpoints) = self.checkpoints.get() else { return };
        let due = crate::checkpoints::due(before, after);
        if due.is_empty() {
            return;
        }
        let Some(folder) = crate::checkpoints::folder_of(&state.snapshot, session_id) else { return };
        for (run_id, kind, label, step_key) in due {
            let base = crate::checkpoints::newest_tree(after, crate::checkpoints::request_of(&run_id));
            checkpoints.ask(crate::checkpoints::Job {
                session_id: session_id.to_string(),
                run_id,
                folder: folder.clone(),
                kind,
                label,
                step_key,
                base,
            });
        }
    }

    fn after_receive(&self, value: RunEvent, received: Received) {
        let Received { delegation_ended, notice_turn_ended } = received;
        self.receive_antigravity(&value);
        if value.kind == "resume"
            && let Some(resumed) = &value.resume_id
        {
            self.send(ServiceEvent::RememberSession(resumed.clone()));
        }
        let hooks = self.delegation.clone();
        let event = hooks.is_some().then(|| value.clone());
        self.send(ServiceEvent::Run { event: Box::new(value), notice_turn_ended });
        // After the host heard it (C# `RunEventReceived`, then `OfferDelegationPending` and `KickQueuedMerges`).
        if let (Some(hooks), Some(event)) = (hooks, event) {
            hooks.received(&event, delegation_ended, notice_turn_ended);
        }
    }

    /// `ReceiveToolPermission`: a request waiting or settled, kept per pane and handed to the host.
    fn tool_permission(&self, value: ToolPermissionRequest) {
        {
            let mut pending = lock(&self.pending);
            let pane = pending.entry(value.run_id.clone()).or_default();
            if value.state == "pending" {
                pane.insert(value.id.clone(), value.clone());
            } else {
                pane.shift_remove(&value.id);
            }
            if pane.is_empty() {
                pending.remove(&value.run_id);
            }
        }
        self.send(ServiceEvent::ToolPermission(Box::new(value)));
    }
}

/// The run half of C# `DesktopService`.
pub struct RunService {
    shared: Arc<Shared>,
    manager: RunManager,
    remote: Option<Arc<dyn RemoteRunner>>,
    admitting: Option<Admitting>,
    /// Per-pane normalize cache reused across `new`, `mirror_update`, and `try_update` so unchanged panes skip re-normalization.
    normalize_cache: Mutex<normalize::PaneCache>,
    /// Monotonic last-access timestamps per pane for idle body eviction.
    last_touched: Arc<Mutex<HashMap<String, Instant>>>,
    /// The remote mirror's panes (W9-J), set once by the app ([`RunService::set_mirror`]).
    mirror: OnceLock<Arc<dyn MirrorRunner>>,
    /// Reads the body of a pane the load left on disk (the store's `load_pane_body`), set once by the app.
    body_loader: OnceLock<BodyLoader>,
    /// Flushes/compacts and evicts a loaded pane's body to disk (the store's `evict_loaded_body`), set once by the app.
    body_evictor: OnceLock<BodyEvictor>,
}

/// Reads a pane's body from its file: the pane whole, or None when there is nothing to read (it is whole already).
pub type BodyLoader = Arc<dyn Fn(&RunSession) -> Option<RunSession> + Send + Sync>;

/// Evicts a loaded pane's body to disk: the cold pane with `body_on_disk: true`, or None if it could not be evicted.
/// It is given the pane as the service holds it now (which may be ahead of the store's last saved copy), and the cold copy it gives
/// back is built from that very pane.
pub type BodyEvictor = Arc<dyn Fn(&Arc<RunSession>) -> Option<RunSession> + Send + Sync>;

/// How the service is made.
pub struct RunServiceOptions {
    pub plugin_directory: String,
    /// The host can show the approval card (a Claude run then asks it over stdio).
    pub permission_card: bool,
    pub remote: Option<Arc<dyn RemoteRunner>>,
    /// Plugs the graph tracker, the image store, the Agent IO binding and the file originals into the runner.
    pub configure: Option<Configure>,
    /// Called with the pane's id once its route is marked started, just before the runner admits the request, under the service's
    /// lock (a stop asked for meanwhile waits for the admission). The checks' gate on that window; None in the app.
    pub admitting: Option<Admitting>,
    /// A pane's Agent IO and delegation binding (C# `AgentIOBinding`, W7-C: src-tauri agent_io.rs `factory`), put into the runner's
    /// options before [`RunServiceOptions::configure`] runs.
    pub binding: Option<BindingFactory>,
    /// Delegation's run ledger and child worktrees (C# DesktopService.Delegation.cs, W7-D: src-tauri delegation.rs `run_hooks`). None:
    /// no pane is a delegated child's and no run is recorded.
    pub delegation: Option<Arc<dyn DelegationRunHooks>>,
}

/// What delegation hears of the runs the service starts and ends (C# DesktopService.cs:189, 261-275, 346-351;
/// DesktopService.Delegation.cs:196-218, 369-371). `worktree_root`, `began` and `ended` are called under the service's lock, so none may
/// take it again or wait; `received` and `pane_closed` after it is let go.
/// Owner from W7 Step 0: W7-D, which also places the calls of [`DelegationRunHooks::began`] and [`DelegationRunHooks::ended`]
/// (C#: after the route is added, and where a status event ends the route).
pub trait DelegationRunHooks: Send + Sync {
    /// C# `DelegationWorktreeRoot(pane)`: the child's worktree as delegation made it (a Codex or Antigravity child working in a folder
    /// inside it), never what the caller says; None for every other pane.
    fn worktree_root(&self, pane: &RunSession) -> Option<String>;
    /// C# `DelegationRunBegan(pane)`: a run starts in the pane; the run's id in delegation's ledger (`"run-" + guid`).
    fn began(&self, pane: &RunSession) -> String;
    /// MC-38: a run an earlier app kept running in the background daemon goes on in the pane ([`RunService::adopt`]): for a delegated
    /// child it is the run that app recorded, carried on (what the parent awaited of it still awaited). Called under the service's
    /// lock, as [`DelegationRunHooks::began`] is.
    fn adopted(&self, pane: &RunSession) -> String {
        self.began(pane)
    }
    /// C# `DelegationRunEnded(sessionId, status)`: a run of the pane ended with `status` (`closing`: the app quits); false when no run of
    /// this launch was going there.
    fn ended(&self, session_id: &str, status: &str, closing: bool) -> bool;
    /// The end of C# `Receive` (DesktopService.cs:271-275), after the event went to the host and with the service's lock let go: `ended`
    /// is what [`DelegationRunHooks::ended`] answered for this event, `notice_turn_ended` that a notice turn's answer came. C# offers
    /// delegation's pending items again on a run's start, a run's end or a notice turn's end, and moves the queued merges on after an
    /// end. Never waits.
    fn received(&self, event: &RunEvent, ended: bool, notice_turn_ended: bool) {
        let _ = (event, ended, notice_turn_ended);
    }
    /// C# `UpdateAsync`'s `PaneClosed(pane)` (DesktopService.cs:189): the pane left the state through [`RunService::update`], however it
    /// was closed (the window, the phone, its workspace removed). Called with the service's lock let go; never waits.
    fn pane_closed(&self, pane: &RunSession) {
        let _ = pane;
    }
}

pub type Configure = Box<dyn FnOnce(&mut RunManagerOptions) + Send>;
pub type Admitting = Arc<dyn Fn(&str) + Send + Sync>;

impl RunService {
    /// A service over `snapshot` (the loaded state), its events on the returned receiver.
    pub fn new(
        snapshot: AppSnapshot,
        providers: Arc<ProviderCatalog>,
        options: RunServiceOptions,
    ) -> (RunService, mpsc::UnboundedReceiver<ServiceEvent>) {
        let (events, receiver) = mpsc::unbounded_channel();
        let (leftovers_done, leftovers_removed) = tokio::sync::watch::channel(antigravity::LeftoversState::Pending);
        let mut initial_cache = normalize::PaneCache::default();
        let _ = normalize::normalize_with(&snapshot, false, Some(&mut initial_cache));
        let now = Instant::now();
        let initial_touched: HashMap<String, Instant> =
            snapshot.sessions().iter().filter(|s| !s.body_on_disk).map(|s| (s.id().to_string(), now)).collect();
        let last_touched = Arc::new(Mutex::new(initial_touched));
        let shared = Arc::new(Shared {
            state: Mutex::new(State { snapshot, routes: HashMap::new(), closing: false, letting_go: false }),
            events,
            pending: Mutex::new(HashMap::new()),
            antigravity: Mutex::new(antigravity::Desk::default()),
            antigravity_rules: OnceLock::new(),
            leftovers_removed,
            delegation: options.delegation,
            checkpoints: OnceLock::new(),
        });
        let resolver = shared.clone();
        let resolve: crate::manager::ResolveWorkspace = Arc::new(move |id: String| {
            let shared = resolver.clone();
            Box::pin(async move { resolve_local(&shared, &id) })
        });
        let receiver_shared = shared.clone();
        let emit_touched = last_touched.clone();
        let emit: crate::manager::Emit = Arc::new(move |event| {
            if event.kind == "status" && matches!(event.status.as_deref(), Some("stopped" | "completed" | "error")) {
                lock(&emit_touched).insert(event.session_id.clone(), Instant::now());
            }
            receiver_shared.receive(event);
        });
        let mut manager_options = RunManagerOptions::new(&options.plugin_directory, resolve, emit);
        if options.permission_card {
            let permissions = shared.clone();
            manager_options.permission_requested = Some(Arc::new(move |value| permissions.tool_permission(value)));
        }
        manager_options.binding = options.binding;
        // C# `AttachRemote`: the client's events and tool requests arrive as a local run's do.
        if let Some(remote) = &options.remote {
            let (events, permissions) = (shared.clone(), shared.clone());
            let remote_touched = last_touched.clone();
            remote.attach(RemoteSinks {
                event: Arc::new(move |value| {
                    if value.kind == "status" && matches!(value.status.as_deref(), Some("stopped" | "completed" | "error")) {
                        lock(&remote_touched).insert(value.session_id.clone(), Instant::now());
                    }
                    events.receive(value);
                }),
                permission: Arc::new(move |value| permissions.tool_permission(value)),
            });
        }
        if let Some(configure) = options.configure {
            configure(&mut manager_options);
        }
        // The runner judges a card's file rules with the same leases (C5: refusing ones when the host gave none).
        let rules =
            shared.antigravity_rules.get_or_init(|| manager_options.antigravity_rules.clone().unwrap_or_else(refusing_rules)).clone();
        manager_options.antigravity_rules = Some(rules.clone());
        antigravity::remove_leftovers(rules, leftovers_done);
        let manager = RunManager::new(providers, manager_options);
        (
            RunService {
                shared,
                manager,
                remote: options.remote,
                admitting: options.admitting,
                normalize_cache: Mutex::new(initial_cache),
                last_touched,
                mirror: OnceLock::new(),
                body_loader: OnceLock::new(),
                body_evictor: OnceLock::new(),
            },
            receiver,
        )
    }

    fn touch_pane(&self, id: &str) {
        lock(&self.last_touched).insert(id.to_string(), Instant::now());
    }

    fn touch_panes(&self, ids: &[&str]) {
        if ids.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut map = lock(&self.last_touched);
        for id in ids {
            map.insert((*id).to_string(), now);
        }
    }

    pub fn manager(&self) -> &RunManager {
        &self.manager
    }

    /// The remote mirror's panes go through `mirror` from now on (W9-J; set once, a later call changes nothing).
    pub fn set_mirror(&self, mirror: Arc<dyn MirrorRunner>) {
        let _ = self.mirror.set(mirror);
    }

    /// C# `MirrorReference(id) is not null`: None when the pane is no mirrored pane; else the mirror it goes through, or the refusal when
    /// none is attached: a mirrored pane never falls through to a run of this PC or the client's runs.
    fn mirror_of(&self, session_id: &str) -> Option<Result<Arc<dyn MirrorRunner>>> {
        if !lock(&self.shared.state).snapshot.session(session_id).is_some_and(|s| s.mirror.is_some()) {
            return None;
        }
        Some(self.mirror.get().cloned().ok_or_else(|| RunError::State(strings::get("remote.mirror.error.unavailable"))))
    }

    /// C# `ToolPermissionChanged` raised by the remote mirror: a mirrored pane's waiting request (its run id the pane's) shown as a card,
    /// or withdrawn (any state but `pending`).
    pub fn mirror_permission(&self, value: ToolPermissionRequest) {
        self.shared.tool_permission(value);
    }

    /// The remote mirror's own change to the state (C# `snapshot = StateStore.Normalize(next, false)` under the lock, without a save:
    /// the mirror's workspaces and panes are never saved). `change` gives None to leave the state as it is. False when it did not change
    /// (or the service is closing).
    pub fn mirror_update(&self, change: impl FnOnce(&AppSnapshot) -> Option<AppSnapshot>) -> bool {
        let mut state = lock(&self.shared.state);
        if state.closing {
            return false;
        }
        let Some(changed) = change(&state.snapshot) else { return false };
        let mut cache = lock(&self.normalize_cache);
        match normalize::normalize_with(&changed, false, Some(&mut cache)) {
            Ok(next) => {
                state.snapshot = next;
                true
            }
            Err(_) => false,
        }
    }

    /// Starts the snapshots of the runs' folders on `runtime` (set once; a later call changes nothing): each request's start, each
    /// step of its checklist done, each turn and the run's end (checkpoints.rs).
    pub fn set_checkpoints(&self, snapshots: crate::checkpoints::Snapshots, runtime: &tokio::runtime::Handle) {
        if self.shared.checkpoints.get().is_some() {
            return;
        }
        let shared = Arc::downgrade(&self.shared);
        let deliver: Arc<dyn Fn(RunEvent) + Send + Sync> = Arc::new(move |event| {
            if let Some(shared) = shared.upgrade() {
                shared.receive(event);
            }
        });
        let _guard = runtime.enter();
        let _ = self.shared.checkpoints.set(crate::checkpoints::Checkpoints::start(snapshots, deliver));
    }

    /// Whether the last snapshot of the graph run `run_id` (its end, a notice run's turn) is still being taken: what it changed is
    /// not all known yet (checkpoints.rs). False with the snapshots off.
    pub fn checkpoint_ending(&self, run_id: &str) -> bool {
        self.shared.checkpoints.get().is_some_and(|checkpoints| checkpoints.ending(run_id))
    }

    /// The app's reader of the panes' bodies the load left on disk (set once; a later call changes nothing).
    pub fn set_body_loader(&self, loader: BodyLoader) {
        let _ = self.body_loader.set(loader);
    }

    /// The app's evictor of loaded pane bodies back to disk (set once; a later call changes nothing).
    pub fn set_body_evictor(&self, evictor: BodyEvictor) {
        let _ = self.body_evictor.set(evictor);
    }

    /// Reads the bodies of the panes in `ids` the load left on disk, so whatever reads or changes them next has them whole. The files
    /// are read with the lock let go; a pane changed meanwhile keeps its change (read again under the lock). True when a pane changed.
    pub fn ensure_bodies(&self, ids: &[&str]) -> bool {
        self.touch_panes(ids);
        let Some(loader) = self.body_loader.get().cloned() else { return false };
        let waiting: Vec<Arc<RunSession>> = {
            let state = lock(&self.shared.state);
            state.snapshot.sessions().iter().filter(|s| s.body_on_disk && ids.contains(&s.id())).cloned().collect()
        };
        if waiting.is_empty() {
            return false;
        }
        let read: Vec<(Arc<RunSession>, RunSession)> =
            waiting.into_iter().filter_map(|pane| loader(&pane).map(|whole| (pane, whole))).collect();
        let mut state = lock(&self.shared.state);
        let mut changed = false;
        for (before, whole) in read {
            let Some(at) = state.snapshot.sessions().iter().position(|s| s.id() == before.id()) else { continue };
            let now = state.snapshot.sessions()[at].clone();
            if !now.body_on_disk {
                continue;
            }
            let next = if Arc::ptr_eq(&now, &before) { whole } else { with_additions(whole, &now) };
            state.snapshot.sessions_mut()[at] = Arc::new(next);
            changed = true;
        }
        changed
    }

    /// The panes of `workspace` whose body is still on disk, read ([`RunService::ensure_bodies`]).
    pub fn ensure_workspace_bodies(&self, workspace: &str) -> bool {
        let (all_ws_ids, cold_ids): (Vec<String>, Vec<String>) = {
            let state = lock(&self.shared.state);
            let mut all_ws = Vec::new();
            let mut cold = Vec::new();
            for s in state.snapshot.sessions().iter().filter(|s| s.workspace_id() == workspace) {
                all_ws.push(s.id().to_string());
                if s.body_on_disk {
                    cold.push(s.id().to_string());
                }
            }
            (all_ws, cold)
        };
        self.touch_panes(&all_ws_ids.iter().map(String::as_str).collect::<Vec<_>>());
        self.ensure_bodies(&cold_ids.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// Evicts loaded inactive-workspace pane bodies that are neither `"running"`, routed, awaiting tool permissions, nor `is_pinned`,
    /// when idle `>= idle_ttl` or when inactive hot panes exceed `max_hot_inactive` (oldest `last_touched` first).
    pub fn evict_idle_bodies(&self, idle_ttl: Duration, max_hot_inactive: usize, is_pinned: impl Fn(&RunSession) -> bool) -> Vec<String> {
        let (active_ws, sessions, routed_ids): (Option<String>, Vec<Arc<RunSession>>, std::collections::HashSet<String>) = {
            let state = lock(&self.shared.state);
            if state.closing {
                return Vec::new();
            }
            (state.snapshot.active_workspace_id.clone(), state.snapshot.sessions().to_vec(), state.routes.keys().cloned().collect())
        };
        let pending_ids: std::collections::HashSet<String> = {
            let pending = lock(&self.shared.pending);
            pending.iter().filter(|(_, reqs)| !reqs.is_empty()).map(|(id, _)| id.clone()).collect()
        };
        let now = Instant::now();
        // A pane nobody has touched since the service started counts as touched now (it ages from here), never as already idle.
        let touched_snapshot: HashMap<String, Instant> = {
            let mut touched = lock(&self.last_touched);
            for pane in &sessions {
                touched.entry(pane.id().to_string()).or_insert(now);
            }
            touched.clone()
        };

        // Evaluate `is_pinned` outside `self.shared.state` to avoid any lock-order inversion with host UI locks.
        let mut eligible: Vec<(Arc<RunSession>, Instant)> = Vec::new();
        for pane in sessions {
            if pane.body_on_disk || !matches!(pane.kind(), "claude" | "shell") || pane.mirror.is_some() {
                continue;
            }
            if active_ws.as_deref() == Some(pane.workspace_id()) {
                continue;
            }
            if pane.status() == "running"
                || routed_ids.contains(pane.id())
                || pending_ids.contains(pane.id())
                || self.antigravity_card(pane.id()).is_some()
                || is_pinned(&pane)
            {
                continue;
            }
            let touched = touched_snapshot.get(pane.id()).copied().unwrap_or(now);
            eligible.push((pane, touched));
        }
        if eligible.is_empty() {
            return Vec::new();
        }
        // Oldest `last_touched` first.
        eligible.sort_by_key(|(_, touched)| *touched);
        let overflow = eligible.len().saturating_sub(max_hot_inactive);
        let mut to_evict: Vec<Arc<RunSession>> = Vec::new();
        for (idx, (pane, touched)) in eligible.into_iter().enumerate() {
            if idx < overflow || now.saturating_duration_since(touched) >= idle_ttl {
                to_evict.push(pane);
            }
        }
        if to_evict.is_empty() {
            return Vec::new();
        }

        let evictor = self.body_evictor.get().cloned();
        let mut prepared: Vec<(Arc<RunSession>, RunSession)> = Vec::new();
        for pane in to_evict {
            let cold = match &evictor {
                Some(evict) => evict(&pane),
                None => Some(pane.evicted_to_disk()),
            };
            if let Some(cold) = cold {
                prepared.push((pane, cold));
            }
        }
        if prepared.is_empty() {
            return Vec::new();
        }

        let mut evicted_ids = Vec::new();
        let mut raced_ids = Vec::new();
        {
            let mut state = lock(&self.shared.state);
            let closing = state.closing;
            let mut cache = lock(&self.normalize_cache);
            let mut touched = lock(&self.last_touched);
            for (before, cold) in prepared {
                let id = before.id().to_string();
                let Some(at) = state.snapshot.sessions().iter().position(|s| s.id() == id) else { continue };
                if closing {
                    // The store already moved the body to disk; the service keeps its pane, so the store is rehydrated below.
                    raced_ids.push(id);
                    continue;
                }
                let current = &state.snapshot.sessions()[at];
                let still_evictable = Arc::ptr_eq(current, &before)
                    && state.snapshot.active_workspace_id.as_deref() != Some(current.workspace_id())
                    && current.status() != "running"
                    && !state.routes.contains_key(&id);
                if still_evictable {
                    state.snapshot.sessions_mut()[at] = Arc::new(cold);
                    cache.remove(&id);
                    touched.remove(&id);
                    evicted_ids.push(id);
                } else {
                    raced_ids.push(id);
                }
            }
        }
        // If a pane changed, became active or the service closed while the store's eviction was running, re-hydrate the store so its
        // `on_disk` agrees with the service's pane.
        if !raced_ids.is_empty()
            && let Some(loader) = self.body_loader.get().cloned()
        {
            for id in raced_ids {
                let current = lock(&self.shared.state).snapshot.session(&id).cloned();
                if let Some(pane) = current {
                    let _ = loader(&pane);
                }
            }
        }
        if !evicted_ids.is_empty() {
            self.shared.send(ServiceEvent::Changed);
        }
        evicted_ids
    }

    /// The state as the service has it now.
    pub fn snapshot(&self) -> AppSnapshot {
        lock(&self.shared.state).snapshot.clone()
    }

    /// The state changed elsewhere (the host's own changes): the service applies its events to this from now on.
    pub fn replace(&self, snapshot: AppSnapshot) {
        lock(&self.shared.state).snapshot = snapshot;
    }

    /// `UpdateAsync`: a change normalized as C# normalizes every change, then saved.
    pub fn update(&self, change: impl FnOnce(&AppSnapshot) -> AppSnapshot) -> Result<()> {
        self.try_update(|current| Some(change(current))).map(|_| ())
    }

    /// [`RunService::update`] for a change that may not happen: `change` gives None to leave the state as it is, unsaved (C#'s
    /// `snapshot = StateStore.Normalize(next, false); QueueSave()` after a check under the lock, as delegation's `CreatePane` and `Note`
    /// do). True when it changed.
    pub fn try_update(&self, change: impl FnOnce(&AppSnapshot) -> Option<AppSnapshot>) -> Result<bool> {
        let (closed, looking): (Vec<Arc<RunSession>>, Option<String>) = {
            let mut state = lock(&self.shared.state);
            if state.closing {
                return Err(RunError::State("the service is closing".into()));
            }
            let Some(changed) = change(&state.snapshot) else { return Ok(false) };
            let mut cache = lock(&self.normalize_cache);
            let next = normalize::normalize_with(&changed, false, Some(&mut cache)).map_err(|e| RunError::Invalid(e.to_string()))?;
            let closed: Vec<Arc<RunSession>> =
                state.snapshot.sessions().iter().filter(|before| next.session(before.id()).is_none()).cloned().collect();
            if !closed.is_empty() {
                let mut touched = lock(&self.last_touched);
                for gone in &closed {
                    touched.remove(gone.id());
                }
            }
            // MC-346: the normalize's trim to 400 blocks drops the oldest ones too (a note, a reset, a provider switch): they go to disk.
            for pane in next.sessions() {
                for event in older_logs(state.snapshot.session(pane.id()).map(|s| &**s), Some(pane)) {
                    self.shared.send(event);
                }
            }
            let moved = next.active_workspace_id != state.snapshot.active_workspace_id
                || next.active_session_id != state.snapshot.active_session_id;
            let looking = if moved { next.active_workspace_id.clone() } else { None };
            state.snapshot = next;
            (closed, looking)
        };
        // Looking at a mirror workspace or one of its panes reads its host at once (C# `WakeMirrorFor`).
        if let (Some(workspace), Some(mirror)) = (looking, self.mirror.get()) {
            mirror.looking_at(&workspace);
        }
        // A closed pane's Antigravity card and reason go with it (C# `ForgetAntigravity`).
        // A delegated child's close reaches delegation (C# `PaneClosed`).
        for pane in closed {
            self.shared.forget_antigravity(pane.id());
            self.manager.forget_pane(pane.id());
            if let Some(hooks) = &self.shared.delegation {
                hooks.pane_closed(&pane);
            }
        }
        self.shared.send(ServiceEvent::SaveNow);
        Ok(true)
    }

    /// C#'s private `Receive` as the perf scenario reaches it by reflection (MainWindow.PerfScenario.cs `PerfReceive`): one run event
    /// applied through the service's own path, as a run's reader hands it in. Only the timing scenario calls it (src-tauri perf.rs, W9-H);
    /// hidden from the docs, as C#'s is private.
    #[doc(hidden)]
    pub fn receive_for_perf(&self, value: RunEvent) {
        if value.kind == "status" && matches!(value.status.as_deref(), Some("stopped" | "completed" | "error")) {
            self.touch_pane(&value.session_id);
        }
        self.shared.receive(value);
    }

    /// C# `closing`: the service began to close ([`RunService::dispose`]).
    pub fn closing(&self) -> bool {
        lock(&self.shared.state).closing
    }

    /// C# `routes.ContainsKey(id)`: a run of the pane is starting or going (its route ends with its status event).
    pub fn has_route(&self, id: &str) -> bool {
        lock(&self.shared.state).routes.contains_key(id)
    }

    /// `UpdateDraft` (DesktopService.cs:198): a pane's draft, cleaned to at most 100,000 characters, replaced on that pane alone without
    /// the whole state's normalize and saved on the schedule (a draft streams as it is typed). False when the pane is gone or its draft
    /// is that already.
    pub fn update_draft(&self, session_id: &str, draft: &str) -> Result<bool> {
        {
            let mut state = lock(&self.shared.state);
            if state.closing {
                return Err(RunError::State("the service is closing".into()));
            }
            let bounded = wire::clean(draft, 100_000);
            let Some(at) = state.snapshot.sessions().iter().position(|s| s.id() == session_id) else { return Ok(false) };
            if state.snapshot.sessions()[at].draft.as_deref().unwrap_or("") == bounded {
                return Ok(false);
            }
            let mut next = (*state.snapshot.sessions()[at]).clone();
            next.draft = Some(bounded);
            state.snapshot.sessions_mut()[at] = Arc::new(next);
        }
        self.shared.send(ServiceEvent::SaveSoon);
        Ok(true)
    }

    /// One pane replaced on its own, without the whole state's normalize: C#'s light updates of one pane (`SetShellStatus`,
    /// DesktopService.cs:165, a shell's status from its terminal; `UpdateShellBlockRun`, :219, a shell block's record while it
    /// streams). `change` gets the pane and gives back its next record and how it is saved, or None to change nothing. False when
    /// the service is closing, the pane is gone or `change` changed nothing.
    pub fn update_pane(&self, session_id: &str, change: impl FnOnce(&RunSession) -> Option<(RunSession, PaneSave)>) -> bool {
        self.ensure_bodies(&[session_id]);
        self.touch_pane(session_id);
        let save = {
            let mut state = lock(&self.shared.state);
            if state.closing {
                return false;
            }
            let Some(at) = state.snapshot.sessions().iter().position(|s| s.id() == session_id) else { return false };
            let Some((next, save)) = change(&state.snapshot.sessions()[at]) else { return false };
            state.snapshot.sessions_mut()[at] = Arc::new(next);
            save
        };
        match save {
            PaneSave::Now => self.shared.send(ServiceEvent::SaveNow),
            PaneSave::Soon => self.shared.send(ServiceEvent::SaveSoon),
            PaneSave::Later => {}
        }
        true
    }

    /// C# `PaneView.ClearToolPermissions` (MainWindow.cs:88): a pane whose run ended (stopped, completed, error) has no request waiting
    /// any more; the window drops them all, whether or not the channel settled each. False when none was waiting.
    pub fn clear_permissions(&self, session_id: &str) -> bool {
        lock(&self.shared.pending).remove(session_id).is_some()
    }

    /// The waiting tool-permission requests of a pane, oldest first.
    pub fn pending_permissions(&self, session_id: &str) -> Vec<ToolPermissionRequest> {
        lock(&self.shared.pending).get(session_id).map(|p| p.values().cloned().collect()).unwrap_or_default()
    }

    /// C# `RemotePane`: the pane's run goes through the client: it runs there now, or its workspace is a remote one.
    fn remote_pane(&self, session_id: &str) -> bool {
        if self.remote.as_ref().is_some_and(|r| r.is_running(session_id)) {
            return true;
        }
        let state = lock(&self.shared.state);
        let snapshot = &state.snapshot;
        // A mirror workspace's panes are their host's own, driven through the mirror ([`MirrorRunner`]), never the client's runs.
        snapshot
            .session(session_id)
            .and_then(|s| snapshot.workspace(s.workspace_id()))
            .and_then(|w| w.remote.as_ref())
            .is_some_and(|r| !r.mirror)
    }

    /// C# `ResolveSharedAsync` (a sharing host's `ResolveLocal`): a registered local workspace whose folder exists, or why not.
    pub fn resolve_shared(&self, id: &str) -> std::result::Result<Workspace, String> {
        resolve_local(&self.shared, id).map_err(|e| e.to_string())
    }

    /// Whether a pane of this computer runs `provider`'s CLI now (`HasActiveProvider`).
    pub fn has_active_provider(&self, provider: &str) -> bool {
        self.active_here(|s| s.provider() == provider)
    }

    /// Whether any agent pane of this computer runs now, one that waits for an approval or an answer included (MC-594).
    pub fn has_active_run(&self) -> bool {
        self.active_here(|_| true)
    }

    fn active_here(&self, wanted: impl Fn(&RunSession) -> bool) -> bool {
        let state = lock(&self.shared.state);
        let snapshot = &state.snapshot;
        snapshot.sessions().iter().any(|s| {
            s.kind() == "claude"
                && wanted(s)
                && !snapshot.workspaces().iter().any(|w| w.id() == s.workspace_id() && w.remote.is_some())
                && (s.status() == "running" || state.routes.contains_key(s.id()))
        })
    }

    /// The process id of the CLI running on this computer for pane `id` (MC-26: the pane's ports).
    pub fn process_id(&self, id: &str) -> Option<u32> {
        self.manager.process_id(id)
    }

    pub fn is_session_running(&self, id: &str) -> bool {
        self.manager.is_running(id) || self.remote.as_ref().is_some_and(|r| r.is_running(id))
    }

    /// `StartAsync`.
    pub async fn start(&self, value: StartRunRequest) -> Result<Option<()>> {
        self.launch(value, None, false).await.map(|run| run.map(|_| ()))
    }

    /// `StartReachedAsync`: returns once the run's process is up with its input open.
    pub async fn start_reached(&self, value: StartRunRequest) -> Result<Option<()>> {
        self.launch(value, None, true).await.map(|run| run.map(|_| ()))
    }

    /// `Launch`: the request recorded on its pane and handed to the runner (or the workspace's host). The run's id as delegation names
    /// it (C# `DelegationRunBegan`, [`DelegationRunHooks::began`]; without hooks an id of its own, `"run-" + guid`); None when it was
    /// stopped before it started. `title_from`: what an automatic title follows when it is not the input (`Some("")` for a run
    /// delegation starts on its own: none).
    pub async fn launch(&self, value: StartRunRequest, title_from: Option<&str>, reach: bool) -> Result<Option<String>> {
        // A run adds to its pane's history: the pane's body is read first if the load left it on disk.
        self.ensure_bodies(&[value.session_id.as_str()]);
        self.touch_pane(&value.session_id);
        // A mirrored pane's request is the host pane's next one, as the phone's send: nothing runs or changes here.
        if let Some(mirror) = self.mirror_of(&value.session_id) {
            if value.local_computer_actions.is_some() {
                return Err(RunError::State(strings::get("computerUse.start.blocked")));
            }
            let mirror = mirror?;
            let attachments = value.attachment_list().map(|list| list.to_vec()).unwrap_or_default();
            mirror.submit(value.session_id.clone(), value.input.clone(), attachments).await?;
            return Ok(None);
        }
        let mut request = value.validate()?;
        let workspace;
        let remote;
        let run_id;
        let holder;
        {
            let mut state = lock(&self.shared.state);
            if state.closing {
                return Err(RunError::State("the service is closing".into()));
            }
            let found = state.snapshot.workspace(&request.workspace_id).cloned();
            workspace = found.ok_or_else(|| RunError::Invalid(strings::get("run.error.workspaceNotRegistered")))?;
            remote = workspace.remote.is_some();
            if remote && request.kind != "shell" && providers::is_local_only(&request.provider) {
                return Err(RunError::State(strings::get(&format!("run.blocked.{}Remote", request.provider))));
            }
            let pane = state
                .snapshot
                .sessions()
                .iter()
                .find(|s| s.id() == request.session_id && s.workspace_id() == request.workspace_id && s.kind() == request.kind)
                .cloned()
                .ok_or_else(|| RunError::Invalid(strings::get("run.error.sessionNotInWorkspace")))?;
            // Recheck under the service's own lock before recording or routing the editor request.
            if let Some(chat) = &request.local_computer_actions
                && (!chat.matches(&pane, &workspace)
                    || request.unattended
                    || request.adopted
                    || request.handoff_prefix.is_some()
                    || request.permission_mode_override.is_some()
                    || request.style_auto_allow.is_some()
                    || pane.provider() != request.provider
                    || pane.resume_id != request.resume_id
                    || pane.settings.as_ref().is_none_or(|s| request.settings().permission_mode != s.permission_mode))
            {
                return Err(RunError::State(strings::get("computerUse.start.blocked")));
            }
            // A delegated child runs only in its own worktree, never in its parent's checkout. MC-47: an SSH pane's worktree is on its
            // machine; the run's own `cd` there refuses one that is gone.
            if (pane.parent_session_id.is_some() || pane.working_folder.is_some())
                && !pane.working_folder.as_deref().is_some_and(|f| worktree_reachable(&workspace, f))
            {
                return Err(RunError::State(strings::get("run.blocked.worktreeMissing")));
            }
            request.phase_models = phase_models::normalized(state.snapshot.phase_models.as_ref());
            // 에이전트 창's checklist switch, for the agents it asks, on this computer (a remote workspace's host asks by its own switch).
            request.checklist =
                !remote && request.kind == "claude" && crate::checklist::asks(&request.provider) && state.snapshot.agent_checklist_on();
            request.todo_progress = if request.resume_id.is_none() { None } else { pane.todo_progress.clone() };
            // A terminal pane keeps a folder too (a pane worktree's terminal), but only an agent pane's run works in it.
            request.working_folder = if pane.kind() == "claude" { pane.working_folder.clone() } else { None };
            // C# `DelegationWorktreeRoot(pane)`: the child's worktree as delegation made it, never what the caller says.
            request.delegation_worktree_root = self.shared.delegation.as_ref().and_then(|hooks| hooks.worktree_root(&pane));
            // A pane worktree's own PORT and folders (C# `PaneWorktree.Environment`), never for a remote workspace's pane.
            // MC-29: a compare run's child gets its own port block the same way, from its compare link.
            request.pane_environment = (pane.kind() == "claude" && !remote)
                .then(|| {
                    let folder = workspace_folder(&workspace);
                    pane.pane_worktree.as_ref().map(|worktree| worktree.environment(&folder).into_iter().collect()).or_else(|| {
                        let member = pane.compare_member.as_ref()?;
                        member.environment(pane.working_folder.as_deref()?, &folder).map(|values| values.into_iter().collect())
                    })
                })
                .flatten();
            if state.routes.contains_key(&request.session_id) {
                return Err(RunError::State(strings::get("run.error.alreadyRunning")));
            }
            holder = antigravity::next_holder();
            state.routes.insert(request.session_id.clone(), Route { holder, ..Route::default() });
            let (mut prev_note_given, mut prev_forked, mut prev_continued) = (None, None, None);
            // After the route is added, as C# `DelegationRunBegan(pane)`: a child's run is recorded running before anything else of it.
            run_id = match &self.shared.delegation {
                Some(hooks) => hooks.began(&pane),
                None => format!("run-{}", wire::new_id()),
            };
            let title_input = if request.antigravity_grant.is_some() { "" } else { title_from.unwrap_or(&request.input) };
            let now = DateTimeOffset::now();
            for session in state.snapshot.sessions_mut().iter_mut() {
                if session.id() != request.session_id {
                    continue;
                }
                let mut next: RunSession = requested(session, title_input);
                if request.resume_id.is_none() || session.provider() != request.provider {
                    next.session_usage = None;
                }
                next.provider = Some(request.provider.clone());
                next.current_activity = None;
                next.run_timing = if request.kind == "shell" { None } else { Some(timing::begin(Some(now))) };
                *session = Arc::new(next);
            }
            let mut history = request.input.clone();
            // Keep tool syntax out of chat history. Record the human's selection and words.
            if let Some(target) = request.computer_target() {
                history = format!("{}\n{history}", target.label());
            }
            if request.attachment_list().is_some() {
                history.push_str("\n\n");
                history.push_str(&attachments::summary(request.attachment_list()));
            }
            let named = (request.kind == "claude").then_some(request.provider.as_str());
            let asked = RunEvent::log(&request.session_id, "user", &history, named).sent_from(request.source.clone());
            // A pane worktree's agent is told once, with its first request that is no slash command, where it works and that it commits
            // its work (C# `PaneWorktreeNote`). The transcript keeps the request as sent; only the CLI gets the note.
            if !remote
                && request.kind == "claude"
                && let Some(worktree) = pane.pane_worktree.as_ref().filter(|worktree| worktree.note_applies(&request.input))
            {
                prev_note_given = Some(worktree.note_given);
                request.input = worktree.with_note(&request.input);
                for session in state.snapshot.sessions_mut().iter_mut() {
                    if session.id() == request.session_id && session.pane_worktree.is_some() {
                        let mut next = RunSession::clone(session);
                        if let Some(held) = next.pane_worktree.as_mut() {
                            held.note_given = Some(true);
                        }
                        *session = Arc::new(next);
                    }
                }
            }
            // MC-28: a forked pane's first run. Its saved session is still the source's: the CLI forks it into one of its own, or, where
            // it cannot (`cli_fork`), the source's session is never resumed and the handoff summary goes in front of the request
            // instead. The transcript keeps the request as typed.
            if !remote
                && request.kind == "claude"
                && let Some(link) = pane.forked_from.as_ref()
            {
                let mode = request.settings().permission_mode;
                let forks = link.pending()
                    && request.resume_id.is_some()
                    && request.resume_id == pane.resume_id
                    && providers::cli_fork(&request.provider, &mode);
                let mut next = link.clone();
                if forks {
                    request.fork_session = true;
                } else {
                    if link.pending() {
                        if request.resume_id.is_some() && request.resume_id == pane.resume_id {
                            request.resume_id = None;
                        }
                        next.fork_pending = None;
                        next.mode = Some(mighty_core::model::ForkedFrom::HANDOFF.into());
                    }
                    if let Some(handoff) = link.handoff.as_deref().filter(|_| !request.input.trim_start().starts_with('/')) {
                        request.input = crate::fork::with_handoff(handoff, &request.input);
                        next.handoff = None;
                    }
                }
                if next != *link {
                    prev_forked = Some((pane.forked_from.clone(), pane.resume_id.clone()));
                    let forgets_source = link.pending() && !forks;
                    for session in state.snapshot.sessions_mut().iter_mut() {
                        if session.id() == request.session_id {
                            let mut held = RunSession::clone(session);
                            held.forked_from = Some(next.clone());
                            if forgets_source && held.resume_id == pane.resume_id {
                                held.resume_id = None;
                            }
                            *session = Arc::new(held);
                        }
                    }
                }
            }
            // MC-204: the run the app sends itself after a usage limit carries its handoff (a continuation pane's first run, or the
            // inline one), taken off below: it is no new session the person started.
            let app_handoff = pane.continued_from.as_ref().and_then(|link| link.handoff.as_deref()).is_some_and(|h| !h.trim().is_empty())
                || request.handoff_prefix.as_deref().is_some_and(|h| !h.trim().is_empty());
            // MC-225: a usage-limit continuation pane's first run prepends its handoff summary while keeping the transcript clean.
            if !remote
                && request.kind == "claude"
                && !request.input.trim_start().starts_with('/')
                && let Some(link) = pane.continued_from.as_ref()
                && let Some(handoff) = link.handoff.as_deref().filter(|h| !h.trim().is_empty())
            {
                request.input = crate::fork::with_handoff(handoff, &request.input);
                let mut next = link.clone();
                next.handoff = None;
                prev_continued = Some(pane.continued_from.clone());
                for session in state.snapshot.sessions_mut().iter_mut() {
                    if session.id() == request.session_id {
                        let mut held = RunSession::clone(session);
                        held.continued_from = Some(next.clone());
                        *session = Arc::new(held);
                    }
                }
            }
            // MC-226 / MC-227: one-shot inline usage-limit handoff prefix (kept out of the visible `asked` transcript entry).
            if !remote
                && request.kind == "claude"
                && !request.input.trim_start().starts_with('/')
                && let Some(prefix) = request.handoff_prefix.take().filter(|h| !h.trim().is_empty())
            {
                request.input = crate::fork::with_handoff(&prefix, &request.input);
            }
            // MC-186: the skills of the person's (and the approved ones of a local workspace's repository) a request names with
            // `@skill:<slug>` go after it, and a bot's new conversation is told their list. The transcript keeps the request as sent.
            let skills = self.manager.bot_skills().filter(|_| !remote && request.kind == "claude");
            let skill_folder = state
                .snapshot
                .workspace(pane.workspace_id())
                .filter(|w| w.remote.is_none() && w.ssh.is_none() && !w.path().is_empty())
                .map(|w| w.path().to_string());
            if let Some(source) = skills.as_deref() {
                request.input = crate::bot::with_skills(source, skill_folder.as_deref(), &request.input);
            }
            // MC-58: a bot's new conversation (it resumes no session, and forks none) is told its standing instructions after the
            // request. The transcript keeps the request as sent.
            if !remote
                && request.kind == "claude"
                && request.resume_id.is_none()
                && !request.fork_session
                && request.antigravity_grant.is_none()
                && let Some(bot) = pane.bot.as_ref()
            {
                // MC-140: and the notes it kept (MC-184: and the person's USER.md). The host answers from what it holds (it is read here
                // under the state's lock).
                let mut memory = self.manager.bot_notes(&request.session_id);
                memory.skills = skills.as_deref().and_then(|source| source.list(skill_folder.as_deref()));
                request.input = crate::bot::with_memory(bot, &memory, &request.input);
            }
            if (prev_note_given.is_some() || prev_forked.is_some() || prev_continued.is_some())
                && let Some(route) = state.routes.get_mut(&request.session_id)
            {
                route.taken = Some(Taken { note_given: prev_note_given, forked: prev_forked, continued: prev_continued, up: None });
            }
            // MC-204: 실험실's "에이전트 창의 새 세션을 코드 모드로 시작", for a new Claude session the person starts in an agent pane on
            // this computer (after the fork above: a forked pane's first run that forks nothing starts a new session). The CLI's
            // version is the one the app already found: an unknown one is no reason to skip, and a CLI without Code Mode ignores it.
            let version = self.manager.providers().known("claude").and_then(|command| command.version);
            request.pane_code_mode = crate::code_mode::starts_pane_session(&request, &pane, &workspace, app_handoff)
                && crate::code_mode::Launch::pane(state.snapshot.pane_code_mode_on(), version.as_deref()).decide()
                    == crate::code_mode::Decision::Use;
            // The run's diagram block is named here, so a send can answer with it before the runner's first event.
            request.graph_run_id =
                (!remote && request.kind != "shell" && GRAPH_PROVIDERS.contains(&request.provider.as_str())).then(wire::new_id);
            let prior = state.snapshot.session(&request.session_id).cloned();
            state.snapshot = apply::apply(&state.snapshot, &RunEvent::state(&request.session_id, "running", None), now);
            state.snapshot = apply::apply(&state.snapshot, &asked, now);
            // MC-346: the typed request pushes the oldest block out of a full pane; it goes to disk like any other.
            for event in older_logs(prior.as_deref(), state.snapshot.session(&request.session_id).map(|s| &**s)) {
                self.shared.send(event);
            }
            // The folder as the request starts: the base its first change is measured from.
            if let (Some(checkpoints), Some(run_id)) = (self.shared.checkpoints.get(), request.graph_run_id.clone())
                && let Some(folder) = crate::checkpoints::folder_of(&state.snapshot, &request.session_id)
            {
                checkpoints.ask(crate::checkpoints::Job {
                    session_id: request.session_id.clone(),
                    run_id,
                    folder,
                    kind: "start".into(),
                    label: None,
                    step_key: None,
                    base: None,
                });
            }
            if let Some(receipt) = &request.receipt {
                let mut receipt = lock(receipt);
                receipt.entry_id = asked.entry.as_ref().and_then(|e| e.id.clone());
                receipt.graph_run_id = request.graph_run_id.clone();
            }
        }
        self.shared.send(ServiceEvent::SaveNow);
        self.shared.send(ServiceEvent::RequestStarting(Box::new(request.clone())));
        self.shared
            .send(ServiceEvent::Run { event: Box::new(RunEvent::state(&request.session_id, "running", None)), notice_turn_ended: false });
        let session_id = request.session_id.clone();
        // An allowed Antigravity card's rules are in place before its run starts; a remote pane's host puts them in its own settings.
        let held = if remote { Ok(()) } else { self.hold_antigravity_rules(&request).await };
        let started = match held {
            Err(error) => Err(error),
            Ok(()) => {
                let admitted = {
                    let mut state = lock(&self.shared.state);
                    let cancelled = state.closing || state.routes.get(&session_id).is_none_or(|r| r.cancelled);
                    if cancelled {
                        let stopped = RunEvent::state(&session_id, "stopped", None);
                        let received = self.shared.receive_locked(&mut state, &stopped);
                        drop(state);
                        self.shared.after_receive(stopped, received);
                        if request.attachment_list().is_some() {
                            return Err(RunError::Cancelled(strings::get("run.error.attachmentSendCancelled")));
                        }
                        return Ok(None);
                    }
                    if let Some(route) = state.routes.get_mut(&session_id) {
                        route.started = true;
                    }
                    if let Some(admitting) = &self.admitting {
                        admitting(&session_id);
                    }
                    // The runner registers the run under this lock, as C# starts `local.StartAsync` inside it: a stop that finds the
                    // route started always finds the run too.
                    let admitted = (!remote).then(|| self.manager.admit(request.clone(), reach));
                    if let Some(Ok(admitted)) = &admitted
                        && let Some(taken) = state.routes.get_mut(&session_id).and_then(|route| route.taken.as_mut())
                    {
                        taken.up = Some(admitted.up());
                    }
                    admitted
                };
                match admitted {
                    Some(admitted) => match admitted {
                        Ok(admitted) => admitted.reached().await.map(Some),
                        Err(error) => Err(error),
                    },
                    // A remote workspace's run goes to its host through the client, never to this PC's runner, and never under the lock.
                    None => return self.launch_remote(request, workspace, run_id, holder).await,
                }
            }
        };
        match started {
            Ok(Some(())) => Ok(Some(run_id)),
            Ok(None) => {
                self.shared.receive(RunEvent::state(&session_id, "stopped", None));
                Ok(None)
            }
            Err(RunError::Cancelled(message)) => {
                self.shared.receive(RunEvent::state(&session_id, "stopped", None));
                Err(RunError::Cancelled(message))
            }
            Err(error) => {
                self.shared.receive(RunEvent::log(&session_id, "error", error.message(), None));
                self.shared.receive(RunEvent::state(&session_id, "error", None));
                self.shared.continuation_failed(&request, error.message());
                Err(error)
            }
        }
    }

    /// MC-3: a run an earlier app kept running in the background daemon, handed back to its pane. The pane shows it running again and
    /// the run engine reads the child's output from where that app stopped reading (the app's process host attaches the daemon's
    /// process instead of starting one, mighty-run `daemon::owner`); no user entry, no new title, and nothing is written to the agent
    /// before the person answers (its channel asks again for the requests still waiting and writes no prompt). MC-38: a local agent
    /// pane of any agent, a delegated child's included (delegation hears that its run goes on, [`DelegationRunHooks::adopted`]); the
    /// request carries what the earlier app left ([`crate::model::KeptState`]).
    pub async fn adopt(&self, value: StartRunRequest) -> Result<()> {
        self.ensure_bodies(&[value.session_id.as_str()]);
        let mut request = StartRunRequest { adopted: true, attachments: None, ..value }.validate()?;
        {
            let mut state = lock(&self.shared.state);
            if state.closing {
                return Err(RunError::State("the service is closing".into()));
            }
            let workspace = state
                .snapshot
                .workspace(&request.workspace_id)
                .cloned()
                .ok_or_else(|| RunError::Invalid(strings::get("run.error.workspaceNotRegistered")))?;
            let pane = state
                .snapshot
                .sessions()
                .iter()
                .find(|s| s.id() == request.session_id && s.workspace_id() == request.workspace_id && s.kind() == "claude")
                .cloned()
                .ok_or_else(|| RunError::Invalid(strings::get("run.error.sessionNotInWorkspace")))?;
            if workspace.remote.is_some() || request.kind != "claude" || pane.provider() != request.provider {
                return Err(RunError::Invalid("only a local agent pane takes back a kept run of its own agent".into()));
            }
            if (pane.parent_session_id.is_some() || pane.working_folder.is_some())
                && !pane.working_folder.as_deref().is_some_and(|f| worktree_reachable(&workspace, f))
            {
                return Err(RunError::State(strings::get("run.blocked.worktreeMissing")));
            }
            if state.routes.contains_key(&request.session_id) {
                return Err(RunError::State(strings::get("run.error.alreadyRunning")));
            }
            request.phase_models = phase_models::normalized(state.snapshot.phase_models.as_ref());
            request.working_folder = pane.working_folder.clone();
            request.delegation_worktree_root = self.shared.delegation.as_ref().and_then(|hooks| hooks.worktree_root(&pane));
            let folder = workspace_folder(&workspace);
            request.pane_environment =
                pane.pane_worktree.as_ref().map(|worktree| worktree.environment(&folder).into_iter().collect()).or_else(|| {
                    let member = pane.compare_member.as_ref()?;
                    member.environment(pane.working_folder.as_deref()?, &folder).map(|values| values.into_iter().collect())
                });
            let holder = antigravity::next_holder();
            state.routes.insert(request.session_id.clone(), Route { holder, started: true, ..Route::default() });
            // After the route is added, as a launch tells delegation: a child's run goes on, recorded running before anything else of it.
            if let Some(hooks) = &self.shared.delegation {
                hooks.adopted(&pane);
            }
            let now = DateTimeOffset::now();
            for session in state.snapshot.sessions_mut().iter_mut() {
                if session.id() == request.session_id {
                    let mut next = RunSession::clone(session);
                    next.provider = Some(request.provider.clone());
                    next.current_activity = None;
                    next.run_timing = Some(timing::begin(Some(now)));
                    *session = Arc::new(next);
                }
            }
            state.snapshot = apply::apply(&state.snapshot, &RunEvent::state(&request.session_id, "running", None), now);
        }
        self.shared.send(ServiceEvent::SaveNow);
        self.shared
            .send(ServiceEvent::Run { event: Box::new(RunEvent::state(&request.session_id, "running", None)), notice_turn_ended: false });
        let session_id = request.session_id.clone();
        let admitted = {
            let _state = lock(&self.shared.state);
            self.manager.admit(request, false)
        };
        let started = match admitted {
            Ok(admitted) => admitted.reached().await,
            Err(error) => Err(error),
        };
        if let Err(error) = &started {
            self.shared.receive(RunEvent::log(&session_id, "error", error.message(), None));
            self.shared.receive(RunEvent::state(&session_id, "error", None));
        }
        started
    }

    /// The rest of `Launch` for a remote pane: its last word is said only while the route is still its own (a stop already ended it, and
    /// a newer send's route is never ended here).
    async fn launch_remote(&self, request: StartRunRequest, workspace: Workspace, run_id: String, holder: u64) -> Result<Option<String>> {
        let session_id = request.session_id.clone();
        match self.start_remote(&request, workspace, holder).await {
            Ok(true) => Ok(Some(run_id)),
            // Stopped before the host took it; the client's stop may already have ended it, and a newer send may have begun.
            Ok(false) => {
                self.say_if_owned(&session_id, holder, vec![RunEvent::state(&session_id, "stopped", None)]);
                Ok(None)
            }
            Err(RunError::Cancelled(message)) => {
                self.say_if_owned(&session_id, holder, vec![RunEvent::state(&session_id, "stopped", None)]);
                Err(RunError::Cancelled(message))
            }
            Err(error) => {
                self.say_if_owned(
                    &session_id,
                    holder,
                    vec![RunEvent::log(&session_id, "error", error.message(), None), RunEvent::state(&session_id, "error", None)],
                );
                self.shared.continuation_failed(&request, error.message());
                Err(error)
            }
        }
    }

    /// C# `StartRemoteAsync`: connected first, on a connection that still shares the workspace, unless stopped meanwhile. False when a
    /// stop came before the host took it; with attachments that is a cancellation instead, as a local start's is, so the caller keeps them.
    async fn start_remote(&self, request: &StartRunRequest, workspace: Workspace, holder: u64) -> Result<bool> {
        let Some(client) = &self.remote else { return Err(RunError::State(strings::get("remote.run.error.notConnected"))) };
        client.connect(workspace.clone()).await?;
        let cancelled =
            |state: &State| state.closing || state.routes.get(&request.session_id).is_none_or(|r| r.holder != holder || r.cancelled);
        let started = if cancelled(&lock(&self.shared.state)) {
            Err(RunError::Cancelled(String::new()))
        } else {
            client.start(request.clone(), workspace).await
        };
        match started {
            Ok(()) => {}
            Err(RunError::Cancelled(_)) => {
                if request.attachment_list().is_some() {
                    return Err(RunError::Cancelled(strings::get("run.error.attachmentSendCancelled")));
                }
                return Ok(false);
            }
            Err(error) => return Err(error),
        }
        // A stop that came after the check above but before the client listed the run found nothing to stop there: it is stopped now.
        if cancelled(&lock(&self.shared.state)) {
            let _ = client.stop(request.session_id.clone()).await;
        }
        Ok(true)
    }

    /// C# `SayIfOwned`: `events` applied only while route `holder` is still the pane's, checked and applied under one lock.
    fn say_if_owned(&self, session_id: &str, holder: u64, events: Vec<RunEvent>) {
        let mut received = vec![];
        {
            let mut state = lock(&self.shared.state);
            if state.routes.get(session_id).is_none_or(|r| r.holder != holder) {
                return;
            }
            for value in events {
                let applied = self.shared.receive_locked(&mut state, &value);
                received.push((value, applied));
            }
        }
        for (value, applied) in received {
            if value.kind == "status" && matches!(value.status.as_deref(), Some("stopped" | "completed" | "error")) {
                self.touch_pane(&value.session_id);
            }
            self.shared.after_receive(value, applied);
        }
    }

    /// C# `AnswerRemote`: an answer to a remote pane's request goes out without holding the caller. Only an answer that failed is said,
    /// in the pane, and only while the run it was sent for is still the pane's.
    fn answer_remote(
        &self,
        session_id: &str,
        answer: impl FnOnce(Arc<dyn RemoteRunner>) -> BoxFuture<'static, Result<()>> + Send + 'static,
    ) {
        let Some(client) = self.remote.clone() else { return };
        let holder = lock(&self.shared.state).routes.get(session_id).map(|r| r.holder);
        let shared = self.shared.clone();
        let session_id = session_id.to_string();
        tokio::spawn(async move {
            if let (Err(error), Some(holder)) = (answer(client).await, holder) {
                let event = RunEvent::log(&session_id, "error", error.message(), None);
                let received = {
                    let mut state = lock(&shared.state);
                    if state.routes.get(&session_id).is_none_or(|r| r.holder != holder) {
                        return;
                    }
                    shared.receive_locked(&mut state, &event)
                };
                shared.after_receive(event, received);
            }
        });
    }

    /// `StopAsync`: a route not started yet is marked, so its start stops; a started one is stopped by its runner.
    pub async fn stop(&self, id: &str) -> Result<()> {
        // A mirrored pane runs on its host: the stop goes there.
        if let Some(mirror) = self.mirror_of(id) {
            let mirror = mirror?;
            return mirror.stop(id.to_string()).await;
        }
        {
            let mut state = lock(&self.shared.state);
            let Some(route) = state.routes.get_mut(id) else { return Ok(()) };
            route.cancelled = true;
            if !route.started {
                return Ok(());
            }
        }
        if self.remote_pane(id)
            && let Some(remote) = &self.remote
        {
            return remote.stop(id.to_string()).await;
        }
        self.manager.stop(id).await
    }

    /// `RespondToToolPermission`: 이번만 허용 / 거부, the only way a request is ever answered.
    pub async fn respond_to_tool_permission(&self, session_id: &str, request_id: &str, allow: bool) -> Result<()> {
        // A mirrored pane's request is its host's: the answer goes there.
        if let Some(mirror) = self.mirror_of(session_id) {
            mirror?.respond_to_tool_permission(session_id.into(), request_id.into(), allow);
            return Ok(());
        }
        if self.remote_pane(session_id) && self.remote.is_some() {
            let (session, request) = (session_id.to_string(), request_id.to_string());
            self.answer_remote(session_id, move |client| {
                Box::pin(async move { client.respond_to_tool_permission(session, request, allow).await })
            });
            return Ok(());
        }
        self.manager.respond_to_tool_permission(session_id, request_id, allow)
    }

    /// MC-34: the connection a waiting network card of a local pane asks about (None for any other request).
    pub fn sandbox_target(&self, session_id: &str, request_id: &str) -> Option<crate::sandbox::hosts::Target> {
        if self.mirror_of(session_id).is_some() || self.remote_pane(session_id) {
            return None;
        }
        self.manager.sandbox_target(session_id, request_id)
    }

    /// `AnswerQuestionnaire`.
    pub async fn answer_questionnaire(
        &self,
        session_id: &str,
        request_id: &str,
        answers: &IndexMap<String, UserQuestionAnswer>,
    ) -> Result<()> {
        if let Some(mirror) = self.mirror_of(session_id) {
            mirror?.answer_questions(session_id.into(), request_id.into(), answers.clone());
            return Ok(());
        }
        if self.remote_pane(session_id) && self.remote.is_some() {
            let (session, request, answers) = (session_id.to_string(), request_id.to_string(), answers.clone());
            self.answer_remote(session_id, move |client| Box::pin(async move { client.answer_questions(session, request, answers).await }));
            return Ok(());
        }
        self.manager.answer_questionnaire(session_id, request_id, answers)
    }

    /// `AnswerPlan`: None for a remote pane (its record comes back as the host's event).
    pub async fn answer_plan(&self, session_id: &str, request_id: &str, decision: &PlanDecision) -> Result<Option<PlanRecord>> {
        if let Some(mirror) = self.mirror_of(session_id) {
            mirror?.answer_plan(session_id.into(), request_id.into(), decision.clone());
            return Ok(None);
        }
        if self.remote_pane(session_id) && self.remote.is_some() {
            let (session, request, decision) = (session_id.to_string(), request_id.to_string(), decision.clone());
            self.answer_remote(session_id, move |client| Box::pin(async move { client.answer_plan(session, request, decision).await }));
            return Ok(None);
        }
        self.manager.answer_plan(session_id, request_id, decision).map(Some)
    }

    /// `TrySteerAsync`: a notice handed to the pane's running local Claude turn, recorded as the user's line.
    pub fn try_steer(&self, session_id: &str, text: &str, source: Option<RequestSource>) -> bool {
        if self.mirror_of(session_id).is_some() || self.remote_pane(session_id) || !self.manager.try_steer(session_id, text) {
            return false;
        }
        let provider =
            lock(&self.shared.state).snapshot.session(session_id).and_then(|s| s.provider.clone()).unwrap_or_else(|| "claude".to_string());
        self.shared.receive(RunEvent::log(session_id, "user", text, Some(provider.as_str())).sent_from(source));
        true
    }

    /// MC-38: the app quits keeping its work: a run that ends from now on (one let go of to the background daemon among them) ends as
    /// the quit's, so delegation records a child's as killed by quitting (a later app carries it on), never as a human's stop.
    /// [`RunService::dispose`] follows.
    pub fn letting_go(&self) {
        lock(&self.shared.state).letting_go = true;
    }

    /// `DisposeAsync`'s run part: every run stopped, then one more save.
    pub async fn dispose(&self) {
        lock(&self.shared.state).closing = true;
        // The client's runs stop first (C#: and whatever that does never keeps this PC's runs from shutting down).
        if let Some(remote) = &self.remote {
            remote.dispose().await;
        }
        self.manager.dispose().await;
        self.release_antigravity_rules().await;
        self.shared.send(ServiceEvent::SaveNow);
    }
}

/// `PaneTitle.Requested`: a pane whose title follows its requests takes the new one.
fn requested(session: &RunSession, input: &str) -> RunSession {
    let mut next = session.clone();
    if normalize::follows_requests(session)
        && let Some(title) = normalize::shortened(normalize::ask_question(input))
    {
        next.title = Some(title);
    }
    next
}

/// `ResolveLocal` and `StateStore.ResolveLocalAsync`: a local workspace the state has, its folder there.
fn resolve_local(shared: &Shared, id: &str) -> Result<Workspace> {
    let state = lock(&shared.state);
    let workspace =
        state.snapshot.workspace(id).cloned().ok_or_else(|| RunError::Invalid(strings::get("run.error.localWorkspaceNotRegistered")))?;
    if workspace.remote.is_some() {
        return Err(RunError::State(strings::get("run.error.approvedWorkspaceOnly")));
    }
    if !Path::new(workspace.path()).is_dir() {
        return Err(RunError::Io(strings::get("store.error.workspaceFolderNotFound")));
    }
    Ok(workspace)
}

/// A pane read whole from its file, with what was added to it meanwhile (while its body was being read) laid over by id.
fn with_additions(mut whole: RunSession, now: &RunSession) -> RunSession {
    let mut logs = whole.logs().to_vec();
    for entry in now.logs() {
        if !logs.iter().any(|e| e.id == entry.id) {
            logs.push(entry.clone());
        }
    }
    whole.logs = Some(logs);
    let mut runs = whole.graph_runs().to_vec();
    for run in now.graph_runs() {
        match runs.iter().position(|r| r.id == run.id) {
            Some(at) => runs[at] = run.clone(),
            None => runs.push(run.clone()),
        }
    }
    whole.graph_runs = Some(runs);
    RunSession {
        plan_history: now.plan_history.clone().or(whole.plan_history.take()),
        todo_progress: now.todo_progress.clone().or(whole.todo_progress.take()),
        background_work: now.background_work.clone().or(whole.background_work.take()),
        shell_block_runs: now.shell_block_runs.clone().or(whole.shell_block_runs.take()),
        // The pane's own fields as they are now; its body as read and added to.
        logs: whole.logs.take(),
        graph_runs: whole.graph_runs.take(),
        body_on_disk: false,
        stored_digest: None,
        ..now.clone()
    }
}

/// MC-47: whether a pane's own folder can take a run: a folder here, or a remote folder an SSH workspace's run goes into (its machine's
/// `cd` says whether it is there).
fn worktree_reachable(workspace: &mighty_core::model::Workspace, folder: &str) -> bool {
    match &workspace.ssh {
        Some(_) => mighty_core::ssh::valid_remote_dir(folder),
        None => Path::new(folder).is_dir(),
    }
}

/// The workspace's folder as its runs name it (`MIGHTY_WORKSPACE_FOLDER`): an SSH workspace's remote folder (MC-47), else its path.
fn workspace_folder(workspace: &mighty_core::model::Workspace) -> String {
    workspace.ssh.as_ref().map_or_else(|| workspace.path().to_string(), |reference| reference.dir.clone())
}

/// MC-346: the blocks a change pushed out of the front of a full local Claude pane, oldest first, each linked to the block that now
/// follows it, so the disk archive's chain from the pane's first block back stays whole whichever path trimmed the log.
fn older_logs(before: Option<&RunSession>, after: Option<&RunSession>) -> Vec<ServiceEvent> {
    let (Some(before), Some(after)) = (before, after) else { return Vec::new() };
    if after.kind() != "claude" || after.mirror.is_some() || after.logs().len() < apply::MAXIMUM_ENTRIES {
        return Vec::new();
    }
    let (old, now) = (before.logs(), after.logs());
    let Some(first) = now.first() else { return Vec::new() };
    if old.first().is_none_or(|e| e.id() == first.id()) {
        return Vec::new();
    }
    let Some(at) = old.iter().position(|e| e.id() == first.id()) else { return Vec::new() };
    (0..at)
        .map(|i| ServiceEvent::OlderLog {
            pane: after.id().into(),
            before: old.get(i + 1).filter(|_| i + 1 < at).map_or(first.id(), |e| e.id()).into(),
            entry: Box::new(old[i].clone()),
        })
        .collect()
}

#[cfg(test)]
mod memory_policy_tests {
    use super::*;
    use mighty_core::model::LogEntry;

    fn make_pane(id: &str, ws: &str, status: &str) -> Arc<RunSession> {
        Arc::new(RunSession {
            id: Some(id.into()),
            workspace_id: Some(ws.into()),
            title: Some(id.into()),
            kind: Some("claude".into()),
            provider: Some("claude".into()),
            status: Some(status.into()),
            logs: Some(vec![
                LogEntry::new(format!("{id}-u"), "user", "hello".into(), "2026-11-22T00:00:00Z".into(), Some("claude".into())),
                LogEntry::new(format!("{id}-a"), "assistant", "world".into(), "2026-11-22T00:01:00Z".into(), Some("claude".into())),
            ]),
            ..RunSession::default()
        })
    }

    #[test]
    fn evict_idle_bodies_skips_active_running_and_pinned_panes_and_evicts_oldest_inactive() {
        let env = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(Default::default()));
        let catalog = Arc::new(ProviderCatalog::new(Arc::new(mighty_platform::fake::FakeProcessHost::default()), env, None));
        let root_a = if cfg!(windows) { r"C:\a" } else { "/a" };
        let root_b = if cfg!(windows) { r"C:\b" } else { "/b" };
        let snapshot = AppSnapshot {
            workspaces: Some(vec![
                Workspace { id: Some("w-active".into()), path: Some(root_a.into()), ..Workspace::default() },
                Workspace { id: Some("w-idle".into()), path: Some(root_b.into()), ..Workspace::default() },
            ]),
            sessions: Some(vec![
                make_pane("p-active", "w-active", "idle"),
                make_pane("p-running", "w-idle", "running"),
                make_pane("p-pinned", "w-idle", "idle"),
                make_pane("p-old", "w-idle", "completed"),
                make_pane("p-recent", "w-idle", "completed"),
            ]),
            active_workspace_id: Some("w-active".into()),
            active_session_id: Some("p-active".into()),
            ..AppSnapshot::default()
        };
        let (service, mut events) = RunService::new(
            snapshot,
            catalog,
            RunServiceOptions {
                plugin_directory: String::new(),
                permission_card: false,
                remote: None,
                configure: None,
                admitting: None,
                binding: None,
                delegation: None,
            },
        );

        // Age `p-old` beyond `idle_ttl` (300s), while keeping `p-recent` fresh; with `max_hot_inactive = 1`, `p-old` evicts and `p-recent` stays.
        {
            let mut touched = lock(&service.last_touched);
            touched.insert("p-old".into(), Instant::now() - Duration::from_secs(600));
            touched.insert("p-recent".into(), Instant::now());
        }

        let evicted = service.evict_idle_bodies(Duration::from_secs(300), 1, |pane| pane.id() == "p-pinned");
        assert_eq!(evicted, vec!["p-old".to_string()]);

        let after = service.snapshot();
        assert!(!after.session("p-active").unwrap().body_on_disk, "active workspace pane stays hot");
        assert!(!after.session("p-running").unwrap().body_on_disk, "running pane stays hot");
        assert!(!after.session("p-pinned").unwrap().body_on_disk, "pinned pane stays hot");
        assert!(!after.session("p-recent").unwrap().body_on_disk, "recent pane within max_hot_inactive stays hot");
        assert!(after.session("p-old").unwrap().body_on_disk, "idle inactive pane evicted to disk");
        assert!(matches!(events.try_recv(), Ok(ServiceEvent::Changed)), "ServiceEvent::Changed emitted");
    }

    fn idle_service(panes: Vec<Arc<RunSession>>) -> (RunService, tokio::sync::mpsc::UnboundedReceiver<ServiceEvent>) {
        let env = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(Default::default()));
        let catalog = Arc::new(ProviderCatalog::new(Arc::new(mighty_platform::fake::FakeProcessHost::default()), env, None));
        let root = |name: &str| if cfg!(windows) { format!(r"C:\{name}") } else { format!("/{name}") };
        let snapshot = AppSnapshot {
            workspaces: Some(vec![
                Workspace { id: Some("w-active".into()), path: Some(root("a")), ..Workspace::default() },
                Workspace { id: Some("w-idle".into()), path: Some(root("b")), ..Workspace::default() },
            ]),
            sessions: Some(panes),
            active_workspace_id: Some("w-active".into()),
            ..AppSnapshot::default()
        };
        RunService::new(
            snapshot,
            catalog,
            RunServiceOptions {
                plugin_directory: String::new(),
                permission_card: false,
                remote: None,
                configure: None,
                admitting: None,
                binding: None,
                delegation: None,
            },
        )
    }

    /// A pane nobody touched since the service started is not idle: it ages from the first look, so a fresh launch does not evict
    /// every inactive pane at once.
    #[test]
    fn a_pane_without_a_last_touched_entry_is_not_idle() {
        let (service, _events) = idle_service(vec![make_pane("p-new", "w-idle", "completed")]);
        // The service stamps the panes it starts with; a pane that arrives later (a restored or created one) has no stamp.
        lock(&service.last_touched).remove("p-new");
        let evicted = service.evict_idle_bodies(Duration::from_secs(300), 8, |_| false);
        assert!(evicted.is_empty(), "never-touched is not idle");
        assert!(lock(&service.last_touched).contains_key("p-new"), "it is recorded as touched now, so it ages from here");
        assert!(!service.snapshot().session("p-new").unwrap().body_on_disk);
    }

    /// The evictor is given the pane the service holds now (not an id the store looks up in its older copy), and the pane that goes
    /// cold is the one it built from that.
    #[test]
    fn the_evictor_gets_the_live_pane_and_what_it_builds_replaces_it() {
        let live = Arc::new(RunSession {
            title: Some("changed since the last save".into()),
            ..(*make_pane("p-live", "w-idle", "completed")).clone()
        });
        let (service, _events) = idle_service(vec![live]);
        lock(&service.last_touched).insert("p-live".into(), Instant::now() - Duration::from_secs(900));
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = seen.clone();
        service.set_body_evictor(Arc::new(move |pane: &Arc<RunSession>| {
            lock(&sink).push(pane.title().to_string());
            Some(pane.evicted_to_disk())
        }));
        let evicted = service.evict_idle_bodies(Duration::from_secs(300), 8, |_| false);
        assert_eq!(evicted, vec!["p-live".to_string()]);
        assert_eq!(*lock(&seen), vec!["changed since the last save".to_string()]);
        let cold = service.snapshot().session("p-live").unwrap().clone();
        assert!(cold.body_on_disk && cold.title() == "changed since the last save");
    }

    /// The service began to close while the store was evicting: the service keeps its hot pane and the store is read back, so the two
    /// agree about where the body is.
    #[test]
    fn a_service_that_closes_during_an_eviction_makes_the_store_load_the_body_again() {
        let (service, _events) = idle_service(vec![make_pane("p-race", "w-idle", "completed")]);
        lock(&service.last_touched).insert("p-race".into(), Instant::now() - Duration::from_secs(900));
        let shared = service.shared.clone();
        service.set_body_evictor(Arc::new(move |pane: &Arc<RunSession>| {
            lock(&shared.state).closing = true;
            Some(pane.evicted_to_disk())
        }));
        let reloaded: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = reloaded.clone();
        service.set_body_loader(Arc::new(move |pane: &RunSession| {
            lock(&sink).push(pane.id().to_string());
            None
        }));
        let evicted = service.evict_idle_bodies(Duration::from_secs(300), 8, |_| false);
        assert!(evicted.is_empty());
        assert_eq!(*lock(&reloaded), vec!["p-race".to_string()]);
        assert!(!service.snapshot().session("p-race").unwrap().body_on_disk);
    }
}
