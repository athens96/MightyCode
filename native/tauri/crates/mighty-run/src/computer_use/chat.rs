//! MC-400. A bot name is an address assigned to every pane. Only a request from
//! the desktop editor can carry this state. It is never persisted or sent over the wire.
use super::{shared_tab, web_test};
use crate::strings;
use mighty_core::model::{RunSession, Workspace};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComputerTarget {
    Direct,
    Web(String),
    WebTest(String),
    App(String),
    KakaoTalk(String),
}

impl ComputerTarget {
    pub(crate) fn instruction(&self) -> String {
        let (key, subject) = match self {
            Self::Direct => return strings::get("computerUse.start.prompt"),
            Self::WebTest(web) => ("computer.webTest.prompt", web),
            Self::Web(web) => ("jarvis.computer.prompt.web", web),
            Self::App(app) => ("jarvis.computer.prompt.app", app),
            Self::KakaoTalk(room) => ("jarvis.computer.prompt.chat", room),
        };
        strings::get_with(key, &[("subject", &serde_json::json!(subject).to_string())])
    }

    pub(crate) fn label(&self) -> String {
        match self {
            Self::Direct => strings::get("jarvis.computer.title"),
            Self::WebTest(url) => format!("{} · {url}", strings::get("computer.webTest.title")),
            Self::Web(url) => format!("{} · {url}", strings::get("jarvis.computer.web")),
            Self::App(app) => format!("{} · {}", strings::get("jarvis.computer.app"), strings::get(&format!("jarvis.computer.app.{app}"))),
            Self::KakaoTalk(room) => format!("{} · {room}", strings::get("jarvis.computer.chat")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalChat {
    handle: Option<String>,
    /// None for an ordinary local question. Some for a deliberate computer-use submission.
    pub target: Option<ComputerTarget>,
}

pub fn supports_computer_actions(provider: &str, mode: &str) -> bool {
    // Codex acceptEdits cannot request approval for these tools.
    matches!((provider, mode), ("codex", "onRequest" | "fullAccess") | ("claude", "acceptEdits" | "auto" | "fullAccess"))
}

impl LocalChat {
    /// Reject a different room, app or page before a provider can ask to approve it.
    pub(crate) fn permits_call(&self, tool: &str, arguments: &Value) -> bool {
        let spec = &arguments["spec"];
        if !arguments.as_object().is_some_and(|fields| fields.len() == 1)
            || !valid_computer_spec(tool, spec)
            || spec.to_string().len() > 8192
        {
            return false;
        }
        // MC-416: the person shared the tab, and the host asks again before each read; a chat started for one page, app or room
        // does not reach it.
        if tool == shared_tab::TOOL {
            return self.permits(&ComputerTarget::Direct);
        }
        if tool == web_test::TOOL {
            return spec["url"].as_str().and_then(web_test::address).is_some_and(|url| self.permits(&ComputerTarget::WebTest(url.into())));
        }
        if tool == "mighty_browser_research" {
            return spec["url"].as_str().and_then(|s| url::Url::parse(s).ok()).is_some_and(|url| {
                url.scheme() == "https"
                    && url.username().is_empty()
                    && url.password().is_none()
                    && self.permits(&ComputerTarget::Web(url.to_string()))
            });
        }
        if spec["action"] == "apps" {
            return true;
        }
        if let Some(room) = spec["room"].as_str() {
            return self.permits(&ComputerTarget::KakaoTalk(room.into()));
        }
        spec["app"].as_str().is_some_and(|app| self.permits(&ComputerTarget::App(app.into())))
    }

    pub fn permits(&self, action: &ComputerTarget) -> bool {
        self.target.as_ref().is_none_or(|target| matches!(target, ComputerTarget::Direct) || target == action)
    }

    pub fn capture(pane: &RunSession, workspace: &Workspace, target: Option<ComputerTarget>) -> Option<Self> {
        let chat = Self { handle: pane.bot.as_ref().map(|bot| bot.handle.clone()), target };
        chat.matches(pane, workspace).then_some(chat)
    }

    pub fn matches(&self, pane: &RunSession, workspace: &Workspace) -> bool {
        workspace.id() == pane.workspace_id()
            && workspace.remote.is_none()
            && workspace.ssh.is_none()
            && pane.kind() == "claude"
            && pane.parent_session_id.is_none()
            && pane.owner_session_id.is_none()
            && pane.mirror.is_none()
            && pane.compare_member.is_none()
            && pane.ask_target.is_none()
            && !(pane.provider() == "claude" && pane.agent_view_mode.as_deref() == Some("mighty") && pane.mighty_style.is_some())
            && pane.bot.as_ref().map(|bot| &bot.handle) == self.handle.as_ref()
            && pane.bot.as_ref().is_none_or(|bot| !bot.is_asleep() && bot.fallback_origin.is_none())
            && pane.settings.as_ref().is_some_and(|settings| supports_computer_actions(pane.provider(), &settings.permission_mode))
            && pane.continued_from.as_ref().is_none_or(|link| link.handoff.is_none())
            && pane.forked_from.as_ref().is_none_or(|link| !link.pending() && link.handoff.is_none())
    }
}

/// One argument schema for the MCP wire and both providers' approval cards.
/// Target-specific checks (including URL resolution) still run in the host.
pub fn valid_computer_spec(tool: &str, spec: &Value) -> bool {
    if tool == web_test::TOOL {
        return web_test::Plan::parse(spec).is_some();
    }
    if tool == shared_tab::TOOL {
        return shared_tab::Ask::parse(spec).is_some();
    }
    let Some(top) = spec.as_object() else { return false };
    let (required, optional): (&[&str], &[&str]) = match (tool, spec["action"].as_str()) {
        ("mighty_browser_research", _) => (&["url"], &["query"]),
        ("mighty_computer", Some("apps")) => (&["action"], &[]),
        ("mighty_computer", Some("open")) => (&["action", "app"], &[]),
        ("mighty_computer", Some("read")) => (&["action", "app"], &["window", "query"]),
        ("mighty_computer", Some("click")) => (&["action", "app", "element"], &[]),
        ("mighty_computer", Some("type")) => (&["action", "app", "element", "text"], &[]),
        ("mighty_computer", Some("chat_read")) => (&["action", "room"], &["limit"]),
        ("mighty_computer", Some("chat_send")) => (&["action", "room", "text", "receipt"], &[]),
        _ => return false,
    };
    top.keys().all(|k| required.contains(&k.as_str()) || optional.contains(&k.as_str()))
        && required.iter().all(|k| top.contains_key(*k))
        && top.iter().all(|(k, v)| {
            if k == "limit" {
                v.as_u64().is_some_and(|i| (1..=30).contains(&i))
            } else {
                v.as_str().is_some_and(|s| !s.trim().is_empty() && s.len() <= 2048 && !s.chars().any(char::is_control))
            }
        })
}
