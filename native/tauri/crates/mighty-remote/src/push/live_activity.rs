//! The iPhone's Live Activity while the app is closed (MC-287): the host keeps a board of its own running tasks, built from the
//! live progress updates and the alerts it sends anyway, and sends the board as a Live Activity update through the relay (FCM HTTP v1
//! `apns.live_activity_token`) to every phone that registered [`LIVE_ACTIVITY`].
//!
//! The relay, FCM and APNs never read a task: the board is sealed under the phone's push key ([`crate::push::seal::seal_live`]) and
//! the relay puts the envelope in an otherwise empty `content-state`. The widget opens it with the key the app keeps for it and draws
//! the tasks (mobile/modules/live-progress/ios/MightyLiveRemote.swift). Everything in the user's language (the phase words, "+2단계
//! 더", the summary) the widget writes from words the app gave it, so the board here carries no text of the host's own.
//!
//! The shape follows the app's own board (mobile/src/lib/push/live-activity.ts `liveActivityTaskFor` and `LiveBoard`): waiting
//! tasks first, then running, then results, at most [`MAX_TASKS`], the first one with its short step list.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::push::message::{self, BUTTONS_NONE, PushChoices, PushMessage, PushPermission};
use crate::push::planner::{clip, one_line};
use crate::push::progress::{LiveProgressMessage, PHASE_STOPPED, PHASE_WAITING, PROGRESS_CARD_TIMEOUT_MS};
use crate::push::seal::MAXIMUM_LIVE_PLAINTEXT;

/// The registration kind of a phone whose Live Activity takes remote updates.
pub const LIVE_ACTIVITY: &str = "liveActivity";
/// Two updates of the board at least this far apart: APNs throttles a Live Activity updated more often.
pub const LIVE_ACTIVITY_INTERVAL_MS: i64 = 5_000;
/// A run that starts waiting or ends goes out sooner, at high priority.
pub const LIVE_ACTIVITY_URGENT_INTERVAL_MS: i64 = 1_000;
/// How long a completed or failed run's result stays on the board (the app's `LIVE_ACTIVITY_RESULT_DISMISS_SEC`).
pub const LIVE_ACTIVITY_RESULT_MS: i64 = 5 * 60 * 1000;
/// Tasks the board carries; the widget draws three rows.
pub const MAX_TASKS: usize = 3;
/// The longest plan drawn as one cell per step (the app's `MAX_ACTIVITY_SEGMENTS`).
pub const MAX_SEGMENTS: usize = 40;
/// Rows of the first task's step list (the app's `MAX_STEP_ROWS`).
pub const MAX_ROWS: usize = 4;
const MAX_TITLE: usize = 60;
const MAX_LINE: usize = 90;
const MAX_LABEL: usize = 40;
const MAX_STEP_NAME: usize = 48;

pub const PHASE_COMPLETED: &str = "completed";
pub const PHASE_FAILED: &str = "failed";

/// MC-569: `req.buttons` of a question answered by its choices, which ride along as `opts`. An app that does not know it shows
/// no buttons.
pub const BUTTONS_CHOICES: &str = "choices";
/// The choices the activity has room for beside its open button.
const MAX_CHOICES: usize = 2;
const MAX_CHOICE: usize = 24;

/// APNs priorities: 10 is budgeted by iOS, so only a change the user should see at once takes it.
pub const PRIORITY_HIGH: u8 = 10;
pub const PRIORITY_LOW: u8 = 5;

/// One update to send: the board's JSON (to be sealed per phone), its APNs priority and when the activity reads stale.
#[derive(Clone, PartialEq, Eq)]
pub struct LiveActivityUpdate {
    pub plaintext: Vec<u8>,
    pub priority: u8,
    /// Seconds since the epoch; None for a board of results only (nothing more is coming).
    pub stale_date: Option<i64>,
    /// Seconds since the epoch: APNs drops an older update that arrives after a newer one.
    pub timestamp: i64,
}

impl std::fmt::Debug for LiveActivityUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LiveActivityUpdate {{ {} bytes, priority: {} }}", self.plaintext.len(), self.priority)
    }
}

/// Where a plan step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Failed,
    Done,
    Current,
    Pending,
}

/// What the board knows of one session.
#[derive(Clone, PartialEq, Eq)]
struct Task {
    session_id: String,
    title: String,
    host: String,
    phase: String,
    percent: u8,
    step: u32,
    total: u32,
    /// The steps code (`push::steps`), when it matches `total`.
    steps: Option<String>,
    /// Step names by 0-based plan index.
    labels: Vec<Option<String>>,
    line: String,
    started_at_ms: i64,
    result: Option<String>,
    request: Option<PushPermission>,
    /// The choices of a question whose `request` has [`BUTTONS_CHOICES`].
    choices: Option<PushChoices>,
}

/// One request a session waits on, as its task shows it.
struct Ask {
    /// The id of the alert that told of it (`request:<runId>:<id>`).
    id: String,
    line: String,
    request: Option<PushPermission>,
    choices: Option<PushChoices>,
}

struct Entry {
    task: Task,
    /// MC-571: the requests still waiting, the newest last; the task shows that one.
    asks: Vec<Ask>,
    order: u64,
    settled_ms: Option<i64>,
}

/// The host's board of running tasks for the phones' Live Activity.
#[derive(Default)]
pub struct LiveActivityBoard {
    entries: HashMap<String, Entry>,
    next_order: u64,
    dirty: bool,
    urgent: bool,
    last_sent_ms: i64,
}

fn host_line(host_name: &str, workspace: &str) -> String {
    let host = clip(&one_line(host_name), 40);
    let workspace = clip(&one_line(workspace), 40);
    match (host.is_empty(), workspace.is_empty()) {
        (false, false) => format!("{host} · {workspace}"),
        (false, true) => host,
        _ => workspace,
    }
}

/// `clip` with an ellipsis, as the app cuts its texts.
fn cut(text: &str, max: usize) -> String {
    let text = one_line(text);
    if text.chars().count() <= max { text } else { format!("{}…", text.chars().take(max - 1).collect::<String>()) }
}

fn settled(phase: &str) -> bool {
    phase == PHASE_COMPLETED || phase == PHASE_FAILED
}

/// 0 waiting, 1 running, 2 a result: the board's order.
fn tier_of(phase: &str) -> u8 {
    if phase == PHASE_WAITING {
        0
    } else if settled(phase) {
        2
    } else {
        1
    }
}

impl LiveActivityBoard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets every task (phone remote access went off).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn put(&mut self, task: Task, now_ms: i64) {
        let prior = self.entries.get(&task.session_id).map(|e| (e.order, e.task.phase.clone(), e.settled_ms, e.task == task));
        if prior.as_ref().is_some_and(|(_, _, _, same)| *same) {
            return;
        }
        let order = match &prior {
            Some((order, ..)) => *order,
            None => {
                self.next_order += 1;
                self.next_order
            }
        };
        let was = prior.as_ref().map(|(_, phase, ..)| phase.as_str());
        // A run the phone has not seen, one that starts waiting and one that ends: the user should see these at once.
        let moved = was.is_none_or(|was| tier_of(was) != tier_of(&task.phase));
        self.urgent |= moved && (was.is_none() || task.phase == PHASE_WAITING || settled(&task.phase));
        let settled_ms = settled(&task.phase).then(|| prior.as_ref().and_then(|(_, _, at, _)| *at).unwrap_or(now_ms));
        let asks = match self.entries.remove(&task.session_id) {
            Some(entry) if settled_ms.is_none() => entry.asks,
            _ => vec![],
        };
        self.entries.insert(task.session_id.clone(), Entry { task, asks, order, settled_ms });
        self.dirty = true;
    }

    fn remove(&mut self, session_id: &str) {
        if self.entries.remove(session_id).is_some() {
            self.dirty = true;
        }
    }

    /// A live progress update the host sent: the run's task now (a `stopped` takes it off).
    pub fn progress(&mut self, message: &LiveProgressMessage, now_ms: i64) {
        let prior = self.entries.get(&message.session_id).map(|e| &e.task);
        if message.progress.phase == PHASE_STOPPED {
            // A run that ended keeps its result on the board for a while: the `stopped` that follows its completed alert (even one
            // held back by the update interval) must not take the result off before any update said the run ended.
            if !prior.is_some_and(|task| settled(&task.phase)) {
                self.remove(&message.session_id);
            }
            return;
        }
        // A question the run still waits on keeps its text and its buttons: the progress update of the same wait carries neither.
        let asked = prior
            .filter(|task| message.progress.phase == PHASE_WAITING && task.phase == PHASE_WAITING && task.request.is_some())
            .map(|task| (task.line.clone(), task.request.clone(), task.choices.clone()));
        let progress = &message.progress;
        let (step, total) = match (progress.step, progress.total) {
            (Some(step), Some(total)) if total > 0 && step > 0 => (step.min(total), total),
            _ => (0, 0),
        };
        let mut labels: Vec<Option<String>> = vec![];
        if let Some(window) = &progress.labels {
            for (index, text) in window.texts.iter().enumerate() {
                let at = window.from as usize + index;
                if labels.len() <= at {
                    labels.resize(at + 1, None);
                }
                labels[at] = (!text.is_empty()).then(|| text.clone());
            }
        }
        if let Some(label) = progress.label.as_deref().filter(|l| !l.is_empty())
            && step > 0
        {
            let at = step as usize - 1;
            if labels.len() <= at {
                labels.resize(at + 1, None);
            }
            labels[at].get_or_insert_with(|| label.to_string());
        }
        let mut line = if message.summary.is_empty() { progress.label.clone().unwrap_or_default() } else { message.summary.clone() };
        let (mut request, mut choices) = (None, None);
        if let Some((asked_line, asked_request, asked_choices)) = asked {
            line = asked_line;
            request = asked_request;
            choices = asked_choices;
        }
        let task = Task {
            session_id: message.session_id.clone(),
            title: message.title.clone(),
            host: host_line(&message.host_name, &message.workspace),
            phase: progress.phase.clone(),
            percent: progress.percent.min(100),
            step,
            total,
            steps: progress.steps.clone().filter(|s| total > 0 && s.len() == total as usize),
            labels,
            line,
            started_at_ms: progress.started_at_ms.unwrap_or(0),
            result: None,
            request,
            choices,
        };
        self.put(task, now_ms);
    }

    /// An alert the host sent: a result shows on the board for a few minutes, a question waits on the run's task, a lost sign-in
    /// takes it off. A question about a run the board does not show adds nothing (as on the app's board).
    pub fn alert(&mut self, message: &PushMessage, now_ms: i64) {
        let prior = self.entries.get(&message.session_id).map(|e| e.task.clone());
        let base = |phase: &str| -> Task {
            let mut task = prior.clone().unwrap_or_else(|| Task {
                session_id: message.session_id.clone(),
                title: message.title.clone(),
                host: host_line(&message.host_name, &message.workspace),
                phase: phase.to_string(),
                percent: 0,
                step: 0,
                total: 0,
                steps: None,
                labels: vec![],
                line: String::new(),
                started_at_ms: 0,
                result: None,
                request: None,
                choices: None,
            });
            task.phase = phase.to_string();
            if !message.title.is_empty() {
                task.title = message.title.clone();
            }
            task
        };
        match message.kind.as_str() {
            message::COMPLETED | message::FAILED => {
                let mut task = base(if message.kind == message::COMPLETED { PHASE_COMPLETED } else { PHASE_FAILED });
                if task.phase == PHASE_COMPLETED {
                    task.percent = 100;
                }
                task.result = Some(message.summary.clone()).filter(|s| !s.is_empty()).or_else(|| Some(task.line.clone()));
                task.request = None;
                task.choices = None;
                self.put(task, now_ms);
            }
            message::PERMISSION | message::QUESTION | message::PLAN if prior.is_some() => {
                let mut task = base(PHASE_WAITING);
                task.line = message.summary.clone();
                task.request = message.permission.clone().filter(|p| p.buttons != BUTTONS_NONE && !p.request_id.is_empty());
                task.choices = None;
                if let Some(ask) = message.ask.as_ref().filter(|ask| !ask.choices.options.is_empty()) {
                    task.request = Some(PushPermission {
                        request_id: ask.request_id.clone(),
                        run_id: ask.run_id.clone(),
                        buttons: BUTTONS_CHOICES.into(),
                    });
                    task.choices = Some(ask.choices.clone());
                }
                let ask =
                    Ask { id: message.id.clone(), line: task.line.clone(), request: task.request.clone(), choices: task.choices.clone() };
                self.put(task, now_ms);
                if let Some(entry) = self.entries.get_mut(&message.session_id) {
                    entry.asks.retain(|held| held.id != ask.id);
                    entry.asks.push(ask);
                }
            }
            message::RESOLVED => self.answered(message, now_ms),
            message::SIGNIN => self.remove(&message.session_id),
            _ => {}
        }
    }

    /// MC-571: a request answered anywhere leaves the board; the newest one still waiting takes its place, or none does.
    fn answered(&mut self, message: &PushMessage, now_ms: i64) {
        let Some(entry) = self.entries.get_mut(&message.session_id) else { return };
        let Some(at) = entry.asks.iter().position(|ask| message.id.strip_prefix("resolved:") == Some(ask.id.as_str())) else { return };
        let shown = at + 1 == entry.asks.len();
        entry.asks.remove(at);
        if !shown || entry.task.phase != PHASE_WAITING {
            return;
        }
        let mut task = entry.task.clone();
        (task.line, task.request, task.choices) = match entry.asks.last() {
            Some(ask) => (ask.line.clone(), ask.request.clone(), ask.choices.clone()),
            None => (String::new(), None, None),
        };
        self.put(task, now_ms);
    }

    /// Drops results shown long enough.
    fn prune(&mut self, now_ms: i64) {
        let before = self.entries.len();
        self.entries.retain(|_, entry| entry.settled_ms.is_none_or(|at| now_ms - at < LIVE_ACTIVITY_RESULT_MS));
        if self.entries.len() != before {
            self.dirty = true;
        }
    }

    /// Whether an update waits to go out at `now_ms` (or soon: the hub looks again every few seconds while one does).
    pub fn pending(&self) -> bool {
        self.dirty && !self.entries.is_empty()
    }

    /// The update to send now, if the board changed and the last one went out long enough ago. With no task left nothing is sent: the
    /// last results stay on the lock screen, and the phone's other computers may still have tasks on the same activity.
    pub fn take(&mut self, now_ms: i64) -> Option<LiveActivityUpdate> {
        self.prune(now_ms);
        if !self.dirty {
            return None;
        }
        if self.entries.is_empty() {
            self.dirty = false;
            self.urgent = false;
            return None;
        }
        let wait = if self.urgent { LIVE_ACTIVITY_URGENT_INTERVAL_MS } else { LIVE_ACTIVITY_INTERVAL_MS };
        if now_ms - self.last_sent_ms < wait {
            return None;
        }
        let priority = if self.urgent { PRIORITY_HIGH } else { PRIORITY_LOW };
        self.dirty = false;
        self.urgent = false;
        self.last_sent_ms = now_ms;
        let ongoing = self.entries.values().any(|e| !settled(&e.task.phase));
        Some(LiveActivityUpdate {
            plaintext: self.encode(),
            priority,
            stale_date: ongoing.then_some((now_ms + PROGRESS_CARD_TIMEOUT_MS) / 1000),
            timestamp: now_ms / 1000,
        })
    }

    /// The board as the widget reads it, within [`MAXIMUM_LIVE_PLAINTEXT`]: `{"v":1,"tasks":[…],"more":n}`.
    fn encode(&self) -> Vec<u8> {
        let mut ordered: Vec<&Entry> = self.entries.values().collect();
        ordered.sort_by_key(|e| (tier_of(&e.task.phase), e.order));
        let more = ordered.len().saturating_sub(MAX_TASKS);
        let mut tasks: Vec<Value> = ordered.iter().take(MAX_TASKS).enumerate().map(|(i, e)| task_json(&e.task, i == 0)).collect();
        let mut more = more;
        let doc = |tasks: &[Value], more: usize| serde_json::to_vec(&json!({"v": 1, "tasks": tasks, "more": more})).unwrap_or_default();
        // As the app fits its state: the other tasks lose their second lines, then the first its step list, then the last rows go.
        let mut data = doc(&tasks, more);
        if data.len() > MAXIMUM_LIVE_PLAINTEXT {
            for task in tasks.iter_mut().skip(1) {
                if let Some(task) = task.as_object_mut() {
                    task.remove("next");
                    task.insert("line".into(), json!(""));
                    task.insert("host".into(), json!(""));
                }
            }
            data = doc(&tasks, more);
        }
        if data.len() > MAXIMUM_LIVE_PLAINTEXT
            && let Some(first) = tasks.first_mut().and_then(Value::as_object_mut)
        {
            first.remove("rows");
            first.remove("more");
            data = doc(&tasks, more);
        }
        while data.len() > MAXIMUM_LIVE_PLAINTEXT && tasks.len() > 1 {
            tasks.pop();
            more += 1;
            data = doc(&tasks, more);
        }
        if data.len() > MAXIMUM_LIVE_PLAINTEXT
            && let Some(first) = tasks.first_mut().and_then(Value::as_object_mut)
        {
            // One task with very long words: its texts are cut harder rather than nothing going out.
            for key in ["title", "host", "step", "next", "line", "result"] {
                if let Some(text) = first.get(key).and_then(Value::as_str) {
                    let short = cut(text, 24);
                    first.insert(key.into(), json!(short));
                }
            }
            data = doc(&tasks, more);
        }
        data
    }
}

/// Every plan step's state: from the steps code when it matches the count, else `total` steps up to the current one; a completed run
/// has every step done, and a running one with none in progress works on its first pending step (the app's `resolveSteps`).
fn plan(task: &Task) -> Vec<Step> {
    let mut plan: Vec<Step> = match &task.steps {
        Some(code) => code
            .chars()
            .map(|c| {
                if c.is_ascii_lowercase() {
                    Step::Done
                } else if c.is_ascii_uppercase() {
                    Step::Current
                } else if ('5'..='8').contains(&c) {
                    Step::Failed
                } else {
                    Step::Pending
                }
            })
            .collect(),
        None if task.total > 0 => (1..=task.total.min(1000))
            .map(|i| match i.cmp(&task.step) {
                std::cmp::Ordering::Less => Step::Done,
                std::cmp::Ordering::Equal => Step::Current,
                std::cmp::Ordering::Greater => Step::Pending,
            })
            .collect(),
        None => return vec![],
    };
    if task.phase == PHASE_COMPLETED {
        return plan.into_iter().map(|s| if s == Step::Failed { s } else { Step::Done }).collect();
    }
    if !plan.contains(&Step::Current)
        && let Some(next) = plan.iter().position(|s| *s == Step::Pending)
    {
        plan[next] = Step::Current;
    }
    plan
}

/// The step the card is about: the current one, else the first pending, else the last.
fn focus(plan: &[Step]) -> usize {
    plan.iter()
        .position(|s| *s == Step::Current)
        .or_else(|| plan.iter().position(|s| *s == Step::Pending))
        .unwrap_or(plan.len().saturating_sub(1))
}

/// A step's name as the card shows it: one line, without the panel's "3. " number; None when nothing is left.
fn step_name(raw: Option<&String>) -> Option<String> {
    let raw = raw?;
    let trimmed = raw.trim_start();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    let rest = &trimmed[digits..];
    let unnumbered =
        if digits > 0 && rest.starts_with('.') && rest[1..].starts_with(char::is_whitespace) { rest[1..].trim_start() } else { raw };
    let name = cut(unnumbered, MAX_STEP_NAME);
    (!name.is_empty()).then_some(name)
}

fn code(step: Step, failed: bool) -> &'static str {
    match step {
        Step::Done => "d",
        Step::Current if failed => "f",
        Step::Current => "c",
        Step::Pending => "p",
        Step::Failed => "f",
    }
}

/// One task as the widget reads it (`MightyLiveRemote.RemoteTask`): `step` is the focus step's name (the widget puts the phase's
/// word in front of it or in its place), `line` what the run does now (empty: the widget's "working" words).
fn task_json(task: &Task, first: bool) -> Value {
    let plan = plan(task);
    let failed = task.phase == PHASE_FAILED;
    let done = settled(&task.phase);
    let waiting = task.phase == PHASE_WAITING;
    let at = (!plan.is_empty()).then(|| focus(&plan));
    let focus_name = at.and_then(|at| step_name(task.labels.get(at).and_then(Option::as_ref)));
    let mut out = json!({
        "s": task.session_id,
        "title": cut(&task.title, MAX_TITLE),
        "host": cut(&task.host, MAX_TITLE),
        "phase": task.phase,
        "pct": if task.phase == PHASE_COMPLETED { 100 } else { task.percent },
        "i": task.step,
        "n": task.total,
        "seg": if plan.len() <= MAX_SEGMENTS { plan.iter().map(|s| code(*s, failed)).collect::<String>() } else { String::new() },
        "step": focus_name.unwrap_or_default(),
        "line": cut(&task.line, MAX_LINE),
        "start": task.started_at_ms,
    });
    let object = out.as_object_mut().expect("an object");
    if done {
        object.insert("result".into(), json!(cut(task.result.as_deref().unwrap_or(&task.line), MAX_LINE)));
    }
    // The short step list: the step before the focus, the focus and the next two, of those with a name (two at least).
    if let Some(at) = at
        && !done
        && !waiting
    {
        let mut rows = vec![];
        let mut last = 0usize;
        for index in at.saturating_sub(1)..=(at + MAX_ROWS - 2) {
            let Some(step) = plan.get(index) else { continue };
            let Some(label) = step_name(task.labels.get(index).and_then(Option::as_ref)) else { continue };
            rows.push((cut(&label, MAX_LABEL), *step));
            last = index;
        }
        if rows.len() >= 2 {
            let current = rows.iter().position(|(_, s)| *s == Step::Current);
            if let Some(current) = current
                && let Some((next, _)) = rows.iter().skip(current + 1).find(|(_, s)| *s == Step::Pending)
            {
                object.insert("next".into(), json!(next));
            }
            if first {
                let more = plan.len() - 1 - last;
                object.insert(
                    "rows".into(),
                    Value::Array(rows.iter().map(|(label, s)| json!({"label": label, "state": code(*s, false)})).collect()),
                );
                if more > 0 {
                    object.insert("more".into(), json!(more));
                }
            }
        }
    }
    let labels: Option<Vec<String>> =
        task.choices.as_ref().map(|choices| choices.options.iter().take(MAX_CHOICES).map(|label| cut(label, MAX_CHOICE)).collect());
    // Two buttons that read the same would not say which choice each sends: the card opens the app instead.
    if waiting
        && let Some(request) = &task.request
        && labels.as_ref().is_none_or(|labels| message::all_differ(labels))
    {
        object.insert("req".into(), json!({"requestId": request.request_id, "runId": request.run_id, "buttons": request.buttons}));
        if let Some(labels) = labels {
            object.insert("opts".into(), json!(labels));
        }
    }
    out
}
