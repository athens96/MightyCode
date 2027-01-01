//! MC-585: what 작업 현황 and the sidebar's 지금 list say of the work under way over every workspace: each running pane's step (n of m,
//! as its progress panel and the pet count them), and the panes whose run ended today with the first sentence of what they said. The
//! frame goes out about once a second while something runs, so each pane's step list and the ended panes go out only while 작업 현황
//! shows. MC-612: it is built far more often while an answer streams; [`PassingWords`] keeps the words that only follow a run as they
//! were until the next second, and the frame's clocks are all read at the whole second (host.rs `shell_model_with`).

use std::collections::HashMap;

use chrono::Local;
use mighty_companion::progress::CompanionProgress;
use mighty_core::control::events::WaitingOn;
use mighty_core::locale::Locale;
use mighty_core::model::{AppSnapshot, RunSession};
use mighty_core::shell::{self, EndedPane, PaneNow, PaneStep, ShellModel};
use mighty_core::time::{self, DateTimeOffset};
use mighty_graph::flow::steps::ProgressState;
use mighty_graph::support;

/// The longest line and step sent, in characters.
const LINE_CHARS: usize = 160;

fn line(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = match text.char_indices().nth(LINE_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    };
    (!text.is_empty()).then_some(text)
}

fn unix_ms(at: DateTimeOffset) -> i64 {
    at.to_chrono().timestamp_millis()
}

fn today(at: DateTimeOffset, now: DateTimeOffset) -> bool {
    at.to_chrono().with_timezone(&Local).date_naive() == now.to_chrono().with_timezone(&Local).date_naive()
}

/// What the pane under way does now, and its request's steps.
fn now_of(pane: &RunSession, now: DateTimeOffset, locale: &Locale) -> (PaneNow, Vec<PaneStep>) {
    let waiting = WaitingOn::of(pane);
    // The newest request and the notice turns after it are all its progress reads.
    let runs = pane.graph_runs();
    let runs = &runs[support::newest_request_index(runs).unwrap_or(0)..];
    let progress = CompanionProgress::newest_with_waiting(runs, 0, waiting, now, locale);
    let rows = progress.as_ref().map_or(&[][..], |p| &p.rows);
    // "3/9" counts every step, also those past the rows the panel holds.
    let (done, total) = progress
        .as_ref()
        .and_then(|p| p.count.as_deref()?.split_once('/'))
        .and_then(|(done, total)| Some((done.parse().ok()?, total.parse().ok()?)))
        .unwrap_or_default();
    let timing = pane.run_timing.as_ref().filter(|t| t.is_valid() && t.finished_at.is_none());
    let step = progress.as_ref().and_then(|p| p.current_step());
    let passing = waiting.is_none() && step.is_none();
    let doing = match waiting {
        Some(on) => Some(shell::waiting_words(locale, on)),
        None => step
            .map(str::to_string)
            .or_else(|| progress.as_ref()?.now.as_ref().map(|now| now.text.clone()))
            .or_else(|| shell::make_card(pane, Default::default()).last_activity),
    };
    let steps = rows
        .iter()
        .filter_map(|row| {
            let tone = match row.state {
                ProgressState::Done => "done",
                ProgressState::Current => "run",
                ProgressState::Pending => "idle",
                ProgressState::Stopped => "stop",
                ProgressState::Failed => "err",
            };
            Some(PaneStep { text: line(&row.text)?, tone })
        })
        .collect();
    let state = PaneNow {
        line: doing.as_deref().and_then(line),
        done,
        total,
        clock: timing.map(|t| shell::timing_label(locale, t, now)),
        since: timing.map(|t| unix_ms(t.started_at)),
        passing,
    };
    (state, steps)
}

/// A verification or merge note can arrive long after the run. A saved finish before the newest request belongs to an older run.
fn ended_at(pane: &RunSession, now: DateTimeOffset) -> Option<DateTimeOffset> {
    let logs = pane.logs();
    let request = logs.iter().rposition(|entry| entry.kind() == "user");
    let start = request.and_then(|index| time::parse(logs[index].timestamp.as_deref()));
    let finished = pane.run_timing.filter(|timing| timing.is_valid()).and_then(|timing| timing.finished_at);
    let end = finished.filter(|at| start.is_none_or(|start| *at >= start)).or_else(|| {
        // Older records have only the answer, error or activity. For a silent stop the request itself is all we have.
        logs[request.map_or(0, |index| index + 1)..]
            .iter()
            .rev()
            .filter(|entry| matches!(entry.kind(), "assistant" | "output" | "error") || entry.activity.is_some())
            .find_map(|entry| time::parse(entry.timestamp.as_deref()).filter(|at| start.is_none_or(|start| *at >= start)))
            .or(start)
    })?;
    today(end, now).then_some(end)
}

/// The first sentence of what the pane's last run said, or its error: nothing from a request before it.
fn result(pane: &RunSession, failed: bool) -> Option<String> {
    if failed {
        let card = shell::make_card(pane, Default::default());
        if card.activity_is_error {
            return card.last_activity.as_deref().and_then(line);
        }
    }
    let said = pane
        .logs()
        .iter()
        .rev()
        .take_while(|entry| entry.kind() != "user")
        .find(|entry| entry.kind() == "assistant" && !entry.text().trim().is_empty())?;
    let sentence = crate::bot_report::first_sentence(said.text())?;
    // The row draws plain words.
    line(&sentence.replace("**", "").replace('`', ""))
}

/// Fills the frame's `now` and `failed_at` of each pane, and 작업 현황's steps and ended panes while it shows.
pub fn decorate(snapshot: &AppSnapshot, now: DateTimeOffset, locale: &Locale, model: &mut ShellModel) {
    let ShellModel { panes, dashboard, .. } = model;
    let mut dashboard = dashboard.as_mut();
    for info in panes.iter_mut().filter(|info| shell::is_counted(&info.kind)) {
        let Some(pane) = snapshot.session(&info.id) else { continue };
        if pane.status() == "running" {
            let (state, steps) = now_of(pane, now, locale);
            info.now = Some(state);
            if let Some(dashboard) = dashboard.as_deref_mut().filter(|_| !steps.is_empty()) {
                dashboard.steps.insert(info.id.clone(), steps);
            }
            continue;
        }
        if info.kind != "claude" || !matches!(info.tone, "done" | "err" | "stop") {
            continue;
        }
        let failed = info.tone == "err";
        if !failed && dashboard.is_none() {
            continue;
        }
        let Some(at) = ended_at(pane, now) else { continue };
        if failed {
            info.failed_at = Some(unix_ms(at));
        }
        if let Some(dashboard) = dashboard.as_deref_mut() {
            dashboard.ended.push(EndedPane {
                id: info.id.clone(),
                at: unix_ms(at),
                age: shell::age_label(locale, at, now),
                result: result(pane, failed),
            });
        }
    }
    if let Some(dashboard) = dashboard {
        dashboard.ended.sort_by_key(|pane| std::cmp::Reverse(pane.at));
    }
}

/// A pane as the last frame had it: its tone, and while it runs its words that follow the stream.
struct PaneWords {
    tone: &'static str,
    now: Option<PaneNow>,
    activity: Option<String>,
    activity_error: bool,
}

/// MC-612: what in the frame only follows the runs, as it was last sent: what each pane says or does now, and the order of 작업 현황's
/// rows, the pane that moved last first. They change with nearly every event of an answer, so all of them change together, once in a
/// second; a frame that goes out in between for something else has them as they were.
#[derive(Default)]
pub struct PassingWords {
    second: i64,
    panes: HashMap<String, PaneWords>,
    /// Each workspace's rows on 작업 현황, by its id.
    rows: HashMap<String, Vec<String>>,
    held_back: bool,
}

impl PassingWords {
    /// Whether newer words than those sent wait and their second has come.
    pub fn due(&self, second: i64) -> bool {
        self.held_back && self.second != second
    }

    /// Puts the words of this second's first frame back in `model`. A pane that started, waits or has a step says so at once.
    pub fn hold(&mut self, model: &mut ShellModel, second: i64) {
        let same_second = self.second == second;
        self.second = second;
        self.held_back = false;
        if same_second {
            let tone_kept = |id: &String, panes: &[shell::PaneInfo]| {
                let tone = panes.iter().find(|info| info.id == *id).map(|info| info.tone);
                tone.is_some() && tone == self.panes.get(id).map(|held| held.tone)
            };
            for workspace in model.dashboard.iter_mut().flat_map(|dashboard| &mut dashboard.workspaces) {
                let Some(rows) = self.rows.get(&workspace.id).filter(|rows| **rows != workspace.rows) else { continue };
                let same_panes = rows.len() == workspace.rows.len() && rows.iter().all(|id| workspace.rows.contains(id));
                if same_panes && rows.iter().all(|id| tone_kept(id, &model.panes)) {
                    workspace.rows.clone_from(rows);
                    self.held_back = true;
                }
            }
            for info in &mut model.panes {
                let (Some(now), Some(held)) = (&mut info.now, self.panes.get(&info.id)) else { continue };
                // Another run's words are not this one's.
                let Some(before) = held.now.as_ref().filter(|before| before.since == now.since) else { continue };
                if now.passing && before.passing && now.line != before.line {
                    now.line.clone_from(&before.line);
                    self.held_back = true;
                }
                if (&info.activity, info.activity_error) != (&held.activity, held.activity_error) {
                    info.activity.clone_from(&held.activity);
                    info.activity_error = held.activity_error;
                    self.held_back = true;
                }
            }
        }
        let words = |info: &shell::PaneInfo| PaneWords {
            tone: info.tone,
            now: info.now.clone(),
            activity: info.activity.clone(),
            activity_error: info.activity_error,
        };
        self.panes = model.panes.iter().map(|info| (info.id.clone(), words(info))).collect();
        let workspaces = model.dashboard.iter().flat_map(|dashboard| &dashboard.workspaces);
        self.rows = workspaces.map(|workspace| (workspace.id.clone(), workspace.rows.clone())).collect();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::TimeZone;
    use mighty_core::Wire;
    use mighty_core::shell::{PaneInfo, Runtime, ShellContext, shell_model};
    use serde_json::{Value, json};

    use super::*;

    /// Noon here on a day of 2026, `seconds` later: a pane that ended that morning did so today in every time zone.
    fn at(seconds: i64) -> DateTimeOffset {
        let noon = Local.with_ymd_and_hms(2026, 11, 13, 12, 0, 0).unwrap().with_timezone(&chrono::Utc);
        DateTimeOffset::from_utc_ticks(time::ticks_of(noon) + seconds * 10_000_000)
    }

    fn stamp(seconds: i64) -> String {
        at(seconds).to_chrono().to_rfc3339()
    }

    fn pane(id: &str, status: &str, more: Value) -> RunSession {
        let mut fields = json!({ "id": id, "workspaceId": "w1", "title": id, "kind": "claude", "provider": "claude", "status": status });
        fields.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        RunSession::read(&fields).unwrap()
    }

    /// A request of `steps` steps, the one at `current` in progress.
    fn run(id: &str, steps: usize, current: usize) -> Value {
        let state = |n: usize| {
            if n < current {
                "completed"
            } else if n == current {
                "in_progress"
            } else {
                "pending"
            }
        };
        json!({
            "id": id, "input": "배포해 줘", "status": if current < steps { "running" } else { "completed" }, "provider": "claude",
            "sourceRunId": id, "rootEntries": [], "resultEntries": [], "agents": [],
            "steps": (0..steps).map(|n| json!({ "key": format!("text:{n}"), "content": format!("단계 {}", n + 1), "status": state(n) })).collect::<Vec<_>>(),
        })
    }

    fn entry(kind: &str, text: &str, seconds: i64) -> Value {
        json!({ "id": format!("{kind}{seconds}"), "kind": kind, "text": text, "timestamp": stamp(seconds) })
    }

    fn frame(panes: Vec<RunSession>, shows_dashboard: bool) -> ShellModel {
        let snapshot = AppSnapshot { sessions: Some(panes.into_iter().map(Arc::new).collect()), ..AppSnapshot::default() };
        let locale = Locale::new("ko");
        let context = ShellContext {
            locale,
            version: "0",
            now: at(0).to_chrono().with_timezone(&chrono::Utc),
            error: None,
            resource: None,
            resource_action: None,
            dialog_open: false,
            shows_dashboard,
            attention: &HashMap::new(),
            git: None,
            dashboard_git: &HashMap::new(),
            children: &[],
            runtime: Runtime::Known,
            setup_badge: false,
            setup_needed: false,
            remote: &HashMap::new(),
            usage: None,
            companion: None,
            app_update: None,
        };
        let mut model = shell_model(&snapshot, &context, &mut HashMap::new());
        decorate(&snapshot, at(0), &locale, &mut model);
        model
    }

    fn info<'a>(model: &'a ShellModel, id: &str) -> &'a PaneInfo {
        model.panes.iter().find(|pane| pane.id == id).unwrap()
    }

    #[test]
    fn a_running_pane_says_its_step_of_how_many_and_how_long() {
        let timing = json!({ "startedAt": stamp(-125), "lastObservedAt": stamp(-1), "isApproximate": false });
        let working = || {
            // The step of an earlier request is not the one it works on.
            pane("p", "running", json!({ "runTiming": timing, "graphRuns": [run("old", 2, 2), run("new", 5, 2)] }))
        };
        let model = frame(vec![working()], false);
        let now = info(&model, "p").now.as_ref().unwrap();
        assert_eq!((now.line.as_deref(), now.done, now.total), (Some("단계 3"), 2, 5));
        assert_eq!((now.clock.as_deref(), now.since), (Some("02:05"), Some(unix_ms(at(-125)))));
        assert!(model.dashboard.is_none(), "the step list goes out only with 작업 현황");

        let model = frame(vec![working()], true);
        let steps = &model.dashboard.as_ref().unwrap().steps["p"];
        assert_eq!(steps.iter().map(|step| step.tone).collect::<Vec<_>>(), ["done", "done", "run", "idle", "idle"]);
        assert_eq!(steps[2].text, "3. 단계 3", "numbered, as the progress panel lists them");
        assert!(model.dashboard.unwrap().ended.is_empty());
    }

    #[test]
    fn a_pane_without_steps_says_what_it_did_last_and_one_whose_turn_ended_what_it_waits_on() {
        let quiet =
            pane("quiet", "running", json!({ "logs": [entry("user", "고쳐 줘", -20), entry("assistant", "파일을   읽고 있습니다", -10)] }));
        let waiting = pane(
            "waiting",
            "running",
            json!({
                "graphRuns": [run("r", 3, 1)],
                "backgroundWork": { "turnEnded": true, "tasks": [{ "id": "t", "kind": "shell", "status": "running" }] },
            }),
        );
        let model = frame(vec![quiet, waiting], true);
        let now = info(&model, "quiet").now.as_ref().unwrap();
        assert_eq!((now.done, now.total, now.clock.as_ref()), (0, 0, None));
        assert!(now.line.as_deref().unwrap().contains("파일을 읽고 있습니다"), "one line: {:?}", now.line);
        assert!(!model.dashboard.as_ref().unwrap().steps.contains_key("quiet"));
        let now = info(&model, "waiting").now.as_ref().unwrap();
        assert!(now.line.as_deref().unwrap().ends_with("명령 1개"), "{:?}", now.line);
    }

    #[test]
    fn the_panes_that_ended_today_say_their_result_the_newest_first() {
        let ended = |id: &str, status: &str, said: &str, seconds: i64| {
            pane(id, status, json!({ "logs": [entry("user", "해 줘", seconds - 60), entry("assistant", said, seconds)] }))
        };
        let panes = vec![
            ended("earlier", "completed", "**창 배치**를 고쳤고 `npm test`도 통과했습니다. 자세한 내용은 아래와 같습니다.", -3600),
            ended("latest", "stopped", "중간까지 했습니다", -120),
            ended("yesterday", "completed", "어제 끝났습니다", -86_400),
            pane("never", "idle", json!({})),
            // The answer before the newest request is not this run's.
            pane("silent", "completed", json!({ "logs": [entry("assistant", "앞 요청의 답", -900), entry("user", "다시", -600)] })),
            pane("shell", "completed", json!({ "kind": "shell", "logs": [entry("system", "exit", -60)] })),
        ];
        let model = frame(panes.clone(), true);
        let ended = &model.dashboard.as_ref().unwrap().ended;
        assert_eq!(ended.iter().map(|pane| pane.id.as_str()).collect::<Vec<_>>(), ["latest", "silent", "earlier"]);
        assert_eq!(ended[2].result.as_deref(), Some("창 배치를 고쳤고 npm test도 통과했습니다."));
        assert_eq!((ended[1].result.as_ref(), ended[0].age.as_str()), (None, "2분 전"));
        assert!(model.panes.iter().all(|pane| pane.now.is_none() && pane.failed_at.is_none()));
        assert!(frame(panes, false).dashboard.is_none());
    }

    fn finished(seconds: i64) -> Value {
        json!({ "startedAt": stamp(seconds - 30), "lastObservedAt": stamp(seconds), "finishedAt": stamp(seconds), "isApproximate": false })
    }

    #[test]
    fn the_finish_decides_the_day_even_after_verification() {
        let midnight = -12 * 3600;
        let note = Locale::new("ko").get_with("verify.note.passed", &[("count", "1"), ("rounds", "1")]);
        for status in ["completed", "error", "stopped"] {
            let work = |id: &str, end| {
                pane(
                    id,
                    status,
                    json!({
                        "runTiming": finished(end),
                        "logs": [entry("user", "run", midnight - 30), entry("assistant", "done", midnight - 2), entry("system", &note, -10)]
                    }),
                )
            };
            let model = frame(vec![work("before", midnight - 1), work("after", midnight)], true);
            assert_eq!(info(&model, "before").failed_at, None);
            assert_eq!(info(&model, "after").failed_at, (status == "error").then_some(unix_ms(at(midnight))));
            let ended = model.dashboard.unwrap().ended;
            assert_eq!(ended.len(), 1);
            assert_eq!((ended[0].id.as_str(), ended[0].at), ("after", unix_ms(at(midnight))));
        }
    }

    #[test]
    fn older_runs_ignore_followups_and_never_reuse_a_previous_requests_finish() {
        let merge = entry("system", "Merged into main", -1);
        let old = finished(-86_400);
        let panes = vec![
            pane("yesterday", "completed", json!({"logs": [entry("assistant", "done", -86_400), merge]})),
            pane(
                "stopped",
                "stopped",
                json!({"runTiming": old, "logs": [
                    entry("assistant", "old", -86_400), entry("user", "again", -300), merge
                ]}),
            ),
            pane("failed", "error", json!({"logs": [entry("user", "try", -100), entry("error", "failed", -90), merge]})),
            pane(
                "retry",
                "error",
                json!({"runTiming": finished(-90), "logs": [
                    entry("error", "failed", -90), entry("user", "retry", -60), entry("error", "failed", -50), merge
                ]}),
            ),
        ];
        let model = frame(panes, true);
        assert_eq!(info(&model, "failed").failed_at, Some(unix_ms(at(-90))));
        assert_eq!(info(&model, "retry").failed_at, Some(unix_ms(at(-50))));
        let ended = model.dashboard.unwrap().ended;
        assert_eq!(ended.len(), 3);
        assert_eq!((ended[2].id.as_str(), ended[2].at, &ended[2].result), ("stopped", unix_ms(at(-300)), &None));
    }

    #[test]
    fn a_failure_of_today_is_marked_on_its_pane_also_without_work_status() {
        let failed = |id: &str, seconds: i64| {
            pane(id, "error", json!({ "logs": [entry("user", "해 줘", seconds - 5), entry("error", "API 오류 529", seconds)] }))
        };
        // A terminal's command that failed asks for nothing: the pane stays among those at rest, as their words say (MC-608).
        let terminal = pane("terminal", "error", json!({ "kind": "shell", "logs": [entry("system", "exit 1", -60)] }));
        let model = frame(vec![failed("today", -300), failed("yesterday", -86_400), terminal], false);
        assert_eq!((info(&model, "terminal").tone, info(&model, "terminal").failed_at), ("err", None));
        assert_eq!(info(&model, "today").failed_at, Some(unix_ms(at(-300))));
        assert_eq!(info(&model, "yesterday").failed_at, None);
        let model = frame(vec![failed("today", -300)], true);
        assert!(model.dashboard.unwrap().ended[0].result.as_deref().unwrap().contains("API 오류 529"));
    }
}
