//! MC-421. One activity per original pane, including loops and standalone bots. A disconnected
//! mirror can keep its panes for later reconnection, so never use the snapshot alone as authority.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Local, Utc};
use mighty_companion::preview::{Activity, Preview, Quota};
use mighty_core::{locale::Locale, model::AppSnapshot, model_label::provider_label, time::DateTimeOffset};
use mighty_delegation::loops::LoopState;
use mighty_remote::remote::mirror::support::client_id;

use crate::glance::{self, GlanceUsage};
use crate::host::Host;

const STALE: i64 = 15 * 60_000;
const EXPIRED: i64 = 60 * 60_000;

/// Only the host holds these identities. The native hit carries a row number and the key of the view it saw.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Target {
    pane: String,
    workspace: String,
    connection: String,
    loop_id: Option<String>,
}

impl Target {
    fn available(&self, host: &Host) -> bool {
        if !self.connection.is_empty() && !glance::live(&self.connection) {
            return false;
        }
        let snapshot = host.view().snapshot.clone();
        let (sources, _) = sources(host, false);
        activities(host, &snapshot, &sources, false, &[]).iter().any(|t| t.target == *self)
    }

    fn event(&self, snapshot: &AppSnapshot) -> Option<serde_json::Value> {
        let workspace = snapshot.workspace(&self.workspace)?;
        if workspace.remote.as_ref().and_then(|remote| remote.connection_id.as_deref()).unwrap_or_default() != self.connection {
            return None;
        }
        if let Some(pane) = snapshot.session(&self.pane) {
            if pane.kind() != "claude"
                || pane.workspace_id() != self.workspace
                || pane.mirror.as_ref().map_or("", |m| &m.connection_id) != self.connection
            {
                return None;
            }
        } else if self.loop_id.is_none() {
            return None;
        }
        Some(match &self.loop_id {
            Some(id) => serde_json::json!({"kind":"select","paneId":self.pane,"connectionId":self.connection,"loopId":id}),
            None => serde_json::json!({"kind":"select","paneId":self.pane}),
        })
    }

    pub(super) async fn activate(&self, host: &Arc<Host>, companion: &super::CompanionApp, key: &str) -> bool {
        let starting = !host.view().ready;
        if !self.available(host) || !companion.open_main_for(host, key).await || (starting && !self.available(host)) {
            return false;
        }
        let mut view = host.view();
        if !view.ready || view.dialog_open || companion.state().card_key.as_deref() != Some(key) {
            return false;
        }
        let Some(event) = self.event(&view.snapshot) else { return false };
        if view.snapshot.session(&self.pane).is_some() && crate::frame::select_session(&mut view, &self.pane).is_err() {
            return false;
        }
        host.push(&view, "select", event.to_string());
        true
    }
}

struct Source {
    id: String,
    label: String,
    usage: Option<GlanceUsage>,
}

struct Loop {
    id: String,
    workspace: String,
    connection: String,
    paused: bool,
    stamp: i64,
}

struct Task {
    target: Target,
    title: String,
    detail: String,
    waiting: bool,
    stamp: i64,
    opens: bool,
}

fn at(value: Option<&str>) -> i64 {
    value.and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map_or(0, |d| d.timestamp_millis())
}

/// Names are optional, even when enabled. Never display a path, URL, multiline prompt or account identifier.
pub(super) fn short(value: &str) -> Option<String> {
    let name = value.trim();
    if name.is_empty()
        || name.len() > 512
        || name.contains(['/', '\\', '@', '=', ':'])
        || name.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    if name.split_whitespace().any(|word| word.is_ascii() && word.len() >= 28)
        || mighty_core::shared_memory::sanitize_secrets_in_words(name).1 != 0
        || mighty_remote::push::progress::redact_preview_extras(name) != name
    {
        return None;
    }
    Some(name.chars().take(56).collect())
}

fn sources(host: &Host, details: bool) -> (Vec<Source>, usize) {
    let mut sources =
        vec![Source { id: String::new(), label: host.locale.get("companion.preview.here"), usage: Some(glance::local(host)) }];
    let remote = glance::remote(host);
    let total = 1 + remote.len();
    for (i, (id, usage)) in remote.into_iter().enumerate() {
        if !glance::live(&id) {
            continue;
        }
        let name = if details {
            crate::mirror::desk().and_then(|d| d.client().connection(&id)).and_then(|c| c.host_name).and_then(|n| short(&n))
        } else {
            None
        };
        let label = name.unwrap_or_else(|| host.locale.get_with("companion.preview.computer", &[("count", &(i + 1).to_string())]));
        sources.push(Source { id, label, usage });
    }
    (sources, total)
}

/// Assign every remote loop the same client-side pane id as its mirrored conversation.
fn loops(host: &Host, snapshot: &AppSnapshot, sources: &[Source]) -> HashMap<String, Loop> {
    let mut by_pane = HashMap::new();
    crate::loops::with_list_snapshot(host, |enabled, records| {
        if !enabled {
            return;
        }
        for r in records {
            if !matches!(r.state, LoopState::Running | LoopState::Paused)
                || r.finished_at.is_some()
                || !snapshot.workspace(&r.workspace_id).is_some_and(|w| w.remote.is_none())
                || r.pane_id.is_empty()
            {
                continue;
            }
            by_pane.insert(
                r.pane_id.clone(),
                Loop {
                    id: r.id.clone(),
                    workspace: r.workspace_id.clone(),
                    connection: String::new(),
                    paused: r.state == LoopState::Paused,
                    stamp: at(r.active_at.as_deref().or(r.started_at.as_deref())),
                },
            );
        }
    });
    let Some(desk) = crate::mirror::desk() else { return by_pane };
    for group in desk.remote_loops() {
        let connection = &group.connection_id;
        if !group.live || !group.loops.enabled || group.loops.error.is_some() || !sources.iter().any(|s| &s.id == connection) {
            continue;
        }
        for row in &group.loops.loops {
            let text = |key: &str| row.get(key).and_then(serde_json::Value::as_str);
            let Some(pane) = text("paneId").filter(|p| !p.is_empty()) else { continue };
            let Some(id) = text("id") else { continue };
            let Some(workspace) = text("workspaceId") else { continue };
            let workspace = client_id(connection, workspace);
            if !snapshot.workspace(&workspace).is_some_and(|w| w.remote.as_ref().and_then(|r| r.connection_id.as_ref()) == Some(connection))
            {
                continue;
            }
            if !matches!(text("state"), Some("paused" | "running")) || text("finishedAt").is_some() {
                continue;
            }
            by_pane.insert(
                client_id(connection, pane),
                Loop {
                    id: id.to_string(),
                    workspace,
                    connection: connection.clone(),
                    paused: text("state") == Some("paused"),
                    stamp: at(text("activeAt").or(text("startedAt"))),
                },
            );
        }
    }
    by_pane
}

/// Who does a task: only explicit pane names and bot handles, never an auto title or a loop goal (those are prompts), just as on the
/// phone's home screen. What the task does, prompt words included, is [`doing`]'s, under the same opt-in.
fn task_name(pane: &mighty_core::model::RunSession, handle: Option<&str>, details: bool) -> Option<String> {
    if !details {
        return None;
    }
    // A delegated child is titled from its task text and marked fixed (mighty-delegation `adding_child`), and a usage-limit
    // continuation keeps its source's title with the provider added (`usage_limit`): both are prompts, not names.
    let child = pane.parent_session_id.as_deref().is_some_and(|parent| !parent.is_empty());
    let prompt_titled = child || pane.continued_from.is_some();
    let fixed = (pane.title_mode.as_deref() == Some(mighty_core::rename::FIXED) && !prompt_titled).then(|| pane.title());
    short(handle.or(fixed)?)
}

/// MC-457: what a task does, the row's title once names are opted in (`task_name`'s rule, widened at the user's request): its newest
/// request's step in progress, else the pane's title unless that is only its name, else the card's "지금" line. A step or a title is
/// the user's own words, so the same filter as every other name applies, and a line it refuses falls through to the next.
fn doing(pane: &mighty_core::model::RunSession, name: Option<&str>, locale: &Locale) -> Option<String> {
    let progress = mighty_companion::progress::CompanionProgress::newest(pane.graph_runs(), 0, DateTimeOffset::now(), locale);
    let progress = progress.as_ref();
    progress
        .and_then(|p| p.current_step())
        .and_then(short)
        .or_else(|| short(pane.title()).filter(|t| Some(t.as_str()) != name))
        .or_else(|| progress?.now.as_ref().and_then(|line| short(&line.text)))
}

fn activities(host: &Host, snapshot: &AppSnapshot, sources: &[Source], details: bool, requests: &[String]) -> Vec<Task> {
    let loops = loops(host, snapshot, sources);
    let desk = crate::mirror::desk();
    let now = DateTimeOffset::now();
    let mut tasks = vec![];
    for pane in snapshot.sessions().iter().filter(|p| p.kind() == "claude") {
        let connection = pane.mirror.as_ref().map_or("", |m| &m.connection_id);
        let Some(source) = sources.iter().find(|s| s.id == connection) else { continue };
        let Some(workspace) = snapshot.workspace(pane.workspace_id()) else { continue };
        if workspace.remote.is_some() != pane.mirror.is_some() {
            continue;
        }
        let mirror = pane.mirror.as_ref().and_then(|_| desk.as_ref()?.counts(pane.id()));
        let task_loop = loops.get(pane.id()).filter(|l| l.workspace == pane.workspace_id() && l.connection == connection);
        let bot = pane.bot.as_ref().map(|b| &b.handle).or_else(|| mirror.as_ref()?.bot.as_ref());
        let mut waiting = requests.iter().any(|id| id == pane.id()) || mirror.as_ref().is_some_and(|c| c.pending > 0);
        let mut running = pane.status() == "running";
        let mut stamp = at(pane.logs().last().and_then(|l| l.timestamp.as_deref()).or(pane.created_at.as_deref()));
        let (kind, handle) = if let Some(task) = task_loop {
            waiting |= task.paused;
            running = !task.paused;
            stamp = stamp.max(task.stamp);
            ("companion.preview.loop", None)
        } else if let Some(handle) = bot {
            if let Some(b) = &pane.bot {
                let facts = crate::phone_bots::facts(host, snapshot, pane.id(), now);
                let status = crate::phone_bots::state_of(b.asleep == Some(true), facts.as_ref());
                waiting |= status == "needsYou";
                running |= status == "working";
            }
            ("companion.preview.bot", Some(handle.as_str()))
        } else {
            ("companion.preview.chat", None)
        };
        if !waiting && !running {
            continue;
        }
        let target = Target {
            pane: pane.id().into(),
            workspace: pane.workspace_id().into(),
            connection: connection.into(),
            loop_id: task_loop.map(|l| l.id.clone()),
        };
        let kind = host.locale.get(kind);
        // A loop's pane is titled from its goal (`loop.host.bot.title`, fixed by `automation_pane`): the loop row never uses it.
        let named = if task_loop.is_some() { None } else { task_name(pane, handle, details) };
        let provider = provider_label(pane.provider());
        // MC-457: the row says what the task does; who does it (the name and its kind) moves to the line under it.
        let doing = if details { doing(pane, named.as_deref(), &host.locale) } else { None };
        let (title, detail) = match (doing, named) {
            (Some(doing), Some(name)) => (doing, format!("{name} · {kind} · {} · {provider}", source.label)),
            (Some(doing), None) => (doing, format!("{kind} · {} · {provider}", source.label)),
            (None, Some(name)) => (name, format!("{} · {kind} · {provider}", source.label)),
            (None, None) => (kind, format!("{} · {provider}", source.label)),
        };
        tasks.push(Task { target, title, detail, waiting, stamp, opens: true });
    }
    // Paused loops survive the closure of their pane. Open the loop detail directly in that case.
    for (pane, task) in loops {
        if snapshot.session(&pane).is_some() {
            continue;
        }
        let Some(source) = sources.iter().find(|s| s.id == task.connection) else { continue };
        let target = Target { pane, workspace: task.workspace, connection: task.connection, loop_id: Some(task.id) };
        let title = host.locale.get("companion.preview.loop");
        tasks.push(Task { target, title, detail: source.label.clone(), waiting: task.paused, stamp: task.stamp, opens: true });
    }
    tasks
}

fn time(ms: i64, format: &str) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms).map(|t| t.with_timezone(&Local).format(format).to_string()).unwrap_or_else(|| "–".into())
}

fn tokens(n: i64, locale: &Locale) -> String {
    let units: &[(i64, &str)] = if locale.language() == "en" {
        &[
            (1_000_000_000, "companion.preview.unitLarge"),
            (1_000_000, "companion.preview.unitMedium"),
            (1_000, "companion.preview.unitSmall"),
        ]
    } else {
        &[(100_000_000, "companion.preview.unitLarge"), (10_000, "companion.preview.unitMedium")]
    };
    let Some(mut index) = units.iter().position(|(unit, _)| n >= *unit) else { return n.to_string() };
    let one_decimal = |unit: i64| format!("{:.1}", n as f64 / unit as f64);
    // Rounding can reach the next unit: 999,999 is "1M", not "1000K".
    if index > 0 && one_decimal(units[index].0).parse::<f64>().is_ok_and(|v| v * units[index].0 as f64 >= units[index - 1].0 as f64) {
        index -= 1;
    }
    let (unit, key) = units[index];
    let suffix = locale.get(key);
    let rounded = one_decimal(unit);
    format!("{}{suffix}", rounded.trim_end_matches(".0"))
}

fn limits(locale: &Locale, sources: &[Source], now: i64, data: &mut Preview) {
    let mut rows = vec![];
    let mut stale = false;
    let mut private = false;
    let mut unavailable = false;
    for source in sources {
        let Some(usage) = &source.usage else {
            unavailable = true;
            continue;
        };
        private |= usage.quota_state == "private";
        unavailable |= usage.quota_state == "unavailable";
        if usage.quota_state != "shared" {
            continue;
        }
        let mut latest = BTreeMap::new();
        for q in &usage.quotas {
            let key = (&q.provider, &q.group, &q.period);
            if latest.get(&key).is_none_or(|prev: &&glance::Quota| prev.measured_at < q.measured_at) {
                latest.insert(key, q);
            }
        }
        for q in latest.into_values() {
            let expired = q.resets_at.is_some_and(|t| t <= now) || now.saturating_sub(q.measured_at) >= EXPIRED;
            let older = !expired && now.saturating_sub(q.measured_at) >= STALE;
            stale |= older;
            let provider = provider_label(&q.provider);
            let group = if q.group == q.provider { provider } else { &q.group };
            let title = format!("{group} {}", q.period);
            let stamp = time(q.measured_at, "%H:%M");
            let check = locale.get_with(if older { "companion.preview.old" } else { "companion.preview.measured" }, &[("time", &stamp)]);
            let reset = if expired {
                locale.get("companion.preview.expired")
            } else if let Some(reset) = q.resets_at {
                locale.get_with("companion.preview.resets", &[("time", &time(reset, "%m/%d %H:%M"))])
            } else {
                String::new()
            };
            let detail = [source.label.as_str(), &check, &reset].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let used = (!expired).then_some(q.used_percent.round().clamp(0.0, 100.0) as u8);
            rows.push((provider, q.period == "5h", Quota { title, detail, used }));
        }
    }
    // Keep each source's limits independent. Prefer two different providers in the two summary slots.
    rows.sort_by_key(|(_, short, q)| (q.used.is_none(), !short, Reverse(q.used)));
    if let Some(index) = rows.iter().position(|(p, _, q)| *p != rows[0].0 && q.used.is_some()) {
        rows.swap(1, index);
    }
    data.quotas = rows.into_iter().map(|(_, _, q)| q).collect();
    data.quota_note = locale.get(if !data.quotas.is_empty() && data.quotas.iter().all(|q| q.used.is_none()) {
        "companion.preview.expired"
    } else if stale {
        "companion.preview.stale"
    } else if private {
        if data.quotas.is_empty() { "companion.preview.private" } else { "companion.preview.somePrivate" }
    } else if unavailable || data.quotas.is_empty() {
        if data.quotas.is_empty() { "companion.preview.unavailable" } else { "companion.preview.someUnavailable" }
    } else {
        "companion.preview.used"
    });
}

/// Keep combined amounts in the range the mobile clients can represent exactly.
fn total_tokens<'a>(mut rows: impl Iterator<Item = &'a glance::ModelUsage>) -> Option<i64> {
    rows.try_fold(0i64, |total, row| total.checked_add(row.tokens)).filter(|n| (0..=9_007_199_254_740_991).contains(n))
}

fn project(locale: &Locale, mut tasks: Vec<Task>, sources: &[Source], total: usize, now: i64) -> (Preview, Vec<Target>) {
    let mut data = Preview {
        available: !sources.is_empty(),
        connected: locale.get_with("companion.preview.connected", &[("live", &sources.len().to_string()), ("total", &total.to_string())]),
        checked: time(now, "%H:%M"),
        ..Preview::default()
    };
    tasks.sort_by_key(|t| (!t.waiting, if t.waiting { t.stamp } else { t.stamp.saturating_neg() }));
    let mut targets = vec![];
    let mut seen = HashSet::new();
    for task in tasks {
        if !sources.iter().any(|s| s.id == task.target.connection)
            || !seen.insert((task.target.connection.clone(), task.target.pane.clone()))
        {
            continue;
        }
        targets.push(task.target);
        data.tasks.push(Activity { title: task.title, detail: task.detail, waiting: task.waiting, opens: task.opens });
    }
    // Match the phone's combinedTokens. Only disconnected hosts can be omitted from the
    // total. A live but unsupported/expired host or a different calendar requires a per-host view.
    let valid = |u: &&GlanceUsage| u.today_until > now && now.saturating_sub(u.measured_at) < EXPIRED;
    let current = sources.iter().filter_map(|s| s.usage.as_ref()).filter(valid).collect::<Vec<_>>();
    let missing = current.len() != sources.len();
    let different = current.windows(2).any(|pair| pair[0].day != pair[1].day || pair[0].time_zone != pair[1].time_zone);
    let stale = current.iter().any(|u| now.saturating_sub(u.measured_at) >= STALE);
    let combined = total_tokens(current.iter().flat_map(|u| &u.models));
    let mut notes = vec![];
    if sources.len() < total && data.available {
        notes.push(locale.get("companion.preview.partial"));
    }
    if missing || combined.is_none() {
        notes.push(locale.get(if current.is_empty() { "companion.preview.unavailable" } else { "companion.preview.someUnavailable" }));
    }
    if different {
        notes.push(locale.get("companion.preview.separate"));
    }
    if let Some(count) = combined.filter(|_| !current.is_empty() && !missing && !different) {
        let mut amounts: BTreeMap<(&str, &str), i64> = BTreeMap::new();
        for usage in current {
            for row in &usage.models {
                let sum = amounts.entry((&row.provider, &row.model)).or_default();
                *sum = sum.saturating_add(row.tokens);
            }
        }
        data.tokens = tokens(count, locale);
        let mut amounts: Vec<_> = amounts.into_iter().collect();
        amounts.sort_by_key(|(_, amount)| Reverse(*amount));
        data.models = amounts
            .into_iter()
            .map(|((provider, model), amount)| {
                let label = if provider == model {
                    provider_label(provider).to_string()
                } else {
                    mighty_core::model_label::format(model).unwrap_or_else(|| model.to_string())
                };
                (label, tokens(amount, locale))
            })
            .collect();
    } else {
        data.tokens = "–".into();
        for source in sources {
            if let Some(usage) = source.usage.as_ref().filter(valid) {
                let title = format!("{} · {} ({})", source.label, usage.day, usage.time_zone);
                let count = total_tokens(usage.models.iter()).map(|n| tokens(n, locale)).unwrap_or_else(|| "–".into());
                data.separate.push((title, count));
            } else {
                data.separate.push((source.label.clone(), "–".into()));
            }
        }
    }
    if stale {
        notes.push(locale.get("companion.preview.stale"));
    }
    data.note = notes.join(" · ");
    limits(locale, sources, now, &mut data);
    (data, targets)
}

pub(super) fn read(host: &Host, snapshot: &AppSnapshot, details: bool, requests: &[String]) -> (Preview, Vec<Target>) {
    let (sources, total) = sources(host, details);
    let tasks = activities(host, snapshot, &sources, details, requests);
    project(&host.locale, tasks, &sources, total, Utc::now().timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_792_500_000_000;

    fn source(id: &str, rows: &[(&str, i64)], limit: f64) -> Source {
        let models = rows
            .iter()
            .map(|(model, tokens)| glance::ModelUsage { provider: "claude".into(), model: (*model).into(), tokens: *tokens, cost_usd: 0.0 })
            .collect();
        let provider = if id == "one" { "codex" } else { "claude" };
        Source {
            id: id.into(),
            label: id.into(),
            usage: Some(GlanceUsage {
                version: 1,
                day: "2026-12-15".into(),
                time_zone: "Asia/Seoul".into(),
                today_until: NOW + 3_600_000,
                measured_at: NOW,
                models,
                quota_state: "shared".into(),
                quotas: vec![glance::Quota {
                    provider: provider.into(),
                    group: provider.into(),
                    period: "5h".into(),
                    used_percent: limit,
                    measured_at: NOW,
                    resets_at: Some(NOW + 3_000_000),
                }],
                week_cost_usd: vec![],
            }),
        }
    }

    fn task(host: &str, pane: &str, stamp: i64, waiting: bool) -> Task {
        let target = Target { pane: pane.into(), connection: host.into(), workspace: "work".into(), loop_id: None };
        Task { target, title: pane.into(), detail: "Agent".into(), stamp, waiting, opens: true }
    }

    #[test]
    fn the_full_list_counts_each_original_once_with_attention_first_and_matching_calendars_only() {
        let locale = Locale::new("ko");
        let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../../contracts/fixtures/glance-v1.json")).unwrap();
        let now = fixture["now"].as_i64().unwrap();
        let sources = ["one", "two"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| Source {
                id: id.into(),
                label: id.into(),
                usage: Some(serde_json::from_value(fixture["sources"][i].clone()).unwrap()),
            })
            .collect::<Vec<_>>();
        let tasks = vec![
            task("one", "p1", 40, false),
            task("one", "p2", 20, false),
            task("two", "p1", 30, false),
            task("two", "p3", 33, true),
            task("two", "p3", 90, false),
            task("two", "p4", 25, false),
            task("disconnected", "p5", 90, true),
        ];
        let (data, ids) = project(&locale, tasks, &sources, 2, now);
        assert_eq!(data.tasks.len(), 5);
        assert_eq!(data.tasks.iter().filter(|t| t.waiting).count(), 1);
        assert_eq!(ids.iter().map(|t| t.pane.as_str()).collect::<Vec<_>>(), ["p3", "p1", "p1", "p4", "p2"]);
        assert_eq!(data.tokens, format!("12.8{}", locale.get("companion.preview.unitMedium")));
        assert_eq!(data.models.len(), 3);
        let unit = locale.get("companion.preview.unitMedium");
        assert_eq!(data.models[0], ("GPT-6.3".into(), format!("7.2{unit}")));
        assert_eq!(data.models[1], ("Sonnet".into(), format!("3.9{unit}")));
        assert_eq!(data.models[2].1, format!("1.7{unit}"));
        assert_eq!(data.quotas.iter().filter_map(|q| q.used).collect::<Vec<_>>(), [72, 86]);
        assert_eq!(data.note, "");
        assert_eq!(tokens(128_000, &Locale::new("en")), "128K");
        let en = Locale::new("en");
        assert_eq!(tokens(999, &en), "999");
        assert_eq!(tokens(950_000, &en), format!("950{}", en.get("companion.preview.unitSmall")));
        assert_eq!(tokens(999_999, &en), format!("1{}", en.get("companion.preview.unitMedium")));
        assert_eq!(tokens(999_999_999, &en), format!("1{}", en.get("companion.preview.unitLarge")));
        let ko = Locale::new("ko");
        assert_eq!(tokens(9_999, &ko), "9999");
        assert_eq!(tokens(99_999_999, &ko), format!("1{}", ko.get("companion.preview.unitLarge")));
    }

    #[test]
    fn a_missing_or_disconnected_source_cannot_turn_unknown_into_zero_or_leak_old_data() {
        let locale = Locale::new("en");
        let connected = vec![Source { id: "old".into(), label: "old".into(), usage: None }];
        let (data, _) = project(&locale, vec![task("old", "open", 1, false)], &connected, 2, NOW);
        assert_eq!(data.tasks.len(), 1);
        assert!(data.available && !data.note.is_empty());
        assert_eq!(data.tokens, "–");
        let (data, _) = project(&locale, vec![task("old", "stale", 1, false)], &[], 2, NOW);
        assert!(!data.available && data.tasks.is_empty() && data.quotas.is_empty());
        assert_eq!(data.tokens, "–");
        let zero = vec![source("one", &[], 0.0)];
        let (data, _) = project(&locale, vec![], &zero, 1, NOW);
        assert_eq!(data.tokens, "0");
        assert_eq!(data.quotas[0].used, Some(0));
    }

    #[test]
    fn an_old_connected_host_prevents_a_partial_total_while_a_disconnected_host_does_not() {
        let l = Locale::new("en");
        let sources = [source("one", &[("A", 600)], 12.0), Source { id: "old".into(), label: "old".into(), usage: None }];
        let (data, _) = project(&l, vec![], &sources, 2, NOW);
        assert_eq!(data.tokens, "–");
        assert!(data.models.is_empty());
        assert_eq!(data.separate[0].1, "600");
        assert_eq!(data.separate[1], ("old".into(), "–".into()));
        let (data, _) = project(&l, vec![], &sources[..1], 2, NOW);
        assert_eq!(data.tokens, "600");
        assert_eq!(data.models.len(), 1);
        assert_eq!(data.note, l.get("companion.preview.partial"));
        assert!(data.separate.is_empty());
    }

    #[test]
    fn combined_tokens_stay_within_the_shared_integer_range() {
        let sources = [source("one", &[("A", 9_007_199_254_740_991)], 12.0), source("two", &[("B", 1)], 23.0)];
        let (data, _) = project(&Locale::new("en"), vec![], &sources, 2, NOW);
        assert_eq!(data.tokens, "–");
        assert!(data.models.is_empty());
        assert_eq!(data.separate[1].1, "1");
    }

    #[test]
    fn midnight_time_zones_share_revocation_and_quota_expiration() {
        let l = Locale::new("en");
        let mut sources = [source("one", &[("A", 600)], 91.0), source("two", &[("B", 400)], 23.0)];
        let other = sources[1].usage.as_mut().unwrap();
        other.time_zone = "UTC".into();
        other.quotas[0].resets_at = Some(NOW);
        let (data, _) = project(&l, vec![], &sources, 2, NOW);
        assert_eq!(data.tokens, "–");
        assert!(data.models.is_empty());
        assert_eq!(data.separate[0].1, "600");
        assert_eq!(data.separate[1].1, "400");
        assert_eq!(data.quotas[1].used, None);
        let other = sources[1].usage.as_mut().unwrap();
        other.quota_state = "private".into();
        other.quotas.clear();
        other.today_until = NOW;
        let (data, _) = project(&l, vec![], &sources, 2, NOW);
        assert_eq!(data.tokens, "–");
        assert!(!data.note.is_empty());
        assert_eq!(data.separate[0].1, "600");
        assert_eq!(data.separate[1].1, "–");
        assert_eq!(data.quotas.len(), 1);
        assert_eq!(data.quota_note, l.get("companion.preview.somePrivate"));
        let first = sources[0].usage.as_mut().unwrap();
        first.quotas[0].measured_at = NOW - STALE;
        let mut duplicate = first.quotas[0].clone();
        duplicate.measured_at -= 10;
        duplicate.used_percent = 55.;
        first.quotas.push(duplicate);
        let (data, _) = project(&l, vec![], &sources, 2, NOW);
        assert_eq!(data.quotas.len(), 1);
        assert_eq!(data.quotas[0].used, Some(91));
        assert_eq!(data.quota_note, l.get("companion.preview.stale"));
        let (data, _) = project(&l, vec![], &sources, 2, NOW + EXPIRED - STALE);
        assert_eq!(data.quotas[0].used, None);
    }

    #[test]
    fn delayed_navigation_rechecks_pane_workspace_and_computer_but_permits_a_paused_loop_without_a_pane() {
        use mighty_core::model::{RunSession, Workspace};
        let target = task("", "pane", 1, false).target;
        let mut snapshot = AppSnapshot {
            workspaces: Some(vec![Workspace { id: Some("work".into()), ..Default::default() }]),
            sessions: Some(vec![Arc::new(RunSession { id: Some("pane".into()), workspace_id: Some("work".into()), ..Default::default() })]),
            ..Default::default()
        };
        assert_eq!(target.event(&snapshot), Some(serde_json::json!({"kind":"select","paneId":"pane"})));
        assert!(Target { connection: "another".into(), ..target.clone() }.event(&snapshot).is_none());
        Arc::make_mut(&mut snapshot.sessions.as_mut().unwrap()[0]).workspace_id = Some("other".into());
        assert!(target.event(&snapshot).is_none());
        snapshot.sessions = None;
        assert!(target.event(&snapshot).is_none());
        let paused = Target { loop_id: Some("review".into()), ..target };
        assert_eq!(paused.event(&snapshot).unwrap()["loopId"], "review");
        snapshot.workspaces = None;
        assert!(paused.event(&snapshot).is_none());
    }

    #[test]
    fn names_require_opt_in_and_are_never_inferred_from_a_prompt_or_loop_goal() {
        use mighty_core::model::RunSession;
        let mut pane = RunSession { title: Some("Review my proposed salary".into()), ..Default::default() };
        assert!(task_name(&pane, None, true).is_none());
        pane.title_mode = Some(mighty_core::rename::AUTOMATIC.into());
        assert!(task_name(&pane, None, true).is_none());
        pane.title_mode = Some(mighty_core::rename::FIXED.into());
        pane.title = Some("Payroll".into());
        assert!(task_name(&pane, None, false).is_none());
        assert!(task_name(&pane, Some("Bot"), false).is_none());
        assert_eq!(task_name(&pane, None, true).as_deref(), Some("Payroll"));
        assert_eq!(task_name(&pane, Some("Bot"), true).as_deref(), Some("Bot"));
        assert!(task_name(&pane, Some("mail@example.org"), true).is_none());
        // A delegated child's fixed title is its task text.
        pane.parent_session_id = Some("parent".into());
        assert!(task_name(&pane, None, true).is_none());
        assert_eq!(task_name(&pane, Some("Bot"), true).as_deref(), Some("Bot"));
        // A usage-limit continuation keeps its source's prompt-derived title.
        pane.parent_session_id = None;
        pane.continued_from = Some(mighty_core::model::ContinuationLink {
            pane_id: "source".into(),
            title: Some("Payroll".into()),
            provider: None,
            handoff: None,
        });
        assert!(task_name(&pane, None, true).is_none());
        assert_eq!(task_name(&pane, Some("Bot"), true).as_deref(), Some("Bot"));
    }

    #[test]
    fn a_task_reads_as_what_it_does_its_title_without_steps_never_only_its_name_or_an_unsafe_line() {
        use mighty_core::model::RunSession;
        let ko = Locale::new("ko");
        let mut pane = RunSession { title: Some("펫 작업 목록 고치기".into()), ..Default::default() };
        assert_eq!(doing(&pane, Some("두부"), &ko).as_deref(), Some("펫 작업 목록 고치기"));
        pane.title = Some("두부".into());
        assert!(doing(&pane, Some("두부"), &ko).is_none(), "a title that is only the bot's name says nothing new");
        pane.title = Some("Fix /Users/dev/secret.txt".into());
        assert!(doing(&pane, None, &ko).is_none());
        pane.title = None;
        assert!(doing(&pane, None, &ko).is_none());
    }

    #[test]
    fn optional_labels_do_not_relay_paths_multiline_prompts_or_identifiers() {
        for name in [
            "",
            "root:/test",
            "/Users/dev/name",
            r"C:\folder",
            "a@b.dev",
            "one\ntwo",
            "authorization=secret",
            "123456789012345678901234567890",
            "Bearer sk-12345678901234567890",
            "eyJabcd1234.tokenFake.abc",
            "abc\u{202e}xyz",
        ] {
            assert_eq!(short(name), None);
        }
        assert_eq!(short("  Readable title  ").as_deref(), Some("Readable title"));
    }
}
