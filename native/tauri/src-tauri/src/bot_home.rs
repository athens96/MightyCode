//! MC-144: the bot home: one panel of a bot (shell/BotHome.tsx) saying what it waits for, what comes next and how its last runs
//! went, with the few things a person does there: 지금 실행, a job on or off, its notices off, sleep — and 모두 멈춤 for every bot.
//!
//! The model is read when the panel opens or asks again (`botHome`); it carries no prompt, only names, times, words and links.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use mighty_core::automation::metrics;
use mighty_core::automation::records::{RecordState, RunRecord};
use mighty_core::locale::Locale;
use mighty_core::model::PaneBot;
use serde_json::{Value, json};

use crate::automation::fire::FireOutcome;
use crate::automation::{Item, Job, Origin};
use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// The most runs the panel lists.
pub const MAX_RUNS: usize = 20;

/// One job's row: what starts it, when next, whether it is on and the person may turn it, why it does not run, its last run.
pub fn job_row(l: &Locale, job: &Job, next: Option<DateTime<Utc>>, last: Option<&RunRecord>, paused: bool) -> Value {
    let what = match &job.item {
        Item::Schedule(s) => s.when().to_string(),
        Item::Trigger(t) => crate::automation::trigger_spec_words(l, t),
    };
    let why = crate::automation::held_words(l, job, paused).or_else(|| crate::automation::triggers::problem_of(&job.key));
    json!({
        "key": job.key,
        "name": job.name(),
        "kind": crate::automation::kind_word(l, job.kind()),
        "schedule": matches!(job.item, Item::Schedule(_)),
        "what": what,
        "next": next.filter(|_| job.runnable() && !paused).map(|at| at.to_rfc3339()),
        "enabled": job.enabled(),
        // A `.mighty.yaml` job is turned in its file.
        "own": job.origin == Origin::App,
        "runnable": job.runnable(),
        // MC-179: Dry Run is allowed even while a schedule is turned off, as long as the job is approved and valid.
        "canDryRun": job.approved && job.error.is_none(),
        "why": why,
        "last": last.map(|r| json!({ "state": r.state.name(), "at": r.fired_at })),
        // MC-440: the coming fire the person skipped with 이번만 건너뛰기 (RFC 3339).
        "skipped": crate::automation::skipped_fire(&job.key),
        // MC-445: its looks: the last that went through, the windows it could not look in, the newest ones (view only).
        "checks": crate::automation::checks::summary(&job.key),
    })
}

fn snapshot_json(l: &Locale, snapshot: &mighty_core::bot_snapshot::FolderSnapshotSummary) -> Value {
    let mut val = serde_json::to_value(snapshot).unwrap_or(Value::Null);
    if let Some(reason) = snapshot.skipped.as_ref() {
        val["skippedWords"] = json!(crate::bot_snapshot::skipped_words(l, reason));
    }
    val
}

/// MC-492: whether `record` could not start because the day's budget was crossed, so its card offers 사용 내역 보기. Before MC-455
/// (0.8.5) such a run was skipped with the daily budget's (`automation.skip.budget`) or the bot's own (`bot.budget.spent`) words in
/// the app's language then; since then the budget only warns, so only such older records say it.
pub fn budget_skip(record: &RunRecord) -> bool {
    record.state == RecordState::Skipped && record.error.as_deref().is_some_and(budget_words)
}

/// Whether `why` is one of [`BUDGET_WORDS`] with its blanks filled, so the desktop and the phone mark the same runs.
pub(crate) fn budget_words(why: &str) -> bool {
    BUDGET_WORDS.iter().any(|template| fits(template, why.trim()))
}

/// The words a run held by the daily budget was kept with before MC-455 (the budget now only warns): the daily budget's
/// (`automation.skip.budget`) and the bot's own (`bot.budget.spent`), in each language, as they were.
const BUDGET_WORDS: [&str; 8] = [
    "하루 예산을 넘어 건너뜀 ({spent} / {budget})",
    "Skipped: over the daily budget ({spent} / {budget})",
    "1日の予算を超えるためスキップ ({spent} / {budget})",
    "超出每日预算，已跳过（{spent} / {budget}）",
    "@{handle} 봇은 오늘 예산을 다 썼습니다({spent} / {budget}).",
    "@{handle} has spent its budget for today ({spent} of {budget}).",
    "@{handle} は今日の予算を使い切りました（{spent} / {budget}）。",
    "@{handle} 今天的预算已用完（{spent} / {budget}）。",
];

/// Whether `text` reads as `template` with its `{…}` filled: its own words, in their order, from its start to its end.
pub(crate) fn fits(template: &str, text: &str) -> bool {
    let mut parts = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        parts.push(&rest[..open]);
        rest = rest[open..].find('}').map_or("", |close| &rest[open + close + 1..]);
    }
    parts.push(rest);
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || !text.ends_with(last) || text.len() < first.len() + last.len() {
        return false;
    }
    let mut at = first.len();
    let end = text.len() - last.len();
    for part in &parts[1..parts.len() - 1] {
        match text[at..end].find(part) {
            Some(found) => at += found + part.len(),
            None => return false,
        }
    }
    true
}

/// One run: which job, how it went and why, what it cost, its link, and any non-Git snapshot summary.
pub fn run_row(l: &Locale, record: &RunRecord) -> Value {
    let link = |url: &Option<String>| url.clone().filter(|u| u.starts_with("https://") || u.starts_with("http://"));
    json!({
        "id": record.id,
        "name": record.name,
        "state": record.state.name(),
        "word": crate::automation::state_word(l, record.state.name()),
        "reason": record.reason,
        "why": record.error,
        "at": record.fired_at,
        "costUsd": record.cost_usd,
        "url": link(&record.url).or_else(|| link(&record.event_url)),
        "pane": record.pane,
        // MC-442: a skip the person chose (not a run that could not start).
        "chosen": record.state == RecordState::Skipped && crate::automation::chosen_skip(&record.id),
        // MC-492: it could not start past the day's budget (a record from before the budget only warned).
        "budget": budget_skip(record),
        // MC-187: what each step of a recipe came to.
        "steps": record.steps,
        // MC-179: non-Git folder snapshot changes & revert metadata.
        "snapshot": record.snapshot.as_ref().map(|s| snapshot_json(l, s)),
    })
}

/// MC-442: marks the rows of `runs` whose request waits in its pane's queue (`waiting` holds their record ids), so the bot home says
/// 순서를 기다리는 중 instead of 진행 중.
pub fn mark_queued(runs: &mut [Value], waiting: &std::collections::HashSet<String>) {
    for run in runs.iter_mut() {
        let queued = run.get("id").and_then(Value::as_str).is_some_and(|id| waiting.contains(id))
            && run.get("state").and_then(Value::as_str) == Some("running");
        run["queued"] = json!(queued);
    }
}

/// Whether `record` is a run of one of `jobs` (MC-440/442: its kind too, never another bot's job of the same name).
fn is_of(jobs: &[Job], record: &RunRecord) -> bool {
    job_of_record(jobs, record).is_some()
}

/// MC-442: the key of the job `record` is a run of: by its workspace, origin and name and its kind too, so a schedule and a trigger
/// of the same name are two jobs (as `retry_target` tells them apart).
pub fn job_of_record(jobs: &[Job], record: &RunRecord) -> Option<String> {
    jobs.iter()
        .map(Job::reference)
        .find(|j| j.workspace == record.workspace && j.origin == record.origin && j.name == record.name && j.kind == record.kind)
        .map(|j| j.key)
}

/// MC-183: the bot's figures over the last 7 and 30 days.
pub fn metrics(jobs: &[Job], records: &[RunRecord], now: DateTime<Utc>) -> Value {
    let own: Vec<&RunRecord> = records.iter().filter(|r| is_of(jobs, r)).collect();
    json!([metrics::compute(own.iter().copied(), now, 7), metrics::compute(own.iter().copied(), now, 30)])
}

/// MC-188: what a bot just made says before it has run once: a read-only look at where it works, its jobs (all turned off), and the
/// question whether to turn them on. Null once any of its jobs is on or has run.
fn onboarding(host: &Host, pane: &str, handle: &str, jobs: &[Job], records: &[RunRecord]) -> Value {
    let l = host.locale;
    let own: Vec<&Job> = jobs.iter().filter(|j| j.origin == Origin::App).collect();
    if own.is_empty() || own.iter().any(|j| j.enabled()) || records.iter().any(|r| is_of(jobs, r)) {
        return Value::Null;
    }
    let folder = {
        let view = host.view();
        view.snapshot
            .session(pane)
            .and_then(|s| s.working_folder.clone().or_else(|| view.snapshot.workspace(s.workspace_id()).map(|w| w.path().to_string())))
    };
    let mut facts = vec![];
    if let Some(folder) = folder.as_deref().filter(|f| !f.is_empty()) {
        facts.push(l.get_with("botHome.onboarding.folder", &[("folder", folder)]));
        if let Some(branch) = crate::workspace_mcp::git_head_branch(std::path::Path::new(folder)) {
            facts.push(l.get_with("botHome.onboarding.branch", &[("branch", &branch)]));
        }
        let mcp = crate::bot_draft::mcp_servers(std::path::Path::new(folder));
        if !mcp.is_empty() {
            facts.push(l.get_with("botHome.onboarding.mcp", &[("count", &mcp.len().to_string()), ("names", &mcp.join(", "))]));
        }
    }
    facts.push(l.get_with("botHome.onboarding.jobs", &[("count", &own.len().to_string())]));
    let rows: Vec<Value> = own
        .iter()
        .map(|j| {
            let what = match &j.item {
                Item::Schedule(s) => s.when().to_string(),
                Item::Trigger(t) => crate::automation::trigger_spec_words(&l, t),
            };
            json!({ "key": j.key, "name": j.name(), "what": what, "schedule": matches!(j.item, Item::Schedule(_)) })
        })
        .collect();
    json!({
        "greeting": l.get_with("botHome.onboarding.hello", &[("handle", handle)]),
        "facts": facts,
        "jobs": rows,
        "ask": l.get("botHome.onboarding.ask"),
    })
}

/// The newest runs of the jobs (by workspace, origin and name), newest first, quiet skips of one job in a row as one row with how
/// many (`times`).
pub fn run_rows(l: &Locale, jobs: &[Job], records: &[RunRecord]) -> Vec<Value> {
    let of = |r: &RunRecord| is_of(jobs, r);
    let mut out: Vec<(&RunRecord, usize)> = vec![];
    for record in records.iter().filter(|r| of(r)) {
        let count = record.times.max(1) as usize;
        let alike = out.last().is_some_and(|(last, _)| {
            last.state == RecordState::Skipped
                && (last.state, &last.name, &last.kind, &last.error, &last.reason)
                    == (record.state, &record.name, &record.kind, &record.error, &record.reason)
        });
        if alike && let Some((_, times)) = out.last_mut() {
            *times += count;
        } else if out.len() == MAX_RUNS {
            break;
        } else {
            out.push((record, count));
        }
    }
    out.into_iter()
        .map(|(record, times)| {
            let mut row = run_row(l, record);
            row["times"] = json!(times);
            // MC-442: which job it is a run of, so the bot home never lets one job's run stand for another's of the same name.
            row["job"] = json!(job_of_record(jobs, record));
            row
        })
        .collect()
}

/// The jobs in the order they come: the soonest next first, then what waits for an event, then what does not run.
pub fn in_order<'a>(jobs: &'a [Job], next: &HashMap<String, DateTime<Utc>>) -> Vec<&'a Job> {
    let mut out: Vec<&Job> = jobs.iter().collect();
    out.sort_by_key(|j| (!j.runnable(), next.get(&j.key).copied().unwrap_or(DateTime::<Utc>::MAX_UTC), j.name().to_string()));
    out
}

/// What 지금 실행 says came of it.
pub fn run_answer(l: &Locale, handle: &str, outcome: &FireOutcome) -> Value {
    match outcome {
        FireOutcome::Started => json!({ "ok": true, "note": l.get_with("botHome.started", &[("handle", handle)]) }),
        FireOutcome::Emitted(words) | FireOutcome::Completed(words) => json!({ "ok": true, "note": words }),
        FireOutcome::Asleep(words) | FireOutcome::OverBudget(words) | FireOutcome::Quiet(words) | FireOutcome::Failed(words) => {
            json!({ "error": words })
        }
    }
}

fn model(host: &Arc<Host>, pane: &str) -> Value {
    let l = host.locale;
    let (bot, title, provider, workspace) = {
        let view = host.view();
        let Some(session) = view.snapshot.session(pane) else { return Value::Null };
        let Some(bot) = session.bot.clone() else { return Value::Null };
        let workspace = view.snapshot.workspace(session.workspace_id()).filter(|w| !w.is_bot_home()).map(|w| w.name().to_string());
        (bot, session.title().to_string(), session.provider().to_string(), workspace)
    };
    let paused = crate::automation::paused();
    let jobs = crate::automation::jobs_of_bot(&bot.handle);
    let next = crate::automation::next_fires();
    let keys: Vec<&str> = jobs.iter().map(|j| j.key.as_str()).collect();
    let approvals: Vec<Value> = crate::automation::policy::approvals(host)
        .into_iter()
        .filter(|a| keys.contains(&a.key.as_str()))
        .map(|a| json!({ "id": a.id, "name": a.name, "what": a.what, "subject": a.event.subject, "title": a.event.title, "at": a.at }))
        .collect();
    let permission = crate::automation::permission_of(host, pane);
    let permission_preset = mighty_core::bot_risk::EasyPermission::from_mode(&provider, &permission).map(|p| l.get(p.label_key()));
    let spent = crate::automation::bot_spent_today(&bot.handle);
    let records = crate::automation::recent(None, mighty_core::automation::records::MAX_RECORDS);
    let rows: Vec<Value> = in_order(&jobs, &next)
        .into_iter()
        .map(|j| job_row(&l, j, next.get(&j.key).copied(), crate::automation::last_of(j).as_ref(), paused))
        .collect();
    let mut runs = run_rows(&l, &jobs, &records);
    // MC-179: include recent direct (non-scheduled) turns in non-Git bot folders so their changed files & revert action show too.
    let attached_ids: std::collections::HashSet<String> =
        runs.iter().filter_map(|r| r.get("snapshot").and_then(|s| s.get("id")).and_then(Value::as_str).map(str::to_string)).collect();
    for manifest in crate::bot_snapshot::recent_direct_for_bot(host, &bot.handle, pane, &attached_ids, MAX_RUNS) {
        let summary = manifest.summary();
        let name = manifest.meta.label.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("@{}", bot.handle));
        runs.push(json!({
            "id": format!("snap:{}", manifest.id),
            "name": name,
            "state": "done",
            "word": crate::automation::state_word(&l, "done"),
            "reason": l.get("bot.snapshot.directTurn"),
            "why": Value::Null,
            "at": manifest.finalized_at.as_deref().unwrap_or(&manifest.created_at),
            "costUsd": Value::Null,
            "url": Value::Null,
            "pane": pane,
            "times": 1,
            "steps": [],
            "snapshot": snapshot_json(&l, &summary),
        }));
    }
    runs.sort_by(|a, b| b.get("at").and_then(Value::as_str).unwrap_or("").cmp(a.get("at").and_then(Value::as_str).unwrap_or("")));
    runs.truncate(MAX_RUNS);
    // MC-442: a run whose request still waits for its turn in the pane's queue (taken, not started).
    mark_queued(&mut runs, &crate::automation::awaiting_start());
    json!({
        "pane": pane,
        "handle": bot.handle,
        "title": title,
        "agent": mighty_run::providers::name(&provider),
        "workspace": workspace,
        "permission": permission_preset.unwrap_or_else(|| mighty_composer::runtime::permission_label(&provider, &permission, &l)),
        "wide": mighty_core::bot_risk::reach(&permission) >= 3,
        "asleep": bot.is_asleep(),
        "muted": crate::automation::is_muted(pane),
        "paused": paused,
        "spent": spent,
        "budget": bot.budget_per_day,
        "approvals": approvals,
        "jobs": rows,
        "runs": runs,
        "metrics": metrics(&jobs, &records, Utc::now()),
        "onboarding": onboarding(host, pane, &bot.handle, &jobs, &records),
        // MC-447: its one-time requests: what each waits for, its looks, and how it ended.
        "once": crate::bot_once::waiting_cards(host, &bot.handle),
    })
}

/// The job `key`, when it is the bot's on `pane`.
fn job_of(host: &Host, pane: &str, key: &str) -> Option<Job> {
    let handle = host.view().snapshot.session(pane).and_then(|p| p.bot.as_ref().map(|b| b.handle.clone()))?;
    crate::automation::job(key).filter(|j| j.action().bot().is_some_and(|b| PaneBot::key(&b) == PaneBot::key(&handle)))
}

/// MC-441: what the report `id`'s 다시 실행 would start (the desktop's report box and the phone ask the same), or `error` saying why it
/// cannot.
pub fn report_rerun_preview(host: &Arc<Host>, id: &str) -> Value {
    let report = crate::bot_report::find(host, id);
    let Some((record, job)) = report.and_then(|r| Some((r.record?, r.job))) else {
        return json!({ "error": host.locale.get("automation.retry.gone") });
    };
    // MC-439: never another job's run than the one the card names.
    if let (Some(kept), Some(job)) = (crate::automation::record(&record), job)
        && kept.name != job
    {
        return json!({ "error": host.locale.get("bot.report.rerunMismatch") });
    }
    crate::automation::retry_preview(host, &record).unwrap_or_else(|error| json!({ "error": error }))
}

/// MC-441: the record `id` when it is a run of one of the pane's bot's jobs.
fn own_record(host: &Host, pane: &str, id: &str) -> Option<String> {
    let record = crate::automation::record(id)?;
    let key = job_of_record(&crate::automation::jobs(), &record)?;
    job_of(host, pane, &key).map(|_| record.id)
}

pub fn register(methods: &mut Registry) {
    methods.add("botHome", |host: Arc<Host>, args| async move { Ok(model(&host, arg(&args, "paneId").unwrap_or_default())) });
    // 지금 실행 (or MC-179 one-shot execution from Dry Run with `once: true`, which also runs a currently-disabled job once).
    methods.add("botHomeRun", |host: Arc<Host>, args| async move {
        let (pane, key) = (arg(&args, "paneId").unwrap_or_default().to_string(), arg(&args, "key").unwrap_or_default().to_string());
        let once = args.get("once").and_then(Value::as_bool).unwrap_or(false);
        let ran = match job_of(&host, &pane, &key) {
            Some(job) => {
                let res = if once {
                    crate::automation::run_now_once_outcome(&host, &job.key).await
                } else {
                    crate::automation::run_now_outcome(&host, &job.key).await
                };
                res.map(|outcome| (job, outcome))
            }
            None => Err(host.locale.get("automation.retry.gone")),
        };
        Ok(match ran {
            Ok((job, outcome)) => run_answer(&host.locale, &job.action().bot().unwrap_or_default(), &outcome),
            Err(error) => json!({ "error": error }),
        })
    });
    // MC-441: what a report's 다시 실행 would start, before it does: the job, where, what it does, what changed and what blocks it.
    methods.add("botReportRerunPreview", |host: Arc<Host>, args| async move {
        Ok(report_rerun_preview(&host, arg(&args, "id").unwrap_or_default()))
    });
    // MC-441: the bot home's own 다시 실행 (a run that could not start): what it would start first, as the report box's does; only a run
    // of this pane's bot's jobs.
    methods.add("botHomeRerunPreview", |host: Arc<Host>, args| async move {
        let Some(record) = own_record(&host, arg(&args, "paneId").unwrap_or_default(), arg(&args, "record").unwrap_or_default()) else {
            return Ok(json!({ "error": host.locale.get("automation.retry.gone") }));
        };
        Ok(crate::automation::retry_preview(&host, &record).unwrap_or_else(|error| json!({ "error": error })))
    });
    // MC-441: …and the run itself, on the person's yes to that preview (refused, as the preview said, while something blocks it).
    methods.add("botHomeRerun", |host: Arc<Host>, args| async move {
        let Some(record) = own_record(&host, arg(&args, "paneId").unwrap_or_default(), arg(&args, "record").unwrap_or_default()) else {
            return Ok(json!({ "error": host.locale.get("automation.retry.gone") }));
        };
        // MC-441: the bot home always sends the version its check showed: a yes without one is no yes to a check.
        Ok(match crate::automation::retry(&host, &record, Some(arg(&args, "version").unwrap_or_default())).await {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "error": error }),
        })
    });
    // MC-440: 이번만 건너뛰기 (`at`: the coming fire), or with `undo` the skip taken back.
    methods.add("botHomeSkipOnce", |host: Arc<Host>, args| async move {
        let Some(job) = job_of(&host, arg(&args, "paneId").unwrap_or_default(), arg(&args, "key").unwrap_or_default()) else {
            return Ok(json!({ "error": host.locale.get("automation.retry.gone") }));
        };
        if args.get("undo").and_then(Value::as_bool).unwrap_or(false) {
            crate::automation::unskip_once(&host, &job.key);
            return Ok(json!({ "ok": true }));
        }
        Ok(match crate::automation::skip_once(&host, &job.key, arg(&args, "at").unwrap_or_default()) {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "error": error }),
        })
    });
    // MC-440: 이 요청 취소: one run of the bot's that waits for its turn, taken out alone.
    methods.add("botHomeCancelWaiting", |host: Arc<Host>, args| async move {
        let (pane, record) = (arg(&args, "paneId").unwrap_or_default(), arg(&args, "record").unwrap_or_default());
        let handle = host.view().snapshot.session(pane).and_then(|p| p.bot.as_ref().map(|b| b.handle.clone()));
        let jobs = handle.map(|h| crate::automation::jobs_of_bot(&h)).unwrap_or_default();
        let mine = crate::automation::record(record).is_some_and(|r| is_of(&jobs, &r));
        if !mine {
            return Ok(json!({ "error": host.locale.get("automation.retry.gone") }));
        }
        Ok(match crate::automation::cancel_waiting(&host, record) {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "error": error }),
        })
    });
    // A job of the app's own turned on or off.
    methods.add("botHomeJob", |host: Arc<Host>, args| async move {
        let on = args.get("on").and_then(Value::as_bool).unwrap_or(false);
        let job = job_of(&host, arg(&args, "paneId").unwrap_or_default(), arg(&args, "key").unwrap_or_default());
        match job.filter(|j| j.origin == Origin::App) {
            Some(job) => {
                crate::automation::set_enabled(&host, &job.workspace, matches!(job.item, Item::Trigger(_)), job.name(), on);
                Ok(json!({ "ok": true }))
            }
            None => Ok(json!({ "error": host.locale.get("automation.retry.gone") })),
        }
    });
    methods.add("botMute", |host: Arc<Host>, args| async move {
        if let Some(pane) = arg(&args, "paneId") {
            crate::automation::set_muted(&host, pane, args.get("on").and_then(Value::as_bool).unwrap_or(false));
        }
        Ok(Value::Null)
    });
    // 모두 멈춤 (`stop`: and the runs going on now).
    methods.add("botsPause", |host: Arc<Host>, args| async move {
        let flag = |name: &str| args.get(name).and_then(Value::as_bool).unwrap_or(false);
        let stopped = crate::automation::set_paused(&host, flag("on"), flag("stop")).await;
        Ok(json!({ "stopped": stopped }))
    });
}

#[cfg(test)]
mod tests {
    use mighty_core::automation::spec::{Action, FireMode, ScheduleSpec};

    use super::*;

    fn job(name: &str, enabled: bool) -> Job {
        Job {
            key: format!("w:app:s:{name}"),
            workspace: "w".into(),
            workspace_name: "Shop".into(),
            workspace_path: "/w".into(),
            origin: Origin::App,
            approved: true,
            item: Item::Schedule(ScheduleSpec {
                name: name.into(),
                cron: Some("0 9 * * *".into()),
                enabled,
                action: Action { prompt: "secret prompt".into(), mode: FireMode::Heartbeat, pane: Some("@a".into()), ..Action::default() },
                ..ScheduleSpec::default()
            }),
            error: None,
        }
    }

    fn record(id: &str, name: &str, state: RecordState, why: Option<&str>) -> RunRecord {
        let l = serde_json::json!({
            "id": id, "workspace": "w", "workspaceName": "Shop", "name": name, "origin": "app", "kind": "schedule", "reason": "r",
            "firedAt": "2026-11-29T09:00:00Z", "state": state.name(), "error": why, "url": "javascript:alert(1)"
        });
        serde_json::from_value(l).unwrap()
    }

    #[test]
    fn the_soonest_job_comes_first_and_the_ones_off_last() {
        let jobs = vec![job("off", false), job("later", true), job("waits", true), job("soon", true)];
        let at = |h: u32| DateTime::parse_from_rfc3339(&format!("2026-11-29T{h:02}:00:00Z")).unwrap().with_timezone(&Utc);
        let next: HashMap<String, DateTime<Utc>> = [("w:app:s:later".to_string(), at(12)), ("w:app:s:soon".to_string(), at(9))].into();
        let names: Vec<&str> = in_order(&jobs, &next).iter().map(|j| j.name()).collect();
        assert_eq!(names, ["soon", "later", "waits", "off"]);
    }

    #[test]
    fn a_row_says_why_a_job_does_not_run_and_carries_no_prompt() {
        let l = Locale::new("en");
        let at = Utc::now();
        let on = job_row(&l, &job("a", true), Some(at), None, false);
        assert!(on["why"].is_null() && on["next"].is_string());
        let paused = job_row(&l, &job("a", true), Some(at), None, true);
        assert!(paused["why"].is_string() && paused["next"].is_null(), "{paused}");
        let off = job_row(&l, &job("a", false), None, Some(&record("1", "a", RecordState::Failed, Some("boom"))), false);
        assert_eq!((off["enabled"].as_bool(), off["last"]["state"].as_str()), (Some(false), Some("failed")));
        assert!(!format!("{on}{paused}{off}").contains("secret prompt"));
    }

    /// 지금 실행 says it started only when it did: a run over the budget, or one that could not start, says why.
    #[test]
    fn run_now_says_what_came_of_it() {
        for language in mighty_core::locale::LANGUAGES {
            let l = Locale::new(language);
            let of = |outcome| run_answer(&l, "kong", &outcome);
            let started = of(FireOutcome::Started);
            let words = started["note"].as_str().unwrap_or("");
            assert!(started["ok"] == true && words.contains("@kong") && !words.starts_with("botHome"), "{language}: {started}");
            assert_ne!(words, l.get_with("bot.report.rerunStarted", &[("handle", "kong")]), "{language}: it was not run before");
            assert_eq!(of(FireOutcome::Emitted("sent x".into()))["note"], "sent x");
            for outcome in [
                FireOutcome::OverBudget("why".into()),
                FireOutcome::Failed("why".into()),
                FireOutcome::Asleep("why".into()),
                FireOutcome::Quiet("why".into()),
            ] {
                let answer = of(outcome);
                assert!(answer["ok"].is_null() && answer["error"] == "why", "{answer}");
            }
        }
    }

    #[test]
    fn a_bot_s_runs_are_its_own_and_alike_skips_are_one_row() {
        let l = Locale::new("en");
        let mut records = vec![record("1", "a", RecordState::Done, None)];
        records.extend((0..30).map(|i| record(&format!("s{i}"), "a", RecordState::Skipped, Some("nothing"))));
        records.push(record("f", "a", RecordState::Failed, Some("boom")));
        records.push(record("f2", "a", RecordState::Failed, Some("boom")));
        records.push(record("x", "someone else's", RecordState::Done, None));
        let rows = run_rows(&l, &[job("a", true)], &records);
        let seen: Vec<(&str, u64)> = rows.iter().map(|r| (r["id"].as_str().unwrap(), r["times"].as_u64().unwrap())).collect();
        assert_eq!(seen, [("1", 1), ("s0", 30), ("f", 1), ("f2", 1)]);
        assert!(rows[0]["url"].is_null(), "only http links");
        let many: Vec<RunRecord> = (0..50).map(|i| record(&i.to_string(), "a", RecordState::Done, None)).collect();
        assert_eq!(run_rows(&l, &[job("a", true)], &many).len(), MAX_RUNS);
    }

    /// MC-492: a run that could not start past the day's budget (kept in any language before the budget only warned) is marked so,
    /// for its card's 사용 내역 보기; any other skip or failure is not.
    #[test]
    fn a_run_held_by_the_budget_is_marked() {
        let l = Locale::new("en");
        for words in [
            "Skipped: over the daily budget ($5.20 / $5.00)",
            "1日の予算を超えるためスキップ ($5.20 / $5.00)",
            "하루 예산을 넘어 건너뜀 ($5.20 / $5.00)",
            "超出每日预算，已跳过（$5.20 / $5.00）",
            "@kong has spent its budget for today ($2.00 of $2.00).",
            "@콩 봇은 오늘 예산을 다 썼습니다($2.00 / $2.00).",
        ] {
            assert!(budget_skip(&record("b", "a", RecordState::Skipped, Some(words))), "{words}");
            assert_eq!(run_row(&l, &record("b", "a", RecordState::Skipped, Some(words)))["budget"], true);
        }
        for (state, why) in [
            (RecordState::Skipped, Some("nothing to do")),
            (RecordState::Skipped, None),
            (RecordState::Failed, Some("하루 예산을 넘어 건너뜀 ($5.20 / $5.00)")),
            (RecordState::Done, None),
        ] {
            assert_eq!(run_row(&l, &record("x", "a", state, why))["budget"], false, "{state:?} {why:?}");
        }
    }

    /// MC-183: the figures count only the bot's own runs; MC-187: a run row carries its steps.
    #[test]
    fn the_figures_are_the_bot_s_own_and_a_run_row_has_its_steps() {
        let l = Locale::new("en");
        let now = Utc::now();
        let mut mine = record("1", "a", RecordState::Done, None);
        mine.fired_at = now.to_rfc3339();
        mine.cost_usd = Some(0.5);
        mine.steps = vec![mighty_core::automation::steps::StepRun {
            id: "check".into(),
            kind: "shell".into(),
            state: mighty_core::automation::steps::StepState::Done,
            ms: 12,
            exit: Some(0),
            route: None,
            note: None,
        }];
        let mut other = record("2", "someone else's", RecordState::Failed, Some("x"));
        other.fired_at = now.to_rfc3339();
        let figures = metrics(&[job("a", true)], &[mine.clone(), other], now);
        assert_eq!(figures[0]["runs"], 1);
        assert_eq!(figures[0]["successPercent"], 100);
        assert_eq!(figures[1]["days"], 30);
        assert_eq!(run_row(&l, &mine)["steps"][0]["id"], "check");
    }

    /// MC-442: a run whose request still waits in its pane's queue says so; a running one, or one that has ended, does not.
    #[test]
    fn a_run_waiting_in_its_queue_is_marked_queued() {
        let mut runs = vec![
            serde_json::json!({ "id": "r1", "state": "running" }),
            serde_json::json!({ "id": "r2", "state": "running" }),
            serde_json::json!({ "id": "r3", "state": "done" }),
        ];
        let waiting: std::collections::HashSet<String> = ["r1".to_string(), "r3".to_string()].into();
        mark_queued(&mut runs, &waiting);
        let marks: Vec<bool> = runs.iter().map(|r| r["queued"].as_bool().unwrap()).collect();
        assert_eq!(marks, [true, false, false]);
    }
}

#[cfg(test)]
mod job_of_record_tests {
    use mighty_core::automation::spec::{ScheduleSpec, TriggerSpec};

    use super::*;

    fn job(key: &str, item: Item) -> Job {
        Job {
            key: key.into(),
            workspace: "w".into(),
            workspace_name: "Shop".into(),
            workspace_path: "/w".into(),
            origin: Origin::App,
            approved: true,
            item,
            error: None,
        }
    }

    fn record(id: &str, kind: &str) -> RunRecord {
        serde_json::from_value(json!({
            "id": id, "workspace": "w", "name": "Receipts", "origin": "app", "kind": kind, "reason": "r",
            "firedAt": "2026-11-29T09:00:00Z", "state": "done"
        }))
        .unwrap()
    }

    /// MC-442: a schedule and a trigger of the same name are two jobs: each run row says which one it is a run of, so the bot home
    /// never lets one's good run hide the other's failure.
    #[test]
    fn a_run_row_names_its_own_job_among_two_of_the_same_name() {
        let schedule = job(
            "k-schedule",
            Item::Schedule(ScheduleSpec { name: "Receipts".into(), cron: Some("0 9 * * *".into()), ..ScheduleSpec::default() }),
        );
        let trigger: TriggerSpec = serde_json::from_value(json!({
            "name": "Receipts", "on": {"type": "web", "url": "https://shop.example/receipts"}, "prompt": "p"
        }))
        .unwrap();
        let trigger = job("k-trigger", Item::Trigger(trigger));
        let kind = trigger.kind().to_string();
        let jobs = [schedule, trigger];
        assert_eq!(job_of_record(&jobs, &record("a", "schedule")).as_deref(), Some("k-schedule"));
        assert_eq!(job_of_record(&jobs, &record("b", &kind)).as_deref(), Some("k-trigger"));
        let l = Locale::new("en");
        let rows = run_rows(&l, &jobs, &[record("b", &kind), record("a", "schedule")]);
        let named: Vec<&str> = rows.iter().map(|r| r["job"].as_str().unwrap()).collect();
        assert_eq!(named, ["k-trigger", "k-schedule"]);
    }

    /// MC-440/442/445: a bot whose job is only the schedule never takes the same-named trigger's run as its own (to list, cancel or
    /// count), and each job finds only its own runs and its own record of looks.
    #[test]
    fn a_job_of_the_same_name_and_another_kind_is_not_the_bots() {
        let schedule = job(
            "k-schedule",
            Item::Schedule(ScheduleSpec { name: "Receipts".into(), cron: Some("0 9 * * *".into()), ..ScheduleSpec::default() }),
        );
        let trigger: TriggerSpec = serde_json::from_value(json!({
            "name": "Receipts", "on": {"type": "web", "url": "https://shop.example/receipts"}, "prompt": "p"
        }))
        .unwrap();
        let trigger = job("k-trigger", Item::Trigger(trigger));
        let kind = trigger.kind().to_string();
        let theirs = record("t", &kind);
        let mine = record("s", "schedule");
        let jobs = [schedule.clone()];
        assert!(!is_of(&jobs, &theirs));
        assert!(is_of(&jobs, &mine));
        assert!(schedule.is_run(&mine) && !schedule.is_run(&theirs));
        assert!(trigger.is_run(&theirs) && !trigger.is_run(&mine));
        let rows = run_rows(&Locale::new("en"), &jobs, &[theirs.clone(), mine.clone()]);
        let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["s"]);
        let history = mighty_core::automation::records::History { records: vec![mine, theirs] };
        assert_eq!(history.last_of("w", "app", "Receipts", "schedule").map(|r| r.id.as_str()), Some("s"));
        assert_eq!(history.last_of("w", "app", "Receipts", &kind).map(|r| r.id.as_str()), Some("t"));
    }
}
