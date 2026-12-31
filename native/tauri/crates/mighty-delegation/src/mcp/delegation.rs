//! `mighty-delegation`'s server (C# Core/DelegationMcp.cs; the tools' list `DelegationToolManifest`, DelegationCoordinator.cs:10-43):
//! the six tools, `tools/call` forwarded over the pipe, the Refused and result texts, `UnsafeRelaxedJsonEscaping`. Owner: W7-C.
//!
//! The server lists exactly the six tools and forwards every well-formed call: the app decides who may call them. Its JSON is
//! `JsonNode` written with the relaxed encoder (non-ASCII kept; a null member written as `null`); every word is the Mac's, byte for
//! byte, since the agent reads them. A string with a lone surrogate escape fails only where C# reads it, and that answers
//! `-32700 "Parse error"` (C#'s late `InvalidOperationException`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mighty_platform::BoxFuture;
use mighty_run::text_json::{escape_relaxed, relaxed};
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use super::events;
use super::serve::{self, Handle, Output};
use crate::agent_io::wire::{Lenient, MAXIMUM_BYTES, Unreadable, raw_member};
use crate::request::{DelegationName, DelegationReasonCode, DelegationRequest, DelegationResponse, prefix};

/// `DelegationMcp.ServerName`.
pub const SERVER_NAME: &str = "mighty-delegation";
/// `DelegationMcp.HeadlessArgument`.
pub const HEADLESS_ARGUMENT: &str = crate::modes::DELEGATION_MCP_ARGUMENT;

/// `DelegationToolManifest`: the delegation core's six tools (W7-A's [`crate::tools`]), the one copy of their words.
pub use crate::tools::{Argument as ToolArgument, Tool};

/// `DelegationToolManifest.All`: exactly these six, in this order.
pub const MANIFEST: [&Tool; 6] = crate::tools::ALL;

/// `DelegationToolManifest.Named`.
pub use crate::tools::named;

/// The server's transport: one well-formed call forwarded to the app on the pane's token (`AgentIOPipe.CallDelegation`, which never
/// throws: a call it could not make is answered as a failed one).
pub type DelegationTransport = Arc<dyn Fn(DelegationRequest) -> BoxFuture<'static, DelegationResponse> + Send + Sync>;

/// The ToolError of a server started without the pane's pipe or token.
pub const NO_CONNECTION: &str = "This MCP server was started without a Mighty Code pane connection, so it cannot reach the app.";

/// `DelegationMcp`: None as transport is a server started without a pane connection.
#[derive(Clone)]
pub struct DelegationServer {
    transport: Option<DelegationTransport>,
    /// MC-452: where push events go (the server's stdout); None offers no events.
    events: Option<Output>,
}

/// C#'s late `InvalidOperationException`: answered `-32700 "Parse error"`.
struct Late;

impl From<Unreadable> for Late {
    fn from(_: Unreadable) -> Self {
        Late
    }
}

impl DelegationServer {
    pub fn new(transport: Option<DelegationTransport>) -> DelegationServer {
        DelegationServer { transport, events: None }
    }

    /// MC-452: offers the events extension to a client of revision 2026-07-28 that declares it, its notifications written to
    /// `output` (the loop's own output, so lines never interleave).
    pub fn with_events(mut self, output: Output) -> DelegationServer {
        self.events = Some(output);
        self
    }

    /// The loop's handler. With events on, an `events/stream` request of revision 2026-07-28 stays open as its stream until
    /// `notifications/cancelled` names it or the input ends: only the handler owns the streams' senders, so dropping it at EOF ends them.
    pub fn handler(&self) -> Handle {
        let server = self.clone();
        let streams = Mutex::new(HashMap::<Value, oneshot::Sender<()>>::new());
        Arc::new(move |line: String| {
            let server = server.clone();
            if server.events.is_some()
                && line.len() <= MAXIMUM_BYTES
                && let Some(document) = Lenient::parse(&line)
            {
                let message = &document.value;
                if message["jsonrpc"] == "2.0" && message["method"] == "notifications/cancelled" && message.get("id").is_none() {
                    streams.lock().unwrap_or_else(|p| p.into_inner()).remove(&message["params"]["requestId"]);
                    return Box::pin(async { None });
                }
                if message["jsonrpc"] == "2.0"
                    && message["method"] == "events/stream"
                    && (message["id"].is_string() || message["id"].is_number())
                    && message["params"].as_object().is_some_and(events::is_current)
                {
                    let id = message["id"].clone();
                    let literal = id.to_string();
                    let mut held = streams.lock().unwrap_or_else(|p| p.into_inner());
                    held.retain(|_, sender| !sender.is_closed());
                    if held.contains_key(&id) {
                        return Box::pin(async move { Some(error(&literal, -32600, "Invalid Request")) });
                    }
                    if held.len() >= events::MAX_STREAMS {
                        let data = json!({"limit": "subscriptions", "max": events::MAX_STREAMS});
                        return Box::pin(async move { Some(error_with(&literal, events::RESOURCE_EXHAUSTED, "ResourceExhausted", data)) });
                    }
                    let (sender, cancel) = oneshot::channel();
                    held.insert(id.clone(), sender);
                    let parameters = message["params"].as_object().cloned().unwrap_or_default();
                    return Box::pin(async move { server.stream(id, parameters, cancel).await });
                }
            }
            Box::pin(async move { server.handle(&line).await })
        })
    }

    /// MC-452: an `events/stream` request: its error at once, or its stream until it is cancelled.
    async fn stream(&self, id: Value, parameters: Map<String, Value>, cancel: oneshot::Receiver<()>) -> Option<String> {
        let literal = id.to_string();
        let (Some(output), Some(transport)) = (self.events.clone(), self.transport.clone()) else {
            return Some(error_with(&literal, events::FORBIDDEN, "Forbidden", json!({"reason": NO_CONNECTION})));
        };
        let subscription = match events::subscription(&parameters) {
            Ok(subscription) => subscription,
            Err((code, message, data)) => return Some(error_with(&literal, code, message, data)),
        };
        let read = move || -> BoxFuture<'static, events::Read> {
            let transport = transport.clone();
            Box::pin(async move { events::read_of(transport(events::list_children_request()).await) })
        };
        // The first read checks the pane may use delegation, and is what is already so (not news).
        let before = match read().await {
            events::Read::Children(children) => events::seen(&children),
            events::Read::Refused(reason) => {
                return Some(error_with(&literal, events::FORBIDDEN, "Forbidden", json!({"reason": reason})));
            }
            events::Read::Failed(reason) => return Some(error(&literal, -32603, &format!("Internal error: {reason}"))),
        };
        let stream = events::Stream {
            output,
            id,
            subscription,
            before,
            heartbeat_ms: events::heartbeat(&parameters),
            truncated: parameters.get("cursor").is_some_and(|c| !c.is_null()),
        };
        events::run_stream(read, stream, cancel).await
    }

    /// `Handle(line)`: the answer line, or None for notifications and blank lines.
    pub async fn handle(&self, line: &str) -> Option<String> {
        let line = line.trim_end_matches('\r');
        if line.chars().all(|c| c == ' ' || c == '\t') {
            return None;
        }
        if line.len() > MAXIMUM_BYTES {
            return Some(error("null", -32700, "Message exceeds 1 MB."));
        }
        let Some(document) = Lenient::parse(line) else { return Some(error("null", -32700, "Parse error")) };
        match self.answer(&document, line).await {
            Ok(answer) => answer,
            Err(Late) => Some(error("null", -32700, "Parse error")),
        }
    }

    async fn answer(&self, document: &Lenient, line: &str) -> Result<Option<String>, Late> {
        let json = &document.value;
        // `ValidId`: a string or a number, written again as it was read (a string re-escaped, a number's literal).
        let valid_id = |value: Option<&Value>| -> Result<Option<String>, Late> {
            Ok(match value {
                Some(Value::String(text)) => Some(escape_relaxed(document.read(text)?)),
                Some(Value::Number(number)) => Some(raw_member(line, "id").unwrap_or_else(|| number.to_string())),
                _ => None,
            })
        };
        let Value::Object(request) = json else { return Ok(Some(error("null", -32600, "Invalid Request"))) };
        // Indexing a JsonObject decodes all its names.
        document.keys(request)?;
        let version_ok = match request.get("jsonrpc") {
            Some(Value::String(version)) => document.read(version)? == "2.0",
            _ => false,
        };
        let Some(Value::String(named)) = request.get("method").filter(|_| version_ok) else {
            let id = valid_id(request.get("id"))?;
            return Ok(Some(error(id.as_deref().unwrap_or("null"), -32600, "Invalid Request")));
        };
        // Without an id it is a notification: never answered, whatever the method.
        if !request.contains_key("id") {
            return Ok(None);
        }
        let Some(id) = valid_id(request.get("id"))? else { return Ok(Some(error("null", -32600, "Invalid Request"))) };
        let method = document.read(named)?;
        let empty = Map::new();
        let parameters = match request.get("params") {
            Some(Value::Object(parameters)) => parameters,
            _ => &empty,
        };
        // MC-452: a request of revision 2026-07-28 (its `_meta` says so) gets that revision's result fields.
        let current = self.events.is_some() && events::is_current(parameters);
        Ok(Some(match method {
            "server/discover" if self.events.is_some() && events::is_current(parameters) && events::client_offers_events(parameters) => {
                reply(&id, "result", &events::discover_result(SERVER_NAME, "Mighty Code delegation"))
            }
            "events/list" if current => reply(&id, "result", &events::list_result()),
            "initialize" => {
                document.keys(parameters)?;
                let asked = document.text(parameters.get("protocolVersion"))?;
                reply(
                    &id,
                    "result",
                    &json!({
                        "protocolVersion": serve::protocol_version(asked),
                        "capabilities": {"tools": {"listChanged": false}},
                        "serverInfo": {"name": SERVER_NAME, "title": "Mighty Code delegation", "version": "1.0.0"},
                    }),
                )
            }
            "ping" => reply(&id, "result", &json!({})),
            "tools/list" => {
                let mut list = json!({"tools": MANIFEST.iter().copied().map(definition).collect::<Vec<_>>()});
                if current {
                    list["resultType"] = json!("complete");
                    list["ttlMs"] = json!(0);
                    list["cacheScope"] = json!("private");
                }
                reply(&id, "result", &list)
            }
            "tools/call" => {
                document.keys(parameters)?;
                let name = match document.text(parameters.get("name"))? {
                    Some(name) if DelegationRequest::is_tool_name(name) => name,
                    text => {
                        let shown = match (text, parameters.get("name")) {
                            (Some(text), _) => text.to_string(),
                            (None, Some(value)) if !value.is_null() => {
                                document.writable(value)?;
                                relaxed(value, false)
                            }
                            _ => "none".to_string(),
                        };
                        return Ok(Some(error(&id, -32602, &format!("Unknown tool: {}", prefix(&shown, 80)))));
                    }
                };
                let arguments = match parameters.get("arguments") {
                    None | Some(Value::Null) if !parameters.contains_key("arguments") => Map::new(),
                    Some(Value::Object(arguments)) => arguments.clone(),
                    _ => {
                        let mut failed = tool_error("arguments must be an object.");
                        if current {
                            failed["resultType"] = json!("complete");
                        }
                        return Ok(Some(reply(&id, "result", &failed)));
                    }
                };
                let mut answer = self.call(document, name, &arguments).await?;
                if current {
                    answer["resultType"] = json!("complete");
                }
                reply(&id, "result", &answer)
            }
            _ => error(&id, -32601, &format!("Method not found: {}", prefix(method, 80))),
        }))
    }

    /// `Call`: every well-formed call forwarded to the app, which decides whether this pane may use the tools.
    async fn call(&self, document: &Lenient, name: &str, arguments: &Map<String, Value>) -> Result<Value, Late> {
        document.keys(arguments)?;
        let mut values = indexmap::IndexMap::new();
        for (key, value) in arguments {
            let Value::String(text) = value else {
                return Ok(tool_error(&format!("Arguments of {name} must be strings with lowercase names.")));
            };
            if !DelegationRequest::is_tool_name(key) {
                return Ok(tool_error(&format!("Arguments of {name} must be strings with lowercase names.")));
            }
            values.insert(key.clone(), document.read(text)?.to_string());
        }
        let Some(transport) = &self.transport else { return Ok(tool_error(NO_CONNECTION)) };
        Ok(result(&transport(DelegationRequest { tool: name.to_string(), arguments: values }).await))
    }
}

/// `{"jsonrpc":"2.0","id":…,"<key>":…}` written with the relaxed encoder.
fn reply(id: &str, key: &str, value: &Value) -> String {
    format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"{key}\":{}}}", relaxed(value, false))
}

fn error(id: &str, code: i64, message: &str) -> String {
    reply(id, "error", &json!({"code": code, "message": message}))
}

fn error_with(id: &str, code: i64, message: &str, data: Value) -> String {
    reply(id, "error", &json!({"code": code, "message": message, "data": data}))
}

/// `Definition(tool)`: the `tools/list` entry.
pub fn definition(tool: &Tool) -> Value {
    let mut properties = Map::new();
    for argument in tool.arguments {
        properties.insert(argument.name.into(), json!({"type": "string", "description": argument.description}));
    }
    let required: Vec<&str> = tool.arguments.iter().filter(|a| a.required).map(|a| a.name).collect();
    json!({
        "name": tool.name,
        "description": tool.description,
        "inputSchema": {"type": "object", "properties": properties, "required": required, "additionalProperties": false},
    })
}

fn content(text: &str) -> Value {
    json!([{"type": "text", "text": text}])
}

/// `ToolError(message)`: a failed tool call, shown to the model as the call's result, never as a protocol error.
pub fn tool_error(message: &str) -> Value {
    json!({"content": content(message), "isError": true})
}

/// `Hint(reason)`: what a refusal's code means when its name does not say it.
pub fn hint(reason: DelegationReasonCode) -> &'static str {
    match reason {
        DelegationReasonCode::ClaudeOnly => " (this pane's agent cannot use the delegation tools)",
        DelegationReasonCode::MergeHumanOnly => {
            " (in this permission mode only the human merges, from the child's card in the app; tell the user the child is ready)"
        }
        DelegationReasonCode::AgentUnknown => " (agent must be claude, codex or antigravity, or left out for your own)",
        DelegationReasonCode::GitTimedOut => {
            " (git did not answer in time in your folder, which may still be a repository; try again in a moment)"
        }
        _ => "",
    }
}

fn answer(text: &str, key: &str, data: Value) -> Value {
    let mut structured = Map::new();
    structured.insert(key.into(), data);
    json!({"content": content(text), "structuredContent": structured})
}

/// `Result(response)`: the `tools/call` result for the app's answer.
pub fn result(response: &DelegationResponse) -> Value {
    if let Some(reason) = response.refused {
        let code = reason.name();
        let about = match &response.error {
            Some(detail) => format!(" ({detail})"),
            None => hint(reason).to_string(),
        };
        return json!({
            "content": content(&format!("Refused: {code}{about}. Nothing was changed.")),
            "structuredContent": {"refused": code},
            "isError": true,
        });
    }
    if let Some(child) = &response.child {
        let state = child.state.name();
        return answer(
            &format!(
                "Child {} is {state}, runs {}, on the branch {}, starting in {} mode.",
                child.id, child.agent, child.branch, child.starting_mode
            ),
            "child",
            json!({"id": child.id, "state": state, "agent": child.agent, "branch": child.branch, "mode": child.starting_mode}),
        );
    }
    if let Some(children) = &response.children {
        let text = if children.is_empty() {
            "You have no children.".to_string()
        } else {
            let mut lines = vec!["Your children:".to_string()];
            lines.extend(children.iter().map(|c| format!("- {}: {}, {}, report revision {}", c.id, c.agent, c.state.name(), c.revision)));
            lines.join("\n")
        };
        let listed: Vec<Value> =
            children.iter().map(|c| json!({"id": c.id, "agent": c.agent, "state": c.state.name(), "revision": c.revision})).collect();
        return answer(&text, "children", Value::Array(listed));
    }
    if let Some(status) = &response.status {
        let mut text = format!("Child {} runs {} and is {}.", status.id, status.agent, status.state.name());
        if status.revision == 0 {
            text.push_str(" It has not reported yet.");
        } else {
            text.push_str(&format!(
                " Its report revision {} was made at head {}.",
                status.revision,
                status.head.as_deref().unwrap_or("unknown")
            ));
            match &status.report {
                Some(report) => text.push_str(&format!("\n\nREPORT.md:\n{report}")),
                None => text.push_str(" Its REPORT.md copy is no longer kept."),
            }
        }
        // MC-120: a run that ended on refused actions waits for a human; said first so it is not read as a failure.
        let mut structured = json!({
            "id": status.id, "agent": status.agent, "state": status.state.name(), "revision": status.revision,
            "head": status.head, "report": status.report, "reportTruncated": status.report_truncated,
        });
        if let Some(error) = &status.run_error {
            text.push_str(&format!("\n\nIts last run ended in an error: {error}"));
            structured["runError"] = json!(error);
        }
        if let Some(permission) = &status.permission {
            let mut said = if permission.state == "waitingForPermission" {
                "\n\nIt is waiting for permission, not failed: its agent refused actions it was not allowed to run".to_string()
            } else {
                "\n\nIts last run stopped on actions its agent refused; that card has been answered".to_string()
            };
            if !permission.denied.is_empty() {
                said.push_str(&format!(" ({})", permission.denied.join("; ")));
            }
            said.push_str(&format!(
                ". Its pane's mode was {}",
                if permission.refused_in_mode.is_empty() { "unknown" } else { &permission.refused_in_mode }
            ));
            if let Some(mode) = &permission.mode {
                said.push_str(&format!(" and is {mode} now"));
            }
            said.push_str(&format!(". {}", permission.next));
            text.push_str(&said);
            structured["permission"] = serde_json::to_value(permission).unwrap_or(Value::Null);
        }
        return answer(&text, "status", structured);
    }
    if let Some(merged) = &response.merged {
        return answer(
            &format!(
                "Merged child {}: {} fast-forwarded from {} to {}. The merge is recorded. Mighty Code now discards the child, with its worktree and branch, unless something uncommitted is left in it; then it asks the human. child_status still reads its report.",
                merged.child_id, merged.parent_branch, merged.pre_merge_commit, merged.merged_commit
            ),
            "merged",
            json!({
                "child": merged.child_id, "kind": merged.kind.name(), "parentBranch": merged.parent_branch,
                "preMergeCommit": merged.pre_merge_commit, "mergedCommit": merged.merged_commit, "childHead": merged.child_head,
            }),
        );
    }
    if let Some(discarded) = &response.discarded {
        return answer(
            &format!(
                "Discarded child {}: its worktree and branch are gone, and {} holds everything it committed. child_status still reads its report.",
                discarded.child, discarded.parent_branch
            ),
            "discarded",
            json!({"child": discarded.child, "parentBranch": discarded.parent_branch}),
        );
    }
    if let Some(follow_up) = &response.follow_up {
        let left = if follow_up.remaining == 0 {
            "It was this child's last follow-up.".to_string()
        } else {
            format!("This child may get {} more.", follow_up.remaining)
        };
        return answer(
            &format!(
                "Follow-up {} for child {} is recorded; Mighty Code hands it to the child exactly once. {left}",
                follow_up.id, follow_up.child
            ),
            "followUp",
            json!({"id": follow_up.id, "child": follow_up.child, "lane": follow_up.lane.name(), "remaining": follow_up.remaining}),
        );
    }
    tool_error(response.error.as_deref().unwrap_or("Mighty Code did not answer the request."))
}
