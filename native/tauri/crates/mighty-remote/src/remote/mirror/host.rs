//! The remote mirror on the sharing host (C# `RemoteHostService.Mirror`, `IRemoteMirrorHost`; M/Remote/RemoteHostService.swift
//! `serveMirror`): `GET /v2/mirror[?since=]`, `GET /v2/mirror/sessions/{id}[?bodySince=]` (MC-53),
//! `POST /v2/mirror/sessions/{id}/submit|stop|permission|questions|plan|close`,
//! `POST /v2/mirror/sessions/{id}/queue/{item}/remove|run-now|edit|move` (MC-49) and
//! `POST /v2/mirror/workspaces/{id}/sessions`: the shared workspaces' own agent panes, read and driven as the
//! phone does. A pane of a workspace not shared is unknown here (404), whatever its id. Every request has passed the /v2/ checks (key,
//! version, peer, rate) before it gets here.
//!
//! MC-293: the loops of the shared workspaces and their bots, which run here and are only watched and steered from the client:
//! `GET /v2/mirror/loops`, `GET /v2/mirror/loops/{id}/rounds`, `POST /v2/mirror/workspaces/{id}/loops/draft|start`,
//! `POST /v2/mirror/loops/{id}/pause|resume|stop|note|merge|forget` and `POST /v2/mirror/bots/ask`. A loop runs any command its
//! criteria name and a bot's request runs with the bot's own permission, so all of them answer only while this computer lets others
//! run with full access (the SSH tunnel always does: its person is this computer's own user); otherwise 403 with words that say so.
//!
//! MC-492: a send (`submit`) and a bot ask may carry the client's `sendId`; this host says so in its list (`sendOnce: true`). The same
//! send sent again (its answer lost on the way) is answered the first's answer with `repeat: true` and runs nothing again, as the
//! phone's sends ([`crate::send_once`]); a send without one (an older client) is always its own.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use mighty_core::attachment::RunAttachment;
use mighty_core::model::{RequestSource, RequestSourceKind};
use mighty_core::wire;
use mighty_platform::BoxFuture;
use mighty_run::model::StartRunRequest;
use mighty_run::plan_mode::PlanDecision;
use mighty_run::questionnaire::UserQuestionAnswer;
use mighty_run::strings::get;
use serde_json::{Map, Value};

use super::{
    MirrorPane, MirrorPaneInfo, MirrorSummary, QueuePlace, WireMirrorCreate, WireMirrorCreated, WireMirrorDetail, WireMirrorOutcome,
    WireMirrorPermission, WireMirrorQuestions, WireMirrorQueueEdit, WireMirrorState, WireMirrorSubmit, known_provider, protocol, support,
};
use crate::remote::host::{HostFailure, RemoteHost, lock, reply};
use crate::remote::http_server::{HttpRequest, HttpResponse};
use crate::remote::text;
use crate::remote::wire::{RemoteSharedWorkspace, RemoteWireAnswer, RemoteWirePlan, protocol as remote_protocol};

/// A pane's detail through the relay stays under this many bytes of session JSON: one relay frame (1 MiB with its 28-byte seal) less
/// room for the detail's and the reply's envelopes.
pub const RELAY_DETAIL_BYTES: usize = crate::relay::cipher::MAXIMUM_PLAINTEXT - 64 * 1024;

/// What an action on a host pane refused with (C#: the exception's message, answered 409).
pub type Refusal = String;

/// MC-293: what a loop or bot action refused with: the status the phone's handler gave (400, 404, 409, 429…) and its words.
pub type LoopRefusal = (u16, String);

/// MC-293: the most loops one `GET /v2/mirror/loops` lists (the newest first, as the host keeps them).
pub const MAXIMUM_LOOPS: usize = 64;
/// MC-293: a bot ask's prompt, in UTF-8 bytes (a send's bound).
pub const MAXIMUM_PROMPT: usize = protocol::MAXIMUM_TEXT;

fn loops_unavailable() -> LoopRefusal {
    (404, get("remote.mirror.error.unavailable"))
}

/// C# `IRemoteMirrorHost`: this app's panes as a connected client reads and drives them. Only panes of shared workspaces are ever asked
/// for; the host checks that before every call. A refusal an action answers is the host's 409, its words the reason.
pub trait MirrorHost: Send + Sync {
    /// Only the shared workspace set for this request, never the phone's possibly broader grant.
    fn glance(&self, _workspace_ids: HashSet<String>) -> BoxFuture<'_, Option<Value>> {
        Box::pin(async { None })
    }
    /// `SummariesAsync`: every agent pane of these workspaces, in the order the host lists them.
    fn summaries(&self, workspace_ids: HashSet<String>) -> BoxFuture<'_, Vec<MirrorSummary>>;
    /// `DetailAsync`: one pane in full with its revision; None when it is gone or not in these workspaces.
    fn detail(&self, session_id: String, workspace_ids: HashSet<String>) -> BoxFuture<'_, Option<MirrorPane>>;
    /// `PaneInfoAsync`: which workspace an agent pane of this app is in; None when there is no such agent pane.
    fn pane_info(&self, session_id: String) -> BoxFuture<'_, Option<MirrorPaneInfo>>;
    /// `SubmitAsync`: a request into the host pane, as the phone's send: `started`, `steered` or `queued`. `source`: the computer.
    fn submit(
        &self,
        session_id: String,
        text: String,
        attachments: Vec<RunAttachment>,
        source: RequestSource,
    ) -> BoxFuture<'_, Result<String, Refusal>>;
    fn stop(&self, session_id: String) -> BoxFuture<'_, Result<(), Refusal>>;
    fn permission(
        &self,
        session_id: String,
        request_id: String,
        run_id: String,
        allow: bool,
        always: bool,
    ) -> BoxFuture<'_, Result<(), Refusal>>;
    fn answers(
        &self,
        session_id: String,
        request_id: String,
        run_id: String,
        answers: IndexMap<String, UserQuestionAnswer>,
    ) -> BoxFuture<'_, Result<(), Refusal>>;
    fn plan(&self, session_id: String, request_id: String, run_id: String, decision: PlanDecision) -> BoxFuture<'_, Result<(), Refusal>>;
    /// `CreateSessionAsync`: a new agent pane in a shared workspace (the workspace's worktree mode decides without asking); its id.
    fn create_session(&self, workspace_id: String, provider: String) -> BoxFuture<'_, Result<String, Refusal>>;
    fn close(&self, session_id: String) -> BoxFuture<'_, Result<(), Refusal>>;
    /// MC-49: a queued request taken out of the host pane's queue, as the phone's `queue/{item}/remove`. A host that does not take it
    /// refuses it (and leaves `queueActions` out of its details, so a client never offers it).
    fn queue_remove(&self, session_id: String, item_id: String) -> BoxFuture<'_, Result<(), Refusal>> {
        let _ = (session_id, item_id);
        Box::pin(async { Err(get("remote.mirror.error.unavailable")) })
    }
    /// MC-49: a queued request's words changed, as the phone's `queue/{item}/edit`.
    fn queue_edit(&self, session_id: String, item_id: String, text: String) -> BoxFuture<'_, Result<(), Refusal>> {
        let _ = (session_id, item_id, text);
        Box::pin(async { Err(get("remote.mirror.error.unavailable")) })
    }
    /// MC-49: a queued request moved in the host pane's queue, as the phone's `queue/{item}/move`.
    fn queue_move(&self, session_id: String, item_id: String, place: QueuePlace) -> BoxFuture<'_, Result<(), Refusal>> {
        let _ = (session_id, item_id, place);
        Box::pin(async { Err(get("remote.mirror.error.unavailable")) })
    }
    /// MC-49: 바로 실행 on a queued request of the host pane, as the phone's `queue/{item}/run-now`: what it did (`here`, `worktree`).
    fn queue_run_now(&self, session_id: String, item_id: String) -> BoxFuture<'_, Result<String, Refusal>> {
        let _ = (session_id, item_id);
        Box::pin(async { Err(get("remote.mirror.error.unavailable")) })
    }
    /// MC-293: the loops of these workspaces as the phone's `GET /m1/loops` gives them (`{ enabled, loops }`); None when this app has
    /// no loops (the routes answer 404 and the list carries no `loops` digest).
    fn loops(&self, workspace_ids: HashSet<String>) -> BoxFuture<'_, Option<Value>> {
        let _ = workspace_ids;
        Box::pin(async { None })
    }
    /// MC-293: a cheap digest of [`MirrorHost::loops`] that moves whenever they change (the list's `loops`).
    fn loops_digest(&self, workspace_ids: HashSet<String>) -> BoxFuture<'_, Option<String>> {
        let _ = workspace_ids;
        Box::pin(async { None })
    }
    /// MC-293: one loop's rounds, as the phone's `GET /m1/loops/{id}/rounds`.
    fn loop_rounds(&self, loop_id: String, workspace_ids: HashSet<String>) -> BoxFuture<'_, Result<Value, LoopRefusal>> {
        let _ = (loop_id, workspace_ids);
        Box::pin(async { Err(loops_unavailable()) })
    }
    /// MC-293: a loop action as the phone's `POST /m1/loops/{id}/{verb}` (`loop_id` empty for `draft` and `start`, whose body names
    /// the workspace), held to these workspaces; its answer.
    fn loop_action(
        &self,
        loop_id: String,
        verb: String,
        body: Map<String, Value>,
        workspace_ids: HashSet<String>,
    ) -> BoxFuture<'_, Result<Value, LoopRefusal>> {
        let _ = (loop_id, verb, body, workspace_ids);
        Box::pin(async { Err(loops_unavailable()) })
    }
    /// MC-293: a request to the bot `bot` names in these workspaces, as another agent's `ask_bot` here (a bot in a loop takes it as a
    /// note); the answer `ask_bot` gives.
    fn ask_bot(&self, bot: String, prompt: String, workspace_ids: HashSet<String>) -> BoxFuture<'_, Result<Value, LoopRefusal>> {
        let _ = (bot, prompt, workspace_ids);
        Box::pin(async { Err(loops_unavailable()) })
    }
}

/// MC-492: a send id as a body carries it: none, or an identifier (anything else refuses the request).
fn send_id_of(value: Option<&Value>) -> Result<Option<String>, HostFailure> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id)) if crate::send_once::valid_send_id(id) => Ok(Some(id.clone())),
        Some(_) => Err(bad_request()),
    }
}

/// MC-293: a loop route's body: one JSON object (the phone's handlers read its members strictly); an empty body is none.
fn loop_body(body: &[u8]) -> Result<Map<String, Value>, crate::remote::wire::BadBody> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Map::new());
    }
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(o)) => Ok(o),
        Ok(Value::Null) => Ok(Map::new()),
        _ => Err(crate::remote::wire::BadBody),
    }
}

/// MC-293: a loop route's answer: the handler's object with the protocol's and the mirror's versions in it.
fn loop_answer(value: Value) -> HttpResponse {
    let mut o = match value {
        Value::Object(o) => o,
        other => {
            let mut o = Map::new();
            o.insert("value".into(), other);
            o
        }
    };
    o.insert("protocol".into(), remote_protocol::VERSION.into());
    o.insert("mirror".into(), protocol::VERSION.into());
    reply(200, &Value::Object(o))
}

fn bad_request() -> HostFailure {
    HostFailure::new(400, get("remote.host.error.badRequest"))
}

fn content_type(request: &HttpRequest) -> &str {
    request.headers.get("content-type").map_or("", |t| t.split(';').next().unwrap_or_default().trim())
}

/// `Body<T>(request)`: JSON only (415), read strictly (400).
fn body<T>(request: &HttpRequest, decode: impl FnOnce(&[u8]) -> Result<T, crate::remote::wire::BadBody>) -> Result<T, HostFailure> {
    if content_type(request) != "application/json" {
        return Err(HostFailure::new(415, get("remote.host.error.jsonOnly")));
    }
    decode(&request.body).map_err(|_| bad_request())
}

/// `?since=` with 0 to 64 lower-case hex digits, the list's one query.
fn since_of(query: &str) -> Option<&str> {
    let value = query.strip_prefix("?since=")?;
    (value.len() <= 64 && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then_some(value)
}

/// MC-53: a detail's one query, `?bodySince=` with the revision of the entry window the client holds (empty: none yet). Some(None)
/// for no query; None for any other query (refused).
fn body_since_of(query: &str) -> Option<Option<Option<&str>>> {
    if query.is_empty() || query == "?" {
        return Some(None);
    }
    let value = query.strip_prefix('?')?.strip_prefix(crate::body_delta::QUERY)?.strip_prefix('=')?;
    crate::body_delta::since_value(value).map(Some)
}

impl RemoteHost {
    /// `SetMirror(value)`: the app's panes a connected client mirrors; None takes them back (the routes answer 404 again).
    pub fn set_mirror(&self, value: Option<Arc<dyn MirrorHost>>) {
        lock(&self.0.gate).mirror = value;
    }

    /// `MirrorRefusal(pane, allowed, windowsHost)`: what a client may not send into, or answer for, a host pane while full access is off: a
    /// pane in full access, and in any mode a pane whose agent nothing confines on this host (`full_access_refusal`'s rules: every agent
    /// but Claude on Windows, and every agent but Claude and Codex on a Mac). None when it may.
    pub fn mirror_refusal(pane: &MirrorPaneInfo, allowed: bool, windows_host: bool) -> Option<String> {
        let request = StartRunRequest {
            settings: Some(mighty_core::model::RunSettings {
                permission_mode: pane.permission_mode.clone(),
                ..mighty_core::model::RunSettings::default()
            }),
            ..StartRunRequest::new(&wire::new_id(), &pane.workspace_id, "claude", "mirror").with_provider(&pane.provider)
        };
        RemoteHost::full_access_refusal(&request, allowed, windows_host)
    }

    /// MC-293: why a connected computer may not drive this computer's loops and bots now: full access off, and not the SSH tunnel
    /// (whose person is this computer's own user, signed in over SSH). None when it may.
    fn loop_refusal(&self) -> Option<HostFailure> {
        let allowed = lock(&self.0.gate).allows_full_access || self.0.tunnel;
        (!allowed).then(|| HostFailure::new(403, get("remote.mirror.error.loopsNeedFullAccess")))
    }

    /// MC-293: the loop and bot routes (see the module's notes).
    async fn serve_loop_route(
        &self,
        host: &Arc<dyn MirrorHost>,
        request: &HttpRequest,
        route: &[&str],
        shared: &HashSet<String>,
        relay: bool,
    ) -> Result<HttpResponse, HostFailure> {
        if let Some(refused) = self.loop_refusal() {
            return Err(refused);
        }
        let refused = |(status, words): LoopRefusal| HostFailure::new(status, words);
        match (request.method.as_str(), route) {
            ("GET", ["loops"]) => {
                let value =
                    host.loops(shared.clone()).await.ok_or_else(|| HostFailure::new(404, get("remote.mirror.error.unavailable")))?;
                let limit = if relay { RELAY_DETAIL_BYTES } else { protocol::MAXIMUM_DETAIL_BYTES };
                Ok(loop_answer(support::fitted_loops(value, MAXIMUM_LOOPS, limit)))
            }
            ("GET", ["loops", id, "rounds"]) if wire::identifier(id) => {
                host.loop_rounds(id.to_string(), shared.clone()).await.map(loop_answer).map_err(refused)
            }
            ("POST", ["loops", id, verb @ ("pause" | "resume" | "stop" | "note" | "merge" | "forget" | "proposal")])
                if wire::identifier(id) =>
            {
                let body = body(request, loop_body)?;
                host.loop_action(id.to_string(), verb.to_string(), body, shared.clone()).await.map(loop_answer).map_err(refused)
            }
            ("POST", ["workspaces", workspace_id, "loops", verb @ ("draft" | "start")]) => {
                if !shared.contains(*workspace_id) {
                    return Err(HostFailure::new(403, get("remote.host.error.notShared")));
                }
                let mut body = body(request, loop_body)?;
                // The workspace is the path's; a body that names another is no request of this route.
                if body.get("workspaceId").is_some_and(|w| w.as_str() != Some(*workspace_id)) {
                    return Err(bad_request());
                }
                body.insert("workspaceId".into(), workspace_id.to_string().into());
                host.loop_action(String::new(), verb.to_string(), body, shared.clone()).await.map(loop_answer).map_err(refused)
            }
            ("POST", ["bots", "ask"]) => {
                let body = body(request, loop_body)?;
                let (Some(bot), Some(prompt)) = (body.get("bot").and_then(Value::as_str), body.get("prompt").and_then(Value::as_str))
                else {
                    return Err(bad_request());
                };
                // MC-492: `sendId` too, from a client this host told it runs one send once.
                let send_id = send_id_of(body.get("sendId"))?;
                if body.len() != 2 + usize::from(body.contains_key("sendId"))
                    || mighty_core::model::PaneBot::handle_of(bot).is_none()
                    || prompt.trim().is_empty()
                    || prompt.len() > MAXIMUM_PROMPT
                    || prompt.contains('\0')
                {
                    return Err(bad_request());
                }
                let target = format!("bot:{}", mighty_core::model::PaneBot::key(bot));
                let words = crate::send_once::fingerprint(prompt, &[]);
                let (bot, prompt, shared, asking) = (bot.to_string(), prompt.to_string(), shared.clone(), host.clone());
                let ask = async move { asking.ask_bot(bot, prompt, shared).await.map_err(refused) };
                // A refusal (an error, or words the bot's host refused it with) is not kept: sent again, it is asked again.
                let kept = |answer: &Result<Value, HostFailure>| answer.as_ref().is_ok_and(|v| v.get("refused").is_none());
                let answer = self.send_once(target, send_id.clone(), words, kept, ask).await?;
                Ok(loop_answer(answer))
            }
            _ => Err(HostFailure::new(404, get("remote.host.error.badPath"))),
        }
    }

    /// MC-492: `send` once per send id (see the module's notes), on a task of its own so a client that goes away midway neither stops
    /// it nor lets the same send run again. Its answer (an object) with `sendId` and, for a send that had already come, `repeat: true`.
    async fn send_once<F>(
        &self,
        target: String,
        send_id: Option<String>,
        words: u64,
        kept: fn(&Result<Value, HostFailure>) -> bool,
        send: F,
    ) -> Result<Value, HostFailure>
    where
        F: std::future::Future<Output = Result<Value, HostFailure>> + Send + 'static,
    {
        use crate::send_once::{Once, once};
        let inner = self.0.clone();
        let id = send_id.clone();
        let task = tokio::spawn(async move { once(&inner.sends, &target, id.as_deref(), words, kept, send).await });
        let ran = task.await.map_err(|_| HostFailure::new(500, get("remote.error.startFailed")))?;
        let (answer, repeat) = match ran {
            Once::Ran(answer) => (answer?, false),
            Once::Repeat(answer) => (answer?, true),
            Once::Conflict => return Err(bad_request()),
            Once::Lost => return Err(HostFailure::new(409, get("remote.error.startFailed"))),
        };
        let mut answer = match answer {
            Value::Object(o) => o,
            other => {
                let mut o = Map::new();
                o.insert("value".into(), other);
                o
            }
        };
        if let Some(id) = send_id {
            answer.insert("sendId".into(), Value::String(id));
            if repeat {
                answer.insert("repeat".into(), Value::Bool(true));
            }
        }
        Ok(Value::Object(answer))
    }

    /// `StillSharing(revision)`: the sharing this request came in on is still the one on (503 otherwise).
    fn still_sharing(&self, revision: u64) -> Result<(), HostFailure> {
        if lock(&self.0.gate).generation != revision {
            return Err(HostFailure::new(503, get("remote.host.error.stopped")));
        }
        Ok(())
    }

    /// `ServeMirrorAsync(request, route, query, revision)`: `route` is the path after `/v2/mirror`; `relay`: a paired computer's request
    /// through the relay, whose answer is one relay frame (a pane's detail is fitted under [`RELAY_DETAIL_BYTES`]).
    pub(crate) async fn serve_mirror(
        &self,
        request: &HttpRequest,
        route: &[&str],
        query: &str,
        revision: u64,
        relay: bool,
    ) -> Result<HttpResponse, HostFailure> {
        let host = lock(&self.0.gate).mirror.clone().ok_or_else(|| HostFailure::new(404, get("remote.mirror.error.unavailable")))?;
        let workspaces = self.shared_workspaces();
        let shared: HashSet<String> = workspaces.iter().map(|w| w.id().to_string()).collect();
        self.still_sharing(revision)?;
        if request.method == "GET" && route.is_empty() {
            let since = if query.is_empty() { None } else { Some(since_of(query).ok_or_else(bad_request)?.to_string()) };
            let sessions: Vec<MirrorSummary> = host
                .summaries(shared.clone())
                .await
                .into_iter()
                .filter(|s| shared.contains(&s.workspace_id))
                .take(protocol::MAXIMUM_SESSIONS)
                .collect();
            let listed: Vec<RemoteSharedWorkspace> = workspaces
                .iter()
                .map(|w| RemoteSharedWorkspace { id: w.id().into(), name: w.name().into(), path: w.path().into() })
                .collect();
            // MC-293: the loops' digest; to a computer that may not see them a fixed word, so the switch moves the list too.
            let loops = match host.loops_digest(shared.clone()).await {
                Some(digest) if self.loop_refusal().is_none() => Some(digest),
                Some(_) => Some("off".to_string()),
                None => None,
            };
            let current = support::with_loops(support::state_revision(&listed, &sessions), loops.as_deref());
            let glance = if shared.is_empty() { None } else { host.glance(shared).await };
            let current = support::with_glance(current, glance.as_ref());
            self.still_sharing(revision)?;
            let name = text::cut(&self.0.options.host_name, 120);
            let host_name = if name.is_empty() { "Windows".to_string() } else { name };
            let unchanged = since.as_deref() == Some(current.as_str());
            let state = WireMirrorState {
                protocol: remote_protocol::VERSION,
                mirror: protocol::VERSION,
                host_name,
                revision: current,
                workspaces: if unchanged { vec![] } else { listed },
                sessions: if unchanged { vec![] } else { sessions },
                unchanged: unchanged.then_some(true),
                loops,
                glance: if unchanged { None } else { glance },
                // MC-492: a send and a bot ask may carry a send id here.
                send_once: Some(true),
            };
            return Ok(reply(200, &state.to_value()));
        }
        if matches!(route, ["loops", ..] | ["bots", "ask"] | ["workspaces", _, "loops", _]) {
            // No query on these routes (a bare "?" is none, as on every mirror route).
            if !(query.is_empty() || query == "?") {
                return Err(HostFailure::new(400, get("remote.host.error.badPath")));
            }
            let answer = self.serve_loop_route(&host, request, route, &shared, relay).await;
            self.still_sharing(revision)?;
            return answer;
        }
        // No query on any mirror route but the list's (a bare "?" is none, as the Mac reads it) and a detail's `bodySince` (MC-53).
        let detail_get = request.method == "GET" && route.len() == 2;
        let body_since = match body_since_of(query) {
            Some(None) => None,
            Some(Some(since)) if detail_get => Some(since),
            _ => return Err(HostFailure::new(400, get("remote.host.error.badPath"))),
        };
        if request.method == "POST"
            && let ["workspaces", workspace_id, "sessions"] = route
        {
            if !shared.contains(*workspace_id) {
                return Err(HostFailure::new(403, get("remote.host.error.notShared")));
            }
            let create = body(request, WireMirrorCreate::decode)?;
            if !known_provider(&create.provider) {
                return Err(bad_request());
            }
            let id =
                host.create_session(workspace_id.to_string(), create.provider).await.map_err(|refusal| HostFailure::new(409, refusal))?;
            return Ok(reply(201, &WireMirrorCreated { protocol: remote_protocol::VERSION, session_id: id }.to_value()));
        }
        let pane = match route {
            ["sessions", id, ..] if wire::identifier(id) => host.pane_info(id.to_string()).await,
            _ => None,
        };
        let Some(pane) = pane.filter(|p| shared.contains(&p.workspace_id)) else {
            return Err(HostFailure::new(404, get("remote.error.paneNotFound")));
        };
        let id = route[1].to_string();
        if detail_get {
            let detail = host.detail(id.clone(), shared).await.ok_or_else(|| HostFailure::new(404, get("remote.error.paneNotFound")))?;
            self.still_sharing(revision)?;
            // Through the relay the answer is one frame: the oldest entries go first, as the 1.5 MiB fitting does (the revision stays the
            // pane's, so a client polls it as before).
            let mut session = if relay { support::fitted(detail.session, RELAY_DETAIL_BYTES) } else { detail.session };
            // MC-53: every detail marks its entry window (an older client reads past `body`); a client that names the window it holds
            // gets only the entries changed since, when the host still knows that window.
            let answer = self.0.bodies.answer(&id, &session.logs, body_since.flatten());
            if body_since.is_some()
                && let Some(entries) = answer.entries
            {
                session.logs = entries;
            }
            let wire = WireMirrorDetail {
                protocol: remote_protocol::VERSION,
                mirror: protocol::VERSION,
                revision: detail.revision,
                session: support::write(&session),
                body: Some(answer.mark),
            };
            return Ok(reply(200, &wire.to_value()));
        }
        let allowed = lock(&self.0.gate).allows_full_access;
        let refused = RemoteHost::mirror_refusal(&pane, allowed, self.0.options.windows_host);
        // What the app refuses (settled, gone, busy, not its kind) is a conflict, its message the reason, as on the Mac.
        let conflict = |refusal: Refusal| HostFailure::new(409, refusal);
        // MC-49: `queue/{item}/remove|run-now|edit|move`, the phone's queue actions. 바로 실행 starts the request and an edit changes what
        // runs next, so both wait for the same switch as a send; a removal or a move runs nothing new.
        if request.method == "POST"
            && let [_, _, "queue", item, action @ ("remove" | "run-now" | "edit" | "move")] = route
        {
            if !wire::identifier(item) {
                return Err(HostFailure::new(404, get("remote.error.queueItemNotFound")));
            }
            let accepted = || Ok(reply(200, &RemoteWireAnswer { protocol: remote_protocol::VERSION, accepted: true }.to_value()));
            match *action {
                "remove" => {
                    host.queue_remove(id, item.to_string()).await.map_err(conflict)?;
                    return accepted();
                }
                // New words for a queued request: they run as soon as the pane's turn ends, so editing is a send and waits for the same
                // switch (a client could otherwise rewrite a request the host's person queued into one that runs unconfined); the words
                // are bounded as a send's. Moving only reorders what was already allowed to run.
                "edit" => {
                    if let Some(refusal) = refused {
                        return Err(HostFailure::new(403, refusal));
                    }
                    let edit = body(request, WireMirrorQueueEdit::decode)?;
                    if edit.text.len() > protocol::MAXIMUM_TEXT || edit.text.contains('\0') {
                        return Err(HostFailure::new(400, get("validation.run.badInput")));
                    }
                    host.queue_edit(id, item.to_string(), edit.text).await.map_err(conflict)?;
                    return accepted();
                }
                "move" => {
                    let place = body(request, QueuePlace::decode)?;
                    host.queue_move(id, item.to_string(), place).await.map_err(conflict)?;
                    return accepted();
                }
                _ => {}
            }
            if let Some(refusal) = refused {
                return Err(HostFailure::new(403, refusal));
            }
            let outcome = host.queue_run_now(id, item.to_string()).await.map_err(conflict)?;
            return Ok(reply(200, &WireMirrorOutcome { protocol: remote_protocol::VERSION, outcome, ..Default::default() }.to_value()));
        }
        if request.method != "POST" || route.len() != 3 {
            return Err(HostFailure::new(404, get("remote.host.error.badPath")));
        }
        match route[2] {
            "submit" => {
                let submit = body(request, WireMirrorSubmit::decode)?;
                let send_id = send_id_of(submit.send_id.clone().map(Value::String).as_ref())?;
                let attachments = submit.attachments.unwrap_or_default();
                if submit.text.len() > protocol::MAXIMUM_TEXT
                    || submit.text.contains('\0')
                    || attachments.len() > mighty_run::attachments::MAXIMUM_COUNT
                    || submit.text.trim().is_empty() && attachments.is_empty()
                {
                    return Err(HostFailure::new(400, get("validation.run.badInput")));
                }
                // The listener read up to 12 MiB for this route; past 512 KiB only a send that brings attachments, as a run's start.
                if request.body.len() > remote_protocol::MAXIMUM_REQUEST_BYTES && attachments.is_empty() {
                    return Err(HostFailure::new(413, get("remote.run.error.tooLarge")));
                }
                let attachments = mighty_run::attachments::validate(Some(&attachments))
                    .map_err(|error| HostFailure::new(400, error.message()))?
                    .unwrap_or_default();
                // A pane in full access (and a pane whose agent nothing confines here) runs only when this computer lets others run
                // with it.
                if let Some(refusal) = refused {
                    return Err(HostFailure::new(403, refusal));
                }
                // MC-492: the same send sent again (its answer lost on the way) is answered, never run twice.
                let words = crate::send_once::with_files(&submit.text, &attachments);
                let (sending, target, answered) = (host.clone(), format!("pane:{id}"), send_id.clone());
                let source = RequestSource::named(RequestSourceKind::Computer, request.from.as_deref().unwrap_or_default());
                let send = async move {
                    let outcome = sending.submit(id, submit.text, attachments, source).await.map_err(conflict)?;
                    let wire = WireMirrorOutcome { protocol: remote_protocol::VERSION, outcome, send_id: answered, repeat: false };
                    Ok(wire.to_value())
                };
                let answer = self.send_once(target, send_id, words, Result::is_ok, send).await?;
                return Ok(reply(200, &answer));
            }
            // As a run's stop and the Mac's, a stop and a close read no body. Neither `stop` nor `close` is gated behind
            // `mirror_refusal`: `allows_full_access` confines starting/continuing unconfined agent execution, whereas stopping or
            // closing an idle/running pane (such as an unconfined Codex pane newly created via `workspaces/{id}/sessions` in C#
            // `RemoteMirrorVerification` / `tests/remote_mirror.rs::a_windows_client_mirrors_a_windows_host`) executes no agent turn.
            "stop" => host.stop(id).await.map_err(conflict)?,
            "close" => host.close(id).await.map_err(conflict)?,
            "permission" => {
                let permission = body(request, WireMirrorPermission::decode)?;
                let always = permission.always == Some(true);
                // "항상 허용" keeps rules on this computer for good: only with its switch on, as a remote run's grant.
                if always && !allowed {
                    return Err(HostFailure::new(403, get("remote.host.error.antigravityAlways")));
                }
                // An allow lets such a pane's tool go on as a send would, so it waits for the same switch; a decline never widens it.
                if permission.allow
                    && let Some(refusal) = refused
                {
                    return Err(HostFailure::new(403, refusal));
                }
                host.permission(id, permission.request_id, permission.run_id, permission.allow, always).await.map_err(conflict)?
            }
            "questions" => {
                let questions = body(request, WireMirrorQuestions::decode)?;
                // An answer, and a plan's decision below, carry the run on as a send does: the same refusal.
                if let Some(refusal) = refused {
                    return Err(HostFailure::new(403, refusal));
                }
                host.answers(id, questions.request_id, questions.run_id, questions.answers).await.map_err(conflict)?
            }
            "plan" => {
                let plan = body(request, RemoteWirePlan::decode)?;
                let decision = plan.decision().ok_or_else(bad_request)?;
                if let Some(refusal) = refused {
                    return Err(HostFailure::new(403, refusal));
                }
                host.plan(id, plan.request_id, plan.run_id, decision).await.map_err(conflict)?
            }
            _ => return Err(HostFailure::new(404, get("remote.host.error.badPath"))),
        }
        Ok(reply(200, &RemoteWireAnswer { protocol: remote_protocol::VERSION, accepted: true }.to_value()))
    }
}
