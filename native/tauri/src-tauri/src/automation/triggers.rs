//! MC-32's triggers while the app is open: a task per GitHub, Linear or standing-order trigger that is runnable (nothing runs for a
//! workspace without one), and the webhook listener while it is on and some webhook trigger listens.
//!
//! - GitHub and Linear are looked at every 5 minutes at most; the wait grows while nothing changes (to 30 minutes) or looks fail
//!   (offline, signed out: to an hour). A watch's first look only learns what is there; at most [`MAX_FIRES_A_LOOK`] new events fire
//!   per look, the rest are remembered as seen.
//! - A standing order's check runs in the workspace folder every `everyMinutes` (60 s limit); its agent wakes only when the output
//!   (with its exit code) changed, at most `dailyCap` times a day.
//! - MC-97: every event, whichever its source, goes through [`deliver`]: it is kept in the event inbox (event_inbox.rs), each trigger
//!   listening to it checks its `where`, and the ones it passes fire; what each did is noted beside the event.
//! - MC-98: a webhook's body is read into its event by its preset and `map` (`mighty_core::automation::mapping`); an MCP trigger
//!   calls its tool every `everyMinutes` (mcp_client.rs), compares the items with the last look's (`mcp_watch`) and delivers what
//!   changed, a few a look. A look that fails waits longer (as GitHub's, to an hour) and says why on the trigger's row and, once
//!   per change of reason, in the event inbox ([`problem_of`]).
//! - MC-103: with 앱이 꺼져 있어도 예약·트리거 실행 on, a closed app is started for these looks too (`wake`): each watch keeps when it
//!   looks next ([`closed_look`]), a server the OS started looks at what is due only and stays while a look runs ([`Looking`]).
//!   The webhook listener needs the app running all along; it is not woken.
//! - MC-99: an event that passed a trigger's `where` goes to its policy (policy.rs): it starts, waits for the person's approval or
//!   for a run to end, or is skipped, each noted in the inbox. An MCP look checks the server's own word on the tool first: one it
//!   marks as changing things is not called without `allowWrite`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use mighty_core::automation::checks::CheckKind;
use mighty_core::automation::condition;
use mighty_core::automation::mapping::{self, WebhookMap, WebhookPreset};
use mighty_core::automation::mcp_watch::{self, McpItem};
use mighty_core::automation::outside;
use mighty_core::automation::spec::{GitHubEvent, TriggerSource};
use mighty_core::automation::wake as wake_rules;
use mighty_core::automation::watch::{Backoff, Observed, PollOutcome, TriggerEvent};

use super::{Item, Job, lock, store, webhook};
use crate::event_inbox::{Outcome, TriggerOutcome};
use crate::host::Host;

/// The most events one look fires.
pub const MAX_FIRES_A_LOOK: usize = 3;
/// How long a standing order's check may run.
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
/// The wait before a watch's first look (the app's start is busy enough).
const FIRST_LOOK: Duration = Duration::from_secs(20);
/// MC-103: how long a look keeps a server the OS started (one that hangs does not keep it for good).
const LOOK_LIMIT: Duration = Duration::from_secs(5 * 60);

/// MC-144: how many of a webhook's calls were refused, and the last one's reason and time.
#[derive(Clone, Copy)]
struct RefusedCalls {
    count: usize,
    why: webhook::Refusal,
    at: DateTime<Local>,
}

#[derive(Default)]
struct Watches {
    /// Trigger key → (what it watches, as JSON; its task).
    tasks: Mutex<HashMap<String, (String, tauri::async_runtime::JoinHandle<()>)>>,
    /// The listener's settings and task, while it serves.
    listener: Mutex<Option<(store::Listener, tauri::async_runtime::JoinHandle<()>)>>,
    listener_error: Mutex<Option<String>>,
    /// Path id → (trigger key, secret), for the listening triggers.
    secrets: Mutex<HashMap<String, (String, String)>>,
    /// MC-144: path id → the secret it replaced and until when that is still taken.
    old_secrets: Mutex<HashMap<String, (String, DateTime<Utc>)>>,
    deliveries: Arc<webhook::Deliveries>,
    /// MC-144: path id → how many calls were refused since the app started, and the last one's reason and time.
    refused: Mutex<HashMap<String, RefusedCalls>>,
    /// MC-98: trigger key → why its source could not be read at its last look.
    problems: Mutex<HashMap<String, String>>,
    /// MC-103: the looks under way (or about to be), and when each began.
    looking: Mutex<HashMap<u64, std::time::Instant>>,
}

fn watches() -> &'static Watches {
    static WATCHES: OnceLock<Watches> = OnceLock::new();
    WATCHES.get_or_init(Watches::default)
}

/// MC-103: a look under way (or due at once): a server the OS started waits for it.
pub(crate) struct Looking(u64);

impl Looking {
    pub(crate) fn begin() -> Looking {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        lock(&watches().looking).insert(id, std::time::Instant::now());
        Looking(id)
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        lock(&watches().looking).remove(&self.0);
    }
}

/// Whether a look is under way (none longer than [`LOOK_LIMIT`]).
pub(crate) fn looking() -> bool {
    lock(&watches().looking).values().any(|began| began.elapsed() < LOOK_LIMIT)
}

/// Whether `job` is a trigger the app looks at now and then (or a folder it watches) and may.
fn watched(host: &Host, job: &Job) -> bool {
    job.runnable()
        && match &job.item {
            // MC-178: local folder & web watchers stop immediately when their bot sleeps or is deleted.
            Item::Trigger(t) if matches!(t.on, TriggerSource::Folder { .. } | TriggerSource::Web { .. }) => {
                super::folder::bot_watch_active(host, job)
            }
            Item::Trigger(t) => t.on.polled(),
            Item::Schedule(_) => false,
        }
}

/// MC-103: when a closed app is to look at its triggers next: None without one, or while 모두 멈춤 holds.
pub(crate) fn closed_look(host: &Host, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if super::paused() {
        return None;
    }
    let jobs = super::jobs();
    // A sleeping bot's trigger is looked at while the app is open, but nothing it finds may start the bot: no wake for it.
    let due = jobs.iter().filter(|j| watched(host, j) && !super::folder::bot_asleep(host, j) && super::policy::over(j).is_none());
    let due: Vec<&Job> = due.collect();
    super::with_state(|state| wake_rules::trigger_wake(due.iter().map(|j| kept_look(state, j, now)), now))
}

/// When `job` was to be looked at next, as its last look left it.
fn kept_look(state: &store::State, job: &Job, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let Item::Trigger(trigger) = &job.item else { return None };
    wake_rules::within(state.looks.get(&job.key).and_then(|look| look.next), now, longest_wait(&trigger.on))
}

/// The longest a trigger waits between looks.
fn longest_wait(on: &TriggerSource) -> Duration {
    let every = |minutes: u32| Duration::from_secs(u64::from(minutes) * 60);
    match on {
        TriggerSource::Standing { every_minutes, .. } => every(*every_minutes),
        TriggerSource::Mcp { every_minutes, .. } => every(*every_minutes).max(Backoff::MAX_FAILED),
        // Its wait grows to a day while it fails.
        TriggerSource::Web { .. } => every(mighty_core::automation::web_watch::MAX_WEB_MINUTES),
        _ => Backoff::MAX_FAILED,
    }
}

/// The tasks follow the runnable triggers; the listener follows its switch.
pub async fn sync(host: &Arc<Host>) {
    let jobs = super::jobs();
    let polled: Vec<&Job> = jobs.iter().filter(|j| watched(host, j)).collect();
    {
        let desired: Vec<(&str, String)> = polled.iter().map(|j| (j.key.as_str(), watch_shape(j))).collect();
        let mut tasks = lock(&watches().tasks);
        // MC-103: a trigger that was changed is not held to the pace it had.
        let changed: Vec<String> = desired
            .iter()
            .filter(|(key, shape)| tasks.get(*key).is_some_and(|(before, _)| before != shape))
            .map(|(key, _)| key.to_string())
            .collect();
        super::with_state(|state| state.looks.retain(|key, _| !changed.contains(key)));
        super::folder::keep_waiting(host, &desired.iter().map(|(key, _)| *key).collect::<Vec<_>>());
        retain_active_tasks(&mut tasks, &desired);
        for job in polled {
            if tasks.contains_key(&job.key) {
                continue;
            }
            // MC-103: a server the OS started keeps each watch's pace: it looks at what is due, and waits for that look.
            let kept = super::with_state(|state| state.looks.get(&job.key).cloned()).filter(|_| crate::server::started_for_schedules());
            let now = Utc::now();
            let next = kept.is_some().then(|| super::with_state(|state| kept_look(state, job, now))).flatten();
            let first = wake_rules::first_look(next, now, FIRST_LOOK);
            let looking = (first <= FIRST_LOOK).then(Looking::begin);
            let backoff = kept.map(|look| look.backoff).unwrap_or_default();
            let task = tauri::async_runtime::spawn(watch(Arc::downgrade(host), job.clone(), first, backoff, looking));
            tasks.insert(job.key.clone(), (watch_shape(job), task));
        }
    }
    let keys: Vec<String> = jobs.iter().filter(|j| matches!(j.item, Item::Trigger(_))).map(|j| j.key.clone()).collect();
    super::with_state(|state| state.keep_triggers(&keys));
    sync_listener(host, &jobs).await;
}

/// Every task and the listener stopped.
pub fn stop_all() {
    for (_, (_, task)) in lock(&watches().tasks).drain() {
        task.abort();
    }
    let serving = lock(&watches().listener).take();
    if let Some((_, task)) = serving {
        task.abort();
    }
}

fn retain_active_tasks(tasks: &mut HashMap<String, (String, tauri::async_runtime::JoinHandle<()>)>, desired: &[(&str, String)]) {
    tasks.retain(|key, (shape, task)| {
        let keep = !task.inner().is_finished() && desired.iter().any(|(k, s)| *k == key && s == shape);
        if !keep {
            task.abort();
        }
        keep
    });
}

fn watch_shape(job: &Job) -> String {
    match &job.item {
        Item::Trigger(t) => format!("{}|{}", serde_json::to_string(t).unwrap_or_default(), job.workspace_path),
        Item::Schedule(_) => String::new(),
    }
}

/// MC-140: how often a trigger that waits no more sees whether it was armed again.
const OVER_LOOK: Duration = Duration::from_secs(60);
/// How often a watch sees whether 모두 멈춤 was lifted.
const PAUSED_LOOK: Duration = Duration::from_secs(60);

/// MC-445: the looks a watch did not take while 모두 멈춤 held: one noted each time a look of its own pace came due, so the windows it
/// could not look in show in its check log (and the next report), counted as the looks it missed rather than once a minute.
#[derive(Debug, Default)]
struct PausedLooks {
    due: Option<std::time::Instant>,
}

impl PausedLooks {
    /// Whether a look of `pace` came due at `now` while paused (the first at once); the next is due a pace later.
    fn came_due(&mut self, now: std::time::Instant, pace: Duration) -> bool {
        if self.due.is_some_and(|due| now < due) {
            return false;
        }
        self.due = Some(now + pace);
        true
    }

    /// 모두 멈춤 lifted: the next pause starts counting afresh.
    fn lifted(&mut self) {
        self.due = None;
    }
}

/// The pace of a watch that 모두 멈춤 holds (its own `every_minutes`).
fn paused_pace(on: &TriggerSource) -> Duration {
    let minutes = match on {
        TriggerSource::Standing { every_minutes, .. }
        | TriggerSource::Mcp { every_minutes, .. }
        | TriggerSource::Web { every_minutes, .. } => *every_minutes,
        _ => 60,
    };
    Duration::from_secs(u64::from(minutes.max(1)) * 60)
}

async fn watch(weak: Weak<Host>, job: Job, first: Duration, mut backoff: Backoff, mut looking: Option<Looking>) {
    let Item::Trigger(trigger) = &job.item else { return };
    // MC-178: OS-event folder watching starts immediately and stays idle with zero polling timers.
    if let TriggerSource::Folder { path, patterns, debounce_secs, recursive } = &trigger.on {
        super::folder::watch(weak, job.clone(), path.clone(), patterns.clone(), *debounce_secs, *recursive, looking).await;
        return;
    }
    tokio::time::sleep(first).await;
    let mut paused_looks = PausedLooks::default();
    loop {
        let Some(host) = weak.upgrade() else { return };
        if host.closing() {
            return;
        }
        // MC-140: over, it looks at nothing until it is armed again.
        if super::policy::over(&job).is_some() {
            drop(host);
            looking = None;
            tokio::time::sleep(OVER_LOOK).await;
            continue;
        }
        if !super::paused() {
            paused_looks.lifted();
        }
        let under_way = looking.take().unwrap_or_else(Looking::begin);
        let wait = match &trigger.on {
            // MC-144: 모두 멈춤 runs no check and calls no tool; GitHub and Linear are looked at on, so what came meanwhile is known
            // (and noted as skipped) instead of starting all at once afterwards.
            // MC-445: each look that came due meanwhile is noted as one it could not take (paused), never left out of the log.
            TriggerSource::Standing { .. } | TriggerSource::Mcp { .. } | TriggerSource::Web { .. } if super::paused() => {
                if paused_looks.came_due(std::time::Instant::now(), paused_pace(&trigger.on)) {
                    super::checks::note_job(&host, &job, CheckKind::Paused, None, false);
                }
                PAUSED_LOOK
            }
            TriggerSource::Standing { command, every_minutes, daily_cap } => {
                standing(&host, &job, command, *daily_cap).await;
                Duration::from_secs(u64::from(*every_minutes) * 60)
            }
            TriggerSource::Github { events, repo } => backoff.after(github(&host, &job, events, repo.as_deref()).await),
            TriggerSource::Linear { states } => backoff.after(linear(&host, &job, states).await),
            // MC-98: its own pace; a failing look backs off as GitHub's does, never sooner than its pace.
            TriggerSource::Mcp { server, tool, args, every_minutes, item, allow_write, .. } => {
                let every = Duration::from_secs(u64::from(*every_minutes) * 60);
                match mcp(&host, &job, server, tool, args, item, *allow_write).await {
                    PollOutcome::Failed => backoff.after(PollOutcome::Failed).max(every),
                    outcome => {
                        backoff.after(outcome);
                        every
                    }
                }
            }
            // MC-178: no-code web page & RSS/Atom watcher with ETag/Last-Modified and exponential backoff.
            TriggerSource::Web { url, mode, every_minutes, selector, keywords } => {
                if !super::folder::bot_watch_active(&host, &job) {
                    return;
                }
                super::web::poll(&host, &job, url, *mode, *every_minutes, selector.as_deref(), keywords).await
            }
            // A webhook listens; MC-66: an event and a bot chain are fired where they happen; folder is handled above.
            TriggerSource::Webhook { .. } | TriggerSource::Event { .. } | TriggerSource::Bot { .. } | TriggerSource::Folder { .. } => {
                return;
            }
        };
        // MC-103: its pace outlives the app: the next wake is for the earliest of these.
        if !super::paused() {
            let next = chrono::Duration::from_std(wait).ok().map(|wait| Utc::now() + wait);
            super::with_state(|state| state.looks.insert(job.key.clone(), wake_rules::Look { next, backoff }));
            super::save_state(&host);
        }
        drop(under_way);
        drop(host);
        tokio::time::sleep(wait).await;
    }
}

/// MC-97: an event reached the automation layer: kept in the event inbox, then each of `jobs` (the triggers listening to its source
/// and type) checks its `where`. The ones it passes fire (`before` first, a chain's bookkeeping), unless `held` (past a look's few);
/// the others are noted with the condition that failed. MC-99: a passing one goes through its policy ([`super::policy::admit`]).
/// How many passed.
pub(crate) fn deliver(host: &Arc<Host>, jobs: &[Job], event: TriggerEvent, held: bool, before: impl Fn(&Job, &TriggerEvent)) -> usize {
    let inbox = crate::event_inbox::arrived(host, &event);
    let mut passed = 0;
    for job in jobs {
        let Item::Trigger(trigger) = &job.item else { continue };
        if let Some(miss) = condition::first_miss(&trigger.conditions, &event) {
            host.log.line(&format!("automation: '{}' skips {} ({} {} {})", job.name(), event.kind, miss.field, miss.op, miss.expected));
            crate::event_inbox::note(host, &inbox, TriggerOutcome { miss: Some(miss), ..TriggerOutcome::new(job, Outcome::Unmatched) });
            continue;
        }
        passed += 1;
        if held {
            crate::event_inbox::note(host, &inbox, TriggerOutcome::new(job, Outcome::Held));
            continue;
        }
        // MC-447: a one-time request's result is told once, in the chat it was asked in (or kept in its bot's report box).
        if let Some(reason) = crate::bot_once::arrived(host, job, &event) {
            crate::event_inbox::note(host, &inbox, TriggerOutcome { reason: Some(reason), ..TriggerOutcome::new(job, Outcome::Skipped) });
            continue;
        }
        before(job, &event);
        super::policy::admit(host, job, event.clone(), inbox.clone());
    }
    if passed > 0 {
        super::wake::found_something();
    }
    passed
}

/// What the inbox notes of a fire.
pub(crate) fn outcome_of(job: &Job, fired: super::fire::Fired) -> TriggerOutcome {
    use super::fire::FireOutcome;
    let (outcome, reason) = match fired.outcome {
        FireOutcome::Started => (Outcome::Fired, None),
        // MC-99: an emit fired another event (its words).
        FireOutcome::Emitted(words) | FireOutcome::Completed(words) => (Outcome::Fired, Some(words)),
        FireOutcome::Asleep(words) => (Outcome::Asleep, Some(words)),
        FireOutcome::OverBudget(words) => (Outcome::Budget, Some(words)),
        // MC-144: 모두 멈춤.
        FireOutcome::Quiet(words) => (Outcome::Skipped, Some(words)),
        FireOutcome::Failed(words) => (Outcome::Failed, Some(words)),
    };
    let run = Some(fired.id).filter(|id| !id.is_empty());
    TriggerOutcome { reason: reason.filter(|r| !r.is_empty()), run, ..TriggerOutcome::new(job, outcome) }
}

/// MC-97: 시험 실행: the inbox's event `id` run again against the trigger `key`, one it reached: its `where` checked again, then the
/// usual fire (a person's request, as 다시 실행 is). Refused when the event or the trigger is gone. The words of what happened.
pub async fn replay(host: &Arc<Host>, id: &str, key: &str) -> Result<String, String> {
    let l = host.locale;
    let record = crate::event_inbox::get(host, id).ok_or_else(|| l.get("automation.events.gone"))?;
    if !record.triggers.iter().any(|t| t.key == key) {
        return Err(l.get("automation.events.gone"));
    }
    // MC-98: a source that could not be read made no event to run again.
    if record.triggers.iter().filter(|t| t.key == key).all(|t| t.outcome == Outcome::Unreachable) {
        return Err(l.get("automation.events.unreachableNoReplay"));
    }
    let job = super::job(key).filter(|j| j.runnable()).ok_or_else(|| l.get("automation.events.gone"))?;
    let Item::Trigger(trigger) = &job.item else { return Err(l.get("automation.events.gone")) };
    if let Some(miss) = condition::first_miss(&trigger.conditions, &record.event) {
        let words = l.get_with(
            "automation.events.stillUnmatched",
            &[("condition", &format!("{} {} {}", miss.field, miss.op, miss.expected)), ("seen", miss.seen.as_deref().unwrap_or("-"))],
        );
        crate::event_inbox::note(
            host,
            id,
            TriggerOutcome { miss: Some(miss), replay: true, ..TriggerOutcome::new(&job, Outcome::Unmatched) },
        );
        return Ok(words);
    }
    let request = super::fire::FireRequest {
        job: job.clone(),
        reason: l.get("automation.reason.replay"),
        scheduled_for: None,
        event: Some(record.event.clone()),
        retry_of: None,
        asked: true,
    };
    let fired = super::fire::fire(host, request).await;
    let outcome = TriggerOutcome { replay: true, ..outcome_of(&job, fired) };
    let words = match &outcome.reason {
        Some(reason) => reason.clone(),
        None => l.get_with("automation.events.replayed", &[("name", job.name())]),
    };
    crate::event_inbox::note(host, id, outcome);
    Ok(words)
}

// ── a standing order ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// MC-445: what a standing order's look comes to in its check log: a check that could not run (`None`) could not look; an output the
/// same as before (or the first) is nothing new; a change is something found, woken or held by its daily cap.
fn standing_check(observed: Option<Observed>) -> CheckKind {
    match observed {
        None => CheckKind::Unreachable,
        Some(Observed::First | Observed::Same) => CheckKind::NothingNew,
        Some(Observed::Wake | Observed::Capped) => CheckKind::Found,
    }
}

/// MC-445: what an MCP watch's look comes to in its check log: a call that failed (`None`) could not look; no change is nothing new.
fn mcp_check(changes: Option<usize>) -> CheckKind {
    match changes {
        None => CheckKind::Unreachable,
        Some(0) => CheckKind::NothingNew,
        Some(_) => CheckKind::Found,
    }
}

/// MC-445: what a GitHub or Linear look comes to in its check log: a look that failed could not look, and so could one where only
/// some of its endpoints answered and none of them brought anything; a look that brought something is something found.
fn tracker_check(outcome: PollOutcome, partly_failed: bool) -> CheckKind {
    match outcome {
        PollOutcome::Changed => CheckKind::Found,
        PollOutcome::Failed => CheckKind::Unreachable,
        PollOutcome::Unchanged if partly_failed => CheckKind::Unreachable,
        PollOutcome::Unchanged => CheckKind::NothingNew,
    }
}

/// MC-445: a GitHub or Linear look noted in the job's check log; what it came to, for its backoff.
fn noted(host: &Arc<Host>, job: &Job, outcome: PollOutcome, partly_failed: bool) -> PollOutcome {
    super::checks::note_job(host, job, tracker_check(outcome, partly_failed), None, false);
    outcome
}

async fn standing(host: &Arc<Host>, job: &Job, command: &str, cap: u32) {
    let folder = std::path::Path::new(&job.workspace_path);
    if !folder.is_dir() {
        super::checks::note_job(host, job, standing_check(None), None, false);
        return;
    }
    let mut request = crate::repo_tasks::shell_request(command, folder);
    for (key, value) in crate::repo_tasks::login_shell_env(host, Some(folder)).await {
        request = request.env(key, value);
    }
    let outcome = mighty_delegation::run_actions::run_bounded(host.processes.as_ref(), request, CHECK_TIMEOUT).await;
    if let Some(error) = &outcome.error {
        host.log.line(&format!("automation: standing order '{}' did not start: {error}", job.name()));
        super::checks::note_job(host, job, standing_check(None), None, false);
        return;
    }
    let output = format!("{}\n[exit {}]", outcome.output.trim_end(), outcome.exit_code.map_or("-".into(), |c| c.to_string()));
    let today = Local::now().format("%Y-%m-%d").to_string();
    let observed = super::with_state(|state| state.standing.entry(job.key.clone()).or_default().observe(&output, &today, cap));
    super::save_state(host);
    // MC-445: each look in the job's check log, so a check that ran and found nothing is told from one that could not run.
    super::checks::note_job(host, job, standing_check(Some(observed)), None, false);
    match observed {
        Observed::Wake => {
            let tail: String = {
                let chars: Vec<char> = output.chars().collect();
                chars[chars.len().saturating_sub(2_000)..].iter().collect()
            };
            // MC-97: a check's change, about the trigger's own check. MC-101: with its command, for a request's `{{check.command}}`.
            let fields = [
                ("check.command".to_string(), command.to_string()),
                ("check.output".to_string(), tail.clone()),
                ("check.exit".to_string(), outcome.exit_code.map_or("-".into(), |c| c.to_string())),
            ];
            let event = TriggerEvent {
                id: format!("check:{}", mighty_core::automation::watch::output_hash(&output)),
                title: host.locale.get("automation.reason.changed"),
                detail: tail,
                fields: fields.into_iter().collect(),
                ..TriggerEvent::default()
            }
            .with_envelope("check", "check.output.changed", job.name(), None);
            deliver(host, std::slice::from_ref(job), event, false, |_, _| {});
        }
        Observed::Capped => host.log.line(&format!("automation: standing order '{}' changed, daily cap reached", job.name())),
        Observed::First | Observed::Same => {}
    }
}

/// A standing order's wakes today.
pub fn wakes_today(key: &str) -> u32 {
    let today = Local::now().format("%Y-%m-%d").to_string();
    super::with_state(|state| state.standing.get(key).map_or(0, |s| s.wakes_today(&today)))
}

// ── GitHub ───────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn workspace(host: &Host, id: &str) -> Option<mighty_core::model::Workspace> {
    host.view().snapshot.workspace(id).cloned()
}

async fn github(host: &Arc<Host>, job: &Job, events: &[GitHubEvent], repo: Option<&str>) -> PollOutcome {
    let gh = match repo {
        // MC-64: a named repository (a bot's own), whatever the workspace's folder is.
        Some(repo) => super::github::Gh::for_repo(host, repo),
        None => match workspace(host, &job.workspace) {
            Some(found) => super::github::Gh::for_workspace(host, &found).await,
            None => return noted(host, job, PollOutcome::Failed, false),
        },
    };
    let gh = match gh {
        Ok(gh) => gh,
        Err(error) => {
            host.log.line(&format!("automation: GitHub trigger '{}': {error}", job.name()));
            return noted(host, job, PollOutcome::Failed, false);
        }
    };
    let (mut changed, mut failed) = (false, 0);
    for event in events {
        let asked = *event;
        let key = format!("{}#{}", job.key, event.name());
        let endpoint = super::github::endpoint(*event, &gh.repo);
        let etag = super::with_state(|state| state.etags.get(&key).and_then(|e| e.get(&endpoint)).map(str::to_string));
        let answer = match gh.look(host, &endpoint, etag.as_deref()).await {
            Ok(answer) => answer,
            Err(error) => {
                host.log.line(&format!("automation: GitHub trigger '{}' {}: {error}", job.name(), event.name()));
                failed += 1;
                continue;
            }
        };
        if answer.status == 304 {
            continue;
        }
        // MC-445: an empty or broken answer is a look that failed (its ETag not kept, so the next look reads it afresh).
        if !super::github::readable(*event, &answer.body) {
            host.log.line(&format!("automation: GitHub trigger '{}' {}: no readable answer", job.name(), event.name()));
            failed += 1;
            continue;
        }
        let found = super::github::events_of(*event, &gh.repo, &answer.body);
        let fresh = super::with_state(|state| {
            state.etags.entry(key.clone()).or_default().set(&endpoint, answer.etag());
            state.seen.entry(key.clone()).or_default().new_of(found.iter().map(|e| e.id.as_str()))
        });
        super::save_state(host);
        // Oldest first; MC-97: each new one reaches the inbox, the ones the trigger's `where` takes fire, a few a look.
        let mut passed = 0;
        for mut event in found.into_iter().rev().filter(|e| fresh.contains(&e.id)) {
            if asked == GitHubEvent::ReviewRequested {
                let pr = match event.fields.get("pr.number") {
                    Some(number) => gh.look(host, &format!("repos/{}/pulls/{number}", gh.repo), None).await.ok(),
                    None => None,
                };
                let pr = pr.filter(|answer| answer.status == 200);
                if super::github::review_is_outside(pr.as_ref().map(|answer| &answer.body)) {
                    mighty_core::automation::outside::mark_outside(&mut event);
                }
            }
            passed += deliver(host, std::slice::from_ref(job), event, passed >= MAX_FIRES_A_LOOK, |_, _| {});
        }
        changed |= passed > 0;
    }
    let outcome = if failed == events.len() && failed > 0 {
        PollOutcome::Failed
    } else if changed {
        PollOutcome::Changed
    } else {
        PollOutcome::Unchanged
    };
    noted(host, job, outcome, failed > 0)
}

// ── Linear ───────────────────────────────────────────────────────────────────────────────────────────────────────────────

async fn linear(host: &Arc<Host>, job: &Job, states: &[String]) -> PollOutcome {
    use crate::trackers::IssueTracker as _;
    let Some(found) = workspace(host, &job.workspace) else { return noted(host, job, PollOutcome::Failed, false) };
    let listed = match crate::trackers::tracker_for(host, &found, "linear").await {
        Ok(tracker) => tracker.list(&crate::trackers::IssueQuery { filter: "all".into(), text: String::new() }).await,
        Err(error) => Err(error),
    };
    let issues = match listed {
        Ok(issues) => issues,
        Err(error) => {
            host.log.line(&format!("automation: Linear trigger '{}': {error}", job.name()));
            return noted(host, job, PollOutcome::Failed, false);
        }
    };
    let pairs: Vec<(String, String)> = issues.iter().map(|i| (i.key.clone(), i.state.clone().unwrap_or_default())).collect();
    let entered = super::with_state(|state| state.linear.entry(job.key.clone()).or_default().entering(&pairs, states));
    super::save_state(host);
    let mut passed = 0;
    for key in &entered {
        let Some(issue) = issues.iter().find(|i| &i.key == key) else { continue };
        let state = issue.state.clone().unwrap_or_default();
        // MC-97: an issue that entered a state, with its values for a `where` and the prompt.
        let fields = [
            ("issue.key", issue.key.clone()),
            ("issue.title", issue.title.clone()),
            ("issue.state", state.clone()),
            ("issue.url", issue.url.clone().unwrap_or_default()),
            ("issue.priority", issue.priority.clone().unwrap_or_default()),
            ("state", state.clone()),
            ("labels", issue.labels.join(",")),
        ];
        let event = TriggerEvent {
            id: key.clone(),
            title: format!("{}: {} ({state})", issue.key, issue.title),
            url: issue.url.clone(),
            fields: fields.into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.to_string(), v)).collect(),
            ..TriggerEvent::default()
        }
        .with_envelope("linear", "linear.issue.state_changed", &issue.key, None);
        passed += deliver(host, std::slice::from_ref(job), event, passed >= MAX_FIRES_A_LOOK, |_, _| {});
    }
    noted(host, job, if passed > 0 { PollOutcome::Changed } else { PollOutcome::Unchanged }, false)
}

// ── MC-98: an MCP tool ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Why the trigger `key`'s source could not be read at its last look, if it could not.
pub fn problem_of(key: &str) -> Option<String> {
    lock(&watches().problems).get(key).cloned()
}

/// The trigger's source read again, or not: its problem kept for its row, and noted in the event inbox when it is new or changed.
fn set_problem(host: &Arc<Host>, job: &Job, source: &str, problem: Option<String>) {
    set_problem_for(host, job, source, "mcp.poll.failed", problem);
}

/// Shared problem reporter for MCP, Folder, and Web triggers.
pub(crate) fn set_problem_for(host: &Arc<Host>, job: &Job, source: &str, event_type: &str, problem: Option<String>) {
    let changed = {
        let mut problems = lock(&watches().problems);
        match &problem {
            Some(words) => problems.insert(job.key.clone(), words.clone()).as_deref() != Some(words.as_str()),
            None => problems.remove(&job.key).is_some(),
        }
    };
    if !changed {
        return;
    }
    crate::native::touch(host, crate::settings::SURFACE);
    let Some(words) = problem else { return };
    host.log.line(&format!("automation: trigger '{}' ({event_type}): {words}", job.name()));
    let event = TriggerEvent {
        id: format!("unreachable:{}", mighty_core::automation::watch::output_hash(&words)),
        title: words.clone(),
        ..TriggerEvent::default()
    }
    .with_envelope(source, event_type, job.name(), None);
    crate::event_inbox::unreachable(host, job, &event, &words);
}

async fn mcp(
    host: &Arc<Host>,
    job: &Job,
    server: &str,
    tool: &str,
    args: &serde_json::Value,
    item: &McpItem,
    allow_write: bool,
) -> PollOutcome {
    let source = format!("mcp:{server}");
    let folder = Some(std::path::Path::new(&job.workspace_path)).filter(|f| !job.workspace_path.is_empty() && f.is_dir());
    let called = crate::mcp_client::call_tool(host, folder, server, tool, args, allow_write).await;
    let items = called.and_then(|result| {
        mcp_watch::items_of(&result, &item.list).cloned().ok_or_else(|| {
            let list = if item.list.trim().is_empty() { "/".to_string() } else { item.list.clone() };
            crate::mcp_client::McpError::NoList(list)
        })
    });
    let items = match items {
        Ok(items) => items,
        Err(error) => {
            set_problem(host, job, &source, Some(error.words(&host.locale, server, tool)));
            super::checks::note_job(host, job, mcp_check(None), None, false);
            return PollOutcome::Failed;
        }
    };
    set_problem(host, job, &source, None);
    let found = super::with_state(|state| state.mcp.entry(job.key.clone()).or_default().look(&items, item));
    super::save_state(host);
    // MC-445: each look in the job's check log: nothing new, or what it found.
    super::checks::note_job(host, job, mcp_check(Some(found.len())), None, false);
    // In the list's order; each reaches the inbox, the ones the trigger's `where` takes fire, a few a look.
    let mut passed = 0;
    for change in &found {
        let event = mcp_watch::event_of(server, item, change);
        passed += deliver(host, std::slice::from_ref(job), event, passed >= MAX_FIRES_A_LOOK, |_, _| {});
    }
    if found.is_empty() { PollOutcome::Unchanged } else { PollOutcome::Changed }
}

// ── the webhook listener ─────────────────────────────────────────────────────────────────────────────────────────────────

/// The keychain item of a webhook trigger's secret.
fn secret_item(path_id: &str) -> String {
    format!("automation.webhook.{path_id}")
}

/// MC-144: the keychain item of the secret a trigger's own replaced: `<RFC 3339 end>\n<secret>`.
fn old_secret_item(path_id: &str) -> String {
    format!("automation.webhook.{path_id}.old")
}

/// MC-144: how long a replaced secret is still taken.
pub const OLD_SECRET_HOURS: i64 = 24;

/// MC-144: a kept old secret as read back: the secret and its end; None when it is damaged or its time is past.
fn old_secret_of(kept: &str, now: DateTime<Utc>) -> Option<(String, DateTime<Utc>)> {
    let (until, secret) = kept.split_once('\n')?;
    let until = DateTime::parse_from_rfc3339(until).ok()?.with_timezone(&Utc);
    (!secret.trim().is_empty() && now < until).then(|| (secret.trim().to_string(), until))
}

/// A webhook trigger's secret, made and kept in the keychain the first time.
pub async fn secret_of(host: &Arc<Host>, key: &str) -> Result<String, String> {
    let id = webhook::path_id(key);
    if let Some((_, secret)) = lock(&watches().secrets).get(&id) {
        return Ok(secret.clone());
    }
    let vault = crate::remote::secret_vault(host);
    let (item, old_item) = (secret_item(&id), old_secret_item(&id));
    let (made, old) = tauri::async_runtime::spawn_blocking(move || match vault.load(&item) {
        Some(secret) if !secret.trim().is_empty() => {
            let old = vault.load(&old_item).and_then(|kept| old_secret_of(&kept, Utc::now()));
            Ok((secret, old))
        }
        _ => {
            let secret = webhook::new_secret();
            vault.save(&item, &secret).map(|()| (secret, None)).map_err(|e| e.to_string())
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(old) = old {
        lock(&watches().old_secrets).insert(id.clone(), old);
    }
    note_key_made(host, &id, false);
    lock(&watches().secrets).insert(id, (key.to_string(), made.clone()));
    Ok(made)
}

/// MC-185: when a webhook key was made: now for a new or replaced one (`replaced`), now for one first seen without a record.
fn note_key_made(host: &Host, id: &str, replaced: bool) {
    let changed = super::with_state(|state| {
        if !replaced && state.webhook_keys.contains_key(id) {
            return false;
        }
        state.webhook_keys.insert(id.to_string(), Utc::now().to_rfc3339());
        true
    });
    if changed {
        super::save_state(host);
    }
}

/// MC-185: how many days ago the webhook trigger `key`'s key was made (None before the app has kept it).
pub fn key_age_days(key: &str) -> Option<i64> {
    let id = webhook::path_id(key);
    let made = super::with_state(|state| state.webhook_keys.get(&id).cloned())?;
    let made = DateTime::parse_from_rfc3339(&made).ok()?.with_timezone(&Utc);
    Some((Utc::now() - made).num_days())
}

/// MC-144: 키 바꾸기: a new secret for the webhook trigger `key`. The old one is taken for [`OLD_SECRET_HOURS`] more, so the sender
/// has time to change it. A secret replaced twice within that time keeps the newest of the old ones only.
pub async fn rotate_secret(host: &Arc<Host>, key: &str) -> Result<String, String> {
    let old = secret_of(host, key).await?;
    let id = webhook::path_id(key);
    let until = Utc::now() + chrono::Duration::hours(OLD_SECRET_HOURS);
    let vault = crate::remote::secret_vault(host);
    let (item, old_item) = (secret_item(&id), old_secret_item(&id));
    let kept = format!("{}\n{old}", until.to_rfc3339());
    let made = tauri::async_runtime::spawn_blocking(move || {
        let secret = webhook::new_secret();
        // The old one first: a save that fails between the two leaves the sender's secret working.
        vault.save(&old_item, &kept).map_err(|e| e.to_string())?;
        vault.save(&item, &secret).map(|()| secret).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    lock(&watches().old_secrets).insert(id.clone(), (old, until));
    note_key_made(host, &id, true);
    lock(&watches().secrets).insert(id, (key.to_string(), made.clone()));
    host.log.line(&format!("automation: the webhook secret of {key} was replaced"));
    Ok(made)
}

/// MC-144: the calls to the webhook trigger `key` refused since the app started, in the app's language.
pub fn refused_words(locale: &mighty_core::locale::Locale, key: &str) -> Option<String> {
    let RefusedCalls { count, why, at } = *lock(&watches().refused).get(&webhook::path_id(key))?;
    let reason = locale.get(match why {
        webhook::Refusal::Signature => "automation.webhook.refused.signature",
        webhook::Refusal::Time => "automation.webhook.refused.time",
        webhook::Refusal::TooMany => "automation.webhook.refused.tooMany",
    });
    let time = at.format("%m-%d %H:%M").to_string();
    Some(locale.get_with("automation.webhook.refused", &[("count", &count.to_string()), ("reason", &reason), ("time", &time)]))
}

/// The listener's address of a trigger.
pub fn address(port: u16, key: &str) -> String {
    format!("http://127.0.0.1:{port}/hooks/{}", webhook::path_id(key))
}

/// Why the listener is not listening, when it should be.
pub fn listener_error() -> Option<String> {
    lock(&watches().listener_error).clone()
}

pub fn listening() -> Option<u16> {
    lock(&watches().listener).as_ref().map(|(settings, _)| settings.port)
}

struct AppRouter {
    host: Weak<Host>,
}

impl webhook::Router for AppRouter {
    fn secret(&self, id: &str) -> Option<String> {
        let (key, secret) = lock(&watches().secrets).get(id).cloned()?;
        super::job(&key).filter(Job::runnable).map(|_| secret)
    }

    fn secrets(&self, id: &str) -> Vec<String> {
        let Some(secret) = self.secret(id) else { return vec![] };
        let old = lock(&watches().old_secrets).get(id).filter(|(_, until)| Utc::now() < *until).map(|(old, _)| old.clone());
        std::iter::once(secret).chain(old).collect()
    }

    fn timestamp_required(&self, id: &str) -> bool {
        // GitHub signs its body alone and cannot send a time.
        super::webhook_timestamp() && !self.told_by_body(id)
    }

    fn told_by_body(&self, id: &str) -> bool {
        let github = |job: &Job| matches!(&job.item, Item::Trigger(t) if matches!(&t.on, TriggerSource::Webhook { preset: WebhookPreset::Github, .. }));
        lock(&watches().secrets).get(id).and_then(|(key, _)| super::job(key)).is_some_and(|j| github(&j))
    }

    fn first(&self, id: &str, keys: &[String]) -> bool {
        let Some(host) = self.host.upgrade() else { return false };
        let Some((key, _)) = lock(&watches().secrets).get(id).cloned() else { return false };
        let fresh = super::with_state(|state| {
            let seen = state.seen.entry(format!("{key}#webhook")).or_default();
            // Every key is kept, one of them seen or not.
            let new = keys.iter().filter(|k| seen.first(k)).count();
            new == keys.len()
        });
        super::save_state(&host);
        fresh
    }

    fn refused(&self, id: &str, why: webhook::Refusal) {
        {
            let mut refused = lock(&watches().refused);
            let count = refused.get(id).map_or(0, |r| r.count) + 1;
            refused.insert(id.to_string(), RefusedCalls { count, why, at: Local::now() });
        }
        if let Some(host) = self.host.upgrade() {
            crate::native::touch(&host, crate::settings::SURFACE);
        }
    }

    fn deliver(&self, delivery: webhook::Delivery) {
        let Some(host) = self.host.upgrade() else { return };
        let Some((key, _)) = lock(&watches().secrets).get(&delivery.id).cloned() else { return };
        let Some(job) = super::job(&key) else { return };
        let Item::Trigger(trigger) = &job.item else { return };
        let TriggerSource::Webhook { preset, map } = &trigger.on else { return };
        let event = webhook_event(job.name(), *preset, map, delivery);
        deliver(&host, std::slice::from_ref(&job), event, false, |_, _| {});
    }
}

/// A delivery to the webhook trigger `name` as its event. MC-66: a JSON body's values are the prompt's `{{data.…}}`; MC-97: the
/// sender's event name is `webhook.event`; MC-98: its preset and `map` read the type, subject, title, link, actor and more fields
/// from the body (`webhook.received`, about the delivery's id, when they give none).
fn webhook_event(name: &str, preset: WebhookPreset, map: &WebhookMap, delivery: webhook::Delivery) -> TriggerEvent {
    let detail: String = String::from_utf8_lossy(&delivery.body).chars().take(mighty_core::automation::watch::MAX_EVENT_CHARS).collect();
    let body = serde_json::from_slice::<serde_json::Value>(&delivery.body).unwrap_or(serde_json::Value::Null);
    let mut fields = mighty_core::automation::watch::data_fields(&body);
    let header = delivery.event.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(200).collect::<String>());
    if let Some(header) = &header {
        fields.insert("webhook.event".into(), header.clone());
    }
    let mapped = mapping::apply(preset, map, &body, header.as_deref());
    fields.extend(mapped.fields);
    let title = mapped.title.or(header).unwrap_or_else(|| "webhook".into());
    let subject = mapped.subject.unwrap_or_else(|| delivery.delivery.clone());
    let mut event = TriggerEvent { id: delivery.delivery, title, url: mapped.url, detail, fields, ..TriggerEvent::default() }
        .with_envelope(&format!("webhook:{name}"), &mapped.kind, &subject, mapped.actor.as_deref());
    // MC-144: a GitHub body says whether its author is of the repository. What a map put there itself does not count.
    event.fields.remove(outside::OUTSIDE);
    if super::github::body_is_outside(&body) {
        outside::mark_outside(&mut event);
    }
    event
}

async fn sync_listener(host: &Arc<Host>, jobs: &[Job]) {
    let settings = super::listener_settings();
    let hooks: Vec<&Job> = jobs.iter().filter(|j| j.runnable() && matches!(&j.item, Item::Trigger(t) if t.on.is_webhook())).collect();
    for job in &hooks {
        if let Err(error) = secret_of(host, &job.key).await {
            host.log.line(&format!("automation: webhook secret for '{}' not kept: {error}", job.name()));
        }
    }
    let wanted = settings.enabled && !hooks.is_empty() && host.may_listen();
    let current = lock(&watches().listener).as_ref().map(|(s, _)| *s);
    if wanted && current == Some(settings) {
        return;
    }
    let serving = lock(&watches().listener).take();
    if let Some((_, task)) = serving {
        task.abort();
    }
    *lock(&watches().listener_error) = None;
    if !wanted {
        return;
    }
    // Bound inside the app's runtime, whatever thread calls.
    match webhook::bind(settings.port).await {
        Ok((listener, _)) => {
            let router: Arc<dyn webhook::Router> = Arc::new(AppRouter { host: Arc::downgrade(host) });
            let task = tauri::async_runtime::spawn(webhook::serve(listener, router, watches().deliveries.clone()));
            *lock(&watches().listener) = Some((settings, task));
            host.log.line(&format!("automation: webhook listener on 127.0.0.1:{}", settings.port));
        }
        Err(error) => {
            *lock(&watches().listener_error) = Some(error.to_string());
            host.log.line(&format!("automation: webhook listener not started: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery(event: Option<&str>, body: &str) -> webhook::Delivery {
        webhook::Delivery { id: "abc".into(), delivery: "d-1".into(), event: event.map(str::to_string), body: body.as_bytes().to_vec() }
    }

    /// MC-98: a webhook's event: the generic one as before, a preset's read from the body, the body's values as `data.*` either way.
    #[test]
    fn a_webhook_s_body_is_read_into_its_event() {
        let plain = webhook_event("deploy", WebhookPreset::Generic, &WebhookMap::default(), delivery(Some("deploy"), r#"{"env":"prod"}"#));
        assert_eq!((plain.kind.as_str(), plain.subject.as_str(), plain.title.as_str()), ("webhook.received", "d-1", "deploy"));
        assert_eq!(plain.source, "webhook:deploy");
        assert_eq!((plain.value("data.env"), plain.value("webhook.event")), (Some("prod"), Some("deploy")));
        let body = r#"{"event":"task.stage_changed","actor":"kim","task":{"key":"MC-12","title":"Fix","stage":"review",
            "previous_stage":"in_progress","labels":["bug"],"url":"https://w.dev/MC-12"}}"#;
        let task = webhook_event("board", WebhookPreset::Mightywork, &WebhookMap::default(), delivery(None, body));
        assert_eq!(
            (task.kind.as_str(), task.subject.as_str(), task.actor.as_deref()),
            ("mightywork.task.stage_changed", "MC-12", Some("kim"))
        );
        assert_eq!(
            (task.value("task.from"), task.value("task.to"), task.value("data.event")),
            (Some("in_progress"), Some("review"), Some("task.stage_changed"))
        );
        assert_eq!((task.title.as_str(), task.url.as_deref()), ("MC-12 Fix", Some("https://w.dev/MC-12")));
        let not_json = webhook_event("x", WebhookPreset::Github, &WebhookMap::default(), delivery(Some("ping"), "zen"));
        assert_eq!((not_json.kind.as_str(), not_json.subject.as_str()), ("github.ping", "d-1"), "the header alone");
    }

    /// MC-144: a GitHub body's author outside the repository marks the event.
    #[test]
    fn a_webhook_s_outside_author_marks_its_event() {
        let outside = |body: &str| {
            outside::is_outsider(&webhook_event("x", WebhookPreset::Github, &WebhookMap::default(), delivery(Some("issues"), body)))
        };
        assert!(outside(r#"{"issue":{"author_association":"NONE"}}"#));
        assert!(!outside(r#"{"issue":{"author_association":"OWNER"}}"#));
        // A comment by someone outside on the owner's issue.
        assert!(outside(r#"{"issue":{"author_association":"OWNER"},"comment":{"author_association":"FIRST_TIMER"}}"#));
        assert!(!outside(r#"{"action":"published"}"#));
    }

    /// MC-144: a replaced secret is taken until its end.
    #[test]
    fn a_replaced_secret_has_an_end() {
        let now = Utc::now();
        let kept = format!("{}\nold", (now + chrono::Duration::hours(1)).to_rfc3339());
        assert_eq!(old_secret_of(&kept, now).map(|(s, _)| s).as_deref(), Some("old"));
        assert!(old_secret_of(&kept, now + chrono::Duration::hours(2)).is_none());
        assert!(old_secret_of("damaged", now).is_none() && old_secret_of(&kept.replace("old", ""), now).is_none());
    }

    /// A deleted or changed trigger's watch is stopped, not only forgotten: left running it would fire beside the new one.
    #[tokio::test]
    async fn the_watch_of_a_deleted_or_changed_trigger_is_stopped() {
        let watch = |shape: &str| {
            let (held, ended) = tokio::sync::oneshot::channel::<()>();
            let task = tauri::async_runtime::spawn(async move {
                std::future::pending::<()>().await;
                drop(held);
            });
            ((shape.to_string(), task), ended)
        };
        let ((deleted, deleted_ends), (changed, changed_ends)) = (watch("a"), watch("b"));
        let mut tasks = HashMap::from([("deleted".to_string(), deleted), ("changed".to_string(), changed)]);
        retain_active_tasks(&mut tasks, &[("changed", "b2".to_string())]);
        assert!(tasks.is_empty(), "sync starts the changed one anew");
        for (name, ends) in [("deleted", deleted_ends), ("changed", changed_ends)] {
            let ended = tokio::time::timeout(Duration::from_secs(5), ends).await;
            assert!(matches!(ended, Ok(Err(_))), "the {name} trigger's watch went on");
        }
    }

    /// MC-178: a folder watcher that exited early (e.g. missing folder at start) is dropped by sync so it restarts.
    #[tokio::test]
    async fn finished_watcher_handle_is_dropped_so_sync_restarts_it() {
        let mut tasks: HashMap<String, (String, tauri::async_runtime::JoinHandle<()>)> = HashMap::new();
        let early_exit = tauri::async_runtime::spawn(async {});
        let still_running = tauri::async_runtime::spawn(async {
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        // Wait until the early-exit task finishes.
        for _ in 0..50 {
            if early_exit.inner().is_finished() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(early_exit.inner().is_finished(), "early-exit watcher should have completed");
        assert!(!still_running.inner().is_finished(), "healthy watcher should still be running");

        tasks.insert("folder-missing".into(), ("shape-a".into(), early_exit));
        tasks.insert("folder-healthy".into(), ("shape-b".into(), still_running));

        let desired = vec![("folder-missing", "shape-a".to_string()), ("folder-healthy", "shape-b".to_string())];
        retain_active_tasks(&mut tasks, &desired);

        assert!(!tasks.contains_key("folder-missing"), "finished watcher must be dropped so sync respawns it");
        assert!(tasks.contains_key("folder-healthy"), "running watcher with matching shape must stay");

        for (_, (_, handle)) in tasks.drain() {
            handle.abort();
        }
    }
}

#[cfg(test)]
mod paused_looks_tests {
    use std::time::{Duration, Instant};

    use super::PausedLooks;

    /// MC-445: while 모두 멈춤 holds, a watch notes one look it could not take each time one of its own pace comes due (the first at
    /// once), not one each minute it waits; lifted, the next pause counts afresh.
    #[test]
    fn a_paused_watch_notes_each_look_it_missed_once() {
        let mut looks = PausedLooks::default();
        let start = Instant::now();
        let hour = Duration::from_secs(3600);
        assert!(looks.came_due(start, hour), "the first look it skips");
        let minutes: Vec<bool> = (1..60).map(|m| looks.came_due(start + Duration::from_secs(60 * m), hour)).collect();
        assert!(minutes.iter().all(|due| !due), "not each minute it waits");
        assert!(looks.came_due(start + hour, hour), "the next look of its pace");
        looks.lifted();
        assert!(looks.came_due(start + hour + Duration::from_secs(60), hour), "a new pause notes at once");
        assert_eq!(
            super::paused_pace(
                &serde_json::from_value(serde_json::json!({"type": "web", "url": "https://a.example", "everyMinutes": 30})).unwrap()
            ),
            Duration::from_secs(1800)
        );
    }
}

#[cfg(test)]
mod look_checks_tests {
    use mighty_core::automation::checks::CheckKind;
    use mighty_core::automation::watch::Observed;

    /// MC-445: a standing order's and an MCP watch's looks reach the check log as the web watch's do: one that could not run or call
    /// could not look; one that ran and saw no change is nothing new; a change is something found.
    #[test]
    fn a_standing_order_and_an_mcp_watch_tell_a_look_that_failed_from_one_with_nothing_new() {
        assert_eq!(super::standing_check(None), CheckKind::Unreachable);
        assert_eq!(super::standing_check(Some(Observed::First)), CheckKind::NothingNew);
        assert_eq!(super::standing_check(Some(Observed::Same)), CheckKind::NothingNew);
        assert_eq!(super::standing_check(Some(Observed::Wake)), CheckKind::Found);
        assert_eq!(super::standing_check(Some(Observed::Capped)), CheckKind::Found);
        assert_eq!(super::mcp_check(None), CheckKind::Unreachable);
        assert_eq!(super::mcp_check(Some(0)), CheckKind::NothingNew);
        assert_eq!(super::mcp_check(Some(2)), CheckKind::Found);
    }

    /// MC-445: a GitHub or Linear look reaches the check log too: one that failed, or where some endpoints did not answer and the
    /// rest brought nothing, could not look; one that answered and brought nothing is nothing new; one that brought something found it.
    #[test]
    fn a_github_or_linear_look_tells_a_failed_look_from_one_with_nothing_new() {
        use mighty_core::automation::watch::PollOutcome;
        assert_eq!(super::tracker_check(PollOutcome::Failed, false), CheckKind::Unreachable);
        assert_eq!(super::tracker_check(PollOutcome::Unchanged, true), CheckKind::Unreachable);
        assert_eq!(super::tracker_check(PollOutcome::Unchanged, false), CheckKind::NothingNew);
        assert_eq!(super::tracker_check(PollOutcome::Changed, true), CheckKind::Found);
        assert_eq!(super::tracker_check(PollOutcome::Changed, false), CheckKind::Found);
    }
}
