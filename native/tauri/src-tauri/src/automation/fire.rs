//! MC-32: one fire of a schedule or trigger, and its record following the pane.
//!
//! MC-455: the daily budget only warns: a run that would pass it (the usage ledger's spend today plus this agent's average run,
//! `mighty_delegation::compare`'s estimate) says so in the log and runs; the ledger's notification tells the person. A fresh pane is made (in its own worktree when asked) or a
//! heartbeat finds its named pane (made once when missing), and the prompt goes through the composer's own path (a busy pane queues
//! it). The record then follows the pane's events: a card waiting (told to the phone and the OS at once), the run's end with its
//! cost, and a pull request link the pane printed.
//!
//! MC-99: by the action's kind (`do`):
//! - `ask`: as above.
//! - `run`: its one command filled from the event (a value missing refuses it) and framed ("run exactly this"), sent the same way.
//! - `develop`: a worktree of its own, through the machinery a person's 새 worktree에서 실행 uses: a bot's job runs as that bot's
//!   child in a new worktree beside its pane (`delegation::start_human_child`, as the composer's second send does), another a fresh
//!   pane made in its own worktree (`pane_worktree::create_without_asking`, as a workspace in worktree mode makes one); never in the
//!   workspace folder itself. The request carries the worktree steps (`mighty_core::automation::action`). When its run ends the
//!   app event `bot.develop.done` or `bot.develop.failed` follows, about the event's subject, with the pull request link and the
//!   branch when known (an `event` trigger on `bot.develop.*` takes it).
//! - `emit`: no pane: another event through chain.rs's own path.
//!
//! Whatever ends a run tells the policy (policy.rs), so what waited for it may start.

use std::collections::HashSet;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use mighty_core::automation::action::{self as acts, Place};
use mighty_core::automation::checks::CheckKind;
use mighty_core::automation::engine;
use mighty_core::automation::outside;
use mighty_core::automation::records::{RecordState, RunRecord};
use mighty_core::automation::spec::{ActionKind, FireMode};
use mighty_core::automation::watch::{TriggerEvent, prompt_with_event};
use mighty_core::control::events::{BlockReason, ControlEvent, EventBody, PaneState, StateEvent};
use mighty_delegation::compare::{budget_warning, estimate_run_cost};

use super::{Job, awaiting_start, publish, with_history};
use crate::host::Host;

/// The characters of a failed run's reason its record keeps.
const ERROR_CHARS: usize = 400;

/// What fires.
pub struct FireRequest {
    pub job: Job,
    /// Why, in a few words (`예약`, `놓친 예약`, a PR's title).
    pub reason: String,
    pub scheduled_for: Option<DateTime<Utc>>,
    pub event: Option<TriggerEvent>,
    pub retry_of: Option<String>,
    /// A person asked for it (다시 실행, 지금 실행): a sleeping bot takes it (MC-84).
    pub asked: bool,
}

/// MC-97: what a fire came to, for the event inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FireOutcome {
    /// Its pane has the prompt (or queued it).
    Started,
    /// Skipped: its bot is asleep (the words saying so).
    Asleep(String),
    /// Skipped: the schedule's precheck broke (before MC-455, also a run past the daily budget or its bot's own).
    OverBudget(String),
    /// MC-144: not started, and nothing wrong: 모두 멈춤 is on, or the schedule's precheck found nothing to do.
    Quiet(String),
    /// It could not start (no pane, the prompt not sent).
    Failed(String),
    /// MC-99: an emit sent its event (the words saying which and to how many).
    Emitted(String),
    /// MC-187: a step recipe ran to completion without starting a work step.
    Completed(String),
}

/// MC-99: a `develop` on its way: what its end event says.
#[derive(Debug, Clone)]
struct Develop {
    /// The event's subject (`PR#12`, `MC-7`), its type and source.
    subject: String,
    kind: String,
    /// The bot it works for (`@name`), else none.
    bot: Option<String>,
    job: String,
    workspace: String,
    /// How many actions in a row made the event it works on (its end event goes one deeper).
    depth: u32,
    /// MC-144: someone outside made that event.
    outside: bool,
}

/// The develops whose run has not ended, by record id.
static DEVELOPS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Develop>>> =
    std::sync::LazyLock::new(Default::default);

/// A fire's record id and what it came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fired {
    pub id: String,
    pub outcome: FireOutcome,
}

/// A fire that does not run (missed while the app was closed with `catchUp: skip`): its record and event.
pub fn skip(host: &Host, job: &Job, reason: String, scheduled_for: Option<DateTime<Utc>>) -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let record = with_history(host, |h| engine::skip(h, &job.reference(), reason, scheduled_for, id, Utc::now()));
    publish(host, "skipped", &record);
    record.id
}

/// MC-455: a run that would pass the daily budget is only warned about (a log line; the ledger notifies the person once when the
/// day's spend crosses it). It still runs.
fn warn_over_budget(host: &Arc<Host>, job: &Job) {
    let action = job.action();
    let (records, spent, budget) = crate::usage_report::budget_reading(host);
    let estimate = estimate_run_cost(&records, action.agent(), action.model.as_deref());
    if let Some(warning) = budget_warning(spent, budget, &[estimate]) {
        host.log.line(&format!(
            "automation: '{}' runs past the daily budget (${:.2} spent, ${:.2} budget): a warning only",
            job.name(),
            warning.spent,
            warning.budget
        ));
    }
}

/// The pane a heartbeat wakes: the workspace's agent pane with that title; MC-58: or, for `@handle`, the bot of that name in any
/// workspace.
pub(crate) fn heartbeat_pane(host: &Host, workspace: &str, title: &str) -> Option<String> {
    let view = host.view();
    if title.trim_start().starts_with('@') {
        return view.snapshot.bot_pane(title).map(|s| s.id().to_string());
    }
    view.snapshot
        .sessions()
        .iter()
        .find(|s| s.workspace_id() == workspace && s.kind() == "claude" && s.title().trim() == title.trim())
        .map(|s| s.id().to_string())
}

fn fail(host: &Arc<Host>, id: &str, error: String) {
    settle_failed(host, with_history(host, |h| engine::fail(h, id, &error, Utc::now())));
}

/// MC-442: the record `id`'s request was refused by the window it was sent to: it never started there (a start failure, not a run that
/// failed).
fn not_started(host: &Arc<Host>, id: &str, error: String) {
    settle_failed(host, with_history(host, |h| engine::not_started(h, id, &error, Utc::now())));
}

fn settle_failed(host: &Arc<Host>, record: Option<RunRecord>) {
    if let Some(record) = record {
        host.log.line(&format!("automation: '{}' failed to start", record.name));
        publish(host, "finished", &record);
        // MC-73: a bot's run that could not start is a ❌ report.
        crate::bot_report::on_record(host, &record);
        ended(host, &record);
    }
}

/// MC-99: a record settled: a develop's end event goes out, and the policy hears its run ended.
fn ended(host: &Arc<Host>, record: &RunRecord) {
    let develop = super::lock(&DEVELOPS).remove(&record.id);
    if let Some(develop) = develop {
        develop_ended(host, record, develop);
    }
    super::policy::released(host, record);
}

/// MC-99: `bot.develop.done` (or `.failed`) about the develop's subject, from its bot (`bot:@name`, else `app`), with the run's
/// pull request link and its branch when known.
fn develop_ended(host: &Arc<Host>, record: &RunRecord, develop: Develop) {
    let done = record.state == RecordState::Done;
    let mut fields = std::collections::BTreeMap::new();
    let mut put = |key: &str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            fields.insert(key.to_string(), value);
        }
    };
    let pr = record.url.clone().filter(|u| u.contains("/pull/") || u.contains("/merge_requests/"));
    let branch = record.pane.as_deref().and_then(|pane| {
        let view = host.view();
        view.snapshot.session(pane).and_then(|s| s.pane_worktree.as_ref().map(|w| w.branch().to_string()))
    });
    put("develop.pr", pr.clone());
    put("develop.branch", branch);
    put("develop.rule", Some(develop.job.clone()));
    put("develop.workspace", Some(develop.workspace.clone()));
    put("develop.of", Some(develop.kind.clone()));
    put("develop.error", record.error.clone());
    put("bot.handle", develop.bot.as_deref().map(|b| b.trim_start_matches('@').to_string()));
    let outcome = if done { "done" } else { "failed" };
    let name = format!("bot.develop.{outcome}");
    let source = develop.bot.as_deref().map_or_else(|| "app".to_string(), |b| format!("bot:{b}"));
    let mut event = TriggerEvent {
        id: format!("develop:{}", record.id),
        title: format!("{} · {} {outcome}", develop.subject, develop.job),
        url: pr,
        fields,
        ..TriggerEvent::default()
    }
    .with_envelope(&source, &name, &develop.subject, develop.bot.as_deref());
    event.fields.insert("event.depth".into(), (develop.depth + 1).to_string());
    if develop.outside {
        outside::mark_outside(&mut event);
    }
    super::chain::deliver_named(host, &name, event);
}

/// MC-144: the first value of `event` the run's command may not take.
fn unsafe_value(action: &mighty_core::automation::spec::Action, event: Option<&TriggerEvent>) -> Option<(String, &'static str)> {
    outside::unsafe_value(action.with.command.as_deref().unwrap_or(""), event?)
}

/// Fires `request`: its record's id and what it came to.
pub async fn fire(host: &Arc<Host>, request: FireRequest) -> Fired {
    let FireRequest { job, reason, scheduled_for, event, retry_of, asked } = request;
    let action = job.action().clone();
    // MC-144: 모두 멈춤: nothing starts on its own, not even an event.
    if !asked && super::paused() {
        let words = host.locale.get("automation.paused.skip");
        if action.kind != ActionKind::Emit && event.is_none() {
            let id = skip(host, &job, words.clone(), scheduled_for);
            super::note_chosen_skip(host, &id);
            super::checks::note_job(host, &job, CheckKind::Paused, None, false);
        }
        return Fired { id: String::new(), outcome: FireOutcome::Quiet(words) };
    }
    // MC-99: an emit runs no agent: another event, and nothing to record.
    if action.kind == ActionKind::Emit && action.steps.is_empty() {
        let outcome = match super::chain::emit_action(host, &job, &action, event.as_ref()) {
            Ok(words) => FireOutcome::Emitted(words),
            Err(words) => FireOutcome::Failed(words),
        };
        return Fired { id: String::new(), outcome };
    }
    // MC-64: a bot asleep skips; MC-84: a person's own request reaches a sleeping bot. MC-455: no budget, the bot's own or the
    // daily one, skips a run: it only warns.
    let bot = action.bot();
    let asleep = !asked && bot.as_deref().is_some_and(|handle| super::bot_asleep(host, handle));
    let unavailable = bot.clone().and_then(|handle| super::bot_unavailable_for(host, &handle, !asked));
    // MC-144: a schedule's precheck, once nothing else holds it back (a person's own 지금 실행 goes without it).
    let mut broken = None;
    if !asked && unavailable.is_none() {
        match super::precheck::check(host, &job).await {
            super::precheck::Verdict::Go => {}
            super::precheck::Verdict::Nothing(code) => {
                let words = host.locale.get_with("automation.precheck.nothing", &[("code", &code.to_string())]);
                host.log.line(&format!("automation: '{}' has nothing to do (precheck exit {code})", job.name()));
                let id = uuid::Uuid::new_v4().simple().to_string();
                let (reference, reason) = (job.reference(), words.clone());
                let record = with_history(host, |h| engine::skip_quietly(h, &reference, reason, scheduled_for, id, Utc::now()));
                publish(host, "skipped", &record);
                // MC-445: a look that said nothing to do: kept quietly.
                super::checks::note_job(host, &job, CheckKind::NothingNew, Some(&record.id), false);
                return Fired { id: String::new(), outcome: FireOutcome::Quiet(words) };
            }
            super::precheck::Verdict::Broken(why) => {
                broken = Some(host.locale.get_with("automation.precheck.broken", &[("reason", &why)]));
            }
        }
        // Paused while the precheck ran.
        if super::paused() {
            let words = host.locale.get("automation.paused.skip");
            let id = skip(host, &job, words.clone(), scheduled_for);
            super::note_chosen_skip(host, &id);
            super::checks::note_job(host, &job, CheckKind::Paused, None, false);
            return Fired { id: String::new(), outcome: FireOutcome::Quiet(words) };
        }
    }
    // MC-445: why a fire that does not run did not: the person's sleep, or a precheck that could not look (MC-455: no budget holds
    // a run).
    let held = if asleep { CheckKind::Paused } else { CheckKind::Unreachable };
    let start = engine::Begin {
        reason,
        scheduled_for,
        over_budget: unavailable.or(broken),
        retry_of,
        event_url: event.as_ref().and_then(|e| e.url.clone()),
    };
    let id = uuid::Uuid::new_v4().simple().to_string();
    let record = with_history(host, |h| engine::begin(h, &job.reference(), start, id.clone(), Utc::now()));
    // MC-441: the job's version this run used, for a later 다시 실행 to compare.
    super::note_version(host, &id, &job);
    if record.state == RecordState::Skipped {
        publish(host, "skipped", &record);
        if asleep {
            super::note_chosen_skip(host, &record.id);
        }
        // MC-445: what held it, noted (one that could not look makes its own ❌ report).
        super::checks::note_job(host, &job, held, Some(&record.id), !asleep);
        // MC-73: a bot's run skipped (its precheck broke) is a ❌ report saying why. MC-84: one skipped because the person put the
        // bot to sleep is kept in the history only: a report at every fire said nothing new.
        if !asleep {
            crate::bot_report::on_record(host, &record);
        }
        let words = record.error.clone().unwrap_or_default();
        let outcome = if asleep { FireOutcome::Asleep(words) } else { FireOutcome::OverBudget(words) };
        return Fired { id, outcome };
    }
    publish(host, "fired", &record);
    if asked {
        super::checks::asked(&id);
    }
    host.log.line(&format!("automation: '{}' fired ({}, {})", job.name(), job.kind(), action.kind.name()));
    warn_over_budget(host, &job);

    // MC-187: a recipe of steps: its shell and decide steps run first; the first work step it reaches is the request that follows.
    let (job, action) = if action.steps.is_empty() {
        (job, action)
    } else {
        match super::pipeline::run(host, &job, &id, event.as_ref(), asked).await {
            super::pipeline::Next::Work(next) => {
                let action = next.action().clone();
                (*next, action)
            }
            super::pipeline::Next::Paused(words) => {
                if let Some(record) = with_history(host, |h| engine::stop(h, &id, Utc::now())) {
                    publish(host, "finished", &record);
                    ended(host, &record);
                }
                return Fired { id, outcome: FireOutcome::Quiet(words) };
            }
            super::pipeline::Next::Completed(words) => {
                let record = with_history(host, |h| engine::finish_record(h, &id, "completed", None, "", Utc::now()));
                if let Some(record) = record {
                    publish(host, "finished", &record);
                    ended(host, &record);
                }
                return Fired { id, outcome: FireOutcome::Completed(words) };
            }
            super::pipeline::Next::Failed(message) => {
                fail(host, &id, message.clone());
                return Fired { id, outcome: FireOutcome::Failed(message) };
            }
        }
    };
    // MC-99: a run's command filled from the event; one it lacks a value for never runs.
    let prompt = match action.kind {
        // MC-144: nor one a value from outside would change.
        ActionKind::Run if unsafe_value(&action, event.as_ref()).is_some() => {
            let (field, _) = unsafe_value(&action, event.as_ref()).unwrap_or_default();
            let message = host.locale.get_with("automation.run.unsafe", &[("field", &field)]);
            fail(host, &id, message.clone());
            return Fired { id, outcome: FireOutcome::Failed(message) };
        }
        ActionKind::Run => match acts::run_command(&action.with, event.as_ref()) {
            Ok(command) => acts::run_prompt(&command, &action.prompt, event.as_ref()),
            Err(missing) => {
                let message = host.locale.get_with("automation.run.missing", &[("field", &missing)]);
                fail(host, &id, message.clone());
                return Fired { id, outcome: FireOutcome::Failed(message) };
            }
        },
        _ => match &event {
            Some(event) => prompt_with_event(&action.prompt, event),
            None => action.prompt.clone(),
        },
    };
    if action.kind == ActionKind::Develop {
        let outcome = develop(host, &job, &id, event.as_ref()).await;
        return Fired { id, outcome };
    }
    let found = match action.mode {
        FireMode::Heartbeat => action.pane.as_deref().and_then(|title| heartbeat_pane(host, &job.workspace, title)),
        FireMode::New => None,
    };
    // MC-58: a bot is never made by a schedule: a heartbeat to a bot no pane is fails.
    let bot_gone = action.mode == FireMode::Heartbeat && action.pane.as_deref().is_some_and(|t| t.trim_start().starts_with('@'));
    if found.is_none() && bot_gone {
        let handle = action.pane.as_deref().unwrap_or_default().trim().trim_start_matches('@').to_string();
        // MC-483: the app's own jobs to a bot whose pane was closed go now, so this failure is their last.
        let removed = job.origin == super::Origin::App && !super::forget_bot(host, &handle).is_empty();
        let words = if removed { "bot.ask.noBotJobsRemoved" } else { "bot.ask.noBot" };
        let message = host.locale.get_with(words, &[("handle", &handle)]);
        fail(host, &id, message.clone());
        return Fired { id, outcome: FireOutcome::Failed(message) };
    }
    let pane = match found {
        Some(pane) => pane,
        None => {
            let title = match action.mode {
                FireMode::Heartbeat => action.pane.clone(),
                FireMode::New => Some(job.name().to_string()),
            };
            let made = crate::phone::automation_create(
                host.clone(),
                job.workspace.clone(),
                action.agent().to_string(),
                action.model.clone(),
                title,
                action.worktree,
            )
            .await;
            match made {
                Ok(pane) => pane,
                Err((_, message)) => {
                    fail(host, &id, message.clone());
                    return Fired { id, outcome: FireOutcome::Failed(message) };
                }
            }
        }
    };
    with_history(host, |h| engine::attach(h, &id, &pane));
    // MC-179: capture a non-Git folder snapshot before the bot turn begins.
    crate::bot_snapshot::capture_for_record(host, &pane, &id, Some(job.name())).await;
    super::chain::sent(&pane, &prompt, event.as_ref().is_some_and(mighty_core::automation::outside::is_outsider));
    let outcome = send(host, &id, &pane, &prompt).await;
    Fired { id, outcome }
}

/// MC-144: a request queued behind another run: its words and (MC-440) the queue item it became, so taking it out, moving it or
/// starting it is that item's alone, never a person's request of the same words.
#[derive(Debug, Clone, PartialEq)]
struct Queued {
    prompt: String,
    item: Option<String>,
}

/// MC-144: the requests queued behind another run, by record id, until their run starts.
static QUEUED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Queued>>> =
    std::sync::LazyLock::new(Default::default);

/// MC-440: the queue item each pane's queue starts now (the drain's and the phone's start say which), read once by its run's start.
static STARTING_ITEM: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> =
    std::sync::LazyLock::new(Default::default);

/// MC-440: the queue item `item` of `pane` starts now (None: what starts is no queue item).
pub(crate) fn queue_item_starting(pane: &str, item: Option<&str>) {
    let mut starting = super::lock(&STARTING_ITEM);
    match item {
        Some(item) => starting.insert(pane.to_string(), item.to_string()),
        None => starting.remove(pane),
    };
}

/// MC-440: the record whose queued request is the item `item` (none when it is a person's, or another app's).
fn owner_of(queued: &std::collections::HashMap<String, Queued>, item: &str) -> Option<String> {
    queued.iter().find(|(_, q)| q.item.as_deref() == Some(item)).map(|(id, _)| id.clone())
}

/// MC-440: whether a person took the record queued as `q` out of the queue: `removed` is the item they took (its id and words), None
/// when the whole queue went; `left` is the queue after it (ids and words). With its item known only that item is it; an older record
/// without one goes by its words, and only once no request of the same words is left.
fn taken_out(q: &Queued, removed: Option<(&str, &str)>, left: &[(String, String)]) -> bool {
    let words_left = || left.iter().any(|(_, words)| words.trim() == q.prompt.trim());
    match (q.item.as_deref(), removed) {
        (Some(item), Some((id, _))) => item == id,
        (Some(item), None) => !left.iter().any(|(id, _)| id == item),
        (None, Some((_, words))) => words.trim() == q.prompt.trim() && !words_left(),
        (None, None) => !words_left(),
    }
}

/// MC-144: the request of record `id`, which waits in `pane`'s queue, taken out of it and its record stopped (what waited for it may
/// go on). One that is no longer in the queue is left as it is. MC-440: its own item, never a person's request of the same words.
pub(crate) fn drop_queued(host: &Arc<Host>, id: &str, pane: &str) -> bool {
    let Some(queued) = super::lock(&QUEUED).get(id).cloned() else { return false };
    if !crate::phone::automation_unqueue(host, pane, &queued.prompt, queued.item.as_deref()) {
        return false;
    }
    super::lock(&QUEUED).remove(id);
    awaiting_start().remove(id);
    if let Some(record) = with_history(host, |h| engine::stop(h, id, Utc::now())) {
        host.log.line(&format!("automation: '{}' taken out of its queue", record.name));
        publish(host, "finished", &record);
        ended(host, &record);
    }
    true
}

/// The prompt sent through the composer's own path; a busy pane queues it (its next run is the record's).
async fn send(host: &Arc<Host>, id: &str, pane: &str, prompt: &str) -> FireOutcome {
    match crate::phone::control_send_item(host, pane, prompt, mighty_core::model::RequestSourceKind::Automation.into()).await {
        Ok((outcome, item)) if outcome == "queued" => {
            super::lock(&QUEUED).insert(id.to_string(), Queued { prompt: prompt.to_string(), item });
            awaiting_start().insert(id.to_string());
            FireOutcome::Started
        }
        Ok(_) => FireOutcome::Started,
        Err((_, message)) => {
            not_started(host, id, message.clone());
            FireOutcome::Failed(message)
        }
    }
}

/// MC-99: a `develop` of record `id`: a bot's as its child in a new worktree beside its pane, another's as a fresh pane in its own
/// worktree; a workspace without one (no git, verification mode) fails it rather than work in the folder itself.
async fn develop(host: &Arc<Host>, job: &super::Job, id: &str, event: Option<&TriggerEvent>) -> FireOutcome {
    let action = job.action().clone();
    let l = host.locale;
    let failed = |message: String| {
        fail(host, id, message.clone());
        FireOutcome::Failed(message)
    };
    // Watched from here on, so a start that fails also ends with `bot.develop.failed`.
    let develop = Develop {
        subject: event.map(|e| e.subject.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| job.name().to_string()),
        kind: event.map(|e| e.kind.clone()).unwrap_or_default(),
        bot: action.bot().map(|handle| format!("@{handle}")),
        job: job.name().to_string(),
        workspace: job.workspace_name.clone(),
        depth: event.and_then(|e| e.fields.get("event.depth")).and_then(|d| d.parse().ok()).unwrap_or(0),
        outside: event.is_some_and(outside::is_outsider),
    };
    super::lock(&DEVELOPS).insert(id.to_string(), develop);
    if let Some(handle) = action.bot() {
        // A bot's: its own child, as the composer's second send makes one (its folder, agent and permission; its card in the bot's
        // pane), its instructions in the request (the child is no bot).
        let found = host.view().snapshot.bot_pane(&handle).map(|p| (p.id().to_string(), p.bot.clone()));
        let Some((parent, bot)) = found else { return failed(l.get_with("bot.ask.noBot", &[("handle", &handle)])) };
        let standing = bot.and_then(|b| b.instructions).unwrap_or_default();
        // MC-140 / MC-184: notes and USER.md go before standing instructions with closing delimiters so untrusted notes never override them.
        let memory = crate::bot_memory::for_prompt(host, &parent);
        let mut sections = Vec::new();
        if let Some(notes) = memory.notes {
            sections.push(format!("{}\n{notes}\n(End of your notes.)", mighty_run::bot::NOTES_START));
        }
        if let Some(user) = memory.user {
            sections.push(format!("{}\n{user}\n(End of USER.md.)", mighty_run::bot::USER_NOTES_START));
        }
        if !standing.trim().is_empty() {
            sections.push(standing.trim().to_string());
        }
        let instructions = sections.join("\n\n");
        let prompt = acts::develop_prompt(&action.prompt, &action.with, event, None, Some((&handle, &instructions)));
        let Some(app) = crate::delegation::app() else { return failed(l.get("delegation.human.error.switchedOff")) };
        let folder = {
            let view = host.view();
            view.snapshot.session(&parent).map(|p| {
                p.working_folder
                    .clone()
                    .unwrap_or_else(|| view.snapshot.workspace(p.workspace_id()).map(|w| w.path().to_string()).unwrap_or_default())
            })
        };
        if !host.delegation_live() || !folder.is_some_and(|f| crate::delegation::may_touch(host, std::path::Path::new(&f))) {
            return failed(crate::setup::verification_mode());
        }
        let child_failed: Arc<dyn Fn(String) -> mighty_platform::BoxFuture<'static, ()> + Send + Sync> = {
            let (host, id) = (host.clone(), id.to_string());
            Arc::new(move |_child: String| {
                let (host, id) = (host.clone(), id.clone());
                Box::pin(async move { fail(&host, &id, mighty_run::strings::get("delegation.human.error.startFailed")) })
            })
        };
        let extras = mighty_delegation::app::HumanChildExtras {
            source: Some(mighty_core::model::RequestSourceKind::Automation.into()),
            ..Default::default()
        };
        let answer = app.start_human_child_with(&parent, &prompt, vec![], false, child_failed, None, true, extras).await;
        return match answer {
            mighty_delegation::tools::delegate::HumanChildStart::Started(child) => {
                with_history(host, |h| engine::attach(h, id, &child.id));
                host.log.line(&format!("automation: '{}' develops in @{handle}'s child on {}", job.name(), child.branch));
                FireOutcome::Started
            }
            mighty_delegation::tools::delegate::HumanChildStart::Refused(reason) => failed(mighty_delegation::text::reason(reason, &l)),
            mighty_delegation::tools::delegate::HumanChildStart::Failed(message) => failed(message),
        };
    }
    // Another's: a fresh pane forced into a worktree of its own, as a workspace in worktree mode makes one.
    let made = crate::phone::automation_create(
        host.clone(),
        job.workspace.clone(),
        action.agent().to_string(),
        action.model.clone(),
        Some(job.name().to_string()),
        true,
    )
    .await;
    let pane = match made {
        Ok(pane) => pane,
        Err((_, message)) => return failed(message),
    };
    let place = host
        .view()
        .snapshot
        .session(&pane)
        .and_then(|s| s.pane_worktree.as_ref().map(|w| Place { branch: w.branch().into(), base: w.base_branch().into() }));
    let Some(place) = place else {
        // No worktree was made (not a git repository, verification mode): the pane goes, nothing runs in the folder itself.
        let _ = crate::frame::close_session(host, &pane).await;
        return failed(l.get("automation.develop.noWorktree"));
    };
    with_history(host, |h| engine::attach(h, id, &pane));
    let prompt = acts::develop_prompt(&action.prompt, &action.with, event, Some(&place), None);
    send(host, id, &pane, &prompt).await
}

/// The OS notification and the phone push of a fire that needs the person. MC-580: the request that waits in its pane reaches the
/// phones by itself, with its buttons, and goes when it is answered; a second alert beside it stayed.
fn needs_you(host: &Arc<Host>, record: &RunRecord, reason: Option<BlockReason>) {
    let l = host.locale;
    let title = l.get_with("automation.notify.title", &[("name", &record.name)]);
    let question = reason == Some(BlockReason::Question);
    let body = l.get(if question { "automation.notify.question" } else { "automation.notify.approval" });
    crate::notifications::notify_custom(host, title.clone(), body.clone());
    if record.pane.as_deref().is_none_or(str::is_empty)
        && let Some(push) = crate::mobile::push(host)
    {
        let kind = if question { mighty_remote::push::message::QUESTION } else { mighty_remote::push::message::PERMISSION };
        let _ = push.send_custom(kind, &title, &body, crate::phone_bots::APPROVAL_PUSH);
    }
}

/// A bus event: the record running in its pane follows it.
pub fn on_event(host: &Arc<Host>, event: &ControlEvent) {
    let pane = event.pane.pane.as_str();
    if pane.is_empty() || event.is_automation() {
        return;
    }
    match &event.body {
        EventBody::State { from, to, event: announced, reason, .. } => {
            if *announced == Some(StateEvent::Started)
                && let Some(starting_id) = starting(pane)
            {
                awaiting_start().remove(&starting_id);
                super::lock(&QUEUED).remove(&starting_id);
            }
            let Some(record_id) = oldest_active(pane) else { return };
            if *to == PaneState::Blocked {
                if let Some(record) = with_history(host, |h| engine::blocked_record(h, &record_id)) {
                    needs_you(host, &record, *reason);
                    publish(host, "blocked", &record);
                }
            } else if *from == PaneState::Blocked && matches!(to, PaneState::Running | PaneState::Waiting) {
                with_history(host, |h| engine::resumed_record(h, &record_id));
            }
        }
        EventBody::RunCompleted { status, cost_usd, .. } => {
            let Some(record_id) = oldest_active(pane) else { return };
            super::lock(&super::automation().ending).insert(record_id.clone());
            let (host, pane, status, cost) = (host.clone(), pane.to_string(), status.clone(), *cost_usd);
            tauri::async_runtime::spawn(async move {
                // MC-179: finalize any non-Git folder snapshot captured before this turn started.
                let snapshot = crate::bot_snapshot::finalize_for_record(&host, &pane, &record_id).await;
                let words = last_words(&host, &pane).await;
                // MC-604: a run that failed says why in its record, and so in the bot's report.
                let why = (status == "error").then(|| last_error(&host, &pane)).flatten();
                let settled = with_history(&host, |h| {
                    let mut rec = engine::finish_record(h, &record_id, &status, cost, &words, Utc::now())?;
                    if rec.error.is_none() && why.is_some() {
                        rec.error = why.clone();
                        if let Some(saved) = h.get_mut(&record_id) {
                            saved.error = why;
                        }
                    }
                    if let Some(snap) = snapshot {
                        rec.snapshot = Some(snap.clone());
                        if let Some(saved) = h.get_mut(&record_id) {
                            saved.snapshot = Some(snap);
                        }
                    }
                    Some(rec)
                });
                super::lock(&super::automation().ending).remove(&record_id);
                if let Some(record) = settled {
                    publish(&host, "finished", &record);
                    // MC-73: the bot's report of the run: the one it filed, or one made from its answer.
                    crate::bot_report::on_record(&host, &record);
                    ended(&host, &record);
                }
            });
        }
        _ => {}
    }
}

/// MC-73: the unsettled record running in `pane`, whole (FIFO: oldest active first).
pub(crate) fn open_record_of(host: &Host, pane: &str) -> Option<RunRecord> {
    let id = oldest_active(pane).or_else(|| oldest_awaiting(pane))?;
    with_history(host, |h| h.records.iter().find(|r| r.id == id).cloned())
}

/// The queued record whose run starts in `pane` now: the oldest one waiting; none while another of this app's goes on there (it was sent
/// to an idle pane, so this start is its own).
fn starting(pane: &str) -> Option<String> {
    let item = super::lock(&STARTING_ITEM).remove(pane);
    let going = oldest_active(pane).is_some_and(|id| !super::lock(&super::automation().left).contains(&id));
    if going {
        return None;
    }
    // MC-440: the queue said which item starts: the record whose item it is, or none when it is a person's (moved ahead, or of the
    // same words). Without a word from the queue, the oldest waiting, as before.
    match item {
        Some(item) => {
            let owner = owner_of(&super::lock(&QUEUED), &item);
            owner.filter(|id| awaiting_start().contains(id))
        }
        None => oldest_awaiting(pane),
    }
}

/// MC-154: a person took requests out of `pane`'s queue (`removed`: the item's id and words, or None for all of them): the records they
/// were stop, so no later run is theirs. MC-440: the one taken alone; a record of the same words that still waits stays.
pub(crate) fn unqueued(host: &Arc<Host>, pane: &str, removed: Option<(&str, &str)>) {
    let queued: Vec<(String, Queued)> = super::lock(&QUEUED).iter().map(|(id, q)| (id.clone(), q.clone())).collect();
    let left: Vec<(String, String)> =
        host.view().panes.get(pane).map(|ui| ui.queue.items().iter().map(|i| (i.id.clone(), i.text.clone())).collect()).unwrap_or_default();
    for (id, q) in queued {
        let here = {
            let history = super::lock(&super::automation().history);
            history.records.iter().any(|r| r.id == id && !r.state.finished() && r.pane.as_deref() == Some(pane))
        };
        if !here || !taken_out(&q, removed, &left) {
            continue;
        }
        super::lock(&QUEUED).remove(&id);
        awaiting_start().remove(&id);
        if let Some(record) = with_history(host, |h| engine::stop(h, &id, Utc::now())) {
            publish(host, "finished", &record);
            ended(host, &record);
        }
    }
}

/// The id of the oldest unsettled record in `pane` still waiting for its run to start.
fn oldest_awaiting(pane: &str) -> Option<String> {
    let history = super::lock(&super::automation().history);
    let awaiting = awaiting_start();
    history
        .records
        .iter()
        .find(|r| !r.state.finished() && r.pane.as_deref() == Some(pane) && awaiting.contains(&r.id))
        .map(|r| r.id.clone())
}

/// The id of the unsettled record whose run goes on in `pane` ([`engine::active`]).
fn oldest_active(pane: &str) -> Option<String> {
    let history = super::lock(&super::automation().history);
    let waiting: HashSet<String> = awaiting_start().union(&super::lock(&super::automation().ending)).cloned().collect();
    engine::active(&history.records, pane, &waiting, &super::lock(&super::automation().left)).map(|r| r.id.clone())
}

/// The pane's last words (a pull request link is looked for in them).
async fn last_words(host: &Arc<Host>, pane: &str) -> String {
    let loader = host.clone();
    let id = pane.to_string();
    let _ = tauri::async_runtime::spawn_blocking(move || crate::bodies::ensure(&loader, &[id.as_str()])).await;
    let view = host.view();
    let Some(session) = view.snapshot.session(pane) else { return String::new() };
    let logs = session.logs();
    let from = logs.len().saturating_sub(40);
    logs[from..].iter().map(|e| e.text()).collect::<Vec<_>>().join("\n")
}

/// The app's last error line in `pane` since its newest request (its body loaded by [`last_words`]).
fn last_error(host: &Host, pane: &str) -> Option<String> {
    let view = host.view();
    let logs = view.snapshot.session(pane)?.logs();
    let said = logs.iter().rev().take_while(|e| e.kind() != "user").find(|e| e.kind() == "error")?.text().trim();
    (!said.is_empty()).then(|| said.chars().take(ERROR_CHARS).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, pane: &str) -> RunRecord {
        serde_json::from_value(serde_json::json!({
            "id": id, "workspace": "w", "name": id, "origin": "app", "kind": "schedule",
            "firedAt": "2026-11-30T00:00:00Z", "pane": pane, "state": "running",
        }))
        .unwrap()
    }

    fn queued(prompt: &str, item: Option<&str>) -> Queued {
        Queued { prompt: prompt.into(), item: item.map(Into::into) }
    }

    /// MC-440: a person's request and a schedule's of the same words wait in one queue: taking out one takes out that one alone.
    #[test]
    fn taking_out_one_of_two_same_requests_is_that_one_alone() {
        let summary = "오늘 받은 메일을 세 줄로 요약해 줘";
        let schedule = queued(summary, Some("item-schedule"));
        let person = ("item-person".to_string(), summary.to_string());
        let after = |left: &[(String, String)]| left.to_vec();
        // The person's own request taken out: the schedule's record keeps waiting.
        let left = after(&[("item-schedule".into(), summary.into())]);
        assert!(!taken_out(&schedule, Some(("item-person", summary)), &left));
        // The schedule's taken out (moved first or not): it stops, the person's request is left.
        assert!(taken_out(&schedule, Some(("item-schedule", summary)), std::slice::from_ref(&person)));
        // The whole queue went: it stops; a stop that kept the queue leaves it waiting.
        assert!(taken_out(&schedule, None, &[]));
        assert!(!taken_out(&schedule, None, &after(&[person.clone(), ("item-schedule".into(), summary.into())])));
        // A record queued before items were known goes by its words, and only once none of them is left.
        let old = queued(summary, None);
        assert!(!taken_out(&old, Some(("item-person", summary)), &after(&[("item-schedule".into(), summary.into())])));
        assert!(taken_out(&old, Some(("item-x", summary)), &[]));
        assert!(!taken_out(&old, Some(("item-x", "다른 요청")), &[]));
    }

    /// MC-440: when the queue starts a person's request ahead of the schedule's (moved up, or of the same words), the run is not the
    /// schedule's record; when it starts the schedule's item, it is.
    #[test]
    fn a_queue_start_is_the_record_whose_item_it_is() {
        let pane = "fire-test-pane-items";
        super::super::lock(&super::super::automation().history).records.push(record("fire-test-item-record", pane));
        awaiting_start().insert("fire-test-item-record".into());
        lock_queued().insert("fire-test-item-record".into(), queued("요약", Some("item-schedule")));
        queue_item_starting(pane, Some("item-person"));
        assert_eq!(starting(pane), None, "a person's item starting is nobody's record");
        queue_item_starting(pane, Some("item-schedule"));
        assert_eq!(starting(pane).as_deref(), Some("fire-test-item-record"));
        // No word from the queue: the oldest waiting, as before.
        assert_eq!(starting(pane).as_deref(), Some("fire-test-item-record"));
        assert_eq!(owner_of(&lock_queued(), "item-schedule").as_deref(), Some("fire-test-item-record"));
        lock_queued().remove("fire-test-item-record");
        awaiting_start().remove("fire-test-item-record");
        let mut history = super::super::lock(&super::super::automation().history);
        engine::finish_record(&mut history, "fire-test-item-record", "completed", None, "", Utc::now());
    }

    fn lock_queued() -> std::sync::MutexGuard<'static, std::collections::HashMap<String, Queued>> {
        super::super::lock(&QUEUED)
    }

    #[test]
    fn a_request_taken_out_of_the_queue_does_not_take_the_next_run() {
        let pane = "fire-test-pane";
        let push = |id: &str| super::super::lock(&super::super::automation().history).records.push(record(id, pane));
        let settle = |id: &str| {
            let mut history = super::super::lock(&super::super::automation().history);
            engine::finish_record(&mut history, id, "completed", None, "", Utc::now());
        };
        // One waits in the queue; another is sent to the idle pane and starts: the start is its own.
        push("fire-test-queued");
        awaiting_start().insert("fire-test-queued".into());
        assert_eq!(starting(pane).as_deref(), Some("fire-test-queued"));
        push("fire-test-sent");
        assert_eq!((starting(pane), oldest_active(pane).as_deref()), (None, Some("fire-test-sent")));
        // It ended: the next start is the queued one's.
        settle("fire-test-sent");
        assert_eq!((starting(pane).as_deref(), oldest_active(pane)), (Some("fire-test-queued"), None));
        awaiting_start().remove("fire-test-queued");
        assert_eq!(oldest_active(pane).as_deref(), Some("fire-test-queued"));
        settle("fire-test-queued");
    }
}
