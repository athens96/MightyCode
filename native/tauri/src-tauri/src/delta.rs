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
    pub replaced: Vec<&'a T>,
    pub added: Vec<&'a T>,
    pub order: Option<Vec<String>>,
}

impl<T> ListChange<'_, T> {
    pub fn empty(&self) -> bool {
        self.drop == 0 && self.replaced.is_empty() && self.added.is_empty() && self.order.is_none()
    }
}

/// `WebDelta.Diff` (delta.ts `diffList`): the usual changes (the last record streamed, records appended, the oldest trimmed) need
/// no order; any other change sends the whole id order.
pub fn diff<'a, T>(previous: &'a [T], next: &'a [T], id: impl Fn(&T) -> &str, same: impl Fn(&T, &T) -> bool) -> ListChange<'a, T> {
    if previous.is_empty() {
        return ListChange { drop: 0, replaced: Vec::new(), added: next.iter().collect(), order: None };
    }
    if next.is_empty() {
        return ListChange { drop: previous.len(), replaced: Vec::new(), added: Vec::new(), order: None };
    }
    if previous.len() == next.len() && std::ptr::eq(previous.as_ptr(), next.as_ptr()) {
        return ListChange { drop: 0, replaced: Vec::new(), added: Vec::new(), order: None };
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
                return ListChange { drop: 0, replaced, added, order: None };
            }
        }
    } else {
        let drop = previous.iter().position(|r| id(r) == first).unwrap_or(previous.len());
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
                return ListChange { drop, replaced, added, order: None };
            }
        }
    }
    // C#: old[id(record)] = record — the last of a repeated id.
    let mut old: HashMap<&str, &T> = HashMap::with_capacity(previous.len());
    for record in previous {
        old.insert(id(record), record);
    }
    let mut change = ListChange { drop: 0, replaced: Vec::new(), added: Vec::new(), order: None };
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
    for (key, items) in [("replaced", &change.replaced), ("added", &change.added)] {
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

/// `WebDelta.Write`: `next` as a change from `previous` (whose fields were `before`), or nothing when nothing the page holds changed.
pub fn write(out: &mut JsonOut, previous: &RunSession, before: &Map<String, Value>, next: &RunSession, after: &Map<String, Value>) -> bool {
    let set: Vec<(&String, &Value)> = after.iter().filter(|(key, value)| before.get(*key) != Some(*value)).collect();
    let unset: Vec<String> = before.keys().filter(|key| !after.contains_key(*key)).cloned().collect();
    let logs = diff(previous.logs(), next.logs(), LogEntry::id, same_entry);
    let runs = diff(previous.graph_runs(), next.graph_runs(), MightyGraphRun::id, same_run);
    if set.is_empty() && unset.is_empty() && logs.empty() && runs.empty() {
        return false;
    }
    out.begin_object();
    out.prop_str("id", Some(next.id()));
    if !set.is_empty() {
        out.name("set");
        out.begin_object();
        for (key, value) in set {
            out.name(key);
            out.value(value);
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
        write_graph_runs_list(out, "graphRuns", previous.graph_runs(), &runs);
    }
    out.end_object();
    true
}

/// Fast path of [`write`] when every non-list field of `previous` and `next` is identical: skips `fields()` serialization/parsing.
fn write_lists_only(out: &mut JsonOut, previous: &RunSession, next: &RunSession) -> bool {
    let logs = diff(previous.logs(), next.logs(), LogEntry::id, same_entry);
    let runs = diff(previous.graph_runs(), next.graph_runs(), MightyGraphRun::id, same_run);
    if logs.empty() && runs.empty() {
        return false;
    }
    out.begin_object();
    out.prop_str("id", Some(next.id()));
    if !logs.empty() {
        write_log_list(out, "logs", previous.logs(), &logs);
    }
    if !runs.empty() {
        write_graph_runs_list(out, "graphRuns", previous.graph_runs(), &runs);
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

    fn remember(&mut self, state: &AppSnapshot, revision: u64, order: Vec<String>, text: Option<String>, deferred: &HashSet<String>) {
        self.sent_revision = Some(revision);
        self.sent_order = order;
        if let Some(text) = text {
            self.sent_state = Some(text);
            self.sent_state_snapshot = Some(without_sessions(state));
        }
        let mut next_sessions = HashMap::with_capacity(state.sessions().len());
        for session in state.sessions() {
            let id = session.id();
            if deferred.contains(id)
                && let Some(prev) = self.sent_sessions.get(id)
            {
                next_sessions.insert(id.to_string(), prev.clone());
                continue;
            }
            next_sessions.insert(id.to_string(), session.clone());
        }
        self.sent_sessions = next_sessions;
        let present = &self.sent_sessions;
        self.sent_fields.retain(|id, _| present.contains_key(id));
        self.deferred_panes = deferred.iter().filter(|id| present.contains_key(id.as_str())).cloned().collect();
    }

    fn remember_same_order(
        &mut self,
        state: &AppSnapshot,
        revision: u64,
        emitted: &[&Arc<RunSession>],
        text: Option<String>,
        deferred: &HashSet<String>,
    ) {
        self.sent_revision = Some(revision);
        if let Some(text) = text {
            self.sent_state = Some(text);
            self.sent_state_snapshot = Some(without_sessions(state));
        }
        for session in emitted {
            if let Some(slot) = self.sent_sessions.get_mut(session.id()) {
                *slot = (*session).clone();
            } else {
                self.sent_sessions.insert(session.id().to_string(), (*session).clone());
            }
        }
        self.deferred_panes = deferred.iter().filter(|id| self.sent_sessions.contains_key(id.as_str())).cloned().collect();
    }

    /// `SendSnapshot`: the snapshot push, and the state remembered as sent.
    pub fn snapshot(&mut self, state: &AppSnapshot, revision: u64) -> String {
        self.wire_rev += 1;
        let mut out = JsonOut::new();
        out.begin_object();
        out.prop_str("kind", Some("snapshot"));
        out.prop_int("rev", self.wire_rev as i64);
        out.name("snapshot");
        out.raw(&page_snapshot(state));
        out.end_object();
        let text = self.compute_state_json(state);
        self.sent_fields.clear();
        let empty = HashSet::new();
        self.remember(state, revision, state.sessions().iter().map(|s| s.id().to_string()).collect(), Some(text), &empty);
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
        if self.sent_revision == Some(revision) {
            if self.deferred_panes.is_empty() {
                return FlushReport::default();
            }
            if let Some(vis) = visible
                && !self.deferred_panes.iter().any(|id| vis.contains(id))
            {
                return FlushReport { delta: None, deferred_hidden: true, only_running_list_changes: true };
            }
        }
        let sessions = state.sessions();
        let order_same =
            sessions.len() == self.sent_order.len() && sessions.iter().zip(&self.sent_order).all(|(s, id)| s.id() == id.as_str());
        let mut changed = Vec::new();
        for session in sessions {
            match self.sent_sessions.get(session.id()) {
                Some(previous) if Arc::ptr_eq(previous, session) => {}
                _ => changed.push(session),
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
                Some(order) => self.remember(state, revision, order, next_state_text, &empty),
                None => self.remember_same_order(state, revision, &[], next_state_text, &empty),
            }
            return FlushReport::default();
        }
        let mut emitted_sessions: Vec<&Arc<RunSession>> = Vec::with_capacity(changed.len());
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
        for &session in &changed {
            let Some(previous) = self.sent_sessions.get(session.id()).cloned() else {
                only_running_list_changes = false;
                out.begin_object();
                out.prop_str("id", Some(session.id()));
                out.name("session");
                session.write_with(&mut out, true, false);
                out.end_object();
                emitted_sessions.push(session);
                panes += 1;
                continue;
            };
            if previous.same_non_list_fields(session) {
                let lists_same = same_list(Some(previous.logs()), Some(session.logs()), same_entry)
                    && same_list(Some(previous.graph_runs()), Some(session.graph_runs()), same_run);
                if lists_same {
                    if let Some((known, _)) = self.sent_fields.get_mut(session.id())
                        && Arc::ptr_eq(known, &previous)
                    {
                        *known = session.clone();
                    }
                    emitted_sessions.push(session);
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
                if write_lists_only(&mut out, &previous, session) {
                    panes += 1;
                }
                if let Some((known, _)) = self.sent_fields.get_mut(session.id())
                    && Arc::ptr_eq(known, &previous)
                {
                    *known = session.clone();
                }
                emitted_sessions.push(session);
                continue;
            }
            only_running_list_changes = false;
            let before = match self.sent_fields.get(session.id()) {
                Some((known, fields)) if Arc::ptr_eq(known, &previous) => fields.clone(),
                _ => self.compute_fields(&previous),
            };
            let after = self.compute_fields(session);
            if write(&mut out, &previous, &before, session, &after) {
                panes += 1;
            }
            self.sent_fields.insert(session.id().to_string(), (session.clone(), after));
            emitted_sessions.push(session);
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
            Some(order) => self.remember(state, revision, order, next_state_text, &next_deferred),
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
        let mut next: Vec<Value> = previous[drop.min(previous.len())..].to_vec();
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
}
