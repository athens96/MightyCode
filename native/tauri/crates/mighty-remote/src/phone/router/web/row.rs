//! MC-524: what the desktop's sidebar row and composer pills say of a pane, for the browser that draws them. Read only, field by
//! field: no command, folder, error text or output, and no other pane the browser cannot see.
use mighty_composer::composer::Pills;
use mighty_core::locale::Locale;
use mighty_core::model::RunSession;
use mighty_core::shell::{self, Attention, DelegationChildRow};
use mighty_core::time::DateTimeOffset;
use mighty_core::wire::clean;
use mighty_delegation::sidebar::shown_state;
use serde_json::{Value, json};

const WORDS: usize = 200;

/// `shown`: the browser may see that pane. A parent or a fork's source it may not see is left out whole. Without `now` the row holds
/// no clock.
pub(crate) fn row(
    l: &Locale,
    pane: &RunSession,
    attention: Attention,
    children: &[DelegationChildRow],
    shown: &dyn Fn(&str) -> bool,
    now: Option<DateTimeOffset>,
) -> Value {
    let clock = now.unwrap_or_else(|| DateTimeOffset::from_utc_ticks(0));
    let info = shell::pane_info(l, pane, attention, clock);
    let mut row = json!({
        "tone": info.tone, "settled": info.settled, "beta": info.beta,
        "meta": clean(&shell::browser_pane_meta(l, pane, attention, clock), WORDS),
    });
    for (name, value) in
        [("agent", info.agent), ("agentLabel", info.agent_label), ("wait", info.wait), ("worktree", info.worktree), ("bot", info.bot)]
    {
        if let Some(value) = value {
            row[name] = clean(&value, WORDS).into();
        }
    }
    if let Some(link) = pane.forked_from.as_ref().filter(|link| shown(&link.pane_id)) {
        row["forkedFrom"] = link.pane_id.as_str().into();
    }
    if let Some(child) = children.iter().find(|child| child.id == pane.id()).filter(|child| shown(&child.parent_session_id)) {
        let state = shown_state(child.state, attention.total() > 0);
        row["child"] = json!({ "parent": child.parent_session_id, "word": l.get(state.word_key()), "tone": state.tone().name() });
    }
    row
}

pub(crate) fn pills(pills: &Pills) -> Value {
    let mut out = json!({
        "model": clean(&pills.model, WORDS), "permission": clean(&pills.permission, WORDS), "unlocked": pills.unlocked,
        "showsEffort": pills.shows_effort, "effort": clean(&pills.effort, WORDS), "showsFast": pills.shows_fast, "fast": pills.fast,
    });
    if let Some(percent) = pills.context_percent {
        out["contextPercent"] = percent.into();
    }
    out
}
