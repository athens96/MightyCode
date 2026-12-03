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
use mighty_core::model::{BotFallbackOrigin, ContinuationLink, RunSession, RunSettings, USAGE_LIMIT_PROVIDERS, Workspace};
use mighty_core::model_label::provider_label;
use mighty_core::wire;
use mighty_delegation::pane_worktree as wt_core;
use mighty_delegation::usage_limit::{
    AttemptBook, CandidateStatus, EligibilityContext, FallbackChoice, FallbackTarget, choose_fallback, should_restore_bot_origin,
};
use mighty_run::fork as conversation;
use mighty_run::model::StartRunRequest;

use crate::frame;
use crate::host::Host;
use crate::pane_worktree as worktrees;

#[derive(Debug, Clone)]
struct ActiveRequest {
    prompt: String,
    human: bool,
    chain_id: String,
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
    pending_inline_handoff: HashMap<String, String>,
}

static STATE: OnceLock<Mutex<RuntimeState>> = OnceLock::new();

fn state() -> std::sync::MutexGuard<'static, RuntimeState> {
    STATE.get_or_init(|| Mutex::new(RuntimeState::default())).lock().unwrap_or_else(|p| p.into_inner())
}

fn now_epoch() -> i64 {
    chrono::Utc::now().timestamp()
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
    s.active.insert(pane_id.to_string(), ActiveRequest { prompt: prompt.to_string(), human, chain_id });
}

/// Called from `runs.rs` on `ServiceEvent::RequestStarting(request)`: captures prompt if no explicit origin was noted yet.
pub(crate) fn on_request_starting(request: &StartRunRequest) {
    let mut s = state();
    s.active.entry(request.session_id.clone()).or_insert_with(|| ActiveRequest {
        prompt: request.input.clone(),
        human: false,
        chain_id: request.session_id.clone(),
    });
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
pub(crate) async fn changed_files_for(host: &Arc<Host>, workspace: &Workspace, folder: &str, worktree: Option<&mighty_core::model::PaneWorktree>) -> Vec<String> {
    let Ok(place) = worktrees::place_for(host, workspace).await else {
        return Vec::new();
    };
    let mut files: Vec<String> = match worktree {
        Some(wt) => wt_core::changed_files(place.machine(), wt).await.unwrap_or_default().into_iter().map(|f| f.path).collect(),
        None => Vec::new(),
    };
    for path in wt_core::uncommitted_paths(place.machine(), folder).await {
        if !files.contains(&path) {
            files.push(path);
        }
    }
    files
}

/// Takes any pending inline handoff prefix registered for `pane_id` (used by standalone bots & loops on in-place retry).
pub(crate) fn take_inline_handoff(pane_id: &str) -> Option<String> {
    state().pending_inline_handoff.remove(pane_id)
}

/// Registers an inline handoff prefix for the next turn on `pane_id` (used by standalone bots & loops on in-place retry).
pub(crate) fn set_inline_handoff(pane_id: &str, handoff: String) {
    state().pending_inline_handoff.insert(pane_id.to_string(), handoff);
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

    let orig_perm = origin
        .permission_mode
        .as_deref()
        .filter(|m| mighty_core::normalize::permission_modes(&origin.provider).contains(m))
        .unwrap_or("manual");
    let orig_label = provider_label(&origin.provider);
    let note = host.locale.get_with("usageLimit.bot.restored", &[("agent", orig_label)]);
    let mut restored = crate::composer::switch_provider_preserving_permission(
        host,
        &pane,
        &origin.provider,
        orig_perm,
        origin.model.as_deref(),
        Some(note),
    );
    if let Some(bot) = restored.bot.as_mut() {
        bot.fallback_origin = None;
    }
    let id = pane_id.to_string();
    let _ = host.view().update(move |snap| {
        if let Some(sessions) = snap.sessions.as_mut() {
            for s in sessions.iter_mut() {
                if s.id() == id {
                    *s = Arc::new(restored.clone());
                    break;
                }
            }
        }
    });
    let snap = host.view().snapshot.clone();
    crate::models::refresh(host, &snap, pane_id, true);
}

/// Clears any per-pane attempt/active tracking when a pane ends cleanly or is closed.
pub(crate) fn clear_pane(pane_id: &str) {
    let mut s = state();
    if let Some(req) = s.active.remove(pane_id) {
        s.attempts.clear(&req.chain_id);
    }
    s.pending_inline_handoff.remove(pane_id);
}

/// Picks a fallback choice for `pane` using MC-224 shared rules.
#[allow(clippy::too_many_arguments)]
pub(crate) fn select_fallback_for(
    host: &Host,
    workspace: &Workspace,
    pane: &RunSession,
    target: &FallbackTarget,
    chain_id: &str,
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
    let tried = {
        let mut s = state();
        s.attempts.record(chain_id, current_provider, now);
        s.attempts.tried(chain_id)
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
        if matches!(ended, "completed" | "stopped") {
            clear_pane(session_id);
        }
        return false;
    }

    let snapshot = host.view().snapshot.clone();
    let Some(pane) = snapshot.session(session_id).cloned() else {
        clear_pane(session_id);
        return false;
    };
    let Some(workspace) = snapshot.workspace(pane.workspace_id()).cloned() else {
        clear_pane(session_id);
        return false;
    };

    note_provider_exhausted(pane.provider(), resets_at_epoch);

    // Loops manage usage-limit continuation / pause directly via `AppLoopHost::handle_usage_limit` (MC-227).
    if crate::loops::occupies(session_id) {
        return false;
    }

    // Master Labs switch must be ON for any automatic continuation.
    if !snapshot.usage_limit_handoff_on() {
        return false;
    }

    // MC-226: standalone bots switch agent in-place on the bot's own pane when configured.
    if workspace.is_bot_home() {
        let target = FallbackTarget::parse(pane.bot.as_ref().and_then(|b| b.usage_limit_fallback.as_deref()));
        if !target.is_on() {
            return false;
        }
        let active = {
            let mut s = state();
            s.active.remove(session_id)
        };
        let Some(active) = active.filter(|a| !a.prompt.trim().is_empty()) else {
            return false;
        };
        let Some(choice) = select_fallback_for(host, &workspace, &pane, &target, &active.chain_id) else {
            return false;
        };
        let host_bg = host.clone();
        let pane_id = session_id.to_string();
        let prompt = active.prompt;
        let chain_id = active.chain_id;
        let resets = resets_at.map(str::to_string);
        let human = active.human;
        tauri::async_runtime::spawn(async move {
            continue_standalone_bot(&host_bg, &pane_id, &prompt, &chain_id, human, choice, resets, resets_at_epoch).await;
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
        return false;
    }

    let Some(choice) = select_fallback_for(host, &workspace, &pane, &FallbackTarget::Auto, &active.chain_id) else {
        return false;
    };

    // Spawn continuation off the run pump so the event pump is never blocked (MC-127).
    let host_bg = host.clone();
    let orig_id = session_id.to_string();
    let orig_prompt = active.prompt;
    let orig_chain = active.chain_id;
    let resets = resets_at.map(str::to_string);
    tauri::async_runtime::spawn(async move {
        continue_agent_pane(&host_bg, &orig_id, &orig_prompt, &orig_chain, choice, resets.as_deref()).await;
    });

    // Original pane keeps its own error status cleanly; do not suppress normal end bookkeeping for it.
    false
}

/// MC-225: creates a new agent pane in the same working folder (sharing worktree if any), sets reciprocal `continuedFrom` /
/// `continuedTo` links, attaches the redacted handoff summary, and sends the original prompt.
async fn continue_agent_pane(
    host: &Arc<Host>,
    orig_id: &str,
    orig_prompt: &str,
    orig_chain: &str,
    choice: FallbackChoice,
    resets_at: Option<&str>,
) {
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

    let files = changed_files_for(host, &workspace, &folder, orig_pane.pane_worktree.as_ref()).await;
    let handoff = conversation::usage_limit_handoff_summary(
        &orig_title,
        &orig_pane,
        &orig_provider,
        Some(orig_prompt),
        &files,
        &crate::git_workbench::redact_secret_text,
    );

    let locale = host.locale;
    let from_label = provider_label(&orig_provider);
    let to_label = provider_label(&choice.provider);
    let new_title = format!("{orig_title} ({to_label})");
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
    let shaped_mode = choice.permission_mode.clone();
    let shaped_provider = choice.provider.clone();
    let added = frame::add_pane_to(host, Some(workspace.id()), "claude", &choice.provider, None, move |pane| {
        let mut settings = RunSettings { permission_mode: shaped_mode, ..RunSettings::default() };
        if let Some(prev) = orig_pane.settings.as_ref() {
            settings.max_turns = prev.max_turns;
            settings.max_budget_usd = prev.max_budget_usd;
        }
        let mut next = RunSession {
            id: Some(shaped_id),
            title: Some(shaped_title),
            title_mode: Some(mighty_core::rename::FIXED.to_string()),
            model: Some("default".into()),
            settings: Some(settings),
            agent_view_mode: orig_pane.agent_view_mode.clone(),
            resume_id: None,
            working_folder: Some(shaped_folder),
            linked_task: orig_pane.linked_task.clone(),
            continued_from: Some(continued_from_link),
            ..pane
        };
        next.logs.get_or_insert_with(Vec::new).push(worktrees::system_log(here_note, Some(shaped_provider)));
        next
    });

    if let Err(error) = added {
        host.log.line(&format!("usage-limit continuation pane creation failed: {error}"));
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
        s.active.insert(
            new_id.clone(),
            ActiveRequest { prompt: orig_prompt.to_string(), human: true, chain_id: new_id.clone() },
        );
    }

    host.schedule();
    if let Err(error) = crate::composer::start_run(host, &new_id, orig_prompt, vec![], None, false, None).await {
        host.log.line(&format!("usage-limit continuation start failed: {error}"));
    }
}

/// MC-226: switches a standalone bot pane's agent in-place (preserving handle, instructions, schedules, triggers, budget, and matching
/// permission via `widest_child_mode`), remembers its original agent for auto-restore after reset, and retries the interrupted request.
#[allow(clippy::too_many_arguments)]
async fn continue_standalone_bot(
    host: &Arc<Host>,
    pane_id: &str,
    prompt: &str,
    chain_id: &str,
    human: bool,
    choice: FallbackChoice,
    resets_at: Option<String>,
    resets_at_epoch: Option<i64>,
) {
    crate::bodies::ensure(host, &[pane_id]);
    let (pane, workspace) = {
        let view = host.view();
        if !view.snapshot.usage_limit_handoff_on() {
            return;
        }
        let Some(pane) = view.snapshot.session(pane_id).cloned() else { return };
        let Some(ws) = view.snapshot.workspace(pane.workspace_id()).cloned() else { return };
        if !ws.is_bot_home() {
            return;
        }
        (pane, ws)
    };

    let orig_provider = pane.provider().to_string();
    let orig_model = pane.model.clone();
    let orig_mode = mighty_core::normalize::settings(&orig_provider, pane.settings.as_ref()).permission_mode;
    let folder = pane.working_folder.clone().unwrap_or_else(|| workspace.path().to_string());
    let files = changed_files_for(host, &workspace, &folder, pane.pane_worktree.as_ref()).await;
    let handoff = conversation::usage_limit_handoff_summary(
        pane.title(),
        &pane,
        &orig_provider,
        Some(prompt),
        &files,
        &crate::git_workbench::redact_secret_text,
    );

    let now = now_epoch();
    // Preserve the earliest primary origin across multi-hop fallbacks (A -> B -> C still returns to A).
    let origin = pane.bot.as_ref().and_then(|b| b.fallback_origin.clone()).unwrap_or_else(|| BotFallbackOrigin {
        provider: orig_provider.clone(),
        model: orig_model.clone(),
        permission_mode: Some(orig_mode.clone()),
        resets_at: resets_at.clone(),
        resets_at_epoch,
        switched_at_epoch: Some(now),
    });

    let from_label = provider_label(&orig_provider);
    let to_label = provider_label(&choice.provider);
    let note = match resets_at.as_deref().filter(|r| !r.is_empty()) {
        Some(reset) => host
            .locale
            .get_with("usageLimit.bot.switchedWithReset", &[("from", from_label), ("to", to_label), ("reset", reset)]),
        None => host.locale.get_with("usageLimit.bot.switched", &[("from", from_label), ("to", to_label)]),
    };

    let mut switched = crate::composer::switch_provider_preserving_permission(
        host,
        &pane,
        &choice.provider,
        &choice.permission_mode,
        None,
        Some(note),
    );
    if let Some(bot) = switched.bot.as_mut() {
        bot.fallback_origin = Some(origin);
    }

    let id_owned = pane_id.to_string();
    let _ = host.view().update(move |snap| {
        if let Some(sessions) = snap.sessions.as_mut() {
            for s in sessions.iter_mut() {
                if s.id() == id_owned {
                    *s = Arc::new(switched.clone());
                    break;
                }
            }
        }
    });
    let snap = host.view().snapshot.clone();
    crate::models::refresh(host, &snap, pane_id, true);

    {
        let mut s = state();
        s.attempts.record(chain_id, &choice.provider, now);
        s.active.insert(
            pane_id.to_string(),
            ActiveRequest { prompt: prompt.to_string(), human, chain_id: chain_id.to_string() },
        );
        s.pending_inline_handoff.insert(pane_id.to_string(), handoff);
    }

    host.schedule();
    if let Err(error) = crate::composer::start_run(host, pane_id, prompt, vec![], None, false, None).await {
        host.log.line(&format!("usage-limit bot fallback retry failed: {error}"));
        let _ = take_inline_handoff(pane_id);
        crate::notices::on_run_ended(host, pane_id, "error");
        let cost = crate::usage_report::on_run_finished(host, pane_id);
        crate::control::run_finished(host, pane_id, "error", cost);
    }
}
