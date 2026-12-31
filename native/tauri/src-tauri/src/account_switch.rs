//! MC-426: Claude Code (2.1.347+) stops a `claude -p --resume` run before a conversation another sign-in began goes on under this one
//! (2.1.348: a Claude plan's chat about to continue on a Console API key). The run ends with the reason
//! [`mighty_run::failure::ACCOUNT_SWITCH_REASON`]; the pane keeps the request it sent and its card offers the two ways on Claude Code
//! names: go on in the same conversation on the current sign-in (`--allow-account-switch`), or go on in a copy
//! (`--fork-session`). Nothing goes on by itself: who pays for the conversation would change, so only the person's click sends it
//! again. A bot's pane also files a ⚠️ report (`needs`) so the person hears of it. MC-489: a loop's pane pauses its loop for the
//! person (`pauseReason` `accountSwitch`, see [`crate::loops::on_run_finished`]); a loop on a pane that is no bot also says so with a
//! notice of its own. A child's pane shows the card only.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use mighty_accounts::login::CliLoginRetry;
use mighty_composer::cards::AccountSwitchInput;
use mighty_core::model::RunSession;
use mighty_run::strings;
use serde_json::Value;

use crate::host::{Host, Reply, lock};
use crate::methods::text;

/// A pane's stopped request, why the last try to go on did not start, and the ⚠️ report its bot filed of the stop.
struct Stopped {
    retry: CliLoginRetry,
    note: Option<String>,
    report: Option<String>,
}

fn stopped_panes() -> &'static Mutex<HashMap<String, Stopped>> {
    static STOPPED: OnceLock<Mutex<HashMap<String, Stopped>>> = OnceLock::new();
    STOPPED.get_or_init(Default::default)
}

/// MC-489: how the person hears of a pane's account-switch stop, besides the pane's card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// A bot's pane (a loop's own bot too): its ⚠️ `needs` report, with the report's notice and the phone's push.
    Report,
    /// A loop's pane that is no bot: the loop pauses and its own notice and push say why ([`crate::loops`]).
    Loop,
    /// Any other pane: the card only; the person is at it.
    Card,
}

/// MC-489: who tells the person of the stop, for a pane that is a bot's (`bot`) and has a loop (`looped`). A loop's pane always
/// pauses its loop; a bot's report already tells, so the loop's own notice is only for a pane without one.
pub fn heard(bot: bool, looped: bool) -> Heard {
    match (bot, looped) {
        (true, _) => Heard::Report,
        (false, true) => Heard::Loop,
        (false, false) => Heard::Card,
    }
}

/// The run of `retry`'s pane ended with the account-switch stop: its card shows; a bot's pane also reports it.
pub fn stopped(host: &Arc<Host>, retry: CliLoginRetry) {
    let id = retry.request.session_id.clone();
    lock(stopped_panes()).insert(id.clone(), Stopped { retry, note: None, report: None });
    let bot = host.view().snapshot.session(&id).is_some_and(|pane| pane.bot.is_some());
    if heard(bot, crate::loops::occupies(&id)) == Heard::Report {
        let report = crate::bot_report::needs_on_pane(host, &id, strings::get("accountSwitch.needs"));
        if let Some(stopped) = lock(stopped_panes()).get_mut(&id) {
            stopped.report = report;
        }
    }
    crate::panes::mark_all(host);
}

/// MC-489: whether `pane`'s request waits on its card for the person's choice (a loop's turn that ended so pauses for them).
pub fn waiting(pane: &str) -> bool {
    lock(stopped_panes()).contains_key(pane)
}

/// A new request of the pane started: the stop it had is over.
pub fn forget(host: &Host, id: &str) {
    let stopped = lock(stopped_panes()).remove(id);
    if let Some(stopped) = stopped {
        told(host, &stopped);
    }
}

/// MC-580: the choice `stopped` waited for was made, so the phones stop asking for it. What else its bot asked in the pane still waits.
fn told(host: &Host, stopped: &Stopped) {
    if let Some(report) = &stopped.report {
        crate::bot_report::settled(host, report);
    }
}

/// What the pane's card shows, while its request waits for the person's choice.
pub fn input(pane: &RunSession) -> Option<AccountSwitchInput> {
    let stopped = lock(stopped_panes());
    let entry = stopped.get(pane.id()).filter(|s| s.retry.request.provider == pane.provider())?;
    Some(AccountSwitchInput { provider: entry.retry.request.provider.clone(), note: entry.note.clone() })
}

/// How the person chose to go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// `--allow-account-switch`: the same conversation, now on the current sign-in.
    Continue,
    /// `--fork-session`: a copy of the conversation, on the current sign-in.
    Fork,
    Dismiss,
}

impl Choice {
    pub fn parse(action: &str) -> Option<Choice> {
        match action {
            "continue" => Some(Choice::Continue),
            "fork" => Some(Choice::Fork),
            "dismiss" => Some(Choice::Dismiss),
            _ => None,
        }
    }

    /// The request sent again carries the chosen flag, and only that one.
    pub fn adjust(self, request: &mut mighty_run::StartRunRequest) {
        request.allow_account_switch = self == Choice::Continue;
        request.fork_session = self == Choice::Fork;
    }
}

/// `accountSwitchAction{paneId, action}`: the card's buttons (`continue`, `fork`, `dismiss`).
pub async fn action(host: Arc<Host>, args: Value) -> Reply {
    let Some(id) = text(&args, "paneId").map(str::to_string) else { return Ok(Value::Null) };
    let Some(choice) = text(&args, "action").and_then(Choice::parse) else { return Ok(Value::Null) };
    let Some(entry) = lock(stopped_panes()).remove(&id) else { return Ok(Value::Null) };
    told(&host, &entry);
    if choice == Choice::Dismiss {
        crate::panes::mark_all(&host);
        return Ok(Value::Null);
    }
    // Claude Code continues only a saved conversation this way: a pane that no longer has one starts afresh from its composer.
    let resumable = host.view().snapshot.session(&id).is_some_and(|pane| pane.resume_id.is_some());
    if !resumable {
        crate::panes::mark_all(&host);
        return Ok(Value::Null);
    }
    if let Err(note) = crate::accounts::start_again(&host, &id, &entry.retry, |request| choice.adjust(request)).await {
        let note = Some(note.unwrap_or_else(|| strings::get("accountSwitch.busy")));
        lock(stopped_panes()).insert(id, Stopped { note, ..entry });
    }
    crate::panes::mark_all(&host);
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MC-489: a loop's pane hears of the stop too, by its bot's report or by the loop's own notice; a plain pane has only its card.
    #[test]
    fn a_bot_reports_the_stop_a_loop_tells_it_and_a_plain_pane_has_only_its_card() {
        assert_eq!(heard(true, false), Heard::Report, "a bot's pane files its needs report");
        assert_eq!(heard(true, true), Heard::Report, "a loop's own bot files the report; the loop does not tell twice");
        assert_eq!(heard(false, true), Heard::Loop, "a loop on a pane that is no bot tells the person itself");
        assert_eq!(heard(false, false), Heard::Card, "neither bot nor loop: no report, no notice");
    }

    #[test]
    fn each_choice_sends_its_own_flag_and_never_both() {
        let mut request = mighty_run::StartRunRequest::new("p", "w", "claude", "go on");
        request.resume_id = Some("11111111-2222-3333-4444-555555555555".into());
        Choice::Continue.adjust(&mut request);
        assert!(request.allow_account_switch && !request.fork_session);
        Choice::Fork.adjust(&mut request);
        assert!(!request.allow_account_switch && request.fork_session);
        assert_eq!(Choice::parse("continue"), Some(Choice::Continue));
        assert_eq!(Choice::parse("fork"), Some(Choice::Fork));
        assert_eq!(Choice::parse("dismiss"), Some(Choice::Dismiss));
        assert_eq!(Choice::parse("switch"), None, "an unknown action does nothing");
    }

    #[test]
    fn the_action_is_registered() {
        assert!(crate::methods::registry().names().contains("accountSwitchAction"));
    }
}
