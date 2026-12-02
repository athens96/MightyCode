//! Live work-in-progress push telemetry for Android's Uber/KakaoMap-style progress notifications.
//!
//! Computes deterministic progress (`0..=100`), workflow phase (`starting`, `analyzing`, `working`,
//! `verifying`, `waiting`, `finishing`, `stopped`), step counts (from `TodoProgress`), and concise
//! one-line activity summaries from `RunSession` state, then emits throttled, monotonic `kind: "progress"`
//! envelopes sealed with the exact same `mighty-push-v1` E2EE channel and an opaque per-session
//! `collapseKey` so FCM collapses intermediate ticks while the phone is asleep.

use std::collections::{HashMap, HashSet};

use hkdf::Hkdf;
use mighty_core::model::{AgentActivity, RunSession, TodoProgress, Workspace};
use mighty_core::shared_memory::sanitize_secrets_in_words;
use sha2::{Digest, Sha256};

use crate::push::planner::{COUNT_MEMORY, clip, one_line};
use crate::push::seal::MAXIMUM_PLAINTEXT;

/// Wire `kind` for live progress updates.
pub const PROGRESS: &str = "progress";
/// Minimum interval between steady-state progress pushes for one session (keeps well under relay limits).
pub const PROGRESS_COOLDOWN_MS: i64 = 12_000;
/// Minimum percent jump that triggers a steady-state update when phase and step haven't changed.
pub const PROGRESS_MIN_DELTA: u8 = 15;

pub const PHASE_STARTING: &str = "starting";
pub const PHASE_ANALYZING: &str = "analyzing";
pub const PHASE_WORKING: &str = "working";
pub const PHASE_VERIFYING: &str = "verifying";
pub const PHASE_WAITING: &str = "waiting";
pub const PHASE_FINISHING: &str = "finishing";
pub const PHASE_STOPPED: &str = "stopped";

const MAX_LABEL_SCALARS: usize = 80;

/// Structured progress payload embedded inside `"progress":{...}` on a v1 push message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveProgress {
    pub percent: u8,
    pub phase: String,
    pub step: Option<u32>,
    pub total: Option<u32>,
    pub label: Option<String>,
    pub started_at_ms: Option<i64>,
    pub indeterminate: bool,
}

/// One pane's live progress observation handed to [`LiveProgressPlanner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveProgressSnapshot {
    pub session_id: String,
    pub workspace: String,
    pub title: String,
    pub status: String,
    pub summary: String,
    pub progress: Option<LiveProgress>,
}

/// Sealed v1 plaintext for a `kind: "progress"` update. `Debug` never prints user content.
#[derive(Clone, PartialEq, Eq)]
pub struct LiveProgressMessage {
    pub v: i32,
    pub id: String,
    pub kind: String,
    pub host_id: String,
    pub host_name: String,
    pub workspace: String,
    pub title: String,
    pub summary: String,
    pub session_id: String,
    pub progress: LiveProgress,
    pub at: String,
}

impl std::fmt::Debug for LiveProgressMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "LiveProgressMessage {{ id: {:?}, session_id: {:?}, phase: {:?}, percent: {} }}",
            self.id, self.session_id, self.progress.phase, self.progress.percent
        )
    }
}

impl LiveProgressMessage {
    /// UTF-8 JSON within [`MAXIMUM_PLAINTEXT`] (2048 bytes); trims `summary` then `progress.label` if needed.
    pub fn encoded_for_push(&self) -> Option<Vec<u8>> {
        let data = self.encode();
        if data.len() <= MAXIMUM_PLAINTEXT {
            return Some(data);
        }
        let no_summary = LiveProgressMessage { summary: String::new(), ..self.clone() };
        let data = no_summary.encode();
        if data.len() <= MAXIMUM_PLAINTEXT {
            return Some(data);
        }
        let trimmed = LiveProgressMessage {
            progress: LiveProgress { label: None, ..no_summary.progress },
            ..no_summary
        };
        let data = trimmed.encode();
        (data.len() <= MAXIMUM_PLAINTEXT).then_some(data)
    }

    /// Encodes the message in the exact v1 JSON format parsed by mobile `parseAnyPushMessage`.
    pub fn encode(&self) -> Vec<u8> {
        let mut json = format!("{{\"v\":{}", self.v);
        field(&mut json, "id", &self.id, false);
        field(&mut json, "kind", &self.kind, false);
        field(&mut json, "hostId", &self.host_id, false);
        field(&mut json, "hostName", &self.host_name, false);
        field(&mut json, "workspace", &self.workspace, false);
        field(&mut json, "title", &self.title, false);
        field(&mut json, "summary", &self.summary, false);
        field(&mut json, "sessionId", &self.session_id, false);
        json.push_str(",\"progress\":{");
        json.push_str(&format!("\"percent\":{}", self.progress.percent.min(100)));
        field(&mut json, "phase", &self.progress.phase, false);
        if let (Some(step), Some(total)) = (self.progress.step, self.progress.total)
            && total > 0
        {
            json.push_str(&format!(",\"step\":{},\"total\":{}", step.min(total), total));
        }
        if let Some(label) = self.progress.label.as_deref().filter(|l| !l.is_empty()) {
            field(&mut json, "label", label, false);
        }
        if let Some(started_at_ms) = self.progress.started_at_ms.filter(|ms| *ms > 0) {
            json.push_str(&format!(",\"startedAtMs\":{started_at_ms}"));
        }
        if self.progress.indeterminate {
            json.push_str(",\"indeterminate\":true");
        }
        json.push('}');
        field(&mut json, "at", &self.at, false);
        json.push('}');
        json.into_bytes()
    }
}

/// Opaque per-session FCM collapse key (`lp_<16 lowercase hex>`). Leaks neither `host_id` nor `session_id`.
pub fn collapse_key(host_id: &str, session_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"mighty-progress-collapse-v1:");
    hasher.update(host_id.as_bytes());
    hasher.update(b":");
    hasher.update(session_id.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(19);
    out.push_str("lp_");
    for byte in &digest[..8] {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Per-device, per-handle cryptographically keyed FCM collapse key (`lp_<16 lowercase hex>`).
///
/// Keyed with the device's 32-byte E2EE push key and salted with the push handle so an untrusted
/// relay or FCM cannot correlate multiple paired phones to the same session, track sessions across
/// handle rotations, or offline-guess predictable `session_id`s.
pub(crate) fn scoped_collapse_key(key: &[u8; 32], handle: &str, session_id: &str) -> String {
    let mut info = Vec::with_capacity(28 + session_id.len());
    info.extend_from_slice(b"mighty-progress-collapse-v1:");
    info.extend_from_slice(session_id.as_bytes());
    let mut bytes = [0u8; 8];
    Hkdf::<Sha256>::new(Some(handle.as_bytes()), key)
        .expand(&info, &mut bytes)
        .expect("8-byte HKDF output is always valid");
    let mut out = String::with_capacity(19);
    out.push_str("lp_");
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Redacts embedded credentials (Bearer tokens, API keys, inline `KEY=value` secrets, PEM blocks)
/// before live tool activities or todo labels can leave the host in OS notifications.
fn sanitize_preview(raw: &str, max_scalars: usize) -> String {
    let bounded = clip(&one_line(raw), 2048);
    if bounded.is_empty() {
        return String::new();
    }
    let (sanitized, _) = sanitize_secrets_in_words(&bounded);
    clip(&one_line(&sanitized), max_scalars)
}

fn field(json: &mut String, name: &str, value: &str, first: bool) {
    json.push_str(if first { "\"" } else { ",\"" });
    json.push_str(name);
    json.push_str("\":\"");
    for c in value.chars() {
        match c {
            '"' => json.push_str("\\\""),
            '\\' => json.push_str("\\\\"),
            '/' => json.push_str("\\/"),
            '\u{8}' => json.push_str("\\b"),
            '\u{c}' => json.push_str("\\f"),
            '\n' => json.push_str("\\n"),
            '\r' => json.push_str("\\r"),
            '\t' => json.push_str("\\t"),
            c if (c as u32) < 0x20 => json.push_str(&format!("\\u{:04x}", c as u32)),
            c => json.push(c),
        }
    }
    json.push('"');
}

/// Infers a workflow phase from an agent activity's tool name, kind, and summary.
pub fn infer_phase(activity: Option<&AgentActivity>, fallback_text: &str, waiting: bool) -> &'static str {
    if waiting {
        return PHASE_WAITING;
    }
    if let Some(act) = activity {
        if act.state == "waiting" {
            return PHASE_WAITING;
        }
        let tool = act.tool_name.as_deref().unwrap_or("").to_ascii_lowercase();
        let kind = act.kind.to_ascii_lowercase();
        let summary = act.summary.to_ascii_lowercase();
        if matches!(tool.as_str(), "read" | "glob" | "grep" | "ls" | "find" | "websearch" | "webfetch" | "search")
            || kind == "thinking"
            || kind == "reasoning"
        {
            return PHASE_ANALYZING;
        }
        if matches!(tool.as_str(), "edit" | "write" | "multiedit" | "notebookedit" | "replace" | "patch") {
            return PHASE_WORKING;
        }
        if tool == "bash" || tool == "runcommand" || tool == "run_command" || tool == "terminal" {
            if is_verify_text(&summary) {
                return PHASE_VERIFYING;
            }
            if is_finish_text(&summary) {
                return PHASE_FINISHING;
            }
            return PHASE_WORKING;
        }
        if is_verify_text(&summary) {
            return PHASE_VERIFYING;
        }
        if is_finish_text(&summary) {
            return PHASE_FINISHING;
        }
    }
    let lower = fallback_text.to_ascii_lowercase();
    if is_verify_text(&lower) {
        return PHASE_VERIFYING;
    }
    if is_finish_text(&lower) {
        return PHASE_FINISHING;
    }
    if is_analyze_text(&lower) {
        return PHASE_ANALYZING;
    }
    PHASE_WORKING
}

fn is_verify_text(lower: &str) -> bool {
    ["test", "spec", "jest", "vitest", "pytest", "cargo check", "cargo test", "build", "lint", "typecheck", "tsc", "verify"]
        .iter()
        .any(|needle| lower.contains(needle))
}

fn is_analyze_text(lower: &str) -> bool {
    ["read", "grep", "glob", "search", "inspect", "analyz", "explore"].iter().any(|needle| lower.contains(needle))
}

fn is_finish_text(lower: &str) -> bool {
    ["git commit", "git merge", "commit", "summary", "cleanup"].iter().any(|needle| lower.contains(needle))
}

fn todo_metrics(todos: Option<&TodoProgress>) -> Option<(u32, u32, u8, Option<String>, bool)> {
    let items = todos?.items.as_deref()?;
    if items.is_empty() {
        return None;
    }
    let total = items.len().min(1000) as u32;
    let mut completed = 0u32;
    let mut in_progress = 0u32;
    let mut active_raw: Option<&str> = None;
    let mut next_pending_raw: Option<&str> = None;
    for item in items.iter().take(1000) {
        let status = item.status.as_deref().unwrap_or("pending");
        match status {
            "completed" => completed += 1,
            "in_progress" => {
                in_progress += 1;
                if active_raw.is_none() {
                    active_raw = item
                        .active_form
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| item.content.as_deref().filter(|s| !s.trim().is_empty()));
                }
            }
            _ => {
                if next_pending_raw.is_none() {
                    next_pending_raw = item
                        .active_form
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| item.content.as_deref().filter(|s| !s.trim().is_empty()));
                }
            }
        }
    }
    let label = active_raw
        .or(next_pending_raw)
        .map(|s| sanitize_preview(s, MAX_LABEL_SCALARS))
        .filter(|s| !s.is_empty());
    let all_completed = completed == total && in_progress == 0;
    let step = (completed + u32::from(in_progress > 0 || completed < total)).min(total).max(1);
    let weighted = (completed as f64) + if in_progress > 0 { 0.5 } else { 0.0 };
    let percent = ((weighted / total as f64) * 100.0).round().clamp(8.0, 95.0) as u8;
    Some((step, total, percent, label, all_completed))
}

fn phase_percent(phase: &str, activity_steps: usize) -> u8 {
    let base: u8 = match phase {
        PHASE_STARTING => 10,
        PHASE_ANALYZING => 26,
        PHASE_WORKING => 50,
        PHASE_VERIFYING => 78,
        PHASE_FINISHING => 90,
        PHASE_WAITING => 55,
        _ => 45,
    };
    // Gentle forward glide within each phase as tool steps accumulate (caps before next phase).
    let bonus = (activity_steps.min(12) as u8).saturating_mul(2).min(14);
    base.saturating_add(bonus).min(94)
}

/// Projects local phone-visible sessions into [`LiveProgressSnapshot`]s for [`LiveProgressPlanner`].
pub fn extract_progress_snapshots(
    sessions: &[&RunSession],
    workspaces: &[Workspace],
    has_pending_request: &dyn Fn(&str) -> bool,
) -> Vec<LiveProgressSnapshot> {
    let mut names: HashMap<&str, &str> = HashMap::new();
    for workspace in workspaces {
        names.entry(workspace.id.as_deref().unwrap_or("")).or_insert(workspace.name.as_deref().unwrap_or("Workspace"));
    }
    let local: HashSet<&str> = workspaces.iter().filter(|w| w.remote.is_none()).map(|w| w.id.as_deref().unwrap_or("")).collect();

    sessions
        .iter()
        .filter(|s| !s.id.as_deref().unwrap_or("").is_empty())
        .filter(|s| local.contains(s.workspace_id.as_deref().unwrap_or("")))
        .filter(|s| !matches!(s.kind.as_deref().unwrap_or("claude"), "files" | "workmap"))
        .map(|session| {
            let id = session.id.as_deref().unwrap_or("");
            let status = session.status.as_deref().unwrap_or("idle");
            let waiting = has_pending_request(id);
            let workspace = names.get(session.workspace_id.as_deref().unwrap_or("")).copied().unwrap_or("").to_string();
            let title = session.title.clone().unwrap_or_else(|| "Claude".into());

            if status != "running" && !waiting {
                return LiveProgressSnapshot {
                    session_id: id.to_string(),
                    workspace,
                    title,
                    status: status.to_string(),
                    summary: String::new(),
                    progress: None,
                };
            }

            let activity = session.current_activity.as_ref();
            let activity_summary = activity
                .map(|a| sanitize_preview(&a.summary, 200))
                .filter(|s| !s.is_empty());
            let recent_activity_count = session
                .logs
                .as_deref()
                .unwrap_or_default()
                .iter()
                .rev()
                .take_while(|entry| entry.kind.as_deref() != Some("user"))
                .filter(|entry| entry.activity.is_some())
                .count();
            let started_at_ms = session.run_timing.map(|t| t.started_at.to_chrono().timestamp_millis()).filter(|ms| *ms > 0);

            let turn_just_started = !waiting && activity.is_none() && recent_activity_count == 0;
            let (step, total, percent, label, indeterminate, phase) = if let Some((step, total, pct, todo_label, all_completed)) =
                todo_metrics(session.todo_progress.as_ref()).filter(|(_, _, _, _, all_completed)| !(turn_just_started && *all_completed))
            {
                let _ = all_completed;
                let hint = activity_summary.as_deref().or(todo_label.as_deref()).unwrap_or("");
                let phase = infer_phase(activity, hint, waiting);
                (Some(step), Some(total), pct, todo_label, false, phase)
            } else {
                let hint = activity_summary.as_deref().unwrap_or("");
                let phase = if turn_just_started {
                    PHASE_STARTING
                } else {
                    infer_phase(activity, hint, waiting)
                };
                let pct = phase_percent(phase, recent_activity_count);
                (None, None, pct, activity_summary.as_deref().map(|s| clip(s, MAX_LABEL_SCALARS)), !waiting, phase)
            };

            let summary = activity_summary
                .or_else(|| label.clone())
                .unwrap_or_default();

            LiveProgressSnapshot {
                session_id: id.to_string(),
                workspace,
                title,
                status: status.to_string(),
                summary,
                progress: Some(LiveProgress {
                    percent,
                    phase: phase.to_string(),
                    step,
                    total,
                    label,
                    started_at_ms,
                    indeterminate,
                }),
            }
        })
        .collect()
}

struct ActiveRunState {
    run_seq: u32,
    tick_seq: u32,
    last_sent_ms: i64,
    last_percent: u8,
    last_phase: String,
    last_step: Option<u32>,
    last_total: Option<u32>,
    last_summary: String,
    workspace: String,
    title: String,
}

#[derive(Default)]
struct RunCounter {
    runs: u32,
    seen: u64,
}

/// Decides when to emit throttled, monotonic `kind: "progress"` updates across ticks.
#[derive(Default)]
pub struct LiveProgressPlanner {
    baseline: bool,
    active: HashMap<String, ActiveRunState>,
    run_counters: HashMap<String, RunCounter>,
    observation: u64,
}

impl LiveProgressPlanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.baseline = false;
        self.active.clear();
    }

    fn next_run_seq(&mut self, session_id: &str) -> u32 {
        let counter = self.run_counters.entry(session_id.to_string()).or_default();
        counter.runs = counter.runs.saturating_add(1);
        counter.seen = self.observation;
        counter.runs
    }

    fn evict_stale_counters(&mut self) {
        if self.run_counters.len() <= COUNT_MEMORY {
            return;
        }
        let mut absent: Vec<(String, u64)> = self
            .run_counters
            .iter()
            .filter(|(id, c)| c.seen != self.observation && !self.active.contains_key(*id))
            .map(|(k, c)| (k.clone(), c.seen))
            .collect();
        absent.sort_by_key(|(_, seen)| *seen);
        let excess = self.run_counters.len() - COUNT_MEMORY;
        for (session, _) in absent.into_iter().take(excess) {
            self.run_counters.remove(&session);
        }
    }

    /// Evaluates the current panes and returns only the meaningful progress updates to send.
    pub fn observe(
        &mut self,
        snapshots: &[LiveProgressSnapshot],
        host_id: &str,
        host_name: &str,
        now_ms: i64,
        at: &str,
    ) -> Vec<LiveProgressMessage> {
        let mut messages = Vec::new();
        self.observation = self.observation.saturating_add(1);
        let present: HashSet<&str> = snapshots.iter().map(|s| s.session_id.as_str()).collect();

        if !self.baseline {
            for snap in snapshots {
                if let Some(counter) = self.run_counters.get_mut(&snap.session_id) {
                    counter.seen = self.observation;
                }
                if let Some(progress) = &snap.progress {
                    let run_seq = self.next_run_seq(&snap.session_id);
                    self.active.insert(
                        snap.session_id.clone(),
                        ActiveRunState {
                            run_seq,
                            tick_seq: 0,
                            last_sent_ms: now_ms,
                            last_percent: progress.percent,
                            last_phase: progress.phase.clone(),
                            last_step: progress.step,
                            last_total: progress.total,
                            last_summary: snap.summary.clone(),
                            workspace: snap.workspace.clone(),
                            title: snap.title.clone(),
                        },
                    );
                }
            }
            self.baseline = true;
            self.evict_stale_counters();
            return messages;
        }

        // Panes that disappeared while running emit a stopped cleanup so Android clears the ongoing bar.
        let disappeared: Vec<String> = self.active.keys().filter(|id| !present.contains(id.as_str())).cloned().collect();
        for session_id in disappeared {
            if let Some(prev) = self.active.remove(&session_id) {
                let tick = prev.tick_seq + 1;
                messages.push(LiveProgressMessage {
                    v: 1,
                    id: format!("progress:{}:{}:{tick}:stopped", session_id, prev.run_seq),
                    kind: PROGRESS.to_string(),
                    host_id: host_id.to_string(),
                    host_name: clip(host_name, 80),
                    workspace: clip(&prev.workspace, 80),
                    title: clip(&prev.title, 80),
                    summary: String::new(),
                    session_id,
                    progress: LiveProgress {
                        percent: prev.last_percent,
                        phase: PHASE_STOPPED.to_string(),
                        step: prev.last_step,
                        total: prev.last_total,
                        label: None,
                        started_at_ms: None,
                        indeterminate: false,
                    },
                    at: at.to_string(),
                });
            }
        }

        for snap in snapshots {
            if let Some(counter) = self.run_counters.get_mut(&snap.session_id) {
                counter.seen = self.observation;
            }
            let Some(raw_progress) = &snap.progress else {
                // Settled: `completed` / `error` are already sent by `Planner`; only `stopped`/`idle` needs a cleanup push.
                if let Some(prev) = self.active.remove(&snap.session_id)
                    && snap.status != "completed"
                    && snap.status != "error"
                {
                    let tick = prev.tick_seq + 1;
                    messages.push(LiveProgressMessage {
                        v: 1,
                        id: format!("progress:{}:{}:{tick}:stopped", snap.session_id, prev.run_seq),
                        kind: PROGRESS.to_string(),
                        host_id: host_id.to_string(),
                        host_name: clip(host_name, 80),
                        workspace: clip(&snap.workspace, 80),
                        title: clip(&snap.title, 80),
                        summary: String::new(),
                        session_id: snap.session_id.clone(),
                        progress: LiveProgress {
                            percent: prev.last_percent,
                            phase: PHASE_STOPPED.to_string(),
                            step: prev.last_step,
                            total: prev.last_total,
                            label: None,
                            started_at_ms: None,
                            indeterminate: false,
                        },
                        at: at.to_string(),
                    });
                }
                continue;
            };

            if !self.active.contains_key(&snap.session_id) {
                // Brand new active run -> emit immediately!
                let run_seq = self.next_run_seq(&snap.session_id);
                let summary = sanitize_preview(&snap.summary, 200);
                let sanitized_label = raw_progress
                    .label
                    .as_deref()
                    .map(|l| sanitize_preview(l, MAX_LABEL_SCALARS))
                    .filter(|l| !l.is_empty());
                let progress = LiveProgress {
                    percent: raw_progress.percent.min(98),
                    label: sanitized_label,
                    ..raw_progress.clone()
                };
                self.active.insert(
                    snap.session_id.clone(),
                    ActiveRunState {
                        run_seq,
                        tick_seq: 1,
                        last_sent_ms: now_ms,
                        last_percent: progress.percent,
                        last_phase: progress.phase.clone(),
                        last_step: progress.step,
                        last_total: progress.total,
                        last_summary: summary.clone(),
                        workspace: snap.workspace.clone(),
                        title: snap.title.clone(),
                    },
                );
                messages.push(LiveProgressMessage {
                    v: 1,
                    id: format!("progress:{}:{run_seq}:1", snap.session_id),
                    kind: PROGRESS.to_string(),
                    host_id: host_id.to_string(),
                    host_name: clip(host_name, 80),
                    workspace: clip(&snap.workspace, 80),
                    title: clip(&snap.title, 80),
                    summary,
                    session_id: snap.session_id.clone(),
                    progress,
                    at: at.to_string(),
                });
            } else if let Some(prev) = self.active.get_mut(&snap.session_id) {
                // Enforce monotonic forward progress within a single run unless waiting/step count changed.
                let monotonic_percent = if raw_progress.step.is_some() && raw_progress.total != prev.last_total {
                    raw_progress.percent.min(98)
                } else {
                    raw_progress.percent.max(prev.last_percent).min(98)
                };
                let phase_changed = raw_progress.phase != prev.last_phase;
                let step_changed = raw_progress.step != prev.last_step || raw_progress.total != prev.last_total;
                let cooled_down = now_ms.saturating_sub(prev.last_sent_ms) >= PROGRESS_COOLDOWN_MS;
                // Skip string allocations and secret scanning completely on suppressed cooldown ticks.
                if !phase_changed && !step_changed && !cooled_down {
                    continue;
                }
                let percent_jumped = monotonic_percent.saturating_sub(prev.last_percent) >= PROGRESS_MIN_DELTA;
                let summary = sanitize_preview(&snap.summary, 200);
                let summary_changed = !summary.is_empty() && summary != prev.last_summary;
                let should_emit = phase_changed || step_changed || (cooled_down && (percent_jumped || summary_changed));
                if !should_emit {
                    continue;
                }

                let sanitized_label = raw_progress
                    .label
                    .as_deref()
                    .map(|l| sanitize_preview(l, MAX_LABEL_SCALARS))
                    .filter(|l| !l.is_empty());

                prev.tick_seq += 1;
                prev.last_sent_ms = now_ms;
                prev.last_percent = monotonic_percent;
                prev.last_phase = raw_progress.phase.clone();
                prev.last_step = raw_progress.step;
                prev.last_total = raw_progress.total;
                if !summary.is_empty() {
                    prev.last_summary = summary.clone();
                }
                prev.workspace = snap.workspace.clone();
                prev.title = snap.title.clone();

                let progress = LiveProgress {
                    percent: monotonic_percent,
                    label: sanitized_label,
                    ..raw_progress.clone()
                };
                messages.push(LiveProgressMessage {
                    v: 1,
                    id: format!("progress:{}:{}:{}", snap.session_id, prev.run_seq, prev.tick_seq),
                    kind: PROGRESS.to_string(),
                    host_id: host_id.to_string(),
                    host_name: clip(host_name, 80),
                    workspace: clip(&snap.workspace, 80),
                    title: clip(&snap.title, 80),
                    summary,
                    session_id: snap.session_id.clone(),
                    progress,
                    at: at.to_string(),
                });
            }
        }

        self.evict_stale_counters();
        messages
    }
}
