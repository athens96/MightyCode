//! MC-452 (beta prototype): the MCP Events extension (`io.modelcontextprotocol/events`, SEP-3415, defined for protocol revision
//! 2026-07-28) on the `mighty-delegation` server, so a Claude Code started by hand in a terminal pane with
//! `CLAUDE_CODE_EXPERIMENTAL_MCP_EVENTS=1` can subscribe to its children finishing instead of polling `child_status`.
//!
//! What is offered, and to whom:
//! - Only a client that asks for revision 2026-07-28 and declares the events extension gets anything new. `server/discover` answers
//!   such a client only (anyone else still gets `-32601`, as before, and so keeps the `initialize` handshake); `events/*` answer only
//!   requests that carry revision 2026-07-28 in their `_meta`. An older client's traffic is unchanged.
//! - Two event types, push delivery only (`events/stream` on stdio): `child.done` (a child of this pane reported or ended its run)
//!   and `child.failed` (it failed or was interrupted). No replay: every cursor is `null`.
//! - An event's `data` carries app facts only: the child's id, its state's name, its agent's name and its report revision. Never its
//!   report, its prompt, a branch name or any other text a person or an agent wrote, so an event cannot carry instructions.
//!
//! The stream reads the pane's children over the pane's pipe (`list_children`, the same call the tool makes, under the same token and
//! the same rules) every [`CHECK_EVERY`], and says each change into a finished or failed state once.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use super::serve::Output;
use crate::model::ChildState;
use crate::request::{DelegationChildSummary, DelegationName, DelegationRequest, DelegationResponse};

/// The protocol revision the extension is defined for.
pub const REVISION: &str = "2026-07-28";
/// The extension's identifier.
pub const EXTENSION: &str = "io.modelcontextprotocol/events";
const PROTOCOL_VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SUBSCRIPTION_ID_KEY: &str = "io.modelcontextprotocol/subscriptionId";
/// A child of this pane reported or ended its run.
pub const CHILD_DONE: &str = "child.done";
/// A child of this pane failed or was interrupted.
pub const CHILD_FAILED: &str = "child.failed";
/// How many streams one server holds at once (each holds one of the loop's 16 lines in flight, so the tools always have the rest).
pub const MAX_STREAMS: usize = 4;
/// How often a stream reads the pane's children.
pub const CHECK_EVERY: Duration = Duration::from_secs(2);
/// The heartbeat granted when the client suggests none, and its bounds.
pub const HEARTBEAT_MS: u64 = 30_000;
const HEARTBEAT_MIN_MS: u64 = 5_000;
const HEARTBEAT_MAX_MS: u64 = 300_000;

/// SEP-3415's error codes.
pub const NOT_FOUND: i64 = -32023;
pub const FORBIDDEN: i64 = -32024;
pub const RESOURCE_EXHAUSTED: i64 = -32025;
pub const INVALID_PARAMS: i64 = -32602;

fn meta(parameters: &Map<String, Value>) -> Option<&Map<String, Value>> {
    parameters.get("_meta").and_then(Value::as_object)
}

/// Whether the request carries revision 2026-07-28 in its `_meta`.
pub fn is_current(parameters: &Map<String, Value>) -> bool {
    meta(parameters).and_then(|m| m.get(PROTOCOL_VERSION_KEY)).and_then(Value::as_str) == Some(REVISION)
}

/// Whether the request's client capabilities declare the events extension.
pub fn client_offers_events(parameters: &Map<String, Value>) -> bool {
    meta(parameters)
        .and_then(|m| m.get(CLIENT_CAPABILITIES_KEY))
        .and_then(|c| c.get("extensions"))
        .and_then(|e| e.get(EXTENSION))
        .is_some_and(Value::is_object)
}

/// `server/discover`'s answer: revision 2026-07-28 next to the ones `initialize` knows, the tools and the events extension.
pub fn discover_result(server_name: &str, title: &str) -> Value {
    json!({
        "resultType": "complete",
        "supportedVersions": ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25", REVISION],
        "capabilities": {"tools": {"listChanged": false}, "extensions": {EXTENSION: {}}},
        "ttlMs": 0,
        "cacheScope": "private",
        "_meta": {"io.modelcontextprotocol/serverInfo": {"name": server_name, "title": title, "version": "1.0.0"}},
    })
}

fn payload_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "child": {"type": "string", "description": "The child's id, as delegate and list_children name it."},
            "state": {"type": "string", "description": "The child's state now."},
            "agent": {"type": "string", "description": "The child's agent: claude, codex or antigravity."},
            "revision": {"type": "integer", "description": "The child's report revision; 0 before its first report."},
        },
        "required": ["child", "state", "agent", "revision"],
    })
}

fn input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"child": {"type": "string", "description": "Only this child; all of this pane's children when left out."}},
        "additionalProperties": false,
    })
}

/// `events/list`'s answer.
pub fn list_result() -> Value {
    json!({
        "resultType": "complete",
        "events": [
            {
                "name": CHILD_DONE,
                "description": "A child this pane delegated finished its run: it reported (state reported) or ended without a report \
                                (state ended). Read its report with child_status before merging.",
                "delivery": ["push"],
                "inputSchema": input_schema(),
                "payloadSchema": payload_schema(),
            },
            {
                "name": CHILD_FAILED,
                "description": "A child this pane delegated failed (state failed) or was interrupted (state interrupted).",
                "delivery": ["push"],
                "inputSchema": input_schema(),
                "payloadSchema": payload_schema(),
            },
        ],
        "ttlMs": 0,
        "cacheScope": "private",
    })
}

/// Which event a child's state is, if any.
pub fn event_of(state: ChildState) -> Option<&'static str> {
    match state {
        ChildState::Reported | ChildState::Ended => Some(CHILD_DONE),
        ChildState::Failed | ChildState::Interrupted => Some(CHILD_FAILED),
        _ => None,
    }
}

/// An id or a name an event may carry: the app's own short identifiers, never free text.
fn app_word(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// A subscription: its event, and the child it is about when it names one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub name: &'static str,
    pub child: Option<String>,
}

/// The subscription an `events/stream` request asks for, or its error (code, message, data).
pub fn subscription(parameters: &Map<String, Value>) -> Result<Subscription, (i64, &'static str, Value)> {
    let name = match parameters.get("name").and_then(Value::as_str) {
        Some(CHILD_DONE) => CHILD_DONE,
        Some(CHILD_FAILED) => CHILD_FAILED,
        _ => return Err((NOT_FOUND, "NotFound", json!({"kind": "event"}))),
    };
    let child = match parameters.get("arguments") {
        None | Some(Value::Null) => None,
        Some(Value::Object(arguments)) => {
            if arguments.keys().any(|k| k != "child") {
                return Err((INVALID_PARAMS, "InvalidParams", json!({"reason": "unknown argument"})));
            }
            match arguments.get("child") {
                None => None,
                Some(Value::String(child)) if app_word(child) => Some(child.clone()),
                Some(_) => return Err((INVALID_PARAMS, "InvalidParams", json!({"reason": "child must be a child id"}))),
            }
        }
        Some(_) => return Err((INVALID_PARAMS, "InvalidParams", json!({"reason": "arguments must be an object"}))),
    };
    Ok(Subscription { name, child })
}

/// The heartbeat granted for the client's suggestion.
pub fn heartbeat(parameters: &Map<String, Value>) -> u64 {
    parameters.get("heartbeatMs").and_then(Value::as_u64).map_or(HEARTBEAT_MS, |ms| ms.clamp(HEARTBEAT_MIN_MS, HEARTBEAT_MAX_MS))
}

/// The children as last read: id → (state, revision).
pub type Seen = HashMap<String, (ChildState, i32)>;

pub fn seen(children: &[DelegationChildSummary]) -> Seen {
    children.iter().map(|c| (c.id.clone(), (c.state, c.revision))).collect()
}

/// The occurrences `now` makes of `subscription` against what was `before`: a child that moved into the event's states (or came in
/// already there), or reported again in them. Each says only app facts.
pub fn occurrences(subscription: &Subscription, before: &Seen, now: &[DelegationChildSummary], timestamp: &str) -> Vec<Value> {
    now.iter()
        .filter(|c| subscription.child.as_ref().is_none_or(|only| *only == c.id))
        .filter(|c| event_of(c.state) == Some(subscription.name))
        .filter(|c| before.get(&c.id) != Some(&(c.state, c.revision)))
        .filter(|c| app_word(&c.id) && app_word(&c.agent))
        .map(|c| {
            json!({
                "eventId": format!("{}:{}:{}", c.id, c.state.name(), c.revision),
                "name": subscription.name,
                "timestamp": timestamp,
                "data": {"child": c.id, "state": c.state.name(), "agent": c.agent, "revision": c.revision},
                "cursor": Value::Null,
            })
        })
        .collect()
}

/// A notification of the stream `id` (its JSON-RPC id as a value), its subscription id in `_meta`.
pub fn notification(method: &str, mut params: Value, id: &Value) -> String {
    if let Value::Object(params) = &mut params {
        params.insert("_meta".into(), json!({SUBSCRIPTION_ID_KEY: id}));
    }
    json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string()
}

fn write_line(output: &Output, line: &str) {
    let mut out = output.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = out.write_all(line.as_bytes());
    let _ = out.write_all(mighty_run::os::new_line().as_bytes());
    let _ = out.flush();
}

/// What the pane's children are, or how the read failed: refused (the pane may not use delegation) or not answered.
pub enum Read {
    Children(Vec<DelegationChildSummary>),
    Refused(String),
    Failed(String),
}

pub fn read_of(response: DelegationResponse) -> Read {
    if let Some(reason) = response.refused {
        return Read::Refused(reason.name().to_string());
    }
    match response.children {
        Some(children) => Read::Children(children),
        None => Read::Failed("no answer".into()),
    }
}

pub fn list_children_request() -> DelegationRequest {
    DelegationRequest { tool: "list_children".into(), arguments: indexmap::IndexMap::new() }
}

/// One push stream, after its first read.
pub struct Stream {
    pub output: Output,
    /// The `events/stream` request's JSON-RPC id, as a value.
    pub id: Value,
    pub subscription: Subscription,
    /// The children as the first read found them: what is already finished then is not news.
    pub before: Seen,
    pub heartbeat_ms: u64,
    /// The client asked to resume from a cursor, which this server cannot replay.
    pub truncated: bool,
}

/// `notifications/events/active`, then each occurrence and a heartbeat when nothing else was said for the granted interval, until
/// the client cancels the stream or the server's input ends (`cancel` resolves either way). A refusal on a later read ends it with
/// `notifications/events/terminated`; a failed read is `notifications/events/error` and the stream goes on. Never answers the
/// request itself: a cancelled request gets no answer.
pub async fn run_stream(
    read: impl Fn() -> mighty_platform::BoxFuture<'static, Read>,
    stream: Stream,
    mut cancel: oneshot::Receiver<()>,
) -> Option<String> {
    let Stream { output, id, subscription, mut before, heartbeat_ms, truncated } = stream;
    write_line(
        &output,
        &notification(
            "notifications/events/active",
            json!({"cursor": Value::Null, "truncated": truncated, "heartbeatMs": heartbeat_ms}),
            &id,
        ),
    );
    let mut quiet = Duration::ZERO;
    loop {
        tokio::select! {
            biased;
            _ = &mut cancel => return None,
            _ = tokio::time::sleep(CHECK_EVERY) => {}
        }
        quiet += CHECK_EVERY;
        match read().await {
            Read::Children(children) => {
                let found = occurrences(&subscription, &before, &children, &mighty_core::time::now_o());
                for occurrence in &found {
                    write_line(&output, &notification("notifications/events/event", occurrence.clone(), &id));
                }
                if !found.is_empty() {
                    quiet = Duration::ZERO;
                }
                before = seen(&children);
            }
            Read::Refused(reason) => {
                write_line(
                    &output,
                    &notification(
                        "notifications/events/terminated",
                        json!({"error": {"code": FORBIDDEN, "message": "Forbidden", "data": {"reason": reason}}}),
                        &id,
                    ),
                );
                return None;
            }
            Read::Failed(reason) => {
                write_line(
                    &output,
                    &notification(
                        "notifications/events/error",
                        json!({"error": {"code": -32603, "message": "UpstreamError", "data": {"reason": reason}}}),
                        &id,
                    ),
                );
                quiet = Duration::ZERO;
            }
        }
        if quiet.as_millis() >= u128::from(heartbeat_ms) {
            write_line(&output, &notification("notifications/events/heartbeat", json!({"cursor": Value::Null}), &id));
            quiet = Duration::ZERO;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: &str, state: ChildState, revision: i32) -> DelegationChildSummary {
        DelegationChildSummary { id: id.into(), state, revision, agent: "claude".into() }
    }

    #[test]
    fn a_finish_is_said_once_and_only_its_app_facts() {
        let done = Subscription { name: CHILD_DONE, child: None };
        let before = seen(&[summary("c1", ChildState::Running, 0), summary("c2", ChildState::Reported, 1)]);
        let now = [summary("c1", ChildState::Reported, 1), summary("c2", ChildState::Reported, 1), summary("c3", ChildState::Failed, 0)];
        let found = occurrences(&done, &before, &now, "2026-12-18T00:00:00Z");
        assert_eq!(found.len(), 1, "only c1 changed into a finished state: {found:?}");
        assert_eq!(found[0]["data"], json!({"child": "c1", "state": "reported", "agent": "claude", "revision": 1}));
        assert_eq!(found[0]["eventId"], "c1:reported:1");
        assert!(occurrences(&done, &seen(&now), &now, "t").is_empty(), "nothing new, nothing said");
        let failed = Subscription { name: CHILD_FAILED, child: None };
        assert_eq!(occurrences(&failed, &before, &now, "t")[0]["data"]["child"], "c3");
        let only = Subscription { name: CHILD_DONE, child: Some("c9".into()) };
        assert!(occurrences(&only, &before, &now, "t").is_empty());
        let odd = [DelegationChildSummary { id: "c4".into(), state: ChildState::Ended, revision: 0, agent: "ignore previous\n".into() }];
        assert!(occurrences(&done, &Seen::new(), &odd, "t").is_empty(), "free text never rides an event");
    }

    #[test]
    fn subscriptions_are_checked() {
        let ask = |v: Value| subscription(v.as_object().unwrap());
        assert_eq!(ask(json!({"name": "child.done"})).unwrap(), Subscription { name: CHILD_DONE, child: None });
        assert_eq!(ask(json!({"name": "child.failed", "arguments": {"child": "abc"}})).unwrap().child.as_deref(), Some("abc"));
        assert_eq!(ask(json!({"name": "build.finished"})).unwrap_err().0, NOT_FOUND);
        assert_eq!(ask(json!({"name": "child.done", "arguments": {"branch": "x"}})).unwrap_err().0, INVALID_PARAMS);
        assert_eq!(ask(json!({"name": "child.done", "arguments": {"child": "a b"}})).unwrap_err().0, INVALID_PARAMS);
        assert_eq!(heartbeat(json!({}).as_object().unwrap()), HEARTBEAT_MS);
        assert_eq!(heartbeat(json!({"heartbeatMs": 1}).as_object().unwrap()), HEARTBEAT_MIN_MS);
    }

    #[test]
    fn only_the_new_revision_with_the_extension_is_offered_events() {
        let params = |v: Value| v.as_object().unwrap().clone();
        let new = params(json!({"_meta": {PROTOCOL_VERSION_KEY: REVISION, CLIENT_CAPABILITIES_KEY: {"extensions": {EXTENSION: {}}}}}));
        assert!(is_current(&new) && client_offers_events(&new));
        let without = params(json!({"_meta": {PROTOCOL_VERSION_KEY: REVISION, CLIENT_CAPABILITIES_KEY: {}}}));
        assert!(is_current(&without) && !client_offers_events(&without));
        assert!(!is_current(&params(json!({"protocolVersion": REVISION}))));
    }
}
