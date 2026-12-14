//! The two explicit task forms require a live, idle local editor. Recheck the same
//! submission after model refresh, without adding held messages or queued work.
use crate::host::{Host, View};
use crate::panes::{self, PaneUi};
use mighty_composer::composer::ComposerState;

pub(super) fn available(host: &Host, view: &mut View, id: &str, submission: Option<u64>) -> bool {
    if view.dialog_open
        || view.snapshot.session(id).is_none_or(|pane| pane.body_on_disk)
        || host.runs().is_none_or(|runs| {
            runs.service.is_session_running(id)
                || runs.service.pending_permissions(id).iter().any(|r| r.state == "pending")
                || runs.service.antigravity_card(id).is_some()
        })
        || crate::terminal::prompt_input(host, id).is_some()
    {
        return false;
    }
    let Some(ui) = view.panes.get_mut(id) else { return false };
    if !reservation_matches(ui, submission) {
        return false;
    }

    // A busy composer hides runtime and settings blocks. Under this same view lock, read its idle
    // rules without our own reservation, then put the reservation back before releasing the lock.
    let starting = std::mem::take(&mut ui.view.starting);
    let state = panes::composer_state(host, view, id);
    let Some(ui) = view.panes.get_mut(id) else { return false };
    ui.view.starting = starting;
    state.as_ref().is_some_and(ready)
}

pub(super) fn reservation_matches(ui: &PaneUi, submission: Option<u64>) -> bool {
    untouched(ui) && ui.view.starting == submission.is_some() && submission.is_none_or(|s| s == ui.submission)
}

// can_send also requires text in the code editor, which we deliberately leave empty.
pub(super) fn ready(state: &ComposerState) -> bool {
    !state.busy
        && !state.checking_runtime
        && !state.checking_models
        && !state.stopping
        && !state.attachments_loading
        && state.blocked.is_none()
        && state.hold.is_none()
        && state.guided.is_none()
        && state.queue.items.is_empty()
        && state.queue.held.is_empty()
}

fn untouched(ui: &PaneUi) -> bool {
    ui.view.draft.is_empty()
        && ui.view.attachments.is_empty()
        && !ui.view.attachments_loading
        && !ui.view.queue_starting
        && !ui.view.stopping
        && !ui.view.checking_models
        && ui.queue.items().is_empty()
}

pub(super) fn reserve(ui: &mut PaneUi) -> Option<u64> {
    if !reservation_matches(ui, None) {
        return None;
    }
    ui.view.starting = true;
    ui.submission += 1;
    ui.dirty = true;
    Some(ui.submission)
}
