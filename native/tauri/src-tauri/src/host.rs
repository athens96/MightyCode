//! The page's host (C# `WebBridge`, MightyCode.WinUI/WebBridge.cs, and the window state `WebShellModel` reads): page → host
//! messages arrive through one command, `host_post`; every host → page message — a call's result and every push — leaves through
//! one Tauri event, `host-message`, from one thread, so they reach the page in the order they were posted (a push posted while a
//! call is handled arrives before its result).
//!
//! - A call `{kind:"call", id, method, args?}` is answered `{kind:"result", id, ok, value?, error?}` (a null value or error left
//!   out). Calls run as C#'s `async void Receive` runs them on its UI thread: each starts in the order the page posted it and runs
//!   up to its first wait before the next starts (so what a call does at once, an `updateDraft` before a `send`, is in order), and
//!   from there each goes on its own (a stop waiting for its run, a send waiting for its process, the file picker never hold up the
//!   others). A handler that panics answers `ok:false` and the next call is handled. A method this host does not have yet answers
//!   `ok:false, error:"unimplemented: <method>"`; its name is logged once and kept for `tauri-logs/unimplemented.json`.
//! - Pushes are dropped until the page has called `ready`, which pushes the whole snapshot before its result; a page that loads
//!   again starts over. A change is sent as a `delta` (`delta.rs`, C# `WebDelta`) at most 16 ms after it, coalesced with the
//!   others of that frame (`Bridge.Flush`'s timer), and a 100 ms poll catches a change made outside a call; the frame model
//!   (`shell`) is pushed when its JSON changed, looked at after every flush and every 250 ms (its relative times move on).
//! - Every change goes through [`View::update`] (C# `DesktopService.UpdateAsync`): normalized as C# normalizes it, then queued
//!   for saving (`store::Saver`). The store writes only when the app was started with `--allow-state-write`.

use std::any::Any;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, mpsc};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use mighty_core::AppSnapshot;
use mighty_core::locale::Locale;
use mighty_core::model::PaneLayoutNode;
use mighty_core::normalize;
use mighty_core::shell::{AppUpdateFrame, Attention, RemoteConnection, Runtime, ShellContext, ShellModel, WorkspaceGitInfo, shell_model};
use mighty_core::store::{Saver, Store};
use mighty_graph::view::MightyPushes;
use mighty_platform::{ProcessHost, SpawnRequest};
use mighty_run::{RunService, ServiceEvent};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};
use tauri::Emitter;

use crate::delta::Bridge;
use crate::logfile::LogFile;
use crate::panes::PaneUi;
use crate::running_now::PassingWords;
use crate::runs::Runs;
#[cfg(feature = "dev-harness")]
pub use crate::smoke::Smoke;

/// Uninhabited stand-in when built without `dev-harness` (`--no-default-features`): `Option<Smoke>` is zero-sized and
/// every `host.smoke.is_some()` check constant-folds to `false`.
#[cfg(not(feature = "dev-harness"))]
pub enum Smoke {}

#[cfg(not(feature = "dev-harness"))]
impl Smoke {
    pub fn pushed(&self, _kind: &str) {
        match *self {}
    }

    pub fn called(&self, _method: &str) {
        match *self {}
    }

    pub fn check(&self, _host: &Arc<Host>) {
        match *self {}
    }
}

/// The runtime the app's windows and events go through: Tauri's own (wry) in every build that ships or runs. The crate's unit tests
/// take Tauri's mock one, so they drive this same [`Host`] with no window, no webview and no event loop (test_host.rs, MC-544).
#[cfg(not(test))]
pub type Shell = tauri::Wry;
#[cfg(test)]
pub type Shell = tauri::test::MockRuntime;
pub type AppHandle = tauri::AppHandle<Shell>;

/// The event every host → page message travels on, and the window it goes to.
pub const EVENT: &str = "host-message";
pub const WINDOW: &str = "main";

pub type Reply = Result<Value, String>;
type Pending = Pin<Box<dyn Future<Output = Reply> + Send>>;
type Handler = Box<dyn Fn(Arc<Host>, Value) -> Pending + Send + Sync>;

/// The methods the page may call, by name.
#[derive(Default)]
pub struct Registry {
    handlers: HashMap<&'static str, Handler>,
}

impl Registry {
    pub fn add<F, Fut>(&mut self, name: &'static str, handler: F)
    where
        F: Fn(Arc<Host>, Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Reply> + Send + 'static,
    {
        self.handlers.insert(name, Box::new(move |host, args| Box::pin(handler(host, args))));
    }

    pub fn names(&self) -> BTreeSet<&'static str> {
        self.handlers.keys().copied().collect()
    }
}

/// Sentinel value for `sent_revision_atomic` before any snapshot/delta has been sent.
const NO_REVISION: u64 = u64::MAX;

/// MC-301: 16 ms frame pacing for active pushes; slowed windows when the window is hidden (`document.hidden`) or panes are off-screen.
const FRAME_WINDOW: Duration = Duration::from_millis(16);
const HIDDEN_FLUSH_WINDOW: Duration = Duration::from_millis(1000);
const HIDDEN_COALESCE_WINDOW: Duration = Duration::from_millis(500);
const HIDDEN_PANE_SYNC_INTERVAL: Duration = Duration::from_millis(1000);

/// Fingerprint of the inputs `shell-clock` reads so idle ticks skip rebuilding & serializing `ShellModel` JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShellKey {
    revision: u64,
    shell_epoch: u64,
    time_bucket: i64,
    shows_dashboard: bool,
    dialog_open: bool,
    error: Option<String>,
    git: Option<(String, Option<WorkspaceGitInfo>)>,
    app_update: Option<AppUpdateFrame>,
}

impl ShellKey {
    #[allow(clippy::too_many_arguments)]
    fn matches(
        &self,
        revision: u64,
        shell_epoch: u64,
        time_bucket: i64,
        shows_dashboard: bool,
        dialog_open: bool,
        error: &Option<String>,
        git: &Option<(String, Option<WorkspaceGitInfo>)>,
        app_update: &Option<AppUpdateFrame>,
    ) -> bool {
        self.revision == revision
            && self.shell_epoch == shell_epoch
            && self.time_bucket == time_bucket
            && self.shows_dashboard == shows_dashboard
            && self.dialog_open == dialog_open
            && self.error == *error
            && self.git == *git
            && self.app_update == *app_update
    }
}

/// Time bucket for `shell_model`: 1-second resolution while a Claude pane has a running elapsed timer, 1-minute resolution when idle
/// (`age_label` only changes on minute boundaries).
fn shell_time_bucket(snapshot: &AppSnapshot, now: chrono::DateTime<chrono::Utc>) -> i64 {
    let running_timer = snapshot.sessions().iter().any(|s| {
        s.kind() == "claude" && s.status() == "running" && s.run_timing.as_ref().is_some_and(|t| t.is_valid() && t.finished_at.is_none())
    });
    if running_timer { now.timestamp() } else { now.timestamp().div_euclid(60) }
}

/// The state the page sees, what was last sent of it, and the window's own state the frame model reads.
pub struct View {
    pub snapshot: AppSnapshot,
    /// Bumped by every change; a flush of a revision already sent sends nothing (C#: the snapshot's reference).
    revision: u64,
    revision_atomic: Arc<AtomicU64>,
    pub ready: bool,
    pub(crate) bridge: Bridge,
    sent_shell: Option<String>,
    last_shell_key: Option<ShellKey>,
    /// MC-612: the words of the last frame that only follow the runs.
    passing_words: PassingWords,
    /// The window's `layoutDefaults`: layouts made for workspaces without a saved one, kept so their ids stay put.
    pub layout_defaults: HashMap<String, PaneLayoutNode>,
    pub shows_dashboard: bool,
    pub dialog_open: bool,
    /// The error banner (C#'s `error.Text`).
    pub error: Option<String>,
    /// The active workspace's git: the key it was read for (`id|path`) and what it said.
    git: Option<(String, Option<WorkspaceGitInfo>)>,
    saver: Option<Arc<Saver>>,
    /// The run service, which owns the state once it is attached: `snapshot` is then its copy for the page (`sync`).
    service: Option<Arc<RunService>>,
    /// Non-blocking callback invoked when `sync()` sees active-workspace panes whose bodies are still on disk.
    body_wake: Option<Arc<dyn Fn(String) + Send + Sync>>,
    /// The never-shown pane views the page writes in (C# `views`, `WebPane`): composer, cards and Mighty state per pane.
    pub panes: HashMap<String, PaneUi>,
    /// The panes whose Mighty view the page shows, and what was last pushed for each (C# `webMighty`).
    pub mighty: MightyPushes,
    /// MC-301: when hidden panes were last synced by a periodic catch-up flush.
    last_hidden_pane_sync: Instant,
}

impl View {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn bump_revision(&mut self) {
        self.revision += 1;
        self.revision_atomic.store(self.revision, Ordering::Release);
    }

    #[cfg(test)]
    pub(crate) fn for_test(service: Arc<RunService>) -> View {
        View {
            snapshot: service.snapshot(),
            revision: 0,
            revision_atomic: Arc::new(AtomicU64::new(0)),
            ready: false,
            bridge: Bridge::default(),
            sent_shell: None,
            last_shell_key: None,
            passing_words: PassingWords::default(),
            layout_defaults: HashMap::new(),
            shows_dashboard: false,
            dialog_open: false,
            error: None,
            git: None,
            saver: None,
            service: Some(service),
            body_wake: None,
            panes: HashMap::new(),
            mighty: MightyPushes::default(),
            last_hidden_pane_sync: Instant::now(),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_body_wake(&mut self, wake: Arc<dyn Fn(String) + Send + Sync>) {
        self.body_wake = Some(wake);
    }

    /// C# `DesktopService.UpdateAsync`: the change, normalized as C# normalizes every change, then saved (queued).
    pub fn update(&mut self, change: impl FnOnce(&mut AppSnapshot)) -> Result<(), String> {
        if let Some(service) = self.service.clone() {
            // The service normalizes it under its own lock (a run's events may land meanwhile) and asks for the save.
            service
                .update(|current| {
                    let mut next = current.clone();
                    change(&mut next);
                    // MC-59: every agent pane of this computer is a bot; a new one is named before the change is normalized.
                    normalize::name_bots_avoiding(
                        &mut next,
                        |state| crate::methods::chosen_language(state.language_preference()),
                        crate::automation::called_bots,
                    );
                    next
                })
                .map_err(|e| e.to_string())?;
            self.sync();
            return Ok(());
        }
        let mut next = self.snapshot.clone();
        change(&mut next);
        normalize::name_bots_avoiding(
            &mut next,
            |state| crate::methods::chosen_language(state.language_preference()),
            crate::automation::called_bots,
        );
        let next = normalize::normalize(&next, false).map_err(|e| e.to_string())?;
        self.snapshot = next;
        self.bump_revision();
        if let Some(saver) = &self.saver {
            saver.queue(self.snapshot.clone());
        }
        Ok(())
    }

    /// The state replaced as it is, without a normalize or a save (a change C# makes to `snapshot` directly).
    #[cfg(feature = "dev-harness")]
    pub fn replace(&mut self, next: AppSnapshot) {
        if let Some(service) = &self.service {
            service.replace(next.clone());
        }
        self.snapshot = next;
        self.bump_revision();
    }

    /// The page's copy taken from the service again (a run event changed it, or a change went through it). Never performs
    /// synchronous disk I/O under `host.view()`: if the active workspace has lazy panes still on disk, schedules a coalesced
    /// background load via `body_wake` (`bodies.rs`) instead.
    pub fn sync(&mut self) {
        if let Some(service) = &self.service {
            let snapshot = service.snapshot();
            let missing_workspace = snapshot
                .active_workspace_id
                .as_ref()
                .filter(|active| snapshot.sessions().iter().any(|s| s.body_on_disk && s.workspace_id() == active.as_str()))
                .cloned();
            self.snapshot = snapshot;
            self.bump_revision();
            if let (Some(workspace), Some(load)) = (missing_workspace, self.body_wake.as_ref()) {
                load(workspace);
            }
        }
    }

    /// The state as it is now, what a save writes: the run service's once it is attached (it owns the state; the page's copy may not
    /// have taken its latest events yet), else the page's copy.
    pub fn current(&self) -> AppSnapshot {
        match &self.service {
            Some(service) => service.snapshot(),
            None => self.snapshot.clone(),
        }
    }
}

/// Payload of a queued host → page message; terminal output chunks stay decoded as raw bytes so same-pane
/// chunks concatenate cleanly before base64-encoding and serializing once off the main thread.
enum OutgoingPayload {
    Json(String),
    TerminalOutput { pane_id: String, bytes: Vec<u8> },
}

impl OutgoingPayload {
    fn into_json(self) -> String {
        use base64::Engine as _;
        match self {
            OutgoingPayload::Json(json) => json,
            OutgoingPayload::TerminalOutput { pane_id, bytes } => {
                let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
                format!(
                    "{{\"kind\":\"terminal\",\"paneId\":{},\"message\":{{\"type\":\"output\",\"data\":{}}}}}",
                    serde_json::to_string(&pane_id).unwrap_or_default(),
                    serde_json::to_string(&encoded).unwrap_or_default()
                )
            }
        }
    }
}

/// Coalescing key for a host → page `event` push; only final statuses (`completed`, `error`, `stopped`)
/// carry the `status-final:` prefix that drops a queued `activity:` event for the same pane.
fn event_push_key(kind: &str, session_id: &str, status: Option<&str>) -> Option<String> {
    match kind {
        "activity" => Some(format!("activity:{session_id}")),
        "status" if matches!(status, Some("stopped" | "completed" | "error")) => Some(format!("status-final:{session_id}")),
        "status" => Some(format!("status:{session_id}")),
        _ => None,
    }
}

/// One message for the page: its kind, optional coalescing key, payload, and urgency.
pub(crate) struct Outgoing {
    kind: String,
    key: Option<String>,
    payload: OutgoingPayload,
    urgent: bool,
}

impl Outgoing {
    fn is_urgent(kind: &str) -> bool {
        matches!(kind, "result" | "snapshot" | "dialog" | "dialogClose" | "dialogUpdate" | "permission" | "select" | "menu" | "fill")
    }

    pub(crate) fn json(kind: impl Into<String>, key: Option<String>, json: String) -> Outgoing {
        let kind = kind.into();
        let urgent = Self::is_urgent(&kind);
        Outgoing { kind, key, payload: OutgoingPayload::Json(json), urgent }
    }

    pub(crate) fn terminal_output(pane_id: String, base64_data: String) -> Outgoing {
        use base64::Engine as _;
        match base64::engine::general_purpose::STANDARD.decode(&base64_data) {
            Ok(bytes) => Outgoing {
                kind: "terminal".into(),
                key: Some(pane_id.clone()),
                payload: OutgoingPayload::TerminalOutput { pane_id, bytes },
                urgent: false,
            },
            Err(_) => {
                // Non-base64 fallback: keep keyed by pane so ordering is preserved without merging.
                let json = format!(
                    "{{\"kind\":\"terminal\",\"paneId\":{},\"message\":{{\"type\":\"output\",\"data\":{}}}}}",
                    serde_json::to_string(&pane_id).unwrap_or_default(),
                    serde_json::to_string(&base64_data).unwrap_or_default()
                );
                Outgoing { kind: "terminal".into(), key: Some(pane_id), payload: OutgoingPayload::Json(json), urgent: false }
            }
        }
    }
}

enum OutboxCmd {
    Message(Outgoing),
    FlushNow,
}

/// One finished frame ready to hand to Tauri's `emit_to` (JSON built off the main thread).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EmittedFrame {
    pub(crate) kind: String,
    pub(crate) json: String,
    pub(crate) message_count: usize,
}

/// MC-301: coalesces same-kind pushes within a ~16 ms frame without reordering across incompatible kinds,
/// and packs multi-message frames into a single `{"kind":"batch","messages":[...]}` payload off the main thread.
#[derive(Default)]
pub(crate) struct PushCoalescer {
    pending: Vec<Outgoing>,
}

impl PushCoalescer {
    pub(crate) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub(crate) fn push(&mut self, msg: Outgoing) {
        match msg.kind.as_str() {
            "snapshot" => {
                self.pending.retain(|m| !matches!(m.kind.as_str(), "snapshot" | "delta"));
                self.pending.push(msg);
            }
            "shell" | "text" | "review" | "remoteLoops" => {
                if let Some(slot) = self.pending.iter_mut().rev().find(|m| m.kind == msg.kind) {
                    *slot = msg;
                } else {
                    self.pending.push(msg);
                }
            }
            "composer" | "cards" | "native" | "gitProgress" if msg.key.is_some() => {
                if let Some(slot) = self.pending.iter_mut().rev().find(|m| m.kind == msg.kind && m.key == msg.key) {
                    *slot = msg;
                } else {
                    self.pending.push(msg);
                }
            }
            "event" => {
                if let Some(key) = &msg.key {
                    if key.starts_with("activity:") {
                        if let Some(slot) = self.pending.iter_mut().rev().find(|m| m.kind == "event" && m.key.as_deref() == Some(key)) {
                            *slot = msg;
                            return;
                        }
                    } else if let Some(session_id) = key.strip_prefix("status-final:") {
                        let activity_key = format!("activity:{session_id}");
                        self.pending.retain(|m| !(m.kind == "event" && m.key.as_deref() == Some(activity_key.as_str())));
                    }
                }
                self.pending.push(msg);
            }
            "terminal" => {
                if let OutgoingPayload::TerminalOutput { pane_id, bytes } = &msg.payload
                    && let Some(last_same_pane) =
                        self.pending.iter_mut().rev().find(|m| m.kind == "terminal" && m.key.as_deref() == Some(pane_id.as_str()))
                    && let OutgoingPayload::TerminalOutput { bytes: existing, .. } = &mut last_same_pane.payload
                {
                    existing.extend_from_slice(bytes);
                    return;
                }
                self.pending.push(msg);
            }
            _ => self.pending.push(msg),
        }
    }

    /// Consumes the coalesced frame: emits a single message directly when 1 message is queued,
    /// or wraps ≥2 ordered messages into a single `{"kind":"batch","messages":[...]}` payload.
    pub(crate) fn take_frame(&mut self) -> Option<EmittedFrame> {
        let count = self.pending.len();
        if count == 0 {
            return None;
        }
        if count == 1 {
            let msg = self.pending.pop()?;
            return Some(EmittedFrame { kind: msg.kind, json: msg.payload.into_json(), message_count: 1 });
        }
        let items: Vec<String> = self.pending.drain(..).map(|m| m.payload.into_json()).collect();
        let total: usize = items.iter().map(String::len).sum::<usize>() + items.len() + 32;
        let mut json = String::with_capacity(total);
        json.push_str(r#"{"kind":"batch","messages":["#);
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                json.push(',');
            }
            json.push_str(item);
        }
        json.push_str("]}");
        Some(EmittedFrame { kind: "batch".into(), json, message_count: count })
    }
}

/// Runs the frame-coalescing outbox worker loop off the main thread.
///
/// Leading-edge + frame-window pacing:
/// - First message after idle (`>= frame_window` since last emit) drains any already-queued messages and emits immediately (0 ms added latency).
/// - Messages arriving within `frame_window` coalesce in [`PushCoalescer`] until the frame boundary.
/// - Urgent messages (`result`, `snapshot`, dialogs, permissions, etc.) and `FlushNow` bypass the wait and emit immediately, preserving exact order.
fn run_outbox_loop(
    outgoing: mpsc::Receiver<OutboxCmd>,
    hidden: Arc<AtomicBool>,
    visible_window: Duration,
    hidden_window: Duration,
    mut emit: impl FnMut(EmittedFrame),
) {
    let mut coalescer = PushCoalescer::default();
    let mut last_emit: Option<Instant> = None;

    let mut flush = |coalescer: &mut PushCoalescer, last_emit: &mut Option<Instant>| {
        if let Some(frame) = coalescer.take_frame() {
            emit(frame);
            *last_emit = Some(Instant::now());
        }
    };

    loop {
        if coalescer.is_empty() {
            let Ok(cmd) = outgoing.recv() else { break };
            let mut urgent = matches!(cmd, OutboxCmd::FlushNow);
            if let OutboxCmd::Message(msg) = cmd {
                urgent |= msg.urgent;
                coalescer.push(msg);
            }
            // Drain anything already waiting in the channel so paired pushes (e.g. delta + shell, snapshot + result) batch together.
            while let Ok(next) = outgoing.try_recv() {
                match next {
                    OutboxCmd::FlushNow => urgent = true,
                    OutboxCmd::Message(msg) => {
                        urgent |= msg.urgent;
                        coalescer.push(msg);
                    }
                }
            }
            let is_hidden = hidden.load(Ordering::Acquire);
            let window = if is_hidden { hidden_window } else { visible_window };
            let idle_ready = last_emit.is_none_or(|at| at.elapsed() >= window);
            if urgent || (idle_ready && !is_hidden) || window.is_zero() {
                flush(&mut coalescer, &mut last_emit);
            }
        } else {
            let window = if hidden.load(Ordering::Acquire) { hidden_window } else { visible_window };
            let remaining = match last_emit {
                Some(at) => (at + window).checked_duration_since(Instant::now()),
                None => Some(window),
            };
            let Some(wait) = remaining.filter(|d| !d.is_zero()) else {
                flush(&mut coalescer, &mut last_emit);
                continue;
            };
            match outgoing.recv_timeout(wait) {
                Ok(OutboxCmd::FlushNow) => {
                    while let Ok(next) = outgoing.try_recv() {
                        if let OutboxCmd::Message(msg) = next {
                            coalescer.push(msg);
                        }
                    }
                    flush(&mut coalescer, &mut last_emit);
                }
                Ok(OutboxCmd::Message(msg)) => {
                    let mut urgent = msg.urgent;
                    coalescer.push(msg);
                    while let Ok(next) = outgoing.try_recv() {
                        match next {
                            OutboxCmd::FlushNow => urgent = true,
                            OutboxCmd::Message(m) => {
                                urgent |= m.urgent;
                                coalescer.push(m);
                            }
                        }
                    }
                    if urgent {
                        flush(&mut coalescer, &mut last_emit);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    flush(&mut coalescer, &mut last_emit);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    flush(&mut coalescer, &mut last_emit);
                    break;
                }
            }
        }
    }
    flush(&mut coalescer, &mut last_emit);
}

/// What a panic said, when it said it in words.
pub fn panic_text(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| text.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a message".into())
}

/// A call's future as the dispatcher runs it: a panic in it caught into an `Err` with what it said, and `first` told once its first
/// poll returned (the call ran up to its first wait, or to its end, or panicked).
pub struct Call<F: Future> {
    future: Pin<Box<F>>,
    first: Option<tokio::sync::oneshot::Sender<()>>,
}

impl<F: Future> Call<F> {
    pub fn new(future: F, first: tokio::sync::oneshot::Sender<()>) -> Call<F> {
        Call { future: Box::pin(future), first: Some(first) }
    }
}

impl<F: Future> Future for Call<F> {
    type Output = Result<F::Output, String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let polled = std::panic::catch_unwind(AssertUnwindSafe(|| this.future.as_mut().poll(cx)));
        if let Some(first) = this.first.take() {
            let _ = first.send(());
        }
        match polled {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
            Err(panic) => Poll::Ready(Err(panic_text(panic.as_ref()))),
        }
    }
}

/// One pass of a clock's loop: a panic in it is logged (once for each clock and message) and the loop goes on with its next pass.
fn guarded_pass(log: &LogFile, logged: &Mutex<BTreeSet<String>>, clock: &str, work: impl FnOnce()) {
    if let Err(panic) = std::panic::catch_unwind(AssertUnwindSafe(work)) {
        let line = format!("{clock}: a pass panicked: {}", panic_text(panic.as_ref()));
        if lock(logged).insert(line.clone()) {
            log.line(&line);
        }
    }
}

#[derive(Default)]
struct FlushState {
    pending: bool,
    immediate: bool,
    catchup: bool,
    hidden: bool,
    closed: bool,
}

/// Reusable coalescing flush wakeup shared between [`Host::schedule`] and the single `"host-flush"` worker thread.
pub(crate) struct FlushWake {
    state: Mutex<FlushState>,
    signal: Condvar,
}

impl FlushWake {
    pub(crate) fn new() -> Arc<FlushWake> {
        Arc::new(FlushWake { state: Mutex::new(FlushState::default()), signal: Condvar::new() })
    }

    pub(crate) fn request(&self) {
        let mut state = lock(&self.state);
        if state.closed || state.pending {
            return;
        }
        state.pending = true;
        self.signal.notify_one();
    }

    /// Requests an immediate catch-up flush (0 ms wait), e.g. when returning from hidden to visible.
    pub(crate) fn request_catchup(&self) {
        let mut state = lock(&self.state);
        if state.closed {
            return;
        }
        state.pending = true;
        state.immediate = true;
        state.catchup = true;
        self.signal.notify_one();
    }

    pub(crate) fn set_hidden(&self, hidden: bool) {
        let mut state = lock(&self.state);
        if state.hidden == hidden {
            return;
        }
        state.hidden = hidden;
        if !hidden {
            // Wake early from any long hidden wait so catch-up runs immediately.
            self.signal.notify_all();
        }
    }

    fn close(&self) {
        let mut state = lock(&self.state);
        state.closed = true;
        self.signal.notify_all();
    }

    /// Waits for a flush request, coalesces over `visible_window` (or `hidden_window` while hidden), and returns
    /// `Some(catchup)` (`true` when a full visibility catch-up was requested) or `None` to exit.
    fn wait_next_paced(&self, visible_window: Duration, hidden_window: Duration) -> Option<bool> {
        let mut state = lock(&self.state);
        while !state.pending && !state.closed {
            state = self.signal.wait(state).unwrap_or_else(|p| p.into_inner());
        }
        if state.closed {
            return None;
        }
        let started = Instant::now();
        while !state.closed && !state.immediate {
            let window = if state.hidden { hidden_window } else { visible_window };
            if window.is_zero() {
                break;
            }
            let Some(remaining) = (started + window).checked_duration_since(Instant::now()) else {
                break;
            };
            let (next, timeout) = self.signal.wait_timeout(state, remaining).unwrap_or_else(|p| p.into_inner());
            state = next;
            if timeout.timed_out() {
                break;
            }
        }
        if state.closed {
            return None;
        }
        // Clear pending before flushing so changes arriving while flushing schedule another pass.
        let catchup = state.catchup;
        state.pending = false;
        state.immediate = false;
        state.catchup = false;
        Some(catchup)
    }

    /// Compatibility wrapper used by existing unit tests.
    #[cfg(test)]
    fn wait_next(&self, window: Duration) -> bool {
        self.wait_next_paced(window, window).is_some()
    }
}

/// Wakes sleeping clock threads immediately when the host begins closing or drops.
struct CloseSignal {
    /// Closed, and how many times the page or window became visible again (MC-328: a slowed clock wakes at once).
    closed: Mutex<(bool, u64)>,
    signal: Condvar,
}

impl CloseSignal {
    fn new() -> Arc<CloseSignal> {
        Arc::new(CloseSignal { closed: Mutex::new((false, 0)), signal: Condvar::new() })
    }

    fn close(&self) {
        lock(&self.closed).0 = true;
        self.signal.notify_all();
    }

    /// The page or window shows again: [`CloseSignal::wait_or_shown`]'s waiters wake (the others wait on).
    fn shown(&self) {
        lock(&self.closed).1 += 1;
        self.signal.notify_all();
    }

    fn wait(&self, duration: Duration) -> bool {
        let guard = lock(&self.closed);
        if guard.0 {
            return false;
        }
        let (guard, _) = self.signal.wait_timeout_while(guard, duration, |state| !state.0).unwrap_or_else(|p| p.into_inner());
        !guard.0
    }

    /// As [`CloseSignal::wait`], also ending early when the page or window shows again.
    fn wait_or_shown(&self, duration: Duration) -> bool {
        let guard = lock(&self.closed);
        if guard.0 {
            return false;
        }
        let shown = guard.1;
        let (guard, _) =
            self.signal.wait_timeout_while(guard, duration, |state| !state.0 && state.1 == shown).unwrap_or_else(|p| p.into_inner());
        !guard.0
    }
}

pub struct Host {
    pub app: AppHandle,
    pub data_dir: PathBuf,
    /// Every child the host starts (`Platform::processes`; README: Child processes).
    pub processes: Arc<dyn ProcessHost>,
    pub locale: Locale,
    pub version: String,
    pub log: LogFile,
    pub smoke: Option<Smoke>,
    /// The run engine, attached once the host exists (runs.rs).
    runs: OnceLock<Arc<Runs>>,
    view: Arc<Mutex<View>>,
    /// Lock-free mirror of `View::revision`, bumped on every state update/replace/sync.
    revision_atomic: Arc<AtomicU64>,
    /// Lock-free mirror of `View::ready`.
    ready_atomic: AtomicBool,
    /// Lock-free mirror of `View::bridge.sent_revision()` (`NO_REVISION` when `None`).
    sent_revision_atomic: AtomicU64,
    /// MC-301: true while the page reported `document.hidden === true` via `pageVisibility`, or (MC-328) while the main window
    /// cannot be seen at all (`window_occluded`): the clocks and pushes slow down.
    page_hidden: Arc<AtomicBool>,
    /// MC-301: what the page last reported (`pageVisibility`).
    page_reported_hidden: AtomicBool,
    /// MC-328: the main window covered whole, minimised, on another Space or the displays asleep (the Mac's occlusion state).
    window_occluded: AtomicBool,
    /// Orders the two hidden flags' changes into `page_hidden`.
    hidden_change: Mutex<()>,
    /// Bumped whenever an external subsystem feeding `ShellModel` changes (`remote`, `setup`, `companion`, `terminal`, `git`, etc.).
    shell_epoch: AtomicU64,
    /// In-flight lazy workspace body loads (`bodies.rs`).
    body_loads: Arc<crate::bodies::BodyLoads>,
    saver: Arc<Saver>,
    /// The profile's store: what it approved is what a save may write (`approve_local`).
    store: Arc<Mutex<Store>>,
    registry: Registry,
    outbox: Mutex<mpsc::Sender<OutboxCmd>>,
    unimplemented: Mutex<BTreeSet<String>>,
    /// The clocks' panics already logged.
    panics: Mutex<BTreeSet<String>>,
    /// Wakes the single reusable 16 ms coalescing flush worker.
    flush_wake: Arc<FlushWake>,
    /// Wakes background clock threads immediately on shutdown.
    close_signal: Arc<CloseSignal>,
    closed: AtomicBool,
    /// Quit began: the runs are being disposed before delegation stops and the last save (main.rs), C#'s `closing = true` at the start
    /// of `DisposeAsync`.
    quitting: AtomicBool,
}

impl Drop for Host {
    fn drop(&mut self) {
        self.flush_wake.close();
        self.close_signal.close();
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Host {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        app: AppHandle,
        data_dir: PathBuf,
        processes: Arc<dyn ProcessHost>,
        store: Store,
        locale: Locale,
        version: String,
        banner: Option<String>,
        log: LogFile,
        smoke: Option<Smoke>,
        registry: Registry,
    ) -> Arc<Host> {
        let (outbox, outgoing) = mpsc::channel::<OutboxCmd>();
        let page_hidden = Arc::new(AtomicBool::new(false));
        let outbox_hidden = page_hidden.clone();
        let emitter = app.clone();
        // One worker thread coalesces same-kind pushes within a ~16 ms frame, builds batch JSON off the main thread,
        // and emits finished RawValue strings in order.
        std::thread::Builder::new()
            .name("host-message".into())
            .spawn(move || {
                run_outbox_loop(outgoing, outbox_hidden, FRAME_WINDOW, HIDDEN_COALESCE_WINDOW, |frame| {
                    // MC-299: what the page is sent, by kind (perf_meter.rs).
                    crate::perf_meter::pushed(&frame.kind, frame.json.len());
                    match RawValue::from_string(frame.json) {
                        Ok(raw) => {
                            let _ = emitter.emit_to(WINDOW, EVENT, &raw);
                        }
                        Err(error) => eprintln!("a {} message is no JSON: {error}", frame.kind),
                    }
                });
            })
            .expect("the host-message thread");
        let snapshot = store.snapshot.clone();
        let store = Arc::new(Mutex::new(store));
        let revision_atomic = Arc::new(AtomicU64::new(0));
        let view = Arc::new(Mutex::new(View {
            snapshot,
            revision: 0,
            revision_atomic: revision_atomic.clone(),
            ready: false,
            bridge: Bridge::default(),
            sent_shell: None,
            last_shell_key: None,
            passing_words: PassingWords::default(),
            layout_defaults: HashMap::new(),
            shows_dashboard: false,
            dialog_open: false,
            error: banner,
            git: None,
            saver: None,
            service: None,
            body_wake: None,
            panes: HashMap::new(),
            mighty: MightyPushes::default(),
            last_hidden_pane_sync: Instant::now(),
        }));
        // Saves: the state as it is now when a scheduled one fires; written by the store (which writes nothing unless allowed).
        let (current, writer, failed_view, failed_log) = (view.clone(), store.clone(), view.clone(), LogFile::new(log.dir().to_path_buf()));
        let settings_app = app.clone();
        let failed_locale = locale;
        let saver = Arc::new(Saver::new(
            move || lock(&current).current(),
            move |snapshot| {
                // The Mac's settings in UserDefaults follow each save (settings_place.rs, M-J; nothing on Windows).
                crate::settings_place::mirror(&settings_app, snapshot);
                lock(&writer).save(snapshot)
            },
            move |error| {
                if matches!(error, mighty_core::store::StateError::WritesOff) {
                    return;
                }
                failed_log.line(&format!("save failed: {error}"));
                // window.error.saveFailed, as C#'s PersistenceFailed shows it.
                let text = failed_locale.get_with("window.error.saveFailed", &[("reason", &error.message(&failed_locale))]);
                lock(&failed_view).error = Some(text);
            },
        ));
        lock(&view).saver = Some(saver.clone());
        let flush_wake = FlushWake::new();
        let close_signal = CloseSignal::new();
        let host = Arc::new(Host {
            app,
            data_dir,
            processes,
            locale,
            version,
            log,
            smoke,
            runs: OnceLock::new(),
            view,
            revision_atomic,
            ready_atomic: AtomicBool::new(false),
            sent_revision_atomic: AtomicU64::new(NO_REVISION),
            page_hidden,
            page_reported_hidden: AtomicBool::new(false),
            window_occluded: AtomicBool::new(false),
            hidden_change: Mutex::new(()),
            shell_epoch: AtomicU64::new(0),
            body_loads: Arc::new(crate::bodies::BodyLoads::default()),
            saver,
            store,
            registry,
            outbox: Mutex::new(outbox),
            unimplemented: Mutex::new(BTreeSet::new()),
            panics: Mutex::new(BTreeSet::new()),
            flush_wake: flush_wake.clone(),
            close_signal,
            closed: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
        });
        // Single reusable 16 ms coalescing flush worker (slowed to HIDDEN_FLUSH_WINDOW while the page is hidden).
        let weak = Arc::downgrade(&host);
        std::thread::Builder::new()
            .name("host-flush".into())
            .spawn(move || {
                while let Some(catchup) = flush_wake.wait_next_paced(FRAME_WINDOW, HIDDEN_FLUSH_WINDOW) {
                    let Some(host) = weak.upgrade() else { return };
                    if host.closing() {
                        return;
                    }
                    if catchup {
                        host.pass("flush-catchup", || {
                            host.flush();
                            crate::panes::flush(&host);
                            crate::mighty::flush(&host);
                            host.flush_outbox_now();
                        });
                    } else {
                        host.pass("flush", || host.flush_paced());
                    }
                }
            })
            .expect("the host-flush thread");
        host
    }

    pub fn view(&self) -> MutexGuard<'_, View> {
        lock(&self.view)
    }

    /// Lock-free current state revision (`View::revision`), bumped on every update/replace/sync.
    pub fn revision(&self) -> u64 {
        self.revision_atomic.load(Ordering::Acquire)
    }

    /// Lock-free readiness flag (`View::ready`).
    pub fn is_ready(&self) -> bool {
        self.ready_atomic.load(Ordering::Acquire)
    }

    /// MC-301: true while the page reported `document.hidden === true`, or (MC-328) while the main window cannot be seen.
    pub fn is_page_hidden(&self) -> bool {
        self.page_hidden.load(Ordering::Acquire)
    }

    /// MC-301: updates visibility from the page's `visibilitychange` listener; returning to visible triggers one immediate catch-up flush.
    pub fn set_page_hidden(&self, hidden: bool) {
        self.page_reported_hidden.store(hidden, Ordering::Release);
        self.apply_hidden();
    }

    /// MC-328: the main window can no longer be seen (`true`) or can again; slows the clocks and pushes as a hidden page does.
    pub fn set_window_occluded(&self, occluded: bool) {
        self.window_occluded.store(occluded, Ordering::Release);
        self.apply_hidden();
    }

    /// Either flag hides; the last one off triggers one immediate catch-up flush.
    fn apply_hidden(&self) {
        let _order = lock(&self.hidden_change);
        let hidden = self.page_reported_hidden.load(Ordering::Acquire) || self.window_occluded.load(Ordering::Acquire);
        let was_hidden = self.page_hidden.swap(hidden, Ordering::AcqRel);
        self.flush_wake.set_hidden(hidden);
        if was_hidden && !hidden {
            self.flush_wake.request_catchup();
            self.flush_outbox_now();
            self.close_signal.shown();
        }
    }

    fn flush_outbox_now(&self) {
        let _ = lock(&self.outbox).send(OutboxCmd::FlushNow);
    }

    /// Marks external frame-model inputs (`remote`, `setup`, `companion`, `terminal`, `git`, etc.) dirty so the next shell tick rebuilds.
    pub fn shell_dirty(&self) {
        self.shell_epoch.fetch_add(1, Ordering::Release);
    }

    pub fn shell_epoch(&self) -> u64 {
        self.shell_epoch.load(Ordering::Acquire)
    }

    pub(crate) fn body_loads(&self) -> &Arc<crate::bodies::BodyLoads> {
        &self.body_loads
    }

    /// Sleeps up to `duration`, waking immediately on shutdown; returns `true` while the host is still open.
    pub fn wait_or_close(&self, duration: Duration) -> bool {
        !self.closing() && self.close_signal.wait(duration)
    }

    /// MC-328: as [`Host::wait_or_close`], also waking as soon as a hidden page or window shows again (the clocks slowed while
    /// hidden catch up at once).
    pub fn wait_or_shown(&self, duration: Duration) -> bool {
        !self.closing() && self.close_signal.wait_or_shown(duration)
    }

    /// C# `StateStore.ApproveLocal`: a folder the user picked, as a workspace a save may write (the one listed for it, if any).
    /// Whether a save may write `workspace` as it is (the store approved it).
    #[cfg(feature = "dev-harness")]
    pub fn approves(&self, workspace: &mighty_core::model::Workspace) -> bool {
        lock(&self.store).approves(workspace)
    }

    pub fn approve_local(&self, path: &std::path::Path) -> std::io::Result<mighty_core::model::Workspace> {
        lock(&self.store).approve_local(path)
    }

    /// C# `StateStore.ApproveRemote`: a workspace another computer shares, as one a save may write (W8-D, remote.rs); None when its
    /// names are not ones the store keeps.
    pub fn approve_remote(
        &self,
        connection_id: &str,
        workspace_id: &str,
        name: &str,
        path: &str,
        host_name: &str,
    ) -> Option<mighty_core::model::Workspace> {
        lock(&self.store).approve_remote(connection_id, workspace_id, name, path, host_name)
    }

    /// MC-33: a folder on an SSH machine, as a workspace a save may write (ssh.rs); `local` makes its empty stand-in folder.
    pub fn approve_ssh(
        &self,
        machine: &str,
        host_name: &str,
        dir: &str,
        local: impl FnOnce(&str) -> String,
    ) -> Option<mighty_core::model::Workspace> {
        lock(&self.store).approve_ssh(machine, host_name, dir, local)
    }

    /// Whether the app may write its profile: the write policy main.rs gave the store (startup.rs `write_policy`; W9: a release build by
    /// default, a development build only with `--allow-state-write`, never with `--read-only`).
    pub fn writes(&self) -> bool {
        lock(&self.store).writes()
    }

    /// Whether the app may change the machine or the user's settings outside the profile — sign in or out, update a CLI or a plugin,
    /// install, start an automatic update or auto-login, update itself, write HKCU (`Software\MightyCode`, the uninstall entry, the toast
    /// registration), `~/.claude/settings.json` or another tool's config: where the write policy writes ([`Host::writes`]; W6's default
    /// was `--allow-state-write` alone, W9's adds a release build's default and `--read-only`), never in a smoke.
    #[allow(dead_code, reason = "a seam W6-B, W6-C and W6-D (every machine-changing press, update and sign-in) calls")]
    pub fn may_change_machine(&self) -> bool {
        self.writes() && self.smoke.is_none()
    }

    /// W7 (plan D2, section 4): whether a git step that writes may touch the repository or worktree folder at `path` — branches,
    /// commits, merges, worktrees made and removed. With `--allow-state-write` outside a smoke (as [`Host::may_change_machine`]); in a
    /// smoke only under the smoke's own profile (its fixture repository and worktree root), never a user's repository or
    /// `%USERPROFILE%\.mightycode`. Compared as written: an absolute path with no `..` that starts with the profile's folder (W7-D may
    /// tighten it with mighty-delegation's canonical paths, W7-B).
    #[allow(dead_code, reason = "a seam W7-D (every git step of delegation.rs and the smoke) calls")]
    pub fn may_touch_repo(&self, path: &std::path::Path) -> bool {
        if self.may_change_machine() {
            return true;
        }
        self.smoke.is_some()
            && path.is_absolute()
            && !path.components().any(|part| matches!(part, std::path::Component::ParentDir))
            && path.starts_with(&self.data_dir)
    }

    /// W8 (plan §4, D3): whether the app may open a listener — the phone's direct path (43139) and remote sharing (43137), on
    /// Tailscale addresses only — and change the firewall rule on the user's click. With `--allow-state-write` outside a smoke (as
    /// [`Host::may_change_machine`]); a smoke binds loopback port 0 inside the process only, through the fake network.
    #[allow(dead_code, reason = "a seam W8-C (the direct listener, the firewall) and W8-D (remote sharing's Start) call")]
    pub fn may_listen(&self) -> bool {
        self.may_change_machine()
    }

    /// W8 (plan §4, D2, R1): whether the app may reach the phone relay — its control and data sockets, push — and write the pairing
    /// identity (the first identity, `Touch`, push registrations, rotation). With `--allow-state-write` outside a smoke (as
    /// [`Host::may_change_machine`]): the profile's host token would supersede the C# app's relay socket. A smoke uses the in-process
    /// fake relay on loopback only, never a real relay or push server.
    #[allow(dead_code, reason = "a seam W8-A (the relay link, push, identity writes) calls")]
    pub fn may_reach_relay(&self) -> bool {
        self.may_change_machine()
    }

    /// W7 (plan section 4): whether delegation acts — attaches its server to a run, makes a worktree on the second send, merges, undoes,
    /// discards, cleans up a closed child — rather than only showing the file's tree: with `--allow-state-write`, or in a smoke (on its
    /// fixture only, [`Host::may_touch_repo`]).
    #[allow(dead_code, reason = "a seam W7-C (the binding's delegation server) and W7-D (every live action) call")]
    pub fn delegation_live(&self) -> bool {
        self.writes() || self.smoke.is_some()
    }

    /// The run service takes the state from here on (runs.rs).
    pub fn attach(&self, runs: Arc<Runs>) {
        let service = runs.service.clone();
        let loader =
            crate::bodies::workspace_scheduler(self.body_loads.clone(), service.clone(), self.view.clone(), self.flush_wake.clone());
        let mut view = self.view();
        view.service = Some(service);
        view.body_wake = Some(loader);
        let _ = self.runs.set(runs);
    }

    /// The run engine, or the refusal a page method gives without it (only while the app starts).
    pub fn engine(&self) -> Result<Arc<Runs>, String> {
        self.runs.get().cloned().ok_or_else(|| "the run engine is not ready".to_string())
    }

    /// The run engine, when attached.
    pub fn runs(&self) -> Option<&Arc<Runs>> {
        self.runs.get()
    }

    /// C# `owner.closing`: quit began ([`Host::close`]).
    pub fn closing(&self) -> bool {
        self.closed.load(Ordering::SeqCst) || self.quitting.load(Ordering::SeqCst)
    }

    /// Quit began (main.rs, before the runs are disposed): [`Host::closing`] reads true from here on; [`Host::close`] still makes the
    /// last save.
    pub fn begin_closing(&self) {
        self.quitting.store(true, Ordering::SeqCst);
        self.flush_wake.close();
        self.close_signal.close();
    }

    /// Every pane view's composer and cards are looked at again on the next tick (a runtime read, a setting).
    /// The store, for the run service's reader of the panes' bodies the load left on disk (bodies.rs).
    pub fn store_handle(&self) -> Arc<Mutex<Store>> {
        self.store.clone()
    }

    pub fn panes_changed(&self) {
        for pane in self.view().panes.values_mut() {
            pane.dirty = true;
        }
    }

    /// One event of the run service (C# `RunEventReceived`, `ToolPermissionChanged`, the save queue).
    pub fn service_event(self: &Arc<Self>, event: ServiceEvent) {
        // What the phone's push hub follows (mobile.rs, W8-A), read before the event is consumed.
        let push = crate::mobile::push_note(&event);
        match event {
            ServiceEvent::Run { event, .. } => {
                let drain = {
                    let mut view = self.view();
                    view.sync();
                    // MC-301: the page's `applyEvent` only consumes `activity` and `status` events; log/graph_run/checkpoint
                    // travel in the coalesced delta, so skip redundant per-event pushes on the streaming hot path.
                    if let Some(key) = event_push_key(event.kind.as_str(), &event.session_id, event.status.as_deref()) {
                        self.push_keyed(&view, "event", key, format!("{{\"kind\":\"event\",\"event\":{}}}", event.to_json()));
                    }
                    // The window drops the pane's waiting requests once its run ended (MainWindow.cs:88 ClearToolPermissions).
                    if event.kind == "status"
                        && matches!(event.status.as_deref(), Some("stopped" | "completed" | "error"))
                        && let Some(runs) = self.runs.get()
                    {
                        runs.service.clear_permissions(&event.session_id);
                    }
                    // A run ended: the review queue reads its worktrees and requests again once things settle (review.rs).
                    if event.kind == "status" && matches!(event.status.as_deref(), Some("stopped" | "completed" | "error")) {
                        crate::review::changed(self);
                    }
                    crate::composer::run_event(&mut view, &event)
                };
                self.schedule();
                if drain {
                    crate::composer::drain_queue(self.clone(), event.session_id.clone());
                }
            }
            // A request the pane's style allows by itself is answered here and never reaches the pane (styles.rs, W9-D).
            ServiceEvent::ToolPermission(request) => {
                if crate::styles::tool_permission(self, &request) {
                    let mut view = self.view();
                    self.push(&view, "permission", format!("{{\"kind\":\"permission\",\"request\":{}}}", request.to_json()));
                    if let Some(pane) = view.panes.get_mut(&request.run_id) {
                        pane.dirty = true;
                    }
                    view.mighty.dirty(&request.run_id);
                    if !view.ready {
                        crate::attention::sync_snapshot(self, &view.snapshot, view.shows_dashboard);
                    }
                    self.shell_dirty();
                }
            }
            // The service's own state: the page's copy may not have taken the event this save is for yet (a run's end is saved
            // before its status event comes through).
            ServiceEvent::SaveNow => self.saver.queue(self.current()),
            ServiceEvent::SaveSoon => self.saver.schedule(),
            ServiceEvent::OlderLog { pane, before, entry } => {
                if self.writes() {
                    crate::log_window::archive::append(self, pane, before, *entry);
                }
            }
            ServiceEvent::Changed => {
                let mut view = self.view();
                view.sync();
                if !view.ready {
                    crate::attention::sync_snapshot(self, &view.snapshot, view.shows_dashboard);
                }
                drop(view);
                self.schedule();
            }
            // A request starting needs nothing more here.
            ServiceEvent::RequestStarting(_) => {}
            // The resume list never hides a session the app's own pane started or resumed (history.rs).
            ServiceEvent::RememberSession(id) => crate::history::remember_session(self, &id),
            // A pane's Antigravity card came, went, or its answer moved: the card over its composer follows (MainWindow.cs:93).
            ServiceEvent::AntigravityCard(id) => {
                if let Some(pane) = self.view().panes.get_mut(&id) {
                    pane.dirty = true;
                }
            }
        }
        // Something a phone may show moved (phone.rs, W8-B: the router's `Changed`; mobile.rs, W8-A: the push hub), outside the view's lock.
        crate::mobile::noted(self, push);
        crate::phone::changed(self);
    }

    /// Posts a message whatever the page's state (a call's result).
    fn post(&self, kind: &str, json: String) {
        self.post_outgoing(Outgoing::json(kind, None, json));
    }

    fn post_outgoing(&self, message: Outgoing) {
        let _ = lock(&self.outbox).send(OutboxCmd::Message(message));
    }

    /// Posts a push, or drops it when the page has not called `ready` since it loaded.
    pub fn push(&self, view: &View, kind: &str, json: String) {
        if !view.ready {
            return;
        }
        if let Some(smoke) = &self.smoke {
            smoke.pushed(kind);
        }
        self.post_outgoing(Outgoing::json(kind, None, json));
    }

    /// Posts a keyed push so same-(kind, key) pushes within one ~16 ms frame coalesce (latest wins).
    pub fn push_keyed(&self, view: &View, kind: &str, key: String, json: String) {
        if !view.ready {
            return;
        }
        if let Some(smoke) = &self.smoke {
            smoke.pushed(kind);
        }
        self.post_outgoing(Outgoing::json(kind, Some(key), json));
    }

    /// Posts a terminal output chunk; consecutive chunks for the same pane within one ~16 ms frame concatenate
    /// and serialize once off the main thread.
    pub fn push_terminal_output(&self, view: &View, pane_id: String, data: String) {
        if !view.ready {
            return;
        }
        if let Some(smoke) = &self.smoke {
            smoke.pushed("terminal");
        }
        self.post_outgoing(Outgoing::terminal_output(pane_id, data));
    }

    /// The page is loading (again): it gets nothing until it calls `ready`.
    pub fn page_started(&self) {
        let mut view = self.view();
        view.ready = false;
        self.ready_atomic.store(false, Ordering::Release);
        self.page_reported_hidden.store(false, Ordering::Release);
        let occluded = self.window_occluded.load(Ordering::Acquire);
        self.page_hidden.store(occluded, Ordering::Release);
        self.flush_wake.set_hidden(occluded);
        view.bridge.reset();
        self.sent_revision_atomic.store(NO_REVISION, Ordering::Release);
        view.sent_shell = None;
        view.last_shell_key = None;
        view.passing_words = PassingWords::default();
        // The page asks for its panes' composer, cards and Mighty views again as it mounts them.
        view.mighty = MightyPushes::default();
        for pane in view.panes.values_mut() {
            pane.forget_sent();
        }
    }

    /// `ready`: pushes the whole snapshot (before the call's result) and turns pushes on.
    pub fn ready(&self) {
        let mut view = self.view();
        view.ready = true;
        self.ready_atomic.store(true, Ordering::Release);
        let revision = view.revision;
        let on_screen = visible_panes(&mut view).unwrap_or_default();
        view.bridge.set_on_screen(on_screen);
        let View { snapshot, bridge, .. } = &mut *view;
        let text = bridge.snapshot(snapshot, revision);
        self.sent_revision_atomic.store(revision, Ordering::Release);
        self.push(&view, "snapshot", text);
    }

    /// MC-301: pushes a fresh full snapshot when the page detects a delta revision or target-id mismatch.
    pub fn resync(&self) {
        let mut view = self.view();
        if !view.ready {
            return;
        }
        let revision = view.revision;
        let on_screen = visible_panes(&mut view).unwrap_or_default();
        view.bridge.set_on_screen(on_screen);
        let View { snapshot, bridge, .. } = &mut *view;
        let text = bridge.resync_snapshot(snapshot, revision);
        self.sent_revision_atomic.store(revision, Ordering::Release);
        self.push(&view, "snapshot", text);
    }

    /// MC-329 `extendLogWindow`: `count` more older entries in the pane's log window on the page, sent by the next flush.
    pub fn extend_log_window(&self, id: &str, count: usize) {
        let mut view = self.view();
        let Some(log_len) = view.snapshot.session(id).map(|pane| pane.logs().len()) else { return };
        view.bridge.extend_window(id, log_len, count);
    }

    pub fn shell_model(&self, view: &mut View) -> ShellModel {
        let app_update = crate::app_update::frame(self);
        self.shell_model_with(view, chrono::Utc::now(), app_update.as_ref())
    }

    fn shell_model_with(&self, view: &mut View, now: chrono::DateTime<chrono::Utc>, app_update: Option<&AppUpdateFrame>) -> ShellModel {
        // MC-612: every pane's clock moves at the same moment, whatever part of a second its run started at.
        let now = chrono::DateTime::from_timestamp(now.timestamp(), 0).unwrap_or(now);
        // Opening a pane clears its notification dot, but the decision stays pending.
        let folders = crate::repo_trust::waiting_panes(self);
        let mut first_request = HashMap::new();
        let attention: HashMap<String, Attention> = view
            .snapshot
            .sessions()
            .iter()
            .filter(|pane| pane.kind() == "claude")
            .filter_map(|pane| {
                // Folder trust gates launch. Count it for the waiting tone, without exposing a reviewable request.
                if folders.contains(pane.id()) {
                    return Some((pane.id().to_owned(), Attention { questions: 0, permissions: 1 }));
                }
                // The Antigravity decision has its own board. Like a regular card, it stays pending after the dot is read.
                let antigravity = self.runs().and_then(|runs| runs.service.antigravity_card(pane.id()));
                let requests = crate::panes::requests(self, pane.id());
                if requests.is_empty() && antigravity.is_none() {
                    return None;
                }
                // Use the composer's order, including styled questions. The ID pins a review to this card even
                // when the pane is inactive and does not receive the detailed cards push.
                let pending = mighty_composer::cards::card_requests(&requests, crate::styles::card_flags(pane).0);
                let first = pending.first().map(|p| &p.id).or_else(|| antigravity.as_ref().map(|card| &card.id))?;
                first_request.insert(pane.id().to_owned(), first.clone());
                let questions = pending.iter().filter(|req| req.can_answer_questions).count();
                let permissions = pending.len() - questions + usize::from(antigravity.is_some());
                Some((pane.id().to_owned(), Attention { questions, permissions }))
            })
            .collect();
        let empty_git: HashMap<String, WorkspaceGitInfo> = HashMap::new();
        // The remote workspaces' connections (remote.rs, W8-D) and the companion's controls (companion.rs, W8-E), read with the state locked.
        let remote: HashMap<String, RemoteConnection> = crate::remote::connections(self);
        let View { snapshot, layout_defaults, shows_dashboard, dialog_open, error, git, .. } = view;
        let companion = crate::companion::frame_model(self, snapshot);
        let active_git =
            active_git_key(snapshot).and_then(|key| git.as_ref().filter(|(k, _)| *k == key).and_then(|(_, info)| info.as_ref()));
        // The setup's badge and banner (setup.rs, W6-B), read with the state locked.
        let setup = crate::setup::shell_flags(self, snapshot);
        // The account usage's chips, popover and dashboard bars (usage.rs, W6-C), read with the state locked.
        let usage = crate::usage::shell(self, snapshot);
        // The delegated children under their parents (delegation.rs, W7-D), read with the state locked.
        let children = crate::delegation::sidebar_rows(self, snapshot);
        let context = ShellContext {
            locale: self.locale,
            version: &self.version,
            now,
            error: error.clone(),
            resource: crate::disk_cleanup::banner(self),
            resource_action: crate::disk_cleanup::banner_action(self),
            dialog_open: *dialog_open,
            shows_dashboard: *shows_dashboard,
            attention: &attention,
            git: active_git,
            dashboard_git: &empty_git,
            children: &children,
            // No runtime check yet (shell::Pending::Runtime): the machine at rest.
            runtime: Runtime::Known,
            setup_badge: setup.badge,
            setup_needed: setup.needed,
            remote: &remote,
            usage: usage.as_ref(),
            companion: companion.as_ref(),
            app_update,
        };
        let mut model = shell_model(snapshot, &context, layout_defaults);
        if !first_request.is_empty() || !folders.is_empty() {
            for pane in &mut model.panes {
                pane.pending_request_id = first_request.remove(&pane.id);
                if folders.contains(&pane.id) {
                    pane.pending_repo_config = true;
                    pane.pending_permissions = 0;
                    pane.wait = Some(self.locale.get("repoConfig.title"));
                    pane.dash_wait.clone_from(&pane.wait);
                }
            }
        }
        // The remote mirror's servers, strips and status words (mirror.rs, W9-J), read with the state locked.
        crate::mirror::frame(self, snapshot, &mut model);
        // MC-33: the SSH machines' headers and their workspaces' rows (ssh.rs).
        crate::ssh::frame(self, snapshot, &mut model);
        crate::ssh::forward::decorate(self, snapshot, &mut model);
        // The agent panes with a terminal (terminal.rs): the header's button that reopens its pane.
        crate::terminal::mark_agent_terminals(self, &mut model);
        // MC-585: what each pane under way does now, and the panes whose run ended today (running_now.rs).
        crate::running_now::decorate(
            snapshot,
            mighty_core::time::DateTimeOffset::from_utc_ticks(mighty_core::time::ticks_of(now)),
            &self.locale,
            &mut model,
        );
        // MC-26: the panes waiting for the user, their ports and pull requests (attention.rs).
        crate::attention::decorate(self, snapshot, *shows_dashboard, &mut model);
        // MC-29: the compare runs' cards under the panes that started them (compare.rs).
        crate::compare::decorate(snapshot, &mut model);
        // MC-64: each bot's schedules and triggers and its next run (automation).
        for bot in &mut model.bots {
            let jobs = crate::automation::jobs_of_bot(&bot.handle);
            bot.jobs = jobs.len();
            let next = crate::automation::next_fire_job_of_bot(&bot.handle);
            bot.next_run = next.as_ref().map(|(at, _)| at.to_rfc3339());
            bot.next_when = next.as_ref().and_then(|(_, name)| {
                jobs.iter().find(|j| j.name() == name).and_then(|j| match &j.item {
                    crate::automation::Item::Schedule(s) => Some(s.when().to_string()).filter(|w| !w.is_empty()),
                    crate::automation::Item::Trigger(_) => None,
                })
            });
            bot.next_job = next.map(|(_, name)| name);
            // MC-108: what an independent bot watches through its jobs.
            if bot.workspace_id.is_none() {
                crate::automation::note_watches(snapshot, bot, &jobs);
            }
        }
        // MC-73: each bot's last report and how many wait unread (bot_report.rs).
        crate::bot_report::decorate(self, &mut model);
        crate::notices::decorate(self, &mut model);
        crate::event_inbox::decorate(&mut model);
        model
    }

    /// The frame model, pushed when its JSON changed (`PushWebShellModel`).
    fn push_shell(&self, view: &mut View) {
        let app_update = crate::app_update::frame(self);
        self.push_shell_with(view, app_update, false);
    }

    /// Periodic clock path of [`push_shell`]: skips rebuilding and serializing `ShellModel` JSON when neither state revision,
    /// external shell epoch, view UI fields, app-update frame nor wall-clock time bucket changed.
    fn push_shell_on_clock(&self, view: &mut View, app_update: Option<AppUpdateFrame>) {
        self.push_shell_with(view, app_update, true);
    }

    fn push_shell_with(&self, view: &mut View, app_update: Option<AppUpdateFrame>, skip_if_unchanged: bool) {
        self.push_shell_at(view, app_update, skip_if_unchanged, chrono::Utc::now());
    }

    fn push_shell_at(
        &self,
        view: &mut View,
        app_update: Option<AppUpdateFrame>,
        skip_if_unchanged: bool,
        now: chrono::DateTime<chrono::Utc>,
    ) {
        if !view.ready {
            view.sent_shell = None;
            view.last_shell_key = None;
            view.passing_words = PassingWords::default();
            return;
        }
        let epoch = self.shell_epoch();
        let time_bucket = shell_time_bucket(&view.snapshot, now);
        if skip_if_unchanged
            && view.sent_shell.is_some()
            && !view.passing_words.due(now.timestamp())
            && view.last_shell_key.as_ref().is_some_and(|key| {
                key.matches(view.revision, epoch, time_bucket, view.shows_dashboard, view.dialog_open, &view.error, &view.git, &app_update)
            })
        {
            return;
        }
        let mut model = self.shell_model_with(view, now, app_update.as_ref());
        view.passing_words.hold(&mut model, now.timestamp());
        let text = serde_json::to_string(&model).unwrap_or_default();
        view.last_shell_key = Some(ShellKey {
            revision: view.revision,
            shell_epoch: epoch,
            time_bucket,
            shows_dashboard: view.shows_dashboard,
            dialog_open: view.dialog_open,
            error: view.error.clone(),
            git: view.git.clone(),
            app_update,
        });
        if view.sent_shell.as_deref() == Some(text.as_str()) {
            return;
        }
        view.sent_shell = Some(text.clone());
        self.push(view, "shell", format!("{{\"kind\":\"shell\",\"shell\":{text}}}"));
    }

    /// Sends what changed now (every pane, including any deferred hidden panes): the delta (`Flush`),
    /// then the frame model when it changed, then the native views an input changed.
    pub fn flush(&self) {
        self.flush_inner(true);
    }

    /// Paced flush used by the `"host-flush"` worker: defers list-only streaming deltas on hidden panes
    /// until they become visible or `HIDDEN_PANE_SYNC_INTERVAL` elapses, and skips rebuilding `ShellModel`
    /// on pure running-pane log streaming ticks whose card summary cannot have changed.
    fn flush_paced(&self) {
        self.flush_inner(false);
    }

    fn flush_inner(&self, force_all_panes: bool) {
        {
            let mut view = self.view();
            if !view.ready {
                return;
            }
            let sync_hidden = force_all_panes || view.last_hidden_pane_sync.elapsed() >= HIDDEN_PANE_SYNC_INTERVAL;
            // MC-329: the panes on screen also size each pane's log window on the page.
            let on_screen = visible_panes(&mut view);
            view.bridge.set_on_screen(on_screen.clone().unwrap_or_default());
            let visible = if sync_hidden { None } else { on_screen };
            let revision = view.revision;
            let report = {
                let View { snapshot, bridge, .. } = &mut *view;
                bridge.flush_with_visibility(snapshot, revision, visible.as_ref())
            };
            if sync_hidden || !report.deferred_hidden {
                view.last_hidden_pane_sync = Instant::now();
            }
            self.sent_revision_atomic.store(view.bridge.sent_revision().unwrap_or(NO_REVISION), Ordering::Release);
            if let Some(delta) = report.delta {
                self.push(&view, "delta", delta);
            }
            // Skip rebuilding & serializing ShellModel when only running-pane streaming logs changed and no shell input moved.
            let skip_shell = report.only_running_list_changes && !view.shows_dashboard && {
                let now = chrono::Utc::now();
                let epoch = self.shell_epoch();
                let time_bucket = shell_time_bucket(&view.snapshot, now);
                let app_update = crate::app_update::frame(self);
                view.sent_shell.is_some()
                    && view.last_shell_key.as_ref().is_some_and(|key| {
                        key.shell_epoch == epoch
                            && key.time_bucket == time_bucket
                            && !key.shows_dashboard
                            && key.dialog_open == view.dialog_open
                            && key.error == view.error
                            && key.git == view.git
                            && key.app_update == app_update
                    })
            };
            if !skip_shell {
                self.push_shell(&mut view);
            }
        }
        crate::native::flush(self);
    }

    /// `Schedule`: a flush about one frame from now, coalesced onto the single reusable flush worker.
    pub fn schedule(self: &Arc<Self>) {
        self.flush_wake.request();
    }

    /// One pass of a clock: a panic in it is logged and the clock goes on.
    fn pass(&self, clock: &str, work: impl FnOnce()) {
        guarded_pass(&self.log, &self.panics, clock, work);
    }

    /// The bridge's 100 ms poll (a change made outside a call), the frame's 250 ms clock and the active workspace's git.
    pub fn start_clocks(self: &Arc<Self>) {
        let host = self.clone();
        std::thread::Builder::new()
            .name("bridge-poll".into())
            .spawn(move || {
                let mut ticks = 0u64;
                let mut last_git_rev: Option<u64> = None;
                // MC-328: while the page is hidden or the window cannot be seen, one pass a second (ten ticks' worth, kept on a
                // multiple of ten so the 500 ms and 10 s steps still come).
                let mut hidden = false;
                while host.wait_or_shown(Duration::from_millis(if hidden { 1000 } else { 100 })) {
                    ticks = if hidden { (ticks / 10 + 1) * 10 } else { ticks + 1 };
                    hidden = host.is_page_hidden();
                    host.pass("bridge-poll", || {
                        let rev = host.revision();
                        if host.is_ready()
                            && (host.sent_revision_atomic.load(Ordering::Acquire) != rev
                                || (ticks.is_multiple_of(10) && host.view().bridge.has_deferred_hidden()))
                        {
                            host.schedule();
                        }
                        if ticks.is_multiple_of(5) {
                            // The forced read (git processes) every 10 s, every minute while hidden.
                            let force = ticks.is_multiple_of(if hidden { 600 } else { 100 });
                            if force || last_git_rev != Some(rev) {
                                last_git_rev = Some(rev);
                                host.refresh_git(force);
                            }
                        }
                    });
                    // MC-564: the account usage read again when its time has come, looked at every 10 s.
                    if ticks.is_multiple_of(100) {
                        host.pass("usage", || crate::usage::tick(&host));
                    }
                    // An agent pane that left the state loses its Agent IO binding (C# `ReconcileAgentIO`; agent_io.rs, W7-C).
                    host.pass("agent-io", || crate::agent_io::reconcile(&host));
                }
            })
            .expect("the bridge poll");
        let host = self.clone();
        std::thread::Builder::new()
            .name("pane-clock".into())
            .spawn(move || {
                // The composer and cards pushes (30 ms coalesce, C# FlushWebComposers / FlushWebCards) and the Mighty views' (120 ms).
                // MC-301: while the page is hidden (`document.hidden`), slow both to ~1 s. MC-328: and the window that cannot be
                // seen; the clock then sleeps the whole second (not 33 wakeups to skip) and wakes at once when it shows again.
                let mut ticks = 0u64;
                let mut hidden = false;
                while host.wait_or_shown(Duration::from_millis(if hidden { 1000 } else { 30 })) {
                    ticks += 1;
                    let was_hidden = hidden;
                    hidden = host.is_page_hidden();
                    if was_hidden || !hidden {
                        host.pass("pane-clock", || crate::panes::flush(&host));
                    }
                    if was_hidden || (!hidden && ticks.is_multiple_of(4)) {
                        host.pass("mighty-clock", || crate::mighty::flush(&host));
                    }
                }
            })
            .expect("the pane clock");
        let host = self.clone();
        std::thread::Builder::new()
            .name("shell-clock".into())
            .spawn(move || {
                // MC-301: while the page is hidden, slow the 250 ms shell/native clock to 1 s (MC-328: sleeping the whole second,
                // waking at once when the page or window shows again).
                while host.wait_or_shown(Duration::from_millis(if host.is_page_hidden() { 1000 } else { 250 })) {
                    host.pass("shell-clock", || {
                        if host.is_ready() {
                            let app_update = crate::app_update::frame(&host);
                            host.push_shell_on_clock(&mut host.view(), app_update);
                        }
                        // C# `webShellClock.Tick += PushWebNatives`: the native views and the text setting, each when it changed.
                        crate::native::tick(&host);
                    });
                }
            })
            .expect("the shell clock");
    }

    /// C# `RefreshGitInfo`: the active local workspace's git read once for its folder (again when `force`); a remote workspace's
    /// is its host's and is never read here.
    pub(crate) fn refresh_git(self: &Arc<Self>, force: bool) {
        let (key, folder) = {
            let mut view = self.view();
            let Some(key) = active_git_key(&view.snapshot) else {
                if view.git.take().is_some() {
                    self.shell_dirty();
                }
                return;
            };
            if view.git.as_ref().is_some_and(|(k, _)| *k == key) && !force {
                return;
            }
            let folder = key.split_once('|').map(|(_, path)| path.to_string()).unwrap_or_default();
            if view.git.as_ref().is_none_or(|(k, _)| *k != key) {
                view.git = Some((key.clone(), None));
                self.shell_dirty();
            }
            (key, folder)
        };
        let host = self.clone();
        tauri::async_runtime::spawn(async move {
            let info = read_git(host.processes.as_ref(), &folder).await;
            let repository = info.is_none() && in_repository(&folder);
            let mut view = host.view();
            if active_git_key(&view.snapshot).as_deref() == Some(key.as_str()) {
                // MC-601: a status that failed or took too long says nothing new; the header keeps what it shows.
                if repository && view.git.as_ref().is_some_and(|(k, held)| *k == key && held.is_some()) {
                    return;
                }
                let next = Some((key, info));
                if view.git != next {
                    view.git = next;
                    host.shell_dirty();
                }
            }
        });
    }

    /// Waits until every save queued so far is written, so none lands in the middle of a test.
    #[cfg(test)]
    pub fn saved(&self) {
        self.saver.flush();
    }

    /// The last save, then the saver's end (C# `DesktopService.DisposeAsync`). Writes only when the store may.
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.flush_wake.close();
        self.close_signal.close();
        // Every run stopped first (its children with it), as DisposeAsync stops them before its last save.
        if let Some(runs) = self.runs.get() {
            tauri::async_runtime::block_on(runs.service.dispose());
        }
        // The service's state after every run ended, not the page's copy, which the runs' last events may not have reached.
        self.saver.close(self.current());
    }

    /// The state as it is now, for a save ([`View::current`]).
    pub fn current(&self) -> AppSnapshot {
        self.view().current()
    }

    fn unimplemented(&self, method: &str) {
        if lock(&self.unimplemented).insert(method.to_string()) {
            self.log.line(&format!("unimplemented: {method}"));
        }
    }

    pub fn unimplemented_methods(&self) -> Vec<String> {
        lock(&self.unimplemented).iter().cloned().collect()
    }

    /// Adds this run's unimplemented methods to `tauri-logs/unimplemented.json` (the porting checklist, kept across runs).
    pub fn write_unimplemented(&self) {
        let path = self.log.dir().join("unimplemented.json");
        let mut all: BTreeSet<String> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|v| v.get("methods").and_then(Value::as_array).cloned())
            .map(|list| list.iter().filter_map(|m| m.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        all.extend(self.unimplemented_methods());
        let body = json!({
            "about": "Page methods the Rust host answered with \"unimplemented\", every run together: the porting checklist.",
            "updatedAt": chrono::Utc::now().to_rfc3339(),
            "implemented": self.registry.names(),
            "methods": all,
        });
        let _ = std::fs::create_dir_all(self.log.dir());
        if let Err(error) = std::fs::write(&path, serde_json::to_vec_pretty(&body).unwrap_or_default()) {
            self.log.line(&format!("cannot write {}: {error}", path.display()));
        }
    }

    /// One page → host message (C#'s `async void Receive`, see the module comment): `first` is told once the handler first returned
    /// (it ran up to its first wait, or to its end), and the dispatcher starts the next call only then. A handler's panic answers
    /// `ok:false` with what it said, and is logged with the method's name.
    pub async fn dispatch(self: Arc<Self>, message: Value, first: tokio::sync::oneshot::Sender<()>) {
        if message.get("kind").and_then(Value::as_str) != Some("call") {
            return;
        }
        let (Some(id), Some(method)) =
            (message.get("id").filter(|id| id.is_number()).cloned(), message.get("method").and_then(Value::as_str))
        else {
            self.log.line("a call without an id or a method was ignored");
            return;
        };
        let args = message.get("args").cloned().unwrap_or(Value::Null);
        if let Some(smoke) = &self.smoke {
            smoke.called(method);
        }
        let reply = match self.registry.handlers.get(method) {
            Some(handler) => match Call::new(handler(self.clone(), args), first).await {
                Ok(reply) => reply,
                Err(panic) => {
                    self.log.line(&format!("{method} panicked: {panic}"));
                    Err(panic)
                }
            },
            None => {
                self.unimplemented(method);
                Err(format!("unimplemented: {method}"))
            }
        };
        let mut result = Map::new();
        result.insert("kind".into(), json!("result"));
        result.insert("id".into(), id);
        match reply {
            Ok(value) => {
                result.insert("ok".into(), json!(true));
                if !value.is_null() {
                    result.insert("value".into(), value);
                }
            }
            Err(error) => {
                result.insert("ok".into(), json!(false));
                result.insert("error".into(), json!(error));
            }
        }
        self.post("result", Value::Object(result).to_string());
        // A call usually changes the state: the page sees it within a frame instead of at the next poll.
        self.schedule();
        if let Some(smoke) = &self.smoke {
            smoke.check(&self);
        }
    }
}

/// MC-301: pane ids currently visible on screen (active workspace's visible layout slots, active pane, and shown Mighty views).
/// Returns `None` when there is no active workspace so callers fall back to flushing all panes.
pub fn visible_panes(view: &mut View) -> Option<HashSet<String>> {
    let ws_id = view.snapshot.active_workspace_id.clone()?;
    let mut visible = HashSet::new();
    if let Some(active) = view.snapshot.active_session_id.as_deref()
        && view.snapshot.session(active).is_some_and(|s| s.workspace_id() == ws_id)
    {
        visible.insert(active.to_string());
    }
    for id in view.mighty.shown() {
        visible.insert(id.to_string());
    }
    if let Some(tree) = mighty_core::shell::effective_layout(&view.snapshot, &ws_id, &mut view.layout_defaults) {
        let mode = mighty_core::shell::layout_mode(&view.snapshot, &ws_id);
        let groups = mighty_core::layout::groups(&tree);
        if mode == "focus" {
            let active = view.snapshot.active_session_id.as_deref().unwrap_or("");
            if let Some(group) = groups.iter().find(|g| g.session_ids().any(|s| s == active)).or(groups.first()) {
                if let Some(sel) = group.selected_session_id.as_deref().filter(|id| group.session_ids().any(|s| s == *id)) {
                    visible.insert(sel.to_string());
                } else if let Some(first) = group.session_ids().next() {
                    visible.insert(first.to_string());
                }
            }
        } else {
            for group in groups {
                if let Some(sel) = group.selected_session_id.as_deref().filter(|id| group.session_ids().any(|s| s == *id)) {
                    visible.insert(sel.to_string());
                } else if let Some(first) = group.session_ids().next() {
                    visible.insert(first.to_string());
                }
            }
        }
    }
    Some(visible)
}

/// The active workspace's git key (`id|folder`), for a local one.
fn active_git_key(state: &AppSnapshot) -> Option<String> {
    let workspace = state.active_workspace_id.as_deref().and_then(|id| state.workspace(id))?;
    (workspace.remote.is_none() && !workspace.path().is_empty()).then(|| format!("{}|{}", workspace.id(), workspace.path()))
}

/// Whether `folder` is in a git repository still (its `.git` a folder, or a worktree's file).
fn in_repository(folder: &str) -> bool {
    std::path::Path::new(folder).ancestors().any(|at| at.join(".git").exists())
}

/// C# `WorkspaceGitInfo.ReadAsync` (WorkspaceGitInfo.cs:32-73): `git status --porcelain=v2 --branch` in the folder through the
/// platform's `ProcessHost`, locks, hooks and fsmonitor off, every `GIT_*` variable of the app taken out of git's environment and
/// three set (`Command`), stdin closed, at most 2 s and the first 256 KB of its output; None when git is not on PATH, the folder is
/// gone, git cannot start (the Mac's `ProcessHost` is still `Unsupported`), runs too long or fails.
pub async fn read_git(processes: &dyn ProcessHost, folder: &str) -> Option<WorkspaceGitInfo> {
    use tokio::io::AsyncReadExt;
    if !normalize::fully_qualified(folder) || !std::path::Path::new(folder).is_dir() {
        return None;
    }
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let path = std::env::var_os("PATH")?;
    let binary = std::env::split_paths(&path).map(|p| p.join(name)).find(|p| p.is_file())?;
    let hooks = if cfg!(windows) { "core.hooksPath=NUL" } else { "core.hooksPath=/dev/null" };
    let mut arguments: Vec<String> =
        ["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", hooks, "-c", "core.untrackedCache=false", "-c", "gc.auto=0"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    // No program the repository's config names (signature checks, a partial clone's fetch), as the work map's git (W4 review C1).
    arguments.extend(mighty_workmap::git::no_programs(&binary));
    arguments.extend(["-C", folder, "status", "--porcelain=v2", "--branch", "--untracked-files=normal"].iter().map(|s| s.to_string()));
    let mut request = SpawnRequest::new(binary, arguments, folder);
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy().into_owned();
        if key.to_ascii_uppercase().starts_with("GIT_") {
            request = request.without(key);
        }
    }
    let request = request.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C").env("GIT_NO_LAZY_FETCH", "1");
    let mut child = processes.spawn(request).await.ok()?;
    drop(child.stdin.take());
    let control = child.control();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    // ReadBounded: the first 256 KB kept, the rest drained so git never blocks on a full pipe.
    async fn bounded(reader: Option<mighty_platform::process::ChildReader>, keep: usize) -> Vec<u8> {
        let mut kept = Vec::new();
        let Some(mut reader) = reader else { return kept };
        let mut buffer = [0u8; 4096];
        while let Ok(read) = reader.read(&mut buffer).await {
            if read == 0 {
                break;
            }
            let room = keep.saturating_sub(kept.len());
            kept.extend_from_slice(&buffer[..read.min(room)]);
        }
        kept
    }
    let waiting = control.clone();
    // Both pipes are read while git runs, as C# starts its readers before it waits.
    let outcome = tokio::time::timeout(Duration::from_secs(2), async move {
        let (exit, output, _) = tokio::join!(waiting.wait(), bounded(stdout, 262_144), bounded(stderr, 0));
        (exit, output)
    })
    .await;
    // `finally { process.Kill(); }`, then `await using` disposes it.
    control.kill();
    let _ = control.close().await;
    let (exit, output) = outcome.ok()?;
    if exit.ok()? != 0 {
        return None;
    }
    WorkspaceGitInfo::parse(&String::from_utf8_lossy(&output))
}

/// `File.Replace(source, destination, backup, ignoreMetadataErrors: true)` on Windows: `ReplaceFileW` with
/// `REPLACEFILE_IGNORE_MERGE_ERRORS`, the file it replaces kept as `backup` in one call.
#[cfg(windows)]
pub fn replace_file(source: &std::path::Path, destination: &std::path::Path, backup: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }
    const REPLACEFILE_IGNORE_MERGE_ERRORS: u32 = 0x2;
    let wide = |path: &std::path::Path| path.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (replaced, replacement, kept) = (wide(destination), wide(source), wide(backup));
    // SAFETY: three NUL-terminated paths that live across the call; the two reserved pointers are null as documented.
    let done = unsafe {
        ReplaceFileW(
            replaced.as_ptr(),
            replacement.as_ptr(),
            kept.as_ptr(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if done != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// What a failed `ReplaceFileW` without a backup left (S-L4).
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceFailure {
    /// 1176 `ERROR_UNABLE_TO_MOVE_REPLACEMENT`: the replaced file is gone and the temporary still has its own name — it is moved into place.
    MoveIn,
    /// 1177 `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`: both are still there under other names — the temporary is kept.
    Keep,
    /// Anything else left the replaced file as it was.
    Other,
}

#[cfg(windows)]
impl ReplaceFailure {
    pub fn of(code: Option<i32>) -> ReplaceFailure {
        match code {
            Some(1176) => ReplaceFailure::MoveIn,
            Some(1177) => ReplaceFailure::Keep,
            _ => ReplaceFailure::Other,
        }
    }
}

/// `File.Replace(source, destination, null, ignoreMetadataErrors: true)` on Windows: `ReplaceFileW` without a backup, the replaced
/// file's ACL, attributes and creation time kept (agy's settings, C# `AntigravityRuleLeases.Save`). A failure that left `source` as the
/// only copy never loses it ([`ReplaceFailure`]): moved into place (`MoveFileExW`, std's rename) after 1176, kept after 1177 or a failed
/// move, the error then marked [`mighty_run::antigravity::leases::KeptTemporary`].
#[cfg(windows)]
pub fn replace_file_keeping(source: &std::path::Path, destination: &std::path::Path) -> std::io::Result<()> {
    use mighty_run::antigravity::leases::KeptTemporary;
    let Err(error) = replace_file_once(source, destination) else { return Ok(()) };
    match ReplaceFailure::of(error.raw_os_error()) {
        ReplaceFailure::MoveIn => std::fs::rename(source, destination).map_err(KeptTemporary::error),
        ReplaceFailure::Keep => Err(KeptTemporary::error(error)),
        ReplaceFailure::Other => Err(error),
    }
}

/// One `ReplaceFileW` call without a backup.
#[cfg(windows)]
fn replace_file_once(source: &std::path::Path, destination: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }
    const REPLACEFILE_IGNORE_MERGE_ERRORS: u32 = 0x2;
    let wide = |path: &std::path::Path| path.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (replaced, replacement) = (wide(destination), wide(source));
    // SAFETY: two NUL-terminated paths that live across the call; no backup, and the two reserved pointers are null as documented.
    let done = unsafe {
        ReplaceFileW(
            replaced.as_ptr(),
            replacement.as_ptr(),
            std::ptr::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if done != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failing_handler() -> Reply {
        panic!("a handler failed")
    }

    /// S-L4: `ReplaceFileW` failing with 1176 took agy's settings away and left the temporary under its own name (moved in), with 1177 left
    /// both (kept); any other failure left the settings, so the temporary may go.
    #[cfg(windows)]
    #[test]
    fn a_failed_swap_never_loses_the_only_copy() {
        assert_eq!(ReplaceFailure::of(Some(1176)), ReplaceFailure::MoveIn);
        assert_eq!(ReplaceFailure::of(Some(1177)), ReplaceFailure::Keep);
        assert_eq!(ReplaceFailure::of(Some(5)), ReplaceFailure::Other, "access denied left the settings as they were");
        assert_eq!(ReplaceFailure::of(Some(1175)), ReplaceFailure::Other, "the replaced file could not be removed: both kept their names");
        assert_eq!(ReplaceFailure::of(None), ReplaceFailure::Other);
    }

    /// Runs `calls` as the dispatcher does: each its own task, the next started once the one before first returned.
    async fn dispatch_all(calls: Vec<Pending>) -> Vec<tokio::task::JoinHandle<Result<Reply, String>>> {
        let mut running = Vec::new();
        for call in calls {
            let (first, returned) = tokio::sync::oneshot::channel();
            running.push(tokio::spawn(Call::new(call, first)));
            let _ = returned.await;
        }
        running
    }

    /// C#'s `async void Receive`: every call's synchronous part runs in the order the page posted them, a call waiting (a stop, a
    /// start, the file picker) holds up no other, and a handler's panic is an answer, not the dispatcher's end.
    #[tokio::test]
    async fn calls_start_in_order_wait_apart_and_survive_a_panic() {
        let seen: Arc<Mutex<Vec<&'static str>>> = Arc::default();
        let (release, gate) = tokio::sync::oneshot::channel::<()>();
        let (waiting, quick, after) = (seen.clone(), seen.clone(), seen.clone());
        let calls: Vec<Pending> = vec![
            Box::pin(async move {
                lock(&waiting).push("stop asked");
                let _ = gate.await;
                lock(&waiting).push("stop done");
                Ok(json!("stopped"))
            }),
            Box::pin(async move {
                lock(&quick).push("draft");
                Ok(Value::Null)
            }),
            Box::pin(async move { failing_handler() }),
            Box::pin(async move {
                lock(&after).push("send");
                Ok(Value::Null)
            }),
        ];
        let mut running = dispatch_all(calls).await.into_iter();
        let (stop, draft, panicked, send) =
            (running.next().unwrap(), running.next().unwrap(), running.next().unwrap(), running.next().unwrap());
        assert_eq!(draft.await.unwrap(), Ok(Ok(Value::Null)), "the call behind the waiting one is answered");
        assert_eq!(panicked.await.unwrap(), Err("a handler failed".to_string()), "the panic is the call's answer");
        assert_eq!(send.await.unwrap(), Ok(Ok(Value::Null)), "the calls after the panic still run");
        assert_eq!(*lock(&seen), ["stop asked", "draft", "send"], "each began in the order posted, none waited for the stop");
        release.send(()).unwrap();
        assert_eq!(stop.await.unwrap(), Ok(Ok(json!("stopped"))));
        assert_eq!(*lock(&seen), ["stop asked", "draft", "send", "stop done"]);
    }

    /// A clock's pass that panics is logged once and the clock goes on.
    #[test]
    fn a_panicking_pass_is_logged_once_and_the_clock_goes_on() {
        let directory = std::env::temp_dir().join(format!("mighty-host-pass-{}", std::process::id()));
        let log = LogFile::new(directory.clone());
        let logged = Mutex::new(BTreeSet::new());
        let mut passes = 0;
        for _ in 0..3 {
            guarded_pass(&log, &logged, "shell-clock", || panic!("the flush failed"));
            guarded_pass(&log, &logged, "shell-clock", || passes += 1);
        }
        assert_eq!(passes, 3, "every pass after a panic still ran");
        let text = std::fs::read_to_string(directory.join("host.log")).unwrap();
        assert_eq!(text.matches("shell-clock: a pass panicked: the flush failed").count(), 1, "{text}");
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A save writes the run service's state, which owns it: the page's copy may lag behind the event the save is for.
    #[test]
    fn a_save_writes_the_service_state_not_the_page_copy() {
        let environment = Arc::new(mighty_platform::fake::FakeShellEnvironment::new(Default::default()));
        let catalog = Arc::new(mighty_run::providers::ProviderCatalog::new(
            Arc::new(mighty_platform::fake::FakeProcessHost::default()),
            environment,
            None,
        ));
        let options = mighty_run::service::RunServiceOptions {
            plugin_directory: String::new(),
            permission_card: false,
            remote: None,
            configure: None,
            admitting: None,
            binding: None,
            delegation: None,
        };
        let (service, _events) = RunService::new(AppSnapshot::default(), catalog, options);
        let service = Arc::new(service);
        let mut view = View {
            snapshot: AppSnapshot::default(),
            revision: 0,
            revision_atomic: Arc::new(AtomicU64::new(0)),
            ready: false,
            bridge: Bridge::default(),
            sent_shell: None,
            last_shell_key: None,
            passing_words: PassingWords::default(),
            layout_defaults: HashMap::new(),
            shows_dashboard: false,
            dialog_open: false,
            error: None,
            git: None,
            saver: None,
            service: None,
            body_wake: None,
            panes: HashMap::new(),
            mighty: MightyPushes::default(),
            last_hidden_pane_sync: Instant::now(),
        };
        assert_eq!(view.current().theme(), AppSnapshot::default().theme(), "without the service, the page's copy");
        view.service = Some(service.clone());
        service.update(|state| AppSnapshot { theme: Some("light".into()), ..state.clone() }).unwrap();
        assert_ne!(view.snapshot.theme(), "light", "the page's copy has not taken the change yet");
        assert_eq!(view.current().theme(), "light", "the save takes the service's state");
    }

    /// The header's `git status` reads a repository whose config would run a program on a signature check or a fetch, and runs none
    /// (W4 review C1): the branch is read as before, the script's marker is never written. Over the OS's process host (Windows'; the
    /// Mac's since M-A).
    #[tokio::test(flavor = "multi_thread")]
    async fn the_headers_git_status_runs_no_program_of_the_repositorys() {
        if mighty_workmap::git::executable().is_none() {
            mighty_test_skip::skipped!("git is not here");
            return;
        }
        let parent = std::env::temp_dir().join(format!("mighty-host-git-{}", std::process::id()));
        let folder = parent.join("repo");
        std::fs::create_dir_all(&folder).unwrap();
        let processes = crate::platform::process_host();
        // The fixture's git commands through the work map's git (the process layer every child starts through).
        let fixture = mighty_workmap::Git::new(processes.clone(), parent.join("hooks"));
        let marker = parent.join("ran");
        // Test code only (the no-cfg rule is the product's): the repository's would-be program as each OS's git runs one.
        #[cfg(windows)]
        let script = {
            let script = parent.join("program.bat");
            std::fs::write(&script, format!("@echo off\r\necho ran> \"{}\"\r\n", marker.display())).unwrap();
            script
        };
        #[cfg(not(windows))]
        let script = {
            use std::os::unix::fs::PermissionsExt as _;
            let script = parent.join("program.sh");
            std::fs::write(&script, format!("#!/bin/sh\necho ran > '{}'\n", marker.display())).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            script
        };
        let script = script.to_string_lossy().into_owned();
        let commit = ["-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty"];
        let steps: [&[&str]; 5] = [
            &["init", "-q", "-b", "main"],
            &[&commit[..], &["-m", "one"]].concat(),
            &["config", "log.showSignature", "true"],
            &["config", "gpg.program", &script],
            &["config", "core.sshCommand", &script],
        ];
        for step in steps {
            let result = fixture.run(step, &folder, 30.0).await;
            assert!(result.as_ref().is_some_and(|r| r.exit_code == 0), "git {step:?}: {result:?}");
        }
        let info = read_git(processes.as_ref(), &folder.to_string_lossy()).await.expect("the status is read");
        assert_eq!(info.branch, "main");
        assert!(!marker.exists(), "no program of the repository's ran");
        let _ = std::fs::remove_dir_all(&parent);
    }

    crate::test_host::host_test!(
        /// MC-601: the ten-second `git status` that fails on a repository still there leaves the header's git as it was, so it does not
        /// go and come back; a folder that is no repository any more loses it.
        a_failed_git_status_keeps_the_headers_git,
        |world| {
            if mighty_workmap::git::executable().is_none() {
                mighty_test_skip::skipped!("git is not here");
                return;
            }
            let repo = world.repository("repo").await;
            let workspace = world.workspace(&repo);
            world.host.view().update(|state| state.active_workspace_id = workspace.id.clone()).expect("the workspace in use");
            let branch = || world.host.view().git.as_ref().and_then(|(_, info)| info.as_ref().map(|i| i.branch.clone()));
            world.host.refresh_git(true);
            crate::test_host::until("the first reading", || branch().is_some()).await;
            let first = branch();

            let head = std::path::Path::new(&repo).join(".git").join("HEAD");
            std::fs::write(&head, "broken").expect("a repository git cannot read");
            assert!(read_git(world.host.processes.as_ref(), workspace.path()).await.is_none(), "the status fails");
            world.host.refresh_git(true);
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(branch(), first, "kept");

            std::fs::remove_dir_all(std::path::Path::new(&repo).join(".git")).expect("no repository any more");
            world.host.refresh_git(true);
            crate::test_host::until("the header without git", || branch().is_none()).await;
        }
    );

    /// MC-612: a page of the panes `a` and `b` under way, at a time the test sets; the view stays locked, so nothing else pushes.
    struct Streamed<'a> {
        host: &'a Host,
        view: MutexGuard<'a, View>,
        start: chrono::DateTime<chrono::Utc>,
        frames: usize,
    }

    impl Streamed<'_> {
        fn new<'a>(world: &'a crate::test_host::World, panes: &[(&str, i64)], shows_dashboard: bool) -> Streamed<'a> {
            use mighty_core::Wire as _;
            let folder = world.root.join("project");
            std::fs::create_dir_all(&folder).expect("the project");
            let workspace = world.workspace(&folder);
            let start = chrono::DateTime::from_timestamp(1_800_000_000, 0).expect("a time");
            let mut view = world.host.view();
            view.shows_dashboard = shows_dashboard;
            for (id, started_ms) in panes {
                let at = (start + chrono::Duration::milliseconds(*started_ms)).to_rfc3339();
                let pane = mighty_core::model::RunSession::read(&json!({
                    "id": id, "workspaceId": workspace.id, "title": id, "kind": "claude", "provider": "claude", "status": "running",
                    "runTiming": { "startedAt": at, "lastObservedAt": at, "isApproximate": false },
                }))
                .expect("a pane");
                view.snapshot.sessions_mut().push(Arc::new(pane));
            }
            Streamed { host: &world.host, view, start, frames: 0 }
        }

        fn change(&mut self, id: &str, fields: Value) {
            use mighty_core::Wire as _;
            let sessions = self.view.snapshot.sessions_mut();
            let pane = sessions.iter_mut().find(|pane| pane.id() == id).expect("the pane");
            let mut value: Value = serde_json::from_str(&pane.to_json()).expect("the pane's JSON");
            value.as_object_mut().expect("an object").extend(fields.as_object().expect("fields").clone());
            *pane = Arc::new(mighty_core::model::RunSession::read(&value).expect("the pane changed"));
            self.view.bump_revision();
        }

        /// The agent's answer so far: one line, as it is written, last moved at `ms`.
        fn say(&mut self, id: &str, text: &str, ms: i64) {
            let at = (self.start + chrono::Duration::milliseconds(ms)).to_rfc3339();
            self.change(id, json!({ "logs": [{ "id": "answer", "kind": "assistant", "text": text, "timestamp": at }] }));
        }

        /// A look at the frame `ms` in, after a flush or by the clock: whether it was pushed.
        fn look(&mut self, ms: i64, clock: bool) -> bool {
            let before = self.view.sent_shell.clone();
            self.host.push_shell_at(&mut self.view, None, clock, self.start + chrono::Duration::milliseconds(ms));
            let pushed = self.view.sent_shell != before;
            self.frames += usize::from(pushed);
            pushed
        }

        fn sent(&self) -> Value {
            serde_json::from_str(self.view.sent_shell.as_deref().expect("a frame")).expect("its JSON")
        }

        fn now(&self, id: &str) -> Value {
            let frame = self.sent();
            frame["panes"].as_array().expect("panes").iter().find(|pane| pane["id"] == id).expect("the pane")["now"].clone()
        }
    }

    fn a_step(content: &str, done: usize) -> Value {
        let steps: Vec<Value> = (0..3)
            .map(|n| {
                let status = if n < done {
                    "completed"
                } else if n == done {
                    "in_progress"
                } else {
                    "pending"
                };
                json!({ "key": format!("text:{n}"), "content": format!("{content} {n}"), "status": status })
            })
            .collect();
        json!({ "graphRuns": [{
            "id": "r", "input": "go", "status": "running", "provider": "claude", "sourceRunId": "r",
            "rootEntries": [], "resultEntries": [], "agents": [], "steps": steps,
        }] })
    }

    crate::test_host::host_test!(
        /// MC-612: 25 changes a second over 4 s, one pane: about a frame a second, and the last words once the text stops.
        an_answer_that_streams_sends_the_frame_about_once_a_second,
        |world| {
            let mut page = Streamed::new(&world, &[("a", -300)], false);
            page.look(0, false);
            page.frames = 0;
            for n in 1..100 {
                page.say("a", &format!("sentence {n}"), n * 40);
                page.look(n * 40, false);
            }
            assert_eq!(page.frames, 3, "the frames of just under 4 s");

            page.say("a", "the last words", 3970);
            assert!(!page.look(3970, false), "held back");
            assert!(page.look(4020, true), "the clock sends them, with nothing changed since");
            assert_eq!(page.now("a")["line"], "the last words");
            assert!(!page.look(4270, true), "once");
        }
    );

    crate::test_host::host_test!(
        /// MC-612: a run whose start is not known has no clock to send its last words with.
        the_last_words_of_a_run_without_a_clock_go_out,
        |world| {
            let mut page = Streamed::new(&world, &[("a", 0)], false);
            page.change("a", json!({ "runTiming": null }));
            page.say("a", "first", 100);
            page.look(100, false);
            page.say("a", "last", 200);
            assert!(!page.look(200, false), "held back");
            assert!(page.look(1050, true));
            assert_eq!(page.now("a")["line"], "last");
        }
    );

    crate::test_host::host_test!(
        /// MC-612: panes that started at other parts of a second do not each add a frame, on 작업 현황 too, where the pane that spoke
        /// last is listed first.
        panes_that_run_at_once_share_the_frame_of_a_second,
        |world| {
            let mut page = Streamed::new(&world, &[("a", -300), ("b", -750)], true);
            page.look(0, false);
            page.frames = 0;
            for n in 1..100 {
                let id = if n % 2 == 0 { "a" } else { "b" };
                page.say(id, &format!("words {n}"), n * 40);
                page.look(n * 40, n % 5 == 0);
            }
            assert_eq!(page.frames, 3, "the frames of just under 4 s");
        }
    );

    crate::test_host::host_test!(
        /// MC-612: what the person must see goes out at once, in the middle of a second.
        a_wait_a_step_and_an_end_go_out_at_once,
        |world| {
            let mut page = Streamed::new(&world, &[("a", -300), ("b", -750)], true);
            page.say("a", "working", 50);
            page.look(100, false);

            page.change("a", a_step("step", 0));
            assert!(page.look(140, false), "its steps came");
            assert_eq!((page.now("a")["line"].clone(), page.now("a")["total"].clone()), (json!("step 0"), json!(3)));
            page.change("a", a_step("step", 1));
            assert!(page.look(180, false), "the next step");
            assert_eq!((page.now("a")["line"].clone(), page.now("a")["done"].clone()), (json!("step 1"), json!(1)));
            page.change("a", a_step("other", 1));
            assert!(page.look(220, false), "the step in progress has other words");

            page.change(
                "b",
                json!({ "backgroundWork": { "turnEnded": true, "tasks": [{ "id": "t", "kind": "shell", "status": "running" }] } }),
            );
            assert!(page.look(260, false), "it waits on background work");
            let waits = page.now("b")["line"].clone();
            page.say("b", "back at work", 290);
            page.change("b", json!({ "backgroundWork": null }));
            assert!(page.look(300, false), "it waits no more");
            assert_ne!(page.now("b")["line"], waits);

            page.change("b", json!({ "status": "completed" }));
            assert!(page.look(340, false), "it ended");
            assert!(page.now("b").is_null());
            page.change("b", json!({ "status": "running" }));
            assert!(page.look(380, false), "it started");
        }
    );

    /// P1-PERF-1: `FlushWake` coalesces bursts onto a single reusable worker thread and exits immediately on `close()`.
    #[test]
    fn flush_wake_coalesces_on_single_worker_and_exits_on_close() {
        let wake = FlushWake::new();
        let worker_wake = wake.clone();
        let flushes = Arc::new(AtomicU64::new(0));
        let worker_flushes = flushes.clone();
        let worker = std::thread::spawn(move || {
            while worker_wake.wait_next(Duration::from_millis(20)) {
                worker_flushes.fetch_add(1, Ordering::SeqCst);
            }
        });
        // Burst 50 rapid requests: they coalesce into 1 flush pass instead of spawning 50 threads.
        for _ in 0..50 {
            wake.request();
        }
        for _ in 0..100 {
            if flushes.load(Ordering::SeqCst) >= 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(flushes.load(Ordering::SeqCst), 1, "burst coalesced into a single flush");
        // Another request after the first flush fires a second pass on the same worker.
        wake.request();
        for _ in 0..100 {
            if flushes.load(Ordering::SeqCst) >= 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(flushes.load(Ordering::SeqCst), 2, "subsequent schedule runs on the same worker");
        // Closing wakes the parked worker immediately.
        let started = Instant::now();
        wake.close();
        worker.join().expect("worker exited cleanly");
        assert!(started.elapsed() < Duration::from_millis(200), "worker exited promptly on close");
    }

    /// P1-PERF-1: `CloseSignal` wakes sleeping clock threads immediately on close.
    #[test]
    fn close_signal_wakes_sleepers_immediately() {
        let signal = CloseSignal::new();
        let waiter = signal.clone();
        let started = Instant::now();
        let thread = std::thread::spawn(move || waiter.wait(Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(15));
        signal.close();
        assert!(!thread.join().unwrap(), "closed waiter returns false");
        assert!(started.elapsed() < Duration::from_millis(500), "woke promptly instead of sleeping 30s");
    }

    /// MC-328: a clock slowed while hidden wakes as soon as the page or window shows again; a plain `wait` sleeps on.
    #[test]
    fn showing_again_wakes_only_the_slowed_clocks() {
        let signal = CloseSignal::new();
        let (slowed, plain) = (signal.clone(), signal.clone());
        let started = Instant::now();
        let slowed = std::thread::spawn(move || (slowed.wait_or_shown(Duration::from_secs(30)), Instant::now()));
        let plain = std::thread::spawn(move || (plain.wait(Duration::from_millis(400)), Instant::now()));
        std::thread::sleep(Duration::from_millis(30));
        signal.shown();
        let (open, woke) = slowed.join().unwrap();
        assert!(open && woke - started < Duration::from_millis(300), "the slowed clock woke at once, still open");
        let (open, woke) = plain.join().unwrap();
        assert!(open && woke - started >= Duration::from_millis(400), "a plain wait slept its whole time");
    }

    /// P1-PERF-1: `shell_time_bucket` uses minute buckets when idle and second buckets while a Claude pane timer is running.
    #[test]
    fn shell_time_bucket_uses_minutes_when_idle_and_seconds_when_running() {
        let idle = AppSnapshot::default();
        let t0 = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap(); // 2023-11-14T22:13:20Z
        let t1 = chrono::DateTime::from_timestamp(1_700_000_010, 0).unwrap(); // same minute
        let t2 = chrono::DateTime::from_timestamp(1_700_000_060, 0).unwrap(); // next minute
        assert_eq!(shell_time_bucket(&idle, t0), shell_time_bucket(&idle, t1), "idle stays in same minute bucket");
        assert_ne!(shell_time_bucket(&idle, t0), shell_time_bucket(&idle, t2), "idle advances on minute boundary");

        let mut running = AppSnapshot::default();
        running.sessions_mut().push(Arc::new(mighty_core::model::RunSession {
            id: Some("p1".into()),
            kind: Some("claude".into()),
            status: Some("running".into()),
            run_timing: Some(mighty_core::model::AgentRunTiming {
                started_at: mighty_core::time::DateTimeOffset::now(),
                last_observed_at: mighty_core::time::DateTimeOffset::now(),
                finished_at: None,
                is_approximate: false,
            }),
            ..mighty_core::model::RunSession::default()
        }));
        assert_ne!(shell_time_bucket(&running, t0), shell_time_bucket(&running, t1), "running timer ticks every second");
    }

    /// MC-301: `PushCoalescer` merges same-kind pushes within a frame, concatenates consecutive terminal outputs,
    /// preserves cross-kind ordering, and packs multi-message frames into a single `batch` JSON string.
    #[test]
    fn push_coalescer_coalesces_same_kind_and_preserves_order() {
        use base64::Engine as _;
        let b64 = |text: &str| base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
        let mut c = PushCoalescer::default();
        c.push(Outgoing::json("delta", None, r#"{"kind":"delta","rev":2,"baseRev":1,"sessions":[],"removed":[]}"#.into()));
        c.push(Outgoing::json("shell", None, r#"{"kind":"shell","shell":{"v":1}}"#.into()));
        c.push(Outgoing::json("shell", None, r#"{"kind":"shell","shell":{"v":2}}"#.into()));
        c.push(Outgoing::json("composer", Some("p1".into()), r#"{"kind":"composer","state":{"paneId":"p1","n":1}}"#.into()));
        c.push(Outgoing::json("composer", Some("p1".into()), r#"{"kind":"composer","state":{"paneId":"p1","n":2}}"#.into()));
        c.push(Outgoing::json("composer", Some("p2".into()), r#"{"kind":"composer","state":{"paneId":"p2","n":1}}"#.into()));
        c.push(Outgoing::json(
            "event",
            event_push_key("activity", "p1", None),
            r#"{"kind":"event","event":{"type":"activity","n":1}}"#.into(),
        ));
        c.push(Outgoing::json(
            "event",
            event_push_key("activity", "p1", None),
            r#"{"kind":"event","event":{"type":"activity","n":2}}"#.into(),
        ));
        c.push(Outgoing::terminal_output("t1".into(), b64("hi")));
        c.push(Outgoing::terminal_output("t1".into(), b64("there")));
        c.push(Outgoing::json("result", None, r#"{"kind":"result","id":7,"ok":true}"#.into()));

        let frame = c.take_frame().expect("non-empty batch");
        assert_eq!(frame.kind, "batch");
        assert_eq!(frame.message_count, 7);
        let parsed: Value = serde_json::from_str(&frame.json).expect("valid batch json");
        assert_eq!(parsed["kind"], "batch");
        let msgs = parsed["messages"].as_array().unwrap();
        assert_eq!(msgs[0]["kind"], "delta");
        assert_eq!(msgs[1]["shell"]["v"], 2, "latest shell wins");
        assert_eq!(msgs[2]["state"]["n"], 2, "latest composer for p1 wins");
        assert_eq!(msgs[3]["state"]["paneId"], "p2", "other pane composer preserved");
        assert_eq!(msgs[4]["event"]["n"], 2, "latest activity event for p1 wins");
        let decoded = base64::engine::general_purpose::STANDARD.decode(msgs[5]["message"]["data"].as_str().unwrap()).expect("valid base64");
        assert_eq!(String::from_utf8(decoded).unwrap(), "hithere", "consecutive padded base64 chunks merge without corrupting padding");
        assert_eq!(msgs[6]["kind"], "result");
        assert_eq!(msgs[6]["id"], 7, "result stays last after pushes");

        // Snapshot supersedes any earlier delta/snapshot in the same frame; final status event drops earlier activity for same pane.
        c.push(Outgoing::json("delta", None, r#"{"kind":"delta","sessions":[],"removed":[]}"#.into()));
        c.push(Outgoing::json("event", event_push_key("activity", "p1", None), r#"{"kind":"event","event":{"type":"activity"}}"#.into()));
        c.push(Outgoing::json("snapshot", None, r#"{"kind":"snapshot","rev":5,"snapshot":{}}"#.into()));
        c.push(Outgoing::json(
            "event",
            event_push_key("status", "p1", Some("completed")),
            r#"{"kind":"event","event":{"type":"status","status":"completed"}}"#.into(),
        ));
        let frame = c.take_frame().expect("frame");
        let parsed: Value = serde_json::from_str(&frame.json).unwrap();
        let msgs = parsed["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["kind"], "snapshot");
        assert_eq!(msgs[1]["event"]["status"], "completed");

        // Single message emits directly without batch wrapper.
        c.push(Outgoing::json("shell", None, r#"{"kind":"shell","shell":{"v":3}}"#.into()));
        let single = c.take_frame().expect("single");
        assert_eq!(single.kind, "shell");
        assert_eq!(single.message_count, 1);
    }

    /// MC-301 review fixes 1 & 3: padded base64 terminal chunks decode/join/re-encode cleanly, and non-output terminal
    /// messages (Reset, Font, Theme, Footer) keyed by pane prevent later Output from merging across them.
    #[test]
    fn push_coalescer_terminal_base64_and_reset_ordering() {
        use base64::Engine as _;
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let decode = |data: &str| base64::engine::general_purpose::STANDARD.decode(data).expect("valid standard base64");

        // 1. Padded base64 chunks ("aGk=" + "dGhlcmU=" + UTF-8 bytes) produce valid single-encoded base64.
        let mut c = PushCoalescer::default();
        assert_eq!(encode(b"hi"), "aGk=");
        assert_eq!(encode(b"there"), "dGhlcmU=");
        let korean = "안녕".as_bytes();
        c.push(Outgoing::terminal_output("t1".into(), encode(b"hi")));
        c.push(Outgoing::terminal_output("t1".into(), encode(b"there")));
        c.push(Outgoing::terminal_output("t1".into(), encode(&korean[..2])));
        c.push(Outgoing::terminal_output("t1".into(), encode(&korean[2..])));
        let frame = c.take_frame().expect("single merged output");
        assert_eq!(frame.kind, "terminal");
        assert_eq!(frame.message_count, 1);
        let parsed: Value = serde_json::from_str(&frame.json).unwrap();
        let data = parsed["message"]["data"].as_str().unwrap();
        assert_eq!(String::from_utf8(decode(data)).unwrap(), "hithere안녕");

        // 2. Output A -> Reset -> Output B -> Output C for the same pane keeps A before Reset and merges B+C after Reset.
        c.push(Outgoing::terminal_output("t1".into(), encode(b"before-")));
        c.push(Outgoing::terminal_output("t1".into(), encode(b"reset")));
        c.push(Outgoing::json("terminal", Some("t1".into()), r#"{"kind":"terminal","paneId":"t1","message":{"type":"reset"}}"#.into()));
        // Interleaved output from another pane does not interfere with t1's barrier.
        c.push(Outgoing::terminal_output("t2".into(), encode(b"other-1")));
        c.push(Outgoing::terminal_output("t1".into(), encode(b"after-")));
        c.push(Outgoing::terminal_output("t1".into(), encode(b"reset")));
        c.push(Outgoing::terminal_output("t2".into(), encode(b"other-2")));

        let frame = c.take_frame().expect("batch");
        assert_eq!(frame.kind, "batch");
        let parsed: Value = serde_json::from_str(&frame.json).unwrap();
        let msgs = parsed["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 4, "t1(before), t1(reset), t2(merged), t1(after)");
        assert_eq!(msgs[0]["paneId"], "t1");
        assert_eq!(String::from_utf8(decode(msgs[0]["message"]["data"].as_str().unwrap())).unwrap(), "before-reset");
        assert_eq!(msgs[1]["paneId"], "t1");
        assert_eq!(msgs[1]["message"]["type"], "reset");
        assert_eq!(msgs[2]["paneId"], "t2");
        assert_eq!(String::from_utf8(decode(msgs[2]["message"]["data"].as_str().unwrap())).unwrap(), "other-1other-2");
        assert_eq!(msgs[3]["paneId"], "t1");
        assert_eq!(String::from_utf8(decode(msgs[3]["message"]["data"].as_str().unwrap())).unwrap(), "after-reset");
    }

    /// MC-301 review fix 4: non-final status events (`running`, `waiting`) keep queued `activity:<sid>` intact;
    /// only final statuses (`completed`, `error`, `stopped`) drop it, matching `store.ts::applyEvent`.
    #[test]
    fn push_coalescer_drops_activity_only_on_final_status() {
        for non_final in ["running", "waiting", "idle"] {
            let mut c = PushCoalescer::default();
            c.push(Outgoing::json(
                "event",
                event_push_key("activity", "p1", None),
                r#"{"kind":"event","event":{"type":"activity","id":"a1"}}"#.into(),
            ));
            c.push(Outgoing::json(
                "event",
                event_push_key("status", "p1", Some(non_final)),
                format!(r#"{{"kind":"event","event":{{"type":"status","status":"{non_final}"}}}}"#),
            ));
            let frame = c.take_frame().expect("batch");
            assert_eq!(frame.message_count, 2, "status '{non_final}' must keep queued activity");
            let parsed: Value = serde_json::from_str(&frame.json).unwrap();
            let msgs = parsed["messages"].as_array().unwrap();
            assert_eq!(msgs[0]["event"]["type"], "activity");
            assert_eq!(msgs[1]["event"]["status"], non_final);
        }

        for final_status in ["completed", "error", "stopped"] {
            let mut c = PushCoalescer::default();
            c.push(Outgoing::json(
                "event",
                event_push_key("activity", "p1", None),
                r#"{"kind":"event","event":{"type":"activity","id":"a1"}}"#.into(),
            ));
            c.push(Outgoing::json(
                "event",
                event_push_key("activity", "p2", None),
                r#"{"kind":"event","event":{"type":"activity","id":"a2"}}"#.into(),
            ));
            c.push(Outgoing::json(
                "event",
                event_push_key("status", "p1", Some(final_status)),
                format!(r#"{{"kind":"event","event":{{"type":"status","status":"{final_status}"}}}}"#),
            ));
            let frame = c.take_frame().expect("batch");
            assert_eq!(frame.message_count, 2, "final status '{final_status}' drops only p1's activity");
            let parsed: Value = serde_json::from_str(&frame.json).unwrap();
            let msgs = parsed["messages"].as_array().unwrap();
            assert_eq!(msgs[0]["event"]["id"], "a2", "other pane's activity preserved");
            assert_eq!(msgs[1]["event"]["status"], final_status);
        }
    }

    /// MC-301: outbox loop emits the first push after idle immediately, coalesces rapid bursts within one frame,
    /// never delays urgent results, and slows when hidden with immediate catch-up on visible.
    /// The frame is 200 ms (the app uses 16 ms) so "immediate" (< 100 ms) holds on a busy Windows runner, whose
    /// timer ticks every 15.6 ms (MC-334).
    #[test]
    fn outbox_loop_frame_pacing_and_visibility_throttling() {
        const FRAME: Duration = Duration::from_millis(200);
        const HIDDEN: Duration = Duration::from_secs(2);
        const PROMPT: Duration = Duration::from_millis(100);
        let (tx, rx) = mpsc::channel::<OutboxCmd>();
        let hidden = Arc::new(AtomicBool::new(false));
        let emitted: Arc<Mutex<Vec<(Instant, EmittedFrame)>>> = Arc::default();
        let sink = emitted.clone();
        let loop_hidden = hidden.clone();
        let worker = std::thread::spawn(move || {
            run_outbox_loop(rx, loop_hidden, FRAME, HIDDEN, move |frame| {
                lock(&sink).push((Instant::now(), frame));
            });
        });
        let wait_for = |count: usize| {
            let deadline = Instant::now() + Duration::from_secs(2);
            while lock(&emitted).len() < count && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        // An empty FlushNow emits nothing; it only makes sure the loop thread is up and waiting before the clock starts.
        tx.send(OutboxCmd::FlushNow).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert!(lock(&emitted).is_empty());

        // 1. First push after idle emits promptly, then a burst of 20 shell pushes coalesces into 1 trailing frame.
        let t0 = Instant::now();
        tx.send(OutboxCmd::Message(Outgoing::json("shell", None, r#"{"kind":"shell","shell":{"n":0}}"#.into()))).unwrap();
        wait_for(1);
        assert_eq!(lock(&emitted).len(), 1);
        assert!(lock(&emitted)[0].0.duration_since(t0) < PROMPT, "first push after idle is immediate");

        for n in 1..=20 {
            tx.send(OutboxCmd::Message(Outgoing::json("shell", None, format!(r#"{{"kind":"shell","shell":{{"n":{n}}}}}"#)))).unwrap();
        }
        std::thread::sleep(FRAME * 2);
        {
            let frames = lock(&emitted);
            assert_eq!(frames.len(), 2, "20 rapid shell pushes coalesced into 1 trailing frame");
            assert!(frames[1].0.duration_since(frames[0].0) >= FRAME, "the trailing frame waits for the frame window");
            let v: Value = serde_json::from_str(&frames[1].1.json).unwrap();
            assert_eq!(v["shell"]["n"], 20, "latest shell value kept");
        }

        // 2. Urgent result bypasses the frame wait immediately.
        let t_urgent = Instant::now();
        tx.send(OutboxCmd::Message(Outgoing::json("result", None, r#"{"kind":"result","id":1,"ok":true}"#.into()))).unwrap();
        wait_for(3);
        assert_eq!(lock(&emitted).len(), 3);
        assert!(lock(&emitted)[2].0.duration_since(t_urgent) < PROMPT, "result is never delayed");

        // 3. While hidden, non-urgent pushes wait for the hidden window instead of the frame,
        // and becoming visible + FlushNow flushes one catch-up frame immediately.
        hidden.store(true, Ordering::Release);
        for n in 1..=10 {
            tx.send(OutboxCmd::Message(Outgoing::json("shell", None, format!(r#"{{"kind":"shell","shell":{{"h":{n}}}}}"#)))).unwrap();
        }
        std::thread::sleep(FRAME * 2);
        assert_eq!(lock(&emitted).len(), 3, "hidden pushes held back well past the normal frame");

        let t_visible = Instant::now();
        hidden.store(false, Ordering::Release);
        tx.send(OutboxCmd::FlushNow).unwrap();
        wait_for(4);
        {
            let frames = lock(&emitted);
            assert_eq!(frames.len(), 4, "visibility return emits one catch-up frame");
            assert!(frames[3].0.duration_since(t_visible) < PROMPT, "catch-up is immediate");
            let v: Value = serde_json::from_str(&frames[3].1.json).unwrap();
            assert_eq!(v["shell"]["h"], 10, "catch-up carries latest hidden state");
        }

        drop(tx);
        worker.join().unwrap();
    }

    /// MC-301: `FlushWake` slows coalescing when hidden and wakes immediately on `set_hidden(false)` + `request_catchup()`.
    #[test]
    fn flush_wake_slows_when_hidden_and_wakes_on_visible_catchup() {
        let wake = FlushWake::new();
        let worker_wake = wake.clone();
        let catchups = Arc::new(AtomicU64::new(0));
        let worker_catchups = catchups.clone();
        let worker = std::thread::spawn(move || {
            while let Some(catchup) = worker_wake.wait_next_paced(Duration::from_millis(16), Duration::from_secs(5)) {
                if catchup {
                    worker_catchups.fetch_add(1, Ordering::SeqCst);
                }
            }
        });

        wake.set_hidden(true);
        wake.request();
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(catchups.load(Ordering::SeqCst), 0, "hidden flush sleeps on hidden window");

        let started = Instant::now();
        wake.set_hidden(false);
        wake.request_catchup();
        for _ in 0..100 {
            if catchups.load(Ordering::SeqCst) >= 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(catchups.load(Ordering::SeqCst), 1);
        assert!(started.elapsed() < Duration::from_millis(100), "woke immediately instead of waiting 5s");

        wake.close();
        worker.join().unwrap();
    }

    /// MC-301 hypothesis check: simulates the `streamMighty` 25 events/s x 8 s (200 events) streaming workload
    /// through `mighty_run::apply::apply` and compares `perf_meter::Pushes` counts & bytes BEFORE vs AFTER MC-301.
    #[test]
    fn mc301_streaming_push_volume_before_vs_after() {
        use mighty_core::Wire as _;
        use mighty_core::graph::MightyGraphRun;
        use mighty_core::model::{LogEntry, RunSession, Workspace};
        use mighty_core::time::DateTimeOffset;
        use mighty_run::RunEvent;

        const EVENTS: usize = 200; // 25 events/s * 8 s
        const SECONDS: f64 = 8.0;

        let make_initial = || {
            let running_run = MightyGraphRun {
                id: Some("perf-run-1".into()),
                input: Some("Perf stream".into()),
                status: Some("running".into()),
                provider: Some("claude".into()),
                root_entries: Some(vec![]),
                agents: Some(vec![]),
                result_entries: Some(vec![]),
                ..MightyGraphRun::default()
            };
            let s1 = Arc::new(RunSession {
                id: Some("s1".into()),
                workspace_id: Some("w1".into()),
                kind: Some("claude".into()),
                provider: Some("claude".into()),
                status: Some("running".into()),
                title: Some("Active".into()),
                created_at: Some("2026-12-10T00:00:00Z".into()),
                logs: Some(vec![LogEntry::new(
                    "u0".into(),
                    "user",
                    "Perf stream".into(),
                    "2026-12-10T00:00:00Z".into(),
                    Some("claude".into()),
                )]),
                graph_runs: Some(vec![running_run.clone()]),
                ..RunSession::default()
            });
            let s2 = Arc::new(RunSession {
                id: Some("s2".into()),
                workspace_id: Some("w1".into()),
                kind: Some("claude".into()),
                provider: Some("claude".into()),
                status: Some("running".into()),
                title: Some("Background".into()),
                created_at: Some("2026-12-10T00:00:00Z".into()),
                logs: Some(vec![LogEntry::new(
                    "u1".into(),
                    "user",
                    "Bg stream".into(),
                    "2026-12-10T00:00:00Z".into(),
                    Some("claude".into()),
                )]),
                graph_runs: Some(vec![running_run]),
                ..RunSession::default()
            });
            AppSnapshot {
                active_workspace_id: Some("w1".into()),
                active_session_id: Some("s1".into()),
                workspaces: Some(vec![Workspace {
                    id: Some("w1".into()),
                    name: Some("Perf".into()),
                    path: Some("/tmp/perf".into()),
                    created_at: Some("2026-12-10T00:00:00Z".into()),
                    ..Workspace::default()
                }]),
                sessions: Some(vec![s1, s2]),
                ..AppSnapshot::default()
            }
        };

        let chunk_for = |i: usize| -> String {
            if i.is_multiple_of(25) {
                format!("\n### Section {}\n", i / 25 + 1)
            } else if i.is_multiple_of(7) {
                format!("- item {i} with `code` and **bold** words\n")
            } else {
                format!("Line {i}: the answer goes on with a sentence long enough to wrap in a narrow pane.\n")
            }
        };

        // --- BEFORE MC-301 baseline simulation (per-event light `event` push + full `logs.replaced` + full `graphRuns.replaced`) ---
        let mut before_pushes = 0u64;
        let mut before_bytes = 0u64;
        {
            let mut snap = make_initial();
            let mut text = String::new();
            for i in 0..EVENTS {
                text.push_str(&chunk_for(i));
                let entry = LogEntry::new(
                    "a1".into(),
                    "assistant",
                    text.clone(),
                    format!("2026-12-10T00:00:{:02}Z", i % 60),
                    Some("claude".into()),
                );
                let ev = RunEvent::entry("s1", entry);
                snap = mighty_run::apply::apply(&snap, &ev, DateTimeOffset::now());

                // 1. Old host.rs pushed a light `event` on every log event.
                let light = RunEvent { entry: None, graph_run: None, ..ev.clone() };
                let ev_json = format!("{{\"kind\":\"event\",\"event\":{}}}", light.to_json());
                before_pushes += 1;
                before_bytes += ev_json.len() as u64;

                // 2. Old delta.rs sent full `LogEntry` in `logs.replaced` AND full `MightyGraphRun` in `graphRuns.replaced`.
                let s1 = snap.session("s1").unwrap();
                let mut out = mighty_core::json::JsonOut::new();
                out.begin_object();
                out.prop_str("kind", Some("delta"));
                out.name("sessions");
                out.begin_array();
                out.begin_object();
                out.prop_str("id", Some("s1"));
                out.name("logs");
                out.begin_object();
                out.name("replaced");
                out.begin_array();
                s1.logs().last().unwrap().write(&mut out);
                out.end_array();
                out.end_object();
                out.name("graphRuns");
                out.begin_object();
                out.name("replaced");
                out.begin_array();
                s1.graph_runs().last().unwrap().write_with(&mut out, false);
                out.end_array();
                out.end_object();
                out.end_object();
                out.end_array();
                out.prop_strings("removed", Some(&Vec::<String>::new()));
                out.end_object();
                let old_delta = out.finish();
                before_pushes += 1;
                before_bytes += old_delta.len() as u64;
            }
        }

        // --- AFTER MC-301 (no `log` event push + `appended` text suffix + nested `graphRuns.patched` + PushCoalescer) ---
        let meter_before = crate::perf_meter::pushes();
        let mut after_pushes = 0u64;
        let mut after_bytes = 0u64;
        let mut skipped_shell_rebuilds = 0usize;
        {
            let mut snap = make_initial();
            let mut bridge = Bridge::default();
            let _ = bridge.snapshot(&snap, 0);
            let visible = HashSet::from(["s1".to_string()]);
            let mut coalescer = PushCoalescer::default();
            let mut text = String::new();
            for i in 0..EVENTS {
                text.push_str(&chunk_for(i));
                let entry = LogEntry::new(
                    "a1".into(),
                    "assistant",
                    text.clone(),
                    format!("2026-12-10T00:00:{:02}Z", i % 60),
                    Some("claude".into()),
                );
                let ev = RunEvent::entry("s1", entry);
                snap = mighty_run::apply::apply(&snap, &ev, DateTimeOffset::now());
                let report = bridge.flush_with_visibility(&snap, (i + 1) as u64, Some(&visible));
                if report.only_running_list_changes {
                    skipped_shell_rebuilds += 1;
                }
                if let Some(delta) = report.delta {
                    coalescer.push(Outgoing::json("delta", None, delta));
                }
                if let Some(frame) = coalescer.take_frame() {
                    crate::perf_meter::pushed(&frame.kind, frame.json.len());
                    after_pushes += 1;
                    after_bytes += frame.json.len() as u64;
                }
            }
        }
        let meter_after = crate::perf_meter::pushes().since(&meter_before);
        let (meter_count, meter_bytes) = meter_after.totals();
        assert!(meter_count >= after_pushes && meter_bytes >= after_bytes, "perf_meter records every emitted push");

        // --- AFTER MC-301 on a HIDDEN background pane (200 events while s1 is active, then 1 catch-up when s2 becomes visible) ---
        let mut hidden_pushes = 0u64;
        let mut hidden_bytes = 0u64;
        {
            let mut snap = make_initial();
            let mut bridge = Bridge::default();
            let _ = bridge.snapshot(&snap, 0);
            let visible_s1 = HashSet::from(["s1".to_string()]);
            let mut text = String::new();
            for i in 0..EVENTS {
                text.push_str(&chunk_for(i));
                let entry = LogEntry::new(
                    "a2".into(),
                    "assistant",
                    text.clone(),
                    format!("2026-12-10T00:00:{:02}Z", i % 60),
                    Some("claude".into()),
                );
                let ev = RunEvent::entry("s2", entry);
                snap = mighty_run::apply::apply(&snap, &ev, DateTimeOffset::now());
                let report = bridge.flush_with_visibility(&snap, (i + 1) as u64, Some(&visible_s1));
                if let Some(delta) = report.delta {
                    hidden_pushes += 1;
                    hidden_bytes += delta.len() as u64;
                }
            }
            // One catch-up delta when s2 becomes visible.
            let visible_s2 = HashSet::from(["s2".to_string()]);
            let catchup = bridge.flush_with_visibility(&snap, EVENTS as u64, Some(&visible_s2));
            let delta = catchup.delta.expect("catch-up delta on visibility");
            hidden_pushes += 1;
            hidden_bytes += delta.len() as u64;
        }

        eprintln!(
            "MC-301 25 events/s x 8s ({EVENTS} events):\n  BEFORE (active):  {before_pushes} pushes ({:.1}/s), {before_bytes} B ({:.1} KB/s)\n  AFTER  (active):  {after_pushes} pushes ({:.1}/s), {after_bytes} B ({:.1} KB/s), shell skips: {skipped_shell_rebuilds}/{EVENTS}\n  AFTER  (hidden+1 catchup): {hidden_pushes} pushes, {hidden_bytes} B",
            before_pushes as f64 / SECONDS,
            before_bytes as f64 / 1024.0 / SECONDS,
            after_pushes as f64 / SECONDS,
            after_bytes as f64 / 1024.0 / SECONDS,
        );

        assert_eq!(before_pushes, 400, "before sent 2 pushes per streaming event (event + delta)");
        assert_eq!(after_pushes, 200, "after sends 1 delta push per streaming event (0 redundant event pushes)");
        assert!(after_pushes <= before_pushes / 2, "at least 50% fewer pushes");
        assert!(after_bytes * 20 < before_bytes, "at least 20x smaller byte volume ({after_bytes} vs {before_bytes})");
        assert!(skipped_shell_rebuilds >= EVENTS - 5, "almost all streaming ticks skip ShellModel rebuild ({skipped_shell_rebuilds})");
        assert_eq!(hidden_pushes, 1, "hidden background pane emits 0 streaming pushes and 1 catch-up when visible");
    }
}
