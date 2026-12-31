//! The never-shown pane view of each pane the page writes in (C# `PaneView`, made by `WebPane`, MainWindow.WebShell.Composer.cs:24):
//! its editor's draft and attachments, its flags, its queue, its plan card's draft and its Mighty view's own state. From it and the
//! state, the composer's model (`composer_state`, C# `WebComposerState`) and the cards (`cards`, C# `WebCards`) are worked out by
//! mighty-composer's rules; [`flush`] pushes each when its JSON changed (`composer` and `cards`, 30 ms, C# `FlushWebComposers`,
//! `FlushWebCards`), the cards again each second while an open background strip has a task running.
//!
//! W6's parts give the update holds (updates.rs), the missing CLI's install (setup.rs), the sign-in card (accounts.rs) and the status
//! line (status_line.rs) through their seams; what later stages give stays at its resting value (no web-open prompts, no style): README
//! "Pending inputs". The Antigravity card is antigravity.rs's.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mighty_composer::cards::{self, Card, CardInputs, PlanDraft};
use mighty_composer::composer::{self, ComposerInputs, ComposerState, PaneViewState, WindowRules};
use mighty_composer::queue::QueuedInputBuffer;
use mighty_core::model::{AppSnapshot, RunSession};
use mighty_core::time::DateTimeOffset;
use mighty_graph::view::MightyPane;
use mighty_run::permissions::ToolPermissionRequest;

use crate::host::{Host, View};

/// C# `input.MaxLength`: the editor holds at most 100,000 characters.
pub const DRAFT_LIMIT: usize = 100_000;

/// One pane's never-shown view.
#[derive(Default)]
pub struct PaneUi {
    /// The editor's draft, attachments, flags and (mirrored from `queue` before each read) the queue.
    pub view: PaneViewState,
    pub queue: QueuedInputBuffer,
    /// `composerSubmissionVersion`: a send or stop since a start began makes that start's answer moot.
    pub submission: u64,
    /// `queueKeptOnStop`: stopped while only background work ran, so the queue survives and runs next.
    pub queue_kept_on_stop: bool,
    /// The plan card's draft (`planDraft`): its answer being sent, or why it failed.
    pub plan_draft: Option<PlanDraft>,
    /// The menu a pill opened last (`webMenu`), so a choice runs the row the page showed.
    pub menu: Option<(String, Vec<mighty_composer::menus::MenuRow>)>,
    /// The Mighty view's own state (opened blocks, result files, timeline flips, record sizes).
    pub mighty: MightyPane,
    /// Something the composer or the cards read changed outside the pane's record (a request, a runtime read, a page method).
    pub dirty: bool,
    /// The queued continuations of Antigravity cards (C# `QueuedComposerInput.AntigravityGrant`/`AntigravityCard`), by queued item.
    pub continuations: HashMap<String, (mighty_run::antigravity::AllowGrant, mighty_run::antigravity::PermissionRequest)>,
    /// The pane's record the composer and cards were last made from.
    seen: Option<Arc<RunSession>>,
    composer_sent: Option<String>,
    cards_sent: Option<String>,
    /// An open background strip with a task running says its elapsed time again each second.
    ticks_at: Option<Instant>,
}

impl PaneUi {
    fn new(pane: &RunSession) -> PaneUi {
        let mut ui = PaneUi { dirty: true, ..PaneUi::default() };
        ui.view.draft = pane.draft.clone().unwrap_or_default();
        ui
    }

    /// C8: the grants and cards of queued continuations whose items left the queue (removed, cleared by a stop, settled, started) go with
    /// them.
    pub fn forget_unqueued(&mut self) {
        let queued: std::collections::HashSet<&str> = self.queue.items().iter().map(|item| item.id.as_str()).collect();
        self.continuations.retain(|item, _| queued.contains(item.as_str()));
    }

    /// S-L3: the queued continuations of the card `card_id` lose their grant — the items and their rules leave the queue, so no later start
    /// puts in place rules the user refused. True when one was there.
    pub fn revoke_continuations(&mut self, card_id: &str) -> bool {
        let items: Vec<String> =
            self.continuations.iter().filter(|(_, (_, card))| card.id == card_id).map(|(item, _)| item.clone()).collect();
        for item in &items {
            self.queue.remove(item);
            self.continuations.remove(item);
        }
        !items.is_empty()
    }

    /// The page loaded again: whatever it gets next is new to it.
    pub fn forget_sent(&mut self) {
        self.composer_sent = None;
        self.cards_sent = None;
        self.dirty = true;
    }

    /// `HasComposerContent`: written words or attachments.
    pub fn has_content(&self) -> bool {
        !self.view.draft.chars().all(char::is_whitespace) || !self.view.attachments.is_empty()
    }
}

/// C# `WebPane(id)`: the pane view of a shell or agent pane, made on first use; "Session not found." for any other id.
pub fn ensure(view: &mut View, id: Option<&str>) -> Result<String, String> {
    let pane = id.and_then(|id| view.snapshot.session(id)).filter(|s| matches!(s.kind(), "claude" | "shell")).cloned();
    let Some(pane) = pane else { return Err("Session not found.".into()) };
    let id = pane.id().to_string();
    view.panes.entry(id.clone()).or_insert_with(|| PaneUi::new(&pane));
    Ok(id)
}

/// The pane view of a pane that has one (made by [`ensure`]).
pub fn ui<'a>(view: &'a mut View, id: &str) -> Result<&'a mut PaneUi, String> {
    view.panes.get_mut(id).ok_or_else(|| "Session not found.".to_string())
}

/// `QueuePaneAlive`: the pane is still in the state and still has its view.
pub fn alive(view: &View, id: &str) -> bool {
    view.panes.contains_key(id) && view.snapshot.session(id).is_some()
}

/// The pane's waiting tool-permission requests as the run service holds them (C# `toolPermissions`).
pub fn requests(host: &Host, id: &str) -> Vec<ToolPermissionRequest> {
    // A request the pane's style is answering by itself never shows as waiting (styles.rs, W9-D).
    host.runs().map(|r| r.service.pending_permissions(id).into_iter().filter(crate::styles::shows).collect()).unwrap_or_default()
}

/// Queued composer submissions waiting on `id` (used to pin panes with pending queued inputs from idle body eviction).
pub fn queued(host: &Host, id: &str) -> Vec<mighty_composer::queue::QueuedComposerInput> {
    host.view().panes.get(id).map(|ui| ui.queue.items().to_vec()).unwrap_or_default()
}

/// Clears cached `PaneUi.seen` references for evicted inactive-workspace panes so `PaneUi` releases its hot `Arc<RunSession>`.
pub fn prune_inactive_seen(host: &Host, ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    let mut view = host.view();
    let active_ws = view.snapshot.active_workspace_id.clone();
    for id in ids {
        let inactive = view.snapshot.session(id).is_none_or(|s| active_ws.as_deref() != Some(s.workspace_id()));
        if inactive && let Some(ui) = view.panes.get_mut(id) {
            ui.seen = None;
        }
    }
}

/// What the window knows of the pane that the composer reads (C# `owner.*` members); the later stages' stay at rest. The update holds are W6-D's (updates.rs: `BackgroundUpdateHolds`, `ManualMutationBlockReason`, `ManualUpdateReason`), the missing
/// CLI's install W6-B's (setup.rs: `SetupItemForMissingCli`), each read with the state locked.
fn window_rules(host: &Host, snapshot: &AppSnapshot, pane: &RunSession, pending: usize) -> WindowRules {
    // The second send, the worktree menu and its agents, the held items and a child's ending run (delegation.rs, W7-D).
    let delegation = crate::delegation::window_inputs(host, snapshot, pane);
    WindowRules {
        second_send: delegation.second_send,
        worktree_menu_only: delegation.worktree_menu_only,
        worktree_agents: delegation.worktree_agents,
        held_items: delegation.held_items,
        ending_run: delegation.ending_run,
        background_update_holds: crate::updates::holds(host, snapshot, pane),
        manual_mutation_block: crate::updates::manual_block(host, snapshot, pane),
        manual_update_reason: crate::updates::manual_update(host, snapshot, pane),
        setup_item_for_missing_cli: crate::setup::item_for_missing_cli(host, snapshot, pane).is_some(),
        pending_requests: pending,
        awaits_notice: mighty_graph::notice::awaits_notice(pane),
        status_line_enabled: snapshot.status_line_enabled,
        // A remote pane's block (remote.rs, W8-D: `RemoteWorkspaceFeatures.BlockedReason`).
        remote_block: crate::remote::blocked_reason(host, snapshot, pane),
        ..WindowRules::default()
    }
}

/// Every pane's composer and cards looked at again on the next pass (a part's input changed: an update's hold, a sign-in card, a
/// status line).
#[allow(dead_code, reason = "a seam W6-B, W6-C and W6-D (their inputs changed) calls")]
pub fn mark_all(host: &Host) {
    host.panes_changed();
}

/// C# `WebComposerState` for a pane with a view.
pub fn composer_state(host: &Host, view: &mut View, id: &str) -> Option<ComposerState> {
    let pane = view.snapshot.session(id)?.clone();
    let workspace = view.snapshot.workspace(pane.workspace_id()).cloned();
    let runs = host.runs();
    let runtime = runs.and_then(|r| r.composer_runtime(pane.provider()));
    let efforts = runs.map(|r| r.efforts(&pane, workspace.as_ref(), &view.snapshot)).unwrap_or_default();
    let mut window = window_rules(host, &view.snapshot, &pane, requests(host, id).iter().filter(|r| r.state == "pending").count());
    // The style row and the guide panel (styles.rs, W9-D: C# `RefreshStyles`, `RenderGuidedStyle`).
    (window.style, window.guided) = crate::styles::window(host, view, &pane);
    let launches = crate::styles::launches_in_plan(&view.snapshot, &pane);
    let ui = view.panes.get_mut(id)?;
    ui.view.launches_in_plan_mode = launches;
    ui.forget_unqueued();
    ui.view.queue = ui.queue.items().to_vec();
    let inputs = ComposerInputs {
        locale: host.locale,
        now: DateTimeOffset::now(),
        pane: &pane,
        workspace: workspace.as_ref(),
        runtime: runtime.as_ref(),
        efforts: &efforts,
        view: &ui.view,
        window: &window,
    };
    let mut state = composer::composer_state(&inputs);
    // MC-49: a mirrored pane's queue is its host's (its own never holds anything: its sends are queued there).
    if let Some(hosted) = crate::mirror::queue_model(&pane) {
        state.queue = hosted;
    }
    Some(state)
}

/// MC-524: the pane's pills for a browser, from the pane alone: they need no view of it.
pub fn pills(host: &Host, pane: &RunSession) -> Option<composer::Pills> {
    if pane.kind() == "shell" {
        return None;
    }
    let snapshot = host.view().snapshot.clone();
    let workspace = snapshot.workspace(pane.workspace_id()).cloned();
    let runs = host.runs();
    let runtime = runs.and_then(|r| r.composer_runtime(pane.provider()));
    let efforts = runs.map(|r| r.efforts(pane, workspace.as_ref(), &snapshot)).unwrap_or_default();
    Some(composer::pills(&ComposerInputs {
        locale: host.locale,
        now: DateTimeOffset::now(),
        pane,
        workspace: workspace.as_ref(),
        runtime: runtime.as_ref(),
        efforts: &efforts,
        view: &composer::PaneViewState::default(),
        window: &composer::WindowRules::default(),
    }))
}

/// The pane's composer as the composer's rules read it (busy, can-send), for the methods that decide by it.
pub fn refreshed(host: &Host, view: &mut View, id: &str) -> Option<(bool, composer::Refreshed)> {
    let pane = view.snapshot.session(id)?.clone();
    let workspace = view.snapshot.workspace(pane.workspace_id()).cloned();
    let runs = host.runs();
    let runtime = runs.and_then(|r| r.composer_runtime(pane.provider()));
    let efforts = runs.map(|r| r.efforts(&pane, workspace.as_ref(), &view.snapshot)).unwrap_or_default();
    let window = window_rules(host, &view.snapshot, &pane, 0);
    let ui = view.panes.get_mut(id)?;
    ui.forget_unqueued();
    ui.view.queue = ui.queue.items().to_vec();
    let inputs = ComposerInputs {
        locale: host.locale,
        now: DateTimeOffset::now(),
        pane: &pane,
        workspace: workspace.as_ref(),
        runtime: runtime.as_ref(),
        efforts: &efforts,
        view: &ui.view,
        window: &window,
    };
    Some((composer::busy(&inputs), composer::refresh(&inputs)))
}

/// Minutes east of UTC on this computer, for the plan times (C# converts to the local zone).
fn utc_offset_minutes() -> i32 {
    chrono::Local::now().offset().local_minus_utc() / 60
}

/// C# `WebCards(out ticks)` for a pane with a view: the cards in the composer's order, and whether the background strip ticks.
pub fn cards_of(host: &Host, view: &mut View, id: &str) -> Option<(Vec<Card>, bool)> {
    let pane = view.snapshot.session(id)?.clone();
    let requests = requests(host, id);
    let background_open = view.snapshot.background_work_open == Some(true);
    // W6's inputs, read with the state locked: an automatic update's hold (updates.rs, W6-D), the sign-in card (accounts.rs, W6-C),
    // the status line (status_line.rs, W6-B).
    let holds = crate::updates::holds(host, &view.snapshot, &pane);
    let login = crate::accounts::login_input(host, &view.snapshot, &pane);
    let status_line = crate::status_line::input(host, &pane);
    // MC-426: Claude Code stopped a conversation another sign-in began (account_switch.rs).
    let account_switch = crate::account_switch::input(&pane);
    // MC-592: a run that waits for a yes to what its folder runs by itself (repo_trust.rs).
    let repo_config = crate::repo_trust::input(host, id);
    let ui = view.panes.get_mut(id)?;
    let busy = pane.status() == "running" || ui.view.starting || ui.view.queue_starting || holds;
    // The plan card's draft follows the first waiting request (RenderPlan makes one for each new plan).
    let styled = crate::styles::card_flags(&pane).0;
    let first = cards::card_requests(&requests, styled).first().map(|r| (*r).clone());
    let plan = first.as_ref().filter(|r| r.can_answer_plan && r.plan().is_some());
    match plan {
        Some(request) if ui.plan_draft.as_ref().is_none_or(|d| d.request_id != request.id) => {
            ui.plan_draft = Some(PlanDraft { request_id: request.id.clone(), sending: false, error: None });
        }
        Some(_) => {}
        None => ui.plan_draft = None,
    }
    // `ComposerShowsPlanActions`: the Mighty diagram draws the waiting plan, so the composer shows its answers alone.
    let diagram_draws_plan =
        plan.is_some() && mighty_graph::view::diagram_plan_run_id(true, cards::in_mighty_diagram(&pane), pane.graph_runs()).is_some();
    // A command in the pane's terminal waiting for input (terminal.rs, C# `terminalPrompts`).
    let terminal_prompt = crate::terminal::prompt_input(host, id);
    // The pane's Antigravity card (antigravity.rs, C# `AntigravityCard`/`AntigravityError`/`AntigravityAnswering`).
    let antigravity = crate::antigravity::card_input(host, id);
    // The background strip's rows (C# `PlanCardSupport.BackgroundStripRows`, mighty-graph's `view::mobile`), read only while it is open,
    // with the background runs' last output lines (tails.rs, `BackgroundOutputFor`).
    let now = mighty_core::time::DateTimeOffset::now();
    let background_rows: Vec<cards::BackgroundTask> = if background_open {
        let tails = crate::tails::output_for(id);
        mighty_graph::view::mobile::background_strip_rows(
            pane.background_work.as_ref(),
            mighty_graph::support::newest_request_run(pane.graph_runs()),
            Some(&tails),
            &host.locale,
        )
        .into_iter()
        .map(|row| cards::BackgroundTask {
            text: row.task.text.clone(),
            status: row.task.status.clone(),
            detail: row.detail(now, &host.locale),
            tail: row.tail.clone(),
            id: row.id.clone(),
            command: row.command.clone(),
            tail_lines: (!row.tail_lines.is_empty()).then(|| row.tail_lines.clone()),
        })
        .collect()
    } else {
        vec![]
    };
    let inputs = CardInputs {
        locale: host.locale,
        utc_offset_minutes: utc_offset_minutes(),
        pane: &pane,
        busy,
        styled: crate::styles::card_flags(&pane).0,
        style_draws_tasks: crate::styles::card_flags(&pane).1,
        diagram_draws_plan,
        requests: &requests,
        plan_draft: ui.plan_draft.as_ref(),
        background_open,
        background_rows: &background_rows,
        antigravity: antigravity.as_ref(),
        terminal_prompt: terminal_prompt.as_ref(),
        login: login.as_ref(),
        status_line: status_line.as_ref(),
        account_switch: account_switch.as_ref(),
        repo_config: repo_config.as_ref(),
    };
    Some(cards::cards(&inputs))
}

/// One pass of the composer and cards pushes over the pane views (C# `FlushWebComposers`, `FlushWebCards`): a pane whose record
/// changed, or that something else marked, is read again; each model goes out when its JSON is not the one last sent.
pub fn flush(host: &Host) {
    // A pane selected reads its model list again (models.rs, C# RefreshSelectedPaneModels).
    crate::models::follow_selection(host);
    if !host.is_ready() {
        return;
    }
    let mut view = host.view();
    if !view.ready {
        return;
    }
    let active_ws = view.snapshot.active_workspace_id.clone();
    let any_due = view.panes.iter().any(|(id, ui)| {
        let Some(session) = view.snapshot.session(id) else { return true };
        if session.body_on_disk && active_ws.as_deref() != Some(session.workspace_id()) {
            return ui.seen.is_some();
        }
        ui.dirty
            || ui.ticks_at.is_some_and(|at| at.elapsed() >= Duration::from_secs(1))
            || !ui.seen.as_ref().is_some_and(|seen| Arc::ptr_eq(seen, session))
    });
    if !any_due {
        return;
    }
    let ids: Vec<String> = view.panes.keys().cloned().collect();
    let visible = crate::host::visible_panes(&mut view);
    for id in ids {
        let Some(session) = view.snapshot.session(&id).cloned() else {
            view.panes.remove(&id);
            // The closed pane's older requests read from its record go with it (history.rs).
            crate::history::forget(host, &id);
            // Its verification receipts (MC-48) too.
            crate::verify::forget(&id);
            // Its live preview (MC-7).
            crate::preview::forget(&id);
            continue;
        };
        let Some(ui) = view.panes.get_mut(&id) else { continue };
        if session.body_on_disk && active_ws.as_deref() != Some(session.workspace_id()) {
            ui.seen = None;
            continue;
        }
        let ticked = ui.ticks_at.is_some_and(|at| at.elapsed() >= Duration::from_secs(1));
        if !ui.dirty && !ticked && ui.seen.as_ref().is_some_and(|seen| Arc::ptr_eq(seen, &session)) {
            continue;
        }
        // MC-301: skip rebuilding composer/cards for hidden panes when only streaming logs/graphRuns changed.
        if !ui.dirty
            && !ticked
            && visible.as_ref().is_some_and(|vis| !vis.contains(&id))
            && ui.seen.as_ref().is_some_and(|seen| seen.same_non_list_fields(&session))
        {
            continue;
        }
        ui.dirty = false;
        ui.seen = Some(session);
        if let Some(state) = composer_state(host, &mut view, &id) {
            let text = serde_json::to_string(&state).unwrap_or_default();
            if let Some(ui) = view.panes.get_mut(&id)
                && ui.composer_sent.as_deref() != Some(text.as_str())
            {
                ui.composer_sent = Some(text.clone());
                host.push_keyed(&view, "composer", id.clone(), format!("{{\"kind\":\"composer\",\"state\":{text}}}"));
            }
        }
        if let Some((cards, ticks)) = cards_of(host, &mut view, &id) {
            let text = serde_json::to_string(&cards).unwrap_or_default();
            let Some(ui) = view.panes.get_mut(&id) else { continue };
            ui.ticks_at = ticks.then(Instant::now);
            if ui.cards_sent.as_deref() != Some(text.as_str()) {
                ui.cards_sent = Some(text.clone());
                let pane = serde_json::to_string(&id).unwrap_or_default();
                host.push_keyed(&view, "cards", id.clone(), format!("{{\"kind\":\"cards\",\"paneId\":{pane},\"cards\":{text}}}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mighty_core::locale::Locale;
    use mighty_run::antigravity::{AllowGrant, PermissionRequest};

    use super::*;

    fn card(id: &str) -> PermissionRequest {
        PermissionRequest { id: id.into(), run_id: "run-1".into(), actions: vec![], received_at: None }
    }

    /// A pane whose queue holds a plain request and the continuation of the card `card_id`.
    fn queued(card_id: &str) -> (PaneUi, String, String) {
        let mut ui = PaneUi::default();
        let locale = Locale::new("en");
        let plain = ui.queue.add("plain", vec![], None, false, false, &locale).unwrap().id;
        let continuation = ui.queue.add("go on", vec![], None, true, true, &locale).unwrap().id;
        let grant = AllowGrant::new(card_id, &["command(echo hi)"], true);
        ui.continuations.insert(continuation.clone(), (grant, card(card_id)));
        (ui, plain, continuation)
    }

    /// C8: a continuation's grant and card go with its item, whichever way it leaves the queue.
    #[test]
    fn a_continuation_leaves_with_its_item() {
        let (mut ui, plain, continuation) = queued("agy-1");
        ui.queue.remove(&plain);
        ui.forget_unqueued();
        assert!(ui.continuations.contains_key(&continuation), "another item's removal keeps it");
        ui.queue.remove(&continuation);
        ui.forget_unqueued();
        assert!(ui.continuations.is_empty(), "its own removal takes it");
        let (mut ui, _, _) = queued("agy-1");
        ui.queue.clear();
        ui.forget_unqueued();
        assert!(ui.continuations.is_empty(), "a stop's clear takes it");
    }

    /// S-L3: denying a card (or its start failing) revokes its queued continuation: the item and its rules leave the queue; another card's
    /// continuation and the plain requests stay.
    #[test]
    fn a_denied_card_revokes_its_queued_continuation() {
        let (mut ui, plain, continuation) = queued("agy-1");
        assert!(!ui.revoke_continuations("agy-2"), "another card's deny revokes nothing");
        assert!(ui.revoke_continuations("agy-1"), "this card's deny revokes its continuation");
        assert!(ui.continuations.is_empty() && !ui.queue.items().iter().any(|i| i.id == continuation), "its grant and its item are gone");
        assert!(ui.queue.items().iter().any(|i| i.id == plain), "a plain request stays");
    }
}
