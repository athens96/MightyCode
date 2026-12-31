//! MC-158 / loopControl: the phone's 루프 tab over the m1 protocol (mighty-remote's router: `GET /m1/loops`,
//! `GET /m1/loops/{id}/rounds`, `POST /m1/loops/{id}/pause|resume|stop|note|forget`, `POST /m1/loops/draft|start`,
//! `/m1/state`'s `loopsRevision`), built from the host's own loop store (`loops.rs`, `loop_rounds.rs`).
//!
//! - A phone held to some workspaces (휴대폰에서 볼 워크스페이스) sees only loops in those workspaces; rounds and actions on anything
//!   else answer 404.
//! - Actions that start or mutate agent work (`resume`, `note`, `forget`, `start`) are refused to a phone paired before device ids
//!   (403 `legacyClient`, the app update and bots rule); `pause`, `stop`, and `draft` remain allowed.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use mighty_core::model::AppSnapshot;
use mighty_delegation::loops::{Criterion, Limits, LoopRecord, LoopState};
use mighty_remote::phone::desk::{MobileError, MobileLoopRequest};
use serde_json::{Map, Value, json};

use crate::host::Host;

/// The `/m1/info` capability of the loop routes.
pub const CAPABILITY: &str = "loops";
/// Capability advertising interactive loop control (`note`, `forget`, `draft`, `start`).
pub const CONTROL_CAPABILITY: &str = "loopControl";
/// MC-573: a loop started from the phone may ask for proposals, and `POST /m1/loops/{id}/proposal` answers them.
pub const PROPOSALS_CAPABILITY: &str = "loopProposals";
/// MC-578: every choice about a loop's improvement can be made from there: the next-loop point of a finished loop comes with it and is
/// answered (`POST /m1/loops/{id}/point`), a draft names the saved points its loop would be given, and `start` takes `usePoints` (and,
/// from a browser, the choices a phone already had: `improve`, `judge`, `rubric`, `propose`).
pub const IMPROVE_CAPABILITY: &str = "loopImprove";

const MAX_RAW_NOTE_BYTES: usize = 2048;
pub(crate) const NOTE_RATE_WINDOW: Duration = Duration::from_secs(30);
pub(crate) const NOTE_RATE_LIMIT: usize = 5;

/// Note send times per `(device, loop_id)`.
pub(crate) type NoteTimes = HashMap<(String, String), Vec<Instant>>;

static NOTE_RATE_TRACKER: LazyLock<Mutex<NoteTimes>> = LazyLock::new(Default::default);

/// Sliding-window rate limiter per `(device, loop_id)` to prevent flooding the 20-note FIFO cap.
pub(crate) fn allow_note_at(tracker: &mut NoteTimes, key: (String, String), now: Instant) -> bool {
    if tracker.len() > 256 {
        tracker.retain(|_, times| {
            times.retain(|&t| now.saturating_duration_since(t) < NOTE_RATE_WINDOW);
            !times.is_empty()
        });
    }
    let entry = tracker.entry(key).or_default();
    entry.retain(|&t| now.saturating_duration_since(t) < NOTE_RATE_WINDOW);
    if entry.len() >= NOTE_RATE_LIMIT {
        return false;
    }
    entry.push(now);
    true
}

/// Parsed payload for `POST /m1/loops/start`.
#[derive(Debug, Clone, PartialEq)]
pub struct StartArgs {
    pub workspace_id: String,
    pub agent: String,
    pub model: Option<String>,
    pub goal: String,
    pub criteria_raw: Value,
    pub limits_raw: Value,
    pub after_raw: Value,
}

/// What a phone asked of a loop.
#[derive(Debug, Clone, PartialEq)]
pub enum LoopAction {
    Pause(String),
    Resume(String),
    Stop(String),
    Note {
        id: String,
        text: String,
    },
    Forget {
        id: String,
        discard: bool,
    },
    /// MC-293: 병합 of a passed loop's worktree, as the desktop's loop report does it (`loops::merge`).
    Merge(String),
    /// MC-573: the person's word on a loop's proposals.
    Proposal {
        id: String,
        answer: crate::loop_proposals::Answer,
    },
    /// MC-578: the person's word on a finished loop's next-loop point: its situation and action as they saw or edited them, or None: dropped.
    Point {
        id: String,
        save: Option<(String, String)>,
    },
    Draft {
        workspace_id: String,
        goal: String,
    },
    Start(Box<StartArgs>),
}

impl LoopAction {
    fn id(&self) -> &str {
        match self {
            LoopAction::Pause(id) | LoopAction::Resume(id) | LoopAction::Stop(id) | LoopAction::Merge(id) => id,
            LoopAction::Note { id, .. }
            | LoopAction::Forget { id, .. }
            | LoopAction::Proposal { id, .. }
            | LoopAction::Point { id, .. } => id,
            LoopAction::Draft { workspace_id, .. } => workspace_id,
            LoopAction::Start(args) => &args.workspace_id,
        }
    }

    fn starts_work(&self) -> bool {
        matches!(
            self,
            LoopAction::Resume(_)
                | LoopAction::Note { .. }
                | LoopAction::Forget { .. }
                | LoopAction::Merge(_)
                | LoopAction::Proposal { .. }
                | LoopAction::Point { .. }
                | LoopAction::Start(_)
        )
    }
}

fn refusal(status: u16, message: impl Into<String>) -> MobileError {
    MobileError::request(status, message, None)
}

fn unknown() -> MobileError {
    refusal(404, "Mobile route not found.")
}

fn bad_body() -> MobileError {
    refusal(400, "Invalid request body.")
}

/// Parses `POST /m1/loops/{id}/{verb}` (`pause`, `resume`, `stop`, `note`, `forget`, `proposal`, `point`) and `POST /m1/loops/{draft|start}`.
pub fn parse(id: &str, verb: &str, body: &Map<String, Value>) -> Result<LoopAction, MobileError> {
    let id = id.trim();
    match verb {
        "draft" => {
            if !id.is_empty() {
                return Err(unknown());
            }
            for key in body.keys() {
                if !matches!(key.as_str(), "workspaceId" | "goal") {
                    return Err(bad_body());
                }
            }
            let workspace_id =
                body.get("workspaceId").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(bad_body)?;
            let goal = match body.get("goal") {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(text)) => {
                    if text.contains('\0') {
                        return Err(bad_body());
                    }
                    text.clone()
                }
                Some(_) => return Err(bad_body()),
            };
            return Ok(LoopAction::Draft { workspace_id: workspace_id.to_string(), goal });
        }
        "start" => {
            if !id.is_empty() {
                return Err(unknown());
            }
            for key in body.keys() {
                if !matches!(
                    key.as_str(),
                    "workspaceId"
                        | "agent"
                        | "model"
                        | "goal"
                        | "criteria"
                        | "limits"
                        | "improve"
                        | "judge"
                        | "rubric"
                        | "freshContext"
                        | "propose"
                        | "usePoints"
                ) {
                    return Err(bad_body());
                }
            }
            let workspace_id =
                body.get("workspaceId").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(bad_body)?;
            let goal = body.get("goal").and_then(Value::as_str).ok_or_else(bad_body)?;
            if goal.trim().is_empty() || goal.contains('\0') {
                return Err(bad_body());
            }
            let goal = goal.to_string();
            let agent = match body.get("agent") {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        String::new()
                    } else if mighty_core::wire::PROVIDERS.contains(&trimmed) {
                        trimmed.to_string()
                    } else {
                        return Err(refusal(400, "Unknown provider."));
                    }
                }
                Some(_) => return Err(bad_body()),
            };
            let model = match body.get("model") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        None
                    } else if mighty_core::wire::model(trimmed) {
                        Some(trimmed.to_string())
                    } else {
                        return Err(bad_body());
                    }
                }
                Some(_) => return Err(bad_body()),
            };
            let criteria_raw = body.get("criteria").filter(|v| v.is_array()).cloned().ok_or_else(bad_body)?;
            let limits_raw = body.get("limits").cloned().unwrap_or(Value::Null);
            let after_raw = json!({
                "improve": body.get("improve").cloned().unwrap_or(Value::Null),
                "judge": body.get("judge").cloned().unwrap_or(Value::Null),
                "rubric": body.get("rubric").cloned().unwrap_or(Value::Null),
                "usageLimitFallback": Value::Null,
                "freshContext": body.get("freshContext").cloned().unwrap_or(Value::Null),
                "propose": body.get("propose").cloned().unwrap_or(Value::Null),
                "usePoints": body.get("usePoints").cloned().unwrap_or(Value::Null),
            });
            return Ok(LoopAction::Start(Box::new(StartArgs {
                workspace_id: workspace_id.to_string(),
                agent,
                model,
                goal,
                criteria_raw,
                limits_raw,
                after_raw,
            })));
        }
        _ => {}
    }

    if id.is_empty() {
        return Err(unknown());
    }
    let id = id.to_string();
    match verb {
        "pause" | "resume" | "stop" | "merge" => {
            if !body.is_empty() {
                return Err(bad_body());
            }
            Ok(match verb {
                "pause" => LoopAction::Pause(id),
                "resume" => LoopAction::Resume(id),
                "stop" => LoopAction::Stop(id),
                "merge" => LoopAction::Merge(id),
                _ => unreachable!(),
            })
        }
        "note" => {
            if body.len() != 1 || !body.contains_key("text") {
                return Err(bad_body());
            }
            let text = body.get("text").and_then(Value::as_str).ok_or_else(bad_body)?;
            if text.trim().is_empty()
                || text.len() > MAX_RAW_NOTE_BYTES
                || text.contains('\0')
                || mighty_delegation::loops::sanitize_note_text(text, usize::MAX).is_empty()
            {
                return Err(bad_body());
            }
            Ok(LoopAction::Note { id, text: text.to_string() })
        }
        "proposal" => {
            if body.keys().any(|key| !matches!(key.as_str(), "proposalId" | "accept" | "auto")) {
                return Err(bad_body());
            }
            let answer = crate::loop_proposals::Answer::read(&Value::Object(body.clone())).ok_or_else(bad_body)?;
            Ok(LoopAction::Proposal { id, answer })
        }
        "point" => {
            let save = body.get("save").and_then(Value::as_bool).ok_or_else(bad_body)?;
            let words = |key: &str| {
                let text = body.get(key).and_then(Value::as_str).map(str::trim).ok_or_else(bad_body)?;
                let fits = !text.is_empty() && !text.contains('\0') && text.chars().count() <= mighty_delegation::loop_points::POINT_CHARS;
                fits.then(|| text.to_string()).ok_or_else(bad_body)
            };
            // Nothing beside the word itself: a drop that carries text is not one this app sent.
            if body.len() != if save { 3 } else { 1 } {
                return Err(bad_body());
            }
            Ok(LoopAction::Point { id, save: if save { Some((words("situation")?, words("action")?)) } else { None } })
        }
        "forget" => {
            for key in body.keys() {
                if key != "discard" {
                    return Err(bad_body());
                }
            }
            let discard = match body.get("discard") {
                None => false,
                Some(Value::Bool(flag)) => *flag,
                Some(_) => return Err(bad_body()),
            };
            Ok(LoopAction::Forget { id, discard })
        }
        _ => Err(unknown()),
    }
}

/// Validates `POST /m1/loops/start` payload fields (`criteria`, `limits`, `after`) into `400 Bad Request` errors
/// before reaching `start_in_workspace` (whose runtime refusals map to `409 Conflict`).
pub(crate) fn validate_start_args(
    args: &StartArgs,
    l: &mighty_core::locale::Locale,
) -> Result<(Vec<Criterion>, Limits, crate::loops::After), MobileError> {
    let raw_criteria: Vec<Criterion> = serde_json::from_value(args.criteria_raw.clone()).map_err(|_| bad_body())?;
    let criteria =
        mighty_delegation::loops::normalize_criteria(raw_criteria).map_err(|e| refusal(400, crate::loops::criteria_error(l, e)))?;
    let limits = crate::loops::parse_limits(&args.limits_raw)
        .and_then(Limits::checked)
        .ok_or_else(|| refusal(400, l.get("loop.host.error.limits")))?;
    let after = crate::loops::After::read(&args.after_raw).ok_or_else(|| refusal(400, l.get("loop.host.error.after")))?;
    if criteria.iter().any(|c| c.decides() && c.level == mighty_delegation::loops::Level::L5) && !after.has_judge() {
        return Err(refusal(400, l.get("loop.host.error.l5RequiresJudge")));
    }
    Ok((criteria, limits, after))
}

/// Checks a phone's loop action against device identity and visible loops (or workspaces for draft/start).
pub fn check(action: &LoopAction, visible_ids: &[String], device: &str, l: &mighty_core::locale::Locale) -> Result<(), MobileError> {
    if action.starts_work() && device == mighty_platform::pairing::identity_file::LEGACY {
        return Err(MobileError::request(403, l.get("phone.screenShare.refusal.legacyClient"), Some("legacyClient")));
    }
    if !visible_ids.iter().any(|id| id == action.id()) {
        return Err(refusal(404, l.get("loop.host.error.notFound")));
    }
    Ok(())
}

/// MC-246: enforces [`check`] plus refusing work-starting actions (`resume`) when the host's Loops switch is off,
/// while still allowing `pause` and `stop` on visible loops.
pub fn check_with_enabled(
    action: &LoopAction,
    enabled: bool,
    visible_ids: &[String],
    device: &str,
    l: &mighty_core::locale::Locale,
) -> Result<(), MobileError> {
    check(action, visible_ids, device, l)?;
    if action.starts_work() && !enabled {
        return Err(refusal(409, l.get("loop.host.error.off")));
    }
    Ok(())
}

/// Whether `workspace_id` is visible to the phone (`allowed` is None when every local workspace is visible).
fn sees(snapshot: &AppSnapshot, allowed: Option<&[String]>, workspace_id: &str) -> bool {
    if snapshot.workspace(workspace_id).is_some_and(|w| w.remote.is_some()) {
        return false;
    }
    allowed.is_none_or(|ids| ids.iter().any(|id| id == workspace_id))
}

/// Whether a loop's live progress is sent: while it runs, and while its merge step (MC-248) checks the criteria again, as the desktop's.
fn shows_progress(record: &LoopRecord) -> bool {
    record.state == LoopState::Running
        || record.merge_step.as_ref().is_some_and(|s| s.stage == mighty_delegation::loops::MergeStage::Checking)
}

/// One loop record enriched with live progress, workspace name, worktree branch/baseBranch, and whether its pane is open on the phone.
pub fn loop_value(record: &LoopRecord, snapshot: &AppSnapshot, progress: Option<Value>) -> Value {
    let mut value = serde_json::to_value(record).unwrap_or_else(|_| json!({}));
    if let Some(map) = value.as_object_mut() {
        // MC-526, MC-578: the point for the next loop, without the host's own marks: where it is stored, when it was asked, its cost.
        if let Some(point) = map.get_mut("nextLoopPoint").and_then(Value::as_object_mut) {
            point.retain(|key, _| matches!(key.as_str(), "at" | "state" | "situation" | "action" | "evidence" | "agent"));
        }
        // MC-573: what the web search brought is the evaluator's reading, not the card's.
        if let Some(proposals) = map.get_mut("proposals").and_then(Value::as_object_mut) {
            proposals.remove("research");
            proposals.remove("judgedTree");
        }
        // MC-274: the phone says why in a sentence and what to do; the output tails stay on the desktop.
        if let Some(detail) = map.get_mut("stopDetail").and_then(Value::as_object_mut) {
            detail.remove("output");
            for criterion in detail.get_mut("criteria").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some(criterion) = criterion.as_object_mut() {
                    criterion.remove("output");
                }
            }
        }
        if shows_progress(record)
            && let Some(progress) = progress
        {
            map.insert("progress".into(), progress);
        }
        if let Some(workspace) = snapshot.workspace(&record.workspace_id) {
            let name = workspace.name().trim();
            if !name.is_empty() {
                map.insert("workspace".into(), json!(name));
            }
        }
        let pane = snapshot.session(&record.pane_id);
        let pane_open = pane.is_some_and(|p| snapshot.workspace(p.workspace_id()).is_some_and(|w| w.remote.is_none()));
        map.insert("paneOpen".into(), json!(pane_open));
        if let Some(branch) = pane.and_then(|p| p.pane_worktree.as_ref()).and_then(|w| w.branch.clone()).filter(|b| !b.is_empty()) {
            map.insert("branch".into(), json!(branch));
        }
        if let Some(base_branch) = record
            .merged_base_branch
            .clone()
            .filter(|b| !b.is_empty())
            .or_else(|| pane.and_then(|p| p.pane_worktree.as_ref()).and_then(|w| w.base_branch.clone()).filter(|b| !b.is_empty()))
        {
            map.insert("baseBranch".into(), json!(base_branch));
        }
    }
    value
}

/// `GET /m1/loops`: `{ enabled, loops }` filtered to the workspaces the phone sees. With the switch off the list is empty,
/// as on the desktop, where off hides every entry (MC-245).
pub fn payload(
    enabled: bool,
    records: &[LoopRecord],
    snapshot: &AppSnapshot,
    allowed: Option<&[String]>,
    mut progress_of: impl FnMut(&str) -> Option<Value>,
) -> Value {
    let loops: Vec<Value> = records
        .iter()
        .filter(|r| enabled && sees(snapshot, allowed, &r.workspace_id))
        .map(|r| {
            let progress = shows_progress(r).then(|| progress_of(&r.id)).flatten();
            loop_value(r, snapshot, progress)
        })
        .collect();
    json!({
        "enabled": enabled,
        "loops": loops,
    })
}

/// Digest of what `GET /m1/loops` shows, so `/m1/state`'s `loopsRevision` moves whenever any visible loop changes.
#[allow(dead_code, reason = "pure digest helper kept for direct unit testing; read_digest hashes live progress in place")]
pub fn digest(
    enabled: bool,
    records: &[LoopRecord],
    snapshot: &AppSnapshot,
    allowed: Option<&[String]>,
    mut progress_of: impl FnMut(&str) -> Option<Value>,
) -> String {
    hash_records(enabled, records, snapshot, allowed, |id, hash| {
        progress_of(id).map(|v| v.to_string()).hash(hash);
    })
}

fn hash_records(
    enabled: bool,
    records: &[LoopRecord],
    snapshot: &AppSnapshot,
    allowed: Option<&[String]>,
    mut hash_running_progress: impl FnMut(&str, &mut DefaultHasher),
) -> String {
    let mut hash = DefaultHasher::new();
    enabled.hash(&mut hash);
    if !enabled {
        return format!("{:016x}", hash.finish());
    }
    for r in records.iter().filter(|r| sees(snapshot, allowed, &r.workspace_id)) {
        (
            &r.id,
            &r.title,
            std::mem::discriminant(&r.state),
            std::mem::discriminant(&r.phase),
            r.pausing,
            r.stop_reason.as_ref().map(std::mem::discriminant),
            &r.pause_reason,
            &r.usage_limit_fallback,
            &r.limit_resets_at,
            &r.switched_from_provider,
            &r.merged_commit,
            r.require_new_test,
        )
            .hash(&mut hash);
        r.merged_base_branch.hash(&mut hash);
        // MC-274: why it stopped (its outputs are not sent, so not hashed).
        r.stop_detail
            .as_ref()
            .map(|d| (&d.phase, d.iteration, d.criteria.iter().map(|c| (&c.id, &c.said)).collect::<Vec<_>>(), &d.message))
            .hash(&mut hash);
        // MC-248/249: the merge step and 루프 완료 change what the phone shows.
        r.completed_at.hash(&mut hash);
        r.merge_step.as_ref().map(|s| serde_json::to_string(s).unwrap_or_default()).hash(&mut hash);
        r.iterations.len().hash(&mut hash);
        if let Some(it) = r.iterations.last() {
            (it.n, std::mem::discriminant(&it.outcome), &it.failed, it.changed_files, it.added, it.removed, &it.finished_at)
                .hash(&mut hash);
        }
        r.improvements.len().hash(&mut hash);
        if let Some(imp) = r.improvements.last() {
            (imp.round, std::mem::discriminant(&imp.lens), std::mem::discriminant(&imp.outcome), imp.changed_files, &imp.finished_at)
                .hash(&mut hash);
        }
        // MC-573: a card that came, was answered, or is answered by itself from now on.
        if let Some(p) = &r.proposals {
            (p.auto_accept, p.asks.len()).hash(&mut hash);
            for item in &p.items {
                (&item.id, std::mem::discriminant(&item.status), item.auto).hash(&mut hash);
            }
        }
        // MC-578: a point that was found, saved or dropped.
        r.next_loop_point.as_ref().map(|p| (&p.at, std::mem::discriminant(&p.state), &p.situation, &p.action)).hash(&mut hash);
        r.judgements.len().hash(&mut hash);
        if let Some(j) = r.judgements.last() {
            (&j.at, std::mem::discriminant(&j.verdict), &j.reason).hash(&mut hash);
        }
        r.limit_runs.len().hash(&mut hash);
        if let Some(lr) = r.limit_runs.last() {
            (&lr.run_id, &lr.kind, lr.changed_files, lr.in_turn, &lr.finished_at).hash(&mut hash);
        }
        r.cut_off.as_ref().map(|c| (&c.started_at, &c.runs)).hash(&mut hash);
        r.agent_notes.len().hash(&mut hash);
        for note in &r.agent_notes {
            (&note.id, note.delivered).hash(&mut hash);
        }
        if let Some(note) = r.agent_notes.last() {
            (&note.id, &note.from, &note.text, &note.at, note.delivered).hash(&mut hash);
        }
        for c in &r.criteria {
            (&c.id, std::mem::discriminant(&c.status), c.evidence.as_ref().map(|e| (&e.at, &e.summary))).hash(&mut hash);
        }
        r.guard.flags.len().hash(&mut hash);
        for flag in &r.guard.flags {
            std::mem::discriminant(flag).hash(&mut hash);
        }
        (
            r.guard.touched.len(),
            r.guard.tests_at_start,
            r.guard.tests_now,
            r.guard.skips_added,
            r.guard.unavailable,
            &r.guard.unavailable_reason,
        )
            .hash(&mut hash);
        ((r.active_minutes * 10.0) as i64, &r.active_at, (r.cost_usd * 10_000.0) as i64).hash(&mut hash);
        let pane = snapshot.session(&r.pane_id);
        let pane_open = pane.is_some_and(|p| snapshot.workspace(p.workspace_id()).is_some_and(|w| w.remote.is_none()));
        pane_open.hash(&mut hash);
        pane.and_then(|p| p.pane_worktree.as_ref()).map(|w| (w.branch.as_deref(), w.base_branch.as_deref())).hash(&mut hash);
        if shows_progress(r) {
            hash_running_progress(&r.id, &mut hash);
        }
    }
    format!("{:016x}", hash.finish())
}

// ── the desk's side (reads the app) ────────────────────────────────────────────────────────────────────────────────────

/// [`mighty_remote::phone::desk::PhoneDesk::loops`].
/// Short-circuits without cloning any records when loops are disabled, and clones only visible records under the store lock.
pub fn read(host: &Host, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> Value {
    let (enabled, visible) = crate::loops::with_list_snapshot(host, |enabled, records| {
        if !enabled {
            return (false, Vec::new());
        }
        let visible: Vec<LoopRecord> = records.iter().filter(|r| sees(snapshot, allowed, &r.workspace_id)).cloned().collect();
        (true, visible)
    });
    let mut value = payload(enabled, &visible, snapshot, allowed, crate::loops::progress_value);
    with_remote(&mut value, enabled, allowed, crate::mirror::phone_remote_loops);
    value
}

/// MC-293: the connected computers' loops after this computer's own, to a phone that sees every workspace here while the Loops
/// switch is on (a phone held to some workspaces sees none of another computer's).
fn with_remote(value: &mut Value, enabled: bool, allowed: Option<&[String]>, remote: impl FnOnce() -> Vec<Value>) {
    if !enabled || allowed.is_some() {
        return;
    }
    if let Some(list) = value.get_mut("loops").and_then(Value::as_array_mut) {
        list.extend(remote());
    }
}

/// [`mighty_remote::phone::desk::PhoneDesk::loops_digest`].
pub fn read_digest(host: &Host, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> String {
    let own = crate::loops::with_list_snapshot(host, |enabled, records| {
        (enabled, hash_records(enabled, records, snapshot, allowed, crate::loops::hash_progress))
    });
    let mut remote = json!({ "loops": [] });
    with_remote(&mut remote, own.0, allowed, crate::mirror::phone_remote_loops);
    let shown = remote["loops"].as_array().is_some_and(|l| !l.is_empty());
    if !shown {
        return own.1;
    }
    let mut hash = DefaultHasher::new();
    (own.1, remote.to_string()).hash(&mut hash);
    format!("{:016x}", hash.finish())
}

/// [`mighty_remote::phone::desk::PhoneDesk::loop_rounds`].
pub fn rounds(host: &Host, snapshot: &AppSnapshot, id: &str, allowed: Option<&[String]>) -> Result<Value, MobileError> {
    let l = host.locale;
    let id = id.trim();
    if id.is_empty() {
        return Err(unknown());
    }
    let visible = crate::loops::workspace_of(host, id).is_some_and(|ws| sees(snapshot, allowed, &ws));
    if !visible {
        return Err(refusal(404, l.get("loop.host.error.notFound")));
    }
    crate::loops::rounds_value(host, id).ok_or_else(|| refusal(404, l.get("loop.host.error.notFound")))
}

/// MC-246: what [`act`] decides before it touches any loop: the request parsed, the loop (by `workspace_of`, its workspace in the
/// loop store) or the workspace it names held to what the phone sees, and the work-starting verbs refused while the computer's Loops
/// switch (`enabled`) is off. The action to carry out.
pub(crate) fn admit(
    request: &MobileLoopRequest,
    snapshot: &AppSnapshot,
    enabled: bool,
    workspace_of: impl Fn(&str) -> Option<String>,
    l: &mighty_core::locale::Locale,
) -> Result<LoopAction, MobileError> {
    let action = parse(&request.id, &request.verb, &request.body)?;
    let allowed = request.allowed.as_deref();
    let visible_ids: Vec<String> = match &action {
        LoopAction::Draft { workspace_id, .. } => {
            if snapshot.workspace(workspace_id).is_some() && sees(snapshot, allowed, workspace_id) {
                vec![workspace_id.clone()]
            } else {
                Vec::new()
            }
        }
        LoopAction::Start(args) => {
            if snapshot.workspace(&args.workspace_id).is_some() && sees(snapshot, allowed, &args.workspace_id) {
                vec![args.workspace_id.clone()]
            } else {
                Vec::new()
            }
        }
        _ => workspace_of(action.id()).filter(|ws| sees(snapshot, allowed, ws)).map(|_| vec![action.id().to_string()]).unwrap_or_default(),
    };
    check_with_enabled(&action, enabled, &visible_ids, &request.device, l)?;
    Ok(action)
}

/// Who asked, for the log: a connected computer through the remote mirror (MC-293), else a phone.
fn who(device: &str) -> &'static str {
    if device == mighty_remote::remote::mirror::desktop_host::DEVICE { "remote mirror" } else { "phone" }
}

/// [`mighty_remote::phone::desk::PhoneDesk::loop_action`]: pause, resume, stop, note, forget, draft, or start a loop.
pub async fn act(host: &Arc<Host>, snapshot: &AppSnapshot, request: MobileLoopRequest) -> Result<Value, MobileError> {
    act_from(host, snapshot, request, false).await
}

pub(crate) async fn act_from(
    host: &Arc<Host>,
    snapshot: &AppSnapshot,
    request: MobileLoopRequest,
    web: bool,
) -> Result<Value, MobileError> {
    let l = host.locale;
    let action = admit(&request, snapshot, crate::loops::enabled(host), |id| crate::loops::workspace_of(host, id), &l)?;
    let busy = |words: String| refusal(409, words);
    let record = match action {
        LoopAction::Pause(id) => {
            host.log.line(&format!("{}: loop {id} pause", who(&request.device)));
            crate::loops::pause(host, &id).await.map_err(busy)?
        }
        LoopAction::Resume(id) => {
            host.log.line(&format!("{}: loop {id} resume", who(&request.device)));
            crate::loops::resume_from(host, &id, web).await.map_err(busy)?
        }
        LoopAction::Stop(id) => {
            host.log.line(&format!("{}: loop {id} stop", who(&request.device)));
            crate::loops::stop(host, &id).await.map_err(busy)?
        }
        LoopAction::Note { id, text } => {
            let allowed_now = {
                let mut tracker = crate::host::lock(&NOTE_RATE_TRACKER);
                allow_note_at(&mut tracker, (request.device.clone(), id.clone()), Instant::now())
            };
            if !allowed_now {
                return Err(refusal(429, l.get("loop.host.error.noteRateLimit")));
            }
            host.log.line(&format!("{}: loop {id} note", who(&request.device)));
            let (updated, _) = crate::loops::post_agent_note(host, &id, "user", None, &text).map_err(busy)?;
            updated
        }
        LoopAction::Proposal { id, answer } => {
            host.log.line(&format!("{}: loop {id} proposal", who(&request.device)));
            crate::loop_proposals::answer(host, &id, answer, web).await.map_err(busy)?
        }
        LoopAction::Point { id, save } => {
            host.log.line(&format!("{}: loop {id} point", who(&request.device)));
            match save {
                Some((situation, action)) => crate::loop_points::save(host, &id, &situation, &action),
                None => crate::loop_points::drop_point(host, &id),
            }
            .map_err(busy)?
        }
        LoopAction::Forget { id, discard } => {
            host.log.line(&format!("phone: loop {id} forget (discard={discard})"));
            crate::loops::forget_from_phone(host, &id, discard).await.map_err(busy)?;
            return Ok(json!({ "forgotten": true, "id": id }));
        }
        LoopAction::Merge(id) => {
            host.log.line(&format!("{}: loop {id} merge", who(&request.device)));
            let merged = crate::loops::merge(host, &id).await.map_err(busy)?;
            return Ok(json!({ "id": id, "merge": merged }));
        }
        LoopAction::Draft { workspace_id, goal } => {
            let mut draft = crate::loops::draft_in_workspace(host, &workspace_id, &goal).await.map_err(busy)?;
            // MC-578: the saved points a loop started now would be given, so the person can leave them out.
            draft.used_points = crate::loop_points::for_start(host, &workspace_id);
            return serde_json::to_value(&draft).map_err(|e| MobileError::Failed(e.to_string()));
        }
        LoopAction::Start(args) => {
            let (criteria, limits, after) = validate_start_args(&args, &l)?;
            host.log.line(&format!("phone: loop start in {}", args.workspace_id));
            crate::loops::start_from(host, &args.workspace_id, (&args.agent, args.model, web), &args.goal, criteria, limits, after)
                .await
                .map_err(busy)?
        }
    };
    let fresh = host.runs().map(|r| r.service.snapshot()).unwrap_or_else(|| host.current());
    let progress = (record.state == LoopState::Running).then(|| crate::loops::progress_value(&record.id)).flatten();
    Ok(loop_value(&record, &fresh, progress))
}

#[cfg(test)]
mod tests {
    use mighty_core::model::{PaneWorktree, RunSession, Workspace};
    use mighty_delegation::loops::{Check, CheckKind, Criterion, CriterionStatus, Level, LoopRecord, LoopState};

    use super::*;

    fn en() -> mighty_core::locale::Locale {
        mighty_core::locale::Locale::new("en")
    }

    fn status(result: Result<impl std::fmt::Debug, MobileError>) -> u16 {
        match result {
            Err(MobileError::Request { status, .. }) => status,
            other => panic!("not refused: {other:?}"),
        }
    }

    fn record(id: &str, pane: &str, workspace: &str, state: LoopState) -> LoopRecord {
        let mut r = LoopRecord::draft(
            id.into(),
            pane,
            workspace,
            "Fix failing tests",
            vec![Criterion {
                id: "c1".into(),
                text: "Unit tests pass".into(),
                check: Check { kind: CheckKind::Command, name: None, command: Some("npm test".into()), cwd: None },
                level: Level::L2,
                status: CriterionStatus::Pending,
                evidence: None,
            }],
        );
        r.state = state;
        r
    }

    fn snapshot_with_workspaces() -> AppSnapshot {
        let mut snap = AppSnapshot::default();
        snap.workspaces_mut().push(Workspace {
            id: Some("ws-1".into()),
            name: Some("App".into()),
            path: Some("/tmp/app".into()),
            ..Workspace::default()
        });
        snap.workspaces_mut().push(Workspace {
            id: Some("ws-2".into()),
            name: Some("Other".into()),
            path: Some("/tmp/other".into()),
            ..Workspace::default()
        });
        snap.sessions_mut().push(Arc::new(RunSession {
            id: Some("p1".into()),
            workspace_id: Some("ws-1".into()),
            pane_worktree: Some(PaneWorktree { branch: Some("mighty/p1".into()), ..PaneWorktree::default() }),
            ..RunSession::default()
        }));
        snap
    }

    #[test]
    fn a_loop_route_parses_verbs_and_rejects_unexpected_bodies() {
        let empty = Map::new();
        assert_eq!(parse("l1", "pause", &empty).unwrap(), LoopAction::Pause("l1".into()));
        assert_eq!(parse("l1", "resume", &empty).unwrap(), LoopAction::Resume("l1".into()));
        assert_eq!(parse("l1", "stop", &empty).unwrap(), LoopAction::Stop("l1".into()));
        assert_eq!(status(parse("l1", "delete", &empty)), 404);
        assert_eq!(status(parse(" ", "pause", &empty)), 404);
        let non_empty = json!({"force": true}).as_object().cloned().unwrap();
        assert_eq!(status(parse("l1", "stop", &non_empty)), 400);
    }

    /// MC-293 × MC-295: a loop started from another computer keeps the person's rubric for the judge.
    #[test]
    fn a_remote_start_keeps_the_rubric() {
        let body =
            json!({"workspaceId": "ws-1", "goal": "g", "criteria": [], "freshContext": true, "judge": "auto", "rubric": "- a wrong password shows an error"})
                .as_object()
                .cloned()
                .unwrap();
        let LoopAction::Start(args) = parse("", "start", &body).unwrap() else { panic!("a start") };
        assert_eq!(args.after_raw["freshContext"], json!(true));
        assert_eq!(args.after_raw["rubric"], json!("- a wrong password shows an error"));
        assert!(crate::loops::After::read(&args.after_raw).is_some());
        let mut bad = body.clone();
        bad.insert("rubric".into(), json!(3));
        let LoopAction::Start(args) = parse("", "start", &bad).unwrap() else { panic!("a start") };
        assert!(crate::loops::After::read(&args.after_raw).is_none(), "a rubric that is not text is refused");
    }

    /// MC-293: 병합 is a verb of the shared handler (the remote mirror's, and the phone's), with no body, and it starts work.
    #[test]
    fn a_merge_is_a_loop_verb_that_starts_work() {
        let empty = Map::new();
        assert_eq!(parse("l1", "merge", &empty).unwrap(), LoopAction::Merge("l1".into()));
        assert_eq!(status(parse("l1", "merge", &json!({"force": true}).as_object().cloned().unwrap())), 400);
        let legacy = mighty_platform::pairing::identity_file::LEGACY;
        assert_eq!(status(check(&LoopAction::Merge("l1".into()), &["l1".to_string()], legacy, &en())), 403);
        assert_eq!(status(check_with_enabled(&LoopAction::Merge("l1".into()), false, &["l1".to_string()], "phone-1", &en())), 409);
    }

    /// MC-293: the connected computers' loops come after this computer's own, only to a phone that sees every workspace, with the
    /// switch on.
    #[test]
    fn remote_loops_follow_only_for_a_phone_that_sees_everything() {
        let remote = || vec![json!({ "id": "far-1", "computer": "studio-pc", "readOnly": true })];
        let mut all = json!({ "enabled": true, "loops": [{ "id": "l1" }] });
        with_remote(&mut all, true, None, remote);
        assert_eq!(all["loops"].as_array().unwrap().iter().map(|l| l["id"].clone()).collect::<Vec<_>>(), [json!("l1"), json!("far-1")]);
        let mut held = json!({ "enabled": true, "loops": [] });
        with_remote(&mut held, true, Some(&["ws-1".to_string()]), remote);
        assert_eq!(held["loops"], json!([]));
        let mut off = json!({ "enabled": false, "loops": [] });
        with_remote(&mut off, false, None, remote);
        assert_eq!(off["loops"], json!([]));
    }

    #[test]
    fn a_loop_action_enforces_visibility_and_legacy_device_rules() {
        let l = en();
        let visible = vec!["l1".to_string()];
        assert!(check(&LoopAction::Pause("l1".into()), &visible, "phone-1", &l).is_ok());
        assert!(check(&LoopAction::Resume("l1".into()), &visible, "phone-1", &l).is_ok());
        assert!(check(&LoopAction::Stop("l1".into()), &visible, "phone-1", &l).is_ok());
        assert_eq!(status(check(&LoopAction::Pause("l2".into()), &visible, "phone-1", &l)), 404);

        let legacy = mighty_platform::pairing::identity_file::LEGACY;
        match check(&LoopAction::Resume("l1".into()), &visible, legacy, &l) {
            Err(MobileError::Request { status: 403, code, .. }) => assert_eq!(code.as_deref(), Some("legacyClient")),
            other => panic!("legacy resume must fail with 403 legacyClient: {other:?}"),
        }
        assert!(check(&LoopAction::Pause("l1".into()), &visible, legacy, &l).is_ok());
        assert!(check(&LoopAction::Stop("l1".into()), &visible, legacy, &l).is_ok());
    }

    #[test]
    fn payload_and_digest_filter_by_workspace_and_reflect_progress() {
        let snap = snapshot_with_workspaces();
        let r1 = record("l1", "p1", "ws-1", LoopState::Running);
        let r2 = record("l2", "p2", "ws-2", LoopState::Paused);
        let records = vec![r1.clone(), r2];

        let allowed = vec!["ws-1".to_string()];
        let out = payload(true, &records, &snap, Some(&allowed), |id| {
            (id == "l1").then(|| json!({ "step": "check", "since": "2026-12-01T00:00:00Z" }))
        });
        assert_eq!(out["enabled"], true);
        let list = out["loops"].as_array().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["id"], "l1");
        assert_eq!(list[0]["workspace"], "App");
        assert_eq!(list[0]["branch"], "mighty/p1");
        assert_eq!(list[0]["paneOpen"], true);
        assert_eq!(list[0]["progress"]["step"], "check");

        let d1 = digest(true, &records, &snap, Some(&allowed), |_| Some(json!({ "step": "turn" })));
        let d2 = digest(true, &records, &snap, Some(&allowed), |_| Some(json!({ "step": "check" })));
        let d3 = digest(false, &records, &snap, Some(&allowed), |_| Some(json!({ "step": "turn" })));
        assert_ne!(d1, d2, "digest moves when running progress step moves");
        assert_ne!(d1, d3, "digest moves when enabled switch toggles");

        let mut paused = r1;
        paused.state = LoopState::Paused;
        let d4 = digest(true, &[paused], &snap, Some(&allowed), |_| None);
        assert_ne!(d1, d4, "digest moves when loop state changes");
    }

    /// Another computer's workspace open here is that computer's: its loops are not sent as this one's, even to a phone that sees all.
    #[test]
    fn a_loop_of_a_remote_workspace_is_not_sent_as_this_computers() {
        let mut snap = snapshot_with_workspaces();
        snap.workspaces_mut()[1].remote = Some(mighty_core::model::RemoteWorkspaceReference {
            connection_id: Some("c1".into()),
            workspace_id: Some("far".into()),
            host_name: Some("studio-pc".into()),
            version: 2,
            mirror: false,
        });
        let records = vec![record("l1", "p1", "ws-1", LoopState::Paused), record("l2", "p2", "ws-2", LoopState::Paused)];
        for allowed in [None, Some(["ws-1".to_string(), "ws-2".to_string()])] {
            let sent = payload(true, &records, &snap, allowed.as_ref().map(|ids| ids.as_slice()), |_| None);
            let ids: Vec<_> = sent["loops"].as_array().unwrap().iter().map(|l| l["id"].clone()).collect();
            assert_eq!(ids, ["l1"], "{allowed:?}");
        }
    }

    /// MC-274: the phone gets why a loop stopped (the criterion, its command, what it said) but none of the output tails.
    #[test]
    fn the_phone_gets_the_stop_detail_without_its_output() {
        use mighty_delegation::loops::{LoopStop, StopCause, StopCriterion, StopDetail, StopPhase};
        let snap = snapshot_with_workspaces();
        let mut failed = record("l1", "p1", "ws-1", LoopState::Failed);
        failed.stop_reason = Some(LoopStop::CriterionUnrunnable);
        failed.stop_detail = Some(StopDetail {
            returned_round: None,
            reason: LoopStop::CriterionUnrunnable,
            phase: StopPhase::Baseline,
            iteration: None,
            criteria: vec![StopCriterion {
                id: "c1".into(),
                title: "Python tests".into(),
                command: Some("pytest".into()),
                cwd: Some("server".into()),
                exit_code: Some(127),
                timed_out: false,
                cause: StopCause::CommandNotFound,
                said: "sh: pytest: command not found".into(),
                output: "collecting\nsh: pytest: command not found".into(),
            }],
            command: None,
            message: None,
            output: "setup output".into(),
        });
        failed.next_loop_point = Some(mighty_delegation::loop_points::NextLoopPoint::default());
        failed.used_points = vec![mighty_delegation::loop_points::UsedPoint { id: "p".into(), text: "t".into() }];
        let value = loop_value(&failed, &snap, None);
        assert_eq!(value["usedPoints"], json!([{ "id": "p", "text": "t" }]), "MC-578: what the loop was given is read there too");
        let detail = &value["stopDetail"];
        assert_eq!(detail["reason"], "criterionUnrunnable");
        assert_eq!(detail["criteria"][0]["said"], "sh: pytest: command not found");
        assert_eq!(detail["criteria"][0]["cwd"], "server");
        assert!(detail.get("output").is_none() && detail["criteria"][0].get("output").is_none(), "{detail}");
        let before = digest(true, std::slice::from_ref(&failed), &snap, None, |_| None);
        failed.stop_detail.as_mut().unwrap().criteria[0].said = "other".into();
        assert_ne!(before, digest(true, &[failed], &snap, None, |_| None), "the digest follows what the phone shows");
    }

    /// MC-245: off hides every entry on the phone too (the help says so, and the desktop hides its loops tab).
    #[test]
    fn payload_lists_no_loops_while_the_switch_is_off() {
        let snap = snapshot_with_workspaces();
        let records = vec![record("l1", "p1", "ws-1", LoopState::Paused), record("l2", "p2", "ws-2", LoopState::Running)];
        let off = payload(false, &records, &snap, None, |_| None);
        assert_eq!(off["enabled"], false);
        assert_eq!(off["loops"].as_array().map(Vec::len), Some(0));
        let on = payload(true, &records, &snap, None, |_| None);
        assert_eq!(on["loops"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn digest_distinguishes_enum_transitions_without_json_serialization() {
        use mighty_delegation::loops::{
            GuardFlag, Improvement, ImprovementOutcome, Iteration, IterationKind, IterationOutcome, Judgement, Lens, LoopPhase, LoopStop,
            Verdict,
        };
        let snap = snapshot_with_workspaces();
        let base = record("l1", "p1", "ws-1", LoopState::Running);
        let d_base = digest(true, std::slice::from_ref(&base), &snap, None, |_| None);

        let mut phase_changed = base.clone();
        phase_changed.phase = LoopPhase::Verify;
        assert_ne!(d_base, digest(true, &[phase_changed], &snap, None, |_| None));

        let mut stopped = base.clone();
        stopped.state = LoopState::Stopped;
        stopped.stop_reason = Some(LoopStop::Person);
        let mut stopped_max = stopped.clone();
        stopped_max.stop_reason = Some(LoopStop::MaxIterations);
        assert_ne!(
            digest(true, &[stopped], &snap, None, |_| None),
            digest(true, &[stopped_max], &snap, None, |_| None),
            "different stop reasons produce distinct digests"
        );

        let mut iter_pass = base.clone();
        iter_pass.iterations.push(Iteration {
            n: 1,
            kind: IterationKind::Build,
            run_id: Some("r1".into()),
            earlier_runs: vec![],
            started_at: "2026-12-01T00:00:00Z".into(),
            finished_at: Some("2026-12-01T00:01:00Z".into()),
            outcome: IterationOutcome::Passed,
            failed: vec![],
            changed_files: 1,
            added: 2,
            removed: 1,
            cost_usd: 0.1,
            flaky: vec![],
        });
        let mut iter_fail = iter_pass.clone();
        iter_fail.iterations[0].outcome = IterationOutcome::Failed;
        assert_ne!(digest(true, &[iter_pass], &snap, None, |_| None), digest(true, &[iter_fail], &snap, None, |_| None));

        let mut imp_sec = base.clone();
        imp_sec.improvements.push(Improvement {
            round: 1,
            lens: Lens::Security,
            proposal: None,
            run_id: None,
            earlier_runs: vec![],
            started_at: "2026-12-01T00:02:00Z".into(),
            finished_at: None,
            outcome: ImprovementOutcome::Kept,
            changed_files: 1,
            added: 1,
            removed: 0,
            cost_usd: 0.1,
            failed: vec![],
            flags: vec![],
            reverted_tree: None,
            before: None,
            tests_before: 0,
        });
        let mut imp_perf = imp_sec.clone();
        imp_perf.improvements[0].lens = Lens::Performance;
        assert_ne!(digest(true, &[imp_sec], &snap, None, |_| None), digest(true, &[imp_perf], &snap, None, |_| None));

        let mut judge_met = base.clone();
        judge_met.judgements.push(Judgement {
            at: "2026-12-01T00:03:00Z".into(),
            verdict: Verdict::Met,
            reason: "ok".into(),
            agent: Some("codex".into()),
            model: None,
            same_agent: false,
            cost_usd: 0.05,
            open: None,
        });
        let mut judge_no = judge_met.clone();
        judge_no.judgements[0].verdict = Verdict::NotMet;
        assert_ne!(digest(true, &[judge_met], &snap, None, |_| None), digest(true, &[judge_no], &snap, None, |_| None));

        let mut crit_pass = base.clone();
        crit_pass.criteria[0].status = CriterionStatus::Passed;
        assert_ne!(d_base, digest(true, &[crit_pass], &snap, None, |_| None));

        let mut flagged = base.clone();
        flagged.guard.flags.push(GuardFlag::ProtectedChanged);
        assert_ne!(d_base, digest(true, &[flagged], &snap, None, |_| None));
    }
}
