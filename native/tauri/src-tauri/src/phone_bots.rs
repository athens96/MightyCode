//! MC-107: the phone's 봇 tab over the m1 protocol (mighty-remote's router: `GET /m1/bots`, the bot actions, `/m1/state`'s
//! `botsRevision`), built from what the desktop's own 봇 tab and 알림 함 read — the sidebar's bots (`mighty_core::shell::sidebar_bots`
//! with their jobs, next run and last report), the bot reports (bot_report.rs) and the approvals waiting (automation/policy.rs) — and
//! acting through the same calls (`botSleep`'s `set_asleep`, 지금 실행's `run_now`, `botReportRead`, `botReportRerun`,
//! `automationApprovalDecide`).
//!
//! - A phone held to some workspaces (휴대폰에서 볼 워크스페이스) sees only their bots, those bots' reports and their triggers'
//!   approvals; an action on anything else is 404, as a pane it does not see is.
//! - A bot's state is the 봇 tab's (`botTab.ts` `botState`): waiting for the person first (the pane's mark, a waiting permission, a
//!   waiting status), then working, asleep, else idle; `detail` is the words the desktop's line says for the first two.
//! - Report items carry their words and http(s) links only, as the report box shows them; no record, run or path travels.
//! - What starts work (지금 실행, 다시 실행, 실행 on an approval) is refused to a phone paired before device ids (the app update's
//!   rule); an approval is decided only from inside the app (its push has no buttons), so never from a locked phone's shade.

pub(crate) mod web;

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use mighty_core::model::{AppSnapshot, PaneBot};
use mighty_core::shell::{Attention, SidebarBot, pane_info, sidebar_bots};
use mighty_core::time::DateTimeOffset;
use mighty_remote::phone::desk::{MobileBotRequest, MobileError};
use serde_json::{Map, Value, json};

use crate::automation::policy::Approval;
use crate::bot_report::Report;
use crate::host::Host;

/// The `/m1/info` capability of the bot routes.
pub const CAPABILITY: &str = "bots";
/// The session id of an approval's push and of a report's push without a pane: the phone opens its 봇 tab on them.
pub const APPROVAL_PUSH: &str = "bot-approval";
pub const REPORT_PUSH: &str = "bot-report";
/// The most reports a phone is sent (the newest).
pub const MAX_REPORTS: usize = 50;

/// What a bot's pane says now, for its state and line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaneFacts {
    /// The pane's tone (`run`, `wait`, `done`, `err`, `stop`, `idle`).
    pub tone: String,
    pub title: String,
    /// The waiting words (`질문 1`) and what it is on while it runs.
    pub wait: Option<String>,
    pub activity: Option<String>,
    /// The desktop's mark on the pane (MC-26): its words.
    pub attention: Option<String>,
    /// A tool permission, question or plan waits on it.
    pub asks: bool,
}

/// One bot as the phone is told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneBot {
    pub bot: SidebarBot,
    pub facts: Option<PaneFacts>,
    /// Its schedules' and triggers' names (지금 실행 picks one when there are several).
    pub jobs: Vec<String>,
    /// MC-183: its notices are turned off.
    pub muted: bool,
    /// MC-183: its bot home as the phone shows it (the last runs and the 7 and 30 days' figures); None in a digest.
    pub home: Option<Value>,
}

/// Where a bot stands (`botTab.ts` `botState`): waiting for the person first, then working, asleep, else idle.
pub fn state_of(asleep: bool, facts: Option<&PaneFacts>) -> &'static str {
    match facts {
        Some(f) if f.attention.is_some() || f.asks || f.tone == "wait" => "needsYou",
        Some(f) if f.tone == "run" => "working",
        _ if asleep => "asleep",
        _ => "idle",
    }
}

/// The desktop line's own words for a bot waiting or working (`statusLine`): its mark's or waiting words, what it is on.
fn detail_of(state: &str, facts: Option<&PaneFacts>) -> Option<String> {
    let facts = facts?;
    let words = match state {
        "needsYou" => facts.attention.clone().filter(|t| !t.trim().is_empty()).or_else(|| facts.wait.clone()),
        "working" => facts.activity.clone(),
        _ => None,
    };
    words.filter(|w| !w.trim().is_empty())
}

/// A link a phone may open: http(s) only.
fn link(url: Option<&str>) -> Option<&str> {
    url.filter(|u| u.starts_with("https://") || u.starts_with("http://"))
}

fn put(map: &mut Map<String, Value>, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        map.insert(key.into(), value.into());
    }
}

/// One bot's row: handle, kind and workspace, state and its words, the pane's title, sleep, jobs, next run and last report.
pub fn bot_value(row: &PhoneBot) -> Value {
    let bot = &row.bot;
    let state = state_of(bot.asleep, row.facts.as_ref());
    let mut map = Map::new();
    map.insert("id".into(), json!(bot.id));
    map.insert("handle".into(), json!(bot.handle));
    map.insert("kind".into(), json!(if bot.workspace_id.is_some() { "workspace" } else { "independent" }));
    put(&mut map, "workspace", bot.workspace.clone());
    put(&mut map, "workspaceId", bot.workspace_id.clone());
    map.insert("state".into(), json!(state));
    put(&mut map, "detail", detail_of(state, row.facts.as_ref()));
    put(&mut map, "title", row.facts.as_ref().map(|f| f.title.clone()));
    map.insert("asleep".into(), json!(bot.asleep));
    map.insert("jobs".into(), json!(row.jobs.len()));
    map.insert("jobNames".into(), json!(row.jobs));
    put(&mut map, "nextRun", bot.next_run.clone());
    put(&mut map, "nextJob", bot.next_job.clone());
    map.insert("muted".into(), json!(row.muted));
    put(&mut map, "home", row.home.clone());
    if let Some(report) = &bot.report {
        map.insert(
            "report".into(),
            json!({ "id": report.id, "status": report.status, "summary": report.summary, "at": report.at, "unread": report.unread }),
        );
    }
    Value::Object(map)
}

/// One report as the phone's 봇 알림 lists it: no record, run or path, only http(s) links.
pub fn report_value(report: &Report) -> Value {
    let items: Vec<Value> = report
        .items
        .iter()
        .map(|item| {
            let mut map = Map::new();
            map.insert("text".into(), json!(item.text));
            put(&mut map, "url", link(item.url.as_deref()));
            // MC-443: a file or another place only the computer opens: the phone says so (and where) instead of offering
            // something else under its name. Its path stays home.
            put(&mut map, "onComputer", (item.url.is_some() && link(item.url.as_deref()).is_none()).then_some(true));
            Value::Object(map)
        })
        .collect();
    let mut map = Map::new();
    map.insert("id".into(), json!(report.id));
    map.insert("handle".into(), json!(report.handle));
    put(&mut map, "pane", report.pane.clone());
    map.insert("status".into(), json!(report.status));
    map.insert("summary".into(), json!(report.summary));
    map.insert("items".into(), Value::Array(items));
    map.insert("at".into(), json!(report.at));
    put(&mut map, "job", report.job.clone());
    put(&mut map, "reason", report.reason.clone());
    put(&mut map, "eventUrl", link(report.event_url.as_deref()));
    put(&mut map, "costUsd", report.cost_usd);
    put(&mut map, "seconds", report.seconds);
    map.insert("read".into(), json!(report.read));
    map.insert("unread".into(), json!(!report.read && report.status != "ok"));
    map.insert("repeat".into(), json!(report.repeat));
    put(&mut map, "rerun", report.record.as_ref().map(|_| true));
    Value::Object(map)
}

/// One approval waiting: the event (its type, subject, title and link), the rule and its workspace, what will run, when.
pub fn approval_value(approval: &Approval) -> Value {
    let mut map = Map::new();
    map.insert("id".into(), json!(approval.id));
    map.insert("rule".into(), json!(approval.name));
    put(&mut map, "workspace", Some(approval.workspace.clone()).filter(|w| !w.is_empty()));
    map.insert("type".into(), json!(approval.event.kind));
    map.insert("subject".into(), json!(approval.event.subject));
    put(&mut map, "title", Some(approval.event.title.clone()).filter(|t| !t.is_empty()));
    put(&mut map, "url", link(approval.event.url.as_deref()));
    map.insert("what".into(), json!(approval.what));
    put(&mut map, "preview", approval.preview.clone());
    map.insert("at".into(), json!(approval.at));
    Value::Object(map)
}

/// `GET /m1/bots`: the bots (the sidebar's order: the independent ones, then each workspace's), the newest reports and the approvals
/// waiting (the oldest first), and how many reports wait unread.
pub fn payload(bots: &[PhoneBot], reports: &[Report], approvals: &[Approval], paused: bool) -> Value {
    json!({
        // MC-183: 모두 멈춤 is on: nothing starts on its own.
        "paused": paused,
        "bots": bots.iter().map(bot_value).collect::<Vec<_>>(),
        "reports": reports.iter().map(report_value).collect::<Vec<_>>(),
        "approvals": approvals.iter().map(approval_value).collect::<Vec<_>>(),
        "unread": reports.iter().filter(|r| !r.read && r.status != "ok").count(),
    })
}

/// What the payload is read from, as a short key (no next run: it moves only with a fire, which moves the pane, or a job's change).
pub fn digest(bots: &[PhoneBot], reports: &str, approvals: &[String], paused: bool) -> String {
    let mut hash = DefaultHasher::new();
    paused.hash(&mut hash);
    for row in bots {
        let state = state_of(row.bot.asleep, row.facts.as_ref());
        (&row.bot.id, &row.bot.handle, &row.bot.workspace, row.bot.asleep, state, row.muted).hash(&mut hash);
        (detail_of(state, row.facts.as_ref()), row.facts.as_ref().map(|f| &f.title), &row.jobs).hash(&mut hash);
    }
    reports.hash(&mut hash);
    approvals.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

// ── the actions ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// What a phone asked of the bots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotAction {
    SetJob {
        handle: String,
        key: String,
        on: bool,
    },
    /// 지금 실행: one of the bot's jobs (by name; the only one when None).
    Run {
        handle: String,
        job: Option<String>,
    },
    /// 재우기 (`true`) / 깨우기.
    Sleep {
        handle: String,
        asleep: bool,
    },
    ReportRead(String),
    ReportRerun(String),
    /// MC-441: what a report's 다시 실행 would start, asked before it (nothing runs).
    ReportRerunPreview(String),
    /// MC-183: 알림 끄기 (`true`) / 켜기 for one bot.
    Mute {
        handle: String,
        on: bool,
    },
    /// MC-183: 모두 멈춤 (`stop`: and the runs going on now), the phone's emergency stop; and its release.
    PauseAll {
        stop: bool,
    },
    ResumeAll,
    /// 실행 (`true`) / 건너뛰기 on an approval.
    Decide {
        id: String,
        run: bool,
    },
    /// MC-492: 이대로 시작 on the one-time request card in the bot's chat (its draft `id`), the proposed end confirmed as it is when
    /// `confirm_until`; every other open question is answered in the chat.
    OnceStart {
        handle: String,
        id: String,
        confirm_until: bool,
    },
    /// MC-492: 취소 on that card: nothing is registered.
    OnceDismiss {
        handle: String,
        id: String,
    },
    /// MC-492: 이 부탁만 취소 on one of the bot's waiting requests (its trigger `key`).
    OnceCancel {
        handle: String,
        key: String,
    },
}

impl BotAction {
    /// Whether it starts work (refused to a phone paired before device ids, as the app update is).
    fn starts_work(&self) -> bool {
        matches!(
            self,
            BotAction::SetJob { .. }
                | BotAction::Run { .. }
                | BotAction::ReportRerun(_)
                | BotAction::ResumeAll
                | BotAction::Decide { run: true, .. }
                | BotAction::OnceStart { .. }
        )
    }
}

fn refusal(status: u16, message: impl Into<String>) -> MobileError {
    MobileError::request(status, message, None)
}

fn unknown() -> MobileError {
    refusal(404, "Mobile route not found.")
}

/// MC-441: the capability saying `bot-reports/{id}/rerun-preview` answers what a 다시 실행 would start.
pub const RERUN_PREVIEW: &str = "rerunPreview";

/// The id of every bot at once in a route (`bots/_all/pause`): no handle starts with an underscore.
pub const ALL: &str = "_all";

/// The route and body read: `bots/{handle}/run|sleep|wake|mute|unmute`, `bots/_all/pause|resume` (`pause` may take `stop`), `bot-reports/{id}/read|rerun`, `bot-approvals/{id}/approve|skip`; only
/// `run` takes a body member (`job`, a name), every other member is refused. MC-492: `bots/{handle}/once-start|once-dismiss` name
/// the draft (`id`; `once-start` may take `confirmUntil`) and `bots/{handle}/once-cancel` the request's trigger (`key`).
pub fn parse(route: &[String], body: &Map<String, Value>) -> Result<BotAction, MobileError> {
    if body.get("version").is_some_and(|v| !v.is_string()) {
        return Err(refusal(400, "Invalid request body."));
    }
    let [scope, id, verb] = route else { return Err(unknown()) };
    let id = id.trim();
    if id.is_empty() {
        return Err(unknown());
    }
    let job = match body.get("job") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) if !name.trim().is_empty() => Some(name.trim().to_string()),
        Some(_) => return Err(refusal(400, "Invalid request body.")),
    };
    let takes_job = scope == "bots" && matches!(verb.as_str(), "run" | "enable" | "disable");
    let takes_stop = scope == "bots" && id == ALL && verb == "pause";
    // MC-441: a report's 다시 실행 carries the version its preview showed ([`shown_version`]).
    let takes_version = scope == "bot-reports" && verb == "rerun";
    // MC-492: a one-time request's card names its draft (`id`, and on 이대로 시작 the end confirmed) or its trigger (`key`).
    let once = scope == "bots" && id != ALL && matches!(verb.as_str(), "once-start" | "once-dismiss" | "once-cancel");
    let takes_once = |k: &str| {
        once && match verb.as_str() {
            "once-start" => k == "id" || k == "confirmUntil",
            "once-dismiss" => k == "id",
            _ => k == "key",
        }
    };
    if body
        .keys()
        .any(|k| !((takes_job && k == "job") || (takes_stop && k == "stop") || (takes_version && k == "version") || takes_once(k)))
    {
        return Err(refusal(400, "Invalid request body."));
    }
    let named = |member: &str| match body.get(member) {
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(value.trim().to_string()),
        _ => Err(refusal(400, "Invalid request body.")),
    };
    let confirm_until = match body.get("confirmUntil") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(confirm)) => *confirm,
        Some(_) => return Err(refusal(400, "Invalid request body.")),
    };
    let stop = match body.get("stop") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(stop)) => *stop,
        Some(_) => return Err(refusal(400, "Invalid request body.")),
    };
    let id = id.to_string();
    if scope == "bots" && id == ALL {
        return match verb.as_str() {
            "pause" => Ok(BotAction::PauseAll { stop }),
            "resume" => Ok(BotAction::ResumeAll),
            _ => Err(unknown()),
        };
    }
    Ok(match (scope.as_str(), verb.as_str()) {
        ("bots", "enable" | "disable") => {
            BotAction::SetJob { handle: id, key: job.ok_or_else(|| refusal(400, "Missing job key."))?, on: verb == "enable" }
        }
        ("bots", "run") => BotAction::Run { handle: id, job },
        ("bots", "sleep") => BotAction::Sleep { handle: id, asleep: true },
        ("bots", "wake") => BotAction::Sleep { handle: id, asleep: false },
        ("bots", "mute") => BotAction::Mute { handle: id, on: true },
        ("bots", "unmute") => BotAction::Mute { handle: id, on: false },
        ("bots", "once-start") => BotAction::OnceStart { id: named("id")?, handle: id, confirm_until },
        ("bots", "once-dismiss") => BotAction::OnceDismiss { id: named("id")?, handle: id },
        ("bots", "once-cancel") => BotAction::OnceCancel { key: named("key")?, handle: id },
        ("bot-reports", "read") => BotAction::ReportRead(id),
        ("bot-reports", "rerun") => BotAction::ReportRerun(id),
        ("bot-reports", "rerun-preview") => BotAction::ReportRerunPreview(id),
        ("bot-approvals", "approve") => BotAction::Decide { id, run: true },
        ("bot-approvals", "skip") => BotAction::Decide { id, run: false },
        _ => return Err(unknown()),
    })
}

/// MC-441: the version of the job a report's 다시 실행 preview showed, sent back with the yes; None from a phone too old to send it.
pub fn shown_version(body: &Map<String, Value>) -> Option<&str> {
    body.get("version").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
}

/// What the phone sees, as an action is checked against it.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    /// Each bot's handle, pane and job names.
    pub bots: Vec<(String, String, Vec<String>)>,
    /// Each report's id and whether it can run again.
    pub reports: Vec<(String, bool)>,
    pub approvals: Vec<String>,
}

/// What an allowed action works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The bot's pane and, for 지금 실행, the job's name.
    Bot {
        pane: String,
        job: Option<String>,
    },
    Report(String),
    Approval(String),
    /// Every bot (모두 멈춤 and its release).
    All,
}

/// The checks every bot action passes before it runs, by the desktop's rules: a device paired before device ids may not start work
/// (403 `legacyClient`); a bot, report or approval the phone does not see is 404; 지금 실행 needs a job of the bot's (one named, or its
/// only one: none or several without a name is 409); a report with no run cannot run again (409).
pub fn check(action: &BotAction, seen: &Seen, device: &str, l: &mighty_core::locale::Locale) -> Result<Target, MobileError> {
    if action.starts_work() && device == mighty_platform::pairing::identity_file::LEGACY {
        return Err(MobileError::request(403, l.get("phone.screenShare.refusal.legacyClient"), Some("legacyClient")));
    }
    let bot = |handle: &str| {
        seen.bots
            .iter()
            .find(|(h, _, _)| PaneBot::key(h) == PaneBot::key(handle))
            .ok_or_else(|| refusal(404, l.get_with("remote.error.botNotFound", &[("handle", handle)])))
    };
    match action {
        BotAction::Run { handle, job } => {
            let (shown, pane, jobs) = bot(handle)?;
            let chosen = match job {
                Some(name) => jobs.iter().find(|j| *j == name),
                None if jobs.len() == 1 => jobs.first(),
                None if jobs.is_empty() => None,
                None => {
                    return Err(refusal(409, l.get_with("remote.error.botWhichJob", &[("handle", shown), ("jobs", &jobs.join(", "))])));
                }
            };
            let chosen = chosen.ok_or_else(|| refusal(409, l.get_with("remote.error.botNoJob", &[("handle", shown)])))?;
            Ok(Target::Bot { pane: pane.clone(), job: Some(chosen.clone()) })
        }
        BotAction::PauseAll { .. } | BotAction::ResumeAll => Ok(Target::All),
        BotAction::SetJob { handle, .. }
        | BotAction::Mute { handle, .. }
        | BotAction::Sleep { handle, .. }
        | BotAction::OnceStart { handle, .. }
        | BotAction::OnceDismiss { handle, .. }
        | BotAction::OnceCancel { handle, .. } => bot(handle).map(|(_, pane, _)| Target::Bot { pane: pane.clone(), job: None }),
        BotAction::ReportRead(id) | BotAction::ReportRerun(id) | BotAction::ReportRerunPreview(id) => {
            let (_, reruns) =
                seen.reports.iter().find(|(r, _)| r == id).ok_or_else(|| refusal(404, l.get("remote.error.reportNotFound")))?;
            if matches!(action, BotAction::ReportRerun(_) | BotAction::ReportRerunPreview(_)) && !reruns {
                return Err(refusal(409, l.get("automation.retry.gone")));
            }
            Ok(Target::Report(id.clone()))
        }
        BotAction::Decide { id, .. } => seen
            .approvals
            .iter()
            .find(|a| *a == id)
            .map(|a| Target::Approval(a.clone()))
            .ok_or_else(|| refusal(404, l.get("automation.policy.approvalGone"))),
    }
}

// ── the desk's side (reads the app) ────────────────────────────────────────────────────────────────────────────────────

/// Whether a workspace is one the phone sees.
fn sees(allowed: Option<&[String]>, workspace: &str) -> bool {
    allowed.is_none_or(|ids| ids.iter().any(|id| id == workspace))
}

/// What a bot's pane says now.
pub(crate) fn facts(host: &Host, snapshot: &AppSnapshot, pane: &str, now: DateTimeOffset) -> Option<PaneFacts> {
    let session = snapshot.session(pane)?;
    let info = pane_info(&host.locale, session, Attention::default(), now);
    let asks = host.runs().is_some_and(|r| r.service.pending_permissions(pane).iter().any(|p| p.state == "pending"))
        || host.runs().is_some_and(|r| r.service.antigravity_card(pane).is_some());
    Some(PaneFacts {
        tone: info.tone.to_string(),
        title: info.title,
        wait: info.wait,
        activity: info.activity,
        attention: crate::attention::phone(pane).map(|(_, text, _)| text),
        asks,
    })
}

/// The sidebar's bots whose pane is in a workspace the phone sees.
fn seen_bots(snapshot: &AppSnapshot, allowed: Option<&[String]>) -> Vec<SidebarBot> {
    sidebar_bots(snapshot)
        .into_iter()
        .filter(|bot| snapshot.session(&bot.id).is_some_and(|pane| sees(allowed, pane.workspace_id())))
        .collect()
}

/// MC-487: the bots the phone sees, each with the `state` `GET /m1/bots` gives it, without the jobs, reports and homes: what a push's
/// widget summary counts, as the phone counts the bots it is sent.
pub(crate) fn states(host: &Host, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> Vec<(SidebarBot, &'static str)> {
    let now = DateTimeOffset::now();
    seen_bots(snapshot, allowed)
        .into_iter()
        .map(|bot| {
            let state = state_of(bot.asleep, facts(host, snapshot, &bot.id, now).as_ref());
            (bot, state)
        })
        .collect()
}

/// The bots the phone sees, with their pane's facts and job names; `next` fills their next run (left out of the digest).
fn bots(host: &Host, snapshot: &AppSnapshot, allowed: Option<&[String]>, next: bool) -> Vec<PhoneBot> {
    let now = DateTimeOffset::now();
    let jobs: Vec<_> = crate::automation::jobs().into_iter().filter(|job| sees(allowed, &job.workspace)).collect();
    let mut rows = seen_bots(snapshot, allowed);
    crate::bot_report::last_reports(host, &mut rows);
    rows.into_iter()
        .map(|mut bot| {
            let key = PaneBot::key(&bot.handle);
            let names: Vec<String> =
                jobs.iter().filter(|j| j.action().bot().is_some_and(|b| PaneBot::key(&b) == key)).map(|j| j.name().to_string()).collect();
            bot.jobs = names.len();
            if next {
                let next = crate::automation::next_fire_job_of_bot(&bot.handle);
                bot.next_run = next.as_ref().map(|(at, _)| at.to_rfc3339());
                bot.next_job = next.map(|(_, name)| name);
            }
            let facts = facts(host, snapshot, &bot.id, now);
            let muted = crate::automation::is_muted(&bot.id);
            let home = next.then(|| {
                let mut home = home_of(host, &bot.handle, &jobs);
                // MC-492: its one-time requests and the draft its chat shows, as the desktop's bot home and chat do.
                let mut once = crate::bot_once::phone_view(host, &bot.handle, &bot.id);
                home["once"] = once["waiting"].take();
                home["onceDraft"] = once["draft"].take();
                home
            });
            PhoneBot { bot, facts, jobs: names, muted, home }
        })
        .collect()
}

/// MC-442: the desktop bot home's phase of a run row (botHomeRules.ts `runPhase`), so the phone names it in the same words
/// (`botHome.phase.*`); None for a state it does not know.
fn run_phase(row: &Value) -> Option<&'static str> {
    let pane = row.get("pane").and_then(Value::as_str).is_some_and(|p| !p.is_empty());
    let queued = row.get("queued").and_then(Value::as_bool) == Some(true);
    Some(match row.get("state").and_then(Value::as_str)? {
        "running" if queued => "waitingTurn",
        "running" if pane => "running",
        "running" => "accepted",
        "blocked" => "needsYou",
        "done" => "done",
        "skipped" if row.get("chosen").and_then(Value::as_bool) == Some(true) => "skipped",
        "skipped" => "startFailed",
        "failed" if pane => "failed",
        "failed" => "startFailed",
        "stopped" => "stopped",
        _ => return None,
    })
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
fn fits(template: &str, text: &str) -> bool {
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

/// MC-492: whether a run row is a start the daily budget held (its phase 시작하지 못함, its words the budget's).
fn held_by_budget(row: &Value) -> bool {
    let why = row.get("why").and_then(Value::as_str).unwrap_or_default();
    run_phase(row) == Some("startFailed") && BUDGET_WORDS.iter().any(|template| fits(template, why.trim()))
}

/// MC-183: a bot's home as the phone shows it: its last runs (newest first) and its figures over 7 and 30 days.
fn home_of(host: &Host, handle: &str, jobs: &[crate::automation::Job]) -> Value {
    let key = PaneBot::key(handle);
    let own: Vec<crate::automation::Job> =
        jobs.iter().filter(|j| j.action().bot().is_some_and(|b| PaneBot::key(&b) == key)).cloned().collect();
    let records = crate::automation::recent(None, mighty_core::automation::records::MAX_RECORDS);
    let l = host.locale;
    let mut rows = crate::bot_home::run_rows(&l, &own, &records);
    rows.truncate(5);
    // MC-442: a run still waiting its turn in its pane's queue says so, as on the desktop.
    crate::bot_home::mark_queued(&mut rows, &crate::automation::awaiting_start());
    let recent: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            let mut run = json!({ "name": row["name"], "state": row["state"], "word": row["word"], "phase": run_phase(&row), "at": row["at"], "times": row["times"], "why": row["why"], "costUsd": row["costUsd"] });
            // MC-492: a start the daily budget held: the phone offers its usage.
            if held_by_budget(&row) {
                run["budget"] = json!(true);
            }
            run
        })
        .collect();
    let next = crate::automation::next_fires();
    let upcoming: Vec<_> = own
        .iter()
        .map(|j| {
            let row = crate::bot_home::job_row(&l, j, next.get(&j.key).copied(), None, crate::automation::paused());
            json!({"key":j.key, "name":j.name(), "enabled":j.enabled(), "own":row["own"], "kind":row["kind"], "next":row["next"]})
        })
        .collect();
    json!({ "upcoming":upcoming, "recent": recent, "metrics": crate::bot_home::metrics(&own, &records, chrono::Utc::now()) })
}

/// The approvals of triggers in the workspaces the phone sees (one whose trigger is gone only when it sees every workspace).
fn approvals(host: &Arc<Host>, allowed: Option<&[String]>) -> Vec<Approval> {
    crate::automation::policy::approvals(host)
        .into_iter()
        .filter(|a| match crate::automation::job(&a.key) {
            Some(job) => sees(allowed, &job.workspace),
            None => allowed.is_none(),
        })
        .collect()
}

/// The handles of `bots`, by their key.
fn handles(bots: &[PhoneBot]) -> HashSet<String> {
    bots.iter().map(|b| PaneBot::key(&b.bot.handle)).collect()
}

/// The reports of the bots the phone sees (every report when it sees every workspace, a bot since gone included). MC-443: only those
/// are taken, then the newest activity first, then `max` — another workspace's reports never push the phone's own out.
fn reports(host: &Host, bots: &[PhoneBot], allowed: Option<&[String]>, max: usize) -> Vec<Report> {
    let shown = handles(bots);
    crate::bot_report::newest(host, max, |handle| allowed.is_none() || shown.contains(&PaneBot::key(handle)))
}

/// [`mighty_remote::phone::desk::PhoneDesk::bots`].
pub fn read(host: &Arc<Host>, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> Value {
    let bots = bots(host, snapshot, allowed, true);
    let reports = reports(host, &bots, allowed, MAX_REPORTS);
    let mut value = payload(&bots, &reports, &approvals(host, allowed), crate::automation::paused());
    value["briefing"] = crate::bot_report::briefing(host, |report| {
        allowed.is_none()
            || bots.iter().any(|b| report.pane.as_ref() == Some(&b.bot.id) && PaneBot::key(&report.handle) == PaneBot::key(&b.bot.handle))
    });
    value
}

/// [`mighty_remote::phone::desk::PhoneDesk::bots_digest`].
pub fn read_digest(host: &Arc<Host>, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> String {
    let bots = bots(host, snapshot, allowed, false);
    let approvals: Vec<String> = approvals(host, allowed).into_iter().map(|a| a.id).collect();
    // MC-492: a draft proposed, looked at or gone and a request that moved read the bots again.
    let once: String = bots.iter().map(|b| crate::bot_once::phone_view(host, &b.bot.handle, &b.bot.id).to_string()).collect();
    let once = format!("{:016x}", {
        let mut hash = DefaultHasher::new();
        once.hash(&mut hash);
        hash.finish()
    });
    digest(&bots, &format!("{}:{once}", crate::bot_report::digest(host)), &approvals, crate::automation::paused())
}

/// [`mighty_remote::phone::desk::PhoneDesk::bot_action`]: read, checked against what the phone sees, then done through the desktop's
/// own calls. Its answer: `ok`, and the desktop's words (`note`) when it has some.
pub async fn act(host: &Arc<Host>, snapshot: &AppSnapshot, request: MobileBotRequest) -> Result<Value, MobileError> {
    let l = host.locale;
    let allowed = request.allowed.as_deref();
    // MC-293: a connected computer's `ask_bot` (the remote mirror's `bots/ask`, behind its full-access check); no phone takes it.
    if let [scope, handle, verb] = request.route.as_slice()
        && scope == "bots"
        && verb == "ask"
    {
        if request.device != mighty_remote::remote::mirror::desktop_host::DEVICE {
            return Err(unknown());
        }
        let prompt = match (request.body.len(), request.body.get("prompt")) {
            (1, Some(Value::String(prompt))) if !prompt.trim().is_empty() => prompt.clone(),
            _ => return Err(refusal(400, "Invalid request body.")),
        };
        let shown = bots(host, snapshot, allowed, false);
        if !shown.iter().any(|b| PaneBot::key(&b.bot.handle) == PaneBot::key(handle)) {
            return Err(refusal(404, l.get_with("remote.error.botNotFound", &[("handle", handle)])));
        }
        host.log.line(&format!("remote mirror: asked @{}", PaneBot::handle_of(handle).unwrap_or_default()));
        return Ok(crate::bot::ask_from_remote(host, handle, &prompt).await);
    }
    let action = parse(&request.route, &request.body)?;
    let shown = bots(host, snapshot, allowed, false);
    let seen = Seen {
        bots: shown.iter().map(|b| (b.bot.handle.clone(), b.bot.id.clone(), b.jobs.clone())).collect(),
        reports: reports(host, &shown, allowed, usize::MAX).into_iter().map(|r| (r.id, r.record.is_some())).collect(),
        approvals: approvals(host, allowed).into_iter().map(|a| a.id).collect(),
    };
    let target = check(&action, &seen, &request.device, &l)?;
    // MC-441: the phone's 다시 실행 asks first what it would start, as the desktop's does; it answers the preview, runs nothing.
    if let (BotAction::ReportRerunPreview(_), Target::Report(id)) = (&action, &target) {
        return Ok(json!({ "ok": true, "preview": crate::bot_home::report_rerun_preview(host, id) }));
    }
    let busy = |words: String| refusal(409, words);
    let note = match (&action, target) {
        (BotAction::SetJob { handle, key, on }, Target::Bot { .. }) => {
            let job = crate::automation::job(key)
                .filter(|j| {
                    j.origin == crate::automation::Origin::App
                        && sees(allowed, &j.workspace)
                        && j.action().bot().is_some_and(|b| PaneBot::key(&b) == PaneBot::key(handle))
                })
                .ok_or_else(|| refusal(404, l.get("automation.retry.gone")))?;
            if job.enabled() != *on {
                crate::automation::set_enabled(
                    host,
                    &job.workspace,
                    matches!(job.item, crate::automation::Item::Trigger(_)),
                    job.name(),
                    *on,
                );
            }
            None
        }
        (BotAction::Run { handle, .. }, Target::Bot { job: Some(name), .. }) => {
            // By its name alone only when one job of the bot has it: a schedule and a trigger of the same name are two jobs.
            let named: Vec<_> = crate::automation::jobs_of_bot(handle).into_iter().filter(|j| j.name() == name).collect();
            let key = match named.as_slice() {
                [job] => job.key.clone(),
                _ => return Err(busy(l.get("automation.retry.gone"))),
            };
            crate::automation::run_now(host, &key).await.map_err(busy)?;
            host.log.line(&format!("phone: @{handle} ran '{name}' now"));
            None
        }
        (BotAction::Sleep { asleep, .. }, Target::Bot { pane, .. }) => {
            crate::bot::set_asleep(host, &pane, *asleep).await;
            None
        }
        (BotAction::Mute { on, .. }, Target::Bot { pane, .. }) => {
            crate::automation::set_muted(host, &pane, *on);
            None
        }
        // MC-183: the emergency stop works for any paired phone, whatever workspaces it sees; its release only for one that sees all
        // (it lets every bot's jobs start again).
        (BotAction::PauseAll { stop }, Target::All) => {
            let stopped = crate::automation::set_paused(host, true, *stop).await;
            host.log.line(&format!("phone: everything paused ({stopped} runs stopped)"));
            None
        }
        (BotAction::ResumeAll, Target::All) => {
            if allowed.is_some() {
                return Err(refusal(403, l.get("phone.bots.resumeAllRefused")));
            }
            crate::automation::set_paused(host, false, false).await;
            host.log.line("phone: everything resumed");
            None
        }
        (BotAction::ReportRead(_), Target::Report(id)) => {
            crate::bot_report::mark_read(host, Some(&id));
            None
        }
        (BotAction::ReportRerun(_), Target::Report(id)) => {
            crate::bot_report::rerun(host, &id, shown_version(&request.body)).await.map_err(busy)?;
            None
        }
        (BotAction::Decide { run, .. }, Target::Approval(id)) => {
            host.log.line(&format!("phone: approval {id} {}", if *run { "run" } else { "skipped" }));
            Some(crate::automation::policy::decide(host, &id, *run).map_err(busy)?)
        }
        // MC-492: the one-time request's card through the desktop's own calls (bot_once.rs), on the bot's own chat: the draft must be
        // that chat's and the request that bot's, as on the desktop.
        (BotAction::OnceStart { handle, id, confirm_until }, Target::Bot { pane, .. }) => {
            let answers = mighty_core::automation::once::Answers { confirm_until: *confirm_until, ..Default::default() };
            let note = crate::bot_once::start(host, &pane, id, &answers).await.map_err(busy)?;
            host.log.line(&format!("phone: @{handle} one-time request started"));
            Some(note)
        }
        (BotAction::OnceDismiss { id, .. }, Target::Bot { pane, .. }) => Some(crate::bot_once::dismiss(host, &pane, id)),
        (BotAction::OnceCancel { handle, key }, Target::Bot { pane, .. }) => {
            crate::bot_once::cancel(host, &pane, key).map_err(busy)?;
            host.log.line(&format!("phone: @{handle} one-time request cancelled"));
            Some(l.get("botOnce.wait.cancelled"))
        }
        _ => return Err(unknown()),
    };
    host.schedule();
    let mut answer = Map::new();
    answer.insert("ok".into(), json!(true));
    put(&mut answer, "note", note);
    Ok(Value::Object(answer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bot_report::ReportItem;
    use mighty_core::automation::watch::TriggerEvent;
    use mighty_core::shell::SidebarReport;

    fn en() -> mighty_core::locale::Locale {
        mighty_core::locale::Locale::new("en")
    }

    fn bot(id: &str, handle: &str, workspace: Option<&str>) -> SidebarBot {
        SidebarBot {
            id: id.into(),
            handle: handle.into(),
            workspace: workspace.map(|_| "web".to_string()),
            workspace_id: workspace.map(str::to_string),
            folder: None,
            asleep: false,
            jobs: 0,
            next_run: None,
            next_job: None,
            next_when: None,
            instructed: true,
            report: None,
            watches: Vec::new(),
        }
    }

    fn facts(tone: &str) -> PaneFacts {
        PaneFacts { tone: tone.into(), title: "Reviewer".into(), ..PaneFacts::default() }
    }

    fn report(id: &str, status: &str, read: bool) -> Report {
        Report {
            id: id.into(),
            handle: "리뷰어".into(),
            pane: Some("p1".into()),
            status: status.into(),
            summary: "One risky PR.".into(),
            items: vec![
                ReportItem { text: "#412".into(), url: Some("https://github.com/o/r/pull/412".into()) },
                ReportItem { text: "local".into(), url: Some("file:///Users/me/secret.txt".into()) },
            ],
            at: "2026-11-26T09:00:00Z".into(),
            record: Some("rec-1".into()),
            job: Some("PR review".into()),
            reason: None,
            cost_usd: Some(0.12),
            seconds: Some(40),
            event_url: Some("javascript:alert(1)".into()),
            read,
            thumb: Some(true),
            thumb_reason: None,
            repeat: 1,
            run: Some("run-9".into()),
            snapshot: None,
        }
    }

    fn approval(id: &str) -> Approval {
        Approval {
            preview: None,
            id: id.into(),
            key: "ws:app:t:PR review".into(),
            name: "PR review".into(),
            workspace: "web".into(),
            inbox: "inbox-1".into(),
            event: TriggerEvent {
                kind: "pull_request.opened".into(),
                subject: "o/r#412".into(),
                title: "Fix double charge".into(),
                url: Some("https://github.com/o/r/pull/412".into()),
                ..TriggerEvent::default()
            },
            what: "Send a request to @리뷰어".into(),
            at: "2026-11-26T09:00:00Z".into(),
        }
    }

    /// The 봇 tab's order of states: waiting for the person whatever else is true, then working, asleep, else idle.
    #[test]
    fn a_bots_state_follows_the_desktops_bot_tab() {
        assert_eq!(state_of(false, None), "idle");
        assert_eq!(state_of(true, None), "asleep");
        assert_eq!(state_of(true, Some(&facts("idle"))), "asleep");
        assert_eq!(state_of(true, Some(&facts("run"))), "working", "a sleeping bot still at work shows working");
        assert_eq!(state_of(false, Some(&facts("wait"))), "needsYou");
        let marked = PaneFacts { attention: Some("Approve the deploy?".into()), ..facts("run") };
        assert_eq!(state_of(true, Some(&marked)), "needsYou", "the mark wins over working and sleep");
        assert_eq!(state_of(false, Some(&PaneFacts { asks: true, ..facts("idle") })), "needsYou");
        assert_eq!(detail_of("needsYou", Some(&marked)).as_deref(), Some("Approve the deploy?"));
        let working = PaneFacts { activity: Some("Reading src/".into()), ..facts("run") };
        assert_eq!(detail_of("working", Some(&working)).as_deref(), Some("Reading src/"));
        assert_eq!(detail_of("idle", Some(&working)), None);
    }

    /// The payload: each bot's kind, state, jobs and last report; reports without record or run, only http(s) links; approvals with
    /// the event, rule, what and when; the unread count.
    #[test]
    fn the_payload_carries_bots_reports_and_approvals_without_secrets() {
        let mut independent = bot("p1", "리뷰어", None);
        independent.next_run = Some("2026-11-27T00:00:00Z".into());
        independent.report = Some(SidebarReport {
            id: "r1".into(),
            status: "needs".into(),
            summary: "One risky PR.".into(),
            at: "2026-11-26T09:00:00Z".into(),
            unread: true,
        });
        let mut sleeping = bot("p2", "문서", Some("ws-1"));
        sleeping.asleep = true;
        let rows = vec![
            PhoneBot {
                bot: independent,
                facts: Some(facts("run")),
                jobs: vec!["PR review".into(), "Daily".into()],
                muted: false,
                home: None,
            },
            PhoneBot { bot: sleeping, facts: Some(facts("idle")), jobs: vec![], muted: false, home: None },
        ];
        let value = payload(&rows, &[report("r1", "needs", false), report("r0", "ok", false)], &[approval("a1")], false);
        let bots = value["bots"].as_array().unwrap();
        assert_eq!(bots[0]["kind"], "independent");
        assert_eq!(bots[0]["state"], "working");
        assert_eq!(bots[0]["jobs"], 2);
        assert_eq!(bots[0]["jobNames"], json!(["PR review", "Daily"]));
        assert_eq!(bots[0]["nextRun"], "2026-11-27T00:00:00Z");
        assert_eq!(bots[0]["report"]["unread"], true);
        assert!(bots[0].get("workspace").is_none());
        assert_eq!((&bots[1]["kind"], &bots[1]["workspace"], &bots[1]["state"]), (&json!("workspace"), &json!("web"), &json!("asleep")));
        let first = &value["reports"][0];
        assert_eq!(first["items"][0]["url"], "https://github.com/o/r/pull/412");
        assert!(first["items"][1].get("url").is_none(), "a file link stays home: {first}");
        assert!(first.get("eventUrl").is_none(), "only http(s) links travel");
        for kept in ["record", "run", "thumb"] {
            assert!(first.get(kept).is_none(), "{kept} stays home");
        }
        assert_eq!((&first["unread"], &first["rerun"]), (&json!(true), &json!(true)));
        assert_eq!(value["reports"][1]["unread"], false, "a quiet report never waits");
        assert_eq!(value["unread"], 1);
        let waiting = &value["approvals"][0];
        assert_eq!(waiting["rule"], "PR review");
        assert_eq!(waiting["type"], "pull_request.opened");
        assert_eq!(waiting["title"], "Fix double charge");
        assert_eq!(waiting["what"], "Send a request to @리뷰어");
        assert!(waiting.get("inbox").is_none() && waiting.get("key").is_none());
    }

    /// The digest moves with a bot's state, sleep, jobs, the reports and the approvals, and stays put otherwise.
    #[test]
    fn the_digest_moves_only_with_what_the_phone_shows() {
        let row = |tone: &str, asleep: bool| {
            let mut b = bot("p1", "리뷰어", None);
            b.asleep = asleep;
            PhoneBot { bot: b, facts: Some(facts(tone)), jobs: vec!["Daily".into()], muted: false, home: None }
        };
        let base = digest(&[row("idle", false)], "1", &[], false);
        assert_eq!(base, digest(&[row("idle", false)], "1", &[], false));
        assert_ne!(base, digest(&[row("run", false)], "1", &[], false));
        assert_ne!(base, digest(&[row("idle", true)], "1", &[], false));
        assert_ne!(base, digest(&[row("idle", false)], "2", &[], false));
        assert_ne!(base, digest(&[row("idle", false)], "1", &["a1".into()], false));
    }

    fn route(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }

    fn body(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    fn status(result: Result<impl std::fmt::Debug, MobileError>) -> u16 {
        match result {
            Err(MobileError::Request { status, .. }) => status,
            other => panic!("not refused: {other:?}"),
        }
    }

    /// Each route's verb, and the refusals: an unknown scope or verb 404, a body member other than `run`'s `job` 400.
    #[test]
    fn a_job_toggle_needs_a_key_and_a_visible_bot() {
        let route = route(&["bots", "abc", "disable"]);
        assert_eq!(status(parse(&route, &Map::new())), 400);
        let action = parse(&route, &body(json!({"job":"w:app:s:night"}))).unwrap();
        assert_eq!(action, BotAction::SetJob { handle: "abc".into(), key: "w:app:s:night".into(), on: false });
        let seen = Seen { bots: vec![], reports: vec![], approvals: vec![] };
        assert_eq!(status(check(&action, &seen, "phone", &en())), 404);
        assert_eq!(status(check(&action, &seen, mighty_platform::pairing::identity_file::LEGACY, &en())), 403);
    }

    #[test]
    fn a_bot_route_is_read_and_its_body_checked() {
        let none = Map::new();
        assert_eq!(
            parse(&route(&["bots", "리뷰어", "run"]), &body(json!({"job": "Daily"}))).unwrap(),
            BotAction::Run { handle: "리뷰어".into(), job: Some("Daily".into()) }
        );
        assert_eq!(parse(&route(&["bots", "리뷰어", "run"]), &none).unwrap(), BotAction::Run { handle: "리뷰어".into(), job: None });
        assert_eq!(parse(&route(&["bots", "x", "sleep"]), &none).unwrap(), BotAction::Sleep { handle: "x".into(), asleep: true });
        assert_eq!(parse(&route(&["bots", "x", "wake"]), &none).unwrap(), BotAction::Sleep { handle: "x".into(), asleep: false });
        assert_eq!(parse(&route(&["bot-reports", "r1", "read"]), &none).unwrap(), BotAction::ReportRead("r1".into()));
        assert_eq!(parse(&route(&["bot-reports", "r1", "rerun"]), &none).unwrap(), BotAction::ReportRerun("r1".into()));
        assert_eq!(parse(&route(&["bot-approvals", "a1", "approve"]), &none).unwrap(), BotAction::Decide { id: "a1".into(), run: true });
        assert_eq!(parse(&route(&["bot-approvals", "a1", "skip"]), &none).unwrap(), BotAction::Decide { id: "a1".into(), run: false });
        assert_eq!(status(parse(&route(&["bots", "x", "delete"]), &none)), 404);
        assert_eq!(status(parse(&route(&["bot-approvals", "a1", "run"]), &none)), 404);
        assert_eq!(status(parse(&route(&["bots", " ", "run"]), &none)), 404);
        assert_eq!(status(parse(&route(&["bots", "x"]), &none)), 404);
        assert_eq!(status(parse(&route(&["bots", "x", "run"]), &body(json!({"job": 3})))), 400);
        assert_eq!(status(parse(&route(&["bots", "x", "sleep"]), &body(json!({"job": "Daily"})))), 400);
        assert_eq!(status(parse(&route(&["bot-approvals", "a1", "approve"]), &body(json!({"run": true})))), 400);
    }

    /// The checks: what the phone does not see is 404, 지금 실행 picks the named or only job (none or several unnamed 409), a report
    /// with no run cannot run again, and a phone paired before device ids may not start work but may skip, read and sleep.
    #[test]
    fn a_bot_action_is_checked_against_what_the_phone_sees() {
        let l = en();
        let seen = Seen {
            bots: vec![
                ("리뷰어".into(), "p1".into(), vec!["Daily".into()]),
                ("문서".into(), "p2".into(), vec!["A".into(), "B".into()]),
                ("빈".into(), "p3".into(), vec![]),
            ],
            reports: vec![("r1".into(), true), ("r2".into(), false)],
            approvals: vec!["a1".into()],
        };
        let device = "phone-1";
        let run = |handle: &str, job: Option<&str>| BotAction::Run { handle: handle.into(), job: job.map(str::to_string) };
        assert_eq!(check(&run("리뷰어", None), &seen, device, &l).unwrap(), Target::Bot { pane: "p1".into(), job: Some("Daily".into()) });
        assert_eq!(check(&run("@리뷰어", None), &seen, device, &l).unwrap(), Target::Bot { pane: "p1".into(), job: Some("Daily".into()) });
        assert_eq!(check(&run("문서", Some("B")), &seen, device, &l).unwrap(), Target::Bot { pane: "p2".into(), job: Some("B".into()) });
        assert_eq!(status(check(&run("문서", None), &seen, device, &l)), 409, "several jobs need a name");
        assert_eq!(status(check(&run("문서", Some("C")), &seen, device, &l)), 409, "a name the bot has not");
        assert_eq!(status(check(&run("빈", None), &seen, device, &l)), 409, "no job to run");
        assert_eq!(status(check(&run("남의봇", None), &seen, device, &l)), 404, "a bot the phone does not see");
        let sleep = BotAction::Sleep { handle: "빈".into(), asleep: true };
        assert_eq!(check(&sleep, &seen, device, &l).unwrap(), Target::Bot { pane: "p3".into(), job: None });
        assert_eq!(check(&BotAction::ReportRead("r2".into()), &seen, device, &l).unwrap(), Target::Report("r2".into()));
        assert_eq!(status(check(&BotAction::ReportRerun("r2".into()), &seen, device, &l)), 409, "no run to fire again");
        assert_eq!(status(check(&BotAction::ReportRead("r9".into()), &seen, device, &l)), 404);
        let approve = BotAction::Decide { id: "a1".into(), run: true };
        let skip = BotAction::Decide { id: "a1".into(), run: false };
        assert_eq!(check(&approve, &seen, device, &l).unwrap(), Target::Approval("a1".into()));
        assert_eq!(status(check(&BotAction::Decide { id: "a9".into(), run: true }, &seen, device, &l)), 404, "gone or not seen");
        let legacy = mighty_platform::pairing::identity_file::LEGACY;
        for starts in [run("리뷰어", None), BotAction::ReportRerun("r1".into()), approve] {
            match check(&starts, &seen, legacy, &l) {
                Err(MobileError::Request { status: 403, code, .. }) => assert_eq!(code.as_deref(), Some("legacyClient")),
                other => panic!("{starts:?}: {other:?}"),
            }
        }
        for quiet in [skip, sleep, BotAction::ReportRead("r1".into())] {
            assert!(check(&quiet, &seen, legacy, &l).is_ok(), "{quiet:?} starts nothing");
        }
    }

    /// MC-183: the phone's emergency stop and its release, and a bot's notices: routes, bodies and who may do what.
    #[test]
    fn everything_may_be_paused_from_any_phone_and_resumed_only_by_a_current_one() {
        let none = Map::new();
        assert_eq!(parse(&route(&["bots", "_all", "pause"]), &none).unwrap(), BotAction::PauseAll { stop: false });
        assert_eq!(parse(&route(&["bots", "_all", "pause"]), &body(json!({"stop": true}))).unwrap(), BotAction::PauseAll { stop: true });
        assert_eq!(parse(&route(&["bots", "_all", "resume"]), &none).unwrap(), BotAction::ResumeAll);
        assert_eq!(parse(&route(&["bots", "x", "mute"]), &none).unwrap(), BotAction::Mute { handle: "x".into(), on: true });
        assert_eq!(parse(&route(&["bots", "x", "unmute"]), &none).unwrap(), BotAction::Mute { handle: "x".into(), on: false });
        assert_eq!(status(parse(&route(&["bots", "_all", "pause"]), &body(json!({"stop": "yes"})))), 400);
        assert_eq!(status(parse(&route(&["bots", "_all", "sleep"]), &none)), 404);
        assert_eq!(status(parse(&route(&["bots", "x", "mute"]), &body(json!({"stop": true})))), 400);
        let (l, seen) = (en(), Seen::default());
        let legacy = mighty_platform::pairing::identity_file::LEGACY;
        assert_eq!(
            check(&BotAction::PauseAll { stop: true }, &seen, legacy, &l).unwrap(),
            Target::All,
            "the emergency stop is for every phone"
        );
        assert_eq!(status(check(&BotAction::ResumeAll, &seen, legacy, &l)), 403, "a release lets work start");
        assert_eq!(check(&BotAction::ResumeAll, &seen, "phone-1", &l).unwrap(), Target::All);
        assert_eq!(status(check(&BotAction::Mute { handle: "nobody".into(), on: true }, &seen, "phone-1", &l)), 404);
    }
}

#[cfg(test)]
mod mc443_tests {
    use super::*;
    use crate::bot_report::ReportItem;

    fn report(handle: &str, at: &str, items: Vec<ReportItem>) -> Report {
        Report {
            id: format!("{handle}-{at}"),
            handle: handle.into(),
            pane: Some("p1".into()),
            status: "report".into(),
            summary: "수영장 신청 안내를 찾았어요.".into(),
            items,
            at: at.into(),
            record: None,
            job: None,
            reason: None,
            cost_usd: None,
            seconds: None,
            event_url: None,
            read: false,
            thumb: None,
            thumb_reason: None,
            repeat: 1,
            run: None,
            snapshot: None,
        }
    }

    /// A web link opens on the phone; a link only the computer opens says so without its path; words alone stay words.
    #[test]
    fn an_item_only_the_computer_opens_says_so_without_its_path() {
        let value = report_value(&report(
            "콩이",
            "2026-12-16T01:15:00Z",
            vec![
                ReportItem { text: "공지 원문".into(), url: Some("https://city.example/pool".into()) },
                ReportItem { text: "결과 보고서".into(), url: Some("file:///Users/me/out/report.md".into()) },
                ReportItem { text: "그냥 한 줄".into(), url: None },
            ],
        ));
        let items = value["items"].as_array().unwrap();
        assert_eq!(items[0], json!({"text": "공지 원문", "url": "https://city.example/pool"}));
        assert_eq!(items[1], json!({"text": "결과 보고서", "onComputer": true}));
        assert_eq!(items[2], json!({"text": "그냥 한 줄"}));
        assert!(!value.to_string().contains("/Users/me"), "no path travels: {value}");
    }

    /// The phone's list: the bots it sees first, then the newest activity, then its limit.
    #[test]
    fn the_phone_gets_its_own_bots_newest_activity_first() {
        let mut kept: Vec<Report> = (0..60).map(|n| report("남의봇", &format!("2026-12-16T02:{n:02}:00Z"), vec![])).collect();
        kept.insert(0, report("콩이", "2026-12-16T03:00:00Z", vec![]));
        kept.insert(1, report("콩이", "2026-12-16T01:00:00Z", vec![]));
        let shown: HashSet<String> = [PaneBot::key("콩이")].into();
        let list = crate::bot_report::newest_of(&kept, MAX_REPORTS, |h| shown.contains(&PaneBot::key(h)));
        assert_eq!(list.iter().map(|r| r.at.as_str()).collect::<Vec<_>>(), ["2026-12-16T03:00:00Z", "2026-12-16T01:00:00Z"]);
        let all = crate::bot_report::newest_of(&kept, MAX_REPORTS, |_| true);
        assert_eq!((all.len(), all[0].at.as_str()), (MAX_REPORTS, "2026-12-16T03:00:00Z"), "the repeat kept early is still first");
    }
}

#[cfg(test)]
mod mc442_phase_tests {
    use super::run_phase;
    use serde_json::json;

    /// MC-442: the phone gets each recent run's phase by the desktop's rule: a queued run waits its turn, a run with no pane yet was
    /// taken, a skip or a failure before its pane never started, and a failure in its pane failed on the way.
    #[test]
    fn a_run_s_phase_is_the_desktop_s() {
        let phase = |row| run_phase(&row);
        assert_eq!(phase(json!({"state":"running","pane":"p","queued":true})), Some("waitingTurn"));
        assert_eq!(phase(json!({"state":"running","pane":"p","queued":false})), Some("running"));
        assert_eq!(phase(json!({"state":"running","pane":null})), Some("accepted"));
        assert_eq!(phase(json!({"state":"blocked","pane":"p"})), Some("needsYou"));
        assert_eq!(phase(json!({"state":"skipped"})), Some("startFailed"));
        assert_eq!(phase(json!({"state":"failed","pane":null})), Some("startFailed"));
        assert_eq!(phase(json!({"state":"failed","pane":"p"})), Some("failed"));
        assert_eq!(phase(json!({"state":"done","pane":"p"})), Some("done"));
        assert_eq!(phase(json!({"state":"stopped"})), Some("stopped"));
        assert_eq!(phase(json!({"state":"later"})), None);
    }
}

#[cfg(test)]
mod chosen_skip_tests {
    use super::*;

    /// MC-442: the phone, as the desktop, names a skip the person chose apart from a run that could not start.
    #[test]
    fn a_chosen_skip_is_skipped_not_could_not_start() {
        assert_eq!(run_phase(&json!({"state":"skipped","chosen":true})), Some("skipped"));
        assert_eq!(run_phase(&json!({"state":"skipped","chosen":false})), Some("startFailed"));
        assert_eq!(run_phase(&json!({"state":"skipped"})), Some("startFailed"));
    }
}

#[cfg(test)]
mod rerun_preview_tests {
    use super::*;

    fn route(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }

    /// MC-441: the phone asks what a 다시 실행 would start before it: its own route, checked as the run is (a report the phone sees,
    /// with a run to fire), and starting nothing, so even a phone paired before device ids may ask.
    #[test]
    fn the_phone_asks_what_a_rerun_would_start_first() {
        let l = mighty_core::locale::Locale::new("en");
        let none = Map::new();
        let preview = parse(&route(&["bot-reports", "r1", "rerun-preview"]), &none).unwrap();
        assert_eq!(preview, BotAction::ReportRerunPreview("r1".into()));
        assert!(!preview.starts_work());
        let seen = Seen { reports: vec![("r1".into(), true), ("r2".into(), false)], ..Seen::default() };
        let legacy = mighty_platform::pairing::identity_file::LEGACY;
        assert_eq!(check(&preview, &seen, legacy, &l).unwrap(), Target::Report("r1".into()));
        let code = |r: Result<Target, MobileError>| match r {
            Err(MobileError::Request { status, .. }) => status,
            other => panic!("{other:?}"),
        };
        assert_eq!(code(check(&BotAction::ReportRerunPreview("r2".into()), &seen, "phone-1", &l)), 409, "no run to fire again");
        assert_eq!(code(check(&BotAction::ReportRerunPreview("r9".into()), &seen, "phone-1", &l)), 404);
        assert_eq!(RERUN_PREVIEW, "rerunPreview");
    }
}

#[cfg(test)]
mod rerun_version_tests {
    use super::*;

    /// MC-441: the phone's yes to a 다시 실행 carries the version its preview showed; only a rerun takes it, and only as words.
    #[test]
    fn a_rerun_carries_the_version_its_preview_showed() {
        let route = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let body = |value: Value| value.as_object().cloned().unwrap_or_default();
        let with = body(json!({"version": "a1b2c3"}));
        assert_eq!(parse(&route(&["bot-reports", "r1", "rerun"]), &with).unwrap(), BotAction::ReportRerun("r1".into()));
        assert_eq!(shown_version(&with), Some("a1b2c3"));
        assert_eq!(shown_version(&Map::new()), None);
        assert!(parse(&route(&["bot-reports", "r1", "read"]), &with).is_err(), "only a rerun takes a version");
        assert!(parse(&route(&["bot-reports", "r1", "rerun"]), &body(json!({"version": 3}))).is_err());
    }
}

#[cfg(test)]
mod mc492_once_tests {
    use super::*;

    fn route(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }

    fn body(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    /// MC-492: the phone's one-time request card names its draft or its request and nothing more; 이대로 시작 may confirm the end.
    #[test]
    fn a_one_time_request_route_names_only_its_draft_or_request() {
        let start = parse(&route(&["bots", "kong", "once-start"]), &body(json!({"id": "d1", "confirmUntil": true}))).unwrap();
        assert_eq!(start, BotAction::OnceStart { handle: "kong".into(), id: "d1".into(), confirm_until: true });
        let plain = parse(&route(&["bots", "kong", "once-start"]), &body(json!({"id": "d1"}))).unwrap();
        assert_eq!(plain, BotAction::OnceStart { handle: "kong".into(), id: "d1".into(), confirm_until: false });
        assert_eq!(
            parse(&route(&["bots", "kong", "once-dismiss"]), &body(json!({"id": "d1"}))).unwrap(),
            BotAction::OnceDismiss { handle: "kong".into(), id: "d1".into() }
        );
        assert_eq!(
            parse(&route(&["bots", "kong", "once-cancel"]), &body(json!({"key": "w:app:t:once-1"}))).unwrap(),
            BotAction::OnceCancel { handle: "kong".into(), key: "w:app:t:once-1".into() }
        );
        // Nothing else the desktop's card takes travels from the phone: an address, an end or words are answered in the chat.
        for bad in [
            json!({}),
            json!({"id": ""}),
            json!({"id": 3}),
            json!({"id": "d1", "url": "https://x.example"}),
            json!({"id": "d1", "until": "2026-12-20 18:00"}),
            json!({"id": "d1", "confirmUntil": "yes"}),
            json!({"key": "k"}),
        ] {
            assert!(parse(&route(&["bots", "kong", "once-start"]), &body(bad.clone())).is_err(), "{bad}");
        }
        assert!(parse(&route(&["bots", "kong", "once-dismiss"]), &body(json!({"id": "d1", "confirmUntil": true}))).is_err());
        assert!(parse(&route(&["bots", "kong", "once-cancel"]), &body(json!({"id": "d1"}))).is_err());
        assert!(parse(&route(&["bots", ALL, "once-cancel"]), &body(json!({"key": "k"}))).is_err(), "never every bot at once");
        assert!(parse(&route(&["bots", "kong", "run"]), &body(json!({"id": "d1"}))).is_err(), "only the card's routes take them");
    }

    /// MC-492: a card acts only on a bot the phone sees; 이대로 시작 starts work, so a phone paired before device ids may not press it.
    #[test]
    fn a_one_time_request_acts_only_on_a_bot_the_phone_sees() {
        let l = mighty_core::locale::Locale::new("en");
        let seen = Seen { bots: vec![("kong".into(), "p1".into(), vec![])], ..Seen::default() };
        let legacy = mighty_platform::pairing::identity_file::LEGACY;
        let start = BotAction::OnceStart { handle: "@Kong".into(), id: "d1".into(), confirm_until: false };
        assert_eq!(check(&start, &seen, "phone-1", &l).unwrap(), Target::Bot { pane: "p1".into(), job: None });
        let code = |r: Result<Target, MobileError>| match r {
            Err(MobileError::Request { status, .. }) => status,
            other => panic!("{other:?}"),
        };
        assert_eq!(code(check(&start, &seen, legacy, &l)), 403);
        let cancel = BotAction::OnceCancel { handle: "kong".into(), key: "k".into() };
        assert_eq!(check(&cancel, &seen, legacy, &l).unwrap(), Target::Bot { pane: "p1".into(), job: None }, "a cancel starts nothing");
        let other = BotAction::OnceDismiss { handle: "other".into(), id: "d1".into() };
        assert_eq!(code(check(&other, &seen, "phone-1", &l)), 404);
    }

    /// MC-492: a start the daily budget held (a record from before MC-455) is marked so the phone offers its usage; another start
    /// that failed, or a skip the person chose, is not.
    #[test]
    fn a_start_the_budget_held_is_marked() {
        let row = |state: &str, why: &str| json!({ "state": state, "why": why, "chosen": false });
        assert!(held_by_budget(&row("skipped", "하루 예산을 넘어 건너뜀 ($4.10 / $4.00)")));
        assert!(held_by_budget(&row("skipped", "Skipped: over the daily budget ($4.10 / $4.00)")));
        assert!(held_by_budget(&row("skipped", "超出每日预算，已跳过（$4.10 / $4.00）")));
        assert!(held_by_budget(&row("skipped", "@kong has spent its budget for today ($2.00 of $2.00).")));
        assert!(held_by_budget(&row("skipped", "@콩 봇은 오늘 예산을 다 썼습니다($2.00 / $2.00).")));
        assert!(!held_by_budget(&row("skipped", "@kong is asleep.")));
        assert!(!held_by_budget(&row("failed", "Skipped: over the daily budget")), "words cut short are not the budget's");
        assert!(!held_by_budget(&row("done", "Skipped: over the daily budget ($4.10 / $4.00)")), "a run that ran");
        let mut chosen = row("skipped", "Skipped: over the daily budget ($4.10 / $4.00)");
        chosen["chosen"] = json!(true);
        assert!(!held_by_budget(&chosen), "a skip the person chose");
        assert!(fits("{a}", "anything") && fits("x{a}y{b}z", "x1y2z") && !fits("x{a}y{b}z", "x1z"));
    }
}
