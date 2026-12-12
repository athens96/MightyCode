//! What the page is sent of the state: C# `WebBridge.SendSnapshot`/`Flush` (MightyCode.WinUI/WebBridge.cs:110-186) and `WebDelta`
//! (WebDelta.cs), rule for rule, with the same JSON text. The page applies it with `store/delta.ts` (`applySessionDelta`,
//! `mergeSessions`); the tests below hold the two together (a port of delta.ts applies random changes' deltas and must reach the new
//! snapshot).
//!
//! - The snapshot `{kind:"snapshot", snapshot}`: the whole state, the graph agents' output files left on this side (`PageSnapshot`).
//! - A delta `{kind:"delta", sessions, removed, order?, state?}`: each pane whose record is not the one sent last (an `Arc` other
//!   than the sent one) as `{id, session}` when the page has not had it, else as its change `{id, set?, unset?, logs?, graphRuns?}`
//!   — the fields whose JSON differs, the ones now absent, and the two long lists by id (`{drop?, replaced?, added?, order?}`); a
//!   pane made anew with the same values is no change. `removed` always, `order` when the ids or their order changed, `state` (the
//!   state without its panes) when its JSON text changed. Nothing at all when nothing the page holds changed.
//! - Entries compare by value (`SameEntry`), runs and agents by the fields C# compares (`SameRun`, `SameAgent`: a run's advisor,
//!   configured advisor and carried steps are not among them, so a change to those alone is not sent, as in C#).
//! - MC-329: the page holds a window of each pane's log, its last entries ([`VISIBLE_WINDOW`], [`HIDDEN_WINDOW`]), and the pane's
//!   `logsBefore` counts the host's entries older than it. Every rule above compares the windows, so a window that slides, grows
//!   (`prepended`) or shrinks goes through the same deltas, and a snapshot carries only the windows.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mighty_core::AppSnapshot;
use mighty_core::graph::{MightyGraphAgent, MightyGraphRun};
use mighty_core::json::JsonOut;
use mighty_core::model::{LogEntry, RunSession};
use serde_json::{Map, Value};

type CachedFields = (Arc<RunSession>, Arc<Map<String, Value>>);

/// Minimum existing `LogEntry::text` byte length before emitting an `appended` suffix delta instead of `replaced`.
const APPEND_MIN_PREV_LEN: usize = 64;

/// MC-329: entries the page holds of a pane on screen.
pub const VISIBLE_WINDOW: usize = 120;
/// MC-329: entries the page holds of a loaded pane off screen, and at most [`HIDDEN_WINDOW_BYTES`] of their text (the last entry
/// always). A pane whose body is on disk keeps its summary's entries.
pub const HIDDEN_WINDOW: usize = 24;
pub const HIDDEN_WINDOW_BYTES: usize = 256 * 1024;
/// MC-329: entries one `extendLogWindow` adds to an on-screen pane's window by default.
pub const WINDOW_STEP: usize = 100;

/// Result of [`Bridge::flush_with_visibility`].
#[derive(Debug, Default)]
pub struct FlushReport {
    pub delta: Option<String>,
    /// True when at least one hidden pane still has deferred list-only changes waiting for a catch-up flush.
    pub deferred_hidden: bool,
    /// True when no top-level state/order/removal changed and every changed pane was an already-running pane with
    /// list-only changes that cannot alter `ShellModel` (same first activity line).
    pub only_running_list_changes: bool,
}

/// What the bridge last sent: the state's revision, the panes by id, their fields, the order, the state's text.
#[derive(Default)]
pub struct Bridge {
    sent_revision: Option<u64>,
    /// MC-301: monotonic wire revision attached to every `snapshot` (`rev`) and `delta` (`rev`, `baseRev`).
    wire_rev: u64,
    sent_sessions: HashMap<String, Arc<RunSession>>,
    sent_fields: HashMap<String, CachedFields>,
    sent_order: Vec<String>,
    sent_state: Option<String>,
    /// Copy of the non-session fields last sent (`sessions: None`), so pane-only ticks skip `state_json`.
    sent_state_snapshot: Option<AppSnapshot>,
    /// Hidden panes whose list-only streaming changes were deferred until visible or periodic catch-up.
    deferred_panes: HashSet<String>,
    /// MC-329: each sent pane's window start, the host entries older than what the page holds.
    sent_starts: HashMap<String, usize>,
    /// MC-329: the panes on screen; None counts every pane as on screen.
    on_screen: Option<HashSet<String>>,
    /// MC-329: windows `extendLogWindow` enlarged, by size, while their pane is on screen.
    extended: HashMap<String, usize>,
    graph_limits: HashMap<String, usize>,
    graph_sources: HashMap<String, std::sync::Weak<RunSession>>,
    /// MC-329: a window changed without a state change, so the next flush looks at every pane.
    windows_changed: bool,
    #[cfg(test)]
    state_json_calls: usize,
    #[cfg(test)]
    fields_calls: usize,
}

fn without_sessions(state: &AppSnapshot) -> AppSnapshot {
    AppSnapshot { sessions: None, ..state.clone() }
}

/// `WebBridge.StateJson`: every field of the state but the panes.
pub fn state_json(state: &AppSnapshot) -> String {
    let mut out = JsonOut::new();
    state.write_with(&mut out, false, false);
    out.finish()
}

/// `WebDelta.PageSnapshot` written: the state as the page is sent it whole (tool outputs as previews, MC-330).
pub fn page_snapshot(state: &AppSnapshot) -> String {
    let mut out = JsonOut::page();
    state.write_with(&mut out, true, false);
    out.finish()
}

/// `WebDelta.Fields`: a pane's fields but its two lists, as JSON values (read back from the text it writes).
pub fn fields(session: &RunSession) -> Map<String, Value> {
    let mut out = JsonOut::new();
    session.write_with(&mut out, false, false);
    match serde_json::from_str(out.as_str()) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// MC-329: the entries of `logs` a hidden pane's window holds, by [`HIDDEN_WINDOW`] and [`HIDDEN_WINDOW_BYTES`].
fn hidden_window(logs: &[LogEntry]) -> usize {
    let mut bytes = 0;
    let mut count = 0;
    for entry in logs.iter().rev().take(HIDDEN_WINDOW) {
        bytes +=
            entry.text.as_ref().map_or(0, String::len) + entry.activity.as_ref().and_then(|a| a.output.as_ref()).map_or(0, String::len);
        if count > 0 && bytes > HIDDEN_WINDOW_BYTES {
            break;
        }
        count += 1;
    }
    count
}

/// MC-329: the entries of `session` from `start`, what the page holds of its log.
fn window(session: &RunSession, start: usize) -> &[LogEntry] {
    let logs = session.logs();
    &logs[start.min(logs.len())..]
}

/// MC-329: `session` as the page holds it, its log cut to the window from `start`.
fn projected(session: &Arc<RunSession>, start: usize) -> Arc<RunSession> {
    if start == 0 {
        return session.clone();
    }
    Arc::new(session.with_log_window(start))
}

/// `WebDelta.SameEntry`: every field an entry writes.
pub fn same_entry(a: &LogEntry, b: &LogEntry) -> bool {
    std::ptr::eq(a, b) || a == b
}

fn same_list<T>(a: Option<&[T]>, b: Option<&[T]>, same: impl Fn(&T, &T) -> bool) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.len() == y.len() && (std::ptr::eq(x.as_ptr(), y.as_ptr()) || x.iter().rev().zip(y.iter().rev()).all(|(p, q)| same(p, q)))
        }
        _ => false,
    }
}

/// `WebDelta.SameAgent`.
fn same_agent(a: &MightyGraphAgent, b: &MightyGraphAgent) -> bool {
    std::ptr::eq(a, b)
        || a.id == b.id
            && a.parent_id == b.parent_id
            && a.title == b.title
            && a.input == b.input
            && a.status == b.status
            && a.kind == b.kind
            && a.usage == b.usage
            && a.activity_generation == b.activity_generation
            && a.background == b.background
            && a.notice_reply == b.notice_reply
            && a.source_block_id == b.source_block_id
            && a.identity == b.identity
            && a.figures == b.figures
            && same_list(a.entries.as_deref(), b.entries.as_deref(), same_entry)
            && same_list(a.response_records.as_deref(), b.response_records.as_deref(), |x, y| x == y)
}

/// `WebDelta.SameRun` excluding `root_entries` and `result_entries`, used to emit nested `graphRuns.patched` deltas.
fn same_run_non_entry_fields(a: &MightyGraphRun, b: &MightyGraphRun) -> bool {
    std::ptr::eq(a, b)
        || a.id == b.id
            && a.input == b.input
            && a.status == b.status
            && a.source_run_id == b.source_run_id
            && a.final_output == b.final_output
            && a.provider == b.provider
            && a.node_model_label == b.node_model_label
            && a.configured_model == b.configured_model
            && a.notice_run == b.notice_run
            && a.notice_title == b.notice_title
            && a.usage == b.usage
            && a.configured_effort == b.configured_effort
            && same_list(a.steps.as_deref(), b.steps.as_deref(), |x, y| x == y)
            && same_list(a.agents.as_deref(), b.agents.as_deref(), same_agent)
            && same_list(a.response_records.as_deref(), b.response_records.as_deref(), |x, y| x == y)
            && a.checkpoints == b.checkpoints
}

/// `WebDelta.SameRun`: every field `MightyGraphRun` writes that C# compares.
pub fn same_run(a: &MightyGraphRun, b: &MightyGraphRun) -> bool {
    std::ptr::eq(a, b)
        || same_run_non_entry_fields(a, b)
            && same_list(a.root_entries.as_deref(), b.root_entries.as_deref(), same_entry)
            && same_list(a.result_entries.as_deref(), b.result_entries.as_deref(), same_entry)
}

/// MC-301: suffix-only append patch for a streaming `LogEntry` whose text grew while its other fields stayed the same.
struct EntryAppend<'a> {
    id: &'a str,
    suffix: &'a str,
    timestamp: Option<&'a str>,
}

fn entry_text_append<'a>(prev: &LogEntry, next: &'a LogEntry) -> Option<EntryAppend<'a>> {
    let id = next.id();
    if id.is_empty() || prev.id != next.id {
        return None;
    }
    if prev.kind != next.kind || prev.provider != next.provider || prev.activity != next.activity || prev.images != next.images {
        return None;
    }
    let (Some(old_text), Some(new_text)) = (&prev.text, &next.text) else {
        return None;
    };
    if old_text.len() < APPEND_MIN_PREV_LEN {
        return None;
    }
    let suffix = new_text.strip_prefix(old_text.as_str())?;
    if suffix.is_empty() {
        return None;
    }
    let timestamp = if prev.timestamp == next.timestamp { None } else { Some(next.timestamp.as_deref()?) };
    Some(EntryAppend { id, suffix, timestamp })
}

/// True when `next` is a running pane whose last log entry simply appended text after an already-complete first line,
/// so `ShellModel`'s `make_card` (`last_activity` / `tool` / `activity_is_error`) cannot have changed.
fn streaming_keeps_shell_card(prev: &RunSession, next: &RunSession) -> bool {
    if prev.status() != "running" || next.status() != "running" {
        return false;
    }
    let (Some(p_last), Some(n_last)) = (prev.logs().last(), next.logs().last()) else {
        return false;
    };
    if prev.logs().len() != next.logs().len() || p_last.id != n_last.id || p_last.kind != n_last.kind || p_last.activity != n_last.activity
    {
        return false;
    }
    let (Some(p_text), Some(n_text)) = (&p_last.text, &n_last.text) else {
        return false;
    };
    if !n_text.starts_with(p_text.as_str()) {
        return false;
    }
    let trimmed = p_text.trim_start_matches(['\r', '\n']);
    let Some(nl) = trimmed.find('\n') else {
        return false;
    };
    !trimmed[..nl].trim().is_empty()
}

/// `WebDelta.ListChange`.
pub struct ListChange<'a, T> {
    pub drop: usize,
    /// MC-329: records before the kept ones (a log window that grew), in order; never with `drop` or `order`.
    pub prepended: Vec<&'a T>,
    pub replaced: Vec<&'a T>,
    pub added: Vec<&'a T>,
    pub order: Option<Vec<String>>,
}

impl<'a, T> ListChange<'a, T> {
    fn new(drop: usize, replaced: Vec<&'a T>, added: Vec<&'a T>) -> Self {
        ListChange { drop, prepended: Vec::new(), replaced, added, order: None }
    }

    pub fn empty(&self) -> bool {
        self.drop == 0 && self.prepended.is_empty() && self.replaced.is_empty() && self.added.is_empty() && self.order.is_none()
    }
}

/// MC-329: `next` as records put before `previous` (whose records keep their order), some replaced, more after: the change, or
/// None when `next` is not that.
fn prepend_change<'a, T>(
    previous: &'a [T],
    next: &'a [T],
    id: &impl Fn(&T) -> &str,
    same: &impl Fn(&T, &T) -> bool,
) -> Option<ListChange<'a, T>> {
    let head = id(&previous[0]);
    let at = next.iter().position(|r| id(r) == head).filter(|at| *at > 0 && next.len() - at >= previous.len())?;
    if !previous.iter().zip(&next[at..]).all(|(p, n)| id(p) == id(n)) {
        return None;
    }
    // A record put before must be new, or the page's lookups by id could take the wrong one.
    let kept: HashSet<&str> = previous.iter().map(id).collect();
    if next[..at].iter().chain(&next[at + previous.len()..]).any(|r| kept.contains(id(r))) {
        return None;
    }
    let replaced = previous.iter().zip(&next[at..]).filter(|(p, n)| !same(p, n)).map(|(_, n)| n).collect();
    let added = next[at + previous.len()..].iter().collect();
    Some(ListChange { prepended: next[..at].iter().collect(), ..ListChange::new(0, replaced, added) })
}

/// `WebDelta.Diff` (delta.ts `diffList`): the usual changes (the last record streamed, records appended, the oldest trimmed) need
/// no order; any other change sends the whole id order.
pub fn diff<'a, T>(previous: &'a [T], next: &'a [T], id: impl Fn(&T) -> &str, same: impl Fn(&T, &T) -> bool) -> ListChange<'a, T> {
    if previous.is_empty() {
        return ListChange::new(0, Vec::new(), next.iter().collect());
    }
    if next.is_empty() {
        return ListChange::new(previous.len(), Vec::new(), Vec::new());
    }
    if previous.len() == next.len() && std::ptr::eq(previous.as_ptr(), next.as_ptr()) {
        return ListChange::new(0, Vec::new(), Vec::new());
    }
    let first = id(&next[0]);
    // Fast path: append-only / tail-streaming (`drop == 0 && next.len() >= previous.len()`), single pass over `previous`.
    if id(&previous[0]) == first {
        if next.len() >= previous.len() {
            let kept = previous.len();
            let mut simple = true;
            let mut replaced = Vec::new();
            for (prev_item, next_item) in previous.iter().zip(&next[..kept]) {
                if id(prev_item) != id(next_item) {
                    simple = false;
                    break;
                }
                if !same(prev_item, next_item) {
                    replaced.push(next_item);
                }
            }
            if simple {
                let added = if next.len() > kept { next[kept..].iter().collect() } else { Vec::new() };
                return ListChange::new(0, replaced, added);
            }
        }
    } else {
        let drop = previous.iter().position(|r| id(r) == first).unwrap_or(previous.len());
        if drop == previous.len()
            && let Some(change) = prepend_change(previous, next, &id, &same)
        {
            return change;
        }
        let kept = previous.len() - drop;
        if next.len() >= kept {
            let mut simple = true;
            for index in 0..kept {
                if id(&next[index]) != id(&previous[drop + index]) {
                    simple = false;
                    break;
                }
            }
            if simple && drop > 0 && next.len() > kept {
                // An added record must be new: one of the dropped ones coming back is a reordering.
                if drop <= 4 {
                    simple = next[kept..].iter().all(|r| {
                        let key = id(r);
                        previous[..drop].iter().all(|d| id(d) != key)
                    });
                } else {
                    let dropped: HashSet<&str> = previous[..drop].iter().map(&id).collect();
                    simple = next[kept..].iter().all(|r| !dropped.contains(id(r)));
                }
            }
            if simple {
                let mut replaced = Vec::new();
                for index in 0..kept {
                    if !same(&previous[drop + index], &next[index]) {
                        replaced.push(&next[index]);
                    }
                }
                let added = next[kept..].iter().collect();
                return ListChange::new(drop, replaced, added);
            }
        }
    }
    // C#: old[id(record)] = record — the last of a repeated id.
    let mut old: HashMap<&str, &T> = HashMap::with_capacity(previous.len());
    for record in previous {
        old.insert(id(record), record);
    }
    let mut change = ListChange::new(0, Vec::new(), Vec::new());
    let mut order = Vec::with_capacity(next.len());
    for record in next {
        let key = id(record);
        order.push(key.to_string());
        match old.get(key) {
            None => change.added.push(record),
            Some(before) if !same(before, record) => change.replaced.push(record),
            Some(_) => {}
        }
    }
    change.order = Some(order);
    change
}

#[cfg(test)]
fn write_list<T>(out: &mut JsonOut, name: &str, change: &ListChange<T>, each: impl Fn(&mut JsonOut, &T)) {
    out.name(name);
    out.begin_object();
    if change.drop > 0 {
        out.prop_int("drop", change.drop as i64);
    }
    for (key, items) in [("prepended", &change.prepended), ("replaced", &change.replaced), ("added", &change.added)] {
        if !items.is_empty() {
            out.name(key);
            out.begin_array();
            for item in items {
                each(out, item);
            }
            out.end_array();
        }
    }
    if let Some(order) = &change.order {
        out.prop_strings("order", Some(order));
    }
    out.end_object();
}

/// Writes a `LogEntry` list delta, upgrading streaming text-suffix extensions in `replaced` into compact `appended` patches.
fn write_log_list(out: &mut JsonOut, name: &str, previous: &[LogEntry], change: &ListChange<LogEntry>) {
    let mut replaced: Vec<&LogEntry> = Vec::new();
    let mut appended: Vec<EntryAppend<'_>> = Vec::new();
    if !change.replaced.is_empty() {
        // Common case: 1 streaming entry at the tail; avoid HashMap allocation unless there are multiple replacements.
        let prev_by_id: Option<HashMap<&str, &LogEntry>> =
            (change.replaced.len() > 2).then(|| previous.iter().map(|e| (e.id(), e)).collect());
        for &entry in &change.replaced {
            let prev = match &prev_by_id {
                Some(map) => map.get(entry.id()).copied(),
                None => previous.iter().rev().find(|e| e.id() == entry.id()),
            };
            if let Some(patch) = prev.and_then(|p| entry_text_append(p, entry)) {
                appended.push(patch);
            } else {
                replaced.push(entry);
            }
        }
    }
    out.name(name);
    out.begin_object();
    if change.drop > 0 {
        out.prop_int("drop", change.drop as i64);
    }
    if !change.prepended.is_empty() {
        out.name("prepended");
        out.begin_array();
        for item in &change.prepended {
            mighty_core::Wire::write(*item, out);
        }
        out.end_array();
    }
    if !replaced.is_empty() {
        out.name("replaced");
        out.begin_array();
        for item in replaced {
            mighty_core::Wire::write(item, out);
        }
        out.end_array();
    }
    if !appended.is_empty() {
        out.name("appended");
        out.begin_array();
        for patch in appended {
            out.begin_object();
            out.prop_str("id", Some(patch.id));
            out.prop_str("append", Some(patch.suffix));
            if let Some(ts) = patch.timestamp {
                out.prop_str("timestamp", Some(ts));
            }
            out.end_object();
        }
        out.end_array();
    }
    if !change.added.is_empty() {
        out.name("added");
        out.begin_array();
        for item in &change.added {
            mighty_core::Wire::write(*item, out);
        }
        out.end_array();
    }
    if let Some(order) = &change.order {
        out.prop_strings("order", Some(order));
    }
    out.end_object();
}

/// Writes a `MightyGraphRun` list delta, upgrading entry-only run updates into compact `patched` nested list deltas.
fn write_graph_runs_list(out: &mut JsonOut, name: &str, previous: &[MightyGraphRun], change: &ListChange<MightyGraphRun>) {
    let mut replaced: Vec<&MightyGraphRun> = Vec::new();
    let mut patched: Vec<(&MightyGraphRun, &MightyGraphRun)> = Vec::new();
    if !change.replaced.is_empty() {
        let prev_by_id: Option<HashMap<&str, &MightyGraphRun>> =
            (change.replaced.len() > 2).then(|| previous.iter().map(|r| (r.id(), r)).collect());
        for &run in &change.replaced {
            let prev = match &prev_by_id {
                Some(map) => map.get(run.id()).copied(),
                None => previous.iter().rev().find(|r| r.id() == run.id()),
            };
            if let Some(prev) = prev
                && !run.id().is_empty()
                && same_run_non_entry_fields(prev, run)
            {
                patched.push((prev, run));
            } else {
                replaced.push(run);
            }
        }
    }
    out.name(name);
    out.begin_object();
    if change.drop > 0 {
        out.prop_int("drop", change.drop as i64);
    }
    if !change.prepended.is_empty() {
        out.name("prepended");
        out.begin_array();
        for item in &change.prepended {
            item.write_with(out, false);
        }
        out.end_array();
    }
    if !replaced.is_empty() {
        out.name("replaced");
        out.begin_array();
        for item in replaced {
            item.write_with(out, false);
        }
        out.end_array();
    }
    if !patched.is_empty() {
        out.name("patched");
        out.begin_array();
        for (prev, next) in patched {
            let root = diff(prev.root_entries(), next.root_entries(), LogEntry::id, same_entry);
            let result = diff(prev.result_entries(), next.result_entries(), LogEntry::id, same_entry);
            out.begin_object();
            out.prop_str("id", Some(next.id()));
            if !root.empty() {
                write_log_list(out, "rootEntries", prev.root_entries(), &root);
            }
            if !result.empty() {
                write_log_list(out, "resultEntries", prev.result_entries(), &result);
            }
            out.end_object();
        }
        out.end_array();
    }
    if !change.added.is_empty() {
        out.name("added");
        out.begin_array();
        for item in &change.added {
            item.write_with(out, false);
        }
        out.end_array();
    }
    if let Some(order) = &change.order {
        out.prop_strings("order", Some(order));
    }
    out.end_object();
}

/// A pane as the page holds it: the record and where its log window starts (MC-329).
#[derive(Clone, Copy)]
pub struct Windowed<'a> {
    pub session: &'a RunSession,
    pub start: usize,
}

impl Windowed<'_> {
    fn logs(&self) -> &[LogEntry] {
        window(self.session, self.start)
    }
}

/// MC-329: the window's start as a field change: `logsBefore` set when it moved to a start above 0, unset when it moved to 0.
fn window_field(previous: Windowed<'_>, next: Windowed<'_>) -> (Option<usize>, bool) {
    if previous.start == next.start {
        return (None, false);
    }
    if next.start > 0 { (Some(next.start), false) } else { (None, true) }
}

/// `WebDelta.Write`: `next` as a change from `previous` (whose fields were `before`), or nothing when nothing the page holds changed.
pub fn write(
    out: &mut JsonOut,
    previous: Windowed<'_>,
    before: &Map<String, Value>,
    next: Windowed<'_>,
    after: &Map<String, Value>,
) -> bool {
    let set: Vec<(&String, &Value)> = after.iter().filter(|(key, value)| before.get(*key) != Some(*value)).collect();
    let mut unset: Vec<String> = before.keys().filter(|key| !after.contains_key(*key)).cloned().collect();
    let (window_set, window_unset) = window_field(previous, next);
    if window_unset {
        unset.push("logsBefore".into());
    }
    let logs = diff(previous.logs(), next.logs(), LogEntry::id, same_entry);
    let runs = diff(previous.session.graph_runs(), next.session.graph_runs(), MightyGraphRun::id, same_run);
    if set.is_empty() && window_set.is_none() && unset.is_empty() && logs.empty() && runs.empty() {
        return false;
    }
    out.begin_object();
    out.prop_str("id", Some(next.session.id()));
    if !set.is_empty() || window_set.is_some() {
        out.name("set");
        out.begin_object();
        for (key, value) in set {
            out.name(key);
            out.value(value);
        }
        if let Some(start) = window_set {
            out.prop_int("logsBefore", start as i64);
        }
        out.end_object();
    }
    if !unset.is_empty() {
        out.prop_strings("unset", Some(&unset));
    }
    if !logs.empty() {
        write_log_list(out, "logs", previous.logs(), &logs);
    }
    if !runs.empty() {
        write_graph_runs_list(out, "graphRuns", previous.session.graph_runs(), &runs);
    }
    out.end_object();
    true
}

/// Fast path of [`write`] when every non-list field of `previous` and `next` is identical: skips `fields()` serialization/parsing.
fn write_lists_only(out: &mut JsonOut, previous: Windowed<'_>, next: Windowed<'_>) -> bool {
    let (window_set, window_unset) = window_field(previous, next);
    let logs = diff(previous.logs(), next.logs(), LogEntry::id, same_entry);
    let runs = diff(previous.session.graph_runs(), next.session.graph_runs(), MightyGraphRun::id, same_run);
    if window_set.is_none() && !window_unset && logs.empty() && runs.empty() {
        return false;
    }
    out.begin_object();
    out.prop_str("id", Some(next.session.id()));
    if let Some(start) = window_set {
        out.name("set");
        out.begin_object();
        out.prop_int("logsBefore", start as i64);
        out.end_object();
    }
    if window_unset {
        out.prop_strings("unset", Some(&vec!["logsBefore".to_string()]));
    }
    if !logs.empty() {
        write_log_list(out, "logs", previous.logs(), &logs);
    }
    if !runs.empty() {
        write_graph_runs_list(out, "graphRuns", previous.session.graph_runs(), &runs);
    }
    out.end_object();
    true
}

impl Bridge {
    pub fn reset(&mut self) {
        *self = Bridge::default();
    }

    pub fn sent_revision(&self) -> Option<u64> {
        self.sent_revision
    }

    pub fn has_deferred_hidden(&self) -> bool {
        !self.deferred_panes.is_empty()
    }

    #[cfg(test)]
    pub fn wire_rev(&self) -> u64 {
        self.wire_rev
    }

    /// MC-329: the panes on screen now, set before every flush. A window extended for a pane not on screen is forgotten: it left
    /// the screen, or the page asked for a pane hidden here (an ask that came just before its pane's first flush on screen is kept,
    /// since that flush counts it on screen).
    pub fn set_on_screen(&mut self, on_screen: HashSet<String>) {
        self.extended.retain(|id, _| on_screen.contains(id));
        self.graph_limits.retain(|id, _| on_screen.contains(id));
        if self.on_screen.as_ref() == Some(&on_screen) {
            return;
        }
        self.on_screen = Some(on_screen);
        self.windows_changed = true;
    }

    /// MC-329 `extendLogWindow`: `count` more of the pane's older entries in its window, at most its log's `log_len`. The entries
    /// go with the next flush.
    pub fn extend_window(&mut self, id: &str, log_len: usize, count: usize) {
        let current = self.extended.get(id).copied().unwrap_or(VISIBLE_WINDOW);
        let next = current.saturating_add(count.max(1)).min(log_len.max(VISIBLE_WINDOW));
        if next != current {
            self.extended.insert(id.to_string(), next);
            self.windows_changed = true;
        }
    }

    /// MC-329: where the page's window of `session`'s log starts: its last [`VISIBLE_WINDOW`] entries on screen (more once
    /// extended), [`hidden_window`]'s off screen (never extended), the summary's entries of a pane whose body is on disk.
    pub fn window_start(&self, session: &RunSession) -> usize {
        let logs = session.logs();
        if session.body_on_disk {
            return 0;
        }
        let shown = self.on_screen.as_ref().is_none_or(|ids| ids.contains(session.id()));
        let size = if shown {
            self.extended.get(session.id()).map_or(VISIBLE_WINDOW, |extended| VISIBLE_WINDOW.max(*extended))
        } else {
            hidden_window(logs)
        };
        logs.len().saturating_sub(size)
    }

    pub fn graph_start(&self, pane: &RunSession) -> usize {
        let runs = pane.graph_runs();
        let mut start = runs.len().saturating_sub(self.graph_limits.get(pane.id()).copied().unwrap_or(32));
        // Never separate a notice from its request or hide a running task.
        if let Some(active) = runs[..start].iter().position(|r| !r.settled()) {
            start = active;
        }
        while start > 0 && runs[start].is_notice() {
            start -= 1;
        }
        start
    }

    pub fn extend_graph(&mut self, pane: &RunSession) -> bool {
        let start = self.graph_start(pane);
        if start == 0 {
            return false;
        }
        self.graph_limits.insert(pane.id().to_owned(), pane.graph_runs().len() - start + 32);
        self.windows_changed = true;
        true
    }

    fn graph_window<'a>(&mut self, state: &'a AppSnapshot) -> Cow<'a, AppSnapshot> {
        if !state.sessions().iter().any(|p| self.graph_start(p) > 0) {
            self.graph_sources.clear();
            return Cow::Borrowed(state);
        }
        self.graph_sources.retain(|_, source| source.strong_count() > 0);
        let sessions = state
            .sessions()
            .iter()
            .map(|p| match self.graph_start(p) {
                0 => p.clone(),
                start => {
                    if let Some(previous) = self.sent_sessions.get(p.id())
                        && previous.graph_runs().len() == p.graph_runs().len() - start
                        && self.graph_sources.get(p.id()).and_then(std::sync::Weak::upgrade).is_some_and(|seen| Arc::ptr_eq(&seen, p))
                        && !self.deferred_panes.contains(p.id())
                    {
                        return previous.clone();
                    }
                    self.graph_sources.insert(p.id().into(), Arc::downgrade(p));
                    Arc::new(p.with_windows(0, start))
                }
            })
            .collect();
        Cow::Owned(AppSnapshot { sessions: Some(sessions), ..state.clone() })
    }

    fn compute_state_json(&mut self, state: &AppSnapshot) -> String {
        #[cfg(test)]
        {
            self.state_json_calls += 1;
        }
        state_json(state)
    }

    fn compute_fields(&mut self, session: &RunSession) -> Arc<Map<String, Value>> {
        #[cfg(test)]
        {
            self.fields_calls += 1;
        }
        Arc::new(fields(session))
    }

    fn remember(
        &mut self,
        state: &AppSnapshot,
        revision: u64,
        order: Vec<String>,
        text: Option<String>,
        deferred: &HashSet<String>,
        starts: &[usize],
    ) {
        self.sent_revision = Some(revision);
        self.sent_order = order;
        if let Some(text) = text {
            self.sent_state = Some(text);
            self.sent_state_snapshot = Some(without_sessions(state));
        }
        let mut next_sessions = HashMap::with_capacity(state.sessions().len());
        let mut next_starts = HashMap::with_capacity(state.sessions().len());
        for (session, start) in state.sessions().iter().zip(starts) {
            let id = session.id();
            if deferred.contains(id)
                && let Some(prev) = self.sent_sessions.get(id)
            {
                next_sessions.insert(id.to_string(), prev.clone());
                next_starts.insert(id.to_string(), self.sent_starts.get(id).copied().unwrap_or(0));
                continue;
            }
            next_sessions.insert(id.to_string(), session.clone());
            next_starts.insert(id.to_string(), *start);
        }
        self.sent_sessions = next_sessions;
        self.sent_starts = next_starts;
        let present = &self.sent_sessions;
        self.sent_fields.retain(|id, _| present.contains_key(id));
        self.extended.retain(|id, _| present.contains_key(id));
        self.deferred_panes = deferred.iter().filter(|id| present.contains_key(id.as_str())).cloned().collect();
    }

    fn remember_same_order(
        &mut self,
        state: &AppSnapshot,
        revision: u64,
        emitted: &[(&Arc<RunSession>, usize)],
        text: Option<String>,
        deferred: &HashSet<String>,
    ) {
        self.sent_revision = Some(revision);
        if let Some(text) = text {
            self.sent_state = Some(text);
            self.sent_state_snapshot = Some(without_sessions(state));
        }
        for (session, start) in emitted {
            if let Some(slot) = self.sent_sessions.get_mut(session.id()) {
                *slot = (*session).clone();
            } else {
                self.sent_sessions.insert(session.id().to_string(), (*session).clone());
            }
            self.sent_starts.insert(session.id().to_string(), *start);
        }
        self.deferred_panes = deferred.iter().filter(|id| self.sent_sessions.contains_key(id.as_str())).cloned().collect();
    }

    /// MC-329: the state as the page is sent it, each pane's log cut to its window.
    fn page_state<'a>(state: &'a AppSnapshot, starts: &[usize]) -> Cow<'a, AppSnapshot> {
        if starts.iter().all(|start| *start == 0) {
            return Cow::Borrowed(state);
        }
        let sessions = state.sessions().iter().zip(starts).map(|(session, start)| projected(session, *start)).collect();
        Cow::Owned(AppSnapshot { sessions: Some(sessions), ..state.clone() })
    }

    /// MC-329: the page's state as a snapshot would send it now (the tests' expected page).
    #[cfg(test)]
    fn page_text(&mut self, state: &AppSnapshot) -> String {
        let window = self.graph_window(state);
        let state = window.as_ref();
        let starts: Vec<usize> = state.sessions().iter().map(|s| self.window_start(s)).collect();
        page_snapshot(&Self::page_state(state, &starts))
    }

    /// `SendSnapshot`: the snapshot push, and the state remembered as sent.
    pub fn snapshot(&mut self, state: &AppSnapshot, revision: u64) -> String {
        let window = self.graph_window(state);
        let state = window.as_ref();
        self.wire_rev += 1;
        let starts: Vec<usize> = state.sessions().iter().map(|s| self.window_start(s)).collect();
        let mut out = JsonOut::new();
        out.begin_object();
        out.prop_str("kind", Some("snapshot"));
        out.prop_int("rev", self.wire_rev as i64);
        out.name("snapshot");
        out.raw(&page_snapshot(&Self::page_state(state, &starts)));
        out.end_object();
        let text = self.compute_state_json(state);
        self.sent_fields.clear();
        self.windows_changed = false;
        let empty = HashSet::new();
        self.remember(state, revision, state.sessions().iter().map(|s| s.id().to_string()).collect(), Some(text), &empty, &starts);
        out.finish()
    }

    /// MC-301: full resync snapshot after a revision/delta mismatch, keeping `wire_rev` monotonically increasing.
    pub fn resync_snapshot(&mut self, state: &AppSnapshot, revision: u64) -> String {
        self.snapshot(state, revision)
    }

    /// `Flush`: the delta push for what changed since the last snapshot or delta, or None when the page holds it all already.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn flush(&mut self, state: &AppSnapshot, revision: u64) -> Option<String> {
        self.flush_with_visibility(state, revision, None).delta
    }

    /// MC-301: flushes changes since the last snapshot or delta. When `visible` is `Some`, list-only streaming changes on
    /// hidden panes (panes not in `visible`) are deferred until they become visible or a catch-up flush runs (`visible == None`).
    pub fn flush_with_visibility(&mut self, state: &AppSnapshot, revision: u64, visible: Option<&HashSet<String>>) -> FlushReport {
        if self.sent_revision == Some(revision) && !self.windows_changed {
            if self.deferred_panes.is_empty() {
                return FlushReport::default();
            }
            if let Some(vis) = visible
                && !self.deferred_panes.iter().any(|id| vis.contains(id))
            {
                return FlushReport { delta: None, deferred_hidden: true, only_running_list_changes: true };
            }
        }
        self.windows_changed = false;
        let window = self.graph_window(state);
        let state = window.as_ref();
        let sessions = state.sessions();
        let starts: Vec<usize> = sessions.iter().map(|s| self.window_start(s)).collect();
        let order_same =
            sessions.len() == self.sent_order.len() && sessions.iter().zip(&self.sent_order).all(|(s, id)| s.id() == id.as_str());
        let mut changed = Vec::new();
        for (session, &start) in sessions.iter().zip(&starts) {
            match self.sent_sessions.get(session.id()) {
                Some(previous) if Arc::ptr_eq(previous, session) && self.sent_starts.get(session.id()) == Some(&start) => {}
                _ => changed.push((session, start)),
            }
        }
        let (order, removed, order_changed) = if order_same {
            (None, Vec::new(), false)
        } else {
            let order: Vec<String> = sessions.iter().map(|s| s.id().to_string()).collect();
            let present: HashSet<&str> = order.iter().map(String::as_str).collect();
            // The sent ids in no particular order, as C# enumerates its dictionary's keys: in the order they were added.
            let mut removed: Vec<String> = Vec::new();
            for id in self.sent_order.iter().filter(|id| !present.contains(id.as_str())) {
                if self.sent_sessions.contains_key(id) && !removed.contains(id) {
                    removed.push(id.clone());
                }
            }
            let order_changed = order != self.sent_order;
            (Some(order), removed, order_changed)
        };
        let (state_changed, next_state_text) = match &self.sent_state_snapshot {
            Some(previous) if previous.same_non_session_fields(state) => (false, None),
            _ => {
                let text = self.compute_state_json(state);
                let changed = self.sent_state.as_deref() != Some(text.as_str());
                (changed, Some(text))
            }
        };
        if changed.is_empty() && removed.is_empty() && !state_changed && !order_changed {
            let empty = HashSet::new();
            match order {
                Some(order) => self.remember(state, revision, order, next_state_text, &empty, &starts),
                None => self.remember_same_order(state, revision, &[], next_state_text, &empty),
            }
            return FlushReport::default();
        }
        let mut emitted_sessions: Vec<(&Arc<RunSession>, usize)> = Vec::with_capacity(changed.len());
        let mut next_deferred: HashSet<String> = HashSet::new();
        let mut only_running_list_changes = removed.is_empty() && !state_changed && !order_changed;

        let base_rev = self.wire_rev;
        let next_rev = base_rev + 1;
        let mut out = JsonOut::page();
        let mut panes = 0;
        out.begin_object();
        out.prop_str("kind", Some("delta"));
        out.prop_int("rev", next_rev as i64);
        out.prop_int("baseRev", base_rev as i64);
        out.name("sessions");
        out.begin_array();
        for &(session, start) in &changed {
            let Some(previous) = self.sent_sessions.get(session.id()).cloned() else {
                only_running_list_changes = false;
                out.begin_object();
                out.prop_str("id", Some(session.id()));
                out.name("session");
                projected(session, start).write_with(&mut out, true, false);
                out.end_object();
                emitted_sessions.push((session, start));
                panes += 1;
                continue;
            };
            let prev_start = self.sent_starts.get(session.id()).copied().unwrap_or(0);
            let before_window = Windowed { session: &previous, start: prev_start };
            let next_window = Windowed { session, start };
            if previous.same_non_list_fields(session) {
                let lists_same = prev_start == start
                    && same_list(Some(before_window.logs()), Some(next_window.logs()), same_entry)
                    && same_list(Some(previous.graph_runs()), Some(session.graph_runs()), same_run);
                if lists_same {
                    if let Some((known, _)) = self.sent_fields.get_mut(session.id())
                        && Arc::ptr_eq(known, &previous)
                    {
                        *known = session.clone();
                    }
                    emitted_sessions.push((session, start));
                    continue;
                }
                if only_running_list_changes && !streaming_keeps_shell_card(&previous, session) {
                    only_running_list_changes = false;
                }
                if let Some(vis) = visible
                    && !vis.contains(session.id())
                {
                    next_deferred.insert(session.id().to_string());
                    continue;
                }
                if write_lists_only(&mut out, before_window, next_window) {
                    panes += 1;
                }
                if let Some((known, _)) = self.sent_fields.get_mut(session.id())
                    && Arc::ptr_eq(known, &previous)
                {
                    *known = session.clone();
                }
                emitted_sessions.push((session, start));
                continue;
            }
            only_running_list_changes = false;
            let before = match self.sent_fields.get(session.id()) {
                Some((known, fields)) if Arc::ptr_eq(known, &previous) => fields.clone(),
                _ => self.compute_fields(&previous),
            };
            let after = self.compute_fields(session);
            if write(&mut out, before_window, &before, next_window, &after) {
                panes += 1;
            }
            self.sent_fields.insert(session.id().to_string(), (session.clone(), after));
            emitted_sessions.push((session, start));
        }
        out.end_array();
        out.prop_strings("removed", Some(&removed));
        if order_changed && let Some(order) = &order {
            out.prop_strings("order", Some(order));
        }
        if state_changed && let Some(text) = &next_state_text {
            out.name("state");
            out.raw(text);
        }
        out.end_object();
        match order {
            Some(order) => self.remember(state, revision, order, next_state_text, &next_deferred, &starts),
            None => self.remember_same_order(state, revision, &emitted_sessions, next_state_text, &next_deferred),
        }
        let deferred_hidden = !self.deferred_panes.is_empty();
        // A pane made anew with the same values (a normalize) is no change to the page.
        if panes == 0 && removed.is_empty() && !state_changed && !order_changed {
            return FlushReport { delta: None, deferred_hidden, only_running_list_changes };
        }
        self.wire_rev = next_rev;
        FlushReport { delta: Some(out.finish()), deferred_hidden, only_running_list_changes }
    }
}

#[cfg(test)]
mod tests {
    //! The page's side, ported from `native/windows/web/src/store/delta.ts` (`applyListDelta`, `applySessionDelta`) and
    //! `store.ts` (`mergeSessions`, the delta case of `reduce`), on JSON values as the page holds them.
    use super::*;
    use mighty_core::Wire;
    use serde_json::json;

    #[cfg(unix)]
    #[test]
    #[ignore = "manual memory benchmark"]
    #[allow(clippy::disallowed_methods, reason = "the benchmark reads its own resident size with ps, no child of the app")]
    fn graph_memory_fixture() {
        let ids: Vec<_> = (0..8).map(|i| format!("s{i}")).collect();
        let mut raw = long_state(&ids.iter().map(|id| (id.as_str(), 400)).collect::<Vec<_>>());
        for session in raw["sessions"].as_array_mut().unwrap() {
            let runs: Vec<_> = (0..200)
                .map(|i| {
                    json!({
                        "id": format!("r{i}"), "input": format!("request {i}"), "status":"completed",
                        "rootEntries":[{"id":format!("e{i}"),"kind":"assistant","text":"","timestamp":"t",
                            "activity":{"id":format!("a{i}"),"provider":"claude","kind":"command","state":"completed",
                                "summary":"test","output":format!("test {i}\npassed\n{}", "x".repeat(16384))}}]
                    })
                })
                .collect();
            session["graphRuns"] = json!(runs);
        }
        let state = read(&raw);
        drop(raw);
        let mut bridge = Bridge::default();
        let wire = bridge.snapshot(&state, 0);
        std::fs::write(std::env::var("MC_GRAPH_SAMPLE").expect("set MC_GRAPH_SAMPLE to an output JSON path"), &wire).unwrap();
        let rss = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
        println!("resident KiB {} wire bytes {}", String::from_utf8_lossy(&rss.stdout).trim(), wire.len());
        std::hint::black_box((&bridge, &state, &wire));
    }

    fn apply_entry_append(entry: &Value, patch: &Value) -> Value {
        let mut next = entry.as_object().cloned().unwrap_or_default();
        let old_text = next.get("text").and_then(Value::as_str).unwrap_or("");
        let suffix = patch.get("append").and_then(Value::as_str).unwrap_or("");
        next.insert("text".into(), Value::String(format!("{old_text}{suffix}")));
        if let Some(ts) = patch.get("timestamp").and_then(Value::as_str) {
            next.insert("timestamp".into(), Value::String(ts.to_string()));
        }
        Value::Object(next)
    }

    fn apply_run_patch(run: &Value, patch: &Value) -> Value {
        let mut next = run.as_object().cloned().unwrap_or_default();
        if let Some(root) = patch.get("rootEntries") {
            let old = next.get("rootEntries").and_then(Value::as_array).cloned().unwrap_or_default();
            next.insert("rootEntries".into(), Value::Array(apply_list(&old, root)));
        }
        if let Some(result) = patch.get("resultEntries") {
            let old = next.get("resultEntries").and_then(Value::as_array).cloned().unwrap_or_default();
            next.insert("resultEntries".into(), Value::Array(apply_list(&old, result)));
        }
        Value::Object(next)
    }

    fn apply_list(previous: &[Value], delta: &Value) -> Vec<Value> {
        let empty = delta.get("drop").and_then(Value::as_u64).unwrap_or(0) == 0
            && delta.get("replaced").and_then(Value::as_array).is_none_or(Vec::is_empty)
            && delta.get("appended").and_then(Value::as_array).is_none_or(Vec::is_empty)
            && delta.get("patched").and_then(Value::as_array).is_none_or(Vec::is_empty)
            && delta.get("added").and_then(Value::as_array).is_none_or(Vec::is_empty)
            && delta.get("prepended").and_then(Value::as_array).is_none_or(Vec::is_empty)
            && delta.get("order").is_none();
        if empty {
            return previous.to_vec();
        }
        let id = |v: &Value| v["id"].as_str().unwrap_or("").to_string();
        if let Some(order) = delta.get("order").and_then(Value::as_array) {
            let mut by_id: HashMap<String, Value> = previous.iter().map(|r| (id(r), r.clone())).collect();
            for record in delta
                .get("replaced")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .chain(delta.get("added").and_then(Value::as_array).into_iter().flatten())
            {
                by_id.insert(id(record), record.clone());
            }
            for patch in delta.get("appended").and_then(Value::as_array).into_iter().flatten() {
                let key = id(patch);
                if let Some(before) = by_id.get(&key).cloned() {
                    by_id.insert(key, apply_entry_append(&before, patch));
                }
            }
            for patch in delta.get("patched").and_then(Value::as_array).into_iter().flatten() {
                let key = id(patch);
                if let Some(before) = by_id.get(&key).cloned() {
                    by_id.insert(key, apply_run_patch(&before, patch));
                }
            }
            return order.iter().filter_map(|i| by_id.get(i.as_str().unwrap_or("")).cloned()).collect();
        }
        let drop = delta.get("drop").and_then(Value::as_u64).unwrap_or(0) as usize;
        let mut next: Vec<Value> = delta.get("prepended").and_then(Value::as_array).cloned().unwrap_or_default();
        next.extend_from_slice(&previous[drop.min(previous.len())..]);
        for record in delta.get("replaced").and_then(Value::as_array).into_iter().flatten() {
            if let Some(at) = next.iter().rposition(|r| id(r) == id(record)) {
                next[at] = record.clone();
            }
        }
        for patch in delta.get("appended").and_then(Value::as_array).into_iter().flatten() {
            if let Some(at) = next.iter().rposition(|r| id(r) == id(patch)) {
                next[at] = apply_entry_append(&next[at], patch);
            }
        }
        for patch in delta.get("patched").and_then(Value::as_array).into_iter().flatten() {
            if let Some(at) = next.iter().rposition(|r| id(r) == id(patch)) {
                next[at] = apply_run_patch(&next[at], patch);
            }
        }
        next.extend(delta.get("added").and_then(Value::as_array).into_iter().flatten().cloned());
        next
    }

    fn apply_session(previous: Option<&Value>, delta: &Value) -> Option<Value> {
        if let Some(session) = delta.get("session") {
            return Some(session.clone());
        }
        let previous = previous?;
        let mut next = previous.as_object().cloned().unwrap_or_default();
        if let Some(set) = delta.get("set").and_then(Value::as_object) {
            for (key, value) in set {
                next.insert(key.clone(), value.clone());
            }
        }
        for key in delta.get("unset").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if !matches!(key, "logs" | "graphRuns" | "id") {
                next.shift_remove(key);
            }
        }
        if let Some(logs) = delta.get("logs") {
            let old = previous["logs"].as_array().cloned().unwrap_or_default();
            next.insert("logs".into(), Value::Array(apply_list(&old, logs)));
        }
        if let Some(runs) = delta.get("graphRuns") {
            let old = previous.get("graphRuns").and_then(Value::as_array).cloned().unwrap_or_default();
            let runs = apply_list(&old, runs);
            if runs.is_empty() {
                next.shift_remove("graphRuns");
            } else {
                next.insert("graphRuns".into(), Value::Array(runs));
            }
        }
        Some(Value::Object(next))
    }

    /// `reduce`'s delta case on the page's snapshot.
    fn apply(snapshot: &Value, delta: &Value) -> Value {
        let current: Vec<Value> = snapshot["sessions"].as_array().cloned().unwrap_or_default();
        let id = |v: &Value| v["id"].as_str().unwrap_or("").to_string();
        let changed = delta["sessions"].as_array().cloned().unwrap_or_default();
        let removed: Vec<String> =
            delta["removed"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
        let mut by_id: HashMap<String, Value> = current.iter().map(|s| (id(s), s.clone())).collect();
        for r in &removed {
            by_id.remove(r);
        }
        let mut added = vec![];
        for change in &changed {
            let key = change["id"].as_str().unwrap_or("").to_string();
            let before = by_id.get(&key).cloned();
            if let Some(session) = apply_session(before.as_ref(), change) {
                if before.is_none() {
                    added.push(session.clone());
                }
                by_id.insert(id(&session), session);
            }
        }
        let sessions: Vec<Value> = match delta.get("order").and_then(Value::as_array) {
            Some(order) => order.iter().filter_map(|i| by_id.get(i.as_str().unwrap_or("")).cloned()).collect(),
            None => current.iter().filter(|s| by_id.contains_key(&id(s))).map(|s| by_id[&id(s)].clone()).chain(added).collect(),
        };
        let mut next = match delta.get("state") {
            Some(state) => state.as_object().cloned().unwrap_or_default(),
            None => snapshot.as_object().cloned().unwrap_or_default(),
        };
        next.insert("sessions".into(), Value::Array(sessions));
        Value::Object(next)
    }

    /// Compared as the page reads it: objects by their fields whatever the order (JS objects keep insertion order, which no
    /// view reads), JSON numbers as numbers — and without the run fields C#'s `SameRun` does not compare (`advisor`,
    /// `configuredAdvisor`, `stepsCarried`): a change to those alone is not sent (C# behaviour, kept), so the page may hold an
    /// older value of them until something else of that run changes.
    fn page_equal(a: &Value, b: &Value) -> bool {
        fn strip(value: &Value) -> Value {
            let mut value = value.clone();
            for session in value["sessions"].as_array_mut().into_iter().flatten() {
                // The page drops an emptied run list (delta.ts applySessionDelta); a normalized state never holds one.
                if session.get("graphRuns").and_then(Value::as_array).is_some_and(Vec::is_empty)
                    && let Some(fields) = session.as_object_mut()
                {
                    fields.shift_remove("graphRuns");
                }
                for run in session.get_mut("graphRuns").and_then(Value::as_array_mut).into_iter().flatten() {
                    if let Some(run) = run.as_object_mut() {
                        for key in ["advisor", "configuredAdvisor", "stepsCarried"] {
                            run.shift_remove(key);
                        }
                    }
                }
            }
            value
        }
        strip(a) == strip(b)
    }

    // ── random states and changes ───────────────────────────────────────────────────────────────────────────────────

    struct Random(u64);
    impl Random {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
        fn chance(&mut self, percent: u64) -> bool {
            self.below(100) < percent
        }
    }

    fn entry(r: &mut Random, n: u64) -> Value {
        let kinds = ["user", "assistant", "output", "error"];
        let mut e = json!({"id": format!("e{n}"), "kind": (kinds[r.below(4) as usize]), "text": format!("text {} {}", n, r.below(1000)), "timestamp": "2026-11-13T10:00:00Z"});
        if r.chance(20) {
            e["activity"] = json!({"id": format!("a{n}"), "provider": "claude", "kind": "command", "state": "completed", "summary": format!("s{}", r.below(9)), "durationMs": r.below(5000) as f64 / 4.0});
            // MC-330: every third one with an output longer than the page's preview.
            if n.is_multiple_of(3) {
                e["activity"]["output"] = json!(format!("line 1\nline 2\n{}", "o".repeat(n as usize % 400)));
            }
        }
        e
    }

    fn run(r: &mut Random, n: u64) -> Value {
        let agents: Vec<Value> = (0..r.below(3))
            .map(|i| json!({"id": format!("ag{n}-{i}"), "title": format!("t{}", r.below(5)), "input": "in", "status": (["running", "completed"][r.below(2) as usize]), "entries": [], "outputFile": if r.chance(50) { json!("C:\\out.txt") } else { Value::Null }}))
            .collect();
        json!({"id": format!("r{n}"), "input": format!("req {n}"), "status": (["running", "completed", "error"][r.below(3) as usize]), "rootEntries": [], "agents": agents, "resultEntries": [], "provider": "claude", "advisor": if r.chance(30) { json!({"model": "opus", "calls": []}) } else { Value::Null }})
    }

    fn mutate(r: &mut Random, state: &mut Value, counter: &mut u64) {
        let sessions = state["sessions"].as_array_mut().unwrap();
        match r.below(14) {
            0 => {
                *counter += 1;
                sessions.push(json!({"id": format!("s{counter}"), "workspaceId": "w1", "title": "new", "logs": [], "createdAt": "2026-11-13T00:00:00Z"}));
            }
            1 if !sessions.is_empty() => {
                let at = r.below(sessions.len() as u64) as usize;
                sessions.remove(at);
            }
            2 if sessions.len() > 1 => {
                let a = r.below(sessions.len() as u64) as usize;
                let b = r.below(sessions.len() as u64) as usize;
                sessions.swap(a, b);
            }
            3 => state["theme"] = json!(["light", "dark"][r.below(2) as usize]),
            4 => state["sidebarWidth"] = json!(210.0 + r.below(150) as f64 + 0.5),
            _ if !sessions.is_empty() => {
                let at = r.below(sessions.len() as u64) as usize;
                let s = &mut sessions[at];
                match r.below(10) {
                    0 => s["title"] = json!(format!("title {}", r.below(50))),
                    1 => s["status"] = json!(["idle", "running", "completed", "stopped"][r.below(4) as usize]),
                    2 => {
                        *counter += 1;
                        let e = entry(r, *counter);
                        s["logs"].as_array_mut().unwrap().push(e);
                    }
                    3 => {
                        // The last entry streamed.
                        if let Some(last) = s["logs"].as_array_mut().unwrap().last_mut() {
                            last["text"] = json!(format!("{} more", last["text"].as_str().unwrap_or("")));
                        }
                    }
                    4 => {
                        // Retention trims the front.
                        let logs = s["logs"].as_array_mut().unwrap();
                        let n = r.below(3) as usize;
                        logs.drain(..n.min(logs.len()));
                    }
                    5 => {
                        let logs = s["logs"].as_array_mut().unwrap();
                        if logs.len() > 2 {
                            let at = r.below(logs.len() as u64) as usize;
                            logs.remove(at);
                        }
                    }
                    6 => {
                        *counter += 1;
                        let new_run = run(r, *counter);
                        let runs = s.as_object_mut().unwrap().entry("graphRuns").or_insert(json!([]));
                        runs.as_array_mut().unwrap().push(new_run);
                    }
                    7 => {
                        if let Some(runs) = s.get_mut("graphRuns").and_then(Value::as_array_mut)
                            && let Some(last) = runs.last_mut()
                        {
                            last["status"] = json!(["running", "completed", "error"][r.below(3) as usize]);
                            last["advisor"] = json!({"model": format!("m{}", r.below(3)), "calls": []});
                        }
                    }
                    8 => {
                        if r.chance(50) {
                            s["draft"] = json!(format!("draft {}", r.below(9)));
                        } else {
                            s.as_object_mut().unwrap().remove("draft");
                            s["resumeId"] = json!(format!("resume-{}", r.below(9)));
                        }
                    }
                    _ => {
                        if let Some(runs) = s.get_mut("graphRuns").and_then(Value::as_array_mut)
                            && !runs.is_empty()
                        {
                            runs.remove(0);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn read(state: &Value) -> AppSnapshot {
        AppSnapshot::read(state).unwrap()
    }

    /// Random edits, each state read anew (every pane a new object, as a normalize makes them): the page that applies each delta
    /// holds exactly the next snapshot, and a state that did not change sends nothing.
    #[test]
    fn applying_the_deltas_reaches_every_snapshot() {
        for seed in 1..=40u64 {
            let mut r = Random(0x2545_F491_4F6C_DD1D ^ seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut counter = 0;
            let mut state = json!({"version": 1, "workspaces": [{"id": "w1", "name": "W", "path": "C:\\w", "createdAt": "2026-11-13T00:00:00Z"}], "sessions": []});
            for _ in 0..3 {
                mutate(&mut r, &mut state, &mut counter);
            }
            let mut bridge = Bridge::default();
            let first = read(&state);
            let pushed: Value = serde_json::from_str(&bridge.snapshot(&first, 0)).unwrap();
            let mut page = pushed["snapshot"].clone();
            for step in 1..=60u64 {
                let unchanged = r.chance(10);
                if !unchanged {
                    mutate(&mut r, &mut state, &mut counter);
                }
                let next = read(&state);
                let expected: Value = serde_json::from_str(&page_snapshot(&next)).unwrap();
                if let Some(text) = bridge.flush(&next, step) {
                    let delta: Value = serde_json::from_str(&text).unwrap();
                    assert_eq!(delta["kind"], "delta");
                    page = apply(&page, &delta);
                }
                assert!(page_equal(&page, &expected), "seed {seed} step {step}: the page holds\n{page}\nnot\n{expected}");
                if unchanged {
                    // Read anew but the same: no delta.
                    assert!(bridge.flush(&read(&state), step + 1000).is_none(), "seed {seed} step {step}: an unchanged state sent a delta");
                }
            }
        }
    }

    #[test]
    fn a_streamed_line_sends_only_that_line() {
        let state = json!({"version": 1, "workspaces": [{"id": "w1", "path": "C:\\w", "createdAt": "t"}], "sessions": [{"id": "s1", "workspaceId": "w1", "createdAt": "t", "logs": [
            {"id": "e1", "kind": "user", "text": "hi", "timestamp": "t"}, {"id": "e2", "kind": "assistant", "text": "hel", "timestamp": "t"}]}]});
        let mut bridge = Bridge::default();
        bridge.snapshot(&read(&state), 0);
        let mut next = state.clone();
        next["sessions"][0]["logs"][1]["text"] = json!("hello");
        let delta = bridge.flush(&read(&next), 1).unwrap();
        assert_eq!(
            delta,
            r#"{"kind":"delta","rev":2,"baseRev":1,"sessions":[{"id":"s1","logs":{"replaced":[{"id":"e2","kind":"assistant","text":"hello","timestamp":"t"}]}}],"removed":[]}"#
        );
    }

    /// MC-330: a tool output longer than the preview reaches the page cut, with its size, in the snapshot and in a delta's added or
    /// replaced entry; the host's state keeps it whole.
    #[test]
    fn tool_outputs_reach_the_page_as_previews() {
        let long = format!("first\nsecond\n{}", "x".repeat(8000));
        let tool = |id: &str, output: &str| {
            json!({"id": id, "kind": "assistant", "text": "", "timestamp": "t",
            "activity": {"id": format!("a-{id}"), "provider": "claude", "kind": "command", "state": "completed", "summary": "ls", "output": output}})
        };
        let state = json!({"version": 1, "workspaces": [{"id": "w1", "path": "C:\\w", "createdAt": "t"}], "sessions": [{"id": "s1", "workspaceId": "w1", "createdAt": "t",
            "logs": [tool("e1", &long), tool("e2", "ok")]}]});
        let mut bridge = Bridge::default();
        let snapshot: Value = serde_json::from_str(&bridge.snapshot(&read(&state), 0)).unwrap();
        let logs = &snapshot["snapshot"]["sessions"][0]["logs"];
        assert_eq!(logs[0]["activity"]["output"], "first\nsecond");
        assert_eq!(logs[0]["activity"]["outputBytes"], long.len());
        assert_eq!(logs[0]["activity"]["outputCut"], true);
        assert_eq!(logs[1]["activity"]["output"], "ok");
        assert!(logs[1]["activity"].get("outputCut").is_none());
        let mut next = state.clone();
        next["sessions"][0]["logs"].as_array_mut().unwrap().push(tool("e3", &long));
        next["sessions"][0]["logs"][1] = tool("e2", &long);
        let delta = bridge.flush(&read(&next), 1).unwrap();
        assert!(!delta.contains(&"x".repeat(100)) && delta.contains("\"outputCut\":true"), "{delta}");
        assert!(read(&next).sessions()[0].logs()[2].activity.as_ref().and_then(|a| a.output.as_deref()) == Some(long.as_str()));
    }

    #[test]
    fn output_files_never_reach_the_page() {
        let state = json!({"version": 1, "workspaces": [{"id": "w1", "path": "C:\\w", "createdAt": "t"}], "sessions": [{"id": "s1", "workspaceId": "w1", "createdAt": "t",
            "graphRuns": [{"id": "r1", "agents": [{"id": "a1", "outputFile": "C:\\secret.txt"}]}]}]});
        let mut bridge = Bridge::default();
        assert!(!bridge.snapshot(&read(&state), 0).contains("secret"));
        let mut next = state.clone();
        next["sessions"][0]["graphRuns"][0]["status"] = json!("completed");
        let delta = bridge.flush(&read(&next), 1).unwrap();
        assert!(delta.contains("\"graphRuns\":{\"replaced\"") && !delta.contains("secret"), "{delta}");
    }

    /// P1-PERF-2: pane-only streaming ticks skip both `state_json` and `fields()` reparsing while emitting identical deltas,
    /// and a subsequent scalar field or top-level state change still emits the exact `set`/`unset`/`state` delta.
    #[test]
    fn streaming_ticks_skip_state_json_and_field_reparsing() {
        let mut state = json!({
            "version": 1,
            "workspaces": [{"id": "w1", "name": "W", "path": "C:\\w", "createdAt": "t"}],
            "paneLayoutModes": {"w1": "grid", "w2": "tabs"},
            "sessions": [{
                "id": "s1",
                "workspaceId": "w1",
                "title": "Agent",
                "resumeId": "res-1",
                "createdAt": "t",
                "logs": [{"id": "e0", "kind": "user", "text": "hi", "timestamp": "t"}]
            }]
        });
        let mut bridge = Bridge::default();
        let initial = read(&state);
        let pushed: Value = serde_json::from_str(&bridge.snapshot(&initial, 0)).unwrap();
        let mut page = pushed["snapshot"].clone();
        assert_eq!(bridge.state_json_calls, 1, "snapshot computes state_json once");
        assert_eq!(bridge.fields_calls, 0);

        // 25 streaming ticks: append entries and stream tokens onto the last entry.
        for tick in 1..=25u64 {
            let logs = state["sessions"][0]["logs"].as_array_mut().unwrap();
            if tick % 2 == 1 {
                logs.push(json!({"id": format!("e{tick}"), "kind": "assistant", "text": "tok", "timestamp": "t"}));
            } else {
                let last = logs.last_mut().unwrap();
                last["text"] = json!(format!("{} + {tick}", last["text"].as_str().unwrap()));
            }
            let next = read(&state);
            let text = bridge.flush(&next, tick).expect("streaming tick emits a delta");
            let delta: Value = serde_json::from_str(&text).unwrap();
            assert!(delta.get("state").is_none(), "pane-only tick omits top-level state");
            assert!(delta["sessions"][0].get("set").is_none(), "pane-only tick omits set");
            assert!(delta["sessions"][0].get("unset").is_none(), "pane-only tick omits unset");
            page = apply(&page, &delta);
            let expected: Value = serde_json::from_str(&page_snapshot(&next)).unwrap();
            assert!(page_equal(&page, &expected), "tick {tick} mismatch");
        }
        assert_eq!(bridge.state_json_calls, 1, "zero extra state_json calls across 25 streaming ticks");
        assert_eq!(bridge.fields_calls, 0, "zero fields() reparses across 25 streaming ticks");

        // Now mutate a scalar field AND unset another: must detect and emit exact set/unset.
        state["sessions"][0]["title"] = json!("Renamed");
        state["sessions"][0].as_object_mut().unwrap().shift_remove("resumeId");
        let next = read(&state);
        let text = bridge.flush(&next, 26).unwrap();
        let delta: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(delta["sessions"][0]["set"]["title"], json!("Renamed"));
        assert_eq!(delta["sessions"][0]["unset"], json!(["resumeId"]));
        assert_eq!(bridge.state_json_calls, 1, "scalar pane edit still skips state_json");
        assert_eq!(bridge.fields_calls, 2, "fields() computed once for previous and once for next");
        page = apply(&page, &delta);
        assert!(page_equal(&page, &serde_json::from_str(&page_snapshot(&next)).unwrap()));

        // Another streaming tick after `sent_fields` is warm: still zero extra `fields()` calls, and cache stays valid.
        state["sessions"][0]["logs"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "e27", "kind": "assistant", "text": "more", "timestamp": "t"}));
        let next = read(&state);
        let text = bridge.flush(&next, 27).unwrap();
        let delta: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(bridge.fields_calls, 2, "warm cache skips fields() on subsequent streaming tick");
        page = apply(&page, &delta);
        assert!(page_equal(&page, &serde_json::from_str(&page_snapshot(&next)).unwrap()));

        // Scalar change right after warm streaming tick: reuses cached `before` so only 1 new `fields()` call!
        state["sessions"][0]["title"] = json!("Renamed Again");
        let next = read(&state);
        let text = bridge.flush(&next, 28).unwrap();
        let delta: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(delta["sessions"][0]["set"]["title"], json!("Renamed Again"));
        assert_eq!(bridge.fields_calls, 3, "reused cached before fields via Arc pointer refresh");
        page = apply(&page, &delta);
        assert!(page_equal(&page, &serde_json::from_str(&page_snapshot(&next)).unwrap()));

        // Reordering IndexMap keys on AppSnapshot MUST be detected (JSON key order differs!).
        let mut reordered = read(&state);
        let mut modes = indexmap::IndexMap::new();
        modes.insert("w2".into(), Some("tabs".into()));
        modes.insert("w1".into(), Some("grid".into()));
        reordered.pane_layout_modes = Some(modes);
        let text = bridge.flush(&reordered, 29).expect("reordered IndexMap emits state delta");
        let delta: Value = serde_json::from_str(&text).unwrap();
        assert!(delta.get("state").is_some(), "reordered map emits state");
        assert_eq!(bridge.state_json_calls, 2);
    }

    /// P1-PERF-2: `diff` fast paths (empty, append-only, tail edit, small/large front-trim, dropped-id reappearance,
    /// middle edits/insertions/deletions, reorders, duplicates) match `apply_list` identically.
    #[test]
    fn diff_fast_paths_match_all_list_transitions() {
        let make = |items: &[(&str, &str)]| -> Vec<LogEntry> {
            items.iter().map(|(id, text)| LogEntry::new((*id).into(), "assistant", (*text).into(), "t".into(), None)).collect()
        };
        let to_values = |entries: &[LogEntry]| -> Vec<Value> {
            entries
                .iter()
                .map(|e| {
                    let mut out = JsonOut::new();
                    mighty_core::Wire::write(e, &mut out);
                    serde_json::from_str(&out.finish()).unwrap()
                })
                .collect()
        };
        type DiffCase<'a> = (&'a str, Vec<(&'a str, &'a str)>, Vec<(&'a str, &'a str)>, bool);
        let cases: Vec<DiffCase<'_>> = vec![
            ("both empty", vec![], vec![], true),
            ("empty to non-empty", vec![], vec![("e1", "a"), ("e2", "b")], true),
            ("non-empty to empty", vec![("e1", "a"), ("e2", "b")], vec![], true),
            ("identical", vec![("e1", "a"), ("e2", "b")], vec![("e1", "a"), ("e2", "b")], true),
            ("append only", vec![("e1", "a")], vec![("e1", "a"), ("e2", "b"), ("e3", "c")], true),
            ("tail stream + append", vec![("e1", "a"), ("e2", "b")], vec![("e1", "a"), ("e2", "b2"), ("e3", "c")], true),
            ("middle edit", vec![("e1", "a"), ("e2", "b"), ("e3", "c")], vec![("e1", "a"), ("e2", "B"), ("e3", "c")], true),
            ("small front trim + append", vec![("e1", "a"), ("e2", "b"), ("e3", "c")], vec![("e3", "c2"), ("e4", "d")], true),
            (
                "large front trim (>4) + append",
                vec![("e1", "1"), ("e2", "2"), ("e3", "3"), ("e4", "4"), ("e5", "5"), ("e6", "6")],
                vec![("e6", "6b"), ("e7", "7")],
                true,
            ),
            (
                "dropped id reappears (small drop)",
                vec![("e1", "a"), ("e2", "b"), ("e3", "c")],
                vec![("e2", "b"), ("e3", "c"), ("e1", "a")],
                false,
            ),
            (
                "dropped id reappears (large drop)",
                vec![("e1", "1"), ("e2", "2"), ("e3", "3"), ("e4", "4"), ("e5", "5"), ("e6", "6")],
                vec![("e6", "6"), ("e2", "2")],
                false,
            ),
            ("middle delete", vec![("e1", "a"), ("e2", "b"), ("e3", "c")], vec![("e1", "a"), ("e3", "c")], false),
            ("middle insert", vec![("e1", "a"), ("e3", "c")], vec![("e1", "a"), ("e2", "b"), ("e3", "c")], false),
            ("shrink from end", vec![("e1", "a"), ("e2", "b")], vec![("e1", "a")], false),
            ("swap", vec![("e1", "a"), ("e2", "b")], vec![("e2", "b"), ("e1", "a")], false),
            ("complete replacement", vec![("e1", "a"), ("e2", "b")], vec![("e3", "c"), ("e4", "d")], true),
            // MC-329: a log window that grew.
            ("prepend", vec![("e3", "c"), ("e4", "d")], vec![("e1", "a"), ("e2", "b"), ("e3", "c"), ("e4", "d")], true),
            (
                "prepend + tail stream + append",
                vec![("e3", "c"), ("e4", "d")],
                vec![("e2", "b"), ("e3", "c"), ("e4", "D"), ("e5", "e")],
                true,
            ),
            ("prepend with a kept id again", vec![("e3", "c"), ("e4", "d")], vec![("e4", "d"), ("e3", "c"), ("e4", "d")], false),
            ("prepend with a gap", vec![("e3", "c"), ("e4", "d")], vec![("e1", "a"), ("e3", "c"), ("e5", "e"), ("e4", "d")], false),
        ];
        for (name, prev_spec, next_spec, expect_simple) in cases {
            let prev = make(&prev_spec);
            let next = make(&next_spec);
            let change = diff(&prev, &next, LogEntry::id, same_entry);
            assert_eq!(change.order.is_none(), expect_simple, "case {name}: order presence");
            let mut out = JsonOut::new();
            out.begin_object();
            write_list(&mut out, "list", &change, |out, e| mighty_core::Wire::write(e, out));
            out.end_object();
            let delta: Value = serde_json::from_str(&out.finish()).unwrap();
            let applied = apply_list(&to_values(&prev), &delta["list"]);
            assert_eq!(applied, to_values(&next), "case {name}: applied delta must match next");
        }
    }

    /// MC-301: long streaming entries emit compact `appended` text suffixes and `graphRuns` emit nested `patched`
    /// deltas instead of resending the entire entry or graph run, and wire revisions advance contiguously.
    #[test]
    fn streaming_uses_append_and_nested_graph_run_patches_with_contiguous_revs() {
        let long_prefix = "Line 0: the answer starts with a long enough paragraph to exceed the append threshold cleanly.\n";
        let mut state = json!({
            "version": 1,
            "workspaces": [{"id": "w1", "name": "W", "path": "C:\\w", "createdAt": "t"}],
            "sessions": [{
                "id": "s1",
                "workspaceId": "w1",
                "status": "running",
                "createdAt": "t",
                "logs": [
                    {"id": "e0", "kind": "user", "text": "hi", "timestamp": "t"},
                    {"id": "e1", "kind": "assistant", "text": long_prefix, "timestamp": "t0"}
                ],
                "graphRuns": [{
                    "id": "r1",
                    "input": "hi",
                    "status": "running",
                    "provider": "claude",
                    "rootEntries": [
                        {"id": "e1", "kind": "assistant", "text": long_prefix, "timestamp": "t0"}
                    ],
                    "agents": [{"id": "a1", "title": "worker", "input": "big context payload ".repeat(50), "status": "running", "entries": []}],
                    "resultEntries": []
                }]
            }]
        });
        let mut bridge = Bridge::default();
        let snap: Value = serde_json::from_str(&bridge.snapshot(&read(&state), 0)).unwrap();
        assert_eq!(snap["rev"], 1);
        let mut page = snap["snapshot"].clone();

        let mut text = long_prefix.to_string();
        let mut total_bytes = 0usize;
        for step in 1..=200u64 {
            let chunk = format!("Line {step}: the answer goes on with a sentence long enough to wrap in a narrow pane.\n");
            text.push_str(&chunk);
            let ts = format!("t{step}");
            state["sessions"][0]["logs"][1]["text"] = json!(text);
            state["sessions"][0]["logs"][1]["timestamp"] = json!(ts);
            state["sessions"][0]["graphRuns"][0]["rootEntries"][0]["text"] = json!(text);
            state["sessions"][0]["graphRuns"][0]["rootEntries"][0]["timestamp"] = json!(ts);
            let next = read(&state);
            let report = bridge.flush_with_visibility(&next, step, None);
            assert!(report.only_running_list_changes, "step {step} keeps shell card unchanged");
            let raw = report.delta.expect("step emits delta");
            total_bytes += raw.len();
            let delta: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(delta["baseRev"], step);
            assert_eq!(delta["rev"], step + 1);
            assert!(delta["sessions"][0]["logs"].get("appended").is_some(), "logs uses appended: {raw}");
            assert!(delta["sessions"][0]["logs"].get("replaced").is_none(), "logs skips full replaced: {raw}");
            assert!(delta["sessions"][0]["graphRuns"].get("patched").is_some(), "graphRuns uses patched: {raw}");
            assert!(delta["sessions"][0]["graphRuns"].get("replaced").is_none(), "graphRuns skips full replaced: {raw}");
            page = apply(&page, &delta);
            let expected: Value = serde_json::from_str(&page_snapshot(&next)).unwrap();
            assert!(page_equal(&page, &expected), "step {step} round-trip mismatch");
        }
        // Each of the 200 streaming deltas stays tiny (~350-450 B) instead of growing to 16+ KB x 2.
        assert!(total_bytes < 110_000, "200 streaming deltas should be < 110 KB total, got {total_bytes} B");

        // Resync snapshot keeps wire_rev monotonically increasing.
        let resync: Value = serde_json::from_str(&bridge.resync_snapshot(&read(&state), 200)).unwrap();
        assert_eq!(resync["kind"], "snapshot");
        assert_eq!(resync["rev"], 202);
        assert_eq!(bridge.wire_rev(), 202);
    }

    /// MC-301: hidden panes defer list-only streaming deltas until visible (or catch-up) while still emitting scalar changes.
    #[test]
    fn hidden_panes_defer_streaming_deltas_and_catch_up_when_visible() {
        let mut state = json!({
            "version": 1,
            "workspaces": [{"id": "w1", "name": "W", "path": "C:\\w", "createdAt": "t"}],
            "sessions": [
                {"id": "s1", "workspaceId": "w1", "status": "idle", "createdAt": "t", "logs": []},
                {"id": "s2", "workspaceId": "w1", "status": "running", "createdAt": "t", "logs": [
                    {"id": "e1", "kind": "assistant", "text": "Line 0: initial paragraph long enough to exceed sixty four bytes cleanly.\n", "timestamp": "t0"}
                ]}
            ]
        });
        let mut bridge = Bridge::default();
        let snap: Value = serde_json::from_str(&bridge.snapshot(&read(&state), 0)).unwrap();
        let mut page = snap["snapshot"].clone();

        // Only s1 is visible; s2 streams 10 chunks while hidden -> deferred (0 deltas emitted).
        let visible_s1: HashSet<String> = HashSet::from(["s1".to_string()]);
        let mut text = state["sessions"][1]["logs"][0]["text"].as_str().unwrap().to_string();
        for step in 1..=10u64 {
            text.push_str(&format!("hidden chunk {step}\n"));
            state["sessions"][1]["logs"][0]["text"] = json!(text);
            let report = bridge.flush_with_visibility(&read(&state), step, Some(&visible_s1));
            assert!(report.delta.is_none(), "step {step}: hidden pane list-only stream is deferred");
            assert!(report.deferred_hidden);
            assert!(bridge.has_deferred_hidden());
        }

        // Scalar change on hidden pane s2 (status -> completed) STILL flushes immediately so sidebar/tabs update!
        state["sessions"][1]["status"] = json!("completed");
        let status_report = bridge.flush_with_visibility(&read(&state), 11, Some(&visible_s1));
        let status_delta: Value = serde_json::from_str(&status_report.delta.expect("scalar change flushes")).unwrap();
        assert_eq!(status_delta["sessions"][0]["id"], "s2");
        assert_eq!(status_delta["sessions"][0]["set"]["status"], "completed");
        page = apply(&page, &status_delta);
        assert_eq!(page["sessions"][1]["status"], "completed");
        assert!(!bridge.has_deferred_hidden());

        // Stream again on s2 while hidden, then switch visibility to s2 -> single catch-up delta brings page to exact state.
        for step in 12..=15u64 {
            text.push_str(&format!("second hidden chunk {step}\n"));
            state["sessions"][1]["logs"][0]["text"] = json!(text);
            let report = bridge.flush_with_visibility(&read(&state), step, Some(&visible_s1));
            assert!(report.delta.is_none());
            assert!(report.deferred_hidden);
        }
        let visible_s2: HashSet<String> = HashSet::from(["s2".to_string()]);
        let catchup = bridge.flush_with_visibility(&read(&state), 15, Some(&visible_s2));
        assert!(!catchup.deferred_hidden);
        let catchup_delta: Value = serde_json::from_str(&catchup.delta.expect("becoming visible sends catch-up")).unwrap();
        page = apply(&page, &catchup_delta);
        assert!(page_equal(&page, &serde_json::from_str(&page_snapshot(&read(&state))).unwrap()));
    }

    // ── MC-329: log windows ────────────────────────────────────────────────────────────────────────────────────────────

    fn long_state(panes: &[(&str, usize)]) -> Value {
        let sessions: Vec<Value> = panes
            .iter()
            .map(|(id, count)| {
                let logs: Vec<Value> = (0..*count)
                    .map(|n| json!({"id": format!("{id}-e{n}"), "kind": if n % 2 == 0 { "user" } else { "assistant" }, "text": format!("entry {n}"), "timestamp": "t"}))
                    .collect();
                json!({"id": id, "workspaceId": "w1", "status": "idle", "createdAt": "t", "logs": logs})
            })
            .collect();
        json!({"version": 1, "workspaces": [{"id": "w1", "path": "C:\\w", "createdAt": "t"}], "sessions": sessions})
    }

    fn screen(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    /// A snapshot carries each pane's window and `logsBefore`; a pane short of its window is sent whole, without the field.
    #[test]
    fn graph_windows_reach_the_page_in_order() {
        let mut raw = long_state(&[("s1", 1)]);
        let runs: Vec<_> = (0..70).map(|i| json!({"id":format!("r{i}"),"input":format!("request {i}"),"status":"completed"})).collect();
        raw["sessions"][0]["graphRuns"] = json!(runs);
        let state = read(&raw);
        let mut bridge = Bridge::default();
        bridge.set_on_screen(screen(&["s1"]));
        let mut page = serde_json::from_str::<Value>(&bridge.snapshot(&state, 0)).unwrap()["snapshot"].clone();
        assert_eq!(page["sessions"][0]["graphRuns"][0]["id"], "r38");
        for start in [6, 0, 38] {
            if start == 38 {
                bridge.set_on_screen(screen(&[]));
            } else {
                assert!(bridge.extend_graph(&state.sessions()[0]));
            }
            let delta = serde_json::from_str(&bridge.flush(&state, 0).unwrap()).unwrap();
            page = apply(&page, &delta);
            assert_eq!(page["sessions"][0]["graphRuns"][0]["id"], format!("r{start}"));
            assert_eq!(page["sessions"][0]["graphRuns"].as_array().unwrap().len(), 70 - start);
        }
        raw["sessions"][0]["graphRuns"][3]["status"] = json!("running");
        assert_eq!(bridge.graph_start(&read(&raw).sessions()[0]), 3);
    }

    #[test]
    fn graph_window_expands_and_releases_without_touching_the_source() {
        let runs: Vec<_> = (0..70).map(|n| serde_json::json!({"id":format!("r{n}"),"status":"completed"})).collect();
        let pane =
            RunSession::read(&serde_json::json!({"id":"s","kind":"claude","workspaceId":"w","createdAt":"t","graphRuns":runs})).unwrap();
        let mut bridge = Bridge::default();
        assert_eq!(bridge.graph_start(&pane), 38);
        assert!(bridge.extend_graph(&pane));
        assert_eq!(bridge.graph_start(&pane), 6);
        assert!(bridge.extend_graph(&pane));
        assert_eq!(bridge.graph_start(&pane), 0);
        bridge.set_on_screen(HashSet::new());
        assert_eq!(bridge.graph_start(&pane), 38);
        assert_eq!(pane.graph_runs().len(), 70);
    }

    #[test]
    fn a_snapshot_carries_only_the_windows() {
        let state = read(&long_state(&[("s1", 300), ("s2", 300), ("s3", 10)]));
        let mut bridge = Bridge::default();
        bridge.set_on_screen(screen(&["s1"]));
        let pushed: Value = serde_json::from_str(&bridge.snapshot(&state, 0)).unwrap();
        let sessions = pushed["snapshot"]["sessions"].as_array().unwrap();
        assert_eq!(sessions[0]["logs"].as_array().unwrap().len(), VISIBLE_WINDOW);
        assert_eq!(sessions[0]["logsBefore"], 300 - VISIBLE_WINDOW);
        assert_eq!(sessions[0]["logs"][0]["id"], format!("s1-e{}", 300 - VISIBLE_WINDOW));
        assert_eq!(sessions[1]["logs"].as_array().unwrap().len(), HIDDEN_WINDOW);
        assert_eq!(sessions[1]["logsBefore"], 300 - HIDDEN_WINDOW);
        assert_eq!(sessions[2]["logs"].as_array().unwrap().len(), 10);
        assert!(sessions[2].get("logsBefore").is_none());
        // A resync sends the same.
        let resync: Value = serde_json::from_str(&bridge.resync_snapshot(&state, 0)).unwrap();
        assert_eq!(resync["snapshot"], pushed["snapshot"]);
    }

    /// The page's copy of a pane is the pane with its log cut, every other field the same.
    #[test]
    fn a_projected_pane_is_the_pane_with_its_log_cut() {
        let mut state = long_state(&[("s1", 10)]);
        state["sessions"][0]["title"] = json!("kept");
        state["sessions"][0]["draft"] = json!("draft");
        let state = read(&state);
        let pane = &state.sessions()[0];
        let cut = projected(pane, 7);
        assert_eq!(*cut, RunSession { logs: Some(pane.logs()[7..].to_vec()), logs_before: 7, ..(**pane).clone() });
        assert!(Arc::ptr_eq(&projected(pane, 0), pane));
        assert_eq!(pane.with_log_window(99).logs().len(), 0);
    }

    /// An off-screen pane holds at most `HIDDEN_WINDOW_BYTES` of text, its last entry whatever its size.
    #[test]
    fn a_hidden_window_keeps_to_its_bytes() {
        let mut state = long_state(&[("s1", 40)]);
        for entry in state["sessions"][0]["logs"].as_array_mut().unwrap() {
            entry["text"] = json!("x".repeat(100 * 1024));
        }
        let mut bridge = Bridge::default();
        bridge.set_on_screen(screen(&[]));
        let state = read(&state);
        assert_eq!(bridge.window_start(&state.sessions()[0]), 38);
        let mut one = long_state(&[("s1", 3)]);
        one["sessions"][0]["logs"][2]["text"] = json!("x".repeat(400 * 1024));
        assert_eq!(bridge.window_start(&read(&one).sessions()[0]), 2);
    }

    /// A pane that comes on screen gets its older entries as `prepended` (no `order`) with its new `logsBefore`; one that leaves
    /// drops them; `extendLogWindow` grows the window by its step, at most the log, and the page then holds exactly the window.
    #[test]
    fn windows_grow_and_shrink_through_the_deltas() {
        let state = read(&long_state(&[("s1", 300), ("s2", 30)]));
        let mut bridge = Bridge::default();
        bridge.set_on_screen(screen(&["s2"]));
        let mut page: Value = serde_json::from_str::<Value>(&bridge.snapshot(&state, 0)).unwrap()["snapshot"].clone();
        assert_eq!(page["sessions"][0]["logsBefore"], 300 - HIDDEN_WINDOW);

        // On screen: the same revision, but the window changed.
        bridge.set_on_screen(screen(&["s1", "s2"]));
        let delta: Value = serde_json::from_str(&bridge.flush(&state, 0).expect("the grown window is sent")).unwrap();
        let change = &delta["sessions"][0];
        assert_eq!(change["id"], "s1");
        assert_eq!(change["set"]["logsBefore"], 300 - VISIBLE_WINDOW);
        assert_eq!(change["logs"]["prepended"].as_array().unwrap().len(), VISIBLE_WINDOW - HIDDEN_WINDOW);
        assert!(change["logs"].get("order").is_none() && change["logs"].get("added").is_none(), "{change}");
        page = apply(&page, &delta);
        assert!(page_equal(&page, &serde_json::from_str(&bridge.page_text(&state)).unwrap()));
        assert!(bridge.flush(&state, 0).is_none(), "nothing more to send");

        // Scrolled up: two steps, then capped at the log.
        for (step, expected) in [(1, 300 - VISIBLE_WINDOW - WINDOW_STEP), (2, 0)] {
            bridge.extend_window("s1", 300, WINDOW_STEP);
            let delta: Value = serde_json::from_str(&bridge.flush(&state, 0).unwrap()).unwrap();
            assert!(delta["sessions"][0]["logs"].get("prepended").is_some(), "step {step}: {delta}");
            page = apply(&page, &delta);
            assert_eq!(page["sessions"][0].get("logsBefore").and_then(Value::as_u64).unwrap_or(0), expected as u64);
            assert!(page_equal(&page, &serde_json::from_str(&bridge.page_text(&state)).unwrap()), "step {step}");
        }
        assert_eq!(page["sessions"][0]["logs"].as_array().unwrap().len(), 300);
        bridge.extend_window("s1", 300, WINDOW_STEP);
        assert!(bridge.flush(&state, 0).is_none(), "a whole log grows no further");

        // Off screen again: back to the hidden window, and the extension is forgotten.
        bridge.set_on_screen(screen(&["s2"]));
        let delta: Value = serde_json::from_str(&bridge.flush(&state, 0).unwrap()).unwrap();
        assert_eq!(delta["sessions"][0]["logs"]["drop"], 300 - HIDDEN_WINDOW);
        page = apply(&page, &delta);
        bridge.set_on_screen(screen(&["s1", "s2"]));
        page = apply(&page, &serde_json::from_str(&bridge.flush(&state, 0).unwrap()).unwrap());
        assert_eq!(page["sessions"][0]["logs"].as_array().unwrap().len(), VISIBLE_WINDOW);
        assert!(page_equal(&page, &serde_json::from_str(&bridge.page_text(&state)).unwrap()));
    }

    /// An ask for a hidden pane's older entries grows nothing and is forgotten at the next flush; an ask that comes just before
    /// its pane's first flush on screen (the select and the scroll in one frame) is kept.
    #[test]
    fn only_a_pane_on_screen_is_extended() {
        let state = read(&long_state(&[("s1", 300), ("s2", 300)]));
        let mut bridge = Bridge::default();
        bridge.set_on_screen(screen(&["s1"]));
        let mut page: Value = serde_json::from_str::<Value>(&bridge.snapshot(&state, 0)).unwrap()["snapshot"].clone();
        bridge.extend_window("s2", 300, WINDOW_STEP);
        bridge.set_on_screen(screen(&["s1"]));
        assert!(bridge.flush(&state, 0).is_none(), "a hidden pane's window does not grow");
        bridge.set_on_screen(screen(&["s1", "s2"]));
        page = apply(&page, &serde_json::from_str(&bridge.flush(&state, 0).unwrap()).unwrap());
        assert_eq!(page["sessions"][1]["logsBefore"], 300 - VISIBLE_WINDOW, "the forgotten ask does not come back on screen");

        // s2 hidden again, then selected and scrolled up before the flush that shows it.
        bridge.set_on_screen(screen(&["s1"]));
        page = apply(&page, &serde_json::from_str(&bridge.flush(&state, 0).unwrap()).unwrap());
        bridge.extend_window("s2", 300, WINDOW_STEP);
        bridge.set_on_screen(screen(&["s1", "s2"]));
        page = apply(&page, &serde_json::from_str(&bridge.flush(&state, 0).unwrap()).unwrap());
        assert_eq!(page["sessions"][1]["logsBefore"], 300 - VISIBLE_WINDOW - WINDOW_STEP);
        assert!(page_equal(&page, &serde_json::from_str(&bridge.page_text(&state)).unwrap()));
    }

    /// A streaming pane on screen with a full window: each new entry slides the window (drop one, add one) and moves
    /// `logsBefore`, without `order`.
    #[test]
    fn a_full_window_slides_as_entries_come() {
        let mut state = long_state(&[("s1", 200)]);
        let mut bridge = Bridge::default();
        bridge.set_on_screen(screen(&["s1"]));
        let mut page: Value = serde_json::from_str::<Value>(&bridge.snapshot(&read(&state), 0)).unwrap()["snapshot"].clone();
        for step in 1..=5u64 {
            state["sessions"][0]["logs"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id": format!("new{step}"), "kind": "assistant", "text": "more", "timestamp": "t"}));
            let delta: Value = serde_json::from_str(&bridge.flush(&read(&state), step).unwrap()).unwrap();
            let logs = &delta["sessions"][0]["logs"];
            assert_eq!(logs["drop"], 1);
            assert!(logs.get("order").is_none());
            assert_eq!(delta["sessions"][0]["set"]["logsBefore"], 200 + step - VISIBLE_WINDOW as u64);
            page = apply(&page, &delta);
            assert!(page_equal(&page, &serde_json::from_str(&bridge.page_text(&read(&state))).unwrap()));
        }
    }

    /// Random edits of long logs, panes coming on and off screen, windows extended, hidden panes held back and caught up: the
    /// page that applies each delta holds exactly the windows a snapshot would send.
    #[test]
    fn random_window_changes_reach_every_windowed_snapshot() {
        let mut prepends = 0;
        for seed in 1..=10u64 {
            let mut r = Random(0x9E37_79B9_7F4A_7C15 ^ seed.wrapping_mul(0x2545_F491_4F6C_DD1D));
            let mut state = long_state(&[("s1", 150), ("s2", 40), ("s3", 0), ("s4", 260)]);
            let mut counter = 1000;
            let ids = ["s1", "s2", "s3", "s4"];
            let mut bridge = Bridge::default();
            let mut shown = screen(&["s1"]);
            bridge.set_on_screen(shown.clone());
            let mut page: Value = serde_json::from_str::<Value>(&bridge.snapshot(&read(&state), 0)).unwrap()["snapshot"].clone();
            for step in 1..=120u64 {
                match r.below(10) {
                    0 => {
                        shown = ids.iter().filter(|_| r.chance(50)).map(|id| id.to_string()).collect();
                        bridge.set_on_screen(shown.clone());
                    }
                    1 => {
                        let at = r.below(4) as usize;
                        let len = state["sessions"][at]["logs"].as_array().unwrap().len();
                        bridge.extend_window(ids[at], len, 1 + r.below(150) as usize);
                    }
                    2 => {
                        // The host's cap trims the front.
                        let at = r.below(4) as usize;
                        let logs = state["sessions"][at]["logs"].as_array_mut().unwrap();
                        let n = (r.below(5) as usize).min(logs.len());
                        logs.drain(..n);
                    }
                    3 | 4 => {
                        let at = r.below(4) as usize;
                        if let Some(last) = state["sessions"][at]["logs"].as_array_mut().unwrap().last_mut() {
                            last["text"] = json!(format!("{} and more words to stream", last["text"].as_str().unwrap_or("")));
                        }
                    }
                    5 => {
                        let at = r.below(4) as usize;
                        state["sessions"][at]["status"] = json!(["idle", "running"][r.below(2) as usize]);
                    }
                    _ => {
                        let at = r.below(4) as usize;
                        for _ in 0..=r.below(3) {
                            counter += 1;
                            let e = entry(&mut r, counter);
                            state["sessions"][at]["logs"].as_array_mut().unwrap().push(e);
                        }
                    }
                }
                let next = read(&state);
                let catch_up = r.chance(30);
                let visible = if catch_up { None } else { Some(&shown) };
                if let Some(text) = bridge.flush_with_visibility(&next, step, visible).delta {
                    prepends += usize::from(text.contains("\"prepended\""));
                    page = apply(&page, &serde_json::from_str(&text).unwrap());
                }
                if catch_up || !bridge.has_deferred_hidden() {
                    let expected: Value = serde_json::from_str(&bridge.page_text(&next)).unwrap();
                    assert!(page_equal(&page, &expected), "seed {seed} step {step}: the page holds\n{page}\nnot\n{expected}");
                }
            }
        }
        assert!(prepends > 10, "windows grew by prepending ({prepends})");
    }
}
