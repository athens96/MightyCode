//! MC-228 & MC-224: 실험실 — beta and experimental feature switches collected at the bottom of Settings.
//!
//! Switches moved here keep the exact storage they used before so existing values are never reset:
//! - 봇 (베타): `AppSnapshot.bots_enabled` (default on)
//! - 루프 (베타): `<data>/loops.json` (`loops::enabled`)
//! - 터미널 창의 Claude에서 코드 모드 사용 (실험): `AppSnapshot.terminal_code_mode` (default off)
//! - 사용 한도에 걸리면 다른 에이전트로 이어서 하기 (실험): `AppSnapshot.usage_limit_handoff` (default off) + `usage_limit_agents`

use std::sync::Arc;

use mighty_accounts::terminal::terminal_login;
use mighty_core::design_tokens::{Token, metrics};
use mighty_core::model::USAGE_LIMIT_PROVIDERS;
use mighty_core::model_label::provider_label;
use mighty_delegation::usage_limit as policy;
use mighty_native::kit::{ControlSize, TextStyle};
use mighty_native::ui::{El, HAlign, Ui, VAlign};
use mighty_run::code_mode::{Decision, Launch, Reason, Surface};

use crate::host::Host;

/// 실험실 section body. Runs on every Settings render; never performs blocking I/O.
pub fn labs(host: &Arc<Host>, ui: &mut Ui) -> El {
    let locale = ui.locale();
    let (bots_on, code_mode, handoff_on, configured_agents) = {
        let view = host.view();
        (
            view.snapshot.bots_enabled_on(),
            view.snapshot.terminal_code_mode_on(),
            view.snapshot.usage_limit_handoff_on(),
            view.snapshot.usage_limit_agents.clone(),
        )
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

    // MC-224: 사용 한도에 걸리면 다른 에이전트로 이어서 하기 (실험, 기본 꺼짐).
    let label = locale.get("settings.labs.usageLimitToggle");
    let to = host.clone();
    let switch =
        ui.settings_switch(&label, handoff_on, Some("settings-usage-limit-handoff"), move |on| set_usage_limit_handoff(&to, on));
    let words = ui.settings_titled(&label, locale.get("settings.labs.usageLimitDescription"));
    rows.add(ui.settings_labeled(words, switch, true));

    if handoff_on {
        rows.add(build_agent_order(host, ui, configured_agents.as_deref()));
    }

    rows.finish()
}

fn build_agent_order(host: &Arc<Host>, ui: &mut Ui, configured: Option<&[String]>) -> El {
    let locale = ui.locale();
    let statuses = crate::accounts::statuses(host);
    let status_of = |id: &str| statuses.iter().find(|s| s.provider == id);
    let is_ready = |id: &str| status_of(id).is_some_and(|s| s.installed && terminal_login::signed_in(s));

    let effective_selected: Vec<String> = match configured {
        Some(list) => list.iter().filter(|id| USAGE_LIMIT_PROVIDERS.contains(&id.as_str()) && is_ready(id)).cloned().collect(),
        None => USAGE_LIMIT_PROVIDERS.iter().filter(|id| is_ready(id)).map(|id| (*id).to_string()).collect(),
    };
    let display = policy::display_order(configured);

    let mut stack = vec![
        crate::settings::sub_heading(ui, locale.get("settings.labs.usageLimitOrderTitle")),
        crate::settings::caption(ui, locale.get("settings.labs.usageLimitOrderHint")),
    ];

    let up_label = locale.get("settings.labs.moveUp");
    let down_label = locale.get("settings.labs.moveDown");

    for provider in display {
        let ready = is_ready(&provider);
        let selected_pos = effective_selected.iter().position(|p| p == &provider);
        let checked = selected_pos.is_some();
        let name = provider_label(&provider);

        let status_key = match status_of(&provider) {
            Some(s) if !s.installed => "settings.labs.agentNotInstalled",
            Some(s) if terminal_login::signed_in(s) => "settings.labs.agentReady",
            _ => "settings.labs.agentNotSignedIn",
        };
        let status_text = ui.settings_text(locale.get(status_key), TextStyle::size(11.0).ink(Token::Ink2));

        let to = host.clone();
        let id = provider.clone();
        let current = effective_selected.clone();
        let checkbox = El::check_box(checked, name)
            .aid(format!("settings-usage-limit-agent-{provider}"))
            .enabled(ready)
            .on_toggle(move |on| toggle_agent(&to, &current, &id, on));

        let left = El::stack(false, 2.0, vec![checkbox, status_text]);

        let to_up = host.clone();
        let cur_up = effective_selected.clone();
        let pos_up = selected_pos;
        let up_btn = ui
            .settings_push(
                ui.button("↑", move || {
                    if let Some(idx) = pos_up
                        && idx > 0
                    {
                        move_agent(&to_up, &cur_up, idx, idx - 1);
                    }
                }),
                ControlSize::Small,
                false,
                false,
            )
            .named(&up_label)
            .aid(format!("settings-usage-limit-up-{provider}"))
            .enabled(ready && selected_pos.is_some_and(|idx| idx > 0));

        let to_down = host.clone();
        let cur_down = effective_selected.clone();
        let pos_down = selected_pos;
        let selected_len = effective_selected.len();
        let down_btn = ui
            .settings_push(
                ui.button("↓", move || {
                    if let Some(idx) = pos_down
                        && idx + 1 < selected_len
                    {
                        move_agent(&to_down, &cur_down, idx, idx + 1);
                    }
                }),
                ControlSize::Small,
                false,
                false,
            )
            .named(&down_label)
            .aid(format!("settings-usage-limit-down-{provider}"))
            .enabled(ready && selected_pos.is_some_and(|idx| idx + 1 < selected_len));

        let controls = El::stack(true, metrics::SPACING_XS, vec![up_btn, down_btn]).ha(HAlign::Right).va(VAlign::Center);
        stack.push(ui.settings_labeled(left, controls, false));
    }

    El::stack(false, metrics::SPACING_SM, stack)
}

fn toggle_agent(host: &Arc<Host>, current: &[String], provider: &str, on: bool) {
    let mut next = current.to_vec();
    if on {
        if !next.iter().any(|p| p == provider) {
            next.push(provider.to_string());
        }
    } else {
        next.retain(|p| p != provider);
    }
    save_agent_order(host, next);
}

fn move_agent(host: &Arc<Host>, current: &[String], from: usize, to_idx: usize) {
    if from >= current.len() || to_idx >= current.len() {
        return;
    }
    let mut next = current.to_vec();
    next.swap(from, to_idx);
    save_agent_order(host, next);
}

fn save_agent_order(host: &Arc<Host>, next: Vec<String>) {
    let host = host.clone();
    crate::native::act(&host.clone(), async move {
        host.view().update(|state| state.usage_limit_agents = Some(next))?;
        crate::native::touch(&host, crate::settings::SURFACE);
        Ok(())
    });
}

fn set_bots_enabled(host: &Arc<Host>, on: bool) {
    let host = host.clone();
    crate::native::act(&host.clone(), async move { host.view().update(|state| state.bots_enabled = Some(on)) });
}

fn set_usage_limit_handoff(host: &Arc<Host>, on: bool) {
    let host = host.clone();
    crate::native::act(&host.clone(), async move {
        host.view().update(|state| state.usage_limit_handoff = Some(on))?;
        if on && host.smoke.is_none() {
            let refresh_host = host.clone();
            tauri::async_runtime::spawn(async move {
                crate::accounts::refresh(&refresh_host);
                crate::native::touch(&refresh_host, crate::settings::SURFACE);
            });
        }
        crate::native::touch(&host, crate::settings::SURFACE);
        Ok(())
    });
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
