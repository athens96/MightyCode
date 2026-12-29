//! MC-32: schedules and event triggers that start agent work on their own, while the app is open.
//!
//! - **Jobs**: each local workspace's schedules and triggers from the app's settings (`store`, always trusted: the person typed
//!   them) and from `.mighty.yaml` / `.mighty.local.yaml` (`schedules:`, `triggers:`; they run only once that configuration is
//!   approved, the same trust as its other keys). They are read at the start, after a change in settings or an approval, and again
//!   at most every [`RELOAD`] when the scheduler wakes.
//! - **The scheduler** ([`scheduler`]): one task that sleeps until the next fire (`mighty_core::automation::plan`), woken early by a
//!   change or the computer's resume, never a polling loop. At the start it finds the fires a closed app missed and applies each
//!   schedule's `catchUp` (default `once`: the most recent missed fire runs once). While the app is closed nothing fires (the
//!   background daemon, MC-3, keeps runs going but cannot start one), unless 앱이 꺼져 있어도 예약·트리거 실행 is on ([`wake`], MC-39): then
//!   the OS starts the app without a window at the next fire (MC-103: or the triggers' next look), and it quits once idle; otherwise a missed fire runs (or is skipped)
//!   at the next start.
//! - **Triggers** ([`triggers`]): GitHub (`gh api` with ETags) and Linear (the MC-31 tracker) looked at every 5 minutes at most, only
//!   for workspaces that have one, backing off while idle or offline; standing orders (a shell check every few minutes that wakes the
//!   agent only when its output changes, at most its daily cap); the signed webhook listener on 127.0.0.1 ([`webhook`]), its body
//!   read by a preset and a map (MC-98); and MC-98's MCP polling, a tool of one of the person's MCP servers called every few minutes
//!   (mcp_client.rs) and its items compared with the last look's.
//! - **A fire** ([`fire`]): MC-455: the daily budget only warned about (the run goes on), then a fresh pane (in
//!   its own worktree when asked) or the named pane of a heartbeat, and the prompt sent through the composer's own path. Its record
//!   follows the pane's events on the MC-9 bus: its state, its cost from the ledger, a pull request link it printed. A pane that
//!   waits for an approval or an answer is told to the phone and the OS at once; the rest goes into the day's digest. Every fire,
//!   skip, wait and end is an `automation.*` event on the bus.
//! - MC-99: a trigger's action may `develop` (a worktree of its own and a pull request), `run` one command or skill, or `emit`
//!   another event; its `policy` ([`policy`]) asks the person first, acts once per subject, keeps to its concurrency, cooldown and
//!   daily cap, and says in the event inbox why it skipped or waits.

pub mod chain;
pub mod checks;
pub mod fire;
pub mod folder;
pub mod github;
pub mod pause;
pub mod pipeline;
pub mod policy;
pub mod precheck;
pub mod store;
pub mod triggers;
pub mod wake;
pub mod web;
pub mod webhook;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use mighty_core::automation::plan::{self, Due, Slot};
use mighty_core::automation::records::{History, RunRecord};
use mighty_core::automation::recurrence::{LocalZone, Recurrence};
use mighty_core::automation::spec::{Action, ScheduleSpec, TriggerSource, TriggerSpec};
use mighty_core::control::events::{AutomationNote, EventBody, PaneRef};
use mighty_core::locale::Locale;
use mighty_core::model::{PaneBot, Workspace};

use crate::host::Host;

/// How often the jobs are read again at most, when the scheduler wakes (a `.mighty.yaml` edited outside the app).
pub const RELOAD: Duration = Duration::from_secs(30 * 60);

/// Where a job is defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    App,
    Yaml,
}

impl Origin {
    pub fn name(self) -> &'static str {
        match self {
            Origin::App => "app",
            Origin::Yaml => "yaml",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Schedule(ScheduleSpec),
    Trigger(TriggerSpec),
}

/// A schedule or trigger of one workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub key: String,
    pub workspace: String,
    pub workspace_name: String,
    pub workspace_path: String,
    pub origin: Origin,
    /// Always for the app's own; a `.mighty.yaml` job once its configuration is approved.
    pub approved: bool,
    pub item: Item,
    /// Why it cannot run (a bad cron line, an unknown agent).
    pub error: Option<String>,
}

impl Job {
    pub fn key_of(workspace: &str, origin: Origin, trigger: bool, name: &str) -> String {
        format!("{workspace}:{}:{}:{name}", origin.name(), if trigger { "t" } else { "s" })
    }

    pub fn name(&self) -> &str {
        match &self.item {
            Item::Schedule(s) => &s.name,
            Item::Trigger(t) => &t.name,
        }
    }

    pub fn action(&self) -> &Action {
        match &self.item {
            Item::Schedule(s) => &s.action,
            Item::Trigger(t) => &t.action,
        }
    }

    pub fn enabled(&self) -> bool {
        match &self.item {
            Item::Schedule(s) => s.enabled,
            Item::Trigger(t) => t.enabled,
        }
    }

    /// `schedule`, or the trigger's kind.
    pub fn kind(&self) -> &'static str {
        match &self.item {
            Item::Schedule(_) => "schedule",
            Item::Trigger(t) => t.on.kind(),
        }
    }

    pub fn runnable(&self) -> bool {
        self.approved && self.error.is_none() && self.enabled()
    }

    /// Whether `record` is a run of this job: its workspace, origin and name and its kind too (MC-440/442/445: a schedule and a
    /// trigger of the same name are two jobs, as `retry_target` tells them apart).
    pub fn is_run(&self, record: &RunRecord) -> bool {
        self.workspace == record.workspace
            && self.origin.name() == record.origin
            && self.name() == record.name
            && self.kind() == record.kind
    }

    /// What the history keeps of the job.
    pub fn reference(&self) -> mighty_core::automation::engine::JobRef {
        mighty_core::automation::engine::JobRef {
            key: self.key.clone(),
            workspace: self.workspace.clone(),
            workspace_name: self.workspace_name.clone(),
            name: self.name().to_string(),
            origin: self.origin.name().to_string(),
            kind: self.kind().to_string(),
        }
    }

    pub fn recurrence(&self) -> Option<Recurrence> {
        match &self.item {
            Item::Schedule(s) => Recurrence::parse(s.cron.as_deref(), s.rrule.as_deref()).ok(),
            Item::Trigger(_) => None,
        }
    }
}

/// A workspace's `.mighty.yaml` as the jobs list shows it: its hash and whether it is approved, or why it could not be read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct YamlStatus {
    pub hash: String,
    pub approved: bool,
    pub error: Option<String>,
    pub has_jobs: bool,
}

#[derive(Default)]
struct Defs {
    jobs: Vec<Job>,
    yaml: HashMap<String, YamlStatus>,
    loaded: Option<Instant>,
}

#[derive(Default)]
struct Automation {
    started: AtomicBool,
    defs: Mutex<Defs>,
    settings: Mutex<store::Settings>,
    state: Mutex<store::State>,
    history: Mutex<History>,
    wake: tokio::sync::Notify,
    /// Records whose prompt was queued behind a running request: their pane's next run is theirs.
    awaiting_start: Mutex<HashSet<String>>,
    /// MC-154: the records an earlier app left unsettled: one of them is a pane's only when none of this app's is (a run the daemon kept).
    left: Mutex<HashSet<String>>,
    /// MC-154: the records whose run ended, until they are settled: the pane's next run is the next one's.
    ending: Mutex<HashSet<String>>,
    /// What the last action of the jobs box said.
    message: Mutex<Option<String>>,
    resume: Mutex<Option<mighty_platform::net::Subscription>>,
}

fn automation() -> &'static Automation {
    static AUTOMATION: OnceLock<Automation> = OnceLock::new();
    AUTOMATION.get_or_init(Automation::default)
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

fn redraw(host: &Host) {
    crate::native::touch(host, crate::settings::SURFACE);
}

/// The record state's word (`완료`, `실패`, `건너뜀`, …).
pub fn state_word(locale: &Locale, state: &str) -> String {
    locale.get(match state {
        "running" => "automation.state.running",
        "blocked" => "automation.state.blocked",
        "done" => "automation.state.done",
        "failed" => "automation.state.failed",
        "stopped" => "automation.state.stopped",
        _ => "automation.state.skipped",
    })
}

// ── start and stop ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Reads the files, then starts the scheduler, the watches and (when on) the listener; not in a smoke.
pub fn start(host: &Arc<Host>, platform: &mighty_platform::Platform) {
    if host.smoke.is_some() || automation().started.swap(true, Ordering::SeqCst) {
        return;
    }
    *lock(&automation().settings) = store::load_settings(&host.data_dir);
    *lock(&automation().state) = store::load_state(&host.data_dir);
    let history = History::load(&store::history_path(&host.data_dir));
    *lock(&automation().left) = history.records.iter().filter(|r| !r.state.finished()).map(|r| r.id.clone()).collect();
    *lock(&automation().history) = history;
    // MC-39's record read here, so Settings draws from memory.
    let _ = wake::record(host);
    // The computer woke: fires due while it slept are looked for now.
    let subscription = platform.network.on_resume(mighty_platform::net::NetworkCallback::new(|| automation().wake.notify_one()));
    if let Ok(subscription) = subscription {
        *lock(&automation().resume) = Some(subscription);
    }
    follow_bus(host);
    let weak = Arc::downgrade(host);
    tauri::async_runtime::spawn(scheduler(weak));
    // MC-39: a server the OS started for schedules quits once idle.
    wake::watch_idle(host);
}

/// The quit, before the running work is let go of (the daemon's keeps running): what its bots go on writing is not the person's.
pub fn before_shutdown(host: &Host) {
    if automation().started.load(Ordering::SeqCst) {
        folder::note_running_bots(host);
    }
}

/// Whether the jobs were read since the start.
pub(crate) fn jobs_read() -> bool {
    lock(&automation().defs).loaded.is_some()
}

/// The app quits: the watches and the listener stop (the files are already saved).
pub fn shutdown(host: &Host) {
    // MC-103: what the watched folders hold, for the next start to compare.
    if automation().started.load(Ordering::SeqCst) {
        folder::keep_baselines(host);
    }
    triggers::stop_all();
    lock(&automation().resume).take();
    // MC-39: the OS wake-up left right for the next fire (only when on, or when one is still registered).
    if automation().started.load(Ordering::SeqCst) {
        wake::at_quit(host);
    }
}

// ── the jobs ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn validated_schedule(spec: &ScheduleSpec) -> Option<String> {
    spec.validate(&mighty_core::wire::PROVIDERS).err()
}

fn validated_trigger(spec: &TriggerSpec) -> Option<String> {
    spec.validate(&mighty_core::wire::PROVIDERS).err()
}

/// Every local workspace's jobs read again; the watches and the listener follow, and the scheduler re-plans.
pub async fn reload(host: &Arc<Host>) {
    let workspaces: Vec<Workspace> = {
        let view = host.view();
        view.snapshot.workspaces().iter().filter(|w| w.remote.is_none() && !w.path().is_empty()).cloned().collect()
    };
    let settings = lock(&automation().settings).clone();
    let mut jobs = vec![];
    let mut yaml = HashMap::new();
    for workspace in &workspaces {
        let job = |origin: Origin, approved: bool, item: Item, error: Option<String>| {
            let trigger = matches!(item, Item::Trigger(_));
            let name = match &item {
                Item::Schedule(s) => s.name.clone(),
                Item::Trigger(t) => t.name.clone(),
            };
            Job {
                key: Job::key_of(workspace.id(), origin, trigger, &name),
                workspace: workspace.id().to_string(),
                workspace_name: workspace.name().to_string(),
                workspace_path: workspace.path().to_string(),
                origin,
                approved,
                item,
                error,
            }
        };
        if let Some(own) = settings.workspaces.get(workspace.id()) {
            for spec in &own.schedules {
                jobs.push(job(Origin::App, true, Item::Schedule(spec.clone()), validated_schedule(spec)));
            }
            for spec in &own.triggers {
                jobs.push(job(Origin::App, true, Item::Trigger(spec.clone()), validated_trigger(spec)));
            }
        }
        match crate::repo_tasks::load_workspace_config(host, workspace).await {
            Ok(Some(status)) => {
                let config = &status.loaded.config;
                let has_jobs = !config.schedules.is_empty() || !config.triggers.is_empty();
                for spec in config.schedules.values() {
                    jobs.push(job(Origin::Yaml, status.approved, Item::Schedule(spec.clone()), None));
                }
                for spec in config.triggers.values() {
                    jobs.push(job(Origin::Yaml, status.approved, Item::Trigger(spec.clone()), None));
                }
                if has_jobs {
                    let entry = YamlStatus { hash: status.loaded.content_hash.clone(), approved: status.approved, error: None, has_jobs };
                    yaml.insert(workspace.id().to_string(), entry);
                }
            }
            Ok(None) => {}
            Err(error) => {
                yaml.insert(workspace.id().to_string(), YamlStatus { error: Some(error), ..YamlStatus::default() });
            }
        }
    }
    {
        let mut defs = lock(&automation().defs);
        *defs = Defs { jobs, yaml, loaded: Some(Instant::now()) };
    }
    triggers::sync(host).await;
    // MC-99: what waited for a run (or across a restart) may start now.
    policy::drain_all(host);
    automation().wake.notify_one();
    redraw(host);
}

/// The jobs box asks: read again on a task when the last read is over two minutes old (a workspace added since, a file edited).
pub fn refresh_if_stale(host: &Arc<Host>) {
    let stale = {
        let mut defs = lock(&automation().defs);
        let stale = defs.loaded.is_some_and(|at| at.elapsed() > Duration::from_secs(120));
        if stale {
            defs.loaded = Some(Instant::now());
        }
        stale
    };
    if stale {
        let host = host.clone();
        tauri::async_runtime::spawn(async move { reload(&host).await });
    }
}

/// The jobs as last read.
pub fn jobs() -> Vec<Job> {
    lock(&automation().defs).jobs.clone()
}

pub fn job(key: &str) -> Option<Job> {
    lock(&automation().defs).jobs.iter().find(|j| j.key == key).cloned()
}

pub fn yaml_status(workspace: &str) -> Option<YamlStatus> {
    lock(&automation().defs).yaml.get(workspace).cloned()
}

pub fn listener_settings() -> store::Listener {
    lock(&automation().settings).listener
}

fn save_settings(host: &Arc<Host>) {
    if !host.writes() {
        return;
    }
    let settings = lock(&automation().settings).clone();
    let dir = host.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || store::save_settings(&dir, &settings));
}

/// Settings changed: saved, and the jobs read again.
pub(crate) fn settings_changed(host: &Arc<Host>) {
    save_settings(host);
    let host = host.clone();
    tauri::async_runtime::spawn(async move { reload(&host).await });
}

/// Adds or replaces (by `replacing`, else by name) one of the app's own schedules.
pub fn put_schedule(host: &Arc<Host>, workspace: &str, replacing: Option<&str>, spec: ScheduleSpec) -> Result<(), String> {
    if let Some(error) = validated_schedule(&spec) {
        return Err(error);
    }
    {
        let mut settings = lock(&automation().settings);
        let own = settings.workspaces.entry(workspace.to_string()).or_default();
        let old = replacing.unwrap_or(&spec.name).to_string();
        if old != spec.name && own.schedules.iter().any(|s| s.name == spec.name) {
            return Err(host.locale.get("automation.form.duplicate"));
        }
        let full = own.schedules.len() >= mighty_core::automation::spec::MAX_SCHEDULES;
        match own.schedules.iter_mut().find(|s| s.name == old) {
            Some(existing) => *existing = spec,
            None if full => return Err(host.locale.get("automation.form.full")),
            None => own.schedules.push(spec),
        }
    }
    settings_changed(host);
    Ok(())
}

/// Adds or replaces one of the app's own triggers.
pub fn put_trigger(host: &Arc<Host>, workspace: &str, replacing: Option<&str>, spec: TriggerSpec) -> Result<(), String> {
    if let Some(error) = validated_trigger(&spec) {
        return Err(error);
    }
    let name = spec.name.clone();
    {
        let mut settings = lock(&automation().settings);
        let own = settings.workspaces.entry(workspace.to_string()).or_default();
        let old = replacing.unwrap_or(&spec.name).to_string();
        if old != spec.name && own.triggers.iter().any(|t| t.name == spec.name) {
            return Err(host.locale.get("automation.form.duplicate"));
        }
        let full = own.triggers.len() >= mighty_core::automation::spec::MAX_TRIGGERS;
        match own.triggers.iter_mut().find(|t| t.name == old) {
            Some(existing) => *existing = spec,
            None if full => return Err(host.locale.get("automation.form.full")),
            None => own.triggers.push(spec),
        }
    }
    rearm(host, workspace, &name);
    settings_changed(host);
    Ok(())
}

/// MC-140: one of the app's own triggers, saved or turned on, counts its starts anew.
fn rearm(host: &Host, workspace: &str, name: &str) {
    let key = Job::key_of(workspace, Origin::App, true, name);
    let known = with_state(|s| s.policy.get_mut(&key).map(mighty_core::automation::policy::PolicyState::rearm).is_some());
    if known {
        save_state(host);
    }
}

/// Removes one of the app's own jobs.
pub fn remove_own(host: &Arc<Host>, workspace: &str, trigger: bool, name: &str) {
    {
        let mut settings = lock(&automation().settings);
        if let Some(own) = settings.workspaces.get_mut(workspace) {
            if trigger {
                own.triggers.retain(|t| t.name != name);
            } else {
                own.schedules.retain(|s| s.name != name);
            }
        }
    }
    settings_changed(host);
}

/// Turns one of the app's own jobs on or off.
pub fn set_enabled(host: &Arc<Host>, workspace: &str, trigger: bool, name: &str, on: bool) {
    turn(workspace, trigger, name, on);
    if trigger && on {
        rearm(host, workspace, name);
    }
    settings_changed(host);
}

/// The job on or off in the settings, and (MC-144) in the jobs as last read: whoever asks before they are read again (a fire due now,
/// the bot home) sees it.
fn turn(workspace: &str, trigger: bool, name: &str, on: bool) {
    {
        let mut settings = lock(&automation().settings);
        if let Some(own) = settings.workspaces.get_mut(workspace) {
            if trigger {
                own.triggers.iter_mut().filter(|t| t.name == name).for_each(|t| t.enabled = on);
            } else {
                own.schedules.iter_mut().filter(|s| s.name == name).for_each(|s| s.enabled = on);
            }
        }
    }
    let key = Job::key_of(workspace, Origin::App, trigger, name);
    for job in lock(&automation().defs).jobs.iter_mut().filter(|j| j.key == key) {
        match &mut job.item {
            Item::Schedule(s) => s.enabled = on,
            Item::Trigger(t) => t.enabled = on,
        }
    }
}

/// The listener's switch and port.
pub fn set_listener(host: &Arc<Host>, listener: store::Listener) {
    lock(&automation().settings).listener = listener;
    settings_changed(host);
}

/// The jobs box's 승인: the workspace's `.mighty.yaml` approved at the hash shown.
pub async fn approve(host: &Arc<Host>, workspace: &str) -> Result<(), String> {
    let (found, hash) = {
        let view = host.view();
        (view.snapshot.workspace(workspace).cloned(), yaml_status(workspace).map(|s| s.hash))
    };
    let (Some(found), Some(hash)) = (found, hash) else { return Ok(()) };
    crate::repo_tasks::approve_workspace_config(host, &found, &hash).await?;
    reload(host).await;
    Ok(())
}

// ── MC-144: 모두 멈춤, a bot's notices, the webhooks' signed time ─────────────────────────────────────────────────────────────────

/// Whether 모두 멈춤 is on.
pub fn paused() -> bool {
    lock(&automation().settings).paused
}

/// 모두 멈춤: nothing starts on its own until it is turned off: no schedule, trigger, chain or bot asking a bot. `stop` also stops
/// (pause.rs) what waits in a queue and the runs a schedule or a trigger started that go on now. What a person starts (지금 실행, 다시 실행, a request typed) still runs; an
/// approval waits on. How many runs were stopped.
pub async fn set_paused(host: &Arc<Host>, on: bool, stop: bool) -> usize {
    lock(&automation().settings).paused = on;
    host.log.line(if on { "automation: everything paused" } else { "automation: no longer paused" });
    settings_changed(host);
    host.schedule();
    if !(on && stop) {
        return 0;
    }
    let plan = || {
        let records = lock(&automation().history).records.clone();
        pause::plan(&records, &awaiting_start())
    };
    for (id, pane) in plan().queued {
        let _ = fire::drop_queued(host, &id, &pane);
    }
    let mut stopped = 0;
    // Planned again: one that started meanwhile is a run now.
    for pane in plan().stop {
        if crate::phone::automation_stop(host, &pane).await {
            stopped += 1;
        }
    }
    stopped
}

/// Whether the bot `handle`'s reports do not notify.
pub fn is_muted_bot(host: &Host, handle: &str) -> bool {
    let pane = host.view().snapshot.bot_pane(handle).map(|p| p.id().to_string());
    pane.is_some_and(|id| is_muted(&id))
}

pub fn is_muted(pane: &str) -> bool {
    lock(&automation().settings).muted_bots.contains(pane)
}

pub fn set_muted(host: &Arc<Host>, pane: &str, on: bool) {
    {
        // The panes that are gone are let go of as well.
        let view = host.view();
        let mut settings = lock(&automation().settings);
        settings.muted_bots.retain(|id| view.snapshot.session(id).is_some());
        if on {
            settings.muted_bots.insert(pane.to_string());
        } else {
            settings.muted_bots.remove(pane);
        }
    }
    save_settings(host);
    host.schedule();
}

/// Whether a webhook takes only calls with a signed time.
pub fn webhook_timestamp() -> bool {
    lock(&automation().settings).webhook_timestamp
}

pub fn set_webhook_timestamp(host: &Arc<Host>, on: bool) {
    lock(&automation().settings).webhook_timestamp = on;
    save_settings(host);
    redraw(host);
}

/// The permission mode the bot's (or any pane's) runs take.
pub fn permission_of(host: &Host, pane: &str) -> String {
    let view = host.view();
    let mode = view.snapshot.session(pane).map(|p| mighty_core::normalize::settings(p.provider(), p.settings.as_ref()).permission_mode);
    mode.unwrap_or_else(|| "manual".into())
}

pub fn message() -> Option<String> {
    lock(&automation().message).clone()
}

pub fn say(host: &Host, message: Option<String>) {
    *lock(&automation().message) = message;
    redraw(host);
}

// ── the scheduler ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The schedules as the planner sees them: runnable ones on, the rest off (their state starts over when they come back).
fn slots(jobs: &[Job]) -> Vec<Slot> {
    jobs.iter()
        .filter_map(|job| {
            let Item::Schedule(spec) = &job.item else { return None };
            let recurrence = job.recurrence()?;
            // MC-144: while everything is paused a schedule is as one turned off: its state starts over when it comes back.
            Some(Slot { key: job.key.clone(), recurrence, catch_up: spec.catch_up, enabled: job.runnable() && !paused() })
        })
        .collect()
}

/// MC-441: a job's version: a short digest of its spec (what it does, where and when), never its words.
pub fn job_version(job: &Job) -> String {
    use sha2::{Digest, Sha256};
    let spec = match &job.item {
        Item::Schedule(s) => serde_json::to_vec(s),
        Item::Trigger(t) => serde_json::to_vec(t),
    }
    .unwrap_or_default();
    let digest = Sha256::new().chain_update(job.workspace_path.as_bytes()).chain_update(&spec).finalize();
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// MC-441: keeps the version of the job record `id` ran; versions of records no longer kept go when the list grows.
/// MC-442: the skipped run `id` was the person's choice (이번만 건너뛰기, 모두 멈춤, a bot asleep, a catch-up already had), so the bot home
/// does not call it a run that could not start. Ids of records no longer kept are dropped as the list grows.
pub(crate) fn note_chosen_skip(host: &Host, id: &str) {
    if id.is_empty() {
        return;
    }
    let kept: Option<HashSet<String>> = with_state(|state| state.chosen_skips.len() >= 2 * mighty_core::automation::records::MAX_RECORDS)
        .then(|| lock(&automation().history).records.iter().map(|r| r.id.clone()).collect());
    with_state(|state| {
        if let Some(kept) = &kept {
            state.chosen_skips.retain(|id| kept.contains(id));
        }
        state.chosen_skips.insert(id.to_string());
    });
    save_state(host);
}

/// MC-442: whether the skipped run `id` was the person's choice ([`note_chosen_skip`]).
pub fn chosen_skip(id: &str) -> bool {
    with_state(|state| state.chosen_skips.contains(id))
}

pub(crate) fn note_version(host: &Host, id: &str, job: &Job) {
    let version = job_version(job);
    let kept: Option<HashSet<String>> = with_state(|state| state.run_versions.len() >= 2 * mighty_core::automation::records::MAX_RECORDS)
        .then(|| lock(&automation().history).records.iter().map(|r| r.id.clone()).collect());
    with_state(|state| {
        if let Some(kept) = &kept {
            state.run_versions.retain(|id, _| kept.contains(id));
        }
        state.run_versions.insert(id.to_string(), version);
    });
    save_state(host);
}

/// MC-441: what a 다시 실행 of `record` would start, said before it does: the job, where, what it does, what changed since that run
/// (`changes`: it may still run) and what stops it now (`blocked`: it must not run until that is fixed). Nothing starts here.
pub fn retry_preview(host: &Arc<Host>, record_id: &str) -> Result<serde_json::Value, String> {
    let l = host.locale;
    let runnable: Vec<Job> = jobs().into_iter().filter(Job::runnable).collect();
    let references: Vec<mighty_core::automation::engine::JobRef> = runnable.iter().map(Job::reference).collect();
    let found = {
        let history = lock(&automation().history);
        mighty_core::automation::engine::retry_target(&history, record_id, &references).map(|(job, record)| (job.key.clone(), record))
    };
    let (key, record) = found.map_err(|_| l.get("automation.retry.gone"))?;
    let job = runnable.into_iter().find(|j| j.key == key).ok_or_else(|| l.get("automation.retry.gone"))?;
    let used = with_state(|state| state.run_versions.get(record_id).cloned());
    let pane_gone = record.pane.as_deref().is_some_and(|p| host.view().snapshot.session(p).is_none());
    let (changes, blocked) = retry_changes(&l, retry_look(host, &job, used.as_deref(), &job_version(&job), pane_gone));
    let event = retry_event(host, &record);
    Ok(serde_json::json!({
        "name": job.name(),
        "workspace": job.workspace_name,
        "folder": job.workspace_path,
        "what": policy::what_words(&l, &job, event.as_ref()),
        "subject": event.as_ref().map(|e| e.title.clone()).filter(|t| !t.is_empty()),
        "firedAt": record.fired_at,
        "same": changes.is_empty(),
        "changes": changes,
        "blocked": blocked,
        // MC-441: the version this preview showed; the yes to it carries it back, so a job changed meanwhile does not run unseen.
        "version": job_version(&job),
    }))
}

/// MC-441: the run a 다시 실행 of `record` is about: `record` itself, or for a 다시 실행's own record the run it repeated, followed back
/// while kept (a loop or a long chain stops where it is).
pub(crate) fn first_run<'a>(record: &'a RunRecord, get: impl Fn(&str) -> Option<&'a RunRecord>) -> &'a RunRecord {
    let mut at = record;
    for _ in 0..32 {
        match at.retry_of.as_deref().and_then(&get) {
            Some(earlier) if earlier.id != at.id => at = earlier,
            _ => break,
        }
    }
    at
}

/// MC-441: the event a 다시 실행 of `record` sends again (none for a schedule's run): the one that started the first run, all its
/// details, while the event inbox keeps it; else its subject and page as the records keep them. A 다시 실행 of a 다시 실행 sends the
/// same as the first did.
fn retry_event(host: &Host, record: &RunRecord) -> Option<mighty_core::automation::watch::TriggerEvent> {
    if record.kind == "schedule" {
        return None;
    }
    let first = {
        let history = lock(&automation().history);
        first_run(record, |id| history.get(id)).clone()
    };
    crate::event_inbox::event_of_run(host, &first.id).or_else(|| {
        Some(mighty_core::automation::watch::TriggerEvent {
            title: first.reason.clone(),
            url: first.event_url.clone().or_else(|| record.event_url.clone()),
            ..Default::default()
        })
    })
}

/// MC-441: what a 다시 실행's record says made it fire: the subject it is about (so a later 다시 실행 of it, even once the first run is
/// no longer kept, is still about the same thing), or 다시 실행 for a schedule's run.
pub(crate) fn retry_reason(l: &Locale, event: Option<&mighty_core::automation::watch::TriggerEvent>) -> String {
    event.map(|e| e.title.trim()).filter(|t| !t.is_empty()).map_or_else(|| l.get("automation.reason.retry"), str::to_string)
}

/// MC-441: whether the job changed after the preview the person said yes to (`shown`, its version): then the run is refused, so what
/// starts is never what the person did not see. A yes from a screen too old to carry a version is taken as it was.
pub(crate) fn changed_since_shown(shown: Option<&str>, now: &str) -> bool {
    shown.is_some_and(|shown| shown != now)
}

/// MC-441: what a 다시 실행 of `job` looks at now: the preview shows it and [`retry`] refuses on what it says blocks, so the person's
/// 다시 실행 never goes past 모두 멈춤, a bot the person put to sleep, a job turned off or unapproved or a gone folder (MC-455: a budget
/// only warns, so it never holds one back).
fn retry_look<'a>(host: &Arc<Host>, job: &Job, used: Option<&'a str>, now: &'a str, pane_gone: bool) -> RetryLook<'a> {
    let l = host.locale;
    let asleep = job.action().bot().filter(|handle| bot_asleep(host, handle)).map(|_| l.get("automation.retryPreview.asleep"));
    RetryLook {
        used,
        now,
        pane_gone,
        folder_gone: !job.workspace_path.is_empty() && !std::path::Path::new(&job.workspace_path).is_dir(),
        held: held_words(&l, job, paused()).or(asleep),
    }
}

/// MC-441: why a 다시 실행 must not start now, in words; None when nothing blocks it (a change since the run does not).
pub(crate) fn rerun_refusal(l: &Locale, look: RetryLook<'_>) -> Option<String> {
    let (_, blocked) = retry_changes(l, look);
    (!blocked.is_empty()).then(|| blocked.join(" "))
}

/// MC-441: what a 다시 실행 looks at.
pub(crate) struct RetryLook<'a> {
    /// The version the earlier run used (none for a run from before versions were kept).
    pub used: Option<&'a str>,
    pub now: &'a str,
    pub pane_gone: bool,
    pub folder_gone: bool,
    /// Why the job does not run now (off, not approved, paused, …).
    pub held: Option<String>,
}

/// MC-441: the changes a 다시 실행 tells (it runs the job as it is now) and what blocks it.
pub(crate) fn retry_changes(l: &Locale, look: RetryLook<'_>) -> (Vec<String>, Vec<String>) {
    let mut changes = vec![];
    match look.used {
        Some(used) if used != look.now => changes.push(l.get("automation.retryPreview.changedJob")),
        None => changes.push(l.get("automation.retryPreview.unknownVersion")),
        _ => {}
    }
    if look.pane_gone {
        changes.push(l.get("automation.retryPreview.paneGone"));
    }
    let mut blocked = vec![];
    if look.folder_gone {
        blocked.push(l.get("automation.retryPreview.folderGone"));
    }
    blocked.extend(look.held);
    (changes, blocked)
}

/// MC-440: whether the fire of `key` at `at` is the one the person skipped (once: the mark goes with it). A mark for a fire that
/// already went by (the app was closed, or the time moved) is dropped without skipping a later one.
pub(crate) fn skipped_once(marks: &mut HashMap<String, String>, key: &str, at: DateTime<Utc>) -> bool {
    let Some(mark) = marks.get(key).and_then(|m| DateTime::parse_from_rfc3339(m).ok()).map(|m| m.with_timezone(&Utc)) else {
        marks.remove(key);
        return false;
    };
    if mark > at {
        return false;
    }
    marks.remove(key);
    mark == at
}

/// MC-440: whether `due` is the fire the person skipped with 이번만 건너뛰기 ([`skipped_once`]), whether it is due to run or its time
/// passed while the app was closed.
pub(crate) fn skipped_by_person(marks: &mut HashMap<String, String>, due: &Due) -> bool {
    match due {
        Due::Fire { key, at, .. } | Due::Skip { key, at } => skipped_once(marks, key, *at),
    }
}

/// MC-440: 이번만 건너뛰기: the coming fire `at` of the schedule `key` is skipped, the ones after it stay. Refused (the words why) when it
/// is not that schedule's next fire any more (it started, or the schedule moved).
pub fn skip_once(host: &Host, key: &str, at: &str) -> Result<(), String> {
    let next = next_fires().get(key).copied();
    let asked = DateTime::parse_from_rfc3339(at).ok().map(|a| a.with_timezone(&Utc));
    if next.is_none() || next != asked {
        return Err(host.locale.get("botHome.skipOnce.gone"));
    }
    with_state(|state| state.skip_once.insert(key.to_string(), at.to_string()));
    save_state(host);
    redraw(host);
    Ok(())
}

/// MC-440: 건너뛰기 취소: the skipped fire of `key` runs after all.
pub fn unskip_once(host: &Host, key: &str) {
    with_state(|state| state.skip_once.remove(key));
    save_state(host);
    redraw(host);
}

/// MC-440: 이 요청 취소: the run `record` that waits for its turn in its pane's queue, taken out alone (a person's request of the same
/// words stays). Refused, with words saying what to do instead, once it has started or is gone: it is never shown as cancelled then.
pub fn cancel_waiting(host: &Arc<Host>, record: &str) -> Result<(), String> {
    let pane = lock(&automation().history).get(record).filter(|r| !r.state.finished()).and_then(|r| r.pane.clone());
    let waiting = awaiting_start().contains(record);
    match pane {
        Some(pane) if waiting && fire::drop_queued(host, record, &pane) => Ok(()),
        Some(_) => Err(host.locale.get("botHome.cancel.started")),
        None => Err(host.locale.get("automation.retry.gone")),
    }
}

/// MC-440: the fire of `key` the person skipped, if one is marked.
pub fn skipped_fire(key: &str) -> Option<String> {
    with_state(|state| state.skip_once.get(key).cloned())
}

/// The earliest next fire across all schedules (MC-39's OS wake-up).
pub fn next_wake() -> Option<DateTime<Utc>> {
    let jobs = jobs();
    let state = lock(&automation().state);
    plan::next_wake(&slots(&jobs), &state.slots, Utc::now(), &LocalZone)
}

/// Each schedule's next fire, by key.
pub fn next_fires() -> HashMap<String, DateTime<Utc>> {
    let jobs = jobs();
    let state = lock(&automation().state);
    plan::next_fires(&slots(&jobs), &state.slots, Utc::now(), &LocalZone).into_iter().collect()
}

/// Writes the automation state. MC-445: saves asked while one waits to start are that one save (it reads the state as it starts), and
/// the saves of a folder are written one at a time, so an older state never lands after a newer one.
pub(crate) fn save_state(host: &Host) {
    if !host.writes() {
        return;
    }
    let dir = host.data_dir.clone();
    if !SAVES.ask(&dir) {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _one_at_a_time = lock(&WRITING);
        SAVES.begin(&dir);
        let state = lock(&automation().state).clone();
        store::save_state(&dir, &state)
    });
}

static SAVES: std::sync::LazyLock<SaveQueue> = std::sync::LazyLock::new(SaveQueue::default);
static WRITING: Mutex<()> = Mutex::new(());

/// MC-445: the folders whose state save waits to start.
#[derive(Default)]
pub(crate) struct SaveQueue(Mutex<HashSet<std::path::PathBuf>>);

impl SaveQueue {
    /// Whether a save of `dir` is to be started: false when one already waits (it will hold this change too).
    pub(crate) fn ask(&self, dir: &std::path::Path) -> bool {
        lock(&self.0).insert(dir.to_path_buf())
    }

    /// The waiting save of `dir` starts: a change after this asks for a save of its own.
    pub(crate) fn begin(&self, dir: &std::path::Path) {
        lock(&self.0).remove(dir);
    }
}

#[cfg(test)]
mod save_queue_tests {
    use std::path::Path;

    use super::SaveQueue;

    /// MC-445: every look notes its check and saves its watch: the state was written whole twice a look, for every watch. Saves asked
    /// while one waits to start are that one save (it reads the state when it starts, so it holds every change asked before); one asked
    /// once it started is a save of its own, so no change is left unwritten. Each folder is its own.
    #[test]
    fn saves_asked_while_one_waits_are_one_write() {
        let queue = SaveQueue::default();
        let (dir, other) = (Path::new("/tmp/mc-a"), Path::new("/tmp/mc-b"));
        assert!(queue.ask(dir), "the first save is started");
        assert!(!queue.ask(dir), "asked again before it started: the same save");
        assert!(!queue.ask(dir));
        assert!(queue.ask(other), "another folder's save is its own");
        queue.begin(dir);
        assert!(queue.ask(dir), "a change after the save started is saved again");
    }
}

pub(crate) fn with_state<T>(change: impl FnOnce(&mut store::State) -> T) -> T {
    change(&mut lock(&automation().state))
}

pub(crate) fn digest_changed() {
    automation().wake.notify_one();
}

/// The one timer: reads the jobs (first, and when stale), runs what is due, sleeps until the next fire or a change.
async fn scheduler(weak: Weak<Host>) {
    loop {
        let Some(host) = weak.upgrade() else { return };
        if host.closing() {
            return;
        }
        let stale = lock(&automation().defs).loaded.is_none_or(|at| at.elapsed() >= RELOAD);
        if stale {
            reload(&host).await;
        }
        let now = Utc::now();
        let jobs = jobs();
        let slots = slots(&jobs);
        let (due, slots_changed) = with_state(|state| {
            let before = state.slots.clone();
            let due = plan::due(&slots, &mut state.slots, now, &LocalZone);
            let changed = state.slots != before;
            (due, changed)
        });
        if !due.is_empty() || slots_changed {
            save_state(&host);
        }
        for found in due {
            let Some(job) = jobs.iter().find(|j| j.key == found.key()).cloned() else { continue };
            let l = host.locale;
            match found {
                Due::Fire { at, .. } | Due::Skip { at, .. } if with_state(|state| skipped_by_person(&mut state.skip_once, &found)) => {
                    // MC-440: the person skipped this fire alone: a record says so, the next fire runs. Also when its time passed
                    // while the app was closed: it was skipped as asked, not missed.
                    save_state(&host);
                    let id = fire::skip(&host, &job, l.get("automation.reason.skippedOnce"), Some(at));
                    note_chosen_skip(&host, &id);
                    checks::note_job(&host, &job, mighty_core::automation::checks::CheckKind::Paused, None, false);
                }
                // MC-445: a catch-up after a restart is compared with the job's previous run first, so work it may have done is
                // not done again.
                Due::Fire { at, late: true, .. } if checks::covered(&job, at) => checks::skip_covered(&host, &job, at),
                Due::Fire { at, late, .. } => {
                    let reason = l.get(if late { "automation.reason.catchUp" } else { "automation.reason.schedule" });
                    let host = host.clone();
                    // MC-39: a server the OS started waits for the fire to make its pane and send its prompt.
                    let firing = wake::Firing::begin();
                    tauri::async_runtime::spawn(async move {
                        fire::fire(
                            &host,
                            fire::FireRequest { job, reason, scheduled_for: Some(at), event: None, retry_of: None, asked: false },
                        )
                        .await;
                        drop(firing);
                    });
                }
                // MC-445: a window it could not look in, told once in the next report.
                Due::Skip { at, .. } => checks::missed(&host, &job, l.get("automation.reason.missed"), at),
            }
        }
        // MC-140: what a trigger waited for that did not come by its deadline.
        policy::tell_missed(&host, &jobs, now);
        if !paused() {
            crate::bot_report::daily_digest(&host);
        }
        let deadline = policy::next_deadline(&jobs, now);
        wake::first_pass_done();
        let next = with_state(|state| plan::next_wake(&slots, &state.slots, Utc::now(), &LocalZone));
        // MC-39: the OS wake-up follows the next fire (registered, moved after a fire or a change, or removed).
        wake::sync_later(&host, next, wake::Urgency::Normal);
        let briefing = (!paused()).then(|| crate::bot_report::digest_deadline(&host)).flatten();
        let until_next = [next, deadline, briefing]
            .into_iter()
            .flatten()
            .min()
            .map(|at| (at - Utc::now()).to_std().unwrap_or_default())
            .unwrap_or(RELOAD);
        drop(host);
        // Woken at the next fire, at the reload's time at the latest, or early by a change or the computer's resume.
        tokio::select! {
            () = tokio::time::sleep(until_next.min(RELOAD) + Duration::from_millis(50)) => {}
            () = automation().wake.notified() => {}
        }
    }
}

// ── the records ──────────────────────────────────────────────────────────────────────────────────────────────────────────

pub(crate) fn with_history<T>(host: &Host, change: impl FnOnce(&mut History) -> T) -> T {
    let (out, snapshot) = {
        let mut history = lock(&automation().history);
        let out = change(&mut history);
        (out, history.clone())
    };
    if host.writes() {
        let path = store::history_path(&host.data_dir);
        tauri::async_runtime::spawn_blocking(move || snapshot.save(&path));
    }
    redraw(host);
    out
}

/// The newest records (newest first), of one workspace or all.
pub fn recent(workspace: Option<&str>, n: usize) -> Vec<RunRecord> {
    lock(&automation().history).recent(workspace, n).into_iter().cloned().collect()
}

/// The record `id`, if it is kept.
pub fn record(id: &str) -> Option<RunRecord> {
    lock(&automation().history).get(id).cloned()
}

pub fn last_of(job: &Job) -> Option<RunRecord> {
    lock(&automation().history).last_of(&job.workspace, job.origin.name(), job.name(), job.kind()).cloned()
}

/// Today's digest (since local midnight).
pub fn digest_today() -> mighty_core::automation::records::Digest {
    let midnight = Local::now().date_naive().and_hms_opt(0, 0, 0).and_then(|t| t.and_local_timezone(Local).earliest());
    let since = midnight.map(|t| t.with_timezone(&Utc).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)).unwrap_or_default();
    lock(&automation().history).digest(&since)
}

/// 다시 실행: the record's job fired again (a trigger's with the event it had). MC-441: `shown` is the version of the job the preview
/// showed; a job changed since is refused with words asking to look again. The desktop's screens always send it (an empty one is
/// refused); None only from a phone app too old to send it.
pub async fn retry(host: &Arc<Host>, record_id: &str, shown: Option<&str>) -> Result<(), String> {
    let l = host.locale;
    let runnable: Vec<Job> = jobs().into_iter().filter(Job::runnable).collect();
    let references: Vec<mighty_core::automation::engine::JobRef> = runnable.iter().map(Job::reference).collect();
    let found = {
        let history = lock(&automation().history);
        mighty_core::automation::engine::retry_target(&history, record_id, &references).map(|(job, record)| (job.key.clone(), record))
    };
    let (key, record) = found.map_err(|_| l.get("automation.retry.gone"))?;
    let job = runnable.into_iter().find(|j| j.key == key).ok_or_else(|| l.get("automation.retry.gone"))?;
    if changed_since_shown(shown, &job_version(&job)) {
        return Err(l.get("automation.retry.changedSinceShown"));
    }
    // MC-441: what the preview said blocks it blocks it here too: a refused 다시 실행 starts nothing.
    if let Some(why) = rerun_refusal(&l, retry_look(host, &job, None, "", false)) {
        return Err(why);
    }
    let event = retry_event(host, &record);
    let request = fire::FireRequest {
        job,
        reason: retry_reason(&l, event.as_ref()),
        scheduled_for: None,
        event,
        retry_of: Some(record.id.clone()),
        asked: true,
    };
    started(fire::fire(host, request).await.outcome)
}

/// MC-442: whether a run the person asked for started (or ran to its end): a skip for the budget, a sleeping bot, 모두 멈춤 or a pane
/// that could not take it is no success, and its words say why.
pub fn started(outcome: fire::FireOutcome) -> Result<(), String> {
    use fire::FireOutcome::*;
    match outcome {
        Started | Emitted(_) | Completed(_) => Ok(()),
        Asleep(words) | OverBudget(words) | Quiet(words) | Failed(words) => Err(words),
    }
}

/// MC-144: why `job` does not run on its own now, in words; None when it does.
pub fn held_words(l: &Locale, job: &Job, paused: bool) -> Option<String> {
    if let Some(error) = &job.error {
        Some(l.get_with("automation.jobs.invalid", &[("reason", error)]))
    } else if !job.approved {
        Some(l.get("automation.jobs.needsApproval"))
    } else if !job.enabled() {
        Some(l.get("automation.jobs.off"))
    } else if let Some(over) = policy::over_words(l, job) {
        // MC-140: it has waited for all it waits for.
        Some(over)
    } else {
        paused.then(|| l.get("automation.paused.short"))
    }
}

/// 지금 실행: a job fired now, out of its schedule (a trigger without an event).
pub async fn run_now(host: &Arc<Host>, key: &str) -> Result<(), String> {
    // MC-442: a run held by the budget, a sleeping bot or a pane that could not take it is no success (the phone's 지금 실행 too).
    run_now_outcome(host, key).await.and_then(started)
}

/// MC-144: [`run_now`], with what came of it.
pub async fn run_now_outcome(host: &Arc<Host>, key: &str) -> Result<fire::FireOutcome, String> {
    let job = job(key).filter(Job::runnable).ok_or_else(|| host.locale.get("automation.retry.gone"))?;
    let request = fire::FireRequest {
        job,
        reason: host.locale.get("automation.reason.manual"),
        scheduled_for: None,
        event: None,
        retry_of: None,
        asked: true,
    };
    Ok(fire::fire(host, request).await.outcome)
}

/// MC-179: one-shot manual execution from a Dry Run result ("이대로 실제 실행"): runs an approved, error-free job once
/// even if its schedule is currently turned off.
pub async fn run_now_once_outcome(host: &Arc<Host>, key: &str) -> Result<fire::FireOutcome, String> {
    let job = job(key).filter(|j| j.approved && j.error.is_none()).ok_or_else(|| host.locale.get("automation.retry.gone"))?;
    let request = fire::FireRequest {
        job,
        reason: host.locale.get("automation.reason.manual"),
        scheduled_for: None,
        event: None,
        retry_of: None,
        asked: true,
    };
    Ok(fire::fire(host, request).await.outcome)
}

/// MC-179: marks any automation run record carrying `snapshot_id` as reverted at `reverted_at`.
pub fn mark_snapshot_reverted(host: &Host, snapshot_id: &str, reverted_at: &str) {
    with_history(host, |history| {
        for record in &mut history.records {
            if let Some(snap) = record.snapshot.as_mut()
                && snap.id == snapshot_id
            {
                snap.reverted_at = Some(reverted_at.to_string());
            }
        }
    });
}

/// 이어서 하기: Settings closes and the record's pane comes forward.
pub fn open(host: &Arc<Host>, record_id: &str) {
    let pane = lock(&automation().history).get(record_id).and_then(|r| r.pane.clone());
    if let Some(pane) = pane
        && host.view().snapshot.session(&pane).is_some()
    {
        crate::settings::close(host);
        crate::notifications::focus(host, &pane);
    }
}

/// MC-73: the bot a run record's job sends to (`@handle`), by its workspace, origin, name and kind (a schedule and a trigger of the
/// same name are two jobs).
pub fn bot_of_record(record: &RunRecord) -> Option<String> {
    jobs().into_iter().find(|j| j.is_run(record)).and_then(|j| j.action().bot())
}

/// A record's event on the bus (`automation.fired`, `.skipped`, `.blocked`, `.finished`).
pub(crate) fn publish(host: &Host, event: &str, record: &RunRecord) {
    let reference = {
        let view = host.view();
        match record.pane.as_deref().and_then(|p| view.snapshot.session(p)) {
            Some(session) => crate::control::pane_ref(&view.snapshot, session),
            None => PaneRef {
                workspace: record.workspace.clone(),
                workspace_name: record.workspace_name.clone(),
                kind: "automation".into(),
                ..PaneRef::default()
            },
        }
    };
    crate::control::bus::global().publish(
        reference,
        EventBody::Automation(AutomationNote {
            event: event.to_string(),
            name: record.name.clone(),
            kind: record.kind.clone(),
            record: record.id.clone(),
            state: record.state.name().to_string(),
            cost_usd: record.cost_usd,
            url: record.url.clone(),
        }),
    );
}

/// The records follow their panes on the MC-9 bus: a card waiting, a run's end with its cost.
fn follow_bus(host: &Arc<Host>) {
    let weak = Arc::downgrade(host);
    let mut rx = crate::control::bus::global().subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match rx.recv().await {
                Ok(crate::control::bus::BusEvent::Control(event)) => event,
                Ok(crate::control::bus::BusEvent::Output { .. }) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            };
            let Some(host) = weak.upgrade() else { return };
            if host.closing() {
                return;
            }
            fire::on_event(&host, &event);
            // MC-66: a bot's request ending wakes the chains listening to it.
            chain::on_event(&host, &event);
        }
    });
}

pub(crate) fn awaiting_start() -> MutexGuard<'static, HashSet<String>> {
    lock(&automation().awaiting_start)
}

/// MC-99: the locale key of an action kind's word (묻기, 개발, 실행, 이벤트 보내기).
pub fn do_key(kind: mighty_core::automation::spec::ActionKind) -> &'static str {
    use mighty_core::automation::spec::ActionKind;
    match kind {
        ActionKind::Ask => "automation.do.ask",
        ActionKind::Develop => "automation.do.develop",
        ActionKind::Run => "automation.do.run",
        ActionKind::Emit => "automation.do.emit",
    }
}

/// MC-99: the locale key of the settings form's line on what an action kind does.
pub fn do_note_key(kind: mighty_core::automation::spec::ActionKind) -> &'static str {
    use mighty_core::automation::spec::ActionKind;
    match kind {
        ActionKind::Ask => "automation.form.doNote.ask",
        ActionKind::Develop => "automation.form.doNote.develop",
        ActionKind::Run => "automation.form.doNote.run",
        ActionKind::Emit => "automation.form.doNote.emit",
    }
}

/// A source's kind word (`예약`, `GitHub`, …).
pub fn kind_word(locale: &Locale, kind: &str) -> String {
    match kind {
        "schedule" => locale.get("automation.kind.schedule"),
        "github" => "GitHub".into(),
        "linear" => "Linear".into(),
        "webhook" => locale.get("automation.kind.webhook"),
        "event" => locale.get("automation.kind.event"),
        "bot" => locale.get("automation.kind.bot"),
        "mcp" => locale.get("automation.kind.mcp"),
        "folder" => locale.get("automation.kind.folder"),
        "web" => locale.get("automation.kind.web"),
        _ => locale.get("automation.kind.standing"),
    }
}

// ── MC-64: a bot's own jobs ──────────────────────────────────────────────────────────────────────────────────────────

/// MC-425: every bot name a schedule or trigger calls (as [`PaneBot::key`]), the names a new pane's own name keeps off.
pub fn called_bots() -> HashSet<String> {
    lock(&automation().defs).jobs.iter().filter_map(|j| j.action().bot()).map(|b| PaneBot::key(&b)).collect()
}

/// The jobs sent to the bot `handle` (heartbeats to `@handle`, of any workspace), in the list's order.
pub fn jobs_of_bot(handle: &str) -> Vec<Job> {
    let key = PaneBot::key(handle);
    jobs().into_iter().filter(|j| j.action().bot().is_some_and(|b| PaneBot::key(&b) == key)).collect()
}

/// MC-108: what an independent bot watches through its jobs: the workspace each lives in (not the bots' home) and the GitHub
/// repository a trigger names.
pub fn note_watches(snapshot: &mighty_core::model::AppSnapshot, bot: &mut mighty_core::shell::SidebarBot, jobs: &[Job]) {
    for job in jobs {
        if snapshot.workspace(&job.workspace).is_some_and(|w| !w.is_bot_home()) {
            bot.watch_workspace(&job.workspace, &job.workspace_name);
        }
    }
    for job in jobs {
        if let Item::Trigger(trigger) = &job.item
            && let TriggerSource::Github { repo: Some(repo), .. } = &trigger.on
        {
            bot.watch_repo(repo);
        }
    }
}

/// The soonest next fire of the bot's runnable schedules.
pub fn next_fire_of_bot(handle: &str) -> Option<DateTime<Utc>> {
    next_fire_job_of_bot(handle).map(|(at, _)| at)
}

/// MC-183: [`next_fire_of_bot`] and the name of the schedule that fire is.
pub fn next_fire_job_of_bot(handle: &str) -> Option<(DateTime<Utc>, String)> {
    let next = next_fires();
    jobs_of_bot(handle).iter().filter(|j| j.runnable()).filter_map(|j| next.get(&j.key).map(|at| (*at, j.name().to_string()))).min()
}

/// The bot's name changed: the app's own jobs sent to it follow (a `.mighty.yaml` job keeps what its file says).
pub fn rename_bot(host: &Arc<Host>, old: &str, new: &str) {
    let (old_key, to) = (PaneBot::key(old), format!("@{new}"));
    let changed = {
        let mut settings = lock(&automation().settings);
        let mut changed = false;
        for jobs in settings.workspaces.values_mut() {
            let actions = jobs.schedules.iter_mut().map(|s| &mut s.action).chain(jobs.triggers.iter_mut().map(|t| &mut t.action));
            for action in actions {
                if action.bot().is_some_and(|b| PaneBot::key(&b) == old_key) {
                    action.pane = Some(to.clone());
                    changed = true;
                }
            }
        }
        changed
    };
    if changed {
        settings_changed(host);
    }
}

/// MC-483: the bot `handle` is gone (its pane closed): the app's own schedules and triggers sent to it go too, so none keeps firing
/// at a bot that is not there (a `.mighty.yaml` job keeps what its file says). The names dropped, as `(workspace, trigger, name)`.
pub fn forget_bot(host: &Arc<Host>, handle: &str) -> Vec<(String, bool, String)> {
    let key = PaneBot::key(handle);
    let dropped: Vec<(String, bool, String)> = {
        let mut settings = lock(&automation().settings);
        settings
            .workspaces
            .iter_mut()
            .flat_map(|(workspace, jobs)| jobs.drop_bot(&key).into_iter().map(|(trigger, name)| (workspace.clone(), trigger, name)))
            .collect()
    };
    if !dropped.is_empty() {
        let names: Vec<&str> = dropped.iter().map(|(_, _, name)| name.as_str()).collect();
        host.log.line(&format!("automation: @{} is gone, its jobs removed: {}", key, names.join(", ")));
        settings_changed(host);
    }
    dropped
}

/// What the bot `handle` spent today (local day).
pub fn bot_spent_today(handle: &str) -> f64 {
    let day = Local::now().date_naive().format("%Y-%m-%d").to_string();
    with_state(|state| state.bot_spend.get(&PaneBot::key(handle)).map(|s| s.on(&day)).unwrap_or(0.0))
}

/// A bot's finished run: its cost on `day` added to the bot's count. MC-455: the run that takes the bot past its own daily budget
/// tells the person once (the OS and the phone); the bot goes on working.
pub fn add_bot_spend(host: &Arc<Host>, handle: &str, day: &str, usd: f64) {
    let (before, after) = with_state(|state| {
        let spend = state.bot_spend.entry(PaneBot::key(handle)).or_default();
        let before = spend.on(day);
        spend.add(day, usd);
        (before, spend.on(day))
    });
    save_state(host);
    let bot = host.view().snapshot.bot_pane(handle).and_then(|p| p.bot.clone());
    let Some(bot) = bot else { return };
    if let Some(budget) = bot.budget_per_day.filter(|budget| crossed_budget(before, after, *budget)) {
        let args = [("handle", bot.handle.as_str()), ("spent", &format!("${after:.2}")), ("budget", &format!("${budget:.2}"))];
        let title = host.locale.get_with("bot.budget.crossedTitle", &args);
        let body = host.locale.get_with("bot.budget.crossedBody", &args);
        host.log.line(&format!("automation: @{} passed its daily budget (${after:.2} of ${budget:.2}): a warning only", bot.handle));
        crate::notifications::notify_custom(host, title.clone(), body.clone());
        if let Some(push) = crate::mobile::push(host) {
            let _ = push.send_custom(mighty_remote::push::message::BUDGET, &title, &body, "budget");
        }
    }
}

/// MC-455: whether a run took the day's spend from under `budget` to it or past it (once a day, not at every later run).
fn crossed_budget(before: f64, after: f64, budget: f64) -> bool {
    budget.is_finite() && budget > 0.0 && before < budget && after >= budget
}

/// Why the bot `handle` may not take work now: asleep. The words saying so. MC-455: its daily budget only warns.
pub fn bot_unavailable(host: &Host, handle: &str) -> Option<String> {
    bot_unavailable_for(host, handle, true)
}

/// Whether the bot `handle` is asleep (MC-84: its scheduled fires skip without a report).
pub fn bot_asleep(host: &Host, handle: &str) -> bool {
    host.view().snapshot.bot_pane(handle).and_then(|p| p.bot.clone()).is_some_and(|bot| bot.is_asleep())
}

/// [`bot_unavailable`], sleep counted only when `asleep_counts`: a person's own 다시 실행 or 지금 실행 reaches a sleeping bot, as
/// what they type into its pane does (MC-84). MC-455: a bot past its own daily budget still takes work (it was warned).
pub fn bot_unavailable_for(host: &Host, handle: &str, asleep_counts: bool) -> Option<String> {
    let bot = host.view().snapshot.bot_pane(handle).and_then(|p| p.bot.clone())?;
    (asleep_counts && bot.is_asleep()).then(|| host.locale.get_with("bot.asleep.refused", &[("handle", &bot.handle)]))
}

/// MC-97: what a trigger listens to and which of its events it takes (its `where`), in a few words.
/// MC-99: and what it does when it is not `ask`, and its policy.
pub fn trigger_spec_words(locale: &Locale, trigger: &TriggerSpec) -> String {
    let mut words = vec![trigger_words(locale, &trigger.on)];
    if !trigger.conditions.is_empty() {
        words.push(mighty_core::automation::condition::words(&trigger.conditions));
    }
    if !trigger.action.kind.is_ask() || !trigger.action.steps.is_empty() {
        words.push(trigger.action.words());
    }
    let policy = trigger.policy.words(&trigger.action);
    if !policy.is_empty() {
        words.push(policy.join(", "));
    }
    words.join(" · ")
}

/// What a trigger listens to, in a few words.
fn trigger_words(locale: &Locale, source: &TriggerSource) -> String {
    match source {
        TriggerSource::Github { events, repo } => {
            let mut words = events.iter().map(|e| e.name()).collect::<Vec<_>>().join(", ");
            if let Some(repo) = repo {
                words.push_str(&format!(" · {repo}"));
            }
            words
        }
        TriggerSource::Event { name } => name.clone(),
        TriggerSource::Bot { bot, on } => format!("{bot} · {}", on.iter().map(|o| o.name()).collect::<Vec<_>>().join(", ")),
        TriggerSource::Linear { states } => states.join(", "),
        // MC-98: its preset when not the generic one, and the type its own map makes.
        TriggerSource::Webhook { preset, map } => {
            let mut words = vec![locale.get("automation.kind.webhook")];
            if !preset.is_generic() {
                words.push(preset.name().to_string());
            }
            words.extend(map.kind.clone());
            words.join(" · ")
        }
        TriggerSource::Mcp { server, tool, every_minutes, .. } => {
            locale.get_with("automation.mcp.summary", &[("server", server), ("tool", tool), ("minutes", &every_minutes.to_string())])
        }
        TriggerSource::Standing { command, every_minutes, daily_cap } => {
            let short: String = command.chars().take(40).collect();
            locale.get_with(
                "automation.standing.summary",
                &[("command", &short), ("minutes", &every_minutes.to_string()), ("cap", &daily_cap.to_string())],
            )
        }
        TriggerSource::Folder { path, patterns, debounce_secs, recursive } => {
            let folder = path
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .unwrap_or(mighty_core::automation::folder_watch::DEFAULT_SUBFOLDER);
            let mut parts = vec![folder.to_string()];
            if !patterns.is_empty() {
                parts.push(patterns.join(", "));
            }
            if *recursive {
                parts.push(locale.get("automation.folder.recursiveShort"));
            }
            parts.push(locale.get_with("automation.folder.debounceShort", &[("secs", &debounce_secs.to_string())]));
            parts.join(" · ")
        }
        TriggerSource::Web { url, every_minutes, .. } => {
            let short: String = url.chars().take(48).collect();
            locale.get_with("automation.web.summary", &[("url", &short), ("minutes", &every_minutes.to_string())])
        }
    }
}

#[cfg(test)]
mod budget_tests {
    use super::crossed_budget;

    /// MC-455: the run that takes a bot to or past its budget warns once; later runs that day and runs under it do not.
    #[test]
    fn a_bot_is_warned_once_when_it_crosses_its_budget() {
        assert!(crossed_budget(0.8, 1.2, 1.0));
        assert!(crossed_budget(0.5, 1.0, 1.0), "reaching it is crossing it");
        assert!(!crossed_budget(1.2, 1.5, 1.0), "already past: no second warning");
        assert!(!crossed_budget(0.1, 0.4, 1.0));
        assert!(!crossed_budget(0.0, 5.0, 0.0), "no budget, no warning");
        assert!(!crossed_budget(0.0, 5.0, f64::NAN));
    }
}

#[cfg(test)]
mod turn_tests {
    use super::*;

    /// MC-144: a job turned off is off for whoever asks next, before the jobs are read again (the bot home's switch, a fire due now).
    #[test]
    fn a_job_turned_off_is_off_at_once() {
        let (workspace, name) = ("turn-tests", "nightly");
        let job = |item: Item| Job {
            key: Job::key_of(workspace, Origin::App, matches!(item, Item::Trigger(_)), name),
            workspace: workspace.into(),
            workspace_name: String::new(),
            workspace_path: String::new(),
            origin: Origin::App,
            approved: true,
            item,
            error: None,
        };
        let schedule = ScheduleSpec { name: name.into(), cron: Some("0 9 * * *".into()), enabled: true, ..ScheduleSpec::default() };
        let mut yaml = job(Item::Schedule(schedule.clone()));
        yaml.origin = Origin::Yaml;
        yaml.key = Job::key_of(workspace, Origin::Yaml, false, name);
        let own = job(Item::Schedule(schedule.clone()));
        let (key, yaml_key) = (own.key.clone(), yaml.key.clone());
        lock(&automation().settings).workspaces.entry(workspace.into()).or_default().schedules.push(schedule);
        lock(&automation().defs).jobs.extend([own, yaml]);
        turn(workspace, false, name, false);
        let runnable = |key: &str| super::job(key).map(|j| j.runnable());
        let seen = (runnable(&key), runnable(&yaml_key));
        turn(workspace, false, name, true);
        let back = runnable(&key);
        lock(&automation().defs).jobs.retain(|j| j.workspace != workspace);
        lock(&automation().settings).workspaces.remove(workspace);
        assert_eq!(seen, (Some(false), Some(true)), "a .mighty.yaml job of the same name is its file's");
        assert_eq!(back, Some(true));
    }
}

#[cfg(test)]
mod called_bots_tests {
    use super::*;
    use mighty_core::automation::spec::FireMode;

    /// MC-425: the names a heartbeat job calls are the ones a new bot keeps off, as keys (case and `@` aside); a job that opens a
    /// new pane calls no bot.
    #[test]
    fn the_names_heartbeat_jobs_call_are_listed() {
        let workspace = "called-bots-tests";
        let job = |name: &str, mode: FireMode, pane: &str| {
            let action = Action { mode, pane: Some(pane.into()), ..Action::default() };
            let schedule = ScheduleSpec { name: name.into(), cron: Some("0 9 * * *".into()), action, ..ScheduleSpec::default() };
            Job {
                key: Job::key_of(workspace, Origin::App, false, name),
                workspace: workspace.into(),
                workspace_name: String::new(),
                workspace_path: String::new(),
                origin: Origin::App,
                approved: true,
                item: Item::Schedule(schedule),
                error: None,
            }
        };
        lock(&automation().defs)
            .jobs
            .extend([job("latte", FireMode::Heartbeat, "@Latte-Called"), job("fresh", FireMode::New, "@Not-Called")]);
        let called = called_bots();
        lock(&automation().defs).jobs.retain(|j| j.workspace != workspace);
        assert!(called.contains("latte-called"), "{called:?}");
        assert!(!called.contains("not-called"), "{called:?}");
    }
}

#[cfg(test)]
mod held_tests {
    use super::*;

    /// MC-144: while everything is paused a job that would run says so wherever it is listed (Settings, the bot's sheet, its home);
    /// what is wrong with the job itself comes first.
    #[test]
    fn a_paused_job_says_why_it_does_not_run() {
        let job = |enabled: bool, approved: bool, error: Option<&str>| Job {
            key: "k".into(),
            workspace: "w".into(),
            workspace_name: String::new(),
            workspace_path: String::new(),
            origin: Origin::App,
            approved,
            item: Item::Schedule(ScheduleSpec { name: "n".into(), cron: Some("0 9 * * *".into()), enabled, ..ScheduleSpec::default() }),
            error: error.map(str::to_string),
        };
        for language in mighty_core::locale::LANGUAGES {
            let l = Locale::new(language);
            let words = |job: Job, paused| held_words(&l, &job, paused);
            assert_eq!(words(job(true, true, None), false), None);
            assert_eq!(words(job(true, true, None), true), Some(l.get("automation.paused.short")), "{language}");
            assert_eq!(words(job(false, true, None), true), Some(l.get("automation.jobs.off")));
            assert_eq!(words(job(true, false, None), true), Some(l.get("automation.jobs.needsApproval")));
            assert!(words(job(true, true, Some("bad cron")), true).is_some_and(|w| w.contains("bad cron")));
        }
    }

    /// A repository's own schedule fires only once the person approved it, and nothing fires while everything is paused.
    #[test]
    fn a_schedule_not_approved_turned_off_broken_or_paused_never_fires() {
        let job = |enabled: bool, approved: bool, error: Option<&str>| Job {
            key: "k".into(),
            workspace: "w".into(),
            workspace_name: String::new(),
            workspace_path: String::new(),
            origin: Origin::Yaml,
            approved,
            item: Item::Schedule(ScheduleSpec { name: "n".into(), cron: Some("0 9 * * *".into()), enabled, ..ScheduleSpec::default() }),
            error: error.map(str::to_string),
        };
        let fires = |job: Job| slots(&[job]).iter().map(|s| s.enabled).collect::<Vec<_>>();
        assert_eq!(fires(job(true, true, None)), [true]);
        assert_eq!(fires(job(true, false, None)), [false], "not approved");
        assert_eq!(fires(job(false, true, None)), [false], "turned off");
        assert_eq!(fires(job(true, true, Some("bad"))), [false], "broken");
        lock(&automation().settings).paused = true;
        let held = fires(job(true, true, None));
        lock(&automation().settings).paused = false;
        assert_eq!(held, [false], "모두 멈춤");
    }
}

#[cfg(test)]
mod started_tests {
    use super::fire::FireOutcome;
    use super::started;

    /// MC-442: 다시 실행 says it started only when it did; a skip for the budget, a sleeping bot, 모두 멈춤 or a pane that could not
    /// take it comes back with its words.
    #[test]
    fn a_run_asked_for_is_a_success_only_when_it_started() {
        assert_eq!(started(FireOutcome::Started), Ok(()));
        assert_eq!(started(FireOutcome::Completed("2 of 2 steps".into())), Ok(()));
        assert_eq!(started(FireOutcome::Emitted("sent".into())), Ok(()));
        for outcome in [
            FireOutcome::OverBudget("over the budget".into()),
            FireOutcome::Asleep("asleep".into()),
            FireOutcome::Quiet("paused".into()),
            FireOutcome::Failed("no pane".into()),
        ] {
            assert!(started(outcome).is_err());
        }
        assert_eq!(
            started(FireOutcome::OverBudget("오늘 정한 사용 한도에 도달했어요.".into())),
            Err("오늘 정한 사용 한도에 도달했어요.".into())
        );
    }
}

#[cfg(test)]
mod skip_once_tests {
    use super::skipped_once;
    use chrono::{DateTime, Utc};
    use std::collections::HashMap;

    fn at(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    /// MC-440: 이번만 건너뛰기 skips today's 09:00 fire alone: tomorrow's runs, and another schedule's fire at the same time.
    #[test]
    fn a_skipped_fire_is_that_one_alone() {
        let mut marks: HashMap<String, String> = [("summary".to_string(), "2026-12-16T00:00:00+00:00".to_string())].into();
        assert!(!skipped_once(&mut marks, "notices", at("2026-12-16T00:00:00Z")), "another schedule runs");
        assert!(!skipped_once(&mut marks, "summary", at("2026-12-15T00:00:00Z")), "an earlier fire runs, the mark waits");
        assert!(skipped_once(&mut marks, "summary", at("2026-12-16T00:00:00Z")));
        assert!(!skipped_once(&mut marks, "summary", at("2026-12-17T00:00:00Z")), "tomorrow runs");
        assert!(marks.is_empty());
    }

    /// MC-440: a mark for a fire that went by while the app was closed never skips a later one.
    #[test]
    fn a_mark_for_a_fire_gone_by_skips_nothing_later() {
        let mut marks: HashMap<String, String> = [("summary".to_string(), "2026-12-16T00:00:00Z".to_string())].into();
        assert!(!skipped_once(&mut marks, "summary", at("2026-12-17T00:00:00Z")));
        assert!(marks.is_empty());
        let mut broken: HashMap<String, String> = [("summary".to_string(), "not a time".to_string())].into();
        assert!(!skipped_once(&mut broken, "summary", at("2026-12-17T00:00:00Z")));
        assert!(broken.is_empty());
    }
}

#[cfg(test)]
mod retry_preview_tests {
    use super::{RetryLook, retry_changes};
    use mighty_core::locale::Locale;

    fn look<'a>() -> RetryLook<'a> {
        RetryLook { used: Some("v1"), now: "v1", pane_gone: false, folder_gone: false, held: None }
    }

    /// MC-441: a 다시 실행 with nothing changed says so; a changed job, a run from before versions were kept and a pane gone are told
    /// before it runs; a folder gone or a job held back block it (MC-455: a budget does not).
    #[test]
    fn a_rerun_tells_what_changed_and_what_blocks_it() {
        let l = Locale::new("ko");
        assert_eq!(retry_changes(&l, look()), (vec![], vec![]));
        let (changes, blocked) = retry_changes(&l, RetryLook { now: "v2", ..look() });
        assert_eq!((changes, blocked), (vec![l.get("automation.retryPreview.changedJob")], vec![]));
        let (changes, _) = retry_changes(&l, RetryLook { used: None, pane_gone: true, ..look() });
        assert_eq!(changes, vec![l.get("automation.retryPreview.unknownVersion"), l.get("automation.retryPreview.paneGone")]);
        let (_, blocked) = retry_changes(&l, RetryLook { folder_gone: true, held: Some("off".into()), ..look() });
        assert_eq!(blocked, vec![l.get("automation.retryPreview.folderGone"), "off".to_string()]);
        for key in ["changedJob", "unknownVersion", "paneGone", "folderGone"] {
            let words = l.get(&format!("automation.retryPreview.{key}"));
            assert!(!words.starts_with("automation."), "{key} has words");
        }
    }
}

#[cfg(test)]
mod rerun_refusal_tests {
    use super::{RetryLook, rerun_refusal};
    use mighty_core::locale::Locale;

    /// MC-441: a 다시 실행 is refused, before anything starts, while 모두 멈춤 is on, while its bot sleeps or with its
    /// folder gone; a job that only changed since the run is not refused (the preview told the person, who chose to run it).
    #[test]
    fn a_rerun_is_refused_while_paused_asleep_or_its_folder_gone() {
        let l = Locale::new("ko");
        let look = || RetryLook { used: Some("v1"), now: "v2", pane_gone: true, folder_gone: false, held: None };
        assert_eq!(rerun_refusal(&l, look()), None);
        let paused = l.get("automation.paused.short");
        assert_eq!(rerun_refusal(&l, RetryLook { held: Some(paused.clone()), ..look() }), Some(paused));
        let asleep = l.get("automation.retryPreview.asleep");
        assert!(!asleep.starts_with("automation."), "the asleep words exist");
        assert_eq!(rerun_refusal(&l, RetryLook { held: Some(asleep.clone()), ..look() }), Some(asleep));
        assert!(rerun_refusal(&l, RetryLook { folder_gone: true, ..look() }).is_some());
    }
}

#[cfg(test)]
mod skipped_while_closed_tests {
    use super::{Due, skipped_by_person};
    use chrono::{DateTime, Utc};
    use std::collections::HashMap;

    fn at(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    /// MC-440: a fire the person skipped whose time passed while the app was closed is the person's skip, not a missed one; a fire
    /// passed without a skip asked for is still missed, and the mark is used once.
    #[test]
    fn a_skip_asked_for_holds_when_its_time_passed_while_closed() {
        let mut marks: HashMap<String, String> = [("summary".to_string(), "2026-12-16T00:00:00+00:00".to_string())].into();
        let passed = Due::Skip { key: "summary".into(), at: at("2026-12-16T00:00:00Z") };
        assert!(skipped_by_person(&mut marks, &passed));
        assert!(marks.is_empty(), "the mark is used");
        assert!(!skipped_by_person(&mut marks, &passed), "the next missed fire is missed");
        let mut marks: HashMap<String, String> = [("summary".to_string(), "2026-12-17T00:00:00+00:00".to_string())].into();
        let earlier = Due::Skip { key: "summary".into(), at: at("2026-12-16T00:00:00Z") };
        assert!(!skipped_by_person(&mut marks, &earlier), "an earlier fire is not the one skipped");
        assert_eq!(marks.len(), 1, "the skip waits for its own fire");
        let due = Due::Fire { key: "summary".into(), at: at("2026-12-17T00:00:00Z"), late: true };
        assert!(skipped_by_person(&mut marks, &due));
    }
}

#[cfg(test)]
mod shown_version_tests {
    /// MC-441: a yes to a 다시 실행 preview runs only the job that preview showed: one changed while the check was open is refused;
    /// a yes from a screen too old to carry a version is taken as it was.
    #[test]
    fn a_job_changed_after_its_preview_is_refused() {
        assert!(super::changed_since_shown(Some("a1b2c3"), "ffee00"));
        assert!(!super::changed_since_shown(Some("a1b2c3"), "a1b2c3"));
        assert!(!super::changed_since_shown(None, "ffee00"));
    }
}

#[cfg(test)]
mod first_run_tests {
    use mighty_core::automation::records::RunRecord;
    use mighty_core::automation::watch::TriggerEvent;
    use mighty_core::locale::Locale;

    fn run(id: &str, reason: &str, retry_of: Option<&str>) -> RunRecord {
        serde_json::from_value(serde_json::json!({
            "id": id, "workspace": "w", "name": "PR", "origin": "app", "kind": "github", "reason": reason,
            "firedAt": "2026-12-17T00:00:00Z", "state": "done", "retryOf": retry_of,
        }))
        .unwrap()
    }

    /// MC-441: a 다시 실행 of a 다시 실행 is about the run the first one repeated: its subject, not the words 다시 실행; and a rerun's own
    /// record keeps the subject, so a later rerun still has it once the first run is no longer kept.
    #[test]
    fn a_rerun_of_a_rerun_is_about_the_first_run() {
        let first = run("a", "PR #7: Fix", None);
        let again = run("b", "다시 실행", Some("a"));
        let third = run("c", "다시 실행", Some("b"));
        let kept = [first.clone(), again.clone(), third.clone()];
        let get = |id: &str| kept.iter().find(|r| r.id == id);
        assert_eq!(super::first_run(&third, get).id, "a");
        assert_eq!(super::first_run(&first, get).id, "a");
        let gone = |id: &str| kept.iter().filter(|r| r.id != "a").find(|r| r.id == id);
        assert_eq!(super::first_run(&third, gone).id, "b", "followed back while kept");
        let looped = run("d", "x", Some("d"));
        assert_eq!(super::first_run(&looped, |_| Some(&looped)).id, "d");
        let l = Locale::new("ko");
        let event = TriggerEvent { title: "PR #7: Fix".into(), ..TriggerEvent::default() };
        assert_eq!(super::retry_reason(&l, Some(&event)), "PR #7: Fix");
        assert_eq!(super::retry_reason(&l, None), l.get("automation.reason.retry"));
    }
}

#[cfg(test)]
mod host_tests;

#[cfg(test)]
mod closed_tests;
