//! C# `FlowSteps` (FlowSteps.cs), the part a run records: a request's checklist kept on its graph run as steps with the times the app
//! saw each start and end, the instruction and tools that make Claude keep one. The progress panel and the step cards are the graph
//! views' (mighty-graph).

use std::collections::{HashMap, HashSet};

use mighty_core::graph::{FlowStep, MightyGraphRun};
use mighty_core::model::{RunSession, TodoItem, TodoProgress};
use mighty_core::normalize;
use mighty_core::time::{self, DateTimeOffset};

use crate::model::RunEvent;
use crate::plan_mode;

/// Claude Code's task tools: run as the app runs it, it loads them only when `--allowedTools` names them (2.1.322).
pub const TASK_TOOLS: [&str; 4] = ["TaskCreate", "TaskUpdate", "TaskList", "TaskGet"];

/// What a Claude run is told on top of its system prompt (`--append-system-prompt`), the Mac's same words.
pub const PLAN_INSTRUCTION: &str = "Mighty Code draws your task list as this request's plan. Before any other tool call, create the task list of the steps you will take with TaskCreate (load it with ToolSearch first if it is not loaded yet; use TodoWrite only where the task tools are unavailable): one task per step, in the user's language, even when there are only one or two steps. Then mark each task in_progress with TaskUpdate when you start it and completed as soon as it is done, and add or remove tasks when the plan changes. Only a reply that needs no tool call at all needs no task list.";

/// A step block's node suffix.
pub const SUFFIX: &str = "step:";

/// `FlowSteps.Key`.
pub fn key(item: &TodoItem) -> String {
    match &item.id {
        Some(id) => format!("id:{id}"),
        None => format!("text:{}", item.content.as_deref().unwrap_or("")),
    }
}

/// `FlowSteps.StableHash`: FNV-1a, 64 bits, lower-case hex without leading zeros.
pub fn stable_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x00000100000001b3);
    }
    format!("{hash:x}")
}

/// `FlowSteps.NodeSuffix`.
pub fn node_suffix(step: &FlowStep) -> String {
    format!("{SUFFIX}{}", stable_hash(step.key.as_deref().unwrap_or("")))
}

/// MC-121: between a carried task's key and the status it had when its request began.
const CARRIED_STATUS: char = '\u{1f}';

/// How a task of the checklist a request began with is kept in `steps_carried`: a finished one by its key (as before), an unfinished
/// one by its key and status, so it stays the earlier request's until this request changes it.
pub fn carried_entry(key: &str, status: Option<&str>) -> String {
    match status.unwrap_or("pending") {
        "completed" => key.to_string(),
        open => format!("{key}{CARRIED_STATUS}{open}"),
    }
}

/// Whether the item `key` in `status` is an earlier request's task, not a step of this one: it was carried finished, or carried
/// unfinished and still in the status it came with. A step already shown stays.
pub fn carried_hides(carried: &HashSet<String>, key: &str, status: Option<&str>, shown: bool) -> bool {
    !shown && (carried.contains(key) || carried.contains(&format!("{key}{CARRIED_STATUS}{}", status.unwrap_or("pending"))))
}

/// `FlowSteps.Stamp`: UTC with milliseconds.
pub fn stamp(date: DateTimeOffset) -> String {
    plan_mode::timestamp(date)
}

/// `FlowSteps.Steps`: the steps a run draws (a notice run's are its request's).
pub fn steps(run: &MightyGraphRun) -> &[FlowStep] {
    if run.is_notice() { &[] } else { run.steps.as_deref().unwrap_or(&[]) }
}

/// `FlowSteps.Record`: a checklist change applied to the request's run that sent it.
pub fn record(progress: &TodoProgress, runs: &mut [MightyGraphRun], previous: Option<&TodoProgress>, now: DateTimeOffset) {
    let Some(run_id) = progress.run_id.as_deref() else { return };
    let Some(index) =
        runs.iter().rposition(|r| !r.is_notice() && (r.source_run_id.as_deref() == Some(run_id) || r.id.as_deref() == Some(run_id)))
    else {
        return;
    };
    let mut run = runs[index].clone();
    if run.steps.is_none() {
        let carried: Vec<String> = match previous {
            Some(before) if before.run_id.as_deref() != Some(run_id) => {
                plan_mode::todos::items(before).iter().map(|i| carried_entry(&key(i), i.status.as_deref())).collect()
            }
            _ => vec![],
        };
        run.steps_carried = (!carried.is_empty()).then_some(carried);
    }
    let skip: HashSet<String> = run.steps_carried.iter().flatten().cloned().collect();
    // The steps a plan set aside count as the run's own: clearing the plan gives them back with their times (MC-336).
    let before: Vec<&FlowStep> = run.steps.iter().flatten().chain(run.steps_aside.iter().flatten()).collect();
    let mut old: HashMap<String, FlowStep> = HashMap::new();
    for step in &before {
        old.entry(step.key.clone().unwrap_or_default()).or_insert_with(|| (*step).clone());
    }
    let now_text = stamp(now);
    // The latest a step ended before this change: where a step marked done without going in progress began.
    let mut ends: Vec<&String> = run.steps.iter().flatten().filter_map(|s| s.ended_at.as_ref()).collect();
    ends.sort_by_key(|e| time::parse(Some(e)).map(|t| t.utc_ticks()).unwrap_or(i64::MIN));
    let mut last_end: Option<String> = ends.last().map(|e| e.to_string());
    let first_root = run.root_entries().first().and_then(|e| e.timestamp.clone());
    let mut next = Vec::new();
    for item in plan_mode::todos::items(progress) {
        let key = key(item);
        if carried_hides(&skip, &key, item.status.as_deref(), old.contains_key(&key)) {
            continue;
        }
        let mut step = old.get(&key).cloned().unwrap_or_else(|| FlowStep {
            key: Some(key.clone()),
            content: item.content.clone(),
            active_form: None,
            status: Some("pending".into()),
            started_at: None,
            ended_at: None,
        });
        step.content = item.content.clone();
        step.active_form = item.active_form.clone();
        match item.status.as_deref() {
            Some("in_progress") => {
                if step.started_at.is_none() || step.status.as_deref() == Some("pending") {
                    step.started_at = Some(now_text.clone());
                }
                step.ended_at = None;
            }
            Some("completed" | "failed") => {
                // A tool call first seen ended ran up to now (Codex sends a file change only as it completes), after what was said
                // before it; a plan's step marked done without going in progress began where the last one ended.
                if step.started_at.is_none() {
                    step.started_at = Some(if is_activity(&step) {
                        now_text.clone()
                    } else {
                        last_end.clone().or_else(|| first_root.clone()).unwrap_or_else(|| now_text.clone())
                    });
                }
                if step.ended_at.is_none() {
                    step.ended_at = Some(now_text.clone());
                    last_end = Some(now_text.clone());
                }
            }
            _ => {
                step.started_at = None;
                step.ended_at = None;
            }
        }
        step.status = item.status.clone();
        next.push(step);
    }
    // MC-336: a tool call the list no longer holds stays the request's. The checklist keeps only its newest 100 items, so the oldest
    // calls stay where they were; a plan replaces them, so they wait aside until the plan is cleared.
    let listed: HashSet<&str> = next.iter().filter_map(|s| s.key.as_deref()).collect();
    let mut seen = HashSet::new();
    let dropped: Vec<(usize, FlowStep)> = before
        .iter()
        .enumerate()
        .filter(|(_, s)| is_activity(s) && !listed.contains(s.key.as_deref().unwrap_or("")) && seen.insert(s.key.clone()))
        .map(|(at, s)| (at, (*s).clone()))
        .collect();
    if next.iter().any(is_activity) || (next.is_empty() && !dropped.is_empty()) {
        let order: HashMap<&str, usize> = before.iter().enumerate().filter_map(|(at, s)| Some((s.key.as_deref()?, at))).collect();
        let mut dropped = dropped.into_iter().peekable();
        let mut merged = Vec::with_capacity(next.len() + dropped.len());
        for step in next {
            let at = step.key.as_deref().and_then(|k| order.get(k)).copied().unwrap_or(usize::MAX);
            while let Some((_, earlier)) = dropped.next_if(|(was, _)| *was < at) {
                merged.push(earlier);
            }
            merged.push(step);
        }
        merged.extend(dropped.map(|(_, s)| s));
        while merged.len() > normalize::MAXIMUM_ACTIVITY_STEPS {
            let oldest = merged.iter().position(|s| is_activity(s) && matches!(s.status.as_deref(), Some("completed" | "failed")));
            merged.remove(oldest.unwrap_or(0));
        }
        run.steps = Some(merged);
        run.steps_aside = None;
    } else {
        if !dropped.is_empty() {
            let keep = dropped.len().saturating_sub(normalize::MAXIMUM_ACTIVITY_STEPS);
            run.steps_aside = Some(dropped.into_iter().skip(keep).map(|(_, s)| s).collect());
        }
        run.steps = Some(next);
    }
    runs[index] = run;
}

/// Whether `step` is one of the main agent's tool calls (`checklist::ACTIVITY_ID`), not a plan's item.
pub fn is_activity(step: &FlowStep) -> bool {
    step.key.as_deref().and_then(|k| k.strip_prefix("id:")).is_some_and(|id| id.starts_with(crate::checklist::ACTIVITY_ID))
}

/// `FlowSteps.RecordSteps`: a checklist change of the main session's, kept on the request it belongs to. Read before the pane's
/// list is replaced with it.
pub fn record_steps(session: RunSession, event: &RunEvent, now: DateTimeOffset) -> RunSession {
    if event.kind != "todos" || session.kind() != "claude" {
        return session;
    }
    let Some(progress) = plan_mode::normalized_todos(event.todos.as_ref()) else { return session };
    let Some(live) = session.graph_runs.as_ref().filter(|r| !r.is_empty()) else { return session };
    let mut runs = live.clone();
    record(&progress, &mut runs, session.todo_progress.as_ref(), now);
    RunSession { graph_runs: Some(runs), ..session }
}

/// `FlowSteps.StepIndex`: the step whose span holds `time` (the one that started last when spans meet); None between steps. A
/// step's start counts from its whole second, as the records' times do.
pub fn step_index(at: DateTimeOffset, steps: &[FlowStep]) -> Option<usize> {
    let millis = |t: &DateTimeOffset| (t.utc_ticks() - 621_355_968_000_000_000).div_euclid(10_000);
    let mut best: Option<(usize, DateTimeOffset)> = None;
    for (index, step) in steps.iter().enumerate() {
        let Some(start) = time::parse(step.started_at.as_deref()) else { continue };
        if (millis(&start) as f64 / 1000.0).floor() > millis(&at) as f64 / 1000.0 {
            continue;
        }
        if let Some(end) = time::parse(step.ended_at.as_deref())
            && end < at
        {
            continue;
        }
        if best.is_none_or(|(_, b)| start >= b) {
            best = Some((index, start));
        }
    }
    best.map(|(index, _)| index)
}
