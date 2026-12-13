//! MC-364. A dashboard request is a separate editor. Reserve an idle local pane under the view lock,
//! never moving its draft, changing its permissions, dispatching a slash command, or entering the busy queue.

use std::sync::Arc;

use mighty_core::{model::AppSnapshot, wire};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::host::{Host, View};
use crate::panes::{self, DRAFT_LIMIT, PaneUi};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Target {
    pane_id: String,
    workspace_id: String,
    provider: String,
    permission_mode: String,
    bot_handle: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    target: Target,
    text: String,
}

impl Target {
    /// The visible destination must match the live pane. Never resolve a missing id through the active pane.
    fn matches(&self, snapshot: &AppSnapshot) -> bool {
        let Some(pane) = snapshot.session(&self.pane_id) else { return false };
        pane.workspace_id() == self.workspace_id
            && snapshot.workspace(&self.workspace_id).is_some_and(|w| w.remote.is_none() && w.ssh.is_none())
            && pane.kind() == "claude"
            && pane.provider() == self.provider
            && pane.settings.as_ref().is_some_and(|s| s.permission_mode == self.permission_mode)
            && pane.bot.as_ref().map(|bot| &bot.handle) == self.bot_handle.as_ref()
            && pane.bot.as_ref().is_none_or(|bot| snapshot.bots_enabled_on() && !bot.is_asleep() && bot.fallback_origin.is_none())
            && pane.parent_session_id.is_none()
            && pane.owner_session_id.is_none()
            && pane.compare_member.is_none()
            && pane.mirror.is_none()
            && pane.ask_target.is_none()
            && pane.status() != "running"
            && pane.draft.as_deref().is_none_or(str::is_empty)
    }

    fn available(&self, host: &Host, view: &View) -> bool {
        let id = &self.pane_id;
        !view.dialog_open
            && self.matches(&view.snapshot)
            && view.snapshot.session(id).is_some_and(|pane| {
                !pane.body_on_disk
                    && !crate::updates::holds(host, &view.snapshot, pane)
                    && crate::updates::manual_block(host, &view.snapshot, pane).is_none()
            })
            && host.runs().is_some_and(|runs| {
                !runs.service.is_session_running(id)
                    && !runs.service.pending_permissions(id).iter().any(|r| r.state == "pending")
                    && runs.service.antigravity_card(id).is_none()
            })
            && crate::terminal::prompt_input(host, id).is_none()
    }

    /// The selected pane can change during the asynchronous model/approval checks.
    pub(super) fn still_ready(&self, host: &Host, submission: u64) -> bool {
        let view = host.view();
        self.available(host, &view)
            && view.panes.get(&self.pane_id).is_some_and(|ui| ui.submission == submission && ui.view.starting && untouched(ui))
    }
}

fn untouched(ui: &PaneUi) -> bool {
    ui.view.draft.is_empty()
        && ui.view.attachments.is_empty()
        && !ui.view.attachments_loading
        && !ui.view.queue_starting
        && !ui.view.stopping
        && !ui.view.checking_models
        && ui.queue.items().is_empty()
}

fn reserve(ui: &mut PaneUi) -> Option<u64> {
    if ui.view.starting || !untouched(ui) {
        return None;
    }
    ui.view.starting = true;
    ui.submission += 1;
    ui.dirty = true;
    Some(ui.submission)
}

fn parse(args: Value) -> Option<Request> {
    let request = serde_json::from_value::<Request>(args).ok()?;
    let input = request.text.trim();
    (wire::identifier(&request.target.pane_id)
        && wire::identifier(&request.target.workspace_id)
        && !input.is_empty()
        && !input.starts_with('/')
        && !input.contains('\0')
        && request.text.encode_utf16().count() <= DRAFT_LIMIT)
        .then_some(request)
}

pub(super) async fn send(host: Arc<Host>, args: Value) -> Result<Value, String> {
    let blocked = || host.locale.get("jarvis.assistant.blocked");
    let Request { target, text } = parse(args).ok_or_else(blocked)?;
    let id = &target.pane_id;
    if !target.matches(&host.view().snapshot)
        || crate::loops::active_for_pane(&host, id).is_some()
        || crate::automation::fire::open_record_of(&host, id).is_some()
    {
        return Err(blocked());
    }
    crate::bodies::ensure(&host, &[id]);
    let submission = {
        let mut view = host.view();
        if !target.available(&host, &view) {
            return Err(blocked());
        }
        panes::ensure(&mut view, Some(id))?;
        // can_send also requires text in the code editor, which we deliberately leave empty.
        let state = panes::composer_state(&host, &mut view, id).ok_or_else(blocked)?;
        if state.busy
            || state.checking_runtime
            || state.blocked.is_some()
            || state.hold.is_some()
            || state.guided.is_some()
            || !state.queue.held.is_empty()
        {
            return Err(blocked());
        }
        reserve(panes::ui(&mut view, id)?).ok_or_else(blocked)?
    };
    let receipt = super::finish_submit(&host, id, text, vec![], submission, Some(&target)).await?;
    Ok(json!(receipt.outcome == "started"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::attachment::RunAttachment;
    use mighty_core::model::{MirrorReference, PaneBot, RemoteWorkspaceReference, RunSession, Workspace};

    fn request() -> Value {
        json!({"target":{"paneId":"pane","workspaceId":"space","provider":"claude","permissionMode":"manual"},"text":"Status?"})
    }

    fn local() -> AppSnapshot {
        let workspace = Workspace { id: Some("space".into()), ..Default::default() };
        let pane = RunSession { workspace_id: workspace.id.clone(), id: Some("pane".into()), ..Default::default() };
        AppSnapshot {
            workspaces: Some(vec![workspace]),
            sessions: Some(vec![Arc::new(pane)]),
            active_session_id: Some("pane".into()),
            ..Default::default()
        }
    }

    fn pane(snapshot: &mut AppSnapshot) -> &mut RunSession {
        Arc::make_mut(&mut snapshot.sessions_mut()[0])
    }

    #[test]
    fn messages_are_plain_text_with_an_explicit_target() {
        assert!(parse(request()).is_some());
        for text in ["", "  ", "\t/automate once", "/advisor test", "a\0b", &"x".repeat(DRAFT_LIMIT + 1)] {
            let mut value = request();
            value["text"] = json!(text);
            assert!(parse(value).is_none());
        }
        for field in ["paneId", "workspaceId", "provider", "permissionMode"] {
            let mut value = request();
            value["target"].as_object_mut().unwrap().remove(field);
            assert!(parse(value).is_none());
        }
        let mut value = request();
        value["target"]["paneId"] = json!("");
        assert!(parse(value).is_none());
    }

    #[test]
    fn the_target_never_follows_a_changed_pane_or_permissions() {
        let target = parse(request()).unwrap().target;
        assert!(target.matches(&local()));
        for edit in [
            (|s: &mut RunSession| s.id = Some("another".into())) as fn(&mut RunSession),
            |s| s.kind = Some("shell".into()),
            |s| s.workspace_id = Some("another".into()),
            |s| s.provider = Some("codex".into()),
            |s| s.settings.as_mut().unwrap().permission_mode = "fullAccess".into(),
            |s| s.status = Some("running".into()),
            |s| s.draft = Some("keep this".into()),
            |s| s.parent_session_id = Some("parent".into()),
            |s| s.ask_target = Some("another".into()),
            |s| {
                s.mirror = Some(MirrorReference {
                    connection_id: "c".into(),
                    host_session_id: "a".into(),
                    host_workspace_id: "b".into(),
                    host_name: "remote".into(),
                })
            },
        ] {
            let mut snapshot = local();
            edit(pane(&mut snapshot));
            assert!(!target.matches(&snapshot));
        }
        let mut ssh = local();
        ssh.workspaces_mut()[0].ssh = Some(Default::default());
        assert!(!target.matches(&ssh));
        let mut remote = local();
        remote.workspaces_mut()[0].remote = Some(RemoteWorkspaceReference {
            connection_id: Some("c".into()),
            workspace_id: Some("space".into()),
            host_name: None,
            version: 1,
            mirror: false,
        });
        assert!(!target.matches(&remote));
    }

    #[test]
    fn bots_must_match_and_be_enabled_and_awake() {
        let mut target = parse(request()).unwrap().target;
        let mut snapshot = local();
        pane(&mut snapshot).bot = Some(PaneBot { handle: "Ada".into(), ..Default::default() });
        assert!(!target.matches(&snapshot));
        target.bot_handle = Some("Ada".into());
        assert!(target.matches(&snapshot));
        snapshot.bots_enabled = Some(false);
        assert!(!target.matches(&snapshot));
        snapshot.bots_enabled = Some(true);
        pane(&mut snapshot).bot.as_mut().unwrap().asleep = Some(true);
        assert!(!target.matches(&snapshot));
    }

    #[test]
    fn only_one_reservation_and_no_draft_attachment_or_queue_takeover() {
        let mut ui = PaneUi::default();
        ui.view.draft = "do not replace".into();
        assert_eq!(reserve(&mut ui), None);
        assert_eq!(ui.view.draft, "do not replace");
        ui.view.draft.clear();
        ui.view.attachments.push(RunAttachment {
            id: "a".into(),
            name: "input.txt".into(),
            media_type: "text/plain".into(),
            data_base64: "eA==".into(),
        });
        assert_eq!(reserve(&mut ui), None);
        assert_eq!(ui.view.attachments.len(), 1);
        ui.view.attachments.clear();
        ui.view.attachments_loading = true;
        assert_eq!(reserve(&mut ui), None);
        ui.view.attachments_loading = false;
        ui.view.queue_starting = true;
        assert_eq!(reserve(&mut ui), None);
        ui.view.queue_starting = false;
        assert_eq!(reserve(&mut ui), Some(1));
        assert_eq!(reserve(&mut ui), None);
        assert_eq!(ui.submission, 1);
        assert!(ui.queue.items().is_empty() && ui.view.draft.is_empty());
    }
}
