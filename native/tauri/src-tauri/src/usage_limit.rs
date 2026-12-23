//! MC-224 / MC-225 / MC-226 / MC-227: Runtime coordinator for usage-limit agent continuation.
//!
//! Responsibilities:
//! - Track per-pane run origin (human-initiated vs automated/control/loop) and the original user prompt.
//! - Track known per-provider quota cooldowns (`exhausted_until`) merged with `accounts::statuses` & `usage::of`.
//! - Enforce once-per-request-per-provider attempts via `mighty_delegation::usage_limit::AttemptBook`.
//! - MC-225: On a human-initiated workspace agent pane usage-limit failure, spawn a non-blocking task that creates a new agent pane in
//!   the same working folder, wires reciprocal `continuedFrom` / `continuedTo` links, attaches a redacted handoff summary, and runs the
//!   original prompt.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use mighty_accounts::terminal::terminal_login;
use mighty_core::attachment::RunAttachment;
use mighty_core::model::{BotFallbackOrigin, ContinuationLink, RunSession, RunSettings, USAGE_LIMIT_PROVIDERS, Workspace};
use mighty_core::model_label::provider_label;
use mighty_core::wire;
use mighty_delegation::pane_worktree as wt_core;
use mighty_delegation::usage_limit::{
    AttemptBook, CandidateStatus, EligibilityContext, FallbackChoice, FallbackTarget, RevalidateFallbackInput, choose_fallback,
    restored_bot_permission, revalidate_in_place_fallback, should_restore_bot_origin,
};
use mighty_run::fork as conversation;
use mighty_run::model::StartRunRequest;

use crate::frame;
use crate::host::Host;
use crate::pane_worktree as worktrees;

const MAX_ACTIVE_REQUESTS: usize = 256;
const MAX_PENDING_HANDOFFS: usize = 128;

#[derive(Debug, Clone)]
struct ActiveRequest {
    prompt: String,
    human: bool,
    chain_id: String,
    seq: u64,
    /// The run was launched in plan mode (a style's plan-first launch), whatever the pane's own setting is.
    plan: bool,
    /// The request's files: the next agent gets the same request. Held only while the Labs switch is on.
    files: Vec<RunAttachment>,
}

#[derive(Debug, Default)]
struct RuntimeState {
    attempts: AttemptBook,
    active: HashMap<String, ActiveRequest>,
    /// Queue item IDs enqueued via `phone::control_send` (not human-initiated).
    control_queued: HashSet<String>,
    /// Last known quota exhaustion reset epoch per provider.
    exhausted_until: HashMap<String, i64>,
    /// Pending one-shot handoff prefix for in-place retries (standalone bots MC-226 & loops MC-227).
    pending_inline_handoff: HashMap<String, (u64, String)>,
    next_seq: u64,
}

impl RuntimeState {
    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    fn insert_active(&mut self, pane_id: String, prompt: String, human: bool, chain_id: String) {
        if !self.active.contains_key(&pane_id)
            && self.active.len() >= MAX_ACTIVE_REQUESTS
            && let Some(oldest_key) = self.active.iter().min_by_key(|(_, v)| v.seq).map(|(k, _)| k.clone())
            && let Some(evicted) = self.active.remove(&oldest_key)
            && !self.active.values().any(|v| v.chain_id == evicted.chain_id)
        {
            self.attempts.clear(&evicted.chain_id);
        }
        let seq = self.bump_seq();
        self.active.insert(pane_id, ActiveRequest { prompt, human, chain_id, seq, plan: false, files: vec![] });
    }

    fn insert_pending_handoff(&mut self, pane_id: String, handoff: String) {
        if !self.pending_inline_handoff.contains_key(&pane_id)
            && self.pending_inline_handoff.len() >= MAX_PENDING_HANDOFFS
            && let Some(oldest_key) = self.pending_inline_handoff.iter().min_by_key(|(_, (seq, _))| *seq).map(|(k, _)| k.clone())
        {
            self.pending_inline_handoff.remove(&oldest_key);
        }
        let seq = self.bump_seq();
        self.pending_inline_handoff.insert(pane_id, (seq, handoff));
    }

    fn record_request_starting(&mut self, request: &StartRunRequest, keep_files: bool) {
        // A selected room or page belongs to this provider and this submission only.
        if request.computer_target().is_some() {
            self.clear_pane(&request.session_id);
            return;
        }
        // Never clone potentially huge shell/unsupported-provider payloads into usage-limit tracking state.
        if request.kind != "claude" || !USAGE_LIMIT_PROVIDERS.contains(&request.provider.as_str()) {
            return;
        }
        if !self.active.contains_key(&request.session_id) {
            self.insert_active(request.session_id.clone(), request.input.clone(), false, request.session_id.clone());
        }
        // How this run really started: known only now (a style's launch decides it after the request was sent).
        if let Some(active) = self.active.get_mut(&request.session_id) {
            active.plan = request.permission_mode_override.as_deref() == Some("plan");
            active.files = if keep_files { request.attachments.clone().unwrap_or_default() } else { vec![] };
        }
    }

    fn clear_pane(&mut self, pane_id: &str) {
        if let Some(req) = self.active.remove(pane_id) {
            self.attempts.clear(&req.chain_id);
        }
        self.pending_inline_handoff.remove(pane_id);
    }
}

static STATE: OnceLock<Mutex<RuntimeState>> = OnceLock::new();

fn state() -> std::sync::MutexGuard<'static, RuntimeState> {
    STATE.get_or_init(|| Mutex::new(RuntimeState::default())).lock().unwrap_or_else(|p| p.into_inner())
}

/// Builds a readable continuation pane title without stacking provider suffixes across multi-hop continuations
/// (e.g. `"Fix auth (Codex)"` continuing to Antigravity becomes `"Fix auth (Antigravity)"`, not `"Fix auth (Codex) (Antigravity)"`).
fn continuation_pane_title(orig_title: &str, from_provider: &str, to_provider: &str) -> String {
    let cleaned: String = orig_title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut base = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let from_label = provider_label(from_provider);
    let to_label = provider_label(to_provider);
    let mut stripped = true;
    while stripped {
        stripped = false;
        for label in USAGE_LIMIT_PROVIDERS.iter().map(|p| provider_label(p)).chain(std::iter::once(from_label)) {
            let suffix = format!(" ({label})");
            if let Some(prefix) = base.strip_suffix(&suffix) {
                base = prefix.trim_end().to_string();
                stripped = true;
            }
        }
    }
    if base.is_empty() { to_label.to_string() } else { format!("{base} ({to_label})") }
}

fn now_epoch() -> i64 {
    chrono::Utc::now().timestamp()
}

/// MC-523: where the pane's newest request was sent from, which going on with it elsewhere keeps.
fn asked_from(host: &Host, id: &str) -> Option<mighty_core::model::RequestSource> {
    let view = host.view();
    view.snapshot.session(id)?.logs().iter().rev().find(|entry| entry.kind() == "user")?.source.clone()
}

/// Marks a newly queued item as non-human (`phone::control_send`) so `composer::drain_queue` knows not to treat it as human-initiated.
pub(crate) fn mark_control_queued(queue_item_id: &str) {
    let mut s = state();
    if s.control_queued.len() >= 512 {
        s.control_queued.clear();
    }
    s.control_queued.insert(queue_item_id.to_string());
}

/// Consumes whether `queue_item_id` was queued by a control/automation caller (returns `true` if human, `false` if control).
pub(crate) fn take_queued_is_human(queue_item_id: &str) -> bool {
    !state().control_queued.remove(queue_item_id)
}

/// Records the initiator and original user prompt right before a run starts on `pane_id`.
pub(crate) fn note_run_origin(pane_id: &str, prompt: &str, human: bool) {
    let mut s = state();
    // Preserve an inherited continuation chain if this pane was just spawned by `continue_agent_pane`.
    let chain_id = s
        .active
        .get(pane_id)
        .filter(|existing| existing.human == human && existing.prompt.trim() == prompt.trim())
        .map(|existing| existing.chain_id.clone())
        .unwrap_or_else(|| pane_id.to_string());
    s.insert_active(pane_id.to_string(), prompt.to_string(), human, chain_id);
}

/// Called from `runs.rs` on `ServiceEvent::RequestStarting(request)`: captures prompt if no explicit origin was noted yet, and how the
/// run was launched.
pub(crate) fn on_request_starting(host: &Host, request: &StartRunRequest) {
    let keep_files = host.view().snapshot.usage_limit_handoff_on();
    state().record_request_starting(request, keep_files);
}

/// The mode a bot may go back to its own agent `origin` in, from `mode` on `provider`.
fn restored_mode(origin: &BotFallbackOrigin, provider: &str, mode: &str) -> Option<String> {
    restored_bot_permission(&origin.provider, origin.permission_mode.as_deref(), origin.given_mode.as_deref(), provider, mode)
}

/// The permission mode the interrupted run had: what takes over may not do more than it could.
fn run_mode(pane: &RunSession, plan: bool) -> String {
    if plan { "plan".into() } else { mighty_core::normalize::settings(pane.provider(), pane.settings.as_ref()).permission_mode }
}

/// Records a provider's quota exhaustion timestamp (if known) so subsequent candidate picks can avoid spawning doomed CLI runs.
pub(crate) fn note_provider_exhausted(provider: &str, resets_at_epoch: Option<i64>) {
    if let Some(epoch) = resets_at_epoch {
        state().exhausted_until.insert(provider.to_string(), epoch);
    }
}

/// Returns `true` when `provider` is currently observed in a usage-limit cooldown window.
pub(crate) fn is_provider_in_cooldown(provider: &str) -> bool {
    let now = now_epoch();
    state().exhausted_until.get(provider).is_some_and(|until| *until > now)
}

/// Picks a fallback agent for a loop turn (MC-227) using the shared MC-224 rules and the loop's per-turn `tried` set.
pub(crate) fn choose_loop_fallback(
    host: &Host,
    workspace: &Workspace,
    pane: &RunSession,
    target: &FallbackTarget,
    tried: &HashSet<String>,
) -> Option<FallbackChoice> {
    let (labs_enabled, labs_order) = {
        let view = host.view();
        (view.snapshot.usage_limit_handoff_on(), view.snapshot.usage_limit_agent_order())
    };
    let ctx = eligibility(labs_enabled, workspace, pane);
    if !ctx.is_eligible() {
        return None;
    }
    let current_provider = pane.provider();
    let current_mode = mighty_core::normalize::settings(current_provider, pane.settings.as_ref()).permission_mode;
    let now = now_epoch();
    let statuses = candidate_statuses(host);
    choose_fallback(&ctx, target, &labs_order, current_provider, &current_mode, tried, &statuses, now)
}

/// Builds current `CandidateStatus` list from cached `accounts::statuses`, observed cooldowns, and live `usage::of` windows.
pub(crate) fn candidate_statuses(host: &Host) -> Vec<CandidateStatus> {
    let accounts = crate::accounts::statuses(host);
    let usage = crate::usage::of(host);
    let observed = state().exhausted_until.clone();
    let now = now_epoch();

    USAGE_LIMIT_PROVIDERS
        .iter()
        .map(|&provider| {
            let acc = accounts.iter().find(|a| a.provider == provider);
            let installed = acc.is_some_and(|a| a.installed);
            let signed_in = acc.is_some_and(terminal_login::signed_in);
            let mut exhausted = observed.get(provider).copied().filter(|t| *t > now);
            if let Some(snap) = usage.status.snapshot(provider) {
                for w in &snap.windows {
                    if w.used_percent >= 99.5
                        && let Some(ts) = w.resets_at.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    {
                        let epoch = ts.timestamp();
                        if epoch > now {
                            exhausted = Some(exhausted.map_or(epoch, |prev| prev.max(epoch)));
                        }
                    }
                }
            }
            CandidateStatus { provider: provider.to_string(), installed, signed_in, exhausted_until_epoch: exhausted }
        })
        .collect()
}

/// Computes structural eligibility for `pane` inside `workspace`.
pub(crate) fn eligibility(labs_enabled: bool, workspace: &Workspace, pane: &RunSession) -> EligibilityContext {
    EligibilityContext {
        labs_enabled,
        is_ssh: workspace.is_ssh(),
        is_remote_mirror: pane.mirror.is_some() || workspace.remote.is_some(),
        is_delegation_child: pane.parent_session_id.is_some(),
        is_compare_member: pane.compare_member.is_some(),
    }
}

/// Collects git changed + uncommitted files in `folder` for the handoff summary.
pub(crate) async fn changed_files_for(
    host: &Arc<Host>,
    workspace: &Workspace,
    folder: &str,
    worktree: Option<&mighty_core::model::PaneWorktree>,
) -> Vec<String> {
    let Ok(place) = worktrees::place_for(host, workspace).await else {
        return Vec::new();
    };
    let machine = place.machine();
    let (changed, uncommitted) = match worktree {
        Some(wt) => {
            let (changed_res, uncommitted) = tokio::join!(wt_core::changed_files(machine, wt), wt_core::uncommitted_paths(machine, folder));
            (changed_res.unwrap_or_default().into_iter().map(|f| f.path).collect::<Vec<_>>(), uncommitted)
        }
        None => (Vec::new(), wt_core::uncommitted_paths(machine, folder).await),
    };
    let mut seen: HashSet<String> = HashSet::with_capacity(changed.len() + uncommitted.len());
    let mut files: Vec<String> = Vec::with_capacity(changed.len() + uncommitted.len());
    for path in changed.into_iter().chain(uncommitted) {
        if seen.insert(path.clone()) {
            files.push(path);
        }
    }
    files
}

/// Loads configured `worktree.env` secret values for a local workspace/folder so cross-vendor handoff summaries scrub custom secrets
/// in addition to generic regex patterns.
async fn workspace_env_secrets(workspace: &Workspace, folder: &str) -> Vec<String> {
    if workspace.is_ssh() || workspace.remote.is_some() {
        return Vec::new();
    }
    let folder = std::path::PathBuf::from(folder);
    let ws_path = std::path::PathBuf::from(workspace.path());
    tauri::async_runtime::spawn_blocking(move || {
        mighty_delegation::mighty_yaml::load_from_folder_with_local_fallback(&folder, &ws_path)
            .ok()
            .flatten()
            .map(|loaded| loaded.config.worktree.env.into_values().filter(|v| !v.trim().is_empty()).collect())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

/// An explicit local computer-use request must not consume a pending bot or loop retry.
pub(crate) fn has_inline_handoff(pane_id: &str) -> bool {
    state().pending_inline_handoff.contains_key(pane_id)
}

/// Takes any pending inline handoff prefix registered for `pane_id` (used by standalone bots & loops on in-place retry).
pub(crate) fn take_inline_handoff(pane_id: &str) -> Option<String> {
    state().pending_inline_handoff.remove(pane_id).map(|(_, handoff)| handoff)
}

/// Registers an inline handoff prefix for the next turn on `pane_id` (used by standalone bots & loops on in-place retry).
pub(crate) fn set_inline_handoff(pane_id: &str, handoff: String) {
    state().insert_pending_handoff(pane_id.to_string(), handoff);
}

/// MC-226: before starting a new run on a standalone bot pane that previously switched to a fallback agent, restores the bot to its
/// original agent once the original provider's limit has reset and is ready again.
pub(crate) fn maybe_restore_bot_provider(host: &Arc<Host>, pane_id: &str) {
    let (pane, origin) = {
        let view = host.view();
        let Some(pane) = view.snapshot.session(pane_id).cloned() else { return };
        if !view.snapshot.workspace(pane.workspace_id()).is_some_and(Workspace::is_bot_home) {
            return;
        }
        let Some(origin) = pane.bot.as_ref().and_then(|b| b.fallback_origin.clone()) else {
            return;
        };
        if pane.provider() == origin.provider {
            // Already back on primary; clear stale marker.
            drop(view);
            let id = pane_id.to_string();
            let _ = host.view().update(move |snap| {
                if let Some(sessions) = snap.sessions.as_mut() {
                    for s in sessions.iter_mut() {
                        if s.id() == id {
                            let mut held = RunSession::clone(s);
                            if let Some(b) = held.bot.as_mut() {
                                b.fallback_origin = None;
                            }
                            *s = Arc::new(held);
                            break;
                        }
                    }
                }
            });
            return;
        }
        (pane, origin)
    };

    let now = now_epoch();
    let statuses = candidate_statuses(host);
    let origin_ready = statuses.iter().find(|s| s.provider == origin.provider).is_some_and(|s| s.ready_at(now));
    if !should_restore_bot_origin(&origin, origin_ready, now) {
        return;
    }

    let orig_label = provider_label(&origin.provider);
    let note = host.locale.get_with("usageLimit.bot.restored", &[("agent", orig_label)]);
    let id = pane_id.to_string();
    let expected_provider = pane.provider().to_string();
    let mut restored_now = false;
    let _ = host.view().update(|snap| {
        if let Some(sessions) = snap.sessions.as_mut() {
            for s in sessions.iter_mut() {
                if s.id() != id {
                    continue;
                }
                if s.provider() != expected_provider {
                    break;
                }
                let Some(live_origin) = s.bot.as_ref().and_then(|b| b.fallback_origin.clone()) else {
                    break;
                };
                let live_mode = mighty_core::normalize::settings(s.provider(), s.settings.as_ref()).permission_mode;
                match restored_mode(&live_origin, s.provider(), &live_mode) {
                    Some(safe_perm) => {
                        let mut restored = crate::composer::switch_provider_preserving_permission(
                            host,
                            s,
                            &live_origin.provider,
                            &safe_perm,
                            live_origin.model.as_deref(),
                            Some(note.clone()),
                        );
                        if let Some(bot) = restored.bot.as_mut() {
                            bot.fallback_origin = None;
                        }
                        *s = Arc::new(restored);
                        restored_now = true;
                    }
                    None => {
                        // Refusing restore prevents capability escalation past the user's tighter permission; clear origin so it sticks.
                        let mut held = RunSession::clone(s);
                        if let Some(bot) = held.bot.as_mut() {
                            bot.fallback_origin = None;
                        }
                        *s = Arc::new(held);
                    }
                }
                break;
            }
        }
    });
    if restored_now {
        let snap = host.view().snapshot.clone();
        crate::models::refresh(host, &snap, pane_id, true);
    }
}

/// Clears any per-pane attempt/active tracking when a pane ends cleanly or is closed.
pub(crate) fn clear_pane(pane_id: &str) {
    state().clear_pane(pane_id);
}

/// Picks a fallback choice for `pane` using MC-224 shared rules.
#[allow(clippy::too_many_arguments)]
pub(crate) fn select_fallback_for(
    host: &Host,
    workspace: &Workspace,
    pane: &RunSession,
    target: &FallbackTarget,
    chain_id: &str,
    plan: bool,
) -> Option<FallbackChoice> {
    let (labs_enabled, labs_order) = {
        let view = host.view();
        (view.snapshot.usage_limit_handoff_on(), view.snapshot.usage_limit_agent_order())
    };
    let ctx = eligibility(labs_enabled, workspace, pane);
    if !ctx.is_eligible() {
        return None;
    }
    let current_provider = pane.provider();
    let current_mode = run_mode(pane, plan);
    let now = now_epoch();
    let tried = {
        let mut s = state();
        s.attempts.record(chain_id, current_provider, now);
        let mut tried = s.attempts.tried(chain_id);
        // A bot's own agent only comes back through its restore, with its own permission and model.
        tried.extend(pane.bot.as_ref().and_then(|b| b.fallback_origin.as_ref()).map(|o| o.provider.clone()));
        tried
    };
    let statuses = candidate_statuses(host);
    choose_fallback(&ctx, target, &labs_order, current_provider, &current_mode, &tried, &statuses, now)
}

/// Called from `runs.rs` right when a run reaches a terminal status.
/// Returns `true` when an in-place retry takes over the same run (suppressing premature failure notifications/automation reports).
pub(crate) fn on_run_finished(
    host: &Arc<Host>,
    session_id: &str,
    ended: &str,
    reason: Option<&str>,
    resets_at: Option<&str>,
    resets_at_epoch: Option<i64>,
) -> bool {
    if ended != "error" || reason != Some("usage_limit") {
        if matches!(ended, "completed" | "stopped" | "error") {
            clear_pane(session_id);
        }
        return false;
    }

    let extracted = {
        let view = host.view();
        let labs_on = view.snapshot.usage_limit_handoff_on();
        view.snapshot.session(session_id).and_then(|pane| {
            let ws = view.snapshot.workspace(pane.workspace_id())?;
            Some((labs_on, pane.clone(), ws.clone()))
        })
    };
    let Some((labs_on, pane, workspace)) = extracted else {
        clear_pane(session_id);
        return false;
    };

    note_provider_exhausted(pane.provider(), resets_at_epoch);

    // Loops manage usage-limit continuation / pause directly via `AppLoopHost::handle_usage_limit` (MC-227).
    if crate::loops::occupies(session_id) {
        state().active.remove(session_id);
        return false;
    }

    // Master Labs switch must be ON for any automatic continuation.
    if !labs_on {
        clear_pane(session_id);
        return false;
    }

    // MC-226: standalone bots switch agent in-place on the bot's own pane when configured.
    if workspace.is_bot_home() {
        let Some(bot) = pane.bot.as_ref() else {
            clear_pane(session_id);
            return false;
        };
        let target = FallbackTarget::parse(bot.usage_limit_fallback.as_deref());
        if !target.is_on() {
            clear_pane(session_id);
            return false;
        }
        let active = {
            let mut s = state();
            s.active.remove(session_id)
        };
        let Some(active) = active.filter(|a| !a.prompt.trim().is_empty()) else {
            return false;
        };
        // Respect bot sleep (for automated runs) before switching to another paid provider. MC-455: the budget only warns.
        if crate::automation::bot_unavailable_for(host, &bot.handle, !active.human).is_some() {
            state().attempts.clear(&active.chain_id);
            return false;
        }
        let Some(choice) = select_fallback_for(host, &workspace, &pane, &target, &active.chain_id, active.plan) else {
            state().attempts.clear(&active.chain_id);
            return false;
        };
        let host_bg = host.clone();
        let pane_id = session_id.to_string();
        let resets = resets_at.map(str::to_string);
        // What the interrupted run cost counts now: the switch clears the pane's usage, and the caller records nothing for it.
        let spent = crate::usage_report::on_run_finished(host, session_id);
        tauri::async_runtime::spawn(async move {
            continue_standalone_bot(&host_bg, &pane_id, active, spent, choice, resets, resets_at_epoch).await;
        });
        // Suppress premature failure reporting while the fallback agent takes over the same bot run.
        return true;
    }

    let active = {
        let mut s = state();
        s.active.remove(session_id)
    };
    let Some(active) = active else {
        return false;
    };

    // MC-225: only human-initiated direct requests on eligible workspace panes.
    if !active.human
        || active.prompt.trim().is_empty()
        || crate::automation::fire::open_record_of(host, session_id).is_some()
        || crate::bot::is_answering_a_bot(session_id, &active.prompt)
    {
        state().attempts.clear(&active.chain_id);
        return false;
    }

    let Some(choice) = select_fallback_for(host, &workspace, &pane, &FallbackTarget::Auto, &active.chain_id, active.plan) else {
        state().attempts.clear(&active.chain_id);
        // Surface an actionable explanation on eligible panes so the user knows why automatic continuation did not start.
        if eligibility(labs_on, &workspace, &pane).is_eligible() {
            let from_label = provider_label(pane.provider());
            let note = match resets_at.filter(|r| !r.is_empty()) {
                Some(reset) => host.locale.get_with("usageLimit.pane.noFallbackWithReset", &[("from", from_label), ("reset", reset)]),
                None => host.locale.get_with("usageLimit.pane.noFallback", &[("from", from_label)]),
            };
            crate::pane_worktree::append_system_note(host, session_id, note);
        }
        return false;
    };

    // Spawn continuation off the run pump so the event pump is never blocked (MC-127).
    let host_bg = host.clone();
    let orig_id = session_id.to_string();
    let resets = resets_at.map(str::to_string);
    tauri::async_runtime::spawn(async move {
        continue_agent_pane(&host_bg, &orig_id, active, choice, resets.as_deref()).await;
    });

    // Original pane keeps its own error status cleanly; do not suppress normal end bookkeeping for it.
    false
}

/// MC-225: creates a new agent pane in the same working folder (sharing worktree if any), sets reciprocal `continuedFrom` /
/// `continuedTo` links, attaches the redacted handoff summary, and sends the original prompt.
async fn continue_agent_pane(host: &Arc<Host>, orig_id: &str, active: ActiveRequest, choice: FallbackChoice, resets_at: Option<&str>) {
    let ActiveRequest { prompt: orig_prompt, chain_id: orig_chain, plan, files: attachments, .. } = active;
    let (orig_prompt, orig_chain) = (orig_prompt.as_str(), orig_chain.as_str());
    crate::bodies::ensure(host, &[orig_id]);
    let (orig_pane, workspace) = {
        let view = host.view();
        if !view.snapshot.usage_limit_handoff_on() {
            return;
        }
        let Some(pane) = view.snapshot.session(orig_id).cloned() else { return };
        let Some(ws) = view.snapshot.workspace(pane.workspace_id()).cloned() else { return };
        (pane, ws)
    };

    let orig_provider = orig_pane.provider().to_string();
    let orig_title = orig_pane.title().to_string();
    let folder = orig_pane
        .pane_worktree
        .as_ref()
        .map(|w| w.run_folder().to_string())
        .or_else(|| orig_pane.working_folder.clone())
        .unwrap_or_else(|| workspace.path().to_string());

    let (files, env_secrets) = tokio::join!(
        changed_files_for(host, &workspace, &folder, orig_pane.pane_worktree.as_ref()),
        workspace_env_secrets(&workspace, &folder),
    );
    let redactor = |text: &str| crate::verify::redact_with(text, &env_secrets);
    let handoff = conversation::usage_limit_handoff_summary(&orig_title, &orig_pane, &orig_provider, Some(orig_prompt), &files, &redactor);

    // Re-validate live state after async git/config work (closes TOCTOU if Labs was turned off or permissions narrowed).
    let (live_pane, live_mode) = {
        let view = host.view();
        if !view.snapshot.usage_limit_handoff_on() {
            return;
        }
        let Some(pane) = view.snapshot.session(orig_id).cloned() else { return };
        let Some(ws) = view.snapshot.workspace(pane.workspace_id()) else { return };
        if !eligibility(true, ws, &pane).is_eligible() || pane.provider() != orig_provider {
            return;
        }
        // Its worktree is being merged or thrown away now: nothing starts in it.
        if worktrees::worktree_busy(orig_id) {
            return;
        }
        let cur_mode = run_mode(&pane, plan);
        let Some(safe_mode) = mighty_delegation::providers::widest_child_mode(&choice.provider, pane.provider(), &cur_mode) else {
            return;
        };
        (pane, safe_mode.to_string())
    };

    let locale = host.locale;
    let from_label = provider_label(&orig_provider);
    let to_label = provider_label(&choice.provider);
    let new_title = continuation_pane_title(&orig_title, &orig_provider, &choice.provider);
    let new_id = wire::new_id();
    let continued_from_link = ContinuationLink {
        pane_id: orig_id.to_string(),
        title: Some(orig_title.clone()),
        provider: Some(orig_provider.clone()),
        handoff: Some(handoff),
    };
    let here_note = locale.get_with("usageLimit.pane.continuedHere", &[("from", from_label), ("title", &orig_title)]);

    let shaped_id = new_id.clone();
    let shaped_title = new_title.clone();
    let shaped_folder = folder.clone();
    let shaped_mode = live_mode;
    let shaped_provider = choice.provider.clone();
    let added = frame::add_pane_to(host, Some(workspace.id()), "claude", &choice.provider, None, move |pane| {
        let mut settings = RunSettings { permission_mode: shaped_mode, ..RunSettings::default() };
        if let Some(prev) = live_pane.settings.as_ref() {
            settings.max_turns = prev.max_turns;
            settings.max_budget_usd = prev.max_budget_usd;
        }
        let mut next = RunSession {
            id: Some(shaped_id),
            title: Some(shaped_title),
            title_mode: Some(mighty_core::rename::FIXED.to_string()),
            model: Some("default".into()),
            settings: Some(settings),
            agent_view_mode: live_pane.agent_view_mode.clone(),
            resume_id: None,
            working_folder: Some(shaped_folder),
            linked_task: live_pane.linked_task.clone(),
            continued_from: Some(continued_from_link),
            ..pane
        };
        next.logs.get_or_insert_with(Vec::new).push(worktrees::system_log(here_note, Some(shaped_provider)));
        next
    });

    if let Err(error) = added {
        host.log.line(&format!("usage-limit continuation pane creation failed: {error}"));
        let note = locale.get_with("usageLimit.pane.createFailed", &[("to", to_label), ("reason", &error)]);
        crate::pane_worktree::append_system_note(host, orig_id, note);
        return;
    }

    // Wire reciprocal `continuedTo` link and system note onto the original pane (leaving original pane intact).
    let to_note = match resets_at.filter(|r| !r.is_empty()) {
        Some(reset) => locale.get_with(
            "usageLimit.pane.continuedToWithReset",
            &[("from", from_label), ("to", to_label), ("title", &new_title), ("reset", reset)],
        ),
        None => locale.get_with("usageLimit.pane.continuedTo", &[("from", from_label), ("to", to_label), ("title", &new_title)]),
    };
    let outbound = ContinuationLink {
        pane_id: new_id.clone(),
        title: Some(new_title.clone()),
        provider: Some(choice.provider.clone()),
        handoff: None,
    };
    let orig_id_owned = orig_id.to_string();
    let _ = host.view().update(move |snap| {
        if let Some(sessions) = snap.sessions.as_mut() {
            for session in sessions.iter_mut() {
                if session.id() == orig_id_owned {
                    let mut held = RunSession::clone(session);
                    held.continued_to.get_or_insert_with(Vec::new).push(outbound.clone());
                    held.logs.get_or_insert_with(Vec::new).push(worktrees::system_log(to_note.clone(), held.provider.clone()));
                    *session = Arc::new(held);
                    break;
                }
            }
        }
    });

    // Inherit tried-provider chain into the new pane so another limit on the same request never bounces back.
    {
        let mut s = state();
        let now = now_epoch();
        s.attempts.inherit(orig_chain, &new_id, &choice.provider, now);
        s.insert_active(new_id.clone(), orig_prompt.to_string(), true, new_id.clone());
    }

    host.schedule();
    let source = asked_from(host, orig_id);
    if let Err(error) = crate::composer::start_run(host, &new_id, orig_prompt, attachments, None, false, None, source).await {
        host.log.line(&format!("usage-limit continuation start failed: {error}"));
        clear_pane(&new_id);
        let new_id_owned = new_id.clone();
        let err_provider = choice.provider.clone();
        let _ = host.view().update(move |snap| {
            if let Some(sessions) = snap.sessions.as_mut() {
                for session in sessions.iter_mut() {
                    if session.id() == new_id_owned {
                        let mut held = RunSession::clone(session);
                        held.logs.get_or_insert_with(Vec::new).push(mighty_core::model::LogEntry::new(
                            wire::new_id(),
                            "error",
                            error.clone(),
                            mighty_core::time::now_o(),
                            Some(err_provider.clone()),
                        ));
                        *session = Arc::new(held);
                        break;
                    }
                }
            }
        });
        host.schedule();
    }
}

/// MC-226: switches a standalone bot pane's agent in-place (preserving handle, instructions, schedules, triggers, budget, and matching
/// permission via `widest_child_mode`), remembers its original agent for auto-restore after reset, and retries the interrupted request.
async fn continue_standalone_bot(
    host: &Arc<Host>,
    pane_id: &str,
    active: ActiveRequest,
    spent: Option<f64>,
    choice: FallbackChoice,
    resets_at: Option<String>,
    resets_at_epoch: Option<i64>,
) {
    let ActiveRequest { prompt, human, chain_id, plan, files: attachments, .. } = active;
    let (prompt, chain_id) = (prompt.as_str(), chain_id.as_str());
    let report_aborted = || {
        crate::notices::on_run_ended(host, pane_id, "error");
        crate::control::run_finished(host, pane_id, "error", spent);
    };

    crate::bodies::ensure(host, &[pane_id]);
    let (pane, workspace) = {
        let view = host.view();
        if !view.snapshot.usage_limit_handoff_on() {
            drop(view);
            report_aborted();
            return;
        }
        let Some(pane) = view.snapshot.session(pane_id).cloned() else {
            drop(view);
            report_aborted();
            return;
        };
        let Some(ws) = view.snapshot.workspace(pane.workspace_id()).cloned() else {
            drop(view);
            report_aborted();
            return;
        };
        if !ws.is_bot_home() {
            drop(view);
            report_aborted();
            return;
        }
        (pane, ws)
    };

    let orig_provider = pane.provider().to_string();
    let folder = pane.working_folder.clone().unwrap_or_else(|| workspace.path().to_string());
    let (files, env_secrets) = tokio::join!(
        changed_files_for(host, &workspace, &folder, pane.pane_worktree.as_ref()),
        workspace_env_secrets(&workspace, &folder),
    );
    let redactor = |text: &str| crate::verify::redact_with(text, &env_secrets);
    let handoff = conversation::usage_limit_handoff_summary(pane.title(), &pane, &orig_provider, Some(prompt), &files, &redactor);

    // Check the bot's sleep before acquiring the snapshot update lock (`bot_unavailable_for` reads `host.view()`).
    let bot_handle_now = {
        let view = host.view();
        view.snapshot.session(pane_id).and_then(|s| s.bot.as_ref()).map(|b| b.handle.clone())
    };
    let sleep_blocked =
        bot_handle_now.as_deref().is_some_and(|handle| crate::automation::bot_unavailable_for(host, handle, !human).is_some());

    let now = now_epoch();
    let from_label = provider_label(&orig_provider);
    let to_label = provider_label(&choice.provider);
    let note = match resets_at.as_deref().filter(|r| !r.is_empty()) {
        Some(reset) => {
            host.locale.get_with("usageLimit.bot.switchedWithReset", &[("from", from_label), ("to", to_label), ("reset", reset)])
        }
        None => host.locale.get_with("usageLimit.bot.switched", &[("from", from_label), ("to", to_label)]),
    };

    // Re-validate and mutate the LIVE RunSession atomically so concurrent user changes (permission downgrade, sleep, provider switch,
    // Labs/fallback toggle off) are never overwritten by the pre-await `pane` clone.
    let id_owned = pane_id.to_string();
    let mut applied_choice: Option<FallbackChoice> = None;
    let _ = host.view().update(|snap| {
        let labs_on = snap.usage_limit_handoff_on();
        let ws = snap.session(&id_owned).and_then(|s| snap.workspace(s.workspace_id())).cloned();
        let Some(live_ws) = ws.filter(Workspace::is_bot_home) else { return };
        if let Some(sessions) = snap.sessions.as_mut() {
            for s in sessions.iter_mut() {
                if s.id() != id_owned {
                    continue;
                }
                let Some(live_bot) = s.bot.as_ref() else { break };
                let live_target = FallbackTarget::parse(live_bot.usage_limit_fallback.as_deref());
                let own_mode = run_mode(s, false);
                let live_mode = run_mode(s, plan);
                let validated = revalidate_in_place_fallback(&RevalidateFallbackInput {
                    eligibility: eligibility(labs_on, &live_ws, s),
                    target: &live_target,
                    expected_provider: &orig_provider,
                    live_provider: s.provider(),
                    live_permission_mode: &live_mode,
                    planned_provider: &choice.provider,
                    is_running: s.status() == "running",
                    bot_asleep: !human && live_bot.is_asleep(),
                    bot_budget_exceeded: sleep_blocked,
                });
                let Some(validated) = validated else { break };
                // Preserve the earliest primary origin across multi-hop fallbacks (A -> B -> C still returns to A), in no more than the
                // person left it on the agent it leaves now.
                let kept = live_bot.fallback_origin.clone().and_then(|origin| {
                    restored_mode(&origin, s.provider(), &own_mode)
                        .map(|mode| BotFallbackOrigin { permission_mode: Some(mode), ..origin.clone() })
                });
                let mut origin = kept.unwrap_or_else(|| BotFallbackOrigin {
                    provider: s.provider().to_string(),
                    model: s.model.clone(),
                    permission_mode: Some(own_mode),
                    given_mode: None,
                    resets_at: resets_at.clone(),
                    resets_at_epoch,
                    switched_at_epoch: Some(now),
                });
                origin.given_mode = Some(validated.permission_mode.clone());
                let mut switched = crate::composer::switch_provider_preserving_permission(
                    host,
                    s,
                    &validated.provider,
                    &validated.permission_mode,
                    None,
                    Some(note.clone()),
                );
                if let Some(bot) = switched.bot.as_mut() {
                    bot.fallback_origin = Some(origin);
                }
                *s = Arc::new(switched);
                applied_choice = Some(validated);
                break;
            }
        }
    });
    let Some(applied) = applied_choice else {
        report_aborted();
        return;
    };
    let snap = host.view().snapshot.clone();
    crate::models::refresh(host, &snap, pane_id, true);

    {
        let mut s = state();
        s.attempts.record(chain_id, &applied.provider, now);
        s.insert_active(pane_id.to_string(), prompt.to_string(), human, chain_id.to_string());
        s.insert_pending_handoff(pane_id.to_string(), handoff);
    }

    host.schedule();
    let source = asked_from(host, pane_id);
    if let Err(error) = crate::composer::start_run(host, pane_id, prompt, attachments, None, false, None, source).await {
        host.log.line(&format!("usage-limit bot fallback retry failed: {error}"));
        let _ = take_inline_handoff(pane_id);
        report_aborted();
    }
}

#[cfg(test)]
mod perf_tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn computer_form_is_never_held_for_automatic_provider_fallback() {
        use mighty_run::computer_use::{ComputerTarget, LocalChat};
        let mut rt = RuntimeState::default();
        let mut start = StartRunRequest::new("p", "w", "claude", "Summarize");
        let pane = mighty_core::model::RunSession {
            workspace_id: Some("w".into()),
            settings: Some(mighty_core::model::RunSettings { permission_mode: "acceptEdits".into(), ..Default::default() }),
            ..Default::default()
        };
        let ws = mighty_core::model::Workspace { id: Some("w".into()), ..Default::default() };
        start.local_computer_actions = LocalChat::capture(&pane, &ws, None);
        rt.record_request_starting(&start, true);
        assert!(rt.active.contains_key("p"));
        start.local_computer_actions.as_mut().unwrap().target = Some(ComputerTarget::KakaoTalk("Selected".into()));
        rt.record_request_starting(&start, true);
        assert!(!rt.active.contains_key("p"));
    }

    #[test]
    fn on_request_starting_skips_shell_and_unsupported_providers() {
        let mut rt = RuntimeState::default();
        let big_payload = "x".repeat(64 * 1024);

        let mut shell_req = StartRunRequest::new("shell-pane", "ws-1", "shell", &big_payload);
        shell_req.provider = "claude".to_string();
        rt.record_request_starting(&shell_req, false);
        assert!(rt.active.is_empty(), "shell runs must never be cloned into usage-limit state");

        for unsupported in ["pi", "opencode", "hermes", "custom"] {
            let mut req = StartRunRequest::new("pane-other", "ws-1", "claude", &big_payload);
            req.provider = unsupported.to_string();
            rt.record_request_starting(&req, false);
        }
        assert!(rt.active.is_empty(), "unsupported providers must never be cloned into usage-limit state");

        let mut claude_req = StartRunRequest::new("pane-claude", "ws-1", "claude", "fix the bug");
        claude_req.provider = "claude".to_string();
        rt.record_request_starting(&claude_req, false);
        assert_eq!(rt.active.len(), 1);
        assert_eq!(rt.active.get("pane-claude").map(|r| r.prompt.as_str()), Some("fix the bug"));
    }

    #[test]
    fn runtime_state_caps_active_and_pending_handoffs_and_evicts_oldest() {
        let mut rt = RuntimeState::default();
        for i in 0..(MAX_ACTIVE_REQUESTS + 50) {
            let id = format!("pane-{i}");
            rt.attempts.record(&id, "claude", 1_000);
            rt.insert_active(id.clone(), format!("prompt-{i}"), true, id);
        }
        assert_eq!(rt.active.len(), MAX_ACTIVE_REQUESTS);
        assert!(!rt.active.contains_key("pane-0"), "oldest active entry should be evicted");
        assert!(rt.active.contains_key(&format!("pane-{}", MAX_ACTIVE_REQUESTS + 49)), "newest active entry must remain");
        assert!(rt.attempts.tried("pane-0").is_empty(), "evicted active entry's attempt chain should be cleared");

        for i in 0..(MAX_PENDING_HANDOFFS + 25) {
            rt.insert_pending_handoff(format!("bot-{i}"), format!("handoff-{i}"));
        }
        assert_eq!(rt.pending_inline_handoff.len(), MAX_PENDING_HANDOFFS);
        assert!(!rt.pending_inline_handoff.contains_key("bot-0"), "oldest pending handoff should be evicted");
        assert!(rt.pending_inline_handoff.contains_key(&format!("bot-{}", MAX_PENDING_HANDOFFS + 24)));

        // Clearing a pane (as on normal error/completion) releases active prompt, attempts, and pending handoff.
        let newest = format!("pane-{}", MAX_ACTIVE_REQUESTS + 49);
        rt.insert_pending_handoff(newest.clone(), "pending".to_string());
        rt.clear_pane(&newest);
        assert!(!rt.active.contains_key(&newest));
        assert!(!rt.pending_inline_handoff.contains_key(&newest));
        assert!(rt.attempts.tried(&newest).is_empty());
    }

    #[test]
    fn worktree_cleanup_resolves_shared_continuation_ids_outside_lock() {
        let base = std::env::temp_dir().join(format!("mighty-wt-cleanup-perf-{}", wire::new_id()));
        let root = base.join("worktrees");
        let shared = root.join("Pane-Abc12345").join("packages").join("web");
        std::fs::create_dir_all(&shared).expect("create temp dirs");

        let mut folders = HashSet::new();
        folders.insert(shared.to_string_lossy().into_owned());
        folders.insert(base.to_string_lossy().into_owned());

        let (resolved_root, ids) = crate::worktree_cleanup::shared_worktree_ids_under_root(&root.to_string_lossy(), folders);
        assert!(resolved_root.ends_with("worktrees"));
        assert_eq!(ids, vec!["pane-abc12345".to_string()]);

        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod ux_tests {
    use super::*;

    #[test]
    fn continuation_pane_title_replaces_prior_provider_suffix_instead_of_stacking() {
        assert_eq!(continuation_pane_title("Fix auth", "claude", "codex"), "Fix auth (Codex)");
        assert_eq!(continuation_pane_title("Fix auth (Codex)", "codex", "gemini"), "Fix auth (Antigravity)");
        assert_eq!(continuation_pane_title("Fix auth (Claude) (Codex)", "codex", "gemini"), "Fix auth (Antigravity)");
        assert_eq!(continuation_pane_title("  \n  ", "claude", "codex"), "Codex");
        assert_eq!(continuation_pane_title("Claude", "claude", "codex"), "Claude (Codex)");
        assert_eq!(continuation_pane_title("Fix\nauth\tflow", "claude", "codex"), "Fix auth flow (Codex)");
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    fn request() -> StartRunRequest {
        let mut request = StartRunRequest::new("p", "w", "claude", "fix what this screenshot shows");
        request.provider = "claude".into();
        request.permission_mode_override = Some("plan".into());
        request.attachments = Some(vec![RunAttachment {
            id: "a1".into(),
            name: "screenshot.png".into(),
            media_type: "image/png".into(),
            data_base64: "AAAA".into(),
        }]);
        request
    }

    /// A plan-first launch is continued in plan mode or not at all, whatever the pane's own setting allows, and with the request's files.
    #[test]
    fn the_run_is_kept_as_it_was_launched() {
        let mut rt = RuntimeState::default();
        // The origin is noted when the request is sent, before the launch decides its mode.
        rt.insert_active("p".into(), "fix what this screenshot shows".into(), true, "p".into());
        rt.record_request_starting(&request(), true);
        let active = rt.active.get("p").expect("kept");
        assert!(active.human && active.plan);
        assert_eq!(active.files.len(), 1);
        let pane = RunSession {
            provider: Some("claude".into()),
            settings: Some(RunSettings { permission_mode: "acceptEdits".into(), ..RunSettings::default() }),
            ..RunSession::default()
        };
        assert_eq!(run_mode(&pane, active.plan), "plan");
        assert_eq!(run_mode(&pane, false), "acceptEdits");
        // With the switch off the files are not held.
        rt.record_request_starting(&request(), false);
        assert!(rt.active["p"].files.is_empty());
    }
}
