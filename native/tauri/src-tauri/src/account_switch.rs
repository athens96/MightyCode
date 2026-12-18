//! MC-426: Claude Code (2.1.347+) stops a `claude -p --resume` run before a conversation another sign-in began goes on under this one
//! (2.1.348: a Claude plan's chat about to continue on a Console API key). The run ends with the reason
//! [`mighty_run::failure::ACCOUNT_SWITCH_REASON`]; the pane keeps the request it sent and its card offers the two ways on Claude Code
//! names: go on in the same conversation on the current sign-in (`--allow-account-switch`), or go on in a copy
//! (`--fork-session`). Nothing goes on by itself: who pays for the conversation would change, so only the person's click sends it
//! again. A bot's pane also files a ⚠️ report (`needs`) so the person hears of it; a loop's or a child's pane shows the card only.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use mighty_accounts::login::CliLoginRetry;
use mighty_composer::cards::AccountSwitchInput;
use mighty_core::model::RunSession;
use mighty_run::strings;
use serde_json::Value;

use crate::host::{Host, Reply, lock};
use crate::methods::text;

/// A pane's stopped request and why the last try to go on did not start.
struct Stopped {
    retry: CliLoginRetry,
    note: Option<String>,
}

fn stopped_panes() -> &'static Mutex<HashMap<String, Stopped>> {
    static STOPPED: OnceLock<Mutex<HashMap<String, Stopped>>> = OnceLock::new();
    STOPPED.get_or_init(Default::default)
}

/// The run of `retry`'s pane ended with the account-switch stop: its card shows; a bot's pane also reports it.
pub fn stopped(host: &Arc<Host>, retry: CliLoginRetry) {
    let id = retry.request.session_id.clone();
    lock(stopped_panes()).insert(id.clone(), Stopped { retry, note: None });
    let bot = host.view().snapshot.session(&id).is_some_and(|pane| pane.bot.is_some());
    if bot {
        crate::bot_report::needs_on_pane(host, &id, strings::get("accountSwitch.needs"));
    }
    crate::panes::mark_all(host);
}

/// A new request of the pane started: the stop it had is over.
pub fn forget(id: &str) {
    lock(stopped_panes()).remove(id);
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
        lock(stopped_panes())
            .insert(id, Stopped { retry: entry.retry, note: Some(note.unwrap_or_else(|| strings::get("accountSwitch.busy"))) });
    }
    crate::panes::mark_all(&host);
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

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
