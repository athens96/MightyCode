//! MC-400. The local editor starts a single interactive turn. A bot name belongs
//! to the pane and says nothing about who supplied this particular request.

use std::sync::Arc;

use mighty_core::{
    model::{AppSnapshot, RunSession, Workspace},
    wire,
};
use mighty_run::{
    computer_use::{ComputerTarget, LocalChat},
    model::StartRunRequest,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Origin, reservation};
use crate::{
    agent_io::computer,
    host::Host,
    panes::{self, DRAFT_LIMIT},
};

/// Ordinary direct messages work too. A name, prompt text or permission mode alone
/// can never turn an automatic, quick-bot or queued submission into a local one.
pub(super) fn apply_origin(
    run: &mut StartRunRequest,
    pane: &RunSession,
    workspace: Option<&Workspace>,
    automatic: bool,
    origin: Origin<'_>,
) {
    let desktop = matches!(origin, Origin::Editor | Origin::Computer(..)) || matches!(origin, Origin::Jarvis(..)) && pane.bot.is_none();
    run.local_computer_actions = if desktop
        && !automatic
        && !run.unattended
        && !run.adopted
        && run.handoff_prefix.is_none()
        && run.permission_mode_override.is_none()
        && !run.input.trim_start().starts_with('/')
    {
        let target = if let Origin::Computer(submission, _) = origin { Some(submission.target.clone()) } else { None };
        workspace.and_then(|w| LocalChat::capture(pane, w, target))
    } else {
        None
    };
    run.unattended |= automatic || (run.local_computer_actions.is_none() && pane.bot.is_some());
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    pane_id: String,
    workspace_id: String,
    provider: String,
    permission_mode: String,
    bot_handle: Option<String>,
    resume_id: Option<String>,
    scenario: String,
    subject: Option<String>,
    text: String,
}

pub(super) struct Submission {
    request: Request,
    target: ComputerTarget,
}

impl Submission {
    fn parse(value: Value) -> Option<Self> {
        let request: Request = serde_json::from_value(value).ok()?;
        let text = request.text.trim();
        if !wire::identifier(&request.pane_id)
            || !wire::identifier(&request.workspace_id)
            || text.is_empty()
            || text.starts_with('/')
            || text.contains('\0')
            || request.text.encode_utf16().count() > DRAFT_LIMIT
        {
            return None;
        }
        let target = computer::target(&request.scenario, request.subject.as_deref())?;
        Some(Self { request, target })
    }

    fn matches(&self, snapshot: &AppSnapshot) -> bool {
        let r = &self.request;
        let Some(workspace) = snapshot.workspace(&r.workspace_id) else { return false };
        let Some(pane) = snapshot.session(&r.pane_id) else { return false };
        pane.status() != "running"
            && pane.provider() == r.provider
            && pane.resume_id.as_deref().filter(|s| !s.is_empty()) == r.resume_id.as_deref()
            && pane.bot.as_ref().map(|b| b.handle.as_str()) == r.bot_handle.as_deref()
            && pane.settings.as_ref().is_some_and(|s| s.permission_mode == r.permission_mode)
            && LocalChat::capture(pane, workspace, None).is_some()
    }

    fn free(&self, host: &Host) -> bool {
        !host.closing()
            && !crate::usage_limit::has_inline_handoff(&self.request.pane_id)
            && !crate::setup::has_automatic_run(host, &self.request.pane_id)
    }

    pub(super) fn still_ready(&self, host: &Host, submission: u64) -> bool {
        if !self.free(host) {
            return false;
        }
        let mut view = host.view();
        self.matches(&view.snapshot) && reservation::available(host, &mut view, &self.request.pane_id, Some(submission))
    }
}

/// A fresh passive probe when the web test form opens or Settings closes.
/// Never send an executable path, a guessed dev URL or an account query to the editor.
pub(super) async fn web_test_status(host: Arc<Host>, args: Value) -> Result<Value, String> {
    let Some(id) = args["paneId"].as_str().filter(|id| wire::identifier(id)) else {
        return Ok(json!({"state":"unavailable"}));
    };
    let Ok(scope) = crate::preview::web_test_scope(&host, id) else {
        return Ok(json!({"state":"unavailable"}));
    };
    if crate::agent_io::io(&host).is_none() {
        return Ok(json!({"state":"unavailable"}));
    }
    let state = crate::setup::web_test::resolve(&host).err().unwrap_or("ready");
    let mut reply = json!({"state":state});
    if let Some(url) = scope.suggestion() {
        reply["url"] = json!(url);
    }
    Ok(reply)
}

pub(super) async fn send(host: Arc<Host>, args: Value) -> Result<Value, String> {
    let blocked = || host.locale.get("computerUse.start.blocked");
    let form = Submission::parse(args).ok_or_else(blocked)?;
    let id = &form.request.pane_id;
    if !form.free(&host) || !form.matches(&host.view().snapshot) {
        return Err(blocked());
    }
    if crate::agent_io::io(&host).is_none() {
        return Err(host.locale.get("computerUse.start.unavailable"));
    }
    if matches!(form.target, ComputerTarget::App(_) | ComputerTarget::KakaoTalk(_)) && !computer::driver_ready() {
        return Err(host.locale.get("computerUse.start.driver"));
    }
    if let ComputerTarget::WebTest(url) = &form.target {
        if crate::setup::web_test::resolve(&host).is_err() {
            return Err(host.locale.get("computer.webTest.install"));
        }
        let scope = crate::preview::web_test_scope(&host, id)?;
        if !scope.allows(url) {
            return Err(host.locale.get("computer.webTest.scope"));
        }
    }
    crate::bodies::ensure(&host, &[id]);
    let submission = {
        let mut view = host.view();
        if !form.matches(&view.snapshot) {
            return Err(blocked());
        }
        panes::ensure(&mut view, Some(id))?;
        // The web editor sends its current value, which can be newer than the debounced draft.
        // Preserve the raw draft on rejection. Never restore the tool instruction as user text.
        let prior = std::mem::take(&mut panes::ui(&mut view, id)?.view.draft);
        if !reservation::available(&host, &mut view, id, None) {
            panes::ui(&mut view, id)?.view.draft = prior;
            return Err(blocked());
        }
        reservation::reserve(panes::ui(&mut view, id)?).ok_or_else(blocked)?
    };
    let receipt =
        super::finish_submit(&host, id, form.request.text.clone(), vec![], submission, Origin::Computer(&form, submission)).await?;
    if receipt.outcome != "started" {
        return Err(blocked());
    }
    Ok(json!({"paneId": id}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::model::{ContinuationLink, ForkedFrom, MirrorReference, RunSettings};

    fn named_chat() -> AppSnapshot {
        let mut state = AppSnapshot {
            workspaces: Some(vec![Workspace { id: Some("w".into()), ..Default::default() }]),
            sessions: Some(vec![Arc::new(RunSession {
                id: Some("p".into()),
                workspace_id: Some("w".into()),
                provider: Some("codex".into()),
                settings: Some(RunSettings { permission_mode: "onRequest".into(), ..Default::default() }),
                ..Default::default()
            })]),
            ..Default::default()
        };
        mighty_core::normalize::name_bots(&mut state, |_| "ko");
        assert_eq!(state.session("p").unwrap().bot.as_ref().unwrap().auto, Some(true));
        state
    }

    fn payload(state: &AppSnapshot) -> Value {
        let bot = state.session("p").unwrap().bot.as_ref().unwrap();
        json!({"paneId":"p","workspaceId":"w","provider":"codex","permissionMode":"onRequest",
            "botHandle":bot.handle,"scenario":"chat","subject":"예제 회의","text":"최근 두 줄 요약"})
    }

    #[test]
    fn the_same_named_chat_distinguishes_editor_from_background_delivery() {
        let state = named_chat();
        let form = Submission::parse(payload(&state)).unwrap();
        assert!(form.matches(&state));
        let pane = state.session("p").unwrap();
        let workspace = state.workspace("w");
        let start = StartRunRequest::new("p", "w", "claude", "최근 두 줄 요약").with_provider("codex");
        for origin in [Origin::Editor, Origin::Computer(&form, 1)] {
            let mut run = start.clone();
            apply_origin(&mut run, pane, workspace, false, origin);
            assert!(!run.unattended);
            let chat = run.local_computer_actions.unwrap();
            assert_eq!(chat.target.is_some(), matches!(origin, Origin::Computer(..)));
            assert!(chat.permits(&ComputerTarget::KakaoTalk("예제 회의".into())));
            if chat.target.is_some() {
                assert!(!chat.permits(&ComputerTarget::KakaoTalk("예제 회의 2".into())));
                assert!(!chat.permits(&ComputerTarget::App("calculator".into())));
                assert!(!chat.permits(&ComputerTarget::Web("https://example.org/".into())));
            }
            for mut other in [
                StartRunRequest { unattended: true, ..start.clone() },
                StartRunRequest { adopted: true, ..start.clone() },
                StartRunRequest { permission_mode_override: Some("plan".into()), ..start.clone() },
                StartRunRequest { handoff_prefix: Some("forwarded".into()), ..start.clone() },
                StartRunRequest { input: " /review".into(), ..start.clone() },
            ] {
                apply_origin(&mut other, pane, workspace, false, origin);
                assert!(other.local_computer_actions.is_none() && other.unattended);
            }
        }
        for (origin, automatic) in
            [(Origin::Direct, false), (Origin::Queue, false), (Origin::Editor, true), (Origin::Computer(&form, 1), true)]
        {
            let mut run = start.clone();
            apply_origin(&mut run, pane, workspace, automatic, origin);
            assert!(run.local_computer_actions.is_none() && run.unattended);
        }
    }

    #[test]
    fn a_stale_or_indirect_chat_cannot_take_the_editors_authority() {
        let base = named_chat();
        let form = Submission::parse(payload(&base)).unwrap();
        let pane = base.session("p").unwrap();
        let workspace = base.workspace("w").unwrap();
        let chat = LocalChat::capture(pane, workspace, Some(form.target.clone())).unwrap();
        let mut state = base.clone();
        state.workspaces.as_mut().unwrap()[0].ssh = Some(Default::default());
        assert!(!form.matches(&state));
        assert!(!chat.matches(pane, state.workspace("w").unwrap()));
        let updates: &[fn(&mut RunSession)] = &[
            |p| p.status = Some("running".into()),
            |p| p.provider = Some("claude".into()),
            |p| p.settings.as_mut().unwrap().permission_mode = "fullAccess".into(),
            |p| p.settings.as_mut().unwrap().permission_mode = "manual".into(),
            |p| p.bot.as_mut().unwrap().handle = "changed".into(),
            |p| p.bot = None,
            |p| p.bot.as_mut().unwrap().asleep = Some(true),
            |p| p.resume_id = Some("changed".into()),
            |p| p.parent_session_id = Some("parent".into()),
            |p| p.owner_session_id = Some("owner".into()),
            |p| p.ask_target = Some("target".into()),
            |p| {
                p.mirror = Some(MirrorReference {
                    connection_id: "c".into(),
                    host_workspace_id: "w".into(),
                    host_session_id: "p".into(),
                    host_name: "host".into(),
                })
            },
            |p| p.continued_from = Some(ContinuationLink { handoff: Some("inherited".into()), ..Default::default() }),
            |p| p.forked_from = Some(ForkedFrom { fork_pending: Some(true), ..Default::default() }),
        ];
        for (i, update) in updates.iter().enumerate() {
            let mut changed = base.clone();
            update(Arc::make_mut(&mut changed.sessions_mut()[0]));
            assert!(!form.matches(&changed), "case {i}");
        }
        assert!(form.matches(&base));
    }

    #[test]
    fn form_accepts_only_the_chosen_app_room_or_public_site_and_no_authority_flags() {
        let state = named_chat();
        for (scenario, subject, valid) in [
            ("direct", Value::Null, true),
            ("direct", json!("room"), false),
            ("test", json!("http://localhost:4173/inbox"), true),
            ("test", json!("http://[::1]:3000"), true),
            ("test", json!("https://example.org"), false),
            ("test", json!("http://127.0.0.1:5173/?access_token=demo"), false),
            ("test", json!(format!("http://localhost:5173/reset/ghp_{}", "x".repeat(36))), false),
            ("test", json!(format!("http://localhost:5173/?q=sk-proj-{}", "x".repeat(36))), false),
            ("test", Value::Null, false),
            ("web", json!("https://example.org"), true),
            ("web", json!("https://127.0.0.1/"), false),
            ("web", json!("http://example.org/"), false),
            ("app", json!("calculator"), true),
            ("app", json!("terminal"), false),
            ("chat", json!("예제 회의"), true),
            ("chat", json!(" 카카오톡"), false),
            ("chat", json!("로그인"), false),
            ("chat", json!("a\nb"), false),
            ("chat", json!("a\u{202e}b"), false),
            ("chat", Value::Null, false),
            ("background", Value::Null, false),
        ] {
            let mut value = payload(&state);
            value["scenario"] = json!(scenario);
            value["subject"] = subject;
            assert_eq!(Submission::parse(value.clone()).is_some(), valid, "{value}");
        }
        for (key, bad) in [
            ("text", json!(" ")),
            ("text", json!(" /run")),
            ("text", json!("a\0b")),
            ("text", json!("a".repeat(DRAFT_LIMIT + 1))),
            ("unattended", json!(false)),
            ("trusted", json!(true)),
            ("paneId", json!("../p")),
        ] {
            let mut value = payload(&state);
            value[key] = bad;
            assert!(Submission::parse(value).is_none(), "{key}");
        }
    }
}
