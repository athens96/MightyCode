//! MC-228: 실험실 — beta and experimental feature switches collected at the bottom of Settings.
//!
//! Switches moved here keep the exact storage they used before so existing values are never reset:
//! - 봇 (베타): `AppSnapshot.bots_enabled` (default on)
//! - 루프 (베타): `<data>/loops.json` (`loops::enabled`)
//! - 터미널 창의 Claude에서 코드 모드 사용 (실험): `AppSnapshot.terminal_code_mode` (default off)

use std::sync::Arc;

use mighty_core::design_tokens::Token;
use mighty_native::kit::TextStyle;
use mighty_native::ui::{El, Ui};
use mighty_run::code_mode::{Decision, Launch, Reason, Surface};

use crate::host::Host;

/// 실험실 section body. Runs on every Settings render; never performs blocking I/O.
pub fn labs(host: &Arc<Host>, ui: &mut Ui) -> El {
    let locale = ui.locale();
    let (bots_on, code_mode) = {
        let view = host.view();
        (view.snapshot.bots_enabled_on(), view.snapshot.terminal_code_mode_on())
    };
    let mut rows = ui.settings_rows();

    rows.add(
        ui.settings_text(locale.get("settings.labs.description"), TextStyle::size(11.0).ink(Token::Ink2))
            .aid("settings-labs-description"),
    );

    // MC-228: 봇 (베타): default on so existing bots and schedules remain visible unless turned off.
    let label = locale.get("settings.labs.botsToggle");
    let to = host.clone();
    let switch = ui.settings_switch(&label, bots_on, Some("settings-bots"), move |on| set_bots_enabled(&to, on));
    let words = ui.settings_titled(&label, locale.get("settings.labs.botsDescription"));
    rows.add(ui.settings_labeled(words, switch, true));

    // MC-118 / MC-228: 루프 (베타): stored in `<data>/loops.json`.
    let label = locale.get("loop.host.settings.toggle");
    let loops_on = crate::loops::enabled(host);
    let to = host.clone();
    let switch = ui.settings_switch(&label, loops_on, Some("settings-loops"), move |on| crate::loops::set_enabled(&to, on));
    let words = ui.settings_titled(&label, locale.get("loop.host.settings.description"));
    rows.add(ui.settings_labeled(words, switch, true));

    // MC-197 / MC-228: 터미널 창의 Claude에서 코드 모드 사용 (실험): stored in `AppSnapshot.terminal_code_mode`.
    let label = locale.get("settings.agents.codeModeToggle");
    let to = host.clone();
    let switch = ui.settings_switch(&label, code_mode, Some("settings-terminal-code-mode"), move |on| set_terminal_code_mode(&to, on));
    let version = crate::terminal::claude_version(host);
    let launch = Launch { surface: Surface::Terminal, chosen: true, version: version.as_deref() };
    let description = match (launch.decide(), &version) {
        (Decision::Skip(Reason::VersionTooOld), Some(version)) => {
            locale.get_with("settings.agents.codeModeOldCli", &[("version", version.as_str())])
        }
        _ => locale.get("settings.agents.codeModeDescription"),
    };
    let words = ui.settings_titled(&label, description);
    rows.add(ui.settings_labeled(words, switch, true));

    rows.finish()
}

fn set_bots_enabled(host: &Arc<Host>, on: bool) {
    let host = host.clone();
    crate::native::act(&host.clone(), async move { host.view().update(|state| state.bots_enabled = Some(on)) });
}

/// MC-197: saved; the next shell a terminal pane starts reads it. Turning it on looks the Claude CLI up, so its version is known
/// to that shell and to this row.
fn set_terminal_code_mode(host: &Arc<Host>, on: bool) {
    let host = host.clone();
    crate::native::act(&host.clone(), async move {
        host.view().update(|state| state.terminal_code_mode = Some(on))?;
        if on && let Some(runs) = host.runs() {
            runs.catalog.find("claude").await;
        }
        Ok(())
    });
}
