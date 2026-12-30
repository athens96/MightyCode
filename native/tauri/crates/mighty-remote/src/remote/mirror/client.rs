//! The remote mirror's requests (C# `RemoteClientService.Mirror`, M/Remote/RemoteClientService.swift `mirror…`): a connected host's shared
//! panes read and driven from here. Each request goes only on a connected connection, after the route through this PC's tunnel is checked
//! (as every request of the client); a 401 (the host shares with a new key now) leaves the connection disconnected, as a run's poll does;
//! any other refusal is the caller's to read (its status and the host's words). An answer that is not the mirror's is
//! [`TransportError::InvalidData`] (C#'s `InvalidDataException`, `remote.mirror.error.badAnswer`).
//!
//! A connection paired through the relay (`remote::paired`) sends the same requests on its relay link instead ([`MirrorTransport`]): no
//! route to check, one frame each way (a send whose attachments do not fit one frame is refused here, before anything is sent), and a
//! final refusal (the pairing no longer opens the host) leaves the connection disconnected as a 401 does.

use std::time::Duration;

use indexmap::IndexMap;
use mighty_core::attachment::RunAttachment;
use mighty_core::wire;
use mighty_run::plan_mode::PlanDecision;
use mighty_run::questionnaire::UserQuestionAnswer;
use mighty_run::strings::{get, get_with};

use super::{
    MirrorPane, MirrorState, QueuePlace, WireMirrorCreate, WireMirrorCreated, WireMirrorDetail, WireMirrorOutcome, WireMirrorPermission,
    WireMirrorQuestions, WireMirrorQueueEdit, WireMirrorState, WireMirrorSubmit, protocol, routes, support,
};
use crate::body_delta::BodyMark;
use crate::remote::client::{ClientError, RemoteClient, lock};
use crate::remote::transport::{self, Method, Request, TransportError};
use crate::remote::wire::{RemoteConnectionStatus, RemoteWirePlan, protocol as remote_protocol, to_bytes};
use serde_json::{Map, Value};

/// Where a mirror request goes: over Tailscale to the host's address with its key, or on the paired connection's relay link.
enum MirrorTransport {
    Http { target: crate::remote::transport::RemoteTarget, key: String, serial: u64, revision: u64 },
    Relay { relay: crate::relay::client::RelayClient, serial: u64, revision: u64 },
}

/// The largest send body through the relay: one frame (1 MiB less its seal) less the request's envelope (`{id, method, path}`).
pub const RELAY_BODY_BYTES: usize = crate::relay::cipher::MAXIMUM_PLAINTEXT - 1024;

/// The relay's send limit as the user reads it ("1 MB": attachments travel base64, so somewhat less of the files themselves).
fn relay_limit_words() -> String {
    format!("{} MB", RELAY_BODY_BYTES.div_ceil(1024 * 1024))
}

fn bad_answer() -> ClientError {
    ClientError::Transport(TransportError::InvalidData(get("remote.mirror.error.badAnswer")))
}

/// `RefusalStatus(error)`: the status a host's refusal carries, when it answered with one that is not a passing busy (429, 503); None for
/// any other failure.
pub fn refusal_status(error: &ClientError) -> Option<u16> {
    match error {
        ClientError::Transport(TransportError::Status(failure)) if !failure.transient() => Some(failure.status),
        _ => None,
    }
}

/// `RemoteTransport.Transient(error)`: worth asking again for a while (the host busy, or the network stumbled).
pub fn transient(error: &ClientError) -> bool {
    matches!(error, ClientError::Transport(e) if e.transient())
}

/// An answer that is not the mirror's (C#'s `InvalidDataException`).
pub fn bad_data(error: &ClientError) -> bool {
    matches!(error, ClientError::Transport(TransportError::InvalidData(_)))
}

/// The path of an action on a host pane; a host id that is no identifier is refused before anything is sent.
fn session_path(host_session_id: &str, action: &str) -> Result<String, ClientError> {
    if !wire::identifier(host_session_id) {
        return Err(ClientError::Message(get("remote.error.paneNotFound")));
    }
    Ok(format!("{}/sessions/{host_session_id}/{action}", routes::PREFIX))
}

/// MC-49: the path of an action on a queued request of a host pane; an item id that is no identifier is refused before anything is sent.
fn queue_path(host_session_id: &str, item_id: &str, action: &str) -> Result<String, ClientError> {
    if !wire::identifier(item_id) {
        return Err(ClientError::Message(get("remote.error.queueItemNotFound")));
    }
    session_path(host_session_id, &format!("queue/{item_id}/{action}"))
}

/// MC-293: the verbs a host loop takes from a connected computer.
pub const LOOP_VERBS: [&str; 7] = ["pause", "resume", "stop", "note", "merge", "forget", "proposal"];

/// MC-293: what a loop action is on: one of the host's loops, or one of its shared workspaces (a draft, a start).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopTarget<'a> {
    Loop(&'a str),
    Workspace(&'a str),
}

/// MC-293: a loop route's answer: an object of this mirror's version that `shaped` takes; anything else is no answer of the mirror.
fn loop_answer(data: &[u8], shaped: impl Fn(&Map<String, Value>) -> bool) -> Result<Value, ClientError> {
    let Ok(Value::Object(mut o)) = serde_json::from_slice::<Value>(data) else { return Err(bad_answer()) };
    let ours = o.get("protocol").and_then(Value::as_i64) == Some(i64::from(remote_protocol::VERSION))
        && o.get("mirror").and_then(Value::as_i64) == Some(i64::from(protocol::VERSION));
    if !ours || !shaped(&o) {
        return Err(bad_answer());
    }
    o.remove("protocol");
    o.remove("mirror");
    Ok(Value::Object(o))
}

impl RemoteClient {
    /// How a connected connection's mirror requests go now; None when it is not connected.
    fn mirror_transport(&self, connection_id: &str) -> Option<MirrorTransport> {
        if let Some((relay, serial, revision)) = self.relay_of(connection_id) {
            return Some(MirrorTransport::Relay { relay, serial, revision });
        }
        let gate = lock(&self.0.gate);
        let entry = gate.connections.get(connection_id).filter(|e| e.info.status == RemoteConnectionStatus::Connected)?;
        match (&entry.target, &entry.key) {
            (Some(target), Some(key)) => {
                Some(MirrorTransport::Http { target: target.clone(), key: key.clone(), serial: entry.serial, revision: entry.revision })
            }
            _ => None,
        }
    }

    /// `MirrorRequestAsync`: one request on a connected connection, after its route is checked (over Tailscale) or on its relay link;
    /// a 401, or a pairing that no longer opens the host, fails the connection.
    async fn mirror_request(
        &self,
        connection_id: &str,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        timeout: Option<Duration>,
    ) -> Result<Vec<u8>, ClientError> {
        if lock(&self.0.gate).closing {
            return Err(ClientError::Message(get("common.appClosing")));
        }
        let (target, key, serial, revision) = match self.mirror_transport(connection_id) {
            Some(MirrorTransport::Http { target, key, serial, revision }) => (target, key, serial, revision),
            Some(MirrorTransport::Relay { relay, serial, revision }) => {
                let verb = if method == Method::Get { "GET" } else { "POST" };
                let answered = relay.request(verb, path, body.as_deref(), timeout.unwrap_or(remote_protocol::REQUEST_TIMEOUT)).await;
                return match answered {
                    Ok(reply) => crate::remote::client::answer(reply).map_err(ClientError::Transport),
                    Err(error) => {
                        // The host no longer takes this pairing (a new key, this computer released): disconnected, as a 401 leaves it.
                        if let crate::relay::client::RequestError::Failure(failure) = &error
                            && failure.is_final()
                        {
                            let words = crate::remote::client::relay_words(failure);
                            self.fail(connection_id, &words, Some((serial, revision))).await;
                        }
                        Err(crate::remote::client::relay_error(error))
                    }
                };
            }
            None => return Err(ClientError::Message(get("remote.run.error.notConnected"))),
        };
        self.ensure_route(connection_id, serial, revision, &target).await?;
        let request = Request { body: body.as_deref(), timeout, ..Request::default() };
        match transport::request(&target, &key, method, path, request).await {
            Ok(data) => Ok(data),
            Err(error) => {
                if error.status() == Some(401) {
                    self.fail(connection_id, error.message(), Some((serial, revision))).await;
                }
                Err(ClientError::Transport(error))
            }
        }
    }

    /// `MirrorStateAsync(connectionId, since)`: the host's shared workspaces and their agent panes (`GET /v2/mirror`); `unchanged` when
    /// `since` is still current. A `since` that is not 0–64 lower-case hex digits is left out.
    pub async fn mirror_state(&self, connection_id: &str, since: Option<&str>) -> Result<MirrorState, ClientError> {
        let since = since.filter(|s| s.len() <= 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        let path = match since {
            Some(since) => format!("{}?since={since}", routes::PREFIX),
            None => routes::PREFIX.to_string(),
        };
        let data = self.mirror_request(connection_id, Method::Get, &path, None, None).await?;
        let state = WireMirrorState::decode(&data).map_err(|_| bad_answer())?;
        if !support::valid_state(&state) || (state.unchanged == Some(true) && since != Some(state.revision.as_str())) {
            return Err(bad_answer());
        }
        Ok(MirrorState {
            host_name: state.host_name,
            revision: state.revision,
            unchanged: state.unchanged == Some(true),
            workspaces: state.workspaces,
            sessions: state.sessions,
            loops: state.loops,
            glance: state.glance,
            send_once: state.send_once == Some(true),
        })
    }

    /// `MirrorDetailAsync(connectionId, hostSessionId)`: one host pane in full (`GET /v2/mirror/sessions/{id}`), in this app's types.
    pub async fn mirror_detail(&self, connection_id: &str, host_session_id: &str) -> Result<MirrorPane, ClientError> {
        Ok(self.mirror_detail_since(connection_id, host_session_id, None).await?.0)
    }

    /// MC-53: one host pane with the mark of its entry window (None from a host before MC-53). `since`: the revision of the window
    /// this computer holds of it (asked only of a host whose details carry marks; any other host refuses the query) — the answer's
    /// `logs` are then only the entries changed since when the mark says `delta`, for [`crate::body_delta::apply`].
    pub async fn mirror_detail_since(
        &self,
        connection_id: &str,
        host_session_id: &str,
        since: Option<&str>,
    ) -> Result<(MirrorPane, Option<BodyMark>), ClientError> {
        if !wire::identifier(host_session_id) {
            return Err(bad_answer());
        }
        let path = match since.filter(|s| crate::body_delta::valid_revision(s)) {
            Some(since) => format!("{}/sessions/{host_session_id}?{}={since}", routes::PREFIX, crate::body_delta::QUERY),
            None => format!("{}/sessions/{host_session_id}", routes::PREFIX),
        };
        let data = self.mirror_request(connection_id, Method::Get, &path, None, None).await?;
        let detail = WireMirrorDetail::decode(&data).map_err(|_| bad_answer())?;
        let session = support::read(&detail.session).ok_or_else(bad_answer)?;
        if !support::valid_detail(&detail, &session, host_session_id) {
            return Err(bad_answer());
        }
        // A delta built on a window this computer did not name is no answer to this request.
        if let Some(mark) = &detail.body
            && mark.since.is_some()
            && mark.since.as_deref() != since
        {
            return Err(bad_answer());
        }
        Ok((MirrorPane { revision: detail.revision, session }, detail.body))
    }

    /// `MirrorSubmitAsync`: a request into the host pane; the host's word for what it did (`started`, `queued`, …; `accepted` when its
    /// answer says none).
    pub async fn mirror_submit(
        &self,
        connection_id: &str,
        host_session_id: &str,
        text: &str,
        attachments: Vec<RunAttachment>,
    ) -> Result<String, ClientError> {
        Ok(self.mirror_submit_once(connection_id, host_session_id, text, attachments, None).await?.outcome)
    }

    /// MC-492: [`Self::mirror_submit`] with the send's own id (`sendId`, only for a host that says `sendOnce`): the same send sent again
    /// answers the first's outcome with `repeat`, and nothing runs again. The host's whole answer.
    pub async fn mirror_submit_once(
        &self,
        connection_id: &str,
        host_session_id: &str,
        text: &str,
        attachments: Vec<RunAttachment>,
        send_id: Option<&str>,
    ) -> Result<WireMirrorOutcome, ClientError> {
        let files = !attachments.is_empty();
        let submit =
            WireMirrorSubmit { text: text.into(), attachments: files.then_some(attachments), send_id: send_id.map(str::to_string) };
        let body = to_bytes(&submit.to_value());
        if body.len() > mighty_run::attachments::MAXIMUM_REQUEST_BYTES || !files && body.len() > remote_protocol::MAXIMUM_REQUEST_BYTES {
            return Err(ClientError::Message(get("remote.run.error.tooLarge")));
        }
        // Through the relay a send is one frame: attachments that do not fit it are refused here with words that say so.
        if self.is_paired(connection_id) && body.len() > RELAY_BODY_BYTES {
            return Err(ClientError::Message(if files {
                get_with("remote.relay.error.attachmentsTooLarge", &[("size", &relay_limit_words())])
            } else {
                get("remote.run.error.tooLarge")
            }));
        }
        let timeout = if files { remote_protocol::UPLOAD_TIMEOUT } else { protocol::SEND_TIMEOUT };
        let path = session_path(host_session_id, "submit")?;
        let data = self.mirror_request(connection_id, Method::Post, &path, Some(body), Some(timeout)).await?;
        Ok(WireMirrorOutcome::decode(&data).unwrap_or_else(|_| WireMirrorOutcome {
            outcome: "accepted".into(),
            send_id: send_id.map(str::to_string),
            ..Default::default()
        }))
    }

    /// `MirrorStopAsync`.
    pub async fn mirror_stop(&self, connection_id: &str, host_session_id: &str) -> Result<(), ClientError> {
        let path = session_path(host_session_id, "stop")?;
        self.mirror_request(connection_id, Method::Post, &path, Some(b"{}".to_vec()), None).await.map(|_| ())
    }

    /// MC-49: a queued request taken out of the host pane's queue (`POST …/queue/{item}/remove`).
    pub async fn mirror_queue_remove(&self, connection_id: &str, host_session_id: &str, item_id: &str) -> Result<(), ClientError> {
        let path = queue_path(host_session_id, item_id, "remove")?;
        self.mirror_request(connection_id, Method::Post, &path, Some(b"{}".to_vec()), None).await.map(|_| ())
    }

    /// MC-49: 바로 실행 on a queued request of the host pane (`POST …/queue/{item}/run-now`): what the host did (`here`, `worktree`;
    /// `accepted` when its answer says none).
    pub async fn mirror_queue_run_now(&self, connection_id: &str, host_session_id: &str, item_id: &str) -> Result<String, ClientError> {
        let path = queue_path(host_session_id, item_id, "run-now")?;
        let data = self.mirror_request(connection_id, Method::Post, &path, Some(b"{}".to_vec()), Some(protocol::SEND_TIMEOUT)).await?;
        Ok(WireMirrorOutcome::decode(&data).map(|o| o.outcome).unwrap_or_else(|_| "accepted".into()))
    }

    /// MC-49: a queued request's new words (`POST …/queue/{item}/edit`).
    pub async fn mirror_queue_edit(
        &self,
        connection_id: &str,
        host_session_id: &str,
        item_id: &str,
        text: &str,
    ) -> Result<(), ClientError> {
        let path = queue_path(host_session_id, item_id, "edit")?;
        let body = to_bytes(&WireMirrorQueueEdit { text: text.into() }.to_value());
        if body.len() > remote_protocol::MAXIMUM_REQUEST_BYTES {
            return Err(ClientError::Message(get("remote.run.error.tooLarge")));
        }
        self.mirror_request(connection_id, Method::Post, &path, Some(body), None).await.map(|_| ())
    }

    /// MC-49: a queued request's new place (`POST …/queue/{item}/move`).
    pub async fn mirror_queue_move(
        &self,
        connection_id: &str,
        host_session_id: &str,
        item_id: &str,
        place: &QueuePlace,
    ) -> Result<(), ClientError> {
        let path = queue_path(host_session_id, item_id, "move")?;
        self.mirror_request(connection_id, Method::Post, &path, Some(to_bytes(&place.to_value())), None).await.map(|_| ())
    }

    /// `MirrorCloseAsync`.
    pub async fn mirror_close(&self, connection_id: &str, host_session_id: &str) -> Result<(), ClientError> {
        let path = session_path(host_session_id, "close")?;
        self.mirror_request(connection_id, Method::Post, &path, Some(b"{}".to_vec()), None).await.map(|_| ())
    }

    /// `MirrorPermissionAsync`: an answer to a host pane's tool request; `always` (an Antigravity card's 항상 허용) only when set, as the
    /// Mac sends it.
    pub async fn mirror_permission(
        &self,
        connection_id: &str,
        host_session_id: &str,
        request_id: &str,
        run_id: &str,
        allow: bool,
        always: bool,
    ) -> Result<(), ClientError> {
        let path = session_path(host_session_id, "permission")?;
        let body = WireMirrorPermission { request_id: request_id.into(), run_id: run_id.into(), allow, always: always.then_some(true) };
        self.mirror_request(connection_id, Method::Post, &path, Some(to_bytes(&body.to_value())), None).await.map(|_| ())
    }

    /// `MirrorAnswersAsync`.
    pub async fn mirror_answers(
        &self,
        connection_id: &str,
        host_session_id: &str,
        request_id: &str,
        run_id: &str,
        answers: IndexMap<String, UserQuestionAnswer>,
    ) -> Result<(), ClientError> {
        let path = session_path(host_session_id, "questions")?;
        let body = WireMirrorQuestions { request_id: request_id.into(), run_id: run_id.into(), answers };
        self.mirror_request(connection_id, Method::Post, &path, Some(to_bytes(&body.to_value())), None).await.map(|_| ())
    }

    /// `MirrorPlanAsync`: the remote run's plan body.
    pub async fn mirror_plan(
        &self,
        connection_id: &str,
        host_session_id: &str,
        request_id: &str,
        run_id: &str,
        decision: &PlanDecision,
    ) -> Result<(), ClientError> {
        let path = session_path(host_session_id, "plan")?;
        let body = RemoteWirePlan::from(run_id, request_id, decision);
        self.mirror_request(connection_id, Method::Post, &path, Some(to_bytes(&body.to_value())), None).await.map(|_| ())
    }

    /// `MirrorCreateSessionAsync`: a new agent pane in the host's shared workspace; the host's id for it.
    pub async fn mirror_create_session(&self, connection_id: &str, host_workspace_id: &str, provider: &str) -> Result<String, ClientError> {
        if !wire::identifier(host_workspace_id) {
            return Err(ClientError::Message(get("remote.workspace.error.notShared")));
        }
        let path = format!("{}/workspaces/{host_workspace_id}/sessions", routes::PREFIX);
        let body = to_bytes(&WireMirrorCreate { provider: provider.into() }.to_value());
        let data = self.mirror_request(connection_id, Method::Post, &path, Some(body), None).await?;
        match WireMirrorCreated::decode(&data) {
            Ok(created) if wire::identifier(&created.session_id) => Ok(created.session_id),
            _ => Err(bad_answer()),
        }
    }

    /// MC-293: the host's loops of its shared workspaces (`GET /v2/mirror/loops`): `{ enabled, loops, cut? }`, each loop the phone's
    /// record (its workspace id the host's). A refusal (403 without full access there, 404 from an older host) is the caller's to read.
    pub async fn mirror_loops(&self, connection_id: &str) -> Result<Value, ClientError> {
        let path = format!("{}/loops", routes::PREFIX);
        let data = self.mirror_request(connection_id, Method::Get, &path, None, None).await?;
        loop_answer(&data, |o| o.get("loops").is_some_and(Value::is_array))
    }

    /// MC-293: one host loop's rounds (`GET /v2/mirror/loops/{id}/rounds`).
    pub async fn mirror_loop_rounds(&self, connection_id: &str, loop_id: &str) -> Result<Value, ClientError> {
        if !wire::identifier(loop_id) {
            return Err(bad_answer());
        }
        let path = format!("{}/loops/{loop_id}/rounds", routes::PREFIX);
        let data = self.mirror_request(connection_id, Method::Get, &path, None, None).await?;
        loop_answer(&data, |_| true)
    }

    /// MC-293: an action on a host loop (`pause`, `resume`, `stop`, `note`, `merge`, `forget`), or with `loop_id` None a `draft` or
    /// `start` in the host's shared workspace `workspace_id`; the host's answer (the loop as it is now, a draft, a merge's outcome).
    pub async fn mirror_loop_action(
        &self,
        connection_id: &str,
        target: LoopTarget<'_>,
        verb: &str,
        body: &Map<String, Value>,
    ) -> Result<Value, ClientError> {
        let path = match target {
            LoopTarget::Loop(id) if wire::identifier(id) && LOOP_VERBS.contains(&verb) => format!("{}/loops/{id}/{verb}", routes::PREFIX),
            LoopTarget::Workspace(id) if wire::identifier(id) && matches!(verb, "draft" | "start") => {
                format!("{}/workspaces/{id}/loops/{verb}", routes::PREFIX)
            }
            _ => return Err(ClientError::Message(get("loop.host.error.notFound"))),
        };
        let bytes = to_bytes(&Value::Object(body.clone()));
        if bytes.len() > remote_protocol::MAXIMUM_REQUEST_BYTES {
            return Err(ClientError::Message(get("remote.run.error.tooLarge")));
        }
        // A merge may run the pre-merge checks there first, and a start makes the loop's bot: they wait as a send does.
        let data = self.mirror_request(connection_id, Method::Post, &path, Some(bytes), Some(protocol::SEND_TIMEOUT)).await?;
        loop_answer(&data, |_| true)
    }

    /// MC-293: `ask_bot` to a bot of the host (`POST /v2/mirror/bots/ask`): the host's answer as its own `ask_bot` gives it. MC-492:
    /// `send_id`, the ask's own id (only for a host that says `sendOnce`): the same ask sent again answers the first's with `repeat`.
    pub async fn mirror_ask_bot(&self, connection_id: &str, bot: &str, prompt: &str, send_id: Option<&str>) -> Result<Value, ClientError> {
        let path = format!("{}/bots/ask", routes::PREFIX);
        let mut body = Map::new();
        body.insert("bot".into(), bot.into());
        body.insert("prompt".into(), prompt.into());
        if let Some(id) = send_id {
            body.insert("sendId".into(), id.into());
        }
        let bytes = to_bytes(&Value::Object(body));
        if bytes.len() > remote_protocol::MAXIMUM_REQUEST_BYTES {
            return Err(ClientError::Message(get("remote.run.error.tooLarge")));
        }
        let data = self.mirror_request(connection_id, Method::Post, &path, Some(bytes), Some(protocol::SEND_TIMEOUT)).await?;
        loop_answer(&data, |_| true)
    }

    /// `MirrorLostAsync`: marks the connection lost from the mirror's poll (it failed past its retries); its runs end as a failed poll's.
    pub async fn mirror_lost(&self, connection_id: &str, message: &str) {
        let connected =
            lock(&self.0.gate).connections.get(connection_id).is_some_and(|e| e.info.status == RemoteConnectionStatus::Connected);
        if connected {
            self.fail(connection_id, message, None).await;
        }
    }

    /// Sends an authenticated `/v2/memory/*` request over either Tailscale HTTP or E2EE Paired Computer Relay,
    /// returning `(http_status, body_bytes)` when the host answered or `Err` on transport/connection failure (`MC-13`).
    pub async fn memory_request(
        &self,
        connection_id: &str,
        method: &str,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Vec<u8>), String> {
        let parsed_method = match method {
            "GET" => Method::Get,
            "POST" => Method::Post,
            _ => return Err("Unsupported HTTP method for memory sync.".into()),
        };
        if let Some(payload) = &body {
            if payload.len() > remote_protocol::MAXIMUM_REQUEST_BYTES {
                return Err(get("remote.run.error.tooLarge"));
            }
            if self.is_paired(connection_id) && payload.len() > RELAY_BODY_BYTES {
                return Err(get("remote.run.error.tooLarge"));
            }
        }
        match self.mirror_request(connection_id, parsed_method, path_and_query, body, None).await {
            Ok(bytes) => Ok((200, bytes)),
            Err(ClientError::Transport(TransportError::Status(failure))) => {
                let err_json = serde_json::json!({
                    "protocol": remote_protocol::VERSION,
                    "error": failure.message,
                });
                Ok((failure.status, to_bytes(&err_json)))
            }
            Err(error) => Err(error.message()),
        }
    }
}
