//! MC-577: 봇 현황 (shell/BotBoard.tsx): every schedule and trigger of this computer on one screen, by what starts it — what must
//! happen, which bot then works, what it is asked to do and how its last runs went — with the few things a person does there: run
//! one now, turn one on or off, and give or remove one whose bot is gone.
//!
//! The model (`botBoard`) carries each job's own parts, not sentences: the page words them as the wizard does. Its request goes out
//! cut ([`PROMPT_CHARS`]), and an MCP tool's arguments never do.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Local, NaiveDate, Utc};
use mighty_core::automation::records::{MAX_RECORDS, RecordState, RunRecord};
use mighty_core::automation::spec::{Action, FireMode, TriggerSource};
use mighty_core::locale::Locale;
use mighty_core::model::{AppSnapshot, PaneBot};
use serde_json::{Value, json};

use crate::automation::{Item, Job, Origin, wake};
use crate::bot_home::{in_order, job_of_record, run_answer};
use crate::bot_report::Report;
use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// The runs a job's row draws as dots.
pub const RUNS: usize = 14;
/// How much of a job's request goes to the page.
pub const PROMPT_CHARS: usize = 600;

fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max { text.to_string() } else { format!("{}…", text.chars().take(max - 1).collect::<String>().trim_end()) }
}

/// Who works when the job fires: the bot (`pane` null when there is none of that name), a pane by its title, or a new pane.
fn target(snapshot: &AppSnapshot, action: &Action) -> Value {
    if let Some(handle) = action.bot() {
        let pane = snapshot.bot_pane(&handle);
        let handle = pane.and_then(|p| p.bot.as_ref().map(|b| b.handle.clone())).unwrap_or(handle);
        return json!({ "kind": "bot", "handle": handle, "pane": pane.map(|p| p.id().to_string()) });
    }
    if action.mode == FireMode::Heartbeat {
        return json!({ "kind": "pane", "title": action.pane });
    }
    json!({ "kind": "new", "agent": mighty_run::providers::name(action.agent()), "worktree": action.worktree })
}

/// What a trigger listens to, as the page words it. An MCP tool's arguments and how its answer is read stay here.
fn source(on: &TriggerSource) -> Value {
    let mut value = serde_json::to_value(on).unwrap_or(Value::Null);
    if matches!(on, TriggerSource::Mcp { .. })
        && let Some(fields) = value.as_object_mut()
    {
        fields.remove("args");
        fields.remove("item");
    }
    value
}

/// One run: how it went and what its bot's report said of it (a run that found nothing to say reports `ok`).
fn run(record: &RunRecord, reports: &HashMap<&str, &Report>) -> Value {
    let report = reports.get(record.id.as_str());
    json!({
        "id": record.id,
        "state": record.state.name(),
        "at": record.fired_at,
        "why": record.error,
        "report": report.map(|r| json!({ "id": r.id, "status": r.status, "summary": cut(&r.summary, 200) })),
    })
}

/// The reports by the run each is of.
fn by_record(reports: &[Report]) -> HashMap<&str, &Report> {
    reports.iter().filter_map(|r| Some((r.record.as_deref()?, r))).collect()
}

/// One job: its own parts, who works, whether and why it does not run, when it comes next and its newest runs.
fn row(
    l: &Locale,
    snapshot: &AppSnapshot,
    job: &Job,
    next: Option<DateTime<Utc>>,
    paused: bool,
    records: &[RunRecord],
    reports: &HashMap<&str, &Report>,
) -> Value {
    let action = job.action();
    // A bot that sleeps or is gone lets its times pass by.
    let sleeps = action.bot().is_some_and(|handle| snapshot.bot_pane(&handle).and_then(|p| p.bot.as_ref()).is_none_or(PaneBot::is_asleep));
    let mut row = json!({
        "key": job.key,
        "name": job.name(),
        "kind": job.kind(),
        "workspace": job.workspace_name,
        "enabled": job.enabled(),
        // A `.mighty.yaml` job is turned in its file.
        "own": job.origin == Origin::App,
        "runnable": job.runnable(),
        "why": crate::automation::held_words(l, job, paused).or_else(|| crate::automation::triggers::problem_of(&job.key)),
        "next": next.filter(|_| job.runnable() && !paused && !sleeps).map(|at| at.to_rfc3339()),
        "target": target(snapshot, action),
        "do": action.effective_kind().name(),
        "with": action.with,
        "steps": action.steps.iter().map(|s| s.kind.name()).collect::<Vec<_>>(),
        "prompt": cut(&action.prompt, PROMPT_CHARS),
        "runs": records.iter().filter(|r| job.is_run(r)).take(RUNS).map(|r| run(r, reports)).collect::<Vec<_>>(),
    });
    match &job.item {
        Item::Schedule(s) => {
            row["when"] = json!({ "at": s.when(), "catchUp": s.catch_up, "precheck": s.precheck.as_deref().map(|c| cut(c, 200)) });
        }
        Item::Trigger(t) => {
            row["on"] = source(&t.on);
            row["where"] = json!(t.conditions);
            row["policy"] = json!(t.policy);
            row["approves"] = json!(t.policy.approves(action));
            row["concurrency"] = json!(t.policy.concurrency(action));
        }
    }
    row
}

/// Today's runs (by `day`, the computer's calendar day), the oldest first. A precheck's "nothing to do", kept as one record however
/// often it came (`times`), is no run.
fn today(jobs: &[Job], records: &[RunRecord], reports: &HashMap<&str, &Report>, day: NaiveDate) -> Vec<Value> {
    let mut out: Vec<(DateTime<Utc>, Value)> = records
        .iter()
        .filter(|r| !(r.state == RecordState::Skipped && r.times > 0))
        .filter_map(|r| {
            let at = DateTime::parse_from_rfc3339(&r.fired_at).ok()?.with_timezone(&Utc);
            if at.with_timezone(&Local).date_naive() != day {
                return None;
            }
            let mut value = run(r, reports);
            value["job"] = json!(job_of_record(jobs, r)?);
            Some((at, value))
        })
        .collect();
    out.sort_by_key(|(at, _)| *at);
    out.into_iter().map(|(_, value)| value).collect()
}

fn model(host: &Arc<Host>) -> Value {
    crate::automation::refresh_if_stale(host);
    let l = host.locale;
    let snapshot = host.view().snapshot.clone();
    let paused = crate::automation::paused();
    let jobs = crate::automation::jobs();
    let next = crate::automation::next_fires();
    let records = crate::automation::recent(None, MAX_RECORDS);
    let kept = crate::bot_report::newest(host, usize::MAX, |_| true);
    let reports = by_record(&kept);
    let bots: Vec<Value> = snapshot
        .sessions()
        .iter()
        .filter(|s| s.mirror.is_none())
        .filter_map(|s| {
            let bot = s.bot.as_ref()?;
            Some(json!({
                "pane": s.id(),
                "handle": bot.handle,
                "asleep": bot.is_asleep(),
                "muted": crate::automation::is_muted(s.id()),
                "spent": crate::automation::bot_spent_today(&bot.handle),
                "budget": bot.budget_per_day,
            }))
        })
        .collect();
    let approvals: Vec<Value> = crate::automation::policy::approvals(host)
        .into_iter()
        .map(|a| json!({ "id": a.id, "key": a.key, "name": a.name, "what": a.what, "title": a.event.title, "at": a.at }))
        .collect();
    json!({
        "paused": paused,
        "wake": { "supported": wake::supported() && host.may_change_machine(), "on": wake::enabled() },
        // Whether the webhook listener takes calls now.
        "listening": crate::automation::triggers::listening().is_some(),
        "bots": bots,
        "jobs": in_order(&jobs, &next)
            .into_iter()
            .map(|j| row(&l, &snapshot, j, next.get(&j.key).copied(), paused, &records, &reports))
            .collect::<Vec<_>>(),
        "approvals": approvals,
        "today": today(&jobs, &records, &reports, Local::now().date_naive()),
    })
}

/// The app's own job `key`: one of a `.mighty.yaml` is its file's to change.
fn own(host: &Host, key: &str) -> Result<Job, String> {
    crate::automation::job(key).filter(|j| j.origin == Origin::App).ok_or_else(|| host.locale.get("automation.retry.gone"))
}

/// `item` sent to the bot `handle` instead.
fn sent_to(item: &Item, handle: &str) -> Item {
    let mut item = item.clone();
    let action = match &mut item {
        Item::Schedule(s) => &mut s.action,
        Item::Trigger(t) => &mut t.action,
    };
    action.mode = FireMode::Heartbeat;
    action.pane = Some(format!("@{handle}"));
    item
}

/// Gives the job `key` to the bot on `pane`. The words saying it.
fn give(host: &Arc<Host>, key: &str, pane: &str) -> Result<String, String> {
    let job = own(host, key)?;
    let handle = host.view().snapshot.session(pane).and_then(|p| p.bot.as_ref().map(|b| b.handle.clone()));
    let handle = handle.ok_or_else(|| host.locale.get("automation.retry.gone"))?;
    match sent_to(&job.item, &handle) {
        Item::Schedule(spec) => crate::automation::put_schedule(host, &job.workspace, None, spec)?,
        Item::Trigger(spec) => crate::automation::put_trigger(host, &job.workspace, None, spec)?,
    }
    Ok(host.locale.get_with("botBoard.given", &[("handle", &handle)]))
}

fn answer(done: Result<Option<String>, String>) -> Value {
    match done {
        Ok(note) => json!({ "ok": true, "note": note }),
        Err(error) => json!({ "error": error }),
    }
}

pub fn register(methods: &mut Registry) {
    methods.add("botBoard", |host: Arc<Host>, _args| async move { Ok(model(&host)) });
    methods.add("botBoardRun", |host: Arc<Host>, args| async move {
        let key = arg(&args, "key").unwrap_or_default().to_string();
        let handle = crate::automation::job(&key).and_then(|j| j.action().bot());
        Ok(match crate::automation::run_now_outcome(&host, &key).await {
            Ok(outcome) => {
                let mut said = run_answer(&host.locale, handle.as_deref().unwrap_or_default(), &outcome);
                // "Sent to @…" is a bot's; a job that opens its own pane just started.
                if handle.is_none() && outcome == crate::automation::fire::FireOutcome::Started {
                    said["note"] = json!(host.locale.get("botBoard.started"));
                }
                said
            }
            Err(error) => json!({ "error": error }),
        })
    });
    methods.add("botBoardTurn", |host: Arc<Host>, args| async move {
        let on = args.get("on").and_then(Value::as_bool).unwrap_or(false);
        Ok(answer(own(&host, arg(&args, "key").unwrap_or_default()).map(|job| {
            crate::automation::set_enabled(&host, &job.workspace, matches!(job.item, Item::Trigger(_)), job.name(), on);
            None
        })))
    });
    // 고치기, and 조건 추가 for one bot: the settings' form, filled.
    methods.add("botBoardEdit", |host: Arc<Host>, args| async move {
        Ok(answer(own(&host, arg(&args, "key").unwrap_or_default()).map(|job| {
            crate::settings::jobs::open_form_of(&host, &job);
            None
        })))
    });
    methods.add("botBoardAdd", |host: Arc<Host>, args| async move {
        let bot = host
            .view()
            .snapshot
            .session(arg(&args, "paneId").unwrap_or_default())
            .and_then(|p| Some((p.workspace_id().to_string(), p.bot.as_ref()?.handle.clone(), p.provider().to_string())));
        let Some((workspace, handle, agent)) = bot else {
            return Ok(json!({ "error": host.locale.get("automation.retry.gone") }));
        };
        crate::settings::jobs::preset_for_bot(&host, &workspace, &handle, &agent, arg(&args, "kind").unwrap_or("schedule"));
        Ok(answer(Ok(None)))
    });
    // The jobs are read again before the answer, so the page that asks next sees them as they are now.
    methods.add("botBoardGive", |host: Arc<Host>, args| async move {
        let done = give(&host, arg(&args, "key").unwrap_or_default(), arg(&args, "paneId").unwrap_or_default());
        crate::automation::reload(&host).await;
        Ok(answer(done.map(Some)))
    });
    methods.add("botBoardRemove", |host: Arc<Host>, args| async move {
        let done = own(&host, arg(&args, "key").unwrap_or_default()).map(|job| {
            crate::automation::remove_own(&host, &job.workspace, matches!(job.item, Item::Trigger(_)), job.name());
            Some(host.locale.get_with("botBoard.removed", &[("name", job.name())]))
        });
        crate::automation::reload(&host).await;
        Ok(answer(done))
    });
    // The settings' 앱이 꺼져 있어도 예약·트리거 실행.
    methods.add("botBoardWake", |host: Arc<Host>, args| async move {
        if !(wake::supported() && host.may_change_machine()) {
            return Ok(json!({ "error": host.locale.get("automation.wake.unsupported") }));
        }
        let on = args.get("on").and_then(Value::as_bool).unwrap_or(false);
        wake::set_enabled(&host, on);
        Ok(answer(Ok(on.then(|| host.locale.get("botBoard.wake.turnedOn")))))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::Wire;

    fn job(kind: char, name: &str, spec: Value) -> Job {
        let item = match kind {
            's' => Item::Schedule(serde_json::from_value(spec).unwrap()),
            _ => Item::Trigger(serde_json::from_value(spec).unwrap()),
        };
        Job {
            key: format!("w:app:{kind}:{name}"),
            workspace: "w".into(),
            workspace_name: "Shop".into(),
            workspace_path: "/w".into(),
            origin: Origin::App,
            approved: true,
            item,
            error: None,
        }
    }

    fn morning(prompt: &str) -> Job {
        job('s', "morning", json!({ "name": "morning", "cron": "0 7 * * *", "prompt": prompt, "mode": "heartbeat", "pane": "@Kong" }))
    }

    fn record(id: &str, name: &str, kind: &str, at: &str, state: RecordState) -> RunRecord {
        serde_json::from_value(json!({
            "id": id, "workspace": "w", "name": name, "origin": "app", "kind": kind, "reason": "r", "firedAt": at, "state": state.name()
        }))
        .unwrap()
    }

    fn report(id: &str, of: &str, status: &str) -> Report {
        serde_json::from_value(json!({
            "id": id, "handle": "kong", "status": status, "summary": "s", "at": "2026-12-30T00:00:00Z", "record": of
        }))
        .unwrap()
    }

    fn snapshot(handle: &str) -> AppSnapshot {
        AppSnapshot::read(&json!({
            "version": 1,
            "workspaces": [{ "id": "w", "name": "Shop", "path": "/w", "createdAt": "2026-12-01T00:00:00Z" }],
            "sessions": [{ "id": "p", "workspaceId": "w", "title": "Kong", "provider": "claude", "status": "idle",
                "createdAt": "2026-12-01T00:00:00Z", "updatedAt": "2026-12-01T00:00:00Z", "bot": { "handle": handle } }]
        }))
        .unwrap()
    }

    fn drawn(snapshot: &AppSnapshot, job: &Job, records: &[RunRecord], reports: &[Report]) -> Value {
        row(&Locale::new("en"), snapshot, job, None, false, records, &by_record(reports))
    }

    /// A bot that sleeps or is gone lets its times pass by, so the board names no next one, as the sidebar does.
    #[test]
    fn a_bot_that_sleeps_or_is_gone_has_no_next_run() {
        let next = |snapshot: &AppSnapshot, job: &Job| {
            row(&Locale::new("en"), snapshot, job, Some(Utc::now()), false, &[], &HashMap::new())["next"].is_string()
        };
        assert!(next(&snapshot("kong"), &morning("look")));
        assert!(!next(&snapshot("other"), &morning("look")), "no bot of that name");
        let mut asleep = snapshot("kong");
        let mut pane = (**asleep.session("p").unwrap()).clone();
        pane.bot.as_mut().unwrap().asleep = Some(true);
        asleep.sessions_mut()[0] = Arc::new(pane);
        assert!(!next(&asleep, &morning("look")));
        let own_pane = job('s', "n", json!({ "name": "n", "cron": "0 7 * * *", "prompt": "p", "agent": "codex" }));
        assert!(next(&asleep, &own_pane), "one that opens a pane of its own needs no bot");
    }

    /// The bot is named as it calls itself, and one that is not there has no pane: the board says the job cannot reach it.
    #[test]
    fn a_job_says_who_works_and_whether_that_bot_is_there() {
        let there = drawn(&snapshot("kong"), &morning("look"), &[], &[]);
        assert_eq!(there["target"], json!({ "kind": "bot", "handle": "kong", "pane": "p" }));
        let gone = drawn(&snapshot("other"), &morning("look"), &[], &[]);
        assert_eq!(gone["target"], json!({ "kind": "bot", "handle": "Kong", "pane": null }));
        let own_pane = job('s', "n", json!({ "name": "n", "cron": "0 7 * * *", "prompt": "p", "agent": "codex", "worktree": true }));
        let target = &drawn(&snapshot("kong"), &own_pane, &[], &[])["target"];
        assert_eq!((target["kind"].as_str(), target["worktree"].as_bool()), (Some("new"), Some(true)));
        assert!(target["agent"].as_str().is_some_and(|a| a.contains("Codex")), "{target}");
    }

    /// The request is cut and an MCP tool's arguments stay in the app.
    #[test]
    fn a_long_request_is_cut_and_a_tool_s_arguments_stay_here() {
        let long = drawn(&snapshot("kong"), &morning(&"가".repeat(PROMPT_CHARS + 50)), &[], &[]);
        assert_eq!(long["prompt"].as_str().unwrap().chars().count(), PROMPT_CHARS);
        assert!(long["prompt"].as_str().unwrap().ends_with('…'));
        assert_eq!(drawn(&snapshot("kong"), &morning(" look \n"), &[], &[])["prompt"], "look");
        let mcp = job(
            't',
            "m",
            json!({ "name": "m", "prompt": "p", "on": { "type": "mcp", "server": "s", "tool": "list", "args": { "token": "hidden" } } }),
        );
        let row = drawn(&snapshot("kong"), &mcp, &[], &[]);
        assert_eq!((row["on"]["server"].as_str(), row["on"]["everyMinutes"].is_number()), (Some("s"), true));
        assert!(!row.to_string().contains("hidden"), "{row}");
    }

    /// A trigger says what it takes, how it is held back and that a command waits for a yes; a schedule its time and its catch-up.
    #[test]
    fn a_trigger_says_its_conditions_and_policy_and_a_schedule_its_time() {
        let deploy = job(
            't',
            "d",
            json!({ "name": "d", "on": { "type": "event", "name": "release.done" }, "do": "run", "with": { "command": "make ship" },
                "where": [{ "field": "data.base", "op": "eq", "value": "main" }], "policy": { "dailyCap": 3 } }),
        );
        let row = drawn(&snapshot("kong"), &deploy, &[], &[]);
        assert_eq!(row["kind"], "event");
        assert_eq!(row["on"], json!({ "type": "event", "name": "release.done" }));
        assert_eq!(row["where"][0]["field"], "data.base");
        assert_eq!(
            (row["approves"].as_bool(), row["concurrency"].as_u64(), row["policy"]["dailyCap"].as_u64()),
            (Some(true), Some(1), Some(3))
        );
        assert_eq!((row["do"].as_str(), row["with"]["command"].as_str()), (Some("run"), Some("make ship")));
        assert!(row.get("when").is_none());
        let time = drawn(&snapshot("kong"), &morning("p"), &[], &[]);
        assert_eq!(time["when"]["at"], "0 7 * * *");
        assert!(time["when"]["catchUp"].is_string() && time.get("on").is_none(), "{time}");
    }

    /// Its newest runs, each with what its report said; another job's run of the same name and another kind is not its own.
    #[test]
    fn a_job_s_runs_are_its_newest_with_their_reports() {
        let at = "2026-12-29T22:00:00Z";
        let mut records =
            vec![record("new", "morning", "schedule", at, RecordState::Done), record("theirs", "morning", "web", at, RecordState::Failed)];
        records.extend((0..30).map(|i| record(&format!("r{i}"), "morning", "schedule", at, RecordState::Done)));
        let row = drawn(&snapshot("kong"), &morning("p"), &records, &[report("rep", "new", "report")]);
        let runs = row["runs"].as_array().unwrap();
        assert_eq!(runs.len(), RUNS);
        assert_eq!((runs[0]["id"].as_str(), runs[0]["report"]["status"].as_str()), (Some("new"), Some("report")));
        assert!(runs[1]["report"].is_null() && runs.iter().all(|r| r["id"] != "theirs"));
    }

    /// Today's runs are the calendar day's, oldest first, of the jobs there are; a quiet look counted many times is no run.
    #[test]
    fn today_is_the_day_s_runs_in_order() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let at = |d: u32, h: u32| {
            day.with_day0(d).unwrap().and_hms_opt(h, 0, 0).unwrap().and_local_timezone(Local).unwrap().with_timezone(&Utc).to_rfc3339()
        };
        use chrono::Datelike;
        let mut quiet = record("quiet", "morning", "schedule", &at(29, 9), RecordState::Skipped);
        quiet.times = 5;
        let records = [
            record("late", "morning", "schedule", &at(29, 20), RecordState::Failed),
            record("early", "morning", "schedule", &at(29, 1), RecordState::Done),
            record("yesterday", "morning", "schedule", &at(28, 20), RecordState::Done),
            record("removed", "no such job", "schedule", &at(29, 8), RecordState::Done),
            quiet,
        ];
        let rows = today(&[morning("p")], &records, &HashMap::new(), day);
        let seen: Vec<(&str, &str)> = rows.iter().map(|r| (r["id"].as_str().unwrap(), r["job"].as_str().unwrap())).collect();
        assert_eq!(seen, [("early", "w:app:s:morning"), ("late", "w:app:s:morning")]);
    }

    /// 다른 봇에 맡기기 changes only who works.
    #[test]
    fn a_job_given_to_another_bot_keeps_the_rest() {
        let before = morning("look");
        let Item::Schedule(after) = sent_to(&before.item, "보리") else { panic!("a schedule stays one") };
        let Item::Schedule(old) = &before.item else { unreachable!() };
        assert_eq!((after.action.bot().as_deref(), after.action.prompt.as_str()), (Some("보리"), "look"));
        assert_eq!((&after.cron, &after.name, after.enabled), (&old.cron, &old.name, old.enabled));
    }
}
