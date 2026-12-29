//! MC-418 / MC-421. A read-only view for the phone, paired computers, and this computer's pet.
//! Only completed usage deltas are added. Account limits come from the existing in-memory snapshots.
//! Neither a phone poll nor opening the pet can start a provider probe or read a credential.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Local, TimeZone};
use mighty_accounts::usage::{self, AccountUsageSnapshot, AccountUsageWindow};
use mighty_core::model::AppSnapshot;
use mighty_core::usage_ledger::UsageRecord;
use mighty_core::wire::PROVIDERS;
use mighty_delegation::loops::LoopState;
use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::host::Host;

const MAX_MODELS: usize = 128;
const MAX_QUOTAS: usize = 48;
const MAX_STEPS: usize = 256;
const MAX_TOKENS: i64 = 9_007_199_254_740_991;
/// MC-431: the most a day's or a model's cost may read on the wire (a bad peer never paints a nonsense figure).
const MAX_USD: f64 = 1_000_000_000.0;
/// MC-431: the widget's cost bars: this many days, the oldest first and today last.
pub(crate) const WEEK_DAYS: usize = 7;

/// The application's in-memory ledger is append-only. Pruning happens on the copy written to disk.
/// The one-second mirror and pet refreshes should not rescan that history. Cache separately for
/// the local, phone and computer workspace sets. Never cache consent, quotas or a permission decision.
#[derive(Default)]
pub(crate) struct DailyTokens {
    day: String,
    count: usize,
    views: Vec<(HashSet<String>, Vec<ModelUsage>)>,
}

impl DailyTokens {
    pub(crate) fn for_scope(&mut self, records: &[UsageRecord], day: &str, visible: &HashSet<&str>) -> Vec<ModelUsage> {
        if self.day != day || self.count != records.len() {
            self.views.clear();
            self.count = records.len();
            day.clone_into(&mut self.day);
        }
        if visible.is_empty() {
            return Vec::new();
        }
        if let Some((_, models)) =
            self.views.iter().find(|(ids, _)| ids.len() == visible.len() && visible.iter().all(|id| ids.contains(*id)))
        {
            return models.clone();
        }
        let models = grouped_tokens(records, day, visible);
        if self.views.len() >= 3 {
            self.views.remove(0);
        }
        self.views.push((visible.iter().map(|id| (*id).to_string()).collect(), models.clone()));
        models
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct ModelUsage {
    pub provider: String,
    pub model: String,
    pub tokens: i64,
    /// MC-431: what the model's runs cost today in USD, as the agents reported it (left out at zero, as an older host sends it).
    #[serde(rename = "costUsd", default, skip_serializing_if = "zero")]
    pub cost_usd: f64,
}

fn zero(value: &f64) -> bool {
    *value == 0.0
}

/// Whole cents, so the wire carries no float noise.
pub(crate) fn cents(usd: f64) -> f64 {
    if usd.is_finite() && usd > 0.0 { ((usd * 100.0).round() / 100.0).min(MAX_USD) } else { 0.0 }
}

fn valid_usd(usd: f64) -> bool {
    usd.is_finite() && (0.0..=MAX_USD).contains(&usd)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Quota {
    pub provider: String,
    pub group: String,
    pub period: String,
    pub used_percent: f64,
    pub measured_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GlanceUsage {
    pub version: u8,
    pub day: String,
    pub time_zone: String,
    pub today_until: i64,
    pub measured_at: i64,
    pub models: Vec<ModelUsage>,
    pub quota_state: String,
    pub quotas: Vec<Quota>,
    /// MC-431: each of the last [`WEEK_DAYS`] days' cost in USD, the oldest first and today last (empty from an older host).
    #[serde(rename = "weekCostUsd", default, skip_serializing_if = "Vec::is_empty")]
    pub week_cost_usd: Vec<f64>,
}

/// Model slugs can be namespaced (e.g. openai/gpt-...). User-defined aliases can contain paths or
/// account data. Count their tokens under the provider, without exporting such labels.
fn model_label(value: &str) -> bool {
    static ID: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)[a-f0-9]{24,}|\b[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}\b").expect("account id")
    });
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 80
        && bytes[0].is_ascii_alphanumeric()
        && !value.contains("..")
        && !value.ends_with('/')
        && value.split('/').count() <= 2
        && bytes.iter().all(|c| c.is_ascii_alphanumeric() || b"-._+/ ".contains(c))
        && !ID.is_match(value)
        && mighty_core::shared_memory::sanitize_secrets_in_words(value).1 == 0
        && mighty_remote::push::progress::redact_preview_extras(value) == value
}

fn grouped_tokens(records: &[UsageRecord], day: &str, allowed: &HashSet<&str>) -> Vec<ModelUsage> {
    let mut totals: BTreeMap<(&str, &str), (i64, f64)> = BTreeMap::new();
    // The label policy is the same for every row. Check each distinct alias once per ledger scan.
    let mut labels = BTreeMap::new();
    for row in records {
        let cost = if row.cost_usd.is_finite() && row.cost_usd > 0.0 { row.cost_usd } else { 0.0 };
        if row.day != day
            || (row.tokens <= 0 && cost == 0.0)
            || !allowed.contains(row.workspace_id.as_str())
            || !PROVIDERS.contains(&row.provider.as_str())
        {
            continue;
        }
        let model = row.model.trim();
        let safe = *labels.entry(model).or_insert_with(|| model_label(model));
        let key = (row.provider.as_str(), if safe { model } else { &row.provider });
        let (tokens, usd) = totals.entry(key).or_default();
        *tokens = tokens.saturating_add(row.tokens.max(0)).min(MAX_TOKENS);
        *usd += cost;
    }
    let mut rows: Vec<_> = totals
        .into_iter()
        .map(|((provider, model), (tokens, usd))| ModelUsage {
            provider: provider.into(),
            model: model.into(),
            tokens,
            cost_usd: cents(usd),
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.tokens));
    // Keep the total exact even for a large ledger full of custom aliases. Fold the long tail by provider.
    if rows.len() > MAX_MODELS {
        let tail = rows.split_off(MAX_MODELS - PROVIDERS.len());
        for row in tail {
            if let Some(bucket) = rows.iter_mut().find(|x| x.provider == row.provider && x.model == row.provider) {
                bucket.tokens = bucket.tokens.saturating_add(row.tokens).min(MAX_TOKENS);
                bucket.cost_usd = cents(bucket.cost_usd + row.cost_usd);
            } else {
                rows.push(ModelUsage { model: row.provider.clone(), ..row });
            }
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.tokens));
    }
    rows
}

fn quota_period(window: &AccountUsageWindow) -> Option<String> {
    if let Some(minutes) = window.window_minutes.filter(|n| (1..=525_600).contains(n)) {
        return Some(if minutes % 1440 == 0 {
            format!("{}d", minutes / 1440)
        } else if minutes % 60 == 0 {
            format!("{}h", minutes / 60)
        } else {
            format!("{minutes}m")
        });
    }
    match usage::window(&window.kind).to_ascii_lowercase().as_str() {
        "session" | "five_hour" | "primary" | "5h" => Some("5h".into()),
        "weekly" | "seven_day" | "secondary" | "7d" | "seven_day_sonnet" => Some("7d".into()),
        "daily" => Some("1d".into()),
        period if valid_period(period) => Some(period.into()),
        _ => None,
    }
}

fn valid_period(s: &str) -> bool {
    let Some(unit) = s.strip_suffix(['h', 'm', 'd']) else { return false };
    (1..=6).contains(&unit.len()) && !unit.starts_with('0') && unit.bytes().all(|c| c.is_ascii_digit())
}

fn quota_rows(snapshots: impl IntoIterator<Item = AccountUsageSnapshot>) -> Vec<Quota> {
    let mut rows = BTreeMap::new();
    for snapshot in snapshots {
        if !PROVIDERS.contains(&snapshot.provider.as_str()) || snapshot.status != "available" {
            continue;
        }
        let Some(stamp) = usage::date(snapshot.fetched_at.as_deref()) else { continue };
        for window in &snapshot.windows {
            if window.kind == "spend_limit" || !(0.0..=100.0).contains(&window.used_percent) {
                continue;
            }
            let Some(period) = quota_period(window) else { continue };
            // The raw kind, account labels, emails, plan names and provider diagnostic strings never cross the wire.
            let group = match window.kind.split_once('@') {
                Some((_, "gemini")) => "Gemini",
                Some((_, "claude_gpt")) => "Claude + GPT",
                Some(_) => continue,
                None if window.kind.eq_ignore_ascii_case("seven_day_sonnet") => "Sonnet",
                None => snapshot.provider.as_str(),
            };
            let resets_at = usage::date(window.resets_at.as_deref()).map(|t| t.timestamp_millis());
            if window.resets_at.is_some() && resets_at.is_none() {
                continue;
            }
            let row = Quota {
                provider: snapshot.provider.clone(),
                group: group.to_string(),
                period,
                used_percent: window.used_percent,
                measured_at: stamp.timestamp_millis(),
                resets_at,
            };
            let key = (row.provider.clone(), row.group.clone(), row.period.clone());
            if rows.get(&key).is_none_or(|before: &Quota| before.measured_at < row.measured_at) {
                rows.insert(key, row);
            }
        }
    }
    rows.into_values().take(MAX_QUOTAS).collect()
}

/// Use the host calendar, including short and long days around daylight saving changes.
/// The first valid minute of the next day is midnight except in a few time zones.
fn day_end(now: DateTime<Local>) -> i64 {
    let tomorrow = now.date_naive().succ_opt().and_then(|day| day.and_hms_opt(0, 0, 0));
    tomorrow
        .and_then(|start| (0..=1440).find_map(|m| Local.from_local_datetime(&(start + chrono::Duration::minutes(m))).earliest()))
        .map_or_else(|| now.timestamp_millis(), |time| time.timestamp_millis())
}

fn scope<'a>(snapshot: &'a AppSnapshot, allowed: Option<&[String]>) -> HashSet<&'a str> {
    snapshot
        .workspaces()
        .iter()
        .filter(|space| space.remote.is_none() && !space.id().is_empty() && allowed.is_none_or(|ids| ids.iter().any(|id| id == space.id())))
        .map(|space| space.id())
        .collect()
}

fn read(host: &Host, workspace_ids: &HashSet<&str>, allow_limits: bool) -> GlanceUsage {
    let now = Local::now();
    let day = now.date_naive().to_string();
    let models = crate::usage_report::daily_tokens(host, &day, workspace_ids);
    let week_cost_usd = crate::usage_report::week_cost(host, now.date_naive(), workspace_ids);
    let quotas = if allow_limits {
        host.app
            .try_state::<Arc<crate::usage::Usage>>()
            .map(|usage| quota_rows(usage.status.providers().into_iter().filter_map(|provider| usage.status.snapshot(&provider))))
            .unwrap_or_default()
    } else {
        vec![]
    };
    GlanceUsage {
        version: 1,
        day,
        time_zone: iana_time_zone::get_timezone().unwrap_or_else(|_| format!("UTC{}", now.format("%:z"))),
        today_until: day_end(now),
        measured_at: now.timestamp_millis(),
        models,
        quota_state: if !allow_limits {
            "private"
        } else if quotas.is_empty() {
            "unavailable"
        } else {
            "shared"
        }
        .into(),
        quotas,
        week_cost_usd,
    }
}

/// The pet on this computer. Remote workspaces are accounted for once, by their original host.
pub(crate) fn local(host: &Host) -> GlanceUsage {
    let snapshot = host.runs().map(|r| r.service.snapshot()).unwrap_or_default();
    read(host, &scope(&snapshot, None), true)
}

/// Both remote reads pass explicit workspace IDs. Recheck the live snapshot to avoid exporting
/// removed workspaces, a cascade of remote mirrors, or quotas when no workspace is shared.
pub(crate) fn shared(host: &Host, snapshot: &AppSnapshot, workspaces: &[String], computers: bool) -> Option<serde_json::Value> {
    let ids = scope(snapshot, Some(workspaces));
    let allowed = !ids.is_empty()
        && snapshot.mobile_remote.as_ref().is_some_and(|s| if computers { s.computer_share_limits } else { s.phone_share_limits });
    let mut value = serde_json::to_value(read(host, &ids, allowed)).ok()?;
    if !computers {
        let steps = steps_of(snapshot, &ids, &pane_steps(host));
        if !steps.is_empty() {
            value.as_object_mut()?.insert("steps".into(), steps.into());
        }
    }
    Some(value)
}

/// MC-570: where each pane stands in its plan: the step in progress (1-based) and how many there are.
fn pane_steps(host: &Host) -> HashMap<String, (u32, u32)> {
    let Some(runs) = host.runs() else { return HashMap::new() };
    crate::mobile::project_progress(&runs.service)
        .into_iter()
        .filter_map(|pane| {
            let progress = pane.progress?;
            Some((pane.session_id, (progress.step?, progress.total?)))
        })
        .collect()
}

/// The phone glance's `steps`: `[pane id, step, total]` for the panes with a plan in the workspaces `ids`, at most [`MAX_STEPS`]. The
/// phone's widget draws its step bars from them while the app is open and on a refresh; a push carries its own ([`push_row`]).
fn steps_of(snapshot: &AppSnapshot, ids: &HashSet<&str>, steps: &HashMap<String, (u32, u32)>) -> Vec<serde_json::Value> {
    snapshot
        .sessions()
        .iter()
        .filter(|pane| ids.contains(pane.workspace_id()))
        .filter_map(|pane| steps.get(pane.id()).map(|(step, total)| serde_json::json!([pane.id(), step, total])))
        .take(MAX_STEPS)
        .collect()
}

/// MC-433: the most models and limits a push's widget summary carries, and the fewer it falls back to when the message leaves less
/// room. The phone's widget shows two of each; the rest of a day's models only add to a total the cost already gives.
const PUSH_MODELS: [usize; 2] = [6, 2];
const PUSH_QUOTAS: [usize; 2] = [4, 2];
/// MC-567: how many of the tasks a push names, so the closed app's widget lists them instead of asking for a refresh. The widget
/// draws five; the smallest encoding names none.
const PUSH_ROWS: [usize; 3] = [8, 5, 0];

/// MC-433: the summary every alert and live update carries to the phones, so their widget follows with the app closed: what
/// `GET /m1/glance` gives a phone now (the workspaces it may see, limits only when the user shares them with phones), and how many
/// tasks there run or wait for the user, counted as the open app counts them ([`widget_rows`]). Its encodings, most complete first;
/// none when the app has no runs.
pub(crate) fn push_widget(host: &Host) -> Vec<String> {
    let Some(runs) = host.runs().cloned() else { return vec![] };
    let service = &runs.service;
    let snapshot = service.snapshot();
    let allowed = mighty_remote::phone::desk::phone_workspace_ids(snapshot.mobile_remote.as_ref(), crate::phone::shared_workspace_ids);
    let ids = scope(&snapshot, allowed.as_deref());
    let limits = !ids.is_empty() && snapshot.mobile_remote.as_ref().is_some_and(|s| s.phone_share_limits);
    let usage = read(host, &ids, limits);
    // Each pane's waiting requests as `/m1/state` counts them (the router's `pending`, the desk's `pending_permissions`).
    let panes: Vec<CountedPane> = snapshot
        .sessions()
        .iter()
        .filter(|pane| ids.contains(pane.workspace_id()))
        .map(|pane| {
            let pending: Vec<_> = service
                .pending_permissions(pane.id())
                .into_iter()
                .filter(|p| p.state == "pending" && p.run_id == pane.id() && crate::styles::shows(p))
                .collect();
            let questions = pending.iter().filter(|p| p.can_answer_questions).count();
            let antigravity = usize::from(service.antigravity_card(pane.id()).is_some());
            CountedPane {
                id: pane.id(),
                workspace_id: pane.workspace_id(),
                kind: pane.kind(),
                status: pane.status(),
                pending_questions: questions,
                pending_permissions: pending.len() - questions + antigravity,
            }
        })
        .collect();
    let bots = crate::phone_bots::states(host, &snapshot, allowed.as_deref());
    let bots: Vec<CountedBot> =
        bots.iter().map(|(bot, state)| CountedBot { id: &bot.id, workspace_id: bot.workspace_id.as_deref(), state }).collect();
    // `GET /m1/loops` sends no loop while the Loops switch is off; another computer's loops are counted by that computer.
    let rows = crate::loops::with_list_snapshot(host, |enabled, records| {
        let loops: Vec<CountedLoop> = records
            .iter()
            .filter(|_| enabled)
            .map(|r| CountedLoop {
                id: &r.id,
                pane_id: &r.pane_id,
                workspace_id: &r.workspace_id,
                state: loop_state(r.state),
                completed_at: r.completed_at.as_deref(),
            })
            .collect();
        widget_rows(&ids, &panes, &bots, &loops)
    });
    // MC-570: where each task stands in its plan, so the closed app's widget moves its step bars too.
    let steps = pane_steps(host);
    let rows: Vec<WidgetRow> = rows.into_iter().map(|row| WidgetRow { steps: steps.get(&row.pane).copied(), ..row }).collect();
    push_encodings(usage, &rows)
}

/// MC-487: a pane as the phone reads it from `/m1/state`, for [`widget_rows`].
#[derive(Debug)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(test, serde(rename_all = "camelCase"))]
pub(crate) struct CountedPane<'a> {
    pub id: &'a str,
    pub workspace_id: &'a str,
    pub kind: &'a str,
    pub status: &'a str,
    pub pending_questions: usize,
    pub pending_permissions: usize,
}

/// MC-487: a bot as the phone reads it from `GET /m1/bots` (its id is its pane's), for [`widget_rows`].
#[derive(Debug)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(test, serde(rename_all = "camelCase"))]
pub(crate) struct CountedBot<'a> {
    pub id: &'a str,
    #[cfg_attr(test, serde(default))]
    pub workspace_id: Option<&'a str>,
    pub state: &'a str,
}

/// MC-487: one of this computer's loops as the phone reads it from `GET /m1/loops`, for [`widget_rows`].
#[derive(Debug)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(test, serde(rename_all = "camelCase"))]
pub(crate) struct CountedLoop<'a> {
    pub id: &'a str,
    pub pane_id: &'a str,
    pub workspace_id: &'a str,
    pub state: &'a str,
    #[cfg_attr(test, serde(default))]
    pub completed_at: Option<&'a str>,
}

/// A loop's state in the words `GET /m1/loops` sends it.
fn loop_state(state: LoopState) -> &'static str {
    match state {
        LoopState::Draft => "draft",
        LoopState::Running => "running",
        LoopState::Paused => "paused",
        LoopState::Passed => "passed",
        LoopState::Failed => "failed",
        LoopState::Stopped => "stopped",
    }
}

/// MC-567: a task a push names: `s`ession, `b`ot or `l`oop, its id, and whether it waits. Ids only, never a title: the phone makes
/// the widget's link from them and adds the names it read itself, when the user lets the widget show names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WidgetRow {
    kind: char,
    id: String,
    waiting: bool,
    /// The pane it runs in: a loop's differs from its id, and is empty when unknown.
    pane: String,
    /// MC-570: the plan's step in progress (1-based) and its count, when the pane has a plan.
    steps: Option<(u32, u32)>,
}

/// What a widget row stands for: a pane, or a loop whose pane is unknown (the phone's `'loop|' + id`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Row<'a> {
    Pane(&'a str),
    Loop(&'a str),
}

/// MC-487: how many tasks run or wait for the user in the workspaces `ids`, and how many of them wait: the phone's `hostTasks`
/// (mobile/src/lib/glance/model.ts), so the widget a push redraws shows what the open app showed. An agent pane counts when it runs
/// or a request waits on it; a bot when it works or needs you, or its pane counts; a loop while it runs or is paused (paused waits).
/// Each pane counts once, as its loop, else its bot, else itself, and waits when what it counts as, or the pane, waits. The waiting
/// ones come first.
pub(crate) fn widget_rows(ids: &HashSet<&str>, panes: &[CountedPane], bots: &[CountedBot], loops: &[CountedLoop]) -> Vec<WidgetRow> {
    let row = |kind, id: &str, pane: &str, waiting| WidgetRow { kind, id: id.into(), waiting, pane: pane.into(), steps: None };
    let mut rows: BTreeMap<Row, WidgetRow> = BTreeMap::new();
    for pane in panes {
        // An agent's own terminal is not one the phone opens.
        if !ids.contains(pane.workspace_id) || pane.kind != "claude" {
            continue;
        }
        let waiting = pane.pending_questions + pane.pending_permissions > 0;
        if waiting || pane.status == "running" {
            rows.insert(Row::Pane(pane.id), row('s', pane.id, pane.id, waiting));
        }
    }
    for bot in bots {
        if bot.workspace_id.is_some_and(|id| !ids.contains(id)) {
            continue;
        }
        let pane = rows.get(&Row::Pane(bot.id)).map(|r| r.waiting);
        let waiting = bot.state == "needsYou" || pane == Some(true);
        if waiting || bot.state == "working" || pane.is_some() {
            rows.insert(Row::Pane(bot.id), row('b', bot.id, bot.id, waiting));
        }
    }
    for task in loops {
        if task.completed_at.is_some() || !ids.contains(task.workspace_id) || !matches!(task.state, "running" | "paused") {
            continue;
        }
        let waiting = task.state == "paused" || rows.get(&Row::Pane(task.pane_id)).is_some_and(|r| r.waiting);
        rows.insert(
            if task.pane_id.is_empty() { Row::Loop(task.id) } else { Row::Pane(task.pane_id) },
            row('l', task.id, task.pane_id, waiting),
        );
    }
    let mut rows: Vec<WidgetRow> = rows.into_values().collect();
    rows.sort_by_key(|r| !r.waiting);
    rows
}

/// `[kind, id, waiting]`, and `step, total` after them when the task has a plan. A phone from before MC-570 reads the first three.
fn push_row(row: &WidgetRow) -> serde_json::Value {
    let kind = row.kind.to_string();
    let waiting = u8::from(row.waiting);
    match row.steps {
        Some((step, total)) => serde_json::json!([kind, row.id, waiting, step, total]),
        None => serde_json::json!([kind, row.id, waiting]),
    }
}

fn push_encodings(usage: GlanceUsage, rows: &[WidgetRow]) -> Vec<String> {
    let mut models = usage.models.clone();
    models.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd).then(b.tokens.cmp(&a.tokens)));
    // The phone keeps the first limit of the shortest period, then another provider's: send those first.
    let mut quotas = usage.quotas.clone();
    quotas.sort_by(|a, b| (b.period == "5h").cmp(&(a.period == "5h")).then(b.used_percent.total_cmp(&a.used_percent)));
    if let Some(other) = quotas.iter().skip(1).position(|q| quotas.first().is_some_and(|first| first.provider != q.provider)) {
        let row = quotas.remove(other + 1);
        quotas.insert(1.min(quotas.len()), row);
    }
    let waiting = rows.iter().filter(|r| r.waiting).count();
    // The task rows outlast the rarer models and limits: they are what the widget cannot show without.
    [
        (PUSH_MODELS[0], PUSH_QUOTAS[0], PUSH_ROWS[0]),
        (PUSH_MODELS[1], PUSH_QUOTAS[1], PUSH_ROWS[1]),
        (PUSH_MODELS[1], PUSH_QUOTAS[1], PUSH_ROWS[2]),
    ]
    .into_iter()
    .filter_map(|(m, q, r)| {
        let trimmed = GlanceUsage {
            models: models.iter().take(m).cloned().collect(),
            quotas: quotas.iter().take(q).cloned().collect(),
            ..usage.clone()
        };
        let mut value = serde_json::to_value(trimmed).ok()?;
        let object = value.as_object_mut()?;
        object.insert("tasks".into(), rows.len().into());
        object.insert("waiting".into(), waiting.into());
        if r > 0 {
            let named: Vec<_> = rows.iter().take(r).map(push_row).collect();
            object.insert("rows".into(), named.into());
        }
        serde_json::to_string(&value).ok()
    })
    .collect()
}

/// Strictly project a peer's optional summary. A bad extension can never prevent ordinary mirror use.
fn peer(value: serde_json::Value, now: i64) -> Option<GlanceUsage> {
    let data: GlanceUsage = serde_json::from_value(value).ok()?;
    let valid_time = |ms: i64| (1..=now.saturating_add(5 * 60_000)).contains(&ms);
    if data.version != 1
        || !valid_time(data.measured_at)
        || data.today_until <= data.measured_at
        || data.today_until <= now
        || data.today_until.saturating_sub(data.measured_at) > 27 * 3_600_000
        || data.day.len() != 10
        || chrono::NaiveDate::parse_from_str(&data.day, "%Y-%m-%d").is_err()
        || data.time_zone.is_empty()
        || data.time_zone.len() > 80
        || !data.time_zone.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_+/:".contains(&c))
        || data.models.len() > MAX_MODELS
        || data.quotas.len() > MAX_QUOTAS
        || !matches!(data.quota_state.as_str(), "private" | "unavailable" | "shared")
        || (data.quota_state != "shared" && !data.quotas.is_empty())
        || !(data.week_cost_usd.is_empty() || data.week_cost_usd.len() == WEEK_DAYS)
        || !data.week_cost_usd.iter().all(|usd| valid_usd(*usd))
    {
        return None;
    }
    let mut seen = HashSet::new();
    for row in &data.models {
        if !PROVIDERS.contains(&row.provider.as_str())
            || !model_label(&row.model)
            || !(0..=MAX_TOKENS).contains(&row.tokens)
            || !valid_usd(row.cost_usd)
            || !seen.insert((&row.provider, &row.model))
        {
            return None;
        }
    }
    for quota in &data.quotas {
        if !PROVIDERS.contains(&quota.provider.as_str())
            || !(quota.group == quota.provider || matches!(quota.group.as_str(), "Gemini" | "Claude + GPT" | "Sonnet"))
            || !valid_period(&quota.period)
            || !(0.0..=100.0).contains(&quota.used_percent)
            || !valid_time(quota.measured_at)
            || quota.resets_at.is_some_and(|t| !(1..=253402300799999).contains(&t))
        {
            return None;
        }
    }
    Some(data)
}

pub(crate) fn live(connection_id: &str) -> bool {
    crate::mirror::desk().is_some_and(|desk| desk.is_current(connection_id))
}

pub(crate) fn remote(_host: &Host) -> Vec<(String, Option<GlanceUsage>)> {
    let Some(desk) = crate::mirror::desk() else { return vec![] };
    let now = chrono::Utc::now().timestamp_millis();
    desk.client()
        .glance_connections(|id| desk.is_current(id))
        .into_iter()
        .map(|(id, connected)| {
            let usage = if connected {
                desk.glance(&id).and_then(|(v, checked)| {
                    let mut usage = peer(v, now)?;
                    // The host confirms the same token ledger on every unchanged reply. Keep the
                    // independent account observations untouched so their reset and expiry still apply.
                    usage.measured_at = now.saturating_sub(i64::try_from(checked.elapsed().as_millis()).ok()?);
                    Some(usage)
                })
            } else {
                None
            };
            (id, usage)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::model::{RemoteWorkspaceReference, RunSession, Workspace};
    use serde_json::json;

    fn record(workspace: &str, provider: &str, model: &str, tokens: i64) -> UsageRecord {
        UsageRecord {
            day: "2026-12-15".into(),
            workspace_id: workspace.into(),
            provider: provider.into(),
            model: model.into(),
            tokens,
            cost_usd: 0.0,
        }
    }

    #[test]
    fn glance_phone_and_pet_share_the_version_one_wire_contract() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../contracts/fixtures/glance-v1.json")).unwrap();
        let now = fixture["now"].as_i64().unwrap();
        let mut total = 0;
        for raw in fixture["sources"].as_array().unwrap() {
            let usage = peer(raw.clone(), now).expect("the pet accepts the phone response");
            assert_eq!(serde_json::to_value(&usage).unwrap(), *raw);
            total += usage.models.iter().map(|m| m.tokens).sum::<i64>();
            assert!(peer(raw.clone(), usage.today_until).is_none());
        }
        assert_eq!(total, 128_000);
    }

    // MC-433: the summary a push carries is the phone's glance cut to what the widget shows, with the task counts, and small.
    #[test]
    fn push_widget_summary_is_the_phone_glance_trimmed_with_its_counts() {
        let now = Local::now();
        let model = |provider: &str, model: &str, tokens: i64, cost_usd: f64| ModelUsage {
            provider: provider.into(),
            model: model.into(),
            tokens,
            cost_usd,
        };
        let quota = |provider: &str, period: &str, used: f64| Quota {
            provider: provider.into(),
            group: provider.into(),
            period: period.into(),
            used_percent: used,
            measured_at: now.timestamp_millis(),
            resets_at: Some(now.timestamp_millis() + 3_600_000),
        };
        let usage = GlanceUsage {
            version: 1,
            day: now.date_naive().to_string(),
            time_zone: "Asia/Seoul".into(),
            today_until: day_end(now),
            measured_at: now.timestamp_millis(),
            models: (0..9).map(|i| model("codex", &format!("gpt-6.{i}"), 1_000 + i, f64::from(i as u8))).collect(),
            quota_state: "shared".into(),
            quotas: vec![
                quota("claude", "7d", 95.0),
                quota("codex", "5h", 40.0),
                quota("codex", "7d", 99.0),
                quota("codex", "5h", 60.0),
                quota("gemini", "5h", 10.0),
            ],
            week_cost_usd: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 36.0],
        };
        let row = |kind, n: u32, waiting| {
            let id = format!("6e08c782-9a5e-4eef-82de-{n:012}");
            WidgetRow { kind, pane: id.clone(), id, waiting, steps: (kind != 'b').then_some((n + 1, 12)) }
        };
        let mut rows = vec![row('l', 0, true), row('b', 1, false)];
        rows.extend((2..10).map(|n| row('s', n, false)));
        let encodings = push_encodings(usage.clone(), &rows);
        assert_eq!(encodings.len(), 3);
        let full: serde_json::Value = serde_json::from_str(&encodings[0]).unwrap();
        let small: serde_json::Value = serde_json::from_str(&encodings[1]).unwrap();
        let sizes: Vec<_> = encodings.iter().map(String::len).collect();
        assert!(sizes[2] < sizes[1] && sizes[1] < 1_000 && sizes[1] < sizes[0] && sizes[0] < 1_700, "{sizes:?}");
        assert_eq!((full["tasks"].as_u64(), full["waiting"].as_u64()), (Some(10), Some(1)));
        // MC-567: the tasks by kind and id, eight, five or none; the counts are always whole.
        assert_eq!(full["rows"][0], serde_json::json!(["l", "6e08c782-9a5e-4eef-82de-000000000000", 1, 1, 12]));
        assert_eq!(full["rows"][1], serde_json::json!(["b", "6e08c782-9a5e-4eef-82de-000000000001", 0]));
        assert_eq!((full["rows"].as_array().unwrap().len(), small["rows"].as_array().unwrap().len()), (8, 5));
        let bare: serde_json::Value = serde_json::from_str(&encodings[2]).unwrap();
        assert_eq!((bare.get("rows"), bare["tasks"].as_u64()), (None, Some(10)));
        // The costliest models, and the limits the phone keeps: the fullest 5h one, then another provider's.
        let names: Vec<_> = full["models"].as_array().unwrap().iter().map(|m| m["model"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["gpt-6.8", "gpt-6.7", "gpt-6.6", "gpt-6.5", "gpt-6.4", "gpt-6.3"]);
        assert_eq!(small["models"].as_array().unwrap().len(), 2);
        let limits: Vec<_> =
            small["quotas"].as_array().unwrap().iter().map(|q| (q["provider"].as_str().unwrap(), q["period"].as_str().unwrap())).collect();
        assert_eq!(limits, [("codex", "5h"), ("gemini", "5h")]);
        // The rest is the glance itself, which the phone and the pet already accept.
        let mut glance = full.clone();
        glance.as_object_mut().unwrap().retain(|key, _| key != "tasks" && key != "waiting" && key != "rows");
        assert!(peer(glance, now.timestamp_millis()).is_some());
        // Limits the user does not share never ride along.
        let private = GlanceUsage { quota_state: "private".into(), quotas: vec![], ..usage };
        let value: serde_json::Value = serde_json::from_str(&push_encodings(private, &[])[0]).unwrap();
        assert_eq!((value["quotaState"].as_str(), value["quotas"].as_array().map(Vec::len)), (Some("private"), Some(0)));
    }

    fn counts(ids: &HashSet<&str>, panes: &[CountedPane], bots: &[CountedBot], loops: &[CountedLoop]) -> (u32, u32) {
        let rows = widget_rows(ids, panes, bots, loops);
        (rows.len() as u32, rows.iter().filter(|r| r.waiting).count() as u32)
    }

    // MC-570: the phone's glance names a plan's place for the panes it may see, and nothing for the others.
    #[test]
    fn the_phone_glance_carries_the_steps_of_the_panes_it_may_see() {
        let mut snapshot = AppSnapshot::default();
        for (id, workspace) in [("one", "open"), ("two", "open"), ("three", "closed")] {
            snapshot.sessions_mut().push(std::sync::Arc::new(RunSession {
                id: Some(id.into()),
                workspace_id: Some(workspace.into()),
                ..RunSession::default()
            }));
        }
        let steps = HashMap::from([("one".to_string(), (3, 7)), ("three".to_string(), (1, 2))]);
        assert_eq!(steps_of(&snapshot, &HashSet::from(["open"]), &steps), [json!(["one", 3, 7])]);
    }

    #[derive(Deserialize)]
    struct CountCases<'a> {
        #[serde(borrow)]
        cases: Vec<CountCase<'a>>,
    }

    #[derive(Deserialize)]
    struct CountCase<'a> {
        name: &'a str,
        #[serde(borrow)]
        workspaces: Vec<&'a str>,
        #[serde(borrow)]
        sessions: Vec<CountedPane<'a>>,
        #[serde(borrow)]
        bots: Vec<CountedBot<'a>>,
        #[serde(borrow)]
        loops: CountLoops<'a>,
        expect: Expected,
    }

    #[derive(Deserialize)]
    struct CountLoops<'a> {
        enabled: bool,
        #[serde(borrow)]
        loops: Vec<CountedLoop<'a>>,
    }

    #[derive(Deserialize)]
    struct Expected {
        tasks: u32,
        waiting: u32,
    }

    // MC-487: the push's counts are the open app's. The phone's `hostTasks` test reads the same cases (glance-push-widget.test.ts).
    #[test]
    fn a_push_counts_tasks_and_waits_as_the_phone_does() {
        let fixture: CountCases = serde_json::from_str(include_str!("../../../contracts/fixtures/widget-counts-v1.json")).unwrap();
        assert_eq!(fixture.cases.len(), 3);
        for case in &fixture.cases {
            let ids: HashSet<&str> = case.workspaces.iter().copied().collect();
            // The phone drops every loop while the switch is off, as the host sends none.
            let loops: &[CountedLoop] = if case.loops.enabled { &case.loops.loops } else { &[] };
            assert_eq!(counts(&ids, &case.sessions, &case.bots, loops), (case.expect.tasks, case.expect.waiting), "{}", case.name);
        }
    }

    // MC-487: before, a push counted only the agent panes (the review's {tasks: 3, waiting: 2} pushed as {1, 0}).
    #[test]
    fn a_loop_and_a_bot_count_once_for_their_pane() {
        let ids = HashSet::from(["team"]);
        let pane = |id, status, asks| CountedPane {
            id,
            workspace_id: "team",
            kind: "claude",
            status,
            pending_questions: 0,
            pending_permissions: asks,
        };
        let bot = |id, state| CountedBot { id, workspace_id: Some("team"), state };
        let looping = |id, pane_id, state| CountedLoop { id, pane_id, workspace_id: "team", state, completed_at: None };
        let panes = [pane("p", "running", 0)];
        // A pane, its bot and its loop: one task, waiting as the paused loop does.
        assert_eq!(counts(&ids, &panes, &[bot("p", "working")], &[looping("l", "p", "paused")]), (1, 1));
        assert_eq!(counts(&ids, &panes, &[bot("p", "working")], &[]), (1, 0));
        // The pane's waiting request makes its bot and its running loop wait too.
        let asking = [pane("p", "running", 1)];
        assert_eq!(counts(&ids, &asking, &[bot("p", "working")], &[looping("l", "p", "running")]), (1, 1));
        // A loop with no pane is a row of its own; two such loops are two.
        assert_eq!(counts(&ids, &[], &[], &[looping("a", "", "running"), looping("b", "", "paused")]), (2, 1));
        // MC-567: each row names what it counts as, by that thing's own id, the waiting ones first.
        let named: Vec<_> = widget_rows(&ids, &[pane("a", "running", 0), pane("p", "running", 0)], &[], &[looping("l", "p", "paused")]);
        assert_eq!(named.iter().map(|r| (r.kind, r.id.as_str(), r.waiting)).collect::<Vec<_>>(), [('l', "l", true), ('s', "a", false)]);
        // A sleeping or idle bot whose pane is quiet is no task; another workspace's bot neither.
        let quiet = [pane("p", "idle", 0)];
        let elsewhere = CountedBot { id: "q", workspace_id: Some("other"), state: "needsYou" };
        assert_eq!(counts(&ids, &quiet, &[bot("p", "asleep"), elsewhere], &[]), (0, 0));
    }

    // The states the push compares are the words `GET /m1/loops` sends.
    #[test]
    fn a_loop_state_reads_as_the_phone_is_sent_it() {
        use LoopState::*;
        for state in [Draft, Running, Paused, Passed, Failed, Stopped] {
            assert_eq!(serde_json::to_value(state).unwrap(), loop_state(state));
        }
    }

    #[test]
    fn glance_sums_each_models_cost_and_the_last_seven_days_in_whole_cents() {
        let allowed = HashSet::from(["shared"]);
        let mut rows = vec![record("shared", "claude", "Opus", 100), record("shared", "claude", "Opus", 50)];
        rows[0].cost_usd = 1.234;
        rows[1].cost_usd = 2.0;
        // A run the agent priced but counted no tokens for still costs money.
        let mut priced = record("shared", "codex", "gpt-6.3", 0);
        priced.cost_usd = 0.5;
        rows.push(priced);
        let mut hidden = record("hidden", "claude", "Opus", 10);
        hidden.cost_usd = 99.0;
        rows.push(hidden);
        let mut earlier = record("shared", "claude", "Opus", 10);
        earlier.day = "2026-12-10".into();
        earlier.cost_usd = 4.0;
        rows.push(earlier);
        let mut too_old = record("shared", "claude", "Opus", 10);
        too_old.day = "2026-12-08".into();
        too_old.cost_usd = 7.0;
        rows.push(too_old);
        let models = grouped_tokens(&rows, "2026-12-15", &allowed);
        assert_eq!(models[0], ModelUsage { provider: "claude".into(), model: "Opus".into(), tokens: 150, cost_usd: 3.23 });
        assert_eq!(models[1].cost_usd, 0.5);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let week = crate::usage_report::week_cost_of(&rows, today, &allowed);
        assert_eq!(week, vec![0.0, 4.0, 0.0, 0.0, 0.0, 0.0, 3.73]);
        // MC-431: a computer that shares nothing still sends its seven zero days, so the phone does not read it as an older
        // host and hide every other computer's cost.
        let none = crate::usage_report::week_cost_of(&rows, today, &HashSet::new());
        assert!(none.len() == WEEK_DAYS && none.iter().all(|usd| *usd == 0.0));
    }

    #[test]
    fn glance_cache_is_keyed_by_day_and_the_exact_visible_set_and_invalidates_on_append() {
        let mut totals = DailyTokens::default();
        let mut rows = vec![record("shared", "codex", "gpt-6.3", 100), record("hidden", "codex", "gpt-6.3", 800)];
        let a = HashSet::from(["shared"]);
        let b = HashSet::from(["hidden"]);
        let day = "2026-12-15";
        assert_eq!(totals.for_scope(&rows, day, &a)[0].tokens, 100);
        assert_eq!(totals.for_scope(&rows, day, &b)[0].tokens, 800);
        assert_eq!(totals.for_scope(&rows, day, &a)[0].tokens, 100);
        assert!(totals.for_scope(&rows, day, &HashSet::new()).is_empty());
        rows.push(record("shared", "codex", "gpt-6.3", 99));
        assert_eq!(totals.for_scope(&rows, day, &a)[0].tokens, 199);
        assert!(totals.for_scope(&rows, "2026-12-16", &a).is_empty());
    }

    #[test]
    fn glance_sums_only_current_local_authorized_records_once() {
        let mut snapshot = AppSnapshot::default();
        for id in ["shared", "hidden", "mirror"] {
            snapshot.workspaces_mut().push(Workspace {
                id: Some(id.into()),
                remote: (id == "mirror").then(|| RemoteWorkspaceReference {
                    host_name: None,
                    connection_id: Some("peer".into()),
                    workspace_id: Some("far".into()),
                    version: 2,
                    mirror: true,
                }),
                ..Workspace::default()
            });
        }
        let mut rows = vec![
            record("shared", "codex", "GPT-6.3", 70_000),
            record("shared", "codex", "GPT-6.3", 2_000),
            record("shared", "claude", "Sonnet", 39_000),
            record("shared", "gemini", "Gemini Pro", 17_000),
            record("shared", "codex", "GPT-6.3", -5),
            record("hidden", "codex", "private", 1000),
            record("mirror", "claude", "remote", 7000),
            record("deleted", "claude", "gone", 123),
        ];
        let mut yesterday = rows[0].clone();
        yesterday.day = "2026-12-14".into();
        rows.push(yesterday);
        let allowed = ["shared".into(), "deleted".into(), "mirror".into()];
        let totals = grouped_tokens(&rows, "2026-12-15", &scope(&snapshot, Some(&allowed)));
        assert_eq!(totals.iter().map(|m| m.tokens).collect::<Vec<_>>(), [72000, 39000, 17000]);
        assert_eq!(totals.iter().map(|m| m.tokens).sum::<i64>(), 128000);
        assert_eq!(grouped_tokens(&rows, "2026-12-15", &scope(&snapshot, None)).iter().map(|m| m.tokens).sum::<i64>(), 129000);
        assert!(grouped_tokens(&rows, "2026-12-15", &scope(&snapshot, Some(&[]))).is_empty());
        assert!(grouped_tokens(&rows, "2026-12-16", &scope(&snapshot, None)).is_empty());
    }

    #[test]
    fn glance_keeps_model_totals_without_exporting_unsafe_aliases_or_an_unbounded_ledger() {
        let allowed = HashSet::from(["shared"]);
        let fake_key = format!("sk-proj-{}", "x".repeat(38));
        let bad = [
            "",
            "someone@example.test",
            "/Users/young/hidden",
            "../../folder",
            r"C:\hidden",
            "line\nbreak",
            "http://elsewhere",
            "alias/",
            "a//b",
            "0123456789abcdef0123456789abcdef",
            "provider/01234567-89ab-cdef-0123-456789abcdef",
            &fake_key,
            "Bearer abcdefghijklmnopqrstuv1234567890",
        ];
        assert!(model_label("openai/gpt-6.3"));
        assert!(valid_period("5h"));
        assert!(!valid_period("05h"));
        let mut rows: Vec<_> = bad.iter().map(|name| record("shared", "codex", name, 50)).collect();
        let totals = grouped_tokens(&rows, "2026-12-15", &allowed);
        assert_eq!(
            totals,
            vec![ModelUsage { provider: "codex".into(), model: "codex".into(), tokens: bad.len() as i64 * 50, cost_usd: 0.0 }]
        );
        rows.extend((0..300).map(|idx| record("shared", "codex", &format!("test-{idx}"), 2)));
        let projected = grouped_tokens(&rows, "2026-12-15", &allowed);
        assert!(projected.len() <= MAX_MODELS);
        assert_eq!(projected.iter().map(|r| r.tokens).sum::<i64>(), 600 + bad.len() as i64 * 50);
    }

    #[test]
    fn glance_keeps_real_zero_and_the_latest_group_but_never_transmits_account_data() {
        let mut first = AccountUsageSnapshot::new("claude");
        first.status = "available".into();
        first.fetched_at = Some("2026-12-15T06:00:00Z".into());
        first.account_label = Some("private@example.test".into());
        first.detail = "not-for-export".into();
        first.plan = Some("paid-plan".into());
        first.windows = vec![
            AccountUsageWindow::new("session", 10.0),
            AccountUsageWindow::new("weekly", 0.0),
            AccountUsageWindow::new("seven_day_Sonnet", 66.0),
            AccountUsageWindow::new("session@private", 91.0),
            AccountUsageWindow::new("spend_limit", 99.0),
            AccountUsageWindow::new("daily", f64::NAN),
            AccountUsageWindow::new("weekly@gemini", 113.0),
        ];
        let mut more = first.clone();
        more.fetched_at = Some("2026-12-15T07:00:00Z".into());
        more.windows[0].used_percent = 72.0;
        more.windows[0].resets_at = Some("2026-12-15T09:00:00Z".into());
        let rows = quota_rows([more, first.clone()]);
        assert_eq!(rows.len(), 3);
        let five = rows.iter().find(|q| q.period == "5h").unwrap();
        assert_eq!(five.used_percent, 72.0);
        assert!(five.resets_at.is_some_and(|reset| reset > five.measured_at));
        assert!(rows.iter().any(|q| q.period == "7d" && q.group == "Sonnet" && q.used_percent == 66.0));
        assert!(rows.iter().any(|q| q.period == "7d" && q.used_percent == 0.0));
        let wire = serde_json::to_string(&rows).unwrap();
        for secret in ["private", "@", "not-for-export", "paid-plan", "spend_limit"] {
            assert!(!wire.contains(secret));
        }
        first.status = "stale".into();
        assert!(quota_rows([first]).is_empty());
    }

    #[test]
    fn glance_remote_payload_expires_and_cannot_smuggle_a_private_quota() {
        let now = Local::now();
        let data = json!({"version":1,"day":now.date_naive().to_string(),"timeZone":"Asia/Seoul","todayUntil":day_end(now),
            "measuredAt":now.timestamp_millis(),"quotaState":"shared","models":[{"provider":"codex","model":"GPT-6.3","tokens":72000}],
            "quotas":[{"provider":"codex","group":"codex","period":"5h","usedPercent":0.0,"measuredAt":now.timestamp_millis()}]});
        assert!(peer(data.clone(), now.timestamp_millis()).is_some());
        assert!(peer(data.clone(), day_end(now)).is_none());
        for (field, bad) in [
            ("quotaState", json!("private")),
            ("version", json!(8)),
            ("day", json!("bad day")),
            ("todayUntil", json!(i64::MAX)),
            ("timeZone", json!("bogus\nzone")),
            ("models", json!([data["models"][0], data["models"][0]])),
            ("models", json!([{"provider":"codex","model":"GPT-6.3","tokens":1,"costUsd":-1.0}])),
            ("weekCostUsd", json!([1.0, 2.0])),
            ("weekCostUsd", json!([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1e12])),
        ] {
            let mut invalid = data.clone();
            invalid[field] = bad;
            assert!(peer(invalid, now.timestamp_millis()).is_none(), "{field}");
        }
    }
}
