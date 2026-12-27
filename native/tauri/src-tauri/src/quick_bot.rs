//! MC-181: a separate capture window with no access to the main page's host_post channel.
use crate::{AppOrigin, HostNonce, WindowParts, host::AppHandle, host::Host};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const KEY: &str = "CommandOrControl+Shift+B";
const LABEL: &str = "bot-capture";

pub fn shortcut(host: &Host, enabled: Option<bool>) -> Result<Value, String> {
    let shortcuts = host.app.global_shortcut();
    let registered = shortcuts.is_registered(KEY);
    if let Some(on) = enabled
        && on != registered
    {
        if on {
            shortcuts.on_shortcut(KEY, |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    open(app);
                }
            })
        } else {
            shortcuts.unregister(KEY)
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(json!(shortcuts.is_registered(KEY)))
}

pub fn open(app: &AppHandle) {
    let app = app.clone();
    // Creating a WebView2 window synchronously inside a UI event can deadlock.
    tauri::async_runtime::spawn(async move {
        let Some(host) = app.try_state::<Arc<Host>>() else { return };
        if host.closing() || !host.view().snapshot.bots_enabled_on() {
            return;
        }
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            return;
        }
        let parts = app.state::<WindowParts>();
        let origin = AppOrigin(parts.origin_url.clone());
        let title = host.locale.get("bot.quick.title");
        let mut window = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html".into()))
            .initialization_script(parts.nonce_script.clone())
            .initialization_script("window.__MIGHTY_CAPTURE__ = true")
            .data_directory(parts.webview_data.clone())
            .title(title)
            .inner_size(520., 420.)
            .min_inner_size(360., 300.)
            .center()
            .focused(true)
            .disable_drag_drop_handler()
            .on_navigation(move |url| origin.trusts(url))
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
        if let Some(args) = parts.browser_args() {
            window = window.additional_browser_args(&args);
        }
        if let Err(error) = window.build() {
            eprintln!("Quick capture: {error}");
        }
    });
}

#[tauri::command]
pub async fn capture(
    webview: tauri::Webview<crate::host::Shell>,
    nonce: Option<String>,
    action: String,
    args: Value,
) -> Result<Value, String> {
    let app = webview.app_handle();
    if webview.label() != LABEL
        || !webview.url().is_ok_and(|url| app.state::<AppOrigin>().trusts(&url))
        || !app.state::<HostNonce>().accepts(nonce.as_deref())
    {
        return Err("Invalid capture window".into());
    }
    let host = app.state::<Arc<Host>>().inner().clone();
    match action.as_str() {
        "init" => {
            let bots: Vec<_> = mighty_core::shell::sidebar_bots(&host.view().snapshot)
                .into_iter()
                .map(|b| json!({"id":b.id, "handle":b.handle, "asleep":b.asleep}))
                .collect();
            Ok(json!({"bots": bots, "language": host.locale.language()}))
        }
        "shortcut" => shortcut(&host, args["enabled"].as_bool()),
        "send" => crate::composer::quick_send(host, args).await,
        "close" => {
            webview.window().close().map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        _ => Err("Unknown action".into()),
    }
}
