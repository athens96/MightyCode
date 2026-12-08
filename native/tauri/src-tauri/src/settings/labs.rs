//! MC-228 & MC-224: 실험실 — beta and experimental feature switches collected at the bottom of Settings.
//!
//! Switches moved here keep the exact storage they used before so existing values are never reset:
//! - 봇 (베타): `AppSnapshot.bots_enabled` (default on)
//! - 터미널 창의 Claude에서 코드 모드 사용 (실험): `AppSnapshot.terminal_code_mode` (default off)
//! - 에이전트 창의 새 세션을 코드 모드로 시작 (실험): `AppSnapshot.pane_code_mode` (default off, MC-204)
//! - 사용 한도에 걸리면 다른 에이전트로 이어서 하기 (실험): `AppSnapshot.usage_limit_handoff` (default off) + `usage_limit_agents`
//!
//! 루프 left this tab in 0.7.0 (MC-244), when it stopped being a beta: its switch is in 일반 › 에이전트 창 (`general::agents`).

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
    let (bots_on, code_mode, pane_code_mode, handoff_on, configured_agents) = {
        let view = host.view();
        (
            view.snapshot.bots_enabled_on(),
            view.snapshot.terminal_code_mode_on(),
            view.snapshot.pane_code_mode_on(),
            view.snapshot.usage_limit_handoff_on(),
            view.snapshot.usage_limit_agents.clone(),
        )
    };
    let mut rows = ui.settings_rows();

    rows.add(
        ui.settings_text(locale.get("settings.labs.description"), TextStyle::size(11.0).ink(Token::Ink2)).aid("settings-labs-description"),
    );

    // MC-228: 봇 (베타): default on so existing bots and schedules remain visible unless turned off.
    let label = locale.get("settings.labs.botsToggle");
    let to = host.clone();
    let switch = ui.settings_switch(&label, bots_on, Some("settings-bots"), move |on| set_bots_enabled(&to, on));
    let words = ui.settings_titled(&label, locale.get("settings.labs.botsDescription"));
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

    // MC-204: 에이전트 창의 새 세션을 코드 모드로 시작 (실험): stored in `AppSnapshot.pane_code_mode`. The run reads it as it is accepted
    // (`mighty_run::code_mode::starts_pane_session`); a CLI known to be too old is named here, and the run keeps Code Mode off.
    let label = locale.get("settings.agents.paneCodeModeToggle");
    let to = host.clone();
    let switch = ui.settings_switch(&label, pane_code_mode, Some("settings-pane-code-mode"), move |on| set_pane_code_mode(&to, on));
    let description = match (Launch::pane(true, version.as_deref()).decide(), &version) {
        (Decision::Skip(Reason::VersionTooOld), Some(version)) => {
            locale.get_with("settings.agents.paneCodeModeOldCli", &[("version", version.as_str())])
        }
        _ => locale.get("settings.agents.paneCodeModeDescription"),
    };
    let words = ui.settings_titled(&label, description);
    rows.add(ui.settings_labeled(words, switch, true));

    // MC-224: 사용 한도에 걸리면 다른 에이전트로 이어서 하기 (실험, 기본 꺼짐).
    let label = locale.get("settings.labs.usageLimitToggle");
    let to = host.clone();
    let switch = ui.settings_switch(&label, handoff_on, Some("settings-usage-limit-handoff"), move |on| set_usage_limit_handoff(&to, on));
    let words = ui.settings_titled(&label, locale.get("settings.labs.usageLimitDescription"));
    rows.add(ui.settings_labeled(words, switch, true));

    if handoff_on {
        rows.add(build_agent_order(host, ui, configured_agents.as_deref()));
    }

    rows.finish()
}

fn base_configured_order(configured: Option<&[String]>) -> Vec<String> {
    match configured {
        Some(list) => {
            let mut out = Vec::new();
            for id in list {
                if USAGE_LIMIT_PROVIDERS.contains(&id.as_str()) && !out.iter().any(|existing| existing == id) {
                    out.push(id.clone());
                }
            }
            out
        }
        None => USAGE_LIMIT_PROVIDERS.iter().map(|id| (*id).to_string()).collect(),
    }
}

/// Toggles `provider` in the saved fallback order while preserving any temporarily unavailable providers already configured.
fn toggle_configured_agent(configured: Option<&[String]>, provider: &str, on: bool) -> Vec<String> {
    let mut next = base_configured_order(configured);
    if on {
        if USAGE_LIMIT_PROVIDERS.contains(&provider) && !next.iter().any(|p| p == provider) {
            next.push(provider.to_string());
        }
    } else {
        next.retain(|p| p != provider);
    }
    next
}

/// Moves a ready `provider` up (`delta = -1`) or down (`delta = 1`) relative to other ready selected providers, without erasing
/// temporarily signed-out providers that sit between them in the saved order.
fn move_ready_agent(configured: Option<&[String]>, ready_providers: &[String], provider: &str, delta: isize) -> Vec<String> {
    let mut next = base_configured_order(configured);
    let ready_positions: Vec<usize> =
        next.iter().enumerate().filter(|(_, p)| ready_providers.iter().any(|r| r == *p)).map(|(idx, _)| idx).collect();
    let Some(pos) = ready_positions.iter().position(|&idx| next[idx] == provider) else {
        return next;
    };
    let Some(target_pos) = pos.checked_add_signed(delta).filter(|&i| i < ready_positions.len()) else {
        return next;
    };
    next.swap(ready_positions[pos], ready_positions[target_pos]);
    next
}

fn build_agent_order(host: &Arc<Host>, ui: &mut Ui, configured: Option<&[String]>) -> El {
    let locale = ui.locale();
    let statuses = crate::accounts::statuses(host);
    let status_of = |id: &str| statuses.iter().find(|s| s.provider == id);
    let is_ready = |id: &str| status_of(id).is_some_and(|s| s.installed && terminal_login::signed_in(s));

    let ready_providers: Vec<String> = USAGE_LIMIT_PROVIDERS.iter().filter(|id| is_ready(id)).map(|id| (*id).to_string()).collect();
    let saved_base = base_configured_order(configured);
    let effective_selected: Vec<String> = saved_base.iter().filter(|id| is_ready(id)).cloned().collect();
    let display = policy::display_order(configured);

    let mut stack = vec![
        crate::settings::sub_heading(ui, locale.get("settings.labs.usageLimitOrderTitle")),
        crate::settings::caption(ui, locale.get("settings.labs.usageLimitOrderHint")),
    ];

    if effective_selected.len() < 2 {
        stack.push(
            ui.settings_text(locale.get("settings.labs.usageLimitNeedsTwo"), TextStyle::size(11.0).ink(Token::WaitText))
                .aid("settings-usage-limit-needs-two"),
        );
    }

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
        let current_configured = configured.map(|c| c.to_vec());
        let checkbox = El::check_box(checked, name)
            .aid(format!("settings-usage-limit-agent-{provider}"))
            .enabled(ready)
            .on_toggle(move |on| toggle_agent(&to, current_configured.as_deref(), &id, on));

        let left = El::stack(false, 2.0, vec![checkbox, status_text]);

        let to_up = host.clone();
        let cfg_up = configured.map(|c| c.to_vec());
        let ready_up = ready_providers.clone();
        let id_up = provider.clone();
        let up_btn = ui
            .settings_push(
                ui.button("↑", move || {
                    move_agent(&to_up, cfg_up.as_deref(), &ready_up, &id_up, -1);
                }),
                ControlSize::Small,
                false,
                false,
            )
            .named(&up_label)
            .aid(format!("settings-usage-limit-up-{provider}"))
            .enabled(ready && selected_pos.is_some_and(|idx| idx > 0));

        let to_down = host.clone();
        let cfg_down = configured.map(|c| c.to_vec());
        let ready_down = ready_providers.clone();
        let id_down = provider.clone();
        let selected_len = effective_selected.len();
        let down_btn = ui
            .settings_push(
                ui.button("↓", move || {
                    move_agent(&to_down, cfg_down.as_deref(), &ready_down, &id_down, 1);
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

fn toggle_agent(host: &Arc<Host>, configured: Option<&[String]>, provider: &str, on: bool) {
    save_agent_order(host, toggle_configured_agent(configured, provider, on));
}

fn move_agent(host: &Arc<Host>, configured: Option<&[String]>, ready_providers: &[String], provider: &str, delta: isize) {
    save_agent_order(host, move_ready_agent(configured, ready_providers, provider, delta));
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

/// MC-204: saved; the next new session an agent pane starts reads it. Turning it on looks the Claude CLI up, so its version is known
/// to the run and to this row.
fn set_pane_code_mode(host: &Arc<Host>, on: bool) {
    let host = host.clone();
    crate::native::act(&host.clone(), async move {
        host.view().update(|state| state.pane_code_mode = Some(on))?;
        if on && let Some(runs) = host.runs() {
            runs.catalog.find("claude").await;
        }
        Ok(())
    });
}

#[cfg(test)]
mod ux_tests {
    use super::*;

    #[test]
    fn toggling_or_reordering_ready_agents_preserves_temporarily_signed_out_agents() {
        let configured = vec!["claude".to_string(), "codex".to_string(), "gemini".to_string()];
        let ready = vec!["claude".to_string(), "gemini".to_string()];

        // Moving Antigravity up while Codex is temporarily signed out swaps Antigravity ahead of Claude without dropping Codex.
        let moved = move_ready_agent(Some(&configured), &ready, "gemini", -1);
        assert_eq!(moved, vec!["gemini", "codex", "claude"]);

        // Moving back down restores original relative order and still preserves Codex.
        let moved_back = move_ready_agent(Some(&moved), &ready, "gemini", 1);
        assert_eq!(moved_back, vec!["claude", "codex", "gemini"]);

        // Out-of-bounds moves at top/bottom are no-ops.
        assert_eq!(move_ready_agent(Some(&configured), &ready, "claude", -1), configured);
        assert_eq!(move_ready_agent(Some(&configured), &ready, "gemini", 1), configured);

        // Unchecking Claude when starting from default (`None`) preserves Codex & Antigravity instead of erasing Codex.
        let toggled_off = toggle_configured_agent(None, "claude", false);
        assert_eq!(toggled_off, vec!["codex", "gemini"]);

        // Re-enabling Claude appends it cleanly without duplicates.
        let toggled_on = toggle_configured_agent(Some(&toggled_off), "claude", true);
        assert_eq!(toggled_on, vec!["codex", "gemini", "claude"]);
    }
}
