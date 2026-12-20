//! Local-only approval and grant management for browser connections.
use super::{caption, sub_heading};
use crate::host::Host;
use mighty_core::model::AppSnapshot;
use mighty_native::kit::{ControlSize, TextStyle};
use mighty_native::ui::{El, Local, Ui};
use mighty_remote::relay::host::{DEFAULT_RELAY, RelayHost};
use mighty_remote::web::{Approval, Scope};
use serde_json::json;
use std::sync::Arc;

/// The account service Mighty Code runs (MC-497). A build may name another with `MIGHTY_WEB_ORIGIN`.
const SERVICE: &str = "https://mightycode.duckdns.org";

/// The address the link field starts with: the build's `MIGHTY_WEB_ORIGIN`, or [`SERVICE`] when the build named none or an empty one.
fn default_origin(built: Option<&'static str>) -> &'static str {
    built.map(str::trim).filter(|origin| !origin.is_empty()).unwrap_or(SERVICE)
}

/// The message key for an address the account client would refuse (`validate_origin` in mighty-remote's web/account.rs): an https
/// origin with a dotted domain and no port or path. `None` for one it takes.
fn origin_problem(text: &str) -> Option<&'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Some("settings.web.originMissing");
    }
    let usable = url::Url::parse(text).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && url.domain().is_some_and(|domain| domain.contains('.'))
            && url.origin().ascii_serialization() == text.trim_end_matches('/')
    });
    (!usable).then_some("settings.web.originInvalid")
}

#[derive(Clone)]
enum Choice {
    Read,
    Execute,
    Respond,
    /// MC-506: the browser may change a pane's model and permission mode.
    Settings,
    Workspace(String),
    Bot(String),
}

impl Choice {
    fn selected(&self, scope: &Scope) -> bool {
        match self {
            Self::Read => scope.read,
            Self::Execute => scope.execute,
            Self::Respond => scope.respond,
            Self::Settings => scope.settings,
            Self::Workspace(id) => scope.workspaces.contains(id),
            Self::Bot(id) => scope.bots.contains(id),
        }
    }
    fn change(&self, scope: &mut Scope, on: bool) {
        let set = |items: &mut Vec<String>, id: &String| {
            items.retain(|value| value != id);
            if on {
                items.push(id.clone());
            }
        };
        match self {
            Self::Read => scope.read = on,
            Self::Execute => scope.execute = on,
            Self::Respond => scope.respond = on,
            Self::Settings => scope.settings = on,
            Self::Workspace(id) => set(&mut scope.workspaces, id),
            Self::Bot(id) => set(&mut scope.bots, id),
        }
    }
}

fn choices(host: &Host, snapshot: &AppSnapshot) -> Vec<(Choice, String)> {
    let mut choices = vec![
        (Choice::Read, host.locale.get("settings.web.read")),
        (Choice::Execute, host.locale.get("settings.web.execute")),
        (Choice::Respond, host.locale.get("settings.web.respond")),
        (Choice::Settings, host.locale.get("settings.web.paneSettings")),
    ];
    for workspace in snapshot.workspaces().iter().filter(|w| w.is_local() && !w.is_bot_home()) {
        choices.push((Choice::Workspace(workspace.id().into()), format!("{} · {}", workspace.name(), workspace.path())));
    }
    for pane in snapshot.bots().filter(|p| snapshot.workspace(p.workspace_id()).is_some_and(|w| w.is_local() && w.is_bot_home())) {
        if let Some(bot) = &pane.bot
            && Scope::allows_agent(pane.provider(), crate::platform::profile().m1_platform)
            && !pane.settings.as_ref().is_some_and(|s| s.permission_mode == "fullAccess")
        {
            choices.push((Choice::Bot(pane.id().into()), format!("@{}", bot.handle)));
        }
    }
    choices
}

pub(crate) fn approval_text(host: &Host, approval: &Approval) -> (String, String) {
    let title = host.locale.get_with("settings.web.approve", &[("computer", &crate::mobile::machine_name())]);
    let selected = choices(host, &host.current())
        .into_iter()
        .filter(|(choice, _)| choice.selected(&approval.scope))
        .map(|(_, words)| format!("• {words}"))
        .collect::<Vec<_>>()
        .join("\n");
    (title, format!("{}\n\n{}\n\n{}", approval.name, selected, host.locale.get("settings.web.verify")))
}

fn permissions(host: &Arc<Host>, ui: &Ui, relay: &Arc<RelayHost>, id: Option<&str>, scope: &Scope) -> El {
    let mut rows = ui.settings_rows();
    for (index, (choice, words)) in choices(host, &host.current()).into_iter().enumerate() {
        let (to, relay, id) = (host.clone(), relay.clone(), id.map(String::from));
        let selected = choice.selected(scope);
        let key = format!("settings-web-{}-{index}", id.as_deref().unwrap_or("new"));
        rows.add(
            El::check_box(selected, ui.settings_text(words.clone(), TextStyle::size(12.0)))
                .named(words)
                .keyed(key.clone())
                .aid(key)
                .on_toggle(move |on| {
                    let (host, relay, id, choice) = (to.clone(), relay.clone(), id.clone(), choice.clone());
                    crate::native::act(&to, async move {
                        let fail = || host.locale.get("settings.web.saveFailed");
                        let web = relay.web().ok_or_else(fail)?;
                        let mut scope = match &id {
                            None => web.access.initial(),
                            Some(id) => web.access.browsers().into_iter().find(|b| b.id == *id).ok_or_else(fail)?.scope,
                        };
                        choice.change(&mut scope, on);
                        web.access.set_scope(id.as_deref(), scope).map_err(|_| fail())?;
                        relay.close_revoked_browsers();
                        crate::mobile::touch(&host);
                        Ok(())
                    });
                }),
        );
    }
    if scope.bots.is_empty() && scope.workspaces.is_empty() {
        rows.add(caption(ui, host.locale.get("settings.web.empty")));
    }
    rows.finish()
}

pub fn page(host: &Arc<Host>, ui: &mut Ui) -> El {
    let l = host.locale;
    let Some(relay) = crate::mobile::relay(host) else {
        return caption(ui, l.get("settings.web.unavailable"));
    };
    let Some(web) = relay.web() else {
        return caption(ui, l.get("settings.web.unavailable"));
    };
    let mut rows = ui.settings_rows();
    let enabled = web.access.enabled();
    let (target, to) = (relay.clone(), host.clone());
    let switch = ui.settings_switch(l.get("settings.web.toggle"), enabled, Some("settings-web-toggle"), move |on| {
        let (relay, host) = (target.clone(), to.clone());
        crate::native::act(&to, async move {
            relay.set_web(on).await.map_err(|_| host.locale.get("settings.web.saveFailed"))?;
            crate::mobile::touch(&host);
            Ok(())
        });
    });
    rows.add(ui.settings_labeled(ui.settings_titled(l.get("settings.web.toggle"), l.get("settings.web.hint")), switch, true));
    let supported = relay.relay_for_push() == DEFAULT_RELAY;
    if !supported {
        rows.add(caption(ui, l.get("settings.web.unavailable")));
    }
    if !enabled {
        return rows.finish();
    }
    if let Some(client) = crate::mobile::ui(host).web_account.get() {
        rows.add(account(host, ui, &relay, client, supported));
    }
    let initial = web.access.initial();
    rows.add(sub_heading(ui, l.get("settings.web.new")));
    rows.add(permissions(host, ui, &relay, None, &initial));
    let copied: Local<Option<bool>> = ui.local("web-pair-copy", || None);
    let (target, to, note) = (relay.clone(), host.clone(), copied.clone());
    let copy = ui
        .button(l.get("settings.web.copy"), move || {
            let Some(code) = target.web().and_then(|s| s.access.issue().ok()) else {
                note.set(Some(false));
                return;
            };
            let data = json!({
                "web":1, "serverId":target.identity().server_id(), "publicKey":target.identity().public_key(),
                "platform":crate::platform::profile().m1_platform, "name":crate::mobile::machine_name(),
                "relay":DEFAULT_RELAY, "code":code.as_str()
            });
            let (note, host) = (note.clone(), to.clone());
            crate::remote::copy_key(&to, data.to_string(), move |ok| {
                note.set(Some(ok));
                crate::mobile::touch(&host);
            });
        })
        .enabled(supported && initial.read)
        .aid("settings-web-copy");
    rows.add(ui.settings_push(copy, ControlSize::Small, false, false));
    rows.add(caption(ui, l.get("settings.web.copyNote")));
    if let Some(ok) = copied.get() {
        rows.add(caption(ui, l.get(if ok { "settings.remote.pairLinkCopied" } else { "settings.remote.pairLinkCopyFailed" })));
    }
    for browser in web.access.browsers() {
        let id = browser.id.clone();
        rows.add(sub_heading(ui, format!("{} · {}", browser.name, id.chars().take(6).collect::<String>())));
        rows.add(permissions(host, ui, &relay, Some(&id), &browser.scope));
        let (to, target) = (host.clone(), relay.clone());
        let revoke = ui.button(l.get("settings.web.revoke"), move || {
            let (host, relay, id) = (to.clone(), target.clone(), id.clone());
            crate::native::act(&to, async move {
                if let Some(web) = relay.web() {
                    web.access.revoke(&id).map_err(|_| host.locale.get("settings.web.saveFailed"))?;
                    relay.close_revoked_browsers();
                    crate::mobile::touch(&host);
                }
                Ok(())
            });
        });
        rows.add(ui.settings_push(revoke, ControlSize::Small, false, true));
    }
    rows.finish()
}

fn account(host: &Arc<Host>, ui: &mut Ui, relay: &Arc<RelayHost>, client: &Arc<mighty_remote::web::AccountClient>, supported: bool) -> El {
    let mut rows = ui.settings_rows();
    let l = host.locale;
    let (to, account) = (host.clone(), client.clone());
    if let Some((origin, blocked)) = client.linked() {
        rows.add(sub_heading(ui, l.get("settings.web.linked")));
        rows.add(caption(ui, format!("{} · {}", origin, client.fingerprint())));
        if blocked {
            rows.add(caption(ui, l.get("settings.web.issuer")));
        } else if crate::mobile::ui(host).web_offline.load(std::sync::atomic::Ordering::Relaxed) {
            rows.add(caption(ui, l.get("settings.web.offline")));
        }
        let target = relay.clone();
        let unlink = ui
            .button(l.get("settings.web.unlink"), move || {
                let (host, account, target) = (to.clone(), account.clone(), target.clone());
                crate::native::act(&to, async move {
                    let result = account.unlink().await;
                    target.close_revoked_browsers();
                    crate::mobile::touch(&host);
                    result.map_err(|_| host.locale.get("settings.web.saveFailed"))
                });
            })
            .aid("settings-web-unlink");
        rows.add(ui.settings_push(unlink, ControlSize::Small, false, true));
    } else if let Some((origin, code)) = client.code() {
        rows.add(sub_heading(ui, origin));
        rows.add(ui.settings_text(code, TextStyle::size(18.0).mono()).aid("settings-web-account-code"));
        rows.add(caption(ui, format!("{} · {}", crate::mobile::machine_name(), client.fingerprint())));
        rows.add(caption(ui, l.get("settings.web.accountHint")));
    } else {
        if let Some(error) = client.link_error() {
            let key = match error {
                mighty_remote::web::Refusal::KeyChanged => "settings.web.issuer",
                mighty_remote::web::Refusal::Timeout => "settings.web.expired",
                _ => "settings.web.saveFailed",
            };
            rows.add(caption(ui, l.get(key)));
        }
        let entry = ui.local("web-origin", || default_origin(option_env!("MIGHTY_WEB_ORIGIN")).to_owned());
        let writing = entry.clone();
        rows.add(
            ui.settings_field(El::text_box(entry.get()), 12.0)
                .placeholder("https://")
                .named(l.get("settings.web.origin"))
                .aid("settings-web-origin")
                .on_text(move |text| writing.set(text)),
        );
        let begin = ui
            .button(l.get("settings.web.account"), move || {
                let (host, account, origin) = (to.clone(), account.clone(), entry.get());
                crate::native::act(&to, async move {
                    if let Some(key) = origin_problem(&origin) {
                        return Err(host.locale.get(key));
                    }
                    let origin = origin.trim();
                    account.begin(origin, &crate::mobile::machine_name(), crate::platform::profile().m1_platform).await.map_err(
                        |refusal| match refusal {
                            mighty_remote::web::Refusal::Timeout | mighty_remote::web::Refusal::Busy => {
                                host.locale.get_with("settings.web.unreachable", &[("origin", origin)])
                            }
                            _ => host.locale.get("settings.web.saveFailed"),
                        },
                    )?;
                    crate::mobile::touch(&host);
                    Ok(())
                });
            })
            .enabled(supported)
            .aid("settings-web-link");
        rows.add(ui.settings_push(begin, ControlSize::Small, true, false));
        rows.add(caption(ui, l.get("settings.web.accountHint")));
    }
    rows.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::locale::Locale;

    /// MC-497: a build that names no service, or an empty one, links to the service Mighty Code runs; a named one wins.
    #[test]
    fn the_link_field_starts_with_the_service_address() {
        assert_eq!(SERVICE, "https://mightycode.duckdns.org");
        assert_eq!(default_origin(None), SERVICE);
        assert_eq!(default_origin(Some("")), SERVICE);
        assert_eq!(default_origin(Some("  ")), SERVICE);
        assert_eq!(default_origin(Some("https://web.example.org")), "https://web.example.org");
        assert_eq!(origin_problem(SERVICE), None, "the built-in address is one the account client takes");
    }

    /// MC-497: an empty or unusable address says what to type, not "check the relay and local storage".
    #[test]
    fn an_empty_or_unusable_address_asks_for_the_service_address() {
        assert_eq!(origin_problem(""), Some("settings.web.originMissing"));
        assert_eq!(origin_problem("   "), Some("settings.web.originMissing"));
        for wrong in [
            "mightycode.duckdns.org",
            "http://mightycode.duckdns.org",
            "https://mightycode.duckdns.org:8443",
            "https://mightycode.duckdns.org/app",
            "https://localhost",
            "https://",
        ] {
            assert_eq!(origin_problem(wrong), Some("settings.web.originInvalid"), "{wrong}");
        }
        assert_eq!(origin_problem(" https://mightycode.duckdns.org/ "), None, "the field is trimmed and a trailing slash is fine");
        for language in ["en", "ko", "ja", "zh"] {
            let l = Locale::new(language);
            for key in ["settings.web.originMissing", "settings.web.originInvalid", "settings.web.unreachable"] {
                let text = l.get(key);
                assert_ne!(text, key, "{language} {key}");
                assert_ne!(text, l.get("settings.web.saveFailed"), "{language} {key}");
            }
        }
    }
}
