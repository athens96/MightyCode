//! Live work-in-progress push telemetry for Android's Uber/KakaoMap-style progress notifications.
//!
//! Computes deterministic progress (`0..=100`), workflow phase (`starting`, `analyzing`, `working`,
//! `verifying`, `waiting`, `finishing`, `stopped`), step counts (from `TodoProgress`), and concise
//! one-line activity summaries from `RunSession` state, then emits throttled, monotonic `kind: "progress"`
//! envelopes sealed with the exact same `mighty-push-v1` E2EE channel and an opaque per-session
//! `collapseKey` so FCM collapses intermediate ticks while the phone is asleep.

use std::collections::{HashMap, HashSet};

use hkdf::Hkdf;
use mighty_core::model::{AgentActivity, RunSession, TodoItem, TodoProgress, Workspace};
use mighty_core::shared_memory::sanitize_secrets_in_words;
use sha2::Sha256;

use crate::push::planner::{COUNT_MEMORY, clip, one_line};
use crate::push::seal::MAXIMUM_PLAINTEXT;
use crate::push::steps::{MAX_STEPS, StepKind, StepState, is_step_code, step_code, step_kind};

/// Wire `kind` for live progress updates.
pub const PROGRESS: &str = "progress";
/// Minimum interval between steady-state progress pushes for one session (percent or label moved, phase and step did not).
pub const PROGRESS_COOLDOWN_MS: i64 = 12_000;
/// Floor between two pushes for one session even when its phase or step changed: Read/Edit/Bash flip the phase every few seconds.
pub const PROGRESS_MIN_INTERVAL_MS: i64 = 5_000;
/// A running session with nothing new is pushed again this often, so the phone's card (which expires after
/// `PROGRESS_CARD_TIMEOUT_MS`) stays up while the host is alive and goes away on its own when it is not.
pub const PROGRESS_HEARTBEAT_MS: i64 = 180_000;
/// How long the phone keeps an ongoing card without hearing from the host (sent as `timeoutMs`).
pub const PROGRESS_CARD_TIMEOUT_MS: i64 = 600_000;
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
/// How many plan steps around the current one a progress push names (`progress.labels`).
pub const MAX_STEP_LABELS: usize = 5;
/// The longest step name in `progress.labels`, in Unicode scalars.
pub const MAX_STEP_LABEL_SCALARS: usize = 40;

/// The names of the plan steps around the current one (MC-284): the phone's card shows the current step big and these around
/// it. Sent as `"labelsFrom"` and `"labels"` next to `step` and `total`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepLabels {
    /// The 0-based place in the plan of the first name.
    pub from: u32,
    /// Up to [`MAX_STEP_LABELS`] names in plan order, each redacted like `label` and cut to [`MAX_STEP_LABEL_SCALARS`]; a step
    /// with no usable text is "" so the places stay aligned.
    pub texts: Vec<String>,
}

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
    /// One character per plan step, giving its kind and state (the code is in [`crate::push::steps`]); sent as
    /// `"steps"` next to `step` and `total`, only when its length is `total` and at most [`MAX_STEPS`].
    pub steps: Option<String>,
    /// The names of the steps around the current one; sent only with `step` and `total`, and only when they fit in the plan.
    pub labels: Option<StepLabels>,
}

/// One pane's live progress observation handed to [`LiveProgressPlanner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveProgressSnapshot {
    pub session_id: String,
    pub workspace: String,
    pub title: String,
    pub status: String,
    pub summary: String,
    /// The person is asked something (a waiting phase alone may be a request a style answers on its own).
    pub asking: bool,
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
    /// Strictly increasing per session across runs and host restarts (milliseconds since the epoch at send): the phone drops an
    /// update older than one it already applied, so a late tick cannot bring back a card a `stopped` closed.
    pub seq: i64,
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
    /// UTF-8 JSON within [`MAXIMUM_PLAINTEXT`] (2048 bytes); trims `summary`, then `progress.labels` (with `labelsFrom`), then
    /// `progress.label`, then `progress.steps` if needed.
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
        let no_labels = LiveProgressMessage { progress: LiveProgress { labels: None, ..no_summary.progress }, ..no_summary };
        let data = no_labels.encode();
        if data.len() <= MAXIMUM_PLAINTEXT {
            return Some(data);
        }
        let trimmed = LiveProgressMessage { progress: LiveProgress { label: None, ..no_labels.progress }, ..no_labels };
        let data = trimmed.encode();
        if data.len() <= MAXIMUM_PLAINTEXT {
            return Some(data);
        }
        let bare = LiveProgressMessage { progress: LiveProgress { steps: None, ..trimmed.progress }, ..trimmed };
        let data = bare.encode();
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
            if let Some(steps) = self.progress.steps.as_deref().filter(|s| valid_steps(s, total)) {
                field(&mut json, "steps", steps, false);
            }
            if let Some(labels) = self.progress.labels.as_ref().filter(|l| valid_labels(l, total)) {
                json.push_str(&format!(",\"labelsFrom\":{},\"labels\":[", labels.from));
                for (index, text) in labels.texts.iter().enumerate() {
                    if index > 0 {
                        json.push(',');
                    }
                    string(&mut json, &clip(text, MAX_STEP_LABEL_SCALARS));
                }
                json.push(']');
            }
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
        if self.seq > 0 {
            json.push_str(&format!(",\"seq\":{}", self.seq));
        }
        if self.progress.phase != PHASE_STOPPED {
            json.push_str(&format!(",\"timeoutMs\":{PROGRESS_CARD_TIMEOUT_MS}"));
        }
        json.push('}');
        field(&mut json, "at", &self.at, false);
        json.push('}');
        json.into_bytes()
    }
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
    Hkdf::<Sha256>::new(Some(handle.as_bytes()), key).expand(&info, &mut bytes).expect("8-byte HKDF output is always valid");
    let mut out = String::with_capacity(19);
    out.push_str("lp_");
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Redacts embedded credentials (Bearer tokens, API keys, inline `KEY=value` secrets, PEM blocks)
/// before live tool activities or todo labels can leave the host in OS notifications.
pub(crate) fn sanitize_preview(raw: &str, max_scalars: usize) -> String {
    let bounded = clip(&one_line(raw), 2048);
    if bounded.is_empty() {
        return String::new();
    }
    let (sanitized, _) = sanitize_secrets_in_words(&bounded);
    clip(&one_line(&redact_preview_extras(&sanitized)), max_scalars)
}

/// What a notification line may still carry after [`sanitize_secrets_in_words`]: a URL's password, a JWT, the word after
/// `password:`, and a long word mixing upper case, lower case and digits (an AWS secret key, a random token). The phone does
/// the same to what it reads from the host's live state (mobile/src/lib/push/redact.ts).
pub fn redact_preview_extras(text: &str) -> String {
    use std::sync::LazyLock;

    use mighty_core::shared_memory::REDACTED_SECRET;
    use regex::Regex;

    static URL_USER_INFO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)([a-z][a-z0-9+.-]*://[^\s:/@]+:)[^\s@/]+@").expect("url user info"));
    static JWT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\beyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}(?:\.[A-Za-z0-9_-]*)?").expect("jwt"));
    const KEY_WORDS: [&str; 8] = ["password", "passwd", "pwd", "passphrase", "secret", "token", "apikey", "api_key"];

    let text = URL_USER_INFO.replace_all(text, format!("${{1}}{REDACTED_SECRET}@").as_str());
    let text = JWT.replace_all(&text, REDACTED_SECRET);
    let mut out = String::with_capacity(text.len());
    let mut redact_next = false;
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let gap = &piece[word.len()..];
        if word.is_empty() {
            out.push_str(piece);
            continue;
        }
        if redact_next {
            redact_next = false;
            out.push_str(REDACTED_SECRET);
            out.push_str(gap);
            continue;
        }
        if let Some(label) = word.strip_suffix(':').or_else(|| word.strip_suffix('='))
            && KEY_WORDS.iter().any(|key| label.eq_ignore_ascii_case(key))
        {
            redact_next = true;
            out.push_str(piece);
            continue;
        }
        if looks_random(word) {
            out.push_str(REDACTED_SECRET);
            out.push_str(gap);
            continue;
        }
        out.push_str(piece);
    }
    out
}

fn looks_random(word: &str) -> bool {
    let bare = word.trim_start_matches(['"', '\'', '(', '[']).trim_end_matches(['"', '\'', ')', ',', '.', ';', ']']);
    bare.chars().count() >= 32
        && bare.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '+' | '=' | '_' | '-'))
        && bare.chars().any(|c| c.is_ascii_uppercase())
        && bare.chars().any(|c| c.is_ascii_lowercase())
        && bare.chars().any(|c| c.is_ascii_digit())
}

/// A steps code the phone can read for a plan of `total` steps: one code character per step, at most [`MAX_STEPS`].
fn valid_steps(steps: &str, total: u32) -> bool {
    steps.len() == total as usize && steps.len() <= MAX_STEPS && steps.chars().all(is_step_code)
}

/// Step names the phone can place in a plan of `total` steps: one to [`MAX_STEP_LABELS`] of them, all inside the plan.
fn valid_labels(labels: &StepLabels, total: u32) -> bool {
    (1..=MAX_STEP_LABELS).contains(&labels.texts.len()) && labels.from as u64 + labels.texts.len() as u64 <= total as u64
}

fn field(json: &mut String, name: &str, value: &str, first: bool) {
    json.push_str(if first { "\"" } else { ",\"" });
    json.push_str(name);
    json.push_str("\":");
    string(json, value);
}

/// A JSON string as Swift's `JSONEncoder` escapes it.
fn string(json: &mut String, value: &str) {
    json.push('"');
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

/// The phase a plan step's kind suggests.
fn phase_of_kind(kind: StepKind) -> &'static str {
    match kind {
        StepKind::Analyze => PHASE_ANALYZING,
        StepKind::Work => PHASE_WORKING,
        StepKind::Verify => PHASE_VERIFYING,
        StepKind::Finish => PHASE_FINISHING,
    }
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

/// What a session's todo list says about its progress.
struct TodoMetrics {
    step: u32,
    total: u32,
    percent: u8,
    label: Option<String>,
    all_completed: bool,
    /// The steps code ([`crate::push::steps`]); `None` for a plan longer than [`MAX_STEPS`].
    steps: Option<String>,
    /// The kind of the item in progress, else of the next pending one.
    current_kind: Option<StepKind>,
    /// The names of the steps around the current one.
    labels: Option<StepLabels>,
}

/// The window of step names a progress push carries: from the step before the current one (the item in progress, else the next
/// pending one, else the last), up to [`MAX_STEP_LABELS`], slid back at the plan's end so up to that many are sent.
fn step_labels(items: &[TodoItem], current: Option<usize>) -> Option<StepLabels> {
    if items.is_empty() {
        return None;
    }
    let current = current.unwrap_or(items.len() - 1);
    let from = current.saturating_sub(1).min(items.len().saturating_sub(MAX_STEP_LABELS));
    let texts = items
        .iter()
        .skip(from)
        .take(MAX_STEP_LABELS)
        .map(|item| {
            let in_progress = item.status.as_deref() == Some("in_progress");
            sanitize_preview(item_text(item, in_progress), MAX_STEP_LABEL_SCALARS)
        })
        .collect();
    Some(StepLabels { from: from as u32, texts })
}

/// The text a todo item's kind is read from: the words the progress panel shows for it (mighty-graph `progress_of`), so
/// the phone, which reads the kind from the panel's rows while it is open, gets the same kind. That is the active form of
/// the item in progress, and the content of any other.
fn item_text(item: &TodoItem, in_progress: bool) -> &str {
    let content = item.content.as_deref().filter(|s| !s.trim().is_empty());
    let active = item.active_form.as_deref().filter(|s| !s.trim().is_empty());
    if in_progress { active.or(content) } else { content.or(active) }.unwrap_or("")
}

/// The checklist a progress push counts (MC-288): the steps of the pane's newest request, as the desktop's progress panel shows
/// them (mighty-graph `steps::progress_of`, which leaves out the tasks an earlier request left behind and, MC-336, folds a request's
/// tool calls into the steps the panel, the pet and the phone's panel name). The pane's own list is the whole session's, up to 100
/// tasks across its requests, so it would show a release's ten steps as 98 with +87 and +8 beside the card. A request with no steps
/// recorded yet takes the pane's list only when that list is this request's (an agent whose runs record no steps, or a list not tied
/// to a run).
fn request_checklist(session: &RunSession) -> Option<TodoProgress> {
    let list = session.todo_progress.as_ref();
    let runs = session.graph_runs.as_deref().unwrap_or_default();
    let Some(index) = runs.iter().rposition(|run| !run.is_notice()) else {
        return list.cloned();
    };
    let request = &runs[index];
    if let Some(steps) = request.steps.as_deref() {
        let progress = mighty_graph::flow::steps::progress_of(index, runs, "", &mighty_run::strings::locale());
        let items = progress
            .rows
            .iter()
            .map(|row| {
                // A plan's step is pushed in its own words (the panel numbers it); a step of tool calls by the name the panel gives it.
                let step = steps.get(row.index).filter(|step| !mighty_run::flow_steps::is_activity(step));
                TodoItem {
                    content: Some(step.and_then(|s| s.content.clone()).unwrap_or_else(|| row.text.clone())),
                    status: Some(row_status(row.state).into()),
                    active_form: step.and_then(|s| s.active_form.clone()),
                    id: Some(row.id.clone()),
                }
            })
            .collect();
        return Some(TodoProgress { items: Some(items), run_id: request.id.clone() });
    }
    let ours = |run_id: &str| request.id.as_deref() == Some(run_id) || request.source_run_id.as_deref() == Some(run_id);
    list.filter(|list| list.run_id.as_deref().is_none_or(ours)).cloned()
}

/// A panel row's state as a checklist status: a step that stopped or failed is neither done nor still to come.
fn row_status(state: mighty_graph::flow::steps::ProgressState) -> &'static str {
    use mighty_graph::flow::steps::ProgressState;
    match state {
        ProgressState::Done => "completed",
        ProgressState::Current => "in_progress",
        ProgressState::Pending => "pending",
        ProgressState::Stopped => "stopped",
        ProgressState::Failed => "failed",
    }
}

fn todo_metrics(todos: Option<&TodoProgress>) -> Option<TodoMetrics> {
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
            "pending" if next_pending_raw.is_none() => {
                next_pending_raw = item
                    .active_form
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| item.content.as_deref().filter(|s| !s.trim().is_empty()));
            }
            // A later pending step, or one that stopped or failed (MC-336), which is not the one to come.
            _ => {}
        }
    }
    let label = active_raw.or(next_pending_raw).map(|s| sanitize_preview(s, MAX_LABEL_SCALARS)).filter(|s| !s.is_empty());
    let all_completed = completed == total && in_progress == 0;
    let step = (completed + u32::from(in_progress > 0 || completed < total)).min(total).max(1);
    let weighted = (completed as f64) + if in_progress > 0 { 0.5 } else { 0.0 };
    let percent = ((weighted / total as f64) * 100.0).round().clamp(8.0, 95.0) as u8;
    let state_of = |item: &TodoItem| match item.status.as_deref().unwrap_or("pending") {
        "completed" => StepState::Done,
        "in_progress" => StepState::Current,
        "failed" => StepState::Failed,
        _ => StepState::Pending,
    };
    let kind_of = |item: &TodoItem| step_kind(item_text(item, state_of(item) == StepState::Current));
    let steps = (items.len() <= MAX_STEPS).then(|| items.iter().map(|item| step_code(kind_of(item), state_of(item))).collect());
    let current = items
        .iter()
        .position(|item| state_of(item) == StepState::Current)
        .or_else(|| items.iter().position(|item| item.status.as_deref().is_none_or(|s| s == "pending")));
    let current_kind = current.map(|index| kind_of(&items[index]));
    let labels = step_labels(&items[..total as usize], current.filter(|index| *index < total as usize));
    Some(TodoMetrics { step, total, percent, label, all_completed, steps, current_kind, labels })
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
        // Terminal and agent-terminal panes have no plan to show and flip to running for every command: no live card for them.
        .filter(|s| !matches!(s.kind.as_deref().unwrap_or("claude"), "files" | "workmap" | "shell" | "agent-terminal"))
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
                    asking: false,
                    progress: None,
                };
            }

            // The tool activity (a shell command, a file path) only picks the phase here: like the completed preview
            // (`planner::project`), it never leaves the host. The card says the todo step, or the phase in the phone's words.
            let activity = session.current_activity.as_ref();
            let activity_hint = activity.map(|a| one_line(&a.summary)).filter(|s| !s.is_empty());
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
            let (step, total, percent, label, indeterminate, phase, steps, labels) = if let Some(todos) =
                todo_metrics(request_checklist(session).as_ref()).filter(|todos| !(turn_just_started && todos.all_completed))
            {
                let hint = activity_hint.as_deref().or(todos.label.as_deref()).unwrap_or("");
                // English words in the activity or label pick the phase; when they leave it at working, the kind of the
                // step in progress does (todo labels are often Korean, Japanese or Chinese). Never from the activity alone.
                let phase = match (infer_phase(activity, hint, waiting), todos.current_kind) {
                    (PHASE_WORKING, Some(kind)) => phase_of_kind(kind),
                    (phase, _) => phase,
                };
                (Some(todos.step), Some(todos.total), todos.percent, todos.label, false, phase, todos.steps, todos.labels)
            } else {
                let hint = activity_hint.as_deref().unwrap_or("");
                let phase = if turn_just_started { PHASE_STARTING } else { infer_phase(activity, hint, waiting) };
                let pct = phase_percent(phase, recent_activity_count);
                (None, None, pct, None, !waiting, phase, None, None)
            };

            let summary = label.clone().unwrap_or_default();

            LiveProgressSnapshot {
                session_id: id.to_string(),
                workspace,
                title,
                status: status.to_string(),
                summary,
                asking: waiting,
                progress: Some(LiveProgress {
                    percent,
                    phase: phase.to_string(),
                    step,
                    total,
                    label,
                    started_at_ms,
                    indeterminate,
                    steps,
                    labels,
                }),
            }
        })
        .collect()
}

struct ActiveRunState {
    run_seq: u32,
    tick_seq: u32,
    /// False until the run's first update went out (a full budget can hold it back): an unannounced run that ends sends nothing.
    announced: bool,
    last_sent_ms: i64,
    last_percent: u8,
    last_phase: String,
    /// The run was seen asking the person and no update after it went out: the phone took the question's card down (MC-580).
    asked: bool,
    last_step: Option<u32>,
    last_total: Option<u32>,
    /// The last steps code sent: a step that finished or began out of order changes it without moving `step`.
    last_steps: Option<String>,
    last_summary: String,
    workspace: String,
    title: String,
}

#[derive(Default)]
struct RunCounter {
    runs: u32,
    seen: u64,
    /// The last `seq` sent for this session, kept across runs so a new run's updates still count up.
    seq: i64,
}

/// What one observation would send for a running session, before the budget picks.
struct Candidate {
    index: usize,
    /// 0: a run the phone has not heard of, or one that went on after an answer, 1: its phase or step moved, 2: steady progress or a
    /// heartbeat.
    rank: u8,
    last_sent_ms: i64,
}

/// Decides when to emit throttled, monotonic `kind: "progress"` updates across ticks.
pub struct LiveProgressPlanner {
    baseline: bool,
    active: HashMap<String, ActiveRunState>,
    run_counters: HashMap<String, RunCounter>,
    observation: u64,
    /// This planner's start in base 36: in every id, so a restarted host never repeats an id the phone already saw.
    epoch: String,
}

impl Default for LiveProgressPlanner {
    fn default() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or_default();
        Self::with_epoch(now)
    }
}

fn base36(mut value: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

impl LiveProgressPlanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// A planner whose ids carry `epoch_ms` (the host's start).
    pub fn with_epoch(epoch_ms: i64) -> Self {
        LiveProgressPlanner {
            baseline: false,
            active: HashMap::new(),
            run_counters: HashMap::new(),
            observation: 0,
            epoch: base36(epoch_ms.max(0) as u64),
        }
    }

    pub fn reset(&mut self) {
        self.baseline = false;
        self.active.clear();
    }

    /// Whether some run is live: the hub then looks again every few seconds even when nothing was reported, so a held-back
    /// update and the heartbeat still go out.
    pub fn has_active(&self) -> bool {
        !self.active.is_empty()
    }

    fn next_run_seq(&mut self, session_id: &str) -> u32 {
        let counter = self.run_counters.entry(session_id.to_string()).or_default();
        counter.runs = counter.runs.saturating_add(1);
        counter.seen = self.observation;
        counter.runs
    }

    /// The next `seq` for a session: `now_ms`, or one past the last when the clock did not move on (or went back).
    fn next_seq(&mut self, session_id: &str, now_ms: i64) -> i64 {
        let counter = self.run_counters.entry(session_id.to_string()).or_default();
        counter.seq = now_ms.max(counter.seq.saturating_add(1));
        counter.seen = self.observation;
        counter.seq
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

    fn id(&self, session_id: &str, run_seq: u32, tick: u32, stopped: bool) -> String {
        let tail = if stopped { ":stopped" } else { "" };
        format!("progress:{session_id}:{}.{run_seq}:{tick}{tail}", self.epoch)
    }

    #[allow(clippy::too_many_arguments)]
    fn stopped_message(
        &mut self,
        session_id: String,
        prev: ActiveRunState,
        workspace: &str,
        title: &str,
        host_id: &str,
        host_name: &str,
        now_ms: i64,
        at: &str,
    ) -> LiveProgressMessage {
        let tick = prev.tick_seq + 1;
        let id = self.id(&session_id, prev.run_seq, tick, true);
        let seq = self.next_seq(&session_id, now_ms);
        LiveProgressMessage {
            v: 1,
            id,
            kind: PROGRESS.to_string(),
            host_id: host_id.to_string(),
            host_name: clip(host_name, 80),
            workspace: clip(workspace, 80),
            title: clip(title, 80),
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
                steps: None,
                labels: None,
            },
            seq,
            at: at.to_string(),
        }
    }

    /// [`LiveProgressPlanner::observe_within`] with no budget.
    pub fn observe(
        &mut self,
        snapshots: &[LiveProgressSnapshot],
        host_id: &str,
        host_name: &str,
        now_ms: i64,
        at: &str,
    ) -> Vec<LiveProgressMessage> {
        self.observe_within(snapshots, host_id, host_name, now_ms, at, usize::MAX)
    }

    /// Evaluates the current panes and returns the updates to send: every `stopped`, and at most `capacity` running updates
    /// (new and answered runs first, then phase or step changes, then steady ones, the longest unsent first). A held-back update stays
    /// pending and goes out at a later observation.
    pub fn observe_within(
        &mut self,
        snapshots: &[LiveProgressSnapshot],
        host_id: &str,
        host_name: &str,
        now_ms: i64,
        at: &str,
        capacity: usize,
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
                            announced: false,
                            last_sent_ms: now_ms,
                            last_percent: progress.percent,
                            last_phase: progress.phase.clone(),
                            asked: snap.asking,
                            last_step: progress.step,
                            last_total: progress.total,
                            last_steps: progress.steps.clone(),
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
            if let Some(prev) = self.active.remove(&session_id)
                && prev.announced
            {
                let (workspace, title) = (prev.workspace.clone(), prev.title.clone());
                messages.push(self.stopped_message(session_id, prev, &workspace, &title, host_id, host_name, now_ms, at));
            }
        }

        let mut candidates: Vec<Candidate> = Vec::new();
        for (index, snap) in snapshots.iter().enumerate() {
            if let Some(counter) = self.run_counters.get_mut(&snap.session_id) {
                counter.seen = self.observation;
            }
            let Some(raw_progress) = &snap.progress else {
                // Settled (completed, error, stopped, idle): the card is closed here too. A completed or failed push replaces it
                // on a phone that takes those kinds; one that does not, or one whose alert was dropped, still loses the card.
                if let Some(prev) = self.active.remove(&snap.session_id)
                    && prev.announced
                {
                    messages.push(self.stopped_message(
                        snap.session_id.clone(),
                        prev,
                        &snap.workspace,
                        &snap.title,
                        host_id,
                        host_name,
                        now_ms,
                        at,
                    ));
                }
                continue;
            };

            let Some(prev) = self.active.get_mut(&snap.session_id) else {
                candidates.push(Candidate { index, rank: 0, last_sent_ms: i64::MIN });
                continue;
            };
            if !prev.announced {
                candidates.push(Candidate { index, rank: 0, last_sent_ms: prev.last_sent_ms });
                continue;
            }
            if snap.asking {
                prev.asked = true;
            } else if prev.asked {
                // MC-580: answered. The phone has no card of this run now, so its next one does not wait for the interval.
                candidates.push(Candidate { index, rank: 0, last_sent_ms: prev.last_sent_ms });
                continue;
            }
            let since = now_ms.saturating_sub(prev.last_sent_ms);
            if since < PROGRESS_MIN_INTERVAL_MS {
                continue;
            }
            let phase_changed = raw_progress.phase != prev.last_phase;
            let step_changed =
                raw_progress.step != prev.last_step || raw_progress.total != prev.last_total || raw_progress.steps != prev.last_steps;
            if phase_changed || step_changed {
                candidates.push(Candidate { index, rank: 1, last_sent_ms: prev.last_sent_ms });
                continue;
            }
            if since >= PROGRESS_HEARTBEAT_MS {
                candidates.push(Candidate { index, rank: 2, last_sent_ms: prev.last_sent_ms });
                continue;
            }
            if since < PROGRESS_COOLDOWN_MS {
                continue;
            }
            let monotonic = raw_progress.percent.max(prev.last_percent).min(98);
            let percent_jumped = monotonic.saturating_sub(prev.last_percent) >= PROGRESS_MIN_DELTA;
            // Skip the secret scan unless the percent alone does not decide it.
            let summary_changed = !percent_jumped && {
                let summary = sanitize_preview(&snap.summary, 200);
                !summary.is_empty() && summary != prev.last_summary
            };
            if percent_jumped || summary_changed {
                candidates.push(Candidate { index, rank: 2, last_sent_ms: prev.last_sent_ms });
            }
        }

        candidates.sort_by_key(|c| (c.rank, c.last_sent_ms, c.index));
        let mut picked: Vec<usize> = candidates.iter().take(capacity).map(|c| c.index).collect();
        picked.sort_unstable();
        for index in picked {
            let snap = &snapshots[index];
            let Some(raw_progress) = &snap.progress else { continue };
            messages.push(self.emit(snap, raw_progress, host_id, host_name, now_ms, at));
        }
        // Runs the budget held back are still known, so they are announced when there is room and their end is cleaned up.
        for candidate in candidates.iter().skip(capacity) {
            let snap = &snapshots[candidate.index];
            if self.active.contains_key(&snap.session_id) {
                continue;
            }
            let Some(progress) = &snap.progress else { continue };
            let run_seq = self.next_run_seq(&snap.session_id);
            self.active.insert(
                snap.session_id.clone(),
                ActiveRunState {
                    run_seq,
                    tick_seq: 0,
                    announced: false,
                    last_sent_ms: now_ms,
                    last_percent: progress.percent.min(98),
                    last_phase: progress.phase.clone(),
                    asked: snap.asking,
                    last_step: progress.step,
                    last_total: progress.total,
                    last_steps: progress.steps.clone(),
                    last_summary: String::new(),
                    workspace: snap.workspace.clone(),
                    title: snap.title.clone(),
                },
            );
        }

        self.evict_stale_counters();
        messages
    }

    fn emit(
        &mut self,
        snap: &LiveProgressSnapshot,
        raw_progress: &LiveProgress,
        host_id: &str,
        host_name: &str,
        now_ms: i64,
        at: &str,
    ) -> LiveProgressMessage {
        let summary = sanitize_preview(&snap.summary, 200);
        let label = raw_progress.label.as_deref().map(|l| sanitize_preview(l, MAX_LABEL_SCALARS)).filter(|l| !l.is_empty());
        let labels = raw_progress.labels.as_ref().map(|labels| StepLabels {
            from: labels.from,
            texts: labels.texts.iter().take(MAX_STEP_LABELS).map(|text| sanitize_preview(text, MAX_STEP_LABEL_SCALARS)).collect(),
        });
        if !self.active.contains_key(&snap.session_id) {
            let run_seq = self.next_run_seq(&snap.session_id);
            self.active.insert(
                snap.session_id.clone(),
                ActiveRunState {
                    run_seq,
                    tick_seq: 0,
                    announced: false,
                    last_sent_ms: now_ms,
                    last_percent: 0,
                    last_phase: String::new(),
                    asked: false,
                    last_step: None,
                    last_total: None,
                    last_steps: None,
                    last_summary: String::new(),
                    workspace: String::new(),
                    title: String::new(),
                },
            );
        }
        let prev = self.active.get_mut(&snap.session_id).expect("inserted above");
        // Monotonic within a run, unless the step count changed (a plan that grew starts its share over).
        let percent = if !prev.announced || (raw_progress.step.is_some() && raw_progress.total != prev.last_total) {
            raw_progress.percent.min(98)
        } else {
            raw_progress.percent.max(prev.last_percent).min(98)
        };
        prev.announced = true;
        prev.tick_seq += 1;
        prev.last_sent_ms = now_ms;
        prev.last_percent = percent;
        prev.last_phase = raw_progress.phase.clone();
        prev.asked = snap.asking;
        prev.last_step = raw_progress.step;
        prev.last_total = raw_progress.total;
        prev.last_steps = raw_progress.steps.clone();
        if !summary.is_empty() {
            prev.last_summary = summary.clone();
        }
        prev.workspace = snap.workspace.clone();
        prev.title = snap.title.clone();
        let (run_seq, tick) = (prev.run_seq, prev.tick_seq);
        let id = self.id(&snap.session_id, run_seq, tick, false);
        let seq = self.next_seq(&snap.session_id, now_ms);
        LiveProgressMessage {
            v: 1,
            id,
            kind: PROGRESS.to_string(),
            host_id: host_id.to_string(),
            host_name: clip(host_name, 80),
            workspace: clip(&snap.workspace, 80),
            title: clip(&snap.title, 80),
            summary,
            session_id: snap.session_id.clone(),
            progress: LiveProgress { percent, label, labels, ..raw_progress.clone() },
            seq,
            at: at.to_string(),
        }
    }
}
