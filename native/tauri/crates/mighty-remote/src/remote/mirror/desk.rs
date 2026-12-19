//! The remote mirror's client side in the app (C# `DesktopService.Mirror`, M/MightyCode/AppStore+RemoteMirror.swift): each connected
//! computer's shared workspaces and agent panes, held in the state while connected and never saved (the store leaves them out), kept current
//! by one poll per connection, and driven through the host. A connection that comes up starts its mirror, one that goes down stops it (the
//! panes stay as last shown, sends wait for a new connect), one removed takes its mirror away.
//!
//! The app's state is reached through [`MirrorStage`] (src-tauri mirror.rs over the run service; the checks over an in-memory state).
//! Locks: the desk's own book is never held while the stage is called. The stage's change closure may take the book briefly (the state's
//! lock, then the book: [`MirrorDesk::apply_state`]), never the other way round.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use mighty_core::attachment::RunAttachment;
use mighty_core::model::{AppSnapshot, LogEntry, MirrorReference, RemoteWorkspaceReference, RunSession, Workspace};
use mighty_core::permission::ToolPermissionRequest;
use mighty_core::time::DateTimeOffset;
use mighty_platform::BoxFuture;
use mighty_run::plan_mode::PlanDecision;
use mighty_run::questionnaire::UserQuestionAnswer;
use mighty_run::service::MirrorRunner;
use mighty_run::strings::{get, get_with};
use mighty_run::{Result as RunResult, RunError};
use tokio::sync::Notify;

use super::client::{bad_data, refusal_status, transient};
use super::{MirrorPane, MirrorQueued, MirrorState, MirrorSummary, QueuePlace, protocol, support};
use crate::body_delta::{self, BodyMark};
use crate::remote::client::{ClientError, RemoteClient};
use crate::remote::wire::RemoteConnectionStatus;

/// The app's state as the mirror reads and changes it.
///
/// Contract: every method may be called from any task; none is called while the desk holds its own lock. [`MirrorStage::change`] applies a
/// change under the state's lock, normalized as every change is and never saved (C#'s `snapshot = StateStore.Normalize(next, false)`);
/// `change` gives None to change nothing. The other three are C#'s events, raised outside every lock.
pub trait MirrorStage: Send + Sync {
    /// `Snapshot`: the state as it is now.
    fn snapshot(&self) -> AppSnapshot;
    /// The mirror's own change to the state; false when nothing changed (or the app is closing).
    fn change(&self, change: &mut dyn FnMut(&AppSnapshot) -> Option<AppSnapshot>) -> bool;
    /// `ToolPermissionChanged`: a mirrored pane's waiting request shown as a card (its run id the pane's), or withdrawn.
    fn permission(&self, request: ToolPermissionRequest);
    /// `MirrorChanged`: a mirror's state, a mirrored pane's counts or its workspaces changed (the sidebar and the strips are drawn again).
    fn changed(&self);
    /// `MirrorFailed(pane, words)`: an action on a mirrored pane failed on the host; the words are the host's (or the connection's).
    fn failed(&self, pane_id: &str, words: &str);
}

/// Where the desk runs its polls and answers (the app's runtime; the checks' tokio).
pub type Spawn = Arc<dyn Fn(BoxFuture<'static, ()>) + Send + Sync>;

/// C# `RemoteMirrorLink(Phase, Error?, Unsupported)`: how one connection's mirror goes: `live` (reading the host's list), `reconnecting`
/// (asking again after a failed read) or `off`. `unsupported`: the host answered the mirror's list 404 (an older Mighty Code): its shared
/// workspaces still open as this PC's own remote panes (Settings' 열기).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorLink {
    pub phase: &'static str,
    pub error: Option<String>,
    pub unsupported: bool,
}

impl MirrorLink {
    fn of(phase: &'static str) -> MirrorLink {
        MirrorLink { phase, error: None, unsupported: false }
    }
}

/// C# `RemoteMirrorCounts`: what a mirrored pane shows beyond its record: the host's waiting work and branch from its list, the queued
/// requests (id, text and what 바로 실행 does there) and base from its detail. `queued_items` is None until a detail was read, and empty
/// as soon as the list says the queue is; `queue_actions`: the queue actions the host takes (MC-49, of [`protocol::QUEUE_ACTIONS`]; an
/// older host takes none).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MirrorCounts {
    pub pending: i64,
    pub queued: i64,
    pub queued_items: Option<Vec<MirrorQueued>>,
    pub queue_actions: Vec<String>,
    pub branch: Option<String>,
    pub base: Option<String>,
    /// MC-293: the host pane's bot name, when it is one (from its list).
    pub bot: Option<String>,
}

/// MC-293: a connected computer's loops as this PC last read them (`GET /v2/mirror/loops`). They run there; here they are only
/// shown and steered. Kept while the connection is down (shown as not connected), read again when it comes back.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RemoteLoops {
    /// The host's loop digest they were read at (the list's `loops`); None until read, or after a reconnect.
    pub revision: Option<String>,
    /// The host's Loops switch.
    pub enabled: bool,
    /// The host's loop records, as its phone handlers give them (its workspace and pane ids).
    pub loops: Vec<serde_json::Value>,
    /// The host had more than one answer carries.
    pub cut: bool,
    /// Why they could not be read (the host does not allow it without full access, …); None when they were.
    pub error: Option<String>,
}

impl RemoteLoops {
    fn read(revision: &str, value: &serde_json::Value) -> RemoteLoops {
        RemoteLoops {
            revision: Some(revision.to_string()),
            enabled: value.get("enabled").and_then(serde_json::Value::as_bool).unwrap_or(false),
            loops: value
                .get("loops")
                .and_then(serde_json::Value::as_array)
                .map(|loops| loops.iter().filter(|l| l.get("id").and_then(serde_json::Value::as_str).is_some()).cloned().collect())
                .unwrap_or_default(),
            cut: value.get("cut").and_then(serde_json::Value::as_bool).unwrap_or(false),
            error: None,
        }
    }
}

/// MC-293: one connected computer's loops, for the loops tab's group of that computer.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteLoopGroup {
    pub connection_id: String,
    pub host_name: String,
    /// The mirror reads the computer now (else what is shown is as it was last read, and nothing can be done to it).
    pub live: bool,
    pub loops: RemoteLoops,
}

/// MC-293: a bot of a connected computer (a mirrored pane whose host pane is a bot), asked here as `@name@computer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBot {
    /// The mirrored pane here.
    pub pane_id: String,
    pub connection_id: String,
    pub host_name: String,
    pub handle: String,
    pub title: String,
    pub status: String,
    pub workspace: Option<String>,
}

impl RemoteBot {
    /// How an agent here names it: `@name@computer`, the computer as [`computer_tag`] writes it.
    pub fn address(&self) -> String {
        format!("@{}@{}", self.handle, computer_tag(&self.host_name))
    }
}

/// MC-293: a computer's name as a bot's address carries it: letters and digits kept, every run of anything else one `-`
/// (`Young's MacBook Pro` is `Young-s-MacBook-Pro`).
pub fn computer_tag(host_name: &str) -> String {
    let mut tag = String::new();
    for c in host_name.trim().chars() {
        if c.is_alphanumeric() {
            tag.push(c);
        } else if !tag.ends_with('-') {
            tag.push('-');
        }
    }
    tag.trim_matches('-').to_string()
}

/// MC-293: what two computer names are compared by: their letters and digits, without case.
fn computer_key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// MC-293: `@name@computer` split into the bot's name and the computer's; None for a name without a computer.
pub fn remote_address(text: &str) -> Option<(String, String)> {
    let rest = text.trim().strip_prefix('@').unwrap_or(text.trim());
    let (name, computer) = rest.split_once('@')?;
    let name = mighty_core::model::PaneBot::handle_of(name)?;
    let computer = computer.trim();
    (!computer.is_empty() && !computer.contains('@')).then(|| (name, computer.to_string()))
}

impl MirrorCounts {
    /// The queued requests' texts, in the host's order (the strip's tooltip).
    pub fn queued_texts(&self) -> Option<Vec<String>> {
        self.queued_items.as_ref().map(|items| items.iter().map(|q| q.text.clone()).collect())
    }

    /// Whether the host takes this queue action (`remove`, `runNow`, `edit`, `move`).
    pub fn takes(&self, action: &str) -> bool {
        self.queue_actions.iter().any(|a| a == action)
    }
}

/// MC-49: an action on a queued request of a mirrored pane, taken on its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueAction {
    /// × on the row: the request leaves the host pane's queue.
    Remove,
    /// 바로 실행 on the row: the host runs it now, as its own 바로 실행 would.
    RunNow,
    /// 고치기: the request's new words.
    Edit(String),
    /// ↑/↓: the request's new place.
    Move(QueuePlace),
}

impl QueueAction {
    /// The action's name among [`protocol::QUEUE_ACTIONS`].
    pub fn name(&self) -> &'static str {
        match self {
            QueueAction::Remove => "remove",
            QueueAction::RunNow => "runNow",
            QueueAction::Edit(_) => "edit",
            QueueAction::Move(_) => "move",
        }
    }
}

/// MC-49: the rows as they are once `action` on `item_id` was taken (what the host does with them too), so the composer shows it
/// before the next read; the rows unchanged when the row is not there.
pub fn queue_acted(items: &[MirrorQueued], item_id: &str, action: &QueueAction) -> Vec<MirrorQueued> {
    let mut rows = items.to_vec();
    let Some(at) = rows.iter().position(|q| q.id == item_id) else { return rows };
    match action {
        QueueAction::Remove | QueueAction::RunNow => {
            rows.remove(at);
        }
        QueueAction::Edit(text) => rows[at].text = text.clone(),
        QueueAction::Move(place) => {
            let row = rows.remove(at);
            let to = match place {
                QueuePlace::To(to) => (*to).min(rows.len()),
                QueuePlace::Before(before) => match rows.iter().position(|q| &q.id == before) {
                    Some(to) => to,
                    None => {
                        rows.insert(at, row);
                        return rows;
                    }
                },
            };
            rows.insert(to, row);
        }
    }
    rows
}

/// Set once to end a poll; every wait of the poll ends with it.
#[derive(Default)]
struct Stop {
    set: AtomicBool,
    notify: Notify,
}

impl Stop {
    fn stop(&self) {
        self.set.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }
    fn is_set(&self) -> bool {
        self.set.load(Ordering::SeqCst)
    }
    async fn wait(&self) {
        loop {
            let notified = self.notify.notified();
            if self.is_set() {
                return;
            }
            notified.await;
        }
    }
}

/// C#'s `MirrorPoll`: one connection's poll. `serial` tells this poll from a later one under the same connection.
struct Poll {
    serial: u64,
    link: MirrorLink,
    revision: Option<String>,
    glance: Option<(serde_json::Value, Instant)>,
    stop: Arc<Stop>,
    wake: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl Poll {
    fn current(&self) -> bool {
        self.link.phase == "live" && !self.stop.is_set() && self.revision.is_some()
    }
}

#[derive(Default)]
struct Book {
    polls: HashMap<String, Poll>,
    summary_revisions: HashMap<String, String>,
    detail_revisions: HashMap<String, String>,
    /// MC-53: each mirrored pane's entry window as its host last marked it (the window's revision, the entries), which the next
    /// detail is asked as a delta on.
    bodies: HashMap<String, (String, Vec<LogEntry>)>,
    counts: HashMap<String, MirrorCounts>,
    /// A mirrored pane's waiting requests as its cards show them (run id the pane's), each with the host's run id to answer with.
    requests: HashMap<String, Vec<(ToolPermissionRequest, String)>>,
    /// The status each connection had when last seen.
    seen: HashMap<String, RemoteConnectionStatus>,
    /// MC-293: each connection's loops as last read.
    loops: HashMap<String, RemoteLoops>,
    /// MC-492: the connections whose host runs one send once (its list says `sendOnce`): only they are sent a send id.
    send_once: HashSet<String>,
    /// MC-492: the send ids of sends whose answer never came, for the same send sent again.
    send_ids: SendIds,
    closing: bool,
}

/// MC-492: the send id of each mirror send (to a pane, or a bot's ask) whose answer never came (the connection dropped, the request
/// timed out), by its target and its words. The same words sent there again within [`RESEND_WITHIN`] are that send, under its id, so
/// the host runs it once; once an answer comes (the host's outcome or its refusal), or later than that, the next send of the same
/// words is a new request with a new id.
#[derive(Debug, Default)]
pub struct SendIds {
    unsent: HashMap<String, (u64, String, std::time::Instant)>,
}

/// MC-492: how long after an unanswered send the same words to the same target are taken as its resend rather than a new request
/// ("계속" sent again a while later is the person asking again).
pub const RESEND_WITHIN: std::time::Duration = std::time::Duration::from_secs(120);

/// MC-492: the most unanswered sends remembered.
const MAXIMUM_UNSENT: usize = 256;

impl SendIds {
    /// The id for a send of `words` (its [`crate::send_once::fingerprint`]) to `target`: the unanswered one's when it is the same
    /// words, else a new one (which stands for the send until it is answered).
    pub fn take(&mut self, target: &str, words: u64) -> String {
        self.take_at(target, words, std::time::Instant::now())
    }

    fn take_at(&mut self, target: &str, words: u64, now: std::time::Instant) -> String {
        if let Some((was, id, at)) = self.unsent.get(target)
            && *was == words
            && now.saturating_duration_since(*at) <= RESEND_WITHIN
        {
            return id.clone();
        }
        if self.unsent.len() >= MAXIMUM_UNSENT {
            self.unsent.clear();
        }
        let id = mighty_core::wire::new_id();
        self.unsent.insert(target.to_string(), (words, id.clone(), now));
        id
    }

    /// The send `id` to `target` was answered: the next send there is its own.
    pub fn answered(&mut self, target: &str, id: &str) {
        if self.unsent.get(target).is_some_and(|(_, kept, _)| kept == id) {
            self.unsent.remove(target);
        }
    }
}

/// MC-492: whether a send's failure says the host answered it (its refusal), so the same words sent again are a new request; a
/// failure that may have lost the answer on the way (the network, a timeout, a busy host) keeps the send's id for a resend.
fn answered(result: &Result<impl Sized, ClientError>) -> bool {
    match result {
        Ok(_) => true,
        Err(error) => refusal_status(error).is_some() || matches!(error, ClientError::Message(_)),
    }
}

struct Inner {
    client: RemoteClient,
    stage: Arc<dyn MirrorStage>,
    spawn: Spawn,
    book: Mutex<Book>,
    serials: AtomicU64,
    /// How a poll waits between reads: the Mac's 1 s and 5 s (the checks shorten them).
    intervals: Mutex<(Duration, Duration)>,
}

/// The remote mirror's client side.
#[derive(Clone)]
pub struct MirrorDesk(Arc<Inner>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What an answer to a mirrored pane's request carries.
enum Answer {
    Permission(bool),
    Questions(IndexMap<String, UserQuestionAnswer>),
    Plan(PlanDecision),
}

fn mirror_of(workspace: &Workspace) -> Option<&RemoteWorkspaceReference> {
    workspace.remote.as_ref().filter(|r| r.mirror)
}

fn connection_of(workspace: &Workspace) -> Option<&str> {
    mirror_of(workspace).and_then(|r| r.connection_id.as_deref())
}

/// `ApplyMirrorState`'s change: the host's list laid over this PC's state: a workspace per shared one, a pane per host pane, the ones
/// gone taken away. The next state (not yet normalized), the panes gone, and each listed pane's client id with its summary.
pub fn state_applied(
    snapshot: &AppSnapshot,
    connection_id: &str,
    state: &MirrorState,
) -> (AppSnapshot, Vec<String>, Vec<(String, MirrorSummary)>) {
    let workspace_ids: HashMap<&str, String> =
        state.workspaces.iter().map(|w| (w.id.as_str(), support::client_id(connection_id, &w.id))).collect();
    let kept: HashSet<&str> = workspace_ids.values().map(String::as_str).collect();
    let dropped: HashSet<String> = snapshot
        .workspaces()
        .iter()
        .filter(|w| connection_of(w) == Some(connection_id) && !kept.contains(w.id()))
        .map(|w| w.id().to_string())
        .collect();
    let mut workspaces: Vec<Workspace> = snapshot.workspaces().iter().filter(|w| !dropped.contains(w.id())).cloned().collect();
    for shared in &state.workspaces {
        let client_id = &workspace_ids[shared.id.as_str()];
        let reference = RemoteWorkspaceReference {
            connection_id: Some(connection_id.into()),
            workspace_id: Some(shared.id.clone()),
            host_name: Some(state.host_name.clone()),
            version: 2,
            mirror: true,
        };
        match workspaces.iter_mut().find(|w| w.id() == client_id) {
            Some(listed) => {
                listed.name = Some(shared.name.clone());
                listed.path = Some(shared.path.clone());
                listed.remote = Some(reference);
            }
            None => workspaces.push(Workspace {
                id: Some(client_id.clone()),
                name: Some(shared.name.clone()),
                path: Some(shared.path.clone()),
                remote: Some(reference),
                ..Workspace::default()
            }),
        }
    }
    let mut sessions: Vec<Arc<RunSession>> = snapshot.sessions().to_vec();
    let mut kept_sessions: HashSet<String> = HashSet::new();
    let mut listed = vec![];
    for summary in &state.sessions {
        let Some(workspace_id) = workspace_ids.get(summary.workspace_id.as_str()) else { continue };
        let client_id = support::client_id(connection_id, &summary.id);
        kept_sessions.insert(client_id.clone());
        let reference = MirrorReference {
            connection_id: connection_id.into(),
            host_session_id: summary.id.clone(),
            host_workspace_id: summary.workspace_id.clone(),
            host_name: state.host_name.clone(),
        };
        let at = sessions.iter().position(|s| s.id() == client_id);
        let pane = support::pane(summary, at.map(|i| &*sessions[i]), &client_id, workspace_id, reference);
        match at {
            Some(i) => {
                if *sessions[i] != pane {
                    sessions[i] = Arc::new(pane);
                }
            }
            None => sessions.push(Arc::new(pane)),
        }
        listed.push((client_id, summary.clone()));
    }
    let gone: Vec<String> = sessions
        .iter()
        .filter(|s| {
            s.mirror.as_ref().is_some_and(|m| m.connection_id == connection_id) && !kept_sessions.contains(s.id())
                || dropped.contains(s.workspace_id())
        })
        .map(|s| s.id().to_string())
        .collect();
    sessions.retain(|s| !gone.iter().any(|g| g == s.id()));
    let mut next = AppSnapshot { workspaces: Some(workspaces), sessions: Some(sessions), ..snapshot.clone() };
    // A workspace the host stopped sharing, or a pane closed there, stops being the one shown.
    if next.active_workspace_id.as_ref().is_some_and(|active| dropped.contains(active)) {
        let shown = next.workspaces().iter().find(|w| w.remote.is_none()).or(next.workspaces().first()).map(|w| w.id().to_string());
        next.active_session_id = next.sessions().iter().find(|s| Some(s.workspace_id()) == shown.as_deref()).map(|s| s.id().to_string());
        next.active_workspace_id = shown;
    } else if next.active_session_id.as_ref().is_some_and(|pane| gone.contains(pane)) {
        let active = next.active_workspace_id.clone();
        next.active_session_id = next.sessions().iter().find(|s| Some(s.workspace_id()) == active.as_deref()).map(|s| s.id().to_string());
    }
    (next, gone, listed)
}

impl MirrorDesk {
    /// A desk over `client` and `stage`; its polls and answers run on `spawn`.
    pub fn new(client: RemoteClient, stage: Arc<dyn MirrorStage>, spawn: Spawn) -> MirrorDesk {
        MirrorDesk(Arc::new(Inner {
            client,
            stage,
            spawn,
            book: Mutex::new(Book::default()),
            serials: AtomicU64::new(1),
            intervals: Mutex::new((protocol::LIVE_POLL_INTERVAL, protocol::IDLE_POLL_INTERVAL)),
        }))
    }

    /// `MirrorLiveInterval`, `MirrorIdleInterval` (the checks shorten them).
    pub fn set_intervals(&self, live: Duration, idle: Duration) {
        *lock(&self.0.intervals) = (live, idle);
    }

    /// C#'s `Remote.Changed += RemoteConnectionsChanged`: from now on a connection that comes up starts its mirror, one that goes down
    /// stops it, one removed takes its mirror away (worked out on a task of its own, off the client's).
    pub fn attach(&self) {
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        self.0.client.on_changed(Arc::new(move || {
            let Some(inner) = weak.upgrade() else { return };
            let desk = MirrorDesk(inner.clone());
            (inner.spawn)(Box::pin(async move { desk.connections_changed() }));
        }));
    }

    pub fn client(&self) -> &RemoteClient {
        &self.0.client
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        lock(&self.0.book)
    }

    /// `MirrorLink(connectionId)`.
    pub fn link(&self, connection_id: &str) -> Option<MirrorLink> {
        self.book().polls.get(connection_id).map(|p| p.link.clone())
    }

    /// A new or disconnected poll must not display tasks retained from the previous connection.
    pub fn is_current(&self, id: &str) -> bool {
        self.book().polls.get(id).is_some_and(Poll::current)
    }

    /// The last verified payload and the instant this connection last confirmed its revision.
    /// An unchanged reply refreshes the observation of today's totals, never a quota's own timestamp.
    pub fn glance(&self, id: &str) -> Option<(serde_json::Value, Instant)> {
        self.book().polls.get(id).filter(|p| p.current())?.glance.clone()
    }

    /// `MirrorCounts(paneId)`.
    pub fn counts(&self, pane_id: &str) -> Option<MirrorCounts> {
        self.book().counts.get(pane_id).cloned()
    }

    /// `MirrorReference(paneId)`.
    pub fn reference(&self, pane_id: &str) -> Option<MirrorReference> {
        self.0.stage.snapshot().session(pane_id).and_then(|s| s.mirror.clone())
    }

    /// `IsMirrorWorkspace(workspaceId)`.
    pub fn is_mirror_workspace(&self, workspace_id: &str) -> bool {
        self.0.stage.snapshot().workspace(workspace_id).is_some_and(|w| mirror_of(w).is_some())
    }

    /// `MirrorBlockedReason(mirror)`: why a mirrored pane cannot send now: its computer is not connected; None when it can.
    pub fn blocked_reason(&self, mirror: &MirrorReference) -> Option<String> {
        let connected = self.0.client.connection(&mirror.connection_id).is_some_and(|c| c.status == RemoteConnectionStatus::Connected);
        (!connected).then(|| get_with("remote.mirror.error.disconnected", &[("host", &mirror.host_name)]))
    }

    /// `RemoteConnectionsChanged`: the client's connections changed.
    pub fn connections_changed(&self) {
        let list = self.0.client.connections();
        let (mut start, mut stop, mut removed) = (vec![], vec![], vec![]);
        {
            let mut book = self.book();
            if book.closing {
                return;
            }
            for connection in &list {
                let was = book.seen.get(&connection.id).copied().unwrap_or(RemoteConnectionStatus::Saved);
                book.seen.insert(connection.id.clone(), connection.status);
                let connected = connection.status == RemoteConnectionStatus::Connected;
                // Connected now: a new connection, a refresh after the mirror ended (not an older host's 404), or a key replaced meanwhile.
                let ended = book.polls.get(&connection.id).is_none_or(|p| p.done.load(Ordering::SeqCst) && !p.link.unsupported);
                if connected && (was != RemoteConnectionStatus::Connected || ended) {
                    start.push(connection.id.clone());
                } else if !connected && was == RemoteConnectionStatus::Connected {
                    stop.push(connection.id.clone());
                }
            }
            let gone: Vec<String> = book.seen.keys().filter(|id| list.iter().all(|c| &c.id != *id)).cloned().collect();
            for id in gone {
                book.seen.remove(&id);
                removed.push(id);
            }
        }
        for id in start {
            self.start(&id);
        }
        for id in stop {
            self.stop_mirror(&id);
        }
        for id in removed {
            self.remove_mirrors(&id);
        }
    }

    /// `StartMirror(connectionId)`: starts (or wakes) the connection's mirror: its workspaces and panes come into the sidebar and stay
    /// current.
    pub fn start(&self, connection_id: &str) {
        let serial = self.0.serials.fetch_add(1, Ordering::SeqCst);
        let (stop, wake, done) = (Arc::new(Stop::default()), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        {
            let mut book = self.book();
            if book.closing {
                return;
            }
            if let Some(running) = book.polls.get(connection_id).filter(|p| !p.done.load(Ordering::SeqCst)) {
                running.wake.store(true, Ordering::SeqCst);
                return;
            }
            book.polls.insert(
                connection_id.into(),
                Poll {
                    serial,
                    link: MirrorLink::of("live"),
                    revision: None,
                    glance: None,
                    stop: stop.clone(),
                    wake: wake.clone(),
                    done: done.clone(),
                },
            );
            // MC-293: a new poll reads the loops again (they stay shown until it has).
            if let Some(loops) = book.loops.get_mut(connection_id) {
                loops.revision = None;
            }
        }
        let desk = self.clone();
        let id = connection_id.to_string();
        (self.0.spawn)(Box::pin(async move {
            desk.poll_loop(&id, serial, &stop, &wake).await;
            done.store(true, Ordering::SeqCst);
        }));
        self.0.stage.changed();
    }

    /// `StopMirror(connectionId)`: stops the connection's mirror (it was disconnected): its panes stay as last shown, and sends wait for a
    /// new connect.
    pub fn stop_mirror(&self, connection_id: &str) {
        {
            let mut book = self.book();
            let Some(poll) = book.polls.get_mut(connection_id) else { return };
            poll.stop.stop();
            poll.glance = None;
            if poll.link.phase != "off" {
                poll.link = MirrorLink::of("off");
            }
        }
        self.0.stage.changed();
    }

    /// `RemoveMirrors(connectionId)`: the connection's mirrored workspaces and panes go (the connection was removed).
    pub fn remove_mirrors(&self, connection_id: &str) {
        let removed = {
            let mut book = self.book();
            book.loops.remove(connection_id);
            book.send_once.remove(connection_id);
            book.polls.remove(connection_id)
        };
        if let Some(poll) = removed {
            poll.stop.stop();
        }
        let mut gone = vec![];
        self.0.stage.change(&mut |snapshot| {
            let workspaces: HashSet<String> =
                snapshot.workspaces().iter().filter(|w| connection_of(w) == Some(connection_id)).map(|w| w.id().to_string()).collect();
            gone = snapshot
                .sessions()
                .iter()
                .filter(|s| s.mirror.as_ref().is_some_and(|m| m.connection_id == connection_id) || workspaces.contains(s.workspace_id()))
                .map(|s| s.id().to_string())
                .collect();
            if workspaces.is_empty() && gone.is_empty() {
                return None;
            }
            let mut next = snapshot.clone();
            next.workspaces_mut().retain(|w| !workspaces.contains(w.id()));
            next.sessions_mut().retain(|s| !gone.iter().any(|g| g == s.id()));
            if next.active_workspace_id.as_ref().is_some_and(|active| workspaces.contains(active)) {
                next.active_workspace_id = next.workspaces().first().map(|w| w.id().to_string());
                next.active_session_id = None;
            }
            Some(next)
        });
        self.forget(&gone);
        self.0.stage.changed();
    }

    /// `WakeMirror(connectionId)`: the connection's poll reads at once.
    pub fn wake(&self, connection_id: &str) {
        let book = self.book();
        if let Some(poll) = book.polls.get(connection_id) {
            poll.wake.store(true, Ordering::SeqCst);
        }
    }

    /// `WakeMirrorFor(workspaceId)`: the user looks at another workspace or pane: a mirror workspace's poll reads at once.
    pub fn wake_for(&self, workspace_id: &str) {
        let snapshot = self.0.stage.snapshot();
        if let Some(connection) = snapshot.workspace(workspace_id).and_then(connection_of) {
            self.wake(connection);
        }
    }

    /// The poll's own entry, when it is still the connection's.
    fn with_poll<T>(&self, connection_id: &str, serial: u64, work: impl FnOnce(&mut Poll) -> T) -> Option<T> {
        let mut book = self.book();
        book.polls.get_mut(connection_id).filter(|p| p.serial == serial).map(work)
    }

    async fn poll_loop(&self, id: &str, serial: u64, stop: &Stop, wake: &AtomicBool) {
        let mut failing_since: Option<Instant> = None;
        while !stop.is_set() {
            let pass = tokio::select! {
                () = stop.wait() => break,
                pass = self.pass(id, serial, stop, &mut failing_since) => pass,
            };
            if let Err(error) = pass {
                // A host that answers but refuses the mirror (an older Mighty Code answers 404) stays connected: its workspaces still take
                // this PC's own remote panes, only the mirror stops.
                if let Some(status) = refusal_status(&error).filter(|s| *s != 401) {
                    let host = self.0.client.connection(id).map(|c| c.name).unwrap_or_default();
                    let words = if status == 404 { get_with("remote.mirror.error.olderHost", &[("host", &host)]) } else { error.message() };
                    self.with_poll(id, serial, |poll| {
                        poll.link = MirrorLink { phase: "off", error: Some(words), unsupported: status == 404 };
                        poll.glance = None;
                        poll.revision = None;
                    });
                    self.0.stage.changed();
                    break;
                }
                // A busy host or a stumbling network is asked again for ten seconds (the client's retry window), as a remote run's poll is.
                let now = Instant::now();
                let window = self.0.client.0.options.poll_retry_window;
                if transient(&error) && now.duration_since(failing_since.unwrap_or(now)) < window {
                    failing_since.get_or_insert(now);
                    self.with_poll(id, serial, |poll| poll.link.phase = "reconnecting");
                    self.0.stage.changed();
                    tokio::select! {
                        () = stop.wait() => break,
                        () = tokio::time::sleep(Duration::from_secs(1)) => {}
                    }
                    continue;
                }
                // Past its retries, or an answer that is not the mirror's: the connection is lost, the mirror stops. A 401 the client already
                // took as disconnected, and a connection that went or changed meanwhile stands as it is.
                if transient(&error) || bad_data(&error) {
                    self.0.client.mirror_lost(id, &error.message()).await;
                }
                self.with_poll(id, serial, |poll| {
                    poll.link = MirrorLink { phase: "off", error: Some(error.message()), unsupported: false };
                    poll.glance = None;
                    poll.revision = None;
                });
                self.0.stage.changed();
                break;
            }
            self.pause(id, stop, wake).await;
        }
    }

    /// One read of the host's list, laid over the state, and the details this PC needs now.
    async fn pass(&self, id: &str, serial: u64, stop: &Stop, failing_since: &mut Option<Instant>) -> Result<(), ClientError> {
        let since = self.with_poll(id, serial, |poll| poll.revision.clone()).flatten();
        let state = self.0.client.mirror_state(id, since.as_deref()).await?;
        if stop.is_set() {
            return Ok(());
        }
        *failing_since = None;
        {
            let mut book = self.book();
            if state.send_once {
                book.send_once.insert(id.to_string());
            } else {
                book.send_once.remove(id);
            }
        }
        if !state.unchanged {
            self.apply_state(id, serial, &state);
        }
        let moved = self
            .with_poll(id, serial, |poll| {
                let moved = poll.link.phase != "live" || poll.link.error.is_some();
                poll.link = MirrorLink::of("live");
                poll.revision = Some(state.revision.clone());
                if !poll.stop.is_set() {
                    if !state.unchanged {
                        poll.glance = state.glance.map(|data| (data, Instant::now()));
                    } else if let Some((_, checked)) = &mut poll.glance {
                        *checked = Instant::now();
                    }
                }
                moved
            })
            .unwrap_or(false);
        if moved || !state.unchanged {
            self.0.stage.changed();
        }
        self.fetch_loops(id, serial, state.loops.as_deref()).await;
        self.fetch_details(id, serial, stop).await
    }

    /// MC-293: the host's loops read again when their digest moved. A host without them (an older one) has none here; a refusal (no
    /// full access there) is kept as the group's words until the digest moves; a passing failure is asked again at the next pass. A
    /// failure here never ends the mirror.
    async fn fetch_loops(&self, id: &str, serial: u64, digest: Option<&str>) {
        let Some(digest) = digest else {
            if self.book().loops.remove(id).is_some() {
                self.0.stage.changed();
            }
            return;
        };
        if self.book().loops.get(id).and_then(|l| l.revision.as_deref()) == Some(digest) {
            return;
        }
        let next = match self.0.client.mirror_loops(id).await {
            Ok(value) => RemoteLoops::read(digest, &value),
            Err(error) if transient(&error) => return,
            Err(error) => RemoteLoops { revision: Some(digest.to_string()), error: Some(error.message()), ..RemoteLoops::default() },
        };
        {
            let mut book = self.book();
            if book.closing || !book.polls.get(id).is_some_and(|p| p.serial == serial) {
                return;
            }
            book.loops.insert(id.to_string(), next);
        }
        self.0.stage.changed();
    }

    /// MC-293: every connection's loops as last read, a group per computer (connected or not), in the client's order.
    pub fn remote_loops(&self) -> Vec<RemoteLoopGroup> {
        let connections = self.0.client.connections();
        let book = self.book();
        connections
            .into_iter()
            .filter_map(|c| {
                let loops = book.loops.get(&c.id)?.clone();
                let live = c.status == RemoteConnectionStatus::Connected
                    && book.polls.get(&c.id).is_some_and(|p| p.link.phase == "live" && !p.stop.is_set());
                Some(RemoteLoopGroup { connection_id: c.id.clone(), host_name: c.name.clone(), live, loops })
            })
            .collect()
    }

    /// MC-293: why nothing can be done to a computer's loops now (it is not connected); None when it can.
    fn loops_blocked(&self, connection_id: &str) -> Option<String> {
        let connection = self.0.client.connection(connection_id)?;
        (connection.status != RemoteConnectionStatus::Connected)
            .then(|| get_with("remote.mirror.error.disconnected", &[("host", &connection.name)]))
    }

    /// MC-293: an action on a computer's loop (or a draft or start in its shared workspace), taken there by its own rules; the host's
    /// answer. The loops are read again at once.
    pub async fn loop_action(
        &self,
        connection_id: &str,
        target: super::client::LoopTarget<'_>,
        verb: &str,
        body: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        if self.0.client.connection(connection_id).is_none() {
            return Err(get("remote.mirror.status.removed"));
        }
        if let Some(reason) = self.loops_blocked(connection_id) {
            return Err(reason);
        }
        let done = self.0.client.mirror_loop_action(connection_id, target, verb, body).await.map_err(|e| e.message());
        if verb != "draft" {
            let mut book = self.book();
            if let Some(loops) = book.loops.get_mut(connection_id) {
                loops.revision = None;
            }
            if let Some(poll) = book.polls.get_mut(connection_id) {
                poll.revision = None;
                poll.wake.store(true, Ordering::SeqCst);
            }
        }
        done
    }

    /// MC-293: one of a computer's loops' rounds.
    pub async fn loop_rounds(&self, connection_id: &str, loop_id: &str) -> Result<serde_json::Value, String> {
        if let Some(reason) = self.loops_blocked(connection_id) {
            return Err(reason);
        }
        self.0.client.mirror_loop_rounds(connection_id, loop_id).await.map_err(|e| e.message())
    }

    /// MC-293: the connected computers' bots this PC mirrors (their host panes are bots), in the state's order.
    pub fn remote_bots(&self) -> Vec<RemoteBot> {
        let snapshot = self.0.stage.snapshot();
        let book = self.book();
        snapshot
            .sessions()
            .iter()
            .filter_map(|s| {
                let mirror = s.mirror.as_ref()?;
                let handle = book.counts.get(s.id())?.bot.clone()?;
                Some(RemoteBot {
                    pane_id: s.id().to_string(),
                    connection_id: mirror.connection_id.clone(),
                    host_name: mirror.host_name.clone(),
                    handle,
                    title: s.title().to_string(),
                    status: s.status().to_string(),
                    workspace: snapshot.workspace(s.workspace_id()).map(|w| w.name().to_string()),
                })
            })
            .collect()
    }

    /// MC-293: the mirrored bot `@name@computer` names (the computer by its letters and digits, without case; the bot as its own name
    /// answers); None when no connected computer's mirrored pane is that bot.
    pub fn remote_bot(&self, address: &str) -> Option<RemoteBot> {
        let (name, computer) = remote_address(address)?;
        let key = computer_key(&computer);
        let wanted = mighty_core::model::PaneBot::key(&name);
        self.remote_bots().into_iter().find(|b| computer_key(&b.host_name) == key && mighty_core::model::PaneBot::key(&b.handle) == wanted)
    }

    /// MC-293: `ask_bot` to a computer's bot, asked there as its own agents ask it (a bot in a loop takes it as a note); the host's
    /// answer. Refused before anything goes when the computer is not connected.
    pub async fn ask_bot(&self, bot: &RemoteBot, prompt: &str) -> Result<serde_json::Value, String> {
        if let Some(reason) = self.loops_blocked(&bot.connection_id) {
            return Err(reason);
        }
        // MC-492: the ask's own id, so the same ask sent again (its answer lost) is asked there once.
        let target = format!("bot:{}:{}", bot.connection_id, mighty_core::model::PaneBot::key(&bot.handle));
        let send_id = self.send_id_for(&bot.connection_id, &target, crate::send_once::fingerprint(prompt, &[]));
        let answer = self.0.client.mirror_ask_bot(&bot.connection_id, &bot.handle, prompt, send_id.as_deref()).await;
        self.sent(&target, send_id.as_deref(), answered(&answer));
        let answer = answer.map_err(|e| e.message())?;
        self.wake(&bot.connection_id);
        Ok(answer)
    }

    /// MC-492: the send id for a send of `words` to `target` on the connection `connection_id`: None for a host that does not run one
    /// send once (an older one is never sent one); the unanswered send's when the same words go there again, else a new one.
    pub fn send_id_for(&self, connection_id: &str, target: &str, words: u64) -> Option<String> {
        let mut book = self.book();
        if !book.send_once.contains(connection_id) {
            return None;
        }
        Some(book.send_ids.take(target, words))
    }

    /// MC-492: the send `send_id` to `target` came back; `answered` when the host answered it (its outcome or its refusal), so its id
    /// is let go.
    fn sent(&self, target: &str, send_id: Option<&str>, answered: bool) {
        if let (Some(id), true) = (send_id, answered) {
            self.book().send_ids.answered(target, id);
        }
    }

    /// `MirrorPauseAsync`: one second while a pane of this connection runs or waits, or the user looks at one of its workspaces; five
    /// otherwise. A selection, a send or an answer wakes it at once.
    async fn pause(&self, id: &str, stop: &Stop, wake: &AtomicBool) {
        let snapshot = self.0.stage.snapshot();
        let watching = snapshot.active_workspace_id.as_deref().and_then(|w| snapshot.workspace(w)).and_then(connection_of) == Some(id);
        let live = watching || {
            let book = self.book();
            snapshot.sessions().iter().any(|s| {
                s.mirror.as_ref().is_some_and(|m| m.connection_id == id)
                    && (s.status() == "running" || book.counts.get(s.id()).is_some_and(|c| c.pending > 0))
            })
        };
        let (live_interval, idle_interval) = *lock(&self.0.intervals);
        let until = Instant::now() + if live { live_interval } else { idle_interval };
        while Instant::now() < until && !stop.is_set() {
            if wake.swap(false, Ordering::SeqCst) {
                return;
            }
            tokio::select! {
                () = stop.wait() => return,
                () = tokio::time::sleep(Duration::from_millis(50)) => {}
            }
        }
    }

    /// `ApplyMirrorState(id, state)`: the host's list read by poll `serial` laid over this PC's. Never saved. Nothing is laid over once
    /// that poll is no longer the connection's or was stopped (the connection removed or disconnected while the list was read): checked
    /// under the book inside the state's change, so a removal's taking away is never undone by a read that was under way.
    pub fn apply_state(&self, id: &str, serial: u64, state: &MirrorState) {
        let (mut gone, mut listed) = (vec![], vec![]);
        let changed = self.0.stage.change(&mut |snapshot| {
            {
                let book = self.book();
                let current = book.polls.get(id).is_some_and(|p| p.serial == serial && !p.stop.is_set());
                if book.closing || !current {
                    return None;
                }
            }
            let (next, g, l) = state_applied(snapshot, id, state);
            gone = g;
            listed = l;
            Some(next)
        });
        if !changed {
            return;
        }
        {
            let mut book = self.book();
            for (client_id, summary) in &listed {
                book.summary_revisions.insert(client_id.clone(), summary.revision.clone());
                let counts = book.counts.get(client_id).cloned().unwrap_or_default();
                // The rows themselves come with the detail; an emptied queue is empty at once.
                let queued_items = if summary.queued == 0 { Some(vec![]) } else { counts.queued_items.clone() };
                book.counts.insert(
                    client_id.clone(),
                    MirrorCounts {
                        pending: summary.pending,
                        queued: summary.queued,
                        branch: summary.branch.clone(),
                        bot: summary.bot.clone(),
                        queued_items,
                        ..counts
                    },
                );
            }
        }
        self.forget(&gone);
    }

    /// `FetchMirrorDetailsAsync`: the details this PC needs now: the panes of the workspace the user looks at and any pane waiting for an
    /// answer, each only when its revision moved since it was read, at most 16 a pass.
    async fn fetch_details(&self, id: &str, serial: u64, stop: &Stop) -> Result<(), ClientError> {
        let snapshot = self.0.stage.snapshot();
        let wanted: Vec<(String, String)> = {
            let book = self.book();
            let watching = snapshot.active_workspace_id.clone();
            snapshot
                .sessions()
                .iter()
                .filter_map(|s| {
                    let mirror = s.mirror.as_ref().filter(|m| m.connection_id == id)?;
                    let looked_at = Some(s.workspace_id()) == watching.as_deref() || book.counts.get(s.id()).is_some_and(|c| c.pending > 0);
                    let moved = book.summary_revisions.get(s.id()) != book.detail_revisions.get(s.id());
                    (looked_at && moved).then(|| (s.id().to_string(), mirror.host_session_id.clone()))
                })
                .take(protocol::MAXIMUM_DETAILS_PER_PASS)
                .collect()
        };
        for (pane_id, host_session_id) in wanted {
            if stop.is_set() {
                return Ok(());
            }
            match self.read_detail(id, &pane_id, &host_session_id).await {
                Ok(pane) => self.apply_detail(&pane_id, &pane),
                // Closed on the host between its list and this read: the list is read whole next time, which takes it away.
                Err(error) if refusal_status(&error).is_some_and(|s| s != 401) => {
                    let mut book = self.book();
                    if let Some(listed) = book.summary_revisions.get(&pane_id).cloned() {
                        book.detail_revisions.insert(pane_id.clone(), listed);
                    }
                    if let Some(poll) = book.polls.get_mut(id).filter(|p| p.serial == serial) {
                        poll.revision = None;
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// MC-53: a host pane's detail, asked as a delta on the entry window held of it when its host marks its windows, the delta laid
    /// over that window. A delta that does not lay over what is held (built on another window, or the count or the ids' hash the host
    /// gave differ from what came out) is read again whole.
    async fn read_detail(&self, id: &str, pane_id: &str, host_session_id: &str) -> Result<MirrorPane, ClientError> {
        let held = self.book().bodies.get(pane_id).cloned();
        let since = held.as_ref().map(|(revision, _)| revision.as_str());
        let (mut pane, mark) = self.0.client.mirror_detail_since(id, host_session_id, since).await?;
        if let Some(mark) = mark.as_ref().filter(|m| m.since.is_some()) {
            let laid = held
                .filter(|(revision, _)| mark.since.as_deref() == Some(revision.as_str()))
                .map(|(_, logs)| body_delta::apply(&logs, &pane.session.logs, mark.count))
                .filter(|logs| body_delta::verified(logs, mark));
            match laid {
                Some(logs) => pane.session.logs = logs,
                None => {
                    self.book().bodies.remove(pane_id);
                    let (whole, mark) = self.0.client.mirror_detail_since(id, host_session_id, None).await?;
                    self.hold_body(pane_id, &whole, mark.as_ref());
                    return Ok(whole);
                }
            }
        }
        self.hold_body(pane_id, &pane, mark.as_ref());
        Ok(pane)
    }

    /// MC-53: the window a detail left, held when its host marked it (and the mark describes it), else nothing held.
    fn hold_body(&self, pane_id: &str, pane: &MirrorPane, mark: Option<&BodyMark>) {
        let mut book = self.book();
        match mark.filter(|m| body_delta::verified(&pane.session.logs, m)) {
            Some(mark) => book.bodies.insert(pane_id.into(), (mark.revision.clone(), pane.session.logs.clone())),
            None => book.bodies.remove(pane_id),
        };
    }

    /// `ApplyMirrorDetail(paneId, pane)`: a host pane's detail laid over its pane here, its waiting requests as the pane's cards.
    pub fn apply_detail(&self, pane_id: &str, pane: &MirrorPane) {
        if self.book().closing {
            return;
        }
        let incoming: Vec<ToolPermissionRequest> = pane.session.permissions.iter().filter(|p| p.state == "pending").cloned().collect();
        let now = DateTimeOffset::now();
        let changed = self.0.stage.change(&mut |snapshot| {
            let at = snapshot.sessions().iter().position(|s| s.id() == pane_id && s.mirror.is_some())?;
            let mut next = snapshot.clone();
            let laid = support::apply(&pane.session, &next.sessions()[at], now);
            next.sessions_mut()[at] = Arc::new(laid);
            Some(next)
        });
        if !changed {
            return;
        }
        let (withdrawn, added) = {
            let mut book = self.book();
            let held = book.requests.get(pane_id).cloned().unwrap_or_default();
            let added: Vec<ToolPermissionRequest> = incoming
                .iter()
                .filter(|p| held.iter().all(|(h, _)| h.id != p.id))
                .map(|p| ToolPermissionRequest { run_id: pane_id.into(), ..p.clone() })
                .collect();
            let withdrawn: Vec<ToolPermissionRequest> = held
                .iter()
                .filter(|(h, _)| incoming.iter().all(|p| p.id != h.id))
                .map(|(h, _)| ToolPermissionRequest { state: "cancelled".into(), ..h.clone() })
                .collect();
            if incoming.is_empty() {
                book.requests.remove(pane_id);
            } else {
                let held =
                    incoming.iter().map(|p| (ToolPermissionRequest { run_id: pane_id.into(), ..p.clone() }, p.run_id.clone())).collect();
                book.requests.insert(pane_id.into(), held);
            }
            let counts = book.counts.get(pane_id).cloned().unwrap_or_default();
            book.counts.insert(
                pane_id.into(),
                MirrorCounts {
                    queued: pane.session.queued.len() as i64,
                    queued_items: Some(pane.session.queued.clone()),
                    queue_actions: pane.session.queue_actions.clone(),
                    branch: pane.session.branch.clone(),
                    base: pane.session.base.clone(),
                    ..counts
                },
            );
            book.detail_revisions.insert(pane_id.into(), pane.revision.clone());
            (withdrawn, added)
        };
        for request in withdrawn.into_iter().chain(added) {
            self.0.stage.permission(request);
        }
        self.0.stage.changed();
    }

    /// `ForgetMirrorPanes(panes)`: what this PC held of panes that left: their revisions, counts, and cards (withdrawn).
    fn forget(&self, panes: &[String]) {
        if panes.is_empty() {
            return;
        }
        let mut withdrawn = vec![];
        {
            let mut book = self.book();
            for id in panes {
                book.summary_revisions.remove(id);
                book.detail_revisions.remove(id);
                book.bodies.remove(id);
                book.counts.remove(id);
                if let Some(held) = book.requests.remove(id) {
                    withdrawn.extend(held.into_iter().map(|(h, _)| ToolPermissionRequest { state: "cancelled".into(), ..h }));
                }
            }
        }
        for request in withdrawn {
            self.0.stage.permission(request);
        }
    }

    /// `MirrorHostRun(paneId, requestId)`: the host's run id of a mirrored pane's waiting request.
    fn host_run(&self, pane_id: &str, request_id: &str) -> Option<String> {
        self.book().requests.get(pane_id)?.iter().find(|(h, _)| h.id == request_id).map(|(_, run)| run.clone())
    }

    /// `AnswerMirror(paneId, mirror, requestId, answer)`: an answer to a mirrored pane's request goes to its host without holding the
    /// caller; a failure is said ([`MirrorStage::failed`]).
    fn answer(&self, pane_id: String, request_id: String, answer: Answer) {
        let Some(mirror) = self.reference(&pane_id) else { return };
        let host_run = self.host_run(&pane_id, &request_id);
        let desk = self.clone();
        (self.0.spawn)(Box::pin(async move {
            let client = &desk.0.client;
            let (connection, host) = (mirror.connection_id.as_str(), mirror.host_session_id.as_str());
            let result = match host_run {
                None => Err(get("remote.error.notPendingPermission")),
                Some(run) => match answer {
                    Answer::Permission(allow) => client.mirror_permission(connection, host, &request_id, &run, allow, false).await,
                    Answer::Questions(answers) => client.mirror_answers(connection, host, &request_id, &run, answers).await,
                    Answer::Plan(decision) => client.mirror_plan(connection, host, &request_id, &run, &decision).await,
                }
                .map_err(|e| e.message()),
            };
            if let Err(words) = result {
                desk.0.stage.failed(&pane_id, &words);
            }
            desk.wake(connection);
        }));
    }

    /// `MirrorSubmitAsync(paneId, text, attachments)`: the composer's text and files as the host pane's next request (the host's word for
    /// what it did). A pane whose computer is not connected is refused before anything goes; a refusal is the host's words.
    pub async fn submit(&self, pane_id: &str, text: &str, attachments: Vec<RunAttachment>) -> Result<String, String> {
        let mirror = self.reference(pane_id).ok_or_else(|| get("remote.error.paneNotFound"))?;
        if let Some(reason) = self.blocked_reason(&mirror) {
            return Err(reason);
        }
        if text.trim().is_empty() && attachments.is_empty() {
            return Err(get("validation.run.badInput"));
        }
        // MC-492: the send's own id, so the same send sent again (its answer lost) runs there once.
        let target = format!("pane:{pane_id}");
        let send_id = self.send_id_for(&mirror.connection_id, &target, crate::send_once::with_files(text, &attachments));
        let sent =
            self.0.client.mirror_submit_once(&mirror.connection_id, &mirror.host_session_id, text, attachments, send_id.as_deref()).await;
        self.sent(&target, send_id.as_deref(), answered(&sent));
        let sent = sent.map_err(|e| e.message())?;
        self.wake(&mirror.connection_id);
        Ok(sent.outcome)
    }

    /// MC-49: ×, 바로 실행, 고치기 or ↑/↓ on a queued request of a mirrored pane, taken on its host by the host's own rules (the phone's
    /// queue actions): the host's word for what 바로 실행 did (`here`, `worktree`); `removed`, `edited`, `moved` for the others. A row
    /// whose words came cut is not edited. A pane whose computer is not
    /// connected, or whose host does not take the queue's actions (an older Mighty Code), is refused before anything goes; a refusal is
    /// the host's words. The row leaves this pane's queue at once, and the poll reads the host again.
    pub async fn queue_action(&self, pane_id: &str, item_id: &str, action: QueueAction) -> Result<String, String> {
        let mirror = self.reference(pane_id).ok_or_else(|| get("remote.error.paneNotFound"))?;
        if let Some(reason) = self.blocked_reason(&mirror) {
            return Err(reason);
        }
        let counts = self.counts(pane_id).unwrap_or_default();
        if !counts.takes(action.name()) {
            return Err(get("remote.mirror.error.unavailable"));
        }
        // A row whose words came cut is not the whole request: its edit would lose the rest.
        if matches!(action, QueueAction::Edit(_)) && counts.queued_items.iter().flatten().any(|q| q.id == item_id && q.cut) {
            return Err(get("queue.editRefused"));
        }
        let (connection, host) = (mirror.connection_id.as_str(), mirror.host_session_id.as_str());
        let client = &self.0.client;
        let done = match &action {
            QueueAction::Remove => client.mirror_queue_remove(connection, host, item_id).await.map(|()| "removed".to_string()),
            QueueAction::RunNow => client.mirror_queue_run_now(connection, host, item_id).await,
            QueueAction::Edit(text) => client.mirror_queue_edit(connection, host, item_id, text).await.map(|()| "edited".to_string()),
            QueueAction::Move(place) => client.mirror_queue_move(connection, host, item_id, place).await.map(|()| "moved".to_string()),
        };
        let done = done.map_err(|e| e.message());
        if done.is_ok() {
            let mut book = self.book();
            if let Some(held) = book.counts.get_mut(pane_id)
                && let Some(items) = held.queued_items.as_mut()
            {
                let before = items.len();
                *items = queue_acted(items, item_id, &action);
                held.queued = (held.queued - (before - items.len()) as i64).max(items.len() as i64);
            }
        }
        self.wake(connection);
        if done.is_ok() {
            self.0.stage.changed();
        }
        done
    }

    /// `MirrorStopAsync(mirror)`.
    pub async fn stop_pane(&self, mirror: &MirrorReference) -> Result<(), String> {
        let result = self.0.client.mirror_stop(&mirror.connection_id, &mirror.host_session_id).await.map_err(|e| e.message());
        self.wake(&mirror.connection_id);
        result
    }

    /// `CreateMirrorPaneAsync(workspaceId, kind, provider)`: a new agent pane on that computer, in the shared workspace; its id here once
    /// the next list shows it (None when it did not within five seconds).
    pub async fn create_pane(&self, workspace_id: &str, kind: &str, provider: &str) -> Result<Option<String>, String> {
        let snapshot = self.0.stage.snapshot();
        let remote =
            snapshot.workspace(workspace_id).and_then(mirror_of).cloned().ok_or_else(|| get("remote.workspace.error.notShared"))?;
        if kind != "claude" {
            return Err(get("remote.mirror.error.commandPane"));
        }
        let connection = remote.connection_id.clone().unwrap_or_default();
        let host_workspace = remote.workspace_id.clone().unwrap_or_default();
        let host_id = self.0.client.mirror_create_session(&connection, &host_workspace, provider).await.map_err(|e| e.message())?;
        {
            let mut book = self.book();
            if let Some(poll) = book.polls.get_mut(&connection) {
                poll.revision = None;
                poll.wake.store(true, Ordering::SeqCst);
            }
        }
        let client_id = support::client_id(&connection, &host_id);
        for _ in 0..50 {
            if self.0.stage.snapshot().session(&client_id).is_some() {
                return Ok(Some(client_id));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(None)
    }

    /// `CloseMirrorPaneAsync(paneId)`: closes the pane on that computer, as the phone's close does; it leaves here at once.
    pub async fn close_pane(&self, pane_id: &str) -> Result<(), String> {
        let mirror = self.reference(pane_id).ok_or_else(|| get("remote.error.paneNotFound"))?;
        self.0.client.mirror_close(&mirror.connection_id, &mirror.host_session_id).await.map_err(|e| e.message())?;
        self.0.stage.change(&mut |snapshot| {
            let mut next = snapshot.clone();
            next.sessions_mut().retain(|s| s.id() != pane_id);
            if next.active_session_id.as_deref() == Some(pane_id) {
                let active = next.active_workspace_id.clone();
                next.active_session_id =
                    next.sessions().iter().find(|s| Some(s.workspace_id()) == active.as_deref()).map(|s| s.id().to_string());
            }
            Some(next)
        });
        self.forget(&[pane_id.to_string()]);
        self.wake(&mirror.connection_id);
        self.0.stage.changed();
        Ok(())
    }

    /// `ConnectMirrorAsync(connectionId)`: the connection's mirror starts after a connect the user asked for (Settings' 보기 and 연결, the
    /// sidebar server's 연결), a host that lacks it opening as before.
    pub async fn connect(&self, connection_id: &str) -> Result<(), String> {
        self.0.client.refresh(connection_id).await.map_err(|e| e.message())?;
        self.start(connection_id);
        Ok(())
    }

    /// `StopMirrorPolls`: the app quits; every poll ends and no new one starts.
    pub fn dispose(&self) {
        let mut book = self.book();
        book.closing = true;
        for poll in book.polls.values() {
            poll.stop.stop();
        }
    }
}

/// The run service's door for mirrored panes (C# DesktopService.cs's `MirrorReference` checks).
impl MirrorRunner for MirrorDesk {
    fn submit(&self, session_id: String, text: String, attachments: Vec<RunAttachment>) -> BoxFuture<'_, RunResult<String>> {
        Box::pin(async move { MirrorDesk::submit(self, &session_id, &text, attachments).await.map_err(RunError::State) })
    }

    fn stop(&self, session_id: String) -> BoxFuture<'_, RunResult<()>> {
        Box::pin(async move {
            let Some(mirror) = self.reference(&session_id) else { return Ok(()) };
            self.stop_pane(&mirror).await.map_err(RunError::State)
        })
    }

    fn respond_to_tool_permission(&self, session_id: String, request_id: String, allow: bool) {
        self.answer(session_id, request_id, Answer::Permission(allow));
    }

    fn answer_questions(&self, session_id: String, request_id: String, answers: IndexMap<String, UserQuestionAnswer>) {
        self.answer(session_id, request_id, Answer::Questions(answers));
    }

    fn answer_plan(&self, session_id: String, request_id: String, decision: PlanDecision) {
        self.answer(session_id, request_id, Answer::Plan(decision));
    }

    fn looking_at(&self, workspace_id: &str) {
        self.wake_for(workspace_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MC-492: a send whose answer never came keeps its id for the same words sent again; once answered, or with other words, a send
    /// is a new request with a new id.
    #[test]
    fn an_unanswered_send_keeps_its_id_for_a_resend() {
        let mut ids = SendIds::default();
        let first = ids.take("pane:p", 1);
        assert_eq!(ids.take("pane:p", 1), first, "sent again before an answer: the same send");
        assert_ne!(ids.take("pane:q", 1), first, "another pane: another send");
        let other = ids.take("pane:p", 2);
        assert_ne!(other, first, "other words: a new request");
        ids.answered("pane:p", &first);
        assert_eq!(ids.take("pane:p", 2), other, "an answer to an older send lets go of nothing newer");
        ids.answered("pane:p", &other);
        assert_ne!(ids.take("pane:p", 2), other, "answered: the same words again are a new request");
    }

    /// MC-492: the same words a while after an unanswered send are the person asking again, a new request the host runs.
    #[test]
    fn the_same_words_later_are_a_new_request() {
        let mut ids = SendIds::default();
        let start = std::time::Instant::now();
        let first = ids.take_at("pane:p", 1, start);
        assert_eq!(ids.take_at("pane:p", 1, start + RESEND_WITHIN), first, "a resend in time: the same send");
        let later = ids.take_at("pane:p", 1, start + RESEND_WITHIN + std::time::Duration::from_secs(1));
        assert_ne!(later, first, "later: a new request");
    }

    /// MC-492: the host's refusal is an answer; a failure on the way may have lost one.
    #[test]
    fn only_a_lost_answer_keeps_the_id() {
        use crate::remote::transport::TransportError;
        assert!(answered(&Ok::<(), ClientError>(())));
        assert!(answered(&Err::<(), _>(ClientError::Message("not connected".into()))));
        assert!(!answered(&Err::<(), _>(ClientError::Transport(TransportError::Timeout("timed out".into())))));
    }
}
