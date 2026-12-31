//! The push hub (C# `MobilePushHub`, R\MobilePushHub.cs; plan §1.3): driven by the app's 250 ms tick, it reads the panes only when
//! something moved, bridges a run that started and ended between two reads as `running`, plans (`planner`), picks the recipients
//! (`recipients`), seals (`seal`) and sends (`transport`); nothing goes out while the remote is off. The m1 routes `/m1/push/register`,
//! `unregister` and `viewing` (W8-B's router) reach it. Best effort: failures are traced only, and never with a handle, a token, an
//! envelope or what a notification says. Owner: W8-A.
//!
//! Where C# subscribes to `DesktopService`'s events and keeps its own list of pending requests, the hub here is told by the app
//! ([`PushHub::changed`], [`PushHub::began`]) and reads the panes through a [`PushSource`] (src-tauri `mobile.rs` projects them with
//! [`crate::push::planner::project`] over the run service's pending requests, which already drops a pane's requests once it is gone).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, Weak};
use std::time::Duration;

use mighty_platform::{BoxFuture, HttpsSend};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::identity::{Identity, PushDevice, PushRegistrationResult, RotationSubscription};
use crate::push::changes::{CHANGES_WAIT_MS, RunChanges};
use crate::push::live_activity::{LIVE_ACTIVITY, LiveActivityBoard, LiveActivityUpdate};
use crate::push::message::{self, PushMessage, PushPermission};
use crate::push::planner::{Planner, PushPane};
use crate::push::progress::{self, LiveProgressMessage, LiveProgressPlanner, LiveProgressSnapshot};
use crate::push::recipients::{self, VIEWING_WINDOW, Viewing};
use crate::push::seal;
use crate::push::transport::{
    HttpPushTransport, LiveActivitySendRequest, PushOutcome, PushSendRequest, PushStatus, PushTransport, live_uri, send_uri,
};
use crate::push::widget::{self, WidgetSummary};

/// `MobilePushHub.MaximumRetryWait`: the longest single wait a relay's Retry-After can ask for; two retries bound a send to about a
/// minute.
pub const MAXIMUM_RETRY_WAIT: Duration = Duration::from_secs(30);
/// How long a phone's viewing record lasts.
pub const VIEWING: Duration = VIEWING_WINDOW;
/// The waits before the second and third attempt.
pub const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(8)];
/// The relay's own window: it takes `PUSH_MAX_SEND_PER_SERVER_ID` (120) sends per server in 10 minutes.
pub const SEND_WINDOW_MS: i64 = 600_000;
/// Live progress sends (each phone counts) allowed in one window, so the rest of the relay's 120 stays for alerts.
pub const PROGRESS_SEND_BUDGET: usize = 60;
/// Once this many sends of any kind went out in the window, live progress waits: approvals and results come first.
pub const PROGRESS_SEND_CEILING: usize = 90;
/// While a run is live the hub looks at the panes this often even when nothing was reported, so a held-back update and the
/// heartbeat still go out.
pub const PROGRESS_RECHECK_MS: i64 = 5_000;
/// MC-433: how long live updates reuse the widget summary they last carried (an alert always reads it afresh).
pub const WIDGET_REUSE_MS: i64 = 30_000;

/// What the hub reads at an observation (C#'s `MobilePushPane.Project` over `DesktopService`, and `SignInLost`).
pub trait PushSource {
    /// The panes as the planner sees them now.
    fn panes(&self) -> Vec<PushPane>;
    /// Whether the pane's sign-in was confirmed lost.
    fn sign_in_lost(&self, session_id: &str) -> bool;
}

type Wait = Arc<dyn Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync>;

/// The hub's seams (C#'s internal properties): the checks replace them.
#[derive(Clone)]
pub struct PushSeams {
    pub transport: Arc<dyn PushTransport>,
    /// Waits before the second and third attempt; a relay's Retry-After wins when longer, up to [`MAXIMUM_RETRY_WAIT`].
    pub retry_delays: Vec<Duration>,
    pub wait: Wait,
    /// Milliseconds since the epoch, for the views and the messages' time.
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// The relay pushes go through (the relay host's `RelayForPush`).
    pub relay: Arc<dyn Fn() -> String + Send + Sync>,
    /// Whether phone remote access is on (the relay host's applied settings).
    pub remote_on: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl PushSeams {
    /// The app's: pushes over `https`, 2 s and 8 s retries, the real clock and sleep.
    pub fn new(
        https: Arc<dyn HttpsSend>,
        relay: Arc<dyn Fn() -> String + Send + Sync>,
        remote_on: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> PushSeams {
        PushSeams {
            transport: Arc::new(HttpPushTransport::new(https)),
            retry_delays: RETRY_DELAYS.to_vec(),
            wait: Arc::new(|wait| Box::pin(tokio::time::sleep(wait))),
            clock: Arc::new(|| mighty_core::time::clock_now().timestamp_millis()),
            relay,
            remote_on,
        }
    }
}

struct Planning {
    planner: Planner,
    /// The panes last handed to the planner; None while phone remote access is off, so the next hand-off starts it over.
    last: Option<Vec<PushPane>>,
    /// Completed and failed alerts waiting for their run's changed files (MC-284), each with the time it goes out without them.
    held: Vec<(PushMessage, i64)>,
}

impl Planning {
    /// The held alerts whose pane's changes are known now (or can no longer come, or waited [`CHANGES_WAIT_MS`]), with them.
    fn release(&mut self, panes: &[PushPane], now: i64) -> Vec<PushMessage> {
        let mut released = vec![];
        self.held.retain(|(message, until)| {
            let pane = panes.iter().find(|pane| pane.session_id == message.session_id);
            if pane.is_some_and(|pane| pane.changes == RunChanges::Pending) && now < *until {
                return true;
            }
            let changes = pane.and_then(|pane| pane.changes.known().cloned());
            released.push(PushMessage { changes, ..message.clone() });
            false
        });
        released
    }
}

/// C# `MobilePushHub`: which phone wants what, which session each has on screen, and what to send.
pub struct PushHub {
    identity: Arc<Identity>,
    host_name: String,
    seams: RwLock<PushSeams>,
    viewing: Mutex<HashMap<String, Viewing>>,
    /// Panes whose run (or shell command) started since the last read: one that already ended is still pushed as a run.
    started: Mutex<HashSet<String>>,
    planning: Mutex<Planning>,
    /// Throttled Uber/KakaoMap live-progress transition planner.
    live_progress: Mutex<LiveProgressPlanner>,
    /// MC-287: this host's tasks as the iPhones' Live Activity shows them while the app is closed.
    live_activity: Mutex<LiveActivityBoard>,
    /// Phones whose relay holds no Live Activity token for them (none yet, or APNs said it ended): skipped until they register again.
    live_off: Mutex<HashSet<String>>,
    /// Send times in the relay's window: every send, and the live progress ones, for the progress budget.
    sends: Mutex<SendLog>,
    /// When live progress was last looked at (milliseconds since the epoch).
    progress_looked: std::sync::atomic::AtomicI64,
    /// Set when something a push depends on was reported; the panes are read again at the next observation.
    moved: AtomicBool,
    /// True once disposed: nothing is sent or tried again after that.
    stopping: watch::Sender<bool>,
    rotation: Mutex<Option<RotationSubscription>>,
    /// MC-433: the app's widget summary for the phones, and the one live updates last carried (when, what).
    widget: RwLock<Option<WidgetSummary>>,
    widget_read: Mutex<Option<(i64, Arc<Vec<String>>)>>,
    /// MC-571: the step and the steps code each session's last live update told of; the widget lists them too.
    told_steps: Mutex<HashMap<String, ToldStep>>,
}

type ToldStep = (Option<u32>, Option<u32>, Option<String>);

/// Whether a delivery is tried again when the relay cannot take it, and which budget its retries count against.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Retries {
    /// An alert: retried, counted in the relay's window.
    Alert,
    /// A live progress `stopped`: retried, counted against the progress budget too.
    Progress,
    /// A live progress update the next one replaces: not retried.
    None,
}

/// Send times within the relay's last [`SEND_WINDOW_MS`].
#[derive(Default)]
struct SendLog {
    all: std::collections::VecDeque<i64>,
    progress: std::collections::VecDeque<i64>,
}

impl SendLog {
    fn trim(&mut self, now: i64) {
        let since = now - SEND_WINDOW_MS;
        while self.all.front().is_some_and(|t| *t <= since) {
            self.all.pop_front();
        }
        while self.progress.front().is_some_and(|t| *t <= since) {
            self.progress.pop_front();
        }
    }

    fn record(&mut self, now: i64, count: usize, progress: bool) {
        for _ in 0..count {
            self.all.push_back(now);
            if progress {
                self.progress.push_back(now);
            }
        }
    }

    /// How many live progress updates may go out now to `phones` phones each.
    fn progress_room(&mut self, now: i64, phones: usize) -> usize {
        self.trim(now);
        let left = PROGRESS_SEND_BUDGET.saturating_sub(self.progress.len()).min(PROGRESS_SEND_CEILING.saturating_sub(self.all.len()));
        left / phones.max(1)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `key` as the id of its alert carries it: short enough for the phone's limit (300) with `resolved:` before it. `/m1/state`'s `waits`
/// (MC-582) names what waits by the same words.
pub fn wait_key(key: &str) -> String {
    key.chars().take(200).collect()
}

/// The id of an alert that waits under `key`.
fn wait_id(key: &str) -> String {
    format!("{}{}", message::WAIT_PREFIX, wait_key(key))
}

/// `ToString("yyyy-MM-dd'T'HH:mm:ss'Z'")` of a UTC time in milliseconds since the epoch.
pub fn at_text(ms: i64) -> String {
    let seconds = ms.div_euclid(1000);
    let (days, in_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", in_day / 3600, in_day / 60 % 60, in_day % 60)
}

impl PushHub {
    /// `new MobilePushHub(service, host, hostName)`: subscribed to the identity's rotation (a rotated key forgets every view, a
    /// revoked device its own).
    pub fn new(identity: Arc<Identity>, host_name: &str, seams: PushSeams) -> Arc<PushHub> {
        let started_ms = (seams.clock)();
        let hub = Arc::new(PushHub {
            identity: identity.clone(),
            host_name: host_name.into(),
            seams: RwLock::new(seams),
            viewing: Mutex::new(HashMap::new()),
            started: Mutex::new(HashSet::new()),
            planning: Mutex::new(Planning { planner: Planner::new(), last: None, held: vec![] }),
            live_progress: Mutex::new(LiveProgressPlanner::with_epoch(started_ms)),
            live_activity: Mutex::new(LiveActivityBoard::new()),
            live_off: Mutex::new(HashSet::new()),
            sends: Mutex::new(SendLog::default()),
            progress_looked: std::sync::atomic::AtomicI64::new(0),
            moved: AtomicBool::new(true),
            stopping: watch::channel(false).0,
            rotation: Mutex::new(None),
            widget: RwLock::new(None),
            widget_read: Mutex::new(None),
            told_steps: Mutex::new(HashMap::new()),
        });
        let weak: Weak<PushHub> = Arc::downgrade(&hub);
        let subscription = identity.on_rotated(move |device| {
            if let Some(hub) = weak.upgrade() {
                match device {
                    None => hub.forget_views(),
                    Some(device) => {
                        lock(&hub.viewing).remove(device);
                    }
                }
            }
        });
        *lock(&hub.rotation) = Some(subscription);
        hub
    }

    fn seams(&self) -> PushSeams {
        self.seams.read().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }

    /// MC-433: how the app reads the widget summary every alert and live update carries; None: they carry none.
    pub fn set_widget_summary(&self, summary: Option<WidgetSummary>) {
        *self.widget.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = summary;
        lock(&self.widget_read).take();
    }

    /// The widget summary's encodings, read off the async workers (it may read the usage ledger); a live update reuses one
    /// read in the last [`WIDGET_REUSE_MS`].
    async fn widget_summary(&self, now: i64, reuse: bool) -> Arc<Vec<String>> {
        let kept = lock(&self.widget_read).clone();
        if reuse
            && let Some((at, read)) = kept
            && (0..WIDGET_REUSE_MS).contains(&(now - at))
        {
            return read;
        }
        let Some(summary) = self.widget.read().unwrap_or_else(|poisoned| poisoned.into_inner()).clone() else {
            return Arc::new(vec![]);
        };
        let read = Arc::new(tokio::task::spawn_blocking(move || summary()).await.unwrap_or_default());
        *lock(&self.widget_read) = Some((now, read.clone()));
        read
    }

    /// Whether these live updates close a run or tell of another step than the last ones did.
    fn steps_moved(&self, messages: &[LiveProgressMessage]) -> bool {
        let mut told = lock(&self.told_steps);
        let mut moved = false;
        for message in messages {
            let progress = &message.progress;
            if progress.phase == progress::PHASE_STOPPED {
                told.remove(&message.session_id);
                moved = true;
                continue;
            }
            let step = (progress.step, progress.total, progress.steps.clone());
            if told.get(&message.session_id) != Some(&step) {
                told.insert(message.session_id.clone(), step);
                moved = true;
            }
        }
        moved
    }

    /// Replaces the seams (the checks).
    pub fn set_seams(&self, change: impl FnOnce(&mut PushSeams)) {
        change(&mut self.seams.write().unwrap_or_else(|poisoned| poisoned.into_inner()));
    }

    /// Whether an alert of the host's own would go out now: the hub runs and remote access is on.
    pub fn sends(&self) -> bool {
        !self.stopped() && (self.seams().remote_on)()
    }

    fn stopped(&self) -> bool {
        *self.stopping.borrow()
    }

    /// `Changed`: something a push may follow moved; the panes are read at the next [`PushHub::observe`].
    pub fn changed(&self) {
        self.moved.store(true, Ordering::SeqCst);
    }

    /// `Began`: a pane's run (or a shell's command) started: if it has ended by the next read, it is still pushed as a finished run.
    pub fn began(&self, session_id: &str) {
        lock(&self.started).insert(session_id.to_string());
        self.changed();
    }

    /// `Register(device, handle, kinds)` (`POST /m1/push/register`).
    pub fn register(&self, device: &str, handle: &str, kinds: &[String]) -> PushRegistrationResult {
        // A phone registers again when its Live Activity token changed: the relay may hold one for it now.
        lock(&self.live_off).remove(device);
        self.identity.set_push(device, handle, kinds)
    }

    /// `Unregister(device)` (`POST /m1/push/unregister`): false when the handle could not be cleared from the file (it is still there,
    /// and so is the view).
    pub fn unregister(&self, device: &str) -> bool {
        if !self.identity.clear_push(device, None) {
            return false;
        }
        lock(&self.viewing).remove(device);
        true
    }

    /// `View(device, sessionId)` (`POST /m1/push/viewing`): the phone shows that session now (None: none), for 45 s.
    pub fn viewing(&self, device: &str, session_id: Option<String>) {
        let mut viewing = lock(&self.viewing);
        match session_id {
            None => {
                viewing.remove(device);
            }
            Some(session_id) => {
                let until_ms = (self.seams().clock)() + VIEWING_WINDOW.as_millis() as i64;
                viewing.insert(device.to_string(), Viewing { session_id, until_ms });
            }
        }
    }

    /// The sessions each phone said is on its screen (C#'s `Viewing`).
    pub fn views(&self) -> HashMap<String, Viewing> {
        lock(&self.viewing).clone()
    }

    /// A rotation or revoke: every viewing record dropped (every phone pairs again, so none of them is looking at anything here).
    pub fn forget_views(&self) {
        lock(&self.viewing).clear();
    }

    /// `Observe` (the 250 ms tick): nothing while phone remote access is off; the panes read again only when something was reported
    /// since the last pass or a pane's sign-in changed; what to push sent off the caller's task (the handles it answers).
    pub fn observe(self: &Arc<Self>, source: &dyn PushSource) -> Vec<JoinHandle<()>> {
        if self.stopped() {
            return vec![];
        }
        if !(self.seams().remote_on)() {
            let mut planning = lock(&self.planning);
            planning.last = None;
            planning.held.clear();
            drop(planning);
            lock(&self.started).clear();
            lock(&self.live_progress).reset();
            lock(&self.live_activity).reset();
            self.changed();
            return vec![];
        }
        let (previous, holding) = {
            let planning = lock(&self.planning);
            (planning.last.clone(), !planning.held.is_empty())
        };
        let moved = self.moved.swap(false, Ordering::SeqCst);
        // A held alert's run may have had its last snapshot taken meanwhile, which no note reports: the panes are read again.
        if !moved
            && !holding
            && previous.as_ref().is_some_and(|panes| panes.iter().all(|pane| source.sign_in_lost(&pane.session_id) == pane.sign_in_lost))
        {
            return vec![];
        }
        let begun: HashSet<String> = std::mem::take(&mut *lock(&self.started));
        let panes = source.panes();
        let Some(previous) = previous.filter(|_| !begun.is_empty()) else { return self.push(&panes) };
        // A run that started and ended between two reads: handed on as running first, so the planner sees it end (the Mac sees every
        // change). Both hand-offs are this one read's, in order.
        let before: HashMap<&str, &str> = previous.iter().map(|p| (p.session_id.as_str(), p.status.as_str())).collect();
        let bridged: Vec<PushPane> = panes
            .iter()
            .map(|pane| {
                if begun.contains(&pane.session_id) && pane.status != "running" && before.get(pane.session_id.as_str()) != Some(&"running")
                {
                    PushPane { status: "running".into(), ..pane.clone() }
                } else {
                    pane.clone()
                }
            })
            .collect();
        if bridged == panes {
            return self.push(&panes);
        }
        let mut handles = self.push(&bridged);
        handles.extend(self.push(&panes));
        handles
    }

    /// `Push`: one hand-off — the first after phone remote access came on starts the planner over (what changed meanwhile is not
    /// pushed), the same panes again decide nothing, and what the planner decides is sealed per phone and sent off the caller's task.
    /// A completed or failed alert whose run's changed files are still being read is held until they are, at most
    /// [`CHANGES_WAIT_MS`] (MC-284); each hand-off lets go of the ones that are ready.
    pub fn push(self: &Arc<Self>, panes: &[PushPane]) -> Vec<JoinHandle<()>> {
        let seams = self.seams();
        let now = (seams.clock)();
        let (messages, resolved) = {
            let mut planning = lock(&self.planning);
            // Off or shut down, nothing goes out whatever the caller hands on.
            if self.stopped() || !(seams.remote_on)() {
                planning.last = None;
                planning.held.clear();
                return vec![];
            }
            let mut messages = planning.release(panes, now);
            if planning.last.as_deref() != Some(panes) {
                if planning.last.is_none() {
                    planning.planner.reset();
                }
                planning.last = Some(panes.to_vec());
                for message in planning.planner.observe(panes, &self.identity.host_id(), &self.host_name, &at_text(now)) {
                    let pending = matches!(message.kind.as_str(), message::COMPLETED | message::FAILED)
                        && panes.iter().any(|pane| pane.session_id == message.session_id && pane.changes == RunChanges::Pending);
                    if pending {
                        planning.held.push((message, now + CHANGES_WAIT_MS));
                    } else {
                        messages.push(message);
                    }
                }
            }
            (messages, planning.planner.take_resolved())
        };
        if messages.is_empty() && resolved.is_empty() {
            return vec![];
        }
        {
            let mut board = lock(&self.live_activity);
            for message in resolved.iter().chain(&messages) {
                board.alert(message, now);
            }
        }
        let live = self.send_live_activity(now, &seams);
        let hub = self.clone();
        let messages: Vec<PushMessage> = messages.into_iter().chain(resolved).collect();
        let mut handles = vec![tokio::spawn(async move { hub.send(messages, now, seams).await })];
        handles.extend(live);
        handles
    }

    /// Whether a completed or failed alert waits for its run's changed files: the panes should be read again although nothing was
    /// reported ([`PushHub::observe`]).
    pub fn holding(&self) -> bool {
        !lock(&self.planning).held.is_empty()
    }

    /// Whether live progress should be looked at although nothing was reported: a run is live and the last look is
    /// [`PROGRESS_RECHECK_MS`] old (a held-back update or the heartbeat may be due).
    pub fn progress_due(&self) -> bool {
        // A Live Activity update held back by its interval goes out at a later look too.
        if self.stopped() || !(lock(&self.live_progress).has_active() || lock(&self.live_activity).pending()) {
            return false;
        }
        let now = (self.seams().clock)();
        now - self.progress_looked.load(Ordering::SeqCst) >= PROGRESS_RECHECK_MS
    }

    /// Evaluates live session progress snapshots and emits throttled, collapsible encrypted `kind: "progress"` pushes, only to
    /// phones that registered `progress`, and only within [`PROGRESS_SEND_BUDGET`] (a `stopped` always goes).
    pub fn observe_progress(self: &Arc<Self>, snapshots: &[LiveProgressSnapshot]) -> Vec<JoinHandle<()>> {
        let seams = self.seams();
        if self.stopped() || !(seams.remote_on)() {
            lock(&self.live_progress).reset();
            lock(&self.live_activity).reset();
            return vec![];
        }
        let now = (seams.clock)();
        self.progress_looked.store(now, Ordering::SeqCst);
        let devices = self.identity.push_devices();
        let phones = devices.iter().filter(|d| recipients::wants_progress(d)).count();
        if phones == 0 {
            // Nobody asked: start over, so a phone that turns its card on later sees the runs that are live then.
            lock(&self.live_progress).reset();
            lock(&self.live_activity).reset();
            return vec![];
        }
        // A phone with a Live Activity takes its updates too: they come out of the same budget.
        let room = lock(&self.sends).progress_room(now, phones + self.live_phones(&devices).len());
        let host_id = self.identity.host_id();
        let messages = lock(&self.live_progress).observe_within(snapshots, &host_id, &self.host_name, now, &at_text(now), room);
        {
            let mut board = lock(&self.live_activity);
            for message in &messages {
                board.progress(message, now);
            }
        }
        let live = self.send_live_activity(now, &seams);
        if messages.is_empty() {
            return live.into_iter().collect();
        }
        lock(&self.sends).record(now, messages.len() * phones, true);
        let hub = self.clone();
        let mut handles = vec![tokio::spawn(async move { hub.send_progress(messages, now, seams).await })];
        handles.extend(live);
        handles
    }

    /// The phones to send the Live Activity to: those that registered it and whose relay did not say it holds no token for them.
    fn live_phones(&self, devices: &[PushDevice]) -> Vec<PushDevice> {
        let off = lock(&self.live_off);
        devices.iter().filter(|d| d.kinds.iter().any(|k| k == LIVE_ACTIVITY) && !off.contains(&d.device_id)).cloned().collect()
    }

    /// MC-287: sends the board to every Live Activity phone when it changed and its interval passed, and the progress budget has room
    /// for one more update per phone; otherwise it waits for a later look ([`PushHub::progress_due`]).
    fn send_live_activity(self: &Arc<Self>, now: i64, seams: &PushSeams) -> Option<JoinHandle<()>> {
        let phones = self.live_phones(&self.identity.push_devices());
        if phones.is_empty() || lock(&self.sends).progress_room(now, phones.len()) == 0 {
            return None;
        }
        let update = lock(&self.live_activity).take(now)?;
        lock(&self.sends).record(now, phones.len(), true);
        let hub = self.clone();
        let seams = seams.clone();
        Some(tokio::spawn(async move { hub.deliver_live(update, phones, seams).await }))
    }

    /// One Live Activity update to each phone, sealed for it; never tried again (the next update replaces it). A relay that holds no
    /// token for the phone (409), says the activity ended (410) or has no such route (404, an older relay) turns it off for that phone
    /// until it registers again; the phone's push handle stays whatever the relay answers.
    async fn deliver_live(self: Arc<Self>, update: LiveActivityUpdate, phones: Vec<PushDevice>, seams: PushSeams) {
        let Some(url) = live_uri(&(seams.relay)()) else { return };
        let host_token = self.identity.host_token().to_string();
        let server_id = self.identity.server_id();
        let mut deliveries = tokio::task::JoinSet::new();
        for device in phones {
            let Some(key) = seal::key(&device.token_hash, &device.device_id) else { continue };
            let Ok(payload) = seal::seal_live(&update.plaintext, &key, &device.handle, None) else { continue };
            let request = LiveActivitySendRequest {
                server_id: server_id.clone(),
                handle: device.handle.clone(),
                payload,
                timestamp: update.timestamp,
                stale_date: update.stale_date,
                priority: update.priority,
            };
            let (hub, url, token, seams) = (self.clone(), url.clone(), host_token.clone(), seams.clone());
            deliveries.spawn(async move {
                if hub.stopped() || !(seams.remote_on)() {
                    return;
                }
                let mut stopping = hub.stopping.subscribe();
                let outcome = tokio::select! {
                    outcome = seams.transport.send_live(request, url, token) => outcome,
                    _ = until_true(&mut stopping) => return,
                };
                match outcome {
                    Ok(outcome) if outcome.status == PushStatus::Sent => {}
                    Ok(outcome) if matches!(outcome.code, 404 | 409 | 410) => {
                        lock(&hub.live_off).insert(device.device_id.clone());
                    }
                    Ok(outcome) => eprintln!("mobile push: a Live Activity update was not taken ({})", outcome.code),
                    Err(error) => eprintln!("mobile push: a Live Activity update {}", crate::identity::error_kind(&error)),
                }
            });
        }
        while deliveries.join_next().await.is_some() {}
    }

    /// Sends a standalone host-level encrypted push alert (e.g. `kind = "budget"`, `session_id = "budget"`) to subscribed devices.
    /// Nothing takes it down but the person: one that waits for an answer is [`PushHub::ask_custom`]'s.
    pub fn send_custom(self: &Arc<Self>, kind: &str, title: &str, summary: &str, session_id: &str) -> Option<JoinHandle<()>> {
        self.send_host(kind, None, title, summary, session_id)
    }

    /// MC-580: a [`PushHub::send_custom`] alert that waits for an answer. `key` names what waits; [`PushHub::resolve_custom`] with
    /// the same key takes the alert down.
    pub fn ask_custom(self: &Arc<Self>, kind: &str, key: &str, title: &str, summary: &str, session_id: &str) -> Option<JoinHandle<()>> {
        self.send_host(kind, Some(wait_id(key)), title, summary, session_id)
    }

    /// MC-580: what [`PushHub::ask_custom`] asked under `key` no longer waits: answered here, on a phone or anywhere else, or gone.
    /// The hub remembers no keys, so this works after a restart too; a phone that shows no such alert does nothing.
    pub fn resolve_custom(self: &Arc<Self>, key: &str, session_id: &str) -> Option<JoinHandle<()>> {
        self.send_host(message::RESOLVED, Some(format!("{}:{}", message::RESOLVED, wait_id(key))), "", "", session_id)
    }

    /// `id` None: one of its own, from its kind and time.
    fn send_host(self: &Arc<Self>, kind: &str, id: Option<String>, title: &str, summary: &str, session_id: &str) -> Option<JoinHandle<()>> {
        if !self.sends() {
            return None;
        }
        let seams = self.seams();
        let now = (seams.clock)();
        let clip = |text: &str, limit: usize| -> String { text.chars().take(limit).collect() };
        let permission = (kind == message::PERMISSION).then(|| PushPermission {
            request_id: String::new(),
            run_id: String::new(),
            buttons: message::BUTTONS_NONE.to_string(),
        });
        let msg = PushMessage {
            v: 1,
            id: id.unwrap_or_else(|| format!("host:{kind}:{now}")),
            kind: kind.to_string(),
            host_id: self.identity.host_id(),
            host_name: clip(&self.host_name, 80),
            workspace: String::new(),
            title: clip(title, 80),
            summary: clip(summary, 200),
            session_id: clip(session_id, 128),
            permission,
            ask: None,
            changes: None,
            at: at_text(now),
        };
        let hub = self.clone();
        Some(tokio::spawn(async move { hub.send(vec![msg], now, seams).await }))
    }

    async fn send(self: Arc<Self>, messages: Vec<PushMessage>, now: i64, seams: PushSeams) {
        let devices = self.identity.push_devices();
        if devices.is_empty() {
            return;
        }
        let Some(url) = send_uri(&(seams.relay)()) else {
            eprintln!("mobile push: no relay to send through");
            return;
        };
        let host_token = self.identity.host_token();
        let server_id = self.identity.server_id();
        let seen = {
            let mut viewing = lock(&self.viewing);
            viewing.retain(|_, view| view.until_ms > now);
            viewing.clone()
        };
        let summary = self.widget_summary(now, false).await;
        let mut deliveries = tokio::task::JoinSet::new();
        for message in &messages {
            let Some(plaintext) = message.encoded_for_push() else {
                eprintln!("mobile push: {} is too large even without its summary; skipped", message.id);
                continue;
            };
            let plaintext = widget::with_widget(plaintext, &summary);
            for device in recipients::targets(message, &devices, &seen, now) {
                let Some(key) = seal::key(&device.token_hash, &device.device_id) else {
                    eprintln!("mobile push: {} could not be sealed for a phone; skipped", message.id);
                    continue;
                };
                let Ok(payload) = seal::seal(&plaintext, &key, &device.handle, None) else { continue };
                lock(&self.sends).record(now, 1, false);
                let request = PushSendRequest { server_id: server_id.clone(), handle: device.handle.clone(), payload };
                let (hub, url, token, device_id, message_id, seams) =
                    (self.clone(), url.clone(), host_token.to_string(), device.device_id.clone(), message.id.clone(), seams.clone());
                deliveries.spawn(async move { hub.deliver(request, None, url, token, device_id, message_id, seams, Retries::Alert).await });
            }
        }
        while deliveries.join_next().await.is_some() {}
    }

    async fn send_progress(self: Arc<Self>, messages: Vec<LiveProgressMessage>, now: i64, seams: PushSeams) {
        let devices = self.identity.push_devices();
        if devices.is_empty() {
            return;
        }
        let Some(url) = send_uri(&(seams.relay)()) else {
            return;
        };
        let host_token = self.identity.host_token();
        let server_id = self.identity.server_id();
        let seen = {
            let mut viewing = lock(&self.viewing);
            viewing.retain(|_, view| view.until_ms > now);
            viewing.clone()
        };
        // A `stopped` closes a run: the summary it carries is read afresh, as an alert's is, or a phone with the app closed
        // keeps counting the run that just ended.
        // So is one that tells of a new step, or the widget's row stays behind the card's until the next update.
        let moved = self.steps_moved(&messages);
        let summary = self.widget_summary(now, !moved).await;
        let mut deliveries = tokio::task::JoinSet::new();
        for message in &messages {
            let Some(plaintext) = message.encoded_for_push() else {
                continue;
            };
            let plaintext = widget::with_widget(plaintext, &summary);
            // A live update the next one replaces is not tried again; a `stopped` is, as it closes the card.
            let retries = if message.progress.phase == "stopped" { Retries::Progress } else { Retries::None };
            for device in recipients::progress_targets(&message.session_id, &devices, &seen, now) {
                let Some(key) = seal::key(&device.token_hash, &device.device_id) else {
                    continue;
                };
                let Ok(payload) = seal::seal(&plaintext, &key, &device.handle, None) else { continue };
                let collapse = progress::scoped_collapse_key(&key, &device.handle, &message.session_id);
                let request = PushSendRequest { server_id: server_id.clone(), handle: device.handle.clone(), payload };
                let (hub, collapse, url, token, device_id, message_id, seams) = (
                    self.clone(),
                    Some(collapse),
                    url.clone(),
                    host_token.to_string(),
                    device.device_id.clone(),
                    message.id.clone(),
                    seams.clone(),
                );
                deliveries.spawn(async move { hub.deliver(request, collapse, url, token, device_id, message_id, seams, retries).await });
            }
        }
        while deliveries.join_next().await.is_some() {}
    }

    /// One phone's delivery: two retries (2 s, 8 s; a longer Retry-After wins up to 30 s), an exception a retry, a refusal the end,
    /// "gone" forgetting only the handle sent to, and switching off or closing stopping it without a retry. Every retry is a send
    /// in the relay's window, so it is counted there too (a live progress one against the progress budget as well).
    #[allow(clippy::too_many_arguments)]
    async fn deliver(
        &self,
        request: PushSendRequest,
        collapse_key: Option<String>,
        url: String,
        host_token: String,
        device_id: String,
        message_id: String,
        seams: PushSeams,
        retries: Retries,
    ) {
        let mut waits: std::collections::VecDeque<Duration> =
            if retries == Retries::None { Default::default() } else { seams.retry_delays.iter().copied().collect() };
        let mut stopping = self.stopping.subscribe();
        loop {
            // Switched off or closing meanwhile: nothing more goes out.
            if self.stopped() || !(seams.remote_on)() {
                return;
            }
            let send = seams.transport.send_with_collapse(request.clone(), collapse_key.clone(), url.clone(), host_token.clone());
            let outcome: PushOutcome = tokio::select! {
                outcome = send => outcome.unwrap_or_else(|error| {
                    eprintln!("mobile push: {message_id} {}", crate::identity::error_kind(&error));
                    PushOutcome::new(PushStatus::Retry)
                }),
                _ = until_true(&mut stopping) => return,
            };
            match outcome.status {
                PushStatus::Sent => return,
                PushStatus::Gone => {
                    // Only the handle that was sent to: one the phone registered since stays.
                    if self.identity.clear_push(&device_id, Some(&request.handle)) {
                        eprintln!("mobile push: {message_id} the relay no longer knows a phone's handle; dropped it");
                    } else {
                        eprintln!("mobile push: {message_id} the relay no longer knows a phone's handle, which could not be forgotten");
                    }
                    return;
                }
                PushStatus::Failed => {
                    eprintln!("mobile push: {message_id} refused by the relay ({})", outcome.code);
                    return;
                }
                PushStatus::Retry => {
                    let Some(mut wait) = waits.pop_front() else {
                        eprintln!("mobile push: {message_id} the relay could not take it; gave up");
                        return;
                    };
                    if self.stopped() || !(seams.remote_on)() {
                        return;
                    }
                    lock(&self.sends).record((seams.clock)(), 1, retries == Retries::Progress);
                    if let Some(asked) = outcome.retry_after.filter(|asked| *asked > wait) {
                        wait = asked;
                    }
                    wait = wait.min(MAXIMUM_RETRY_WAIT);
                    if wait.is_zero() {
                        continue;
                    }
                    tokio::select! {
                        _ = (seams.wait)(wait) => {}
                        _ = until_true(&mut stopping) => return,
                    }
                }
            }
        }
    }

    /// `Dispose`: nothing is planned, sent or tried again from here on; a send under way is cancelled. Idempotent.
    pub fn dispose(&self) {
        self.stopping.send_replace(true);
        lock(&self.rotation).take();
    }
}

/// Waits until the flag reads true (or its sender is gone); the borrow it takes ends before this returns, so a `select!` over it stays
/// `Send`.
async fn until_true(flag: &mut watch::Receiver<bool>) {
    let _ = flag.wait_for(|set| *set).await;
}
