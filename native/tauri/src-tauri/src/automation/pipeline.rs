//! MC-187: a job's recipe of steps (`steps:`), run in place of its one request. The steps go in order: a shell step collects (the
//! login shell's environment, 60 seconds, its exit code and the first 4 KB of its output kept), a `decide` step has the job's agent
//! (or the step's `model`) read the earlier steps once in a read-only run (`advisor::ask_within`) and answer `{route, reason}`, an
//! `emit` sends its event and a `report` files the bot's words. The first `ask`, `develop` or `loop` step whose `when` holds is
//! the work: the job goes on as that request (the rest of `fire`). Each step leaves a line in the run's record (its time, exit,
//! route, why it was skipped). A shell that cannot start, a decide with no usable answer or a bad value ends the run as failed;
//! a shell that exits non-zero does not: a later step's `when` reads the exit.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mighty_core::automation::action as acts;
use mighty_core::automation::outside;
use mighty_core::automation::spec::{Action, ActionKind, FireMode, With};
use mighty_core::automation::steps::{self, Step, StepKind, StepResult, StepRun, StepState};
use mighty_core::automation::watch::{TriggerEvent, prompt_with_event};

use super::{Item, Job, with_history};
use crate::host::Host;

/// How long a decide step's model may take.
const DECIDE_LIMIT: Duration = Duration::from_secs(120);

/// What the steps came to.
pub enum Next {
    /// The job goes on as this request (its job, with the work step's action).
    Work(Box<Job>),
    /// The recipe was stopped by emergency pause mid-run.
    Paused(String),
    /// No work step ran: what was done, in a few words.
    Completed(String),
    /// A step could not run (why).
    Failed(String),
}

/// Resolves the folder a bot's shell/decide step works in (its pane's `working_folder`, else `job.workspace_path`).
fn working_folder(host: &Host, job: &Job) -> String {
    if let Some(handle) = job.action().bot() {
        let view = host.view();
        if let Some(pane) = view.snapshot.bot_pane(&handle) {
            let folder = pane
                .working_folder
                .clone()
                .unwrap_or_else(|| view.snapshot.workspace(pane.workspace_id()).map(|w| w.path().to_string()).unwrap_or_default());
            if !folder.is_empty() {
                return folder;
            }
        }
    }
    job.workspace_path.clone()
}

/// `job` with `action` as its action.
fn with_action(job: &Job, action: Action) -> Job {
    let mut job = job.clone();
    match &mut job.item {
        Item::Schedule(s) => s.action = action,
        Item::Trigger(t) => t.action = action,
    }
    job
}

/// The request a work step makes of the job: its kind and words, the job's agent, pane and worktree kept.
fn work_action(base: &Action, step: &Step, prompt: String) -> Action {
    let mut action = base.clone();
    action.steps.clear();
    action.with = With::default();
    action.kind = if step.kind == StepKind::Develop { ActionKind::Develop } else { ActionKind::Ask };
    if let Some(model) = &step.model {
        action.model = Some(model.clone());
    }
    action.prompt = if step.kind == StepKind::Loop {
        format!(
            "[Mighty Code] Start a loop for this goal with `mighty loop start` (with checks that prove it is done), then work until it ends:\n\n{prompt}"
        )
    } else {
        prompt
    };
    action
}

/// The text of a step the pipeline itself sends (a decide's question) with the earlier steps' values and the
/// event's fields filled in. The steps go first and break the `{{` of what they printed (`steps::fill_parts`), so no step's output
/// opens a placeholder of the event pass; `note`: whether the "this came from outside" line follows a wrapped value.
fn filled(text: &str, results: &BTreeMap<String, StepResult>, event: Option<&TriggerEvent>, note: bool) -> Result<String, String> {
    let text = if note { steps::fill(text, results, false)? } else { steps::fill_parts(text, results, false)?.0 };
    Ok(match event {
        Some(event) => prompt_with_event(&text, event),
        None => text,
    })
}

/// Human-facing text for a `report` step: fills `{{steps.<id>.<field>}}` and `{{<event-field>}}` directly without LLM prompt-injection
/// fences (`<<<...>>>` or `<event>`), while dropping invisible characters and masking secrets.
fn plain_report_text(text: &str, results: &BTreeMap<String, StepResult>, event: Option<&TriggerEvent>) -> String {
    let fill_tokens = |input: &str, lookup: &dyn Fn(&str) -> Option<String>| -> String {
        let mut out = String::with_capacity(input.len());
        let mut rest = input;
        while let Some(open) = rest.find("{{") {
            out.push_str(&rest[..open]);
            let after = &rest[open + 2..];
            let Some(close) = after.find("}}") else {
                out.push_str("{{");
                rest = after;
                continue;
            };
            let key = after[..close].trim();
            if let Some(val) = lookup(key) {
                out.push_str(&val.replace("{{", "{ {"));
                rest = &after[close + 2..];
            } else {
                out.push_str("{{");
                rest = after;
            }
        }
        out.push_str(rest);
        out
    };
    let after_steps = fill_tokens(text, &|key| {
        let (id, field) = key.strip_prefix("steps.")?.rsplit_once('.')?;
        let r = results.get(id);
        let value = match field {
            "output" => r.map(|v| v.output.clone()),
            "reason" => r.and_then(|v| v.reason.clone()),
            "route" => r.and_then(|v| v.route.clone()),
            "exit" => r.and_then(|v| v.exit).map(|c| c.to_string()),
            _ => None,
        }
        .unwrap_or_default();
        Some(outside::clean(&value))
    });
    let after_event = match event {
        Some(event) => fill_tokens(&after_steps, &|key| event.fields.get(key).map(|v| outside::clean(v))),
        None => after_steps,
    };
    crate::git_workbench::redact_secret_text(&after_event)
}

async fn shell(
    host: &Arc<Host>,
    job: &Job,
    step: &Step,
    results: &BTreeMap<String, StepResult>,
    event: Option<&TriggerEvent>,
) -> Result<StepResult, String> {
    let template = step.run.as_deref().unwrap_or("");
    let command = steps::fill(template, results, true)?;
    if let Some((field, _)) = event.and_then(|e| outside::unsafe_shell_value(&command, e)) {
        return Err(host.locale.get_with("automation.run.unsafe", &[("field", &field)]));
    }
    let command = acts::run_command(&With { command: Some(command), ..With::default() }, event)
        .map_err(|missing| host.locale.get_with("automation.run.missing", &[("field", &missing)]))?;
    let folder_str = working_folder(host, job);
    let folder = std::path::Path::new(&folder_str);
    if !folder.is_dir() {
        return Err(folder_str);
    }
    let mut request = crate::repo_tasks::shell_request(&command, folder);
    for (key, value) in crate::repo_tasks::login_shell_env(host, Some(folder)).await {
        request = request.env(key, value);
    }
    let timeout = Duration::from_secs(steps::SHELL_TIMEOUT_SECS);
    let outcome = mighty_delegation::run_actions::run_bounded(host.processes.as_ref(), request, timeout).await;
    if let Some(error) = outcome.error {
        return Err(error);
    }
    if outcome.timed_out {
        return Err(format!("{} s", steps::SHELL_TIMEOUT_SECS));
    }
    let redacted = crate::git_workbench::redact_secret_text(&outcome.output);
    Ok(StepResult { output: steps::clip_output(&redacted), exit: Some(outcome.exit_code.unwrap_or(-1)), ..StepResult::default() })
}

async fn decide(
    host: &Arc<Host>,
    job: &Job,
    id: &str,
    step: &Step,
    results: &BTreeMap<String, StepResult>,
    event: Option<&TriggerEvent>,
) -> Result<StepResult, String> {
    let question = filled(step.prompt.as_deref().unwrap_or(""), results, event, true)?;
    let prompt = steps::decide_prompt(&question, &step.routes);
    let action = job.action();
    let folder = working_folder(host, job);
    let answer =
        crate::advisor::ask_within(host, action.agent(), step.model.as_deref().or(action.model.as_deref()), &prompt, &folder, DECIDE_LIMIT)
            .await?;
    let spent = answer.cost_usd;
    let shown_model = answer.model.as_deref().or(step.model.as_deref()).or(action.model.as_deref()).unwrap_or("default");
    crate::usage_report::record_advisor(host, &job.workspace, action.agent(), shown_model, spent, answer.tokens);
    if let Some(usd) = spent.filter(|c| *c > 0.0)
        && let Some(handle) = action.bot()
    {
        let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
        super::add_bot_spend(host, &handle, &today, usd);
    }
    let decision = steps::parse_decision(&answer.body, &step.routes);
    with_history(host, |h| {
        if let Some(record) = h.get_mut(id) {
            record.add_cost(spent);
        }
    });
    let decision = decision?;
    Ok(StepResult { route: Some(decision.route), reason: Some(decision.reason), ..StepResult::default() })
}

/// Runs `job`'s steps for the record `id`; each step's line goes into the record as it ends.
pub async fn run(host: &Arc<Host>, job: &Job, id: &str, event: Option<&TriggerEvent>, asked: bool) -> Next {
    let base = job.action().clone();
    let mut results: BTreeMap<String, StepResult> = BTreeMap::new();
    let mut lines: Vec<StepRun> = vec![];
    let mut work: Option<Action> = None;
    let mut failed: Option<String> = None;
    for step in &base.steps {
        // 모두 멈춤 stops a recipe that is already running too, between its steps; what a person started goes on.
        if !asked && super::paused() {
            return Next::Paused(host.locale.get("automation.paused.skip"));
        }
        let mut line = StepRun {
            id: step.id.clone(),
            kind: step.kind.name().into(),
            state: StepState::Skipped,
            ms: 0,
            exit: None,
            route: None,
            note: None,
        };
        if let Some(why) = failed.as_ref().map(|_| "an earlier step failed".to_string()) {
            line.note = Some(why);
        } else {
            match step.gate() {
                Err(why) => {
                    line.state = StepState::Failed;
                    line.note = Some(why.clone());
                    failed = Some(why);
                }
                Ok(Some(gate)) if !gate.holds(&results) => {
                    line.note = Some(format!("when {} did not hold", step.when.as_deref().unwrap_or_default()));
                }
                Ok(_) if step.kind.is_work() && work.is_some() => {
                    line.note = Some("another step is the work".into());
                }
                Ok(_) if step.kind.is_work() => {
                    let started = Instant::now();
                    // The work request is filled with the steps only: `fire` fills the event into it once, as it does any request.
                    match steps::fill(step.prompt.as_deref().unwrap_or(""), &results, false) {
                        Ok(prompt) => {
                            work = Some(work_action(&base, step, prompt));
                            line.state = StepState::Done;
                            line.note = Some("sent to the agent".into());
                        }
                        Err(why) => {
                            line.state = StepState::Failed;
                            line.note = Some(why.clone());
                            failed = Some(why);
                        }
                    }
                    line.ms = started.elapsed().as_millis() as u64;
                }
                Ok(_) => {
                    let started = Instant::now();
                    let outcome = match step.kind {
                        StepKind::Shell => shell(host, job, step, &results, event).await,
                        StepKind::Decide => decide(host, job, id, step, &results, event).await,
                        StepKind::Emit => emit(host, job, step, &results, event),
                        _ => report(host, job, id, step, &results, event),
                    };
                    line.ms = started.elapsed().as_millis() as u64;
                    match outcome {
                        Ok(result) => {
                            line.state = StepState::Done;
                            line.exit = result.exit;
                            line.route = result.route.clone();
                            line.note = result.reason.clone().filter(|r| !r.is_empty());
                            results.insert(step.id.clone(), result);
                        }
                        Err(why) => {
                            line.state = StepState::Failed;
                            line.note = Some(why.clone());
                            failed = Some(why);
                        }
                    }
                }
            }
        }
        lines.push(line);
        let snapshot = lines.clone();
        with_history(host, |h| mighty_core::automation::engine::set_steps(h, id, snapshot));
    }
    if let Some(why) = failed {
        let step = lines.iter().find(|l| l.state == StepState::Failed).map(|l| l.id.clone()).unwrap_or_default();
        return Next::Failed(host.locale.get_with("automation.steps.failed", &[("step", &step), ("reason", &why)]));
    }
    if !asked && super::paused() {
        return Next::Paused(host.locale.get("automation.paused.skip"));
    }
    match work {
        Some(action) => Next::Work(Box::new(with_action(job, action))),
        None => {
            let done = lines.iter().filter(|l| l.state == StepState::Done).count();
            Next::Completed(
                host.locale.get_with("automation.steps.quiet", &[("done", &done.to_string()), ("all", &lines.len().to_string())]),
            )
        }
    }
}

fn emit(
    host: &Arc<Host>,
    job: &Job,
    step: &Step,
    results: &BTreeMap<String, StepResult>,
    event: Option<&TriggerEvent>,
) -> Result<StepResult, String> {
    let mut data = BTreeMap::new();
    for (key, value) in &step.data {
        data.insert(key.clone(), steps::fill_parts(value, results, false)?.0);
    }
    let with = With { event: step.event.clone(), data, ..With::default() };
    let action = Action { kind: ActionKind::Emit, with, mode: FireMode::New, ..Action::default() };
    super::chain::emit_action(host, job, &action, event).map(|words| StepResult { output: words, ..StepResult::default() })
}

fn report(
    host: &Arc<Host>,
    job: &Job,
    id: &str,
    step: &Step,
    results: &BTreeMap<String, StepResult>,
    event: Option<&TriggerEvent>,
) -> Result<StepResult, String> {
    let words = plain_report_text(step.prompt.as_deref().unwrap_or(""), results, event);
    let Some(handle) = job.action().bot() else { return Err(host.locale.get("automation.steps.noBot")) };
    crate::bot_report::from_step(host, id, job.name(), &handle, &words);
    Ok(StepResult { output: words, ..StepResult::default() })
}
