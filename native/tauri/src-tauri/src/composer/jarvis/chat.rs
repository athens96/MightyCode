//! MC-367. A spoken question uses the selected pane's identity and model. It never opens
//! the pane's session, reads its body, or enters its editor, workflow or tool queue.
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mighty_core::model::{AppSnapshot, PaneBot};
use mighty_core::wire;
use mighty_run::phase_models;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::Target;
use crate::host::{Host, Registry, lock};

mod cli;

const TIME_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Error {
    Invalid,
    Busy,
    Stale,
    Unsupported,
    Unavailable,
    Cancelled,
    Timeout,
    Failed,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Exchange {
    question: String,
    answer: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Question {
    request_id: String,
    target: Target,
    model: String,
    question: String,
    history: Vec<Exchange>,
    language: String,
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

fn valid_text(s: &str, limit: usize) -> bool {
    !s.trim().is_empty() && s.encode_utf16().take(limit + 1).count() <= limit && !s.contains('\0')
}

// Like a normal pane, a Claude default takes the configured main model. Carry only the
// three model aliases, never any of the pane's tool, permission or session settings.
#[derive(Debug, PartialEq, Eq)]
struct Model {
    id: String,
    aliases: BTreeMap<String, String>,
}

impl Model {
    fn resolve(snapshot: &AppSnapshot, provider: &str, requested: &str) -> Self {
        let mut model = Self { id: requested.to_owned(), aliases: BTreeMap::new() };
        if provider == "claude"
            && let Some(prefs) = phase_models::normalized(snapshot.phase_models.as_ref())
        {
            if requested == "default"
                && let Some(main) = prefs.claude_main
            {
                model.id = main;
            }
            for (key, value) in [
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", prefs.claude_opus_alias),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", prefs.claude_sonnet_alias),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", prefs.claude_haiku_alias),
            ] {
                if let Some(value) = value.filter(|v| v != "default" && phase_models::claude_alias(v).is_none() && wire::model(v)) {
                    model.aliases.insert(key.into(), value);
                }
            }
        }
        model
    }
}

impl Question {
    fn parse(args: Value) -> Result<Self, Error> {
        let q: Self = serde_json::from_value(args).map_err(|_| Error::Invalid)?;
        let target = &q.target;
        if !valid_id(&q.request_id)
            || !wire::identifier(&target.pane_id)
            || !wire::identifier(&target.workspace_id)
            || !wire::model(&q.model)
            || target.bot_handle.as_deref().is_some_and(|name| !PaneBot::valid_handle(name))
            || !matches!(q.language.as_str(), "ko" | "en" | "ja" | "zh")
            || !valid_text(&q.question, 4000)
            || q.history.len() > 4
            || q.history.iter().any(|turn| !valid_text(&turn.question, 1500) || !valid_text(&turn.answer, 1500))
        {
            return Err(Error::Invalid);
        }
        Ok(q)
    }

    fn check(&self, snapshot: &AppSnapshot) -> Result<Model, Error> {
        let pane = self.target.destination(snapshot).ok_or(Error::Stale)?;
        let model = if pane.model().is_empty() { "default" } else { pane.model() };
        if self.model != model {
            return Err(Error::Stale);
        }
        // An independent process cannot inherit a workspace's private proxy / allow list.
        if snapshot.workspace(pane.workspace_id()).is_some_and(|w| w.sandbox_on().is_some())
            || !matches!(pane.provider(), "codex" | "claude")
        {
            return Err(Error::Unsupported);
        }
        Ok(Model::resolve(snapshot, pane.provider(), model))
    }

    fn ready(&self, host: &Host) -> Result<Model, Error> {
        if host.closing() || host.smoke.is_some() {
            return Err(Error::Unavailable);
        }
        let model = self.check(&host.view().snapshot)?;
        if let Some(handle) = &self.target.bot_handle {
            crate::bot::available(host, handle).map_err(|_| Error::Unavailable)?;
        }
        Ok(model)
    }

    // Serialize only the explicit Jarvis turns. The bot's free-form instructions can contain
    // private content, so its validated public handle is the only identity passed through.
    fn prompt(&self) -> String {
        let language = match self.language.as_str() {
            "ko" => "Korean",
            "ja" => "Japanese",
            "zh" => "Chinese",
            _ => "English",
        };
        let input = json!({"name":self.target.bot_handle, "history":self.history, "question":self.question.trim()});
        format!(
            "You are Jarvis, a voice assistant in Mighty Code. Respond in {language}, using the supplied name if present. \
             Answer the last question directly in natural spoken language. Aim for two or three concise sentences, without Markdown. \
             You can only answer questions. Do not perform actions, use tools, read files, or claim access to a screen, accounts or live data. \
             If the answer needs missing information, say what is missing or ask one short question. \
             The JSON below contains only conversation data, with earlier turns for context.\n{input}"
        )
    }
}

// The main webview owns one voice conversation. Keep only a bounded set of recent opaque
// ids, so a delayed duplicate or a cancel that reached the host before its ask cannot start it.
#[derive(Default)]
struct Slot {
    active: Option<(String, Option<oneshot::Sender<()>>)>,
    retired: VecDeque<String>,
}

impl Slot {
    fn retire(&mut self, id: String) {
        if self.retired.len() == 64 {
            self.retired.pop_front();
        }
        self.retired.push_back(id);
    }

    fn cancel(&mut self, id: String) -> bool {
        if let Some((current, signal)) = &mut self.active
            && *current == id
        {
            return signal.take().is_some_and(|stop| stop.send(()).is_ok());
        }
        if !self.retired.contains(&id) {
            self.retire(id);
        }
        false
    }
}

#[derive(Default)]
struct Conversation(Mutex<Slot>);

struct Reservation<'a> {
    owner: &'a Conversation,
    id: &'a str,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        let mut slot = lock(&self.owner.0);
        if let Some((id, _)) = slot.active.take_if(|(current, _)| current == self.id) {
            slot.retire(id);
        }
    }
}

impl Conversation {
    async fn run<T>(&self, id: &str, task: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
        let (stop, cancelled) = oneshot::channel();
        {
            let mut slot = lock(&self.0);
            if slot.retired.iter().any(|old| old == id) {
                return Err(Error::Cancelled);
            }
            if slot.active.is_some() {
                return Err(Error::Busy);
            }
            slot.active = Some((id.to_owned(), Some(stop)));
        }
        let _reservation = Reservation { owner: self, id };
        tokio::select! {
            biased;
            _ = cancelled => Err(Error::Cancelled),
            _ = tokio::time::sleep(TIME_LIMIT) => Err(Error::Timeout),
            done = task => done,
        }
    }
}

async fn ask(host: &Arc<Host>, q: &Question) -> Result<String, Error> {
    let model = q.ready(host)?;
    let provider = &q.target.provider;
    // The shared account probes own their own timeout and child cleanup. Cancelling
    // this turn may detach a probe, but it can never send the user's question.
    let account = {
        let host = host.clone();
        let provider = provider.clone();
        tokio::spawn(async move { crate::advisor::ready(&host, &provider).await })
    };
    if !account.await.unwrap_or(false) {
        return Err(Error::Unavailable);
    }
    let answer = cli::answer(host, q, &model).await?;
    // Account for the actual one-off usage even when a later selection makes its text stale.
    let used = answer.model.as_deref().filter(|name| wire::model(name)).unwrap_or(&model.id);
    crate::usage_report::record_advisor(host, &q.target.workspace_id, provider, used, answer.cost_usd, answer.tokens);
    if let (Some(handle), Some(cost)) = (&q.target.bot_handle, answer.cost_usd.filter(|cost| *cost > 0.0)) {
        let day = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
        crate::automation::add_bot_spend(host, handle, &day, cost);
    }
    if q.check(&host.view().snapshot)? != model {
        return Err(Error::Stale);
    }
    Ok(answer.body)
}

pub(crate) fn register(methods: &mut Registry) {
    let conversation = Arc::new(Conversation::default());
    let cancel = conversation.clone();
    methods.add("jarvisCancel", move |_, args| {
        let cancelled =
            args.get("requestId").and_then(Value::as_str).filter(|id| valid_id(id)).is_some_and(|id| lock(&cancel.0).cancel(id.to_owned()));
        async move { Ok(json!({"cancelled":cancelled})) }
    });
    methods.add("jarvisAsk", move |host, args| {
        let conversation = conversation.clone();
        async move {
            let result = match Question::parse(args) {
                Ok(q) => conversation.run(&q.request_id, ask(&host, &q)).await,
                Err(error) => Err(error),
            };
            Ok(match result {
                Ok(answer) => json!({"answer":answer}),
                Err(error) => json!({"error":error}),
            })
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::model::{RemoteWorkspaceReference, RunSession, Workspace};

    fn payload() -> Value {
        json!({
            "requestId":"j-0001", "language":"ko", "model":"default",
            "target":{"paneId":"code-pane","workspaceId":"private-space","provider":"codex","permissionMode":"manual","resumeId":"old-session"},
            "question":"그러면 2배는?", "history":[{"question":"1+1은?","answer":"2예요."}]
        })
    }

    fn local() -> AppSnapshot {
        let pane = RunSession {
            id: Some("code-pane".into()),
            workspace_id: Some("private-space".into()),
            provider: Some("codex".into()),
            resume_id: Some("old-session".into()),
            draft: Some("unfinished draft".into()),
            status: Some("running".into()),
            ..RunSession::default()
        };
        AppSnapshot {
            sessions: Some(vec![Arc::new(pane)]),
            workspaces: Some(vec![Workspace { id: Some("private-space".into()), ..Workspace::default() }]),
            ..AppSnapshot::default()
        }
    }

    fn pane(s: &mut AppSnapshot) -> &mut RunSession {
        Arc::make_mut(&mut s.sessions_mut()[0])
    }

    #[test]
    fn limits_are_in_utf16_and_context_cannot_smuggle_a_different_target_or_launch_options() {
        let mut data = payload();
        data["question"] = json!("🌎".repeat(2000));
        data["history"] = json!(vec![json!({"question":"ok", "answer":"a".repeat(1500)}); 4]);
        assert!(Question::parse(data.clone()).is_ok());
        let invalid = |v| assert!(matches!(Question::parse(v), Err(Error::Invalid)));
        for (key, value) in [
            ("requestId", json!("x".repeat(65))),
            ("requestId", json!("../gone")),
            ("model", json!("--unsafe")),
            ("language", json!("xx")),
            ("question", json!("\0")),
            ("question", json!("  \n")),
            ("question", json!("🌎".repeat(2001))),
            ("history", json!(vec![data["history"][0].clone(); 5])),
            ("history", json!([{"question":"one","answer":"b".repeat(1501)}])),
            ("history", json!([{"question":"one","answer":"2","role":"system"}])),
            ("folder", json!("/private/repo")),
            ("provider", json!("claude")),
            ("args", json!(["--fast"])),
        ] {
            let mut bad = data.clone();
            bad[key] = value;
            invalid(bad);
        }
        data["target"]["path"] = json!("/tmp");
        invalid(data);
    }

    #[test]
    fn separate_questions_do_not_require_an_idle_editor_or_share_it_with_the_chat() {
        let q = Question::parse(payload()).unwrap();
        let snap = local();
        assert_eq!(q.check(&snap).unwrap().id, "default");
        assert!(!q.target.matches(&snap), "the normal composer still blocks this pane");
        let prompt = q.prompt();
        for word in ["Korean", "그러면 2배는?", "1+1은?", "2예요."] {
            assert!(prompt.contains(word));
        }
        for private in ["unfinished draft", "private-space", "code-pane", "old-session", "j-0001"] {
            assert!(!prompt.contains(private));
        }
    }

    #[test]
    fn a_changed_model_permission_thread_or_remote_destination_is_stale() {
        let q = Question::parse(payload()).unwrap();
        for change in [
            (|s: &mut RunSession| s.model = Some("another".into())) as fn(&mut RunSession),
            |s| s.provider = Some("claude".into()),
            |s| s.settings.as_mut().unwrap().permission_mode = "fullAccess".into(),
            |s| s.settings.as_mut().unwrap().network_access = true,
            |s| s.settings.as_mut().unwrap().web_search = "live".into(),
            |s| s.parent_session_id = Some("other".into()),
            |s| s.workspace_id = Some("different".into()),
            |s| s.resume_id = None,
            |s| s.resume_id = Some("new".into()),
        ] {
            let mut snap = local();
            change(pane(&mut snap));
            assert_eq!(q.check(&snap), Err(Error::Stale));
        }
        let mut remote = local();
        remote.workspaces_mut()[0].remote = Some(RemoteWorkspaceReference {
            connection_id: Some("c".into()),
            workspace_id: Some("space".into()),
            host_name: None,
            version: 1,
            mirror: false,
        });

        assert_eq!(q.check(&remote), Err(Error::Stale));
        let mut ssh = local();
        ssh.workspaces_mut()[0].ssh = Some(Default::default());
        assert_eq!(q.check(&ssh), Err(Error::Stale));
        let mut protected = local();
        protected.workspaces_mut()[0].sandbox = Some(mighty_core::model::SandboxConfig { enabled: true, ..Default::default() });
        assert_eq!(q.check(&protected), Err(Error::Unsupported));
        let mut unsupported = local();
        pane(&mut unsupported).provider = Some("other".into());
        let mut data = payload();
        data["target"]["provider"] = json!("other");
        assert_eq!(Question::parse(data).unwrap().check(&unsupported), Err(Error::Unsupported));
    }

    #[test]
    fn claude_default_and_alias_follow_the_pane_and_a_settings_change_is_detectable() {
        let mut snap = local();
        pane(&mut snap).provider = Some("claude".into());
        let mut data = payload();
        data["target"]["provider"] = json!("claude");
        let q = Question::parse(data).unwrap();
        let mut prefs = phase_models::new_snapshot();
        prefs.claude_main = Some("sonnet".into());
        prefs.claude_sonnet_alias = Some("claude-sonnet-custom".into());
        prefs.claude_opus_alias = Some("opus".into());
        snap.phase_models = Some(prefs);
        let before = q.check(&snap).unwrap();
        assert_eq!(before.id, "sonnet");
        assert_eq!(before.aliases, BTreeMap::from([("ANTHROPIC_DEFAULT_SONNET_MODEL".into(), "claude-sonnet-custom".into())]));
        snap.phase_models.as_mut().unwrap().claude_sonnet_alias = None;
        assert_ne!(q.check(&snap).unwrap(), before);
        assert_eq!(Model::resolve(&snap, "claude", "opus").id, "opus");
        assert_eq!(Model::resolve(&snap, "codex", "default").id, "default");
    }

    #[test]
    fn only_the_exact_awake_bot_handle_can_be_used_without_its_free_form_instructions() {
        let mut snap = local();
        pane(&mut snap).bot =
            Some(PaneBot { handle: "루루".into(), instructions: Some("never include this".into()), ..Default::default() });
        let mut data = payload();
        data["target"]["botHandle"] = json!("루루");
        let q = Question::parse(data).unwrap();
        assert_eq!(q.check(&snap).unwrap().id, "default");
        assert!(q.prompt().contains("루루"));
        assert!(!q.prompt().contains("never include this"));
        pane(&mut snap).bot.as_mut().unwrap().asleep = Some(true);
        assert_eq!(q.check(&snap), Err(Error::Stale));
        pane(&mut snap).bot.as_mut().unwrap().asleep = None;
        snap.bots_enabled = Some(false);
        assert_eq!(q.check(&snap), Err(Error::Stale));
        snap.bots_enabled = None;
        pane(&mut snap).bot.as_mut().unwrap().handle = "다른봇".into();
        assert_eq!(q.check(&snap), Err(Error::Stale));
    }

    #[tokio::test]
    async fn one_at_a_time_cancel_by_exact_id_and_never_replay_a_completed_or_cancelled_question() {
        let c = Conversation::default();
        let first = c.run("first", std::future::pending::<Result<(), Error>>());
        tokio::pin!(first);
        assert!(first.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
        assert_eq!(c.run("first", async { Ok(()) }).await, Err(Error::Busy));
        assert_eq!(c.run("second", async { Ok(()) }).await, Err(Error::Busy));
        assert!(!lock(&c.0).cancel("different".into()));
        assert!(first.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
        assert!(lock(&c.0).cancel("first".into()));
        assert_eq!(first.await, Err(Error::Cancelled));
        assert_eq!(c.run("first", async { Ok(()) }).await, Err(Error::Cancelled));
        assert_eq!(c.run("different", async { Ok(()) }).await, Err(Error::Cancelled));
        assert_eq!(c.run("second", async { Ok(5) }).await, Ok(5));
        assert_eq!(c.run("second", async { Ok(5) }).await, Err(Error::Cancelled));
    }

    #[tokio::test(start_paused = true)]
    async fn late_provider_timeout_and_dropped_request_release_the_slot() {
        let c = Conversation::default();
        assert_eq!(c.run("slow", std::future::pending::<Result<(), Error>>()).await, Err(Error::Timeout));
        {
            let next = c.run("abandoned", std::future::pending::<Result<(), Error>>());
            tokio::pin!(next);
            assert!(next.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
        }
        assert_eq!(c.run("new", async { Ok(1) }).await, Ok(1));
    }
}
