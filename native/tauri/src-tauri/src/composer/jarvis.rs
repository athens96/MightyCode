//! MC-364. A dashboard request is a separate editor. Reserve an idle local pane under the view lock,
//! never moving its draft, changing its permissions, dispatching a slash command, or entering the busy queue.

use std::sync::Arc;

use mighty_composer::composer::ComposerState;
use mighty_core::{
    model::{AppSnapshot, RunSession, RunSettings},
    wire,
};
use mighty_run::model::StartRunRequest;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::host::{Host, View};
use crate::panes::{self, DRAFT_LIMIT, PaneUi};

pub(super) mod chat;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Target {
    pane_id: String,
    workspace_id: String,
    provider: String,
    resume_id: Option<String>,
    permission_mode: String,
    #[serde(default)]
    network_access: bool,
    web_search: Option<String>,
    bot_handle: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    target: Target,
    text: String,
}

impl Target {
    fn same_access(&self, settings: &RunSettings) -> bool {
        settings.permission_mode == self.permission_mode
            && settings.network_access == self.network_access
            && settings.web_search == self.web_search.as_deref().unwrap_or("default")
    }

    /// The visible destination must match the live pane. Never resolve a missing id through the active pane.
    fn destination<'a>(&self, snapshot: &'a AppSnapshot) -> Option<&'a RunSession> {
        let pane = snapshot.session(&self.pane_id)?;
        (pane.workspace_id() == self.workspace_id
            && snapshot.workspace(&self.workspace_id).is_some_and(|w| w.remote.is_none() && w.ssh.is_none())
            && pane.kind() == "claude"
            && pane.provider() == self.provider
            && pane.resume_id == self.resume_id
            && pane.settings.as_ref().is_some_and(|s| self.same_access(s))
            && pane.bot.as_ref().map(|bot| &bot.handle) == self.bot_handle.as_ref()
            && pane.bot.as_ref().is_none_or(|bot| snapshot.bots_enabled_on() && !bot.is_asleep() && bot.fallback_origin.is_none())
            && pane.parent_session_id.is_none()
            && pane.owner_session_id.is_none()
            && pane.compare_member.is_none()
            && pane.mirror.is_none()
            && pane.ask_target.is_none())
        .then_some(pane)
    }

    // A code request reserves the editor. A separate Jarvis question needs only the same destination.
    fn matches(&self, snapshot: &AppSnapshot) -> bool {
        self.destination(snapshot).is_some_and(|pane| pane.status() != "running" && pane.draft.as_deref().is_none_or(str::is_empty))
    }

    pub(super) fn matches_request(&self, request: &StartRunRequest) -> bool {
        request.session_id == self.pane_id
            && request.workspace_id == self.workspace_id
            && request.kind == "claude"
            && request.provider == self.provider
            && request.resume_id == self.resume_id
            && request.settings.as_ref().is_some_and(|s| self.same_access(s))
            && request.permission_mode_override.as_deref().is_none_or(|mode| mode == "plan")
    }

    fn unclaimed(&self, host: &Host) -> bool {
        !host.closing()
            && crate::loops::active_for_pane(host, &self.pane_id).is_none()
            && crate::automation::fire::open_record_of(host, &self.pane_id).is_none()
    }

    fn available(&self, host: &Host, view: &mut View, submission: Option<u64>) -> bool {
        let id = &self.pane_id;
        if view.dialog_open
            || !self.matches(&view.snapshot)
            || view.snapshot.session(id).is_none_or(|pane| pane.body_on_disk)
            || host.runs().is_none_or(|runs| {
                runs.service.is_session_running(id)
                    || runs.service.pending_permissions(id).iter().any(|r| r.state == "pending")
                    || runs.service.antigravity_card(id).is_some()
            })
            || crate::terminal::prompt_input(host, id).is_some()
        {
            return false;
        }
        let Some(ui) = view.panes.get_mut(id) else { return false };
        if !reservation_matches(ui, submission) {
            return false;
        }

        // A busy composer hides runtime and settings blocks. Under this same view lock, read its idle
        // rules without our own reservation, then put the reservation back before releasing the lock.
        let starting = std::mem::take(&mut ui.view.starting);
        let state = panes::composer_state(host, view, id);
        let Some(ui) = view.panes.get_mut(id) else { return false };
        ui.view.starting = starting;
        state.as_ref().is_some_and(ready)
    }

    pub(super) fn still_ready(&self, host: &Host, submission: u64) -> bool {
        self.unclaimed(host) && self.available(host, &mut host.view(), Some(submission))
    }
}

fn reservation_matches(ui: &PaneUi, submission: Option<u64>) -> bool {
    untouched(ui) && ui.view.starting == submission.is_some() && submission.is_none_or(|s| s == ui.submission)
}

// can_send also requires text in the code editor, which we deliberately leave empty.
fn ready(state: &ComposerState) -> bool {
    !state.busy
        && !state.checking_runtime
        && !state.checking_models
        && !state.stopping
        && !state.attachments_loading
        && state.blocked.is_none()
        && state.hold.is_none()
        && state.guided.is_none()
        && state.queue.items.is_empty()
        && state.queue.held.is_empty()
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
    if !reservation_matches(ui, None) {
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
    if !target.matches(&host.view().snapshot) {
        return Err(blocked());
    }
    crate::bodies::ensure(&host, &[id]);
    if !target.unclaimed(&host) {
        return Err(blocked());
    }
    let submission = {
        let mut view = host.view();
        panes::ensure(&mut view, Some(id))?;
        if !target.available(&host, &mut view, None) {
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
            |s| s.resume_id = Some("new".into()),
            |s| s.settings.as_mut().unwrap().permission_mode = "fullAccess".into(),
            |s| s.settings.as_mut().unwrap().network_access = true,
            |s| s.settings.as_mut().unwrap().web_search = "live".into(),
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
    fn a_new_conversation_or_changed_launch_permissions_cannot_receive_the_old_request() {
        let mut value = request();
        value["target"]["resumeId"] = json!("first");
        let target = parse(value).unwrap().target;
        let mut snapshot = local();
        assert!(!target.matches(&snapshot));
        pane(&mut snapshot).resume_id = Some("first".into());
        assert!(target.matches(&snapshot));

        let mut launch = StartRunRequest::new("pane", "space", "claude", "Status?");
        launch.settings = pane(&mut snapshot).settings.clone();
        assert!(!target.matches_request(&launch));
        launch.resume_id = Some("first".into());
        assert!(target.matches_request(&launch));
        launch.permission_mode_override = Some("plan".into());
        assert!(target.matches_request(&launch));
        launch.permission_mode_override = Some("fullAccess".into());
        assert!(!target.matches_request(&launch));
        launch.permission_mode_override = None;
        launch.settings.as_mut().unwrap().network_access = true;
        assert!(!target.matches_request(&launch));
        launch.settings.as_mut().unwrap().network_access = false;
        launch.settings.as_mut().unwrap().permission_mode = "fullAccess".into();
        assert!(!target.matches_request(&launch));
        pane(&mut snapshot).resume_id = Some("second".into());
        assert!(!target.matches(&snapshot));
    }

    #[test]
    fn a_stop_a_late_draft_or_lost_reservation_cancels_the_pending_launch() {
        let mut ui = PaneUi::default();
        let submission = reserve(&mut ui);
        assert!(reservation_matches(&ui, submission));
        ui.view.draft = "new editor draft".into();
        assert!(!reservation_matches(&ui, submission));
        ui.view.draft.clear();
        ui.view.starting = false;
        assert!(!reservation_matches(&ui, submission));
        ui.view.starting = true;
        ui.submission += 1;
        assert!(!reservation_matches(&ui, submission));
    }

    #[test]
    fn held_items_and_runtime_changes_are_rechecked_before_launch() {
        use mighty_composer::composer::{ComposerInputs, HeldItem, WindowRules, composer_state};
        use mighty_composer::runtime::{ModelCatalog, ProviderCapabilities, ProviderRuntime};
        use mighty_core::{locale::Locale, time::DateTimeOffset};
        let locale = Locale::new("en");
        let runtime = ProviderRuntime {
            name: "Claude".into(),
            available: true,
            detail: String::new(),
            catalog: ModelCatalog::fallback("claude", &locale),
            capabilities: ProviderCapabilities::fallback("claude"),
        };
        let mut window = WindowRules::default();
        let state = |window: &WindowRules, runtime: Option<&ProviderRuntime>| {
            composer_state(&ComposerInputs {
                locale,
                now: DateTimeOffset::now(),
                pane: &RunSession::default(),
                workspace: None,
                runtime,
                efforts: &[],
                view: &Default::default(),
                window,
            })
        };
        assert!(ready(&state(&window, Some(&runtime))));
        assert!(!ready(&state(&window, None)));
        window.held_items.push(HeldItem { id: "held".into(), text: "deferred message".into() });
        assert!(!ready(&state(&window, Some(&runtime))));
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
