//! The page methods this host implements, each the C# handler's rule (MainWindow.WebShell.cs, MainWindow.WebShell.Shell.cs,
//! MainWindow.Layout.cs, MainWindow.Navigation.cs, MainWindow.Sidebar.cs, MainWindow.SidebarToggle.cs). Every change goes through
//! `View::update` (C# `DesktopService.UpdateAsync`: normalized, then saved); the flush after the call sends it to the page.

use std::sync::Arc;

use mighty_core::add_pane::{save_layout, save_mode, save_selection};
use mighty_core::layout;
use mighty_core::shell::{effective_layout, toggle_disclosure};
use mighty_core::{locale, normalize, wire};
use serde_json::{Value, json};

use crate::frame::{activate_pane, apply_layout_preset, select_session, select_workspace};
use crate::host::{Host, Registry, Reply, View};

pub fn text<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str)
}

/// C# `ArgNumber`: a JSON number.
pub fn number(args: &Value, name: &str) -> Option<f64> {
    args.get(name).filter(|v| v.is_number()).and_then(Value::as_f64)
}

pub fn flag(args: &Value, name: &str) -> bool {
    args.get(name) == Some(&Value::Bool(true))
}

/// C# `ResizeSplit` (and `ResetSplit`, at .5): the split's share saved, the layout made custom.
fn resize_split(view: &mut View, workspace: &str, split: &str, ratio: f64) -> Result<(), String> {
    let current = effective_layout(&view.snapshot, workspace, &mut view.layout_defaults);
    view.update(|state| {
        if let Some(current) = current {
            save_layout(state, workspace, Some(layout::resize(&current, split, ratio)));
            save_mode(state, workspace, "custom");
        }
    })
}

/// C# `DockSession`: a tab of the active workspace moved into a group or beside it, the layout made custom, the tab the active pane.
fn dock_session(view: &mut View, id: &str, workspace: &str, group: &str, edge: &str, index: Option<i64>) -> Result<(), String> {
    let applies = view.snapshot.active_workspace_id.as_deref() == Some(workspace)
        && view.snapshot.sessions().iter().any(|s| s.id() == id && s.workspace_id() == workspace);
    let current = if applies { effective_layout(&view.snapshot, workspace, &mut view.layout_defaults) } else { None };
    let current = current.filter(|node| layout::groups(node).iter().any(|g| g.id() == group));
    view.update(|state| {
        if let Some(current) = current {
            save_layout(state, workspace, Some(layout::move_tab(&current, id, group, edge, index)));
            save_mode(state, workspace, "custom");
            save_selection(state, workspace, id);
            state.active_session_id = Some(id.to_string());
        }
    })
}

/// C# `RenameSupport.Messages` and `IsValid` (RenameSupport.cs): at most 120 text elements and no control character.
fn rename_check(locale: &locale::Locale, text: &str) -> Value {
    let name = text.trim();
    let too_long = wire::text_elements(name, 120).1;
    let control = name.chars().any(|c| (c as u32) < 0x20 || (0x7f..=0x9f).contains(&(c as u32)));
    let mut messages = vec![];
    if too_long {
        messages.push(locale.get("pane.rename.tooLong"));
    }
    if control {
        messages.push(locale.get("pane.rename.noNewlines"));
    }
    json!({"valid": !name.is_empty() && !too_long && !control, "messages": messages})
}

fn change(host: &Host, edit: impl FnOnce(&mut View) -> Result<(), String>) -> Reply {
    edit(&mut host.view()).map(|_| Value::Null)
}

pub fn registry() -> Registry {
    let mut methods = Registry::default();
    // The page holds every catalogue; the host knows what "system" reads on this computer (C# Locale.ChosenLanguage).
    methods.add("getLocale", |host: Arc<Host>, _| async move {
        let preference = host.view().snapshot.language_preference().to_string();
        Ok(json!({"preference": preference, "language": host.locale.language()}))
    });
    methods.add("ready", |host: Arc<Host>, _| async move {
        host.ready();
        Ok(Value::Null)
    });
    methods.add("pageVisibility", |host: Arc<Host>, args| async move {
        host.set_page_hidden(flag(&args, "hidden"));
        Ok(Value::Null)
    });
    methods.add("resyncSnapshot", |host: Arc<Host>, _| async move {
        host.resync();
        Ok(Value::Null)
    });
    // MC-329: older entries of a pane's log window and the whole log's text (log_window.rs).
    crate::log_window::register(&mut methods);
    methods.add("shellState", |host: Arc<Host>, _| async move {
        let mut view = host.view();
        Ok(serde_json::to_value(host.shell_model(&mut view)).unwrap_or(Value::Null))
    });
    methods.add("log", |host: Arc<Host>, args| async move {
        let level = text(&args, "level").unwrap_or("info");
        host.log.line(&format!("web {level}: {}", wire::clean(text(&args, "message").unwrap_or(""), 2048)));
        Ok(Value::Null)
    });
    methods.add("selectSession", |host: Arc<Host>, args| async move {
        let reply = change(&host, |view| match text(&args, "id").filter(|id| wire::identifier(id)) {
            Some(id) => select_session(view, id),
            None => Ok(()),
        })?;
        crate::bodies::ensure_active(&host).await;
        Ok(reply)
    });
    methods.add("activatePane", |host: Arc<Host>, args| async move {
        let reply = change(&host, |view| match text(&args, "id") {
            Some(id) => activate_pane(view, id),
            None => Ok(()),
        })?;
        crate::bodies::ensure_active(&host).await;
        Ok(reply)
    });
    methods.add("selectWorkspace", |host: Arc<Host>, args| async move {
        let reply = change(&host, |view| match text(&args, "id") {
            Some(id) => select_workspace(view, id),
            None => Ok(()),
        })?;
        crate::bodies::ensure_active(&host).await;
        Ok(reply)
    });
    methods.add("setTheme", |host: Arc<Host>, args| async move {
        let theme = if text(&args, "theme") == Some("light") { "light" } else { "dark" };
        change(&host, |view| view.update(|state| state.theme = Some(theme.into())))?;
        // C# `Retheme`: the terminals take their colours again.
        crate::terminal::restyle(&host);
        Ok(Value::Null)
    });
    methods.add("setSidebarCollapsed", |host: Arc<Host>, args| async move {
        let collapsed = flag(&args, "collapsed");
        let reply = change(&host, |view| {
            if view.snapshot.sidebar_collapsed == collapsed { Ok(()) } else { view.update(|state| state.sidebar_collapsed = collapsed) }
        })?;
        crate::menu::sync_sidebar(&host);
        Ok(reply)
    });
    methods.add("setSidebarWidth", |host: Arc<Host>, args| async move {
        change(&host, |view| match number(&args, "width").filter(|w| !w.is_nan()) {
            Some(width) => view.update(|state| state.sidebar_width = width.clamp(normalize::SIDEBAR_MIN, normalize::SIDEBAR_MAX)),
            None => Ok(()),
        })
    });
    methods.add("toggleDisclosure", |host: Arc<Host>, args| async move {
        change(&host, |view| {
            let Some(id) = text(&args, "id") else { return Ok(()) };
            let list = toggle_disclosure(&view.snapshot, id);
            view.update(|state| {
                if let Some(list) = list {
                    state.expanded_workspace_ids = Some(list);
                }
            })
        })
    });
    methods.add("applyLayoutPreset", |host: Arc<Host>, args| async move {
        change(&host, |view| match text(&args, "preset").filter(|p| matches!(*p, "grid" | "columns" | "focus" | "tabs" | "custom")) {
            Some(preset) => apply_layout_preset(view, preset),
            None => Ok(()),
        })
    });
    methods.add("resizeSplit", |host: Arc<Host>, args| async move {
        change(&host, |view| match (text(&args, "workspaceId"), text(&args, "splitId"), number(&args, "ratio").filter(|r| !r.is_nan())) {
            (Some(workspace), Some(split), Some(ratio)) => resize_split(view, workspace, split, layout::clamp_ratio(ratio)),
            _ => Ok(()),
        })
    });
    methods.add("resetSplit", |host: Arc<Host>, args| async move {
        change(&host, |view| match (text(&args, "workspaceId"), text(&args, "splitId")) {
            (Some(workspace), Some(split)) => resize_split(view, workspace, split, 0.5),
            _ => Ok(()),
        })
    });
    methods.add("dockSession", |host: Arc<Host>, args| async move {
        change(&host, |view| {
            let (Some(id), Some(workspace), Some(group)) = (text(&args, "sessionId"), text(&args, "workspaceId"), text(&args, "groupId"))
            else {
                return Ok(());
            };
            let edge = text(&args, "edge").filter(|e| matches!(*e, "left" | "right" | "top" | "bottom")).unwrap_or("center");
            let index = number(&args, "index").filter(|at| *at >= 0.0).map(|at| at as i64);
            dock_session(view, id, workspace, group, edge, index)
        })
    });
    methods.add("showDashboard", |host: Arc<Host>, _| async move {
        host.view().shows_dashboard = true;
        Ok(Value::Null)
    });
    methods.add("hideDashboard", |host: Arc<Host>, _| async move {
        host.view().shows_dashboard = false;
        Ok(Value::Null)
    });
    methods.add("dismissError", |host: Arc<Host>, _| async move {
        host.view().error = None;
        Ok(Value::Null)
    });
    methods.add("renameCheck", |host: Arc<Host>, args| async move { Ok(rename_check(&host.locale, text(&args, "text").unwrap_or(""))) });
    crate::surface::register(&mut methods);
    crate::composer::register(&mut methods);
    crate::cards::register(&mut methods);
    crate::mighty::register(&mut methods);
    crate::page_logs::register(&mut methods);
    crate::terminal::register(&mut methods);
    crate::files::register(&mut methods);
    // 편집기에서 열기 and the review queue (editor.rs, review.rs).
    crate::editor::register(&mut methods);
    crate::review::register(&mut methods);
    crate::history::register(&mut methods);
    crate::conversation_search::register(&mut methods);
    crate::frame::register(&mut methods);
    // A delegated child's card actions (delegation.rs, W7-D).
    methods.add("childAction", crate::delegation::child_action);
    // W8: the connect buttons (remote.rs, W8-D) and the status bar's companion controls (companion.rs, W8-E).
    methods.add("connectRemote", crate::remote::connect_remote);
    methods.add("companionStatus", crate::companion::status);
    methods.add("companionToggle", crate::companion::toggle);
    // W9: each part registers its own page methods (Step 0: none yet, so the page's calls stay on the unimplemented list, README's
    // table and the smoke's `ALLOWED_UNIMPLEMENTED`, until each part answers them): `postponeUpdate`, `restartForUpdate` (app_update.rs,
    // W9-C), `guidedAction` (styles.rs, W9-D), `paneWorktreeStatus`, `paneWorktreeAction`, `paneWorktreeDiff`, `workspaceWorktree`
    // (pane_worktree.rs, W9-I), `serverConnect`, `serverDisconnect` (mirror.rs, W9-J).
    crate::app_update::register(&mut methods);
    crate::styles::register(&mut methods);
    crate::pane_worktree::register(&mut methods);
    crate::disk_cleanup::register(&mut methods);
    crate::worktree_hunks::register(&mut methods);
    crate::fork::register(&mut methods);
    crate::bot::register(&mut methods);
    crate::bot_wizard::register(&mut methods);
    // MC-144: the bot home panel and 모두 멈춤.
    crate::bot_home::register(&mut methods);
    crate::bot_board::register(&mut methods);
    // MC-446/447: a one-time request's card in the bot's chat, its start and its cancel.
    crate::bot_once::register(&mut methods);
    crate::bot_draft::register(&mut methods);
    crate::bot_dry_run::register(&mut methods);
    crate::bot_recipe::register(&mut methods);
    crate::bot_report::register(&mut methods);
    crate::bot_snapshot::register(&mut methods);
    // MC-184: the bot memory panel (USER.md, the tidy, the search).
    crate::bot_memory::register(&mut methods);
    // MC-186: the bots' skills (SKILL.md) and the proposals made from the person's feedback.
    crate::bot_skills::register(&mut methods);
    crate::notices::register(&mut methods);
    crate::event_inbox::register(&mut methods);
    crate::compare::register(&mut methods);
    crate::mirror::register(&mut methods);
    crate::ssh::register(&mut methods);
    crate::sandbox::register(&mut methods);
    // MC-185: the credential vault and the bots' security and health check.
    crate::vault::register(&mut methods);
    crate::bot_doctor::register(&mut methods);
    // W6: the native forms (native.rs) and Settings with the guide (settings/mod.rs).
    crate::native::register(&mut methods);
    crate::settings::register(&mut methods);
    crate::voice::register(&mut methods);
    crate::saved_prompts::register(&mut methods);
    crate::usage_report::register(&mut methods);
    crate::integrations::register(&mut methods);
    crate::jarvis::register(&mut methods);
    crate::git_workbench::register(&mut methods);
    crate::merge_checks::register(&mut methods);
    crate::attention::register(&mut methods);
    crate::repo_tasks::register(&mut methods);
    crate::verify::register(&mut methods);
    crate::loops::register(&mut methods);
    crate::loop_points::register(&mut methods);
    crate::loop_proposals::register(&mut methods);
    crate::preview::register(&mut methods);
    crate::retention_gc::register(&mut methods);
    crate::agent_context::register(&mut methods);
    crate::shared_memory::register(&mut methods);
    crate::perf_meter::register(&mut methods);
    crate::diagnostics::register(&mut methods);
    // W6's other page methods, each the C# handler's guard around its part's seam (setup.rs: W6-B; accounts.rs, usage.rs: W6-C;
    // plugins.rs: W6-D; composer.rs's session info: W6-A).
    methods.add("openSetup", |host: Arc<Host>, _| async move {
        crate::setup::open(&host, None);
        Ok(Value::Null)
    });
    methods.add("openPlugins", |host: Arc<Host>, args| async move {
        // The pane header's plugin button: a Claude or Codex pane's provider, while no sheet is up.
        let provider = {
            let view = host.view();
            let pane = text(&args, "id").and_then(|id| view.snapshot.session(id));
            pane.map(|p| p.provider().to_string()).filter(|p| matches!(p.as_str(), "claude" | "codex") && !view.dialog_open)
        };
        if let Some(provider) = provider {
            crate::plugins::open(&host, &provider).await;
        }
        Ok(Value::Null)
    });
    methods.add("sessionInfo", |host: Arc<Host>, args| async move { crate::composer::session_info(&host, text(&args, "paneId")) });
    methods.add("loginAction", |host: Arc<Host>, args| async move { crate::accounts::login_action(host, args).await });
    methods.add("repoConfigAnswer", |host: Arc<Host>, args| async move { crate::repo_trust::answer(host, args).await });
    methods.add("accountSwitchAction", |host: Arc<Host>, args| async move { crate::account_switch::action(host, args).await });
    methods.add("usageRefresh", |host: Arc<Host>, args| async move {
        crate::usage::refresh(&host, flag(&args, "force"));
        Ok(Value::Null)
    });
    methods.add("usageDirect", |host: Arc<Host>, args| async move {
        crate::usage::direct(&host, flag(&args, "on")).await?;
        Ok(Value::Null)
    });
    methods.add("openUrl", |_host: Arc<Host>, args| async move {
        // C# `openUrl`: an http, https or mailto address, to the user's default handler; anything else does nothing.
        if let Some(url) = text(&args, "url").and_then(openable_url) {
            tauri::async_runtime::spawn_blocking(move || crate::platform::open_url(&url)).await.map_err(|error| error.to_string())??;
        }
        Ok(Value::Null)
    });
    // MC-170: passive macOS Accessibility & Screen Recording status check (never triggers OS permission prompts).
    methods.add("computerUsePermissions", |host: Arc<Host>, args| async move {
        if host.smoke.is_some() {
            return Ok(json!({ "applicable": false, "accessibility": true, "screenRecording": true, "granted": true }));
        }
        let fresh = flag(&args, "fresh");
        let perms = tauri::async_runtime::spawn_blocking(move || crate::platform::computer_use_permissions(fresh))
            .await
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "applicable": perms.applicable,
            "accessibility": perms.accessibility,
            "screenRecording": perms.screen_recording,
            "granted": perms.granted(),
        }))
    });
    // MC-170: user-initiated System Settings opener for Accessibility or Screen Recording (no-op on Windows, skipped in smoke).
    methods.add("openComputerUseSettings", |host: Arc<Host>, args| async move {
        if host.smoke.is_some() {
            return Ok(Value::Null);
        }
        let target = match text(&args, "target") {
            Some("screenRecording") => "screenRecording".to_string(),
            _ => "accessibility".to_string(),
        };
        tauri::async_runtime::spawn_blocking(move || crate::platform::open_computer_use_settings(&target))
            .await
            .map_err(|e| e.to_string())??;
        Ok(Value::Null)
    });
    // MC-172: triggers confirmation dialog + terminal install for default computer-use tools (never silent).
    methods.add("computerUseInstallDefaults", |host: Arc<Host>, _| async move {
        crate::setup::request_computer_use_defaults(&host, false).await?;
        Ok(Value::Null)
    });
    // MC-172: dismisses the one-time existing-user upgrade offer.
    methods.add("dismissComputerUseOffer", |host: Arc<Host>, _| async move {
        crate::setup::dismiss_computer_use_offer(&host);
        Ok(Value::Null)
    });
    methods
}

/// C# `Uri.TryCreate(url, UriKind.Absolute, out var parsed) && parsed.Scheme is "http" or "https" or "mailto"`, handed on as
/// `parsed.AbsoluteUri`: the address parsed, of one of those schemes, as its normalized text (what the shell is given is what was
/// checked). An address holding a control character is refused whole: the parser would drop a tab or a line break inside it, and
/// trim them around it, so the text checked would not be the text written.
pub(crate) fn openable_url(url: &str) -> Option<String> {
    if url.chars().any(char::is_control) {
        return None;
    }
    let parsed = tauri::Url::parse(url).ok()?;
    matches!(parsed.scheme(), "http" | "https" | "mailto").then(|| parsed.as_str().to_string())
}

/// The language "system" reads on this computer: the user's Windows display languages, most preferred first.
pub fn os_languages() -> Vec<String> {
    sys_locale::get_locales().collect()
}

/// The language the page reads (C# `Locale.ChosenLanguage` with the saved preference).
pub fn chosen_language(preference: &str) -> &'static str {
    locale::chosen_language(preference, &os_languages())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C# `openUrl`: http, https and mailto addresses only, handed on normalized; nothing with a control character in it.
    #[test]
    fn only_web_and_mail_addresses_open() {
        assert_eq!(openable_url("https://example.com/a b").as_deref(), Some("https://example.com/a%20b"));
        assert_eq!(openable_url("HTTP://Example.COM").as_deref(), Some("http://example.com/"));
        assert_eq!(openable_url("mailto:someone@example.com").as_deref(), Some("mailto:someone@example.com"));
        for refused in [
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "ms-settings:privacy",
            "C:\\Windows\\notepad.exe",
            "\\\\server\\share",
            "example.com",
            "https://example.com/\nfile:///C:/x",
            "\thttps://example.com",
            "https://example.com/\u{7}",
            "",
        ] {
            assert_eq!(openable_url(refused), None, "{refused:?}");
        }
    }

    /// RenameSupport.cs:23 `Messages` and :14 `IsValid`.
    #[test]
    fn rename_check_follows_rename_support() {
        let en = locale::Locale::new("en");
        assert_eq!(rename_check(&en, "  ok  ")["valid"], json!(true));
        assert_eq!(rename_check(&en, "   ")["valid"], json!(false));
        assert_eq!(rename_check(&en, "   ")["messages"], json!([]));
        let both = rename_check(&en, &format!("{}\nb", "a".repeat(121)));
        assert_eq!(both["messages"], json!([en.get("pane.rename.tooLong"), en.get("pane.rename.noNewlines")]));
    }
}
