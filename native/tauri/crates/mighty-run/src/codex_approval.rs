//! C# `CodexApprovalChannel` (CodexApprovalChannel.cs): one Codex `app-server` turn over JSON-RPC on the CLI's stdio, for a pane in
//! the `onRequest` permission mode. Approvals are ephemeral, bound to the turn's thread, turn and item, and can only grant the single
//! command, diff or local tool call the card shows; the CLI stays the owner of its sign-in. What the app-server says becomes `exec --json`
//! frames the parser and the graph already read (`Legacy`).
//!
//! As in `ClaudePermissionChannel` (permissions.rs), C#'s callbacks run under its re-entrant lock; here the lock is not re-entrant:
//! the writes to the CLI happen under it, in order, and the other callbacks (`consume`, `emit`, `activity`, `warning`, `fail`,
//! `completed`) run after it is released, in the order C# calls them, so a sink may answer the request it was just handed.

pub(crate) mod questions;
use crate::questionnaire::UserQuestionAnswer;
use questions::Question;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use mighty_core::wire;
use serde_json::{Map, Value, json};

use crate::activity::clean;
use crate::meta;
use crate::model::StartRunRequest;
use crate::os;
use crate::permissions::{ActivityHook, Emit, Message, ToolPermissionRequest};
use crate::plan_mode::MAXIMUM_TODO_ITEMS;
use crate::presentation::strings as copy;
use crate::strings;
use crate::text_json;
use crate::{Result, RunError, lock};

/// `CodexApprovalChannel.MaximumFrameBytes`: the longest stdout line an approval run reads.
pub const MAXIMUM_FRAME_BYTES: usize = 32 * 1024 * 1024;
/// `MaximumInputBytes`: the largest card (and the largest file change kept for one).
pub const MAXIMUM_INPUT_BYTES: usize = 65_536;
/// `MaximumPending`.
pub const MAXIMUM_PENDING: usize = 16;

/// The callbacks a channel reports through (C#'s constructor arguments).
#[derive(Clone)]
pub struct CodexHooks {
    /// One JSON-RPC line to the CLI's stdin (a failed write is ignored, as C#'s is).
    pub write: Arc<dyn Fn(&str) + Send + Sync>,
    /// One `exec --json` frame for the parser and the graph (the run's `Consume`).
    pub consume: Arc<dyn Fn(&str) + Send + Sync>,
    /// A request waiting, or settled.
    pub emit: Emit,
    /// The tool row's state for a request (the parser owns the row).
    pub activity: ActivityHook,
    pub warning: Message,
    /// The channel failed closed (the run stops).
    pub fail: Message,
    /// The turn completed: the CLI's stdin ends.
    pub completed: Arc<dyn Fn() + Send + Sync>,
}

enum Effect {
    Consume(String),
    Emit(ToolPermissionRequest),
    Activity(ToolPermissionRequest, String),
    Warning(String),
    Fail(String),
    Completed,
}

struct Pending {
    question: Option<Question>,
    rpc_id: Value,
    display: ToolPermissionRequest,
    /// MC-38: the request as the CLI sent it, so a later app that takes the run up asks it again ([`CodexApprovalChannel::kept`]).
    frame: Value,
}

impl Pending {
    fn computer_confirmation(&self) -> bool {
        self.question.is_none() && self.frame["method"] == questions::FORM
    }
}

struct State {
    pending: IndexMap<String, Pending>,
    rpc: HashMap<String, String>,
    files: HashMap<String, Value>,
    /// MC-528: the turn's MCP calls still running, as `exec --json` names them, for the progress that comes with only their id.
    calls: HashMap<String, Value>,
    seen: HashSet<String>,
    thread_id: Option<String>,
    turn_id: Option<String>,
    sequence: u64,
    closed: bool,
    started: bool,
    ready: bool,
    awaiting_turn: bool,
    usage: Value,
    initialized: bool,
    turn_completed: bool,
    awaiting_answer: bool,
    failed: bool,
}

/// C# `CodexApprovalChannel`.
pub struct CodexApprovalChannel {
    request: StartRunRequest,
    workspace: String,
    prompt: String,
    images: Vec<String>,
    hooks: CodexHooks,
    state: Mutex<State>,
}

/// `IdKey`: a JSON-RPC id as a key — a non-empty string of at most 256 bytes, or an integer.
fn id_key(raw: Option<&Value>) -> Option<String> {
    match raw? {
        Value::String(text) if !text.is_empty() && text.len() <= 256 => Some(format!("s:{text}")),
        Value::Number(number) => number.as_i64().map(|n| format!("n:{n}")),
        _ => None,
    }
}

/// `Count`: a count that fits a long, never below zero; 0 otherwise.
fn count(value: &Value, name: &str) -> i64 {
    meta::integer(value, name).map(|n| n.max(0)).unwrap_or(0)
}

/// `CodexApprovalChannel.AbsolutePath`: a full path (also Windows roots, for cross-platform tests); a drive-relative `C:foo` is not.
pub fn absolute_path(value: Option<&str>) -> bool {
    let Some(value) = value.filter(|v| !v.is_empty() && !v.contains('\0')) else { return false };
    let bytes = value.as_bytes();
    value.starts_with('/')
        || value.starts_with("\\\\")
        || value.encode_utf16().count() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/')
}

/// `JsonNode.ToJsonString(new JsonSerializerOptions { WriteIndented = true })`: the default encoder (every non-ASCII character and
/// the HTML-sensitive ones as `\uXXXX`, which shows Unicode format characters such as bidi overrides), two spaces a level, lines
/// ended by `Environment.NewLine`.
fn indented(value: &Value) -> String {
    let mut out = String::new();
    write_indented(&mut out, value, 0);
    out
}

fn indent(out: &mut String, level: usize) {
    out.push_str(os::new_line());
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn write_indented(out: &mut String, value: &Value, level: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            let _ = write!(out, "{n}");
        }
        Value::String(s) => mighty_core::json::escape_into(out, s),
        Value::Array(items) => {
            out.push('[');
            if items.is_empty() {
                out.push(']');
                return;
            }
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                indent(out, level + 1);
                write_indented(out, item, level + 1);
            }
            indent(out, level);
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            if map.is_empty() {
                out.push('}');
                return;
            }
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                indent(out, level + 1);
                mighty_core::json::escape_into(out, key);
                out.push_str(": ");
                write_indented(out, item, level + 1);
            }
            indent(out, level);
            out.push('}');
        }
    }
}

/// `LegacyItem`: an app-server item as `exec --json` names it, or None for a kind the parser does not read.
fn legacy_item(raw: &Value) -> Option<Value> {
    let mapped = match meta::text(raw, "type")? {
        "agentMessage" => "agent_message",
        "commandExecution" => "command_execution",
        "fileChange" => "file_change",
        "mcpToolCall" => "mcp_tool_call",
        "webSearch" => "web_search",
        "collabAgentToolCall" => "collab_agent_tool_call",
        "contextCompaction" => "context_compaction",
        "imageView" => "image_view",
        "imageGeneration" => "image_generation",
        _ => return None,
    };
    let mut item = raw.as_object()?.clone();
    item.insert("type".into(), Value::String(mapped.into()));
    for (from, to) in [
        ("aggregatedOutput", "aggregated_output"),
        ("exitCode", "exit_code"),
        ("senderThreadId", "sender_thread_id"),
        ("receiverThreadIds", "receiver_thread_ids"),
        ("agentsStates", "agents_states"),
        ("savedPath", "saved_path"),
    ] {
        if let Some(value) = item.shift_remove(from) {
            item.insert(to.into(), value);
        }
    }
    if meta::text(raw, "status") == Some("inProgress") {
        item.insert("status".into(), Value::String("in_progress".into()));
    }
    if mapped == "collab_agent_tool_call"
        && let Some(tool) = meta::text(raw, "tool")
    {
        let named = match tool {
            "spawnAgent" => "spawn_agent",
            "sendInput" => "send_input",
            "closeAgent" => "close_agent",
            other => other,
        };
        item.insert("tool".into(), Value::String(named.into()));
    }
    Some(Value::Object(item))
}

impl CodexApprovalChannel {
    /// `request`: the run's (validated) request; `workspace`: the folder the turn works in; `prompt`: the request's text (with the
    /// attachments' copies named); `images`: the pictures' staged copies, sent as `localImage`.
    pub fn new(request: &StartRunRequest, workspace: &str, prompt: &str, images: Vec<String>, hooks: CodexHooks) -> CodexApprovalChannel {
        CodexApprovalChannel {
            request: request.clone(),
            workspace: workspace.into(),
            prompt: prompt.into(),
            images,
            hooks,
            state: Mutex::new(State {
                pending: IndexMap::new(),
                rpc: HashMap::new(),
                files: HashMap::new(),
                calls: HashMap::new(),
                seen: HashSet::new(),
                thread_id: None,
                turn_id: None,
                sequence: 0,
                closed: false,
                started: false,
                ready: false,
                awaiting_turn: false,
                usage: json!({}),
                initialized: false,
                turn_completed: false,
                awaiting_answer: false,
                failed: false,
            }),
        }
    }

    pub fn initialized(&self) -> bool {
        lock(&self.state).initialized
    }

    pub fn turn_completed(&self) -> bool {
        lock(&self.state).turn_completed
    }

    pub fn failed(&self) -> bool {
        lock(&self.state).failed
    }

    fn run(&self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Consume(frame) => (self.hooks.consume)(&frame),
                Effect::Emit(value) => (self.hooks.emit)(value),
                Effect::Activity(value, state) => (self.hooks.activity)(&value, &state),
                Effect::Warning(message) => (self.hooks.warning)(&message),
                Effect::Fail(message) => (self.hooks.fail)(&message),
                Effect::Completed => (self.hooks.completed)(),
            }
        }
    }

    /// `Start`: the `initialize` call, once.
    pub fn start(&self) {
        let mut state = lock(&self.state);
        if state.started || state.closed {
            return;
        }
        state.started = true;
        let parameters = json!({
            "clientInfo": {"name": "mightyclaude", "title": "Mighty Code", "version": "1.0"},
            "capabilities": {"experimentalApi": false},
        });
        self.call(&mut state, "initialize", parameters);
    }

    /// `InitializationTimedOut`: a turn the CLI never started fails closed.
    pub fn initialization_timed_out(&self) {
        let mut effects = Vec::new();
        {
            let mut state = lock(&self.state);
            if !state.closed && !state.ready {
                self.fail_closed(&mut state, &mut effects, "Codex approval channel initialization timed out.");
            }
        }
        self.run(effects);
    }

    /// `Flush`: the CLI exited; a turn it never completed is a failure.
    pub fn flush(&self) {
        let mut effects = Vec::new();
        {
            let mut state = lock(&self.state);
            if !state.closed {
                self.fail_closed(&mut state, &mut effects, "Codex exited before completing the approval turn.");
            }
        }
        self.run(effects);
    }

    /// `Receive`: one stdout line of the CLI.
    pub fn receive(&self, frame: &str) {
        let mut effects = Vec::new();
        {
            let mut state = lock(&self.state);
            if !state.closed {
                if frame.len() > MAXIMUM_FRAME_BYTES {
                    self.fail_closed(&mut state, &mut effects, "Codex response frame exceeded the size limit.");
                } else {
                    match serde_json::from_str::<Value>(frame) {
                        Ok(root) if root.is_object() => self.receive_frame(&mut state, &mut effects, &root),
                        Ok(_) => self.fail_closed(&mut state, &mut effects, "Invalid Codex response."),
                        Err(_) => self.fail_closed(&mut state, &mut effects, "Invalid Codex response JSON."),
                    }
                }
            }
        }
        self.run(effects);
    }

    fn receive_frame(&self, state: &mut State, effects: &mut Vec<Effect>, root: &Value) {
        if let Some(method) = meta::text(root, "method") {
            let parameters = meta::prop(root, "params").filter(|p| p.is_object());
            let id = meta::prop(root, "id");
            let Some(parameters) = parameters else {
                match id {
                    Some(id) => self.rpc_error(id, "Invalid request parameters."),
                    None => self.fail_closed(state, effects, "Invalid Codex notification."),
                }
                return;
            };
            match id {
                Some(id) => self.server_request(state, effects, id, method, parameters),
                None => self.notification(state, effects, method, parameters),
            }
            return;
        }
        let Some(key) = id_key(meta::prop(root, "id")) else { return };
        let Some(response_method) = state.rpc.remove(&key) else { return };
        if response_method == "turn/steer" {
            if root.get("error").is_some() || root.get("result").is_none() {
                effects.push(Effect::Warning(strings::get("permission.error.questionGone")));
            }
            return;
        }
        let result = meta::prop(root, "result").filter(|r| r.is_object());
        let Some(result) = result.filter(|_| meta::prop(root, "error").is_none()) else {
            let detail = meta::prop(root, "error")
                .and_then(|err| meta::text(err, "message"))
                .map(|m| clean(Some(m), 1024, false))
                .filter(|m| !m.is_empty());
            let message = match detail {
                Some(detail) => format!("Codex {response_method} failed: {detail}"),
                None => format!("Codex {response_method} failed. Check CLI version, authentication and permissions."),
            };
            self.fail_closed(state, effects, &message);
            return;
        };
        let settings = self.request.settings();
        match response_method.as_str() {
            "initialize" => {
                state.initialized = true;
                self.send(&json!({"method": "initialized"}));
                let mut parameters = Map::new();
                parameters.insert("cwd".into(), Value::String(self.workspace.clone()));
                parameters.insert("approvalPolicy".into(), Value::String("on-request".into()));
                parameters.insert("approvalsReviewer".into(), Value::String("user".into()));
                parameters.insert("sandbox".into(), Value::String("workspace-write".into()));
                if self.request.model != "default" {
                    parameters.insert("model".into(), Value::String(self.request.model.clone()));
                }
                match &self.request.resume_id {
                    Some(resume) => {
                        parameters.insert("threadId".into(), Value::String(resume.clone()));
                        parameters.insert("excludeTurns".into(), Value::Bool(true));
                        self.call(state, "thread/resume", Value::Object(parameters));
                    }
                    None => self.call(state, "thread/start", Value::Object(parameters)),
                }
            }
            "thread/start" | "thread/resume" => {
                let thread = meta::text_of(meta::prop(result, "thread"), "id");
                let Some(thread) = thread.filter(|t| wire::identifier(t)) else {
                    self.fail_closed(state, effects, "Codex thread identifier did not match.");
                    return;
                };
                if self.request.resume_id.as_deref().is_some_and(|resume| resume != thread) {
                    self.fail_closed(state, effects, "Codex thread identifier did not match.");
                    return;
                }
                state.thread_id = Some(thread.to_string());
                Self::legacy(effects, &json!({"type": "thread.started", "thread_id": thread}));
                self.start_turn(state, &settings);
            }
            "turn/start" => {
                let turn = meta::text_of(meta::prop(result, "turn"), "id");
                let Some(turn) = turn.filter(|t| wire::identifier(t) && state.turn_id.as_deref().is_none_or(|known| known == *t)) else {
                    self.fail_closed(state, effects, "Codex turn identifier did not match.");
                    return;
                };
                if state.turn_id.is_none() {
                    state.turn_id = Some(turn.to_string());
                    Self::legacy(effects, &json!({"type": "turn.started"}));
                }
                state.awaiting_turn = false;
                state.ready = true;
            }
            _ => {}
        }
    }

    fn start_turn(&self, state: &mut State, settings: &mighty_core::model::RunSettings) {
        let mut input = vec![json!({"type": "text", "text": self.prompt})];
        input.extend(self.images.iter().map(|path| json!({"type": "localImage", "path": path})));
        self.start_with_input(state, settings, input);
    }

    fn start_with_input(&self, state: &mut State, settings: &mighty_core::model::RunSettings, input: Vec<Value>) {
        let roots: Vec<Value> = match &self.request.delegation_worktree_root {
            Some(root) => vec![Value::String(self.workspace.clone()), Value::String(root.clone())],
            None => vec![Value::String(self.workspace.clone())],
        };
        let mut parameters = Map::new();
        parameters.insert("threadId".into(), state.thread_id.clone().map(Value::String).unwrap_or(Value::Null));
        parameters.insert("input".into(), Value::Array(input));
        parameters.insert("cwd".into(), Value::String(self.workspace.clone()));
        parameters.insert("approvalPolicy".into(), Value::String("on-request".into()));
        parameters.insert("approvalsReviewer".into(), Value::String("user".into()));
        parameters.insert(
            "sandboxPolicy".into(),
            json!({"type": "workspaceWrite", "writableRoots": roots, "networkAccess": settings.network_access}),
        );
        if self.request.model != "default" {
            parameters.insert("model".into(), Value::String(self.request.model.clone()));
        }
        if settings.effort != "default" {
            parameters.insert("effort".into(), Value::String(settings.effort.clone()));
        }
        if settings.fast_mode {
            parameters.insert("serviceTier".into(), Value::String("fast".into()));
        }
        state.awaiting_turn = true;
        self.call(state, "turn/start", Value::Object(parameters));
    }

    fn notification(&self, state: &mut State, effects: &mut Vec<Effect>, method: &str, parameters: &Value) {
        let Some(thread) = state.thread_id.clone() else { return };
        if meta::text(parameters, "threadId") != Some(thread.as_str()) {
            return;
        }
        if method == "serverRequest/resolved"
            && let Some(key) = id_key(meta::prop(parameters, "requestId"))
        {
            let resolved: Vec<String> = state
                .pending
                .iter()
                .filter(|(_, p)| id_key(Some(&p.rpc_id)).as_deref() == Some(key.as_str()))
                .map(|(id, _)| id.clone())
                .collect();
            for id in resolved {
                Self::cancel_pending(state, effects, &id);
            }
            return;
        }
        if method == "turn/started"
            && state.awaiting_turn
            && let Some(turn) = meta::text_of(meta::prop(parameters, "turn"), "id").filter(|t| wire::identifier(t))
        {
            if state.turn_id.as_deref().is_some_and(|known| known != turn) {
                self.fail_closed(state, effects, "Codex turn notification did not match.");
                return;
            }
            if state.turn_id.is_none() {
                state.turn_id = Some(turn.to_string());
                Self::legacy(effects, &json!({"type": "turn.started"}));
            }
            return;
        }
        if state.awaiting_answer {
            return;
        }
        if method == "turn/completed" {
            let result = meta::prop(parameters, "turn");
            let Some(turn) = state.turn_id.clone() else { return };
            if meta::text_of(result, "id") != Some(turn.as_str()) {
                return;
            }
            if meta::text_of(result, "status") != Some("completed") {
                let detail = codex_error_detail(result.and_then(|r| meta::prop(r, "error")));
                let message = match detail {
                    Some(detail) => format!("Codex turn failed: {detail}"),
                    None => "Codex turn failed or was interrupted.".to_string(),
                };
                self.fail_closed(state, effects, &message);
                return;
            }
            // Only a structured message can continue a finished turn. RPC permissions
            // belong to the old turn and must never survive it.
            if let Some(id) = state.pending.iter().rev().find(|(_, p)| p.rpc_id.is_null() && p.question.is_some()).map(|(id, _)| id.clone())
            {
                let others: Vec<_> = state.pending.keys().filter(|k| **k != id).cloned().collect();
                for key in others {
                    Self::cancel_pending(state, effects, &key);
                }
                state.awaiting_answer = true;
                state.files.clear();
                // The run waits on; a call the turn left without an end stops showing its progress.
                for (_, call) in std::mem::take(&mut state.calls) {
                    Self::legacy(effects, &json!({"type": "item.updated", "item": call}));
                }
                return;
            }
            Self::complete(state, effects);
            return;
        }
        let Some(turn) = state.turn_id.clone() else { return };
        if meta::text(parameters, "turnId") != Some(turn.as_str()) {
            return;
        }
        if method == "error" && !matches!(meta::prop(parameters, "willRetry"), Some(Value::Bool(true))) {
            let detail = codex_error_detail(meta::prop(parameters, "error"))
                .or_else(|| meta::text(parameters, "message").map(|m| clean(Some(m), 1024, false)).filter(|m| !m.is_empty()));
            let message = match detail {
                Some(detail) => format!("Codex turn returned an error: {detail}"),
                None => "Codex turn returned an error.".to_string(),
            };
            self.fail_closed(state, effects, &message);
            return;
        }
        if method == "thread/tokenUsage/updated"
            && let Some(last) = meta::prop(parameters, "tokenUsage").and_then(|u| meta::prop(u, "last")).filter(|l| l.is_object())
        {
            state.usage = json!({
                "input_tokens": count(last, "inputTokens"),
                "cached_input_tokens": count(last, "cachedInputTokens"),
                "output_tokens": count(last, "outputTokens"),
            });
            return;
        }
        // The turn's plan (update_plan) as exec's todo_list item, so the checklist reads one shape (TodoProgressTracker).
        if method == "turn/plan/updated" {
            if let Some(Value::Array(plan)) = meta::prop(parameters, "plan") {
                let items: Vec<Value> = plan
                    .iter()
                    .filter_map(|step| {
                        let text = meta::text(step, "step")?;
                        let status = meta::text(step, "status");
                        Some(json!({"text": text, "completed": status == Some("completed"), "status": status}))
                    })
                    .take(MAXIMUM_TODO_ITEMS)
                    .collect();
                Self::legacy(effects, &json!({"type": "item.updated", "item": {"id": "turn-plan", "type": "todo_list", "items": items}}));
            }
            return;
        }
        // MC-528: Codex 0.180.0 follows an MCP task to its end and says its latest status.
        if method == "item/mcpToolCall/progress" {
            let call = meta::text(parameters, "itemId").and_then(|id| state.calls.get(id));
            if let (Some(call), Some(message)) = (call, meta::text(parameters, "message").filter(|m| !m.trim().is_empty())) {
                let mut call = call.clone();
                call["progress"] = Value::String(message.into());
                Self::legacy(effects, &json!({"type": "item.updated", "item": call}));
            }
            return;
        }
        let Some(item) = meta::prop(parameters, "item") else { return };
        let started = method == "item/started";
        if !started && method != "item/completed" {
            return;
        }
        let Some(item_id) = meta::text(item, "id") else { return };
        let message_questions = !started
            && meta::text(item, "type") == Some("agentMessage")
            && item.get("questions").and_then(Value::as_array).is_some_and(|q| !q.is_empty());
        if message_questions
            && (meta::text(parameters, "turnId") != state.turn_id.as_deref()
                || state.turn_id.is_none()
                || state.seen.len() >= 2048
                || !state.seen.insert(format!("message:{item_id}")))
        {
            return;
        }
        if !started {
            let ended: Vec<String> =
                state.pending.iter().filter(|(_, p)| p.display.tool_use_id == item_id).map(|(id, _)| id.clone()).collect();
            for id in ended {
                Self::cancel_pending(state, effects, &id);
            }
        }
        if meta::text(item, "type") == Some("fileChange") {
            // C# measures the item's raw text; this is its compact form (escapes and spacing may differ).
            if started && state.files.len() < 128 && item.to_string().len() <= MAXIMUM_INPUT_BYTES {
                state.files.insert(item_id.to_string(), item.clone());
            }
            if !started {
                state.files.remove(item_id);
            }
        }
        if message_questions && !self.ask(state, effects, &Value::Null, method, parameters) {
            effects.push(Effect::Warning(copy::declined_elicitation()));
        }
        if let Some(mapped) = legacy_item(item) {
            if mapped["type"] == "mcp_tool_call" {
                if !started {
                    state.calls.remove(item_id);
                } else if state.calls.len() < 128 {
                    let mut call = mapped.clone();
                    // The row keeps the words it was made with when the arguments are too long to hold.
                    if item.to_string().len() > MAXIMUM_INPUT_BYTES {
                        call["arguments"] = Value::Null;
                    }
                    state.calls.insert(item_id.to_string(), call);
                }
            }
            Self::legacy(effects, &json!({"type": if started { "item.started" } else { "item.completed" }, "item": mapped}));
        }
    }

    fn server_request(&self, state: &mut State, effects: &mut Vec<Effect>, raw_id: &Value, method: &str, parameters: &Value) {
        let Some(key) = id_key(Some(raw_id)) else {
            self.fail_closed(state, effects, "Invalid Codex request identifier.");
            return;
        };
        if !state.seen.insert(key) {
            self.fail_closed(state, effects, "Duplicate Codex approval request.");
            return;
        }
        if state.seen.len() > 2048 {
            self.fail_closed(state, effects, "Too many Codex approval requests.");
            return;
        }
        let belongs = matches!((&state.thread_id, &state.turn_id), (Some(thread), Some(turn))
            if meta::text(parameters, "threadId") == Some(thread.as_str())
                && (meta::text(parameters, "turnId") == Some(turn.as_str())
                    // MC-347: app-server sends a form it cannot tie to a turn with `turnId: null`; it still belongs to this thread.
                    || (method == questions::FORM && parameters.get("turnId").is_some_and(Value::is_null))));
        if state.awaiting_answer || !belongs {
            self.rpc_error(raw_id, "Request does not belong to the active thread and turn.");
            return;
        }
        if method == "item/permissions/requestApproval" {
            self.reply(raw_id, json!({"permissions": {}, "scope": "turn"}));
            return;
        }
        if matches!(method, questions::INPUT | questions::FORM) {
            // A Codex tool confirmation is not an empty questionnaire. Never reinterpret an
            // unsupported approval as a form that could accept an arbitrary reply.
            let shown = if method == questions::FORM && parameters["_meta"]["codex_approval_kind"] == "mcp_tool_call" {
                self.confirm_computer(state, effects, raw_id, parameters)
            } else {
                self.ask(state, effects, raw_id, method, parameters)
            };
            if !shown {
                self.decline(raw_id, method);
                effects.push(Effect::Warning(copy::declined_elicitation()));
            }
            return;
        }
        let command = method == "item/commandExecution/requestApproval";
        if !command && method != "item/fileChange/requestApproval" {
            self.rpc_error(raw_id, "This host does not support this request.");
            effects.push(Effect::Warning("Unsupported Codex input request was declined.".into()));
            return;
        }
        let item_id = meta::text(parameters, "itemId");
        let Some(item_id) = item_id.filter(|i| wire::identifier(i) && state.pending.len() < MAXIMUM_PENDING) else {
            self.reply(raw_id, json!({"decision": "decline"}));
            return;
        };
        let mut input = parameters.as_object().cloned().unwrap_or_default();
        let mut can_allow;
        if command {
            can_allow = meta::text(parameters, "command").is_some_and(|c| !c.is_empty())
                && absolute_path(meta::text(parameters, "cwd"))
                && (meta::prop(parameters, "kind").is_none() || meta::text(parameters, "kind") == Some("command"));
        } else {
            let changes = state.files.get(item_id).and_then(|file| meta::prop(file, "changes"));
            let list = match changes {
                Some(Value::Array(list)) => Some(list),
                _ => None,
            };
            input.insert("changes".into(), Value::Array(list.cloned().unwrap_or_default()));
            can_allow = list.is_some_and(|list| {
                !list.is_empty()
                    && list.iter().all(|c| {
                        meta::text(c, "path").is_some_and(|p| !p.is_empty())
                            && matches!(meta::prop(c, "diff"), Some(Value::String(_)))
                            && meta::prop(c, "kind").is_some_and(Value::is_object)
                    })
            });
            if !meta::absent_or_null(parameters, "grantRoot") {
                can_allow = false;
            }
        }
        if !meta::absent_or_null(parameters, "availableDecisions") {
            can_allow &= matches!(meta::prop(parameters, "availableDecisions"), Some(Value::Array(decisions))
                if decisions.iter().any(|d| d.as_str() == Some("accept")));
        }
        // The default encoder visibly escapes Unicode format characters, bidi overrides among them.
        let display = indented(&Value::Object(input));
        if display.len() > MAXIMUM_INPUT_BYTES {
            self.reply(raw_id, json!({"decision": "decline"}));
            effects.push(Effect::Warning("Codex approval contents exceeded the complete-display limit.".into()));
            return;
        }
        let computer_use = if command {
            meta::text(parameters, "command").map(|cmd| {
                crate::computer_use::evaluate_command(
                    cmd,
                    &crate::computer_use::RunPolicyContext {
                        permission_mode: self.request.settings().permission_mode,
                        unattended: self.request.unattended,
                        provider: "codex".into(),
                    },
                )
            })
        } else {
            None
        };
        if let Some(crate::computer_use::PolicyDecision::Deny(deny_reason)) = &computer_use {
            self.reply(raw_id, json!({"decision": "decline"}));
            effects.push(Effect::Warning(deny_reason.user_warning()));
            return;
        }
        let (tool, default_summary) =
            if command { ("command_execution", "Command execution approval") } else { ("file_change", "File change approval") };
        let summary_owned;
        let summary = match &computer_use {
            Some(crate::computer_use::PolicyDecision::AllowWithApproval(pres)) => {
                summary_owned = pres.summary.clone();
                summary_owned.as_str()
            }
            _ => default_summary,
        };
        let mut value = ToolPermissionRequest::new(&wire::new_id(), &self.request.session_id, item_id, tool, &display, summary);
        let mut reason_text = if can_allow {
            clean(Some(meta::text(parameters, "reason").unwrap_or("")), 8192, false)
        } else {
            "The full command or diff is unavailable, or this request does not support a one-time approval.".into()
        };
        if let Some(crate::computer_use::PolicyDecision::AllowWithApproval(pres)) = &computer_use {
            if !reason_text.is_empty() {
                reason_text.push_str("\n\n");
            }
            reason_text.push_str(&pres.safety_note);
        }
        value.reason = Some(reason_text);
        value.can_allow = can_allow;
        Self::queue_approval(state, effects, raw_id, method, parameters, value);
    }

    // MC-400. Only the two local host tools can reach this card. The host still validates the
    // active turn, checks the selected target and asks the person before accessing the desktop.
    fn confirm_computer(&self, state: &mut State, effects: &mut Vec<Effect>, id: &Value, params: &Value) -> bool {
        if state.pending.len() >= MAXIMUM_PENDING
            || !crate::manager::interactive_computer_request(&self.request)
            || self.request.provider != "codex"
            || self.request.settings().permission_mode != "onRequest"
            || !params["turnId"].is_string()
            || !params["environmentId"].is_null()
            || params["serverName"] != "mighty-terminal"
            || params["mode"] != "form"
            || params["requestedSchema"] != json!({"type":"object","properties":{}})
        {
            return false;
        }
        let meta = &params["_meta"];
        let Some(
            name @ ("mighty_computer"
            | "mighty_browser_research"
            | crate::computer_use::web_test::TOOL
            | crate::computer_use::shared_tab::TOOL),
        ) = meta["tool_name"].as_str()
        else {
            return false;
        };
        let input = &meta["tool_params"];
        if !self.request.local_computer_actions.as_ref().is_some_and(|chat| chat.permits_call(name, input)) {
            return false;
        }
        let policy = crate::computer_use::RunPolicyContext {
            permission_mode: self.request.settings().permission_mode,
            unattended: self.request.unattended,
            provider: self.request.provider.clone(),
        };
        let crate::computer_use::PolicyDecision::AllowWithApproval(presentation) =
            crate::computer_use::evaluate_tool_call(name, input, &policy)
        else {
            return false;
        };
        let display = indented(input);
        if display.len() > MAXIMUM_INPUT_BYTES {
            return false;
        }
        let tool = format!("mcp__mighty-terminal__{name}");
        let mut value =
            ToolPermissionRequest::new(&wire::new_id(), &self.request.session_id, &wire::new_id(), &tool, &display, &presentation.summary);
        value.reason = Some(presentation.safety_note);
        // These approvals cannot be restored. Keep only the method and the displayed arguments.
        Self::queue_approval(state, effects, id, questions::FORM, &Value::Null, value);
        true
    }

    fn queue_approval(
        state: &mut State,
        effects: &mut Vec<Effect>,
        raw_id: &Value,
        method: &str,
        parameters: &Value,
        value: ToolPermissionRequest,
    ) {
        let frame = json!({"id": raw_id, "method": method, "params": parameters});
        state.pending.insert(value.id.clone(), Pending { question: None, rpc_id: raw_id.clone(), display: value.clone(), frame });
        effects.push(Effect::Activity(value.clone(), "waiting".into()));
        effects.push(Effect::Emit(value));
    }

    /// MC-38: what a later app needs to take this turn up where this app let go of it (the background daemon keeps the CLI running):
    /// the thread and turn, the calls still unanswered, the requests still waiting as the CLI sent them, and the file changes a later
    /// approval may name, within `budget` bytes. A waiting request that does not fit is declined here, so the CLI never waits on a card
    /// no app can show. Called once the run's last line was read.
    pub fn kept(&self, budget: usize) -> Value {
        let mut effects = Vec::new();
        let kept = {
            let mut state = lock(&self.state);
            let mut used = 0usize;
            let mut requests = Vec::new();
            let ids: Vec<String> = state.pending.keys().cloned().collect();
            for id in ids {
                let frame = state.pending[&id].frame.to_string();
                if !state.pending[&id].computer_confirmation() && used + frame.len() <= budget {
                    used += frame.len();
                    requests.push(Value::String(frame));
                } else if let Some(ask) = state.pending.shift_remove(&id) {
                    self.decline(&ask.rpc_id, ask.frame["method"].as_str().unwrap_or(""));
                    effects.push(Effect::Warning(strings::get("run.notice.keptRequestDeclined")));
                }
            }
            let mut files = Map::new();
            for (item, value) in &state.files {
                let size = value.to_string().len();
                if used + size <= budget {
                    used += size;
                    files.insert(item.clone(), value.clone());
                }
            }
            let mut calls = Map::new();
            for (item, value) in &state.calls {
                let size = value.to_string().len();
                if used + size <= budget {
                    used += size;
                    calls.insert(item.clone(), value.clone());
                }
            }
            json!({
                "threadId": state.thread_id,
                "turnId": state.turn_id,
                "sequence": state.sequence,
                "rpc": state.rpc,
                "started": state.started,
                "initialized": state.initialized,
                "ready": state.ready,
                "awaitingTurn": state.awaiting_turn,
                "turnCompleted": state.turn_completed,
                "awaitingAnswer": state.awaiting_answer,
                "closed": state.closed,
                "usage": state.usage,
                "files": files,
                "calls": calls,
                "requests": requests,
            })
        };
        self.run(effects);
        kept
    }

    /// MC-38: the turn an earlier app let go of, taken up where it stopped ([`CodexApprovalChannel::kept`]): nothing is written for
    /// the handshake (the CLI had it), and each request still waiting is asked again on its card.
    pub fn restore(&self, kept: &Value) {
        let mut effects = Vec::new();
        {
            let mut state = lock(&self.state);
            let text = |name: &str| kept.get(name).and_then(Value::as_str).filter(|t| wire::identifier(t)).map(str::to_string);
            let flag = |name: &str| kept.get(name).and_then(Value::as_bool).unwrap_or(false);
            state.thread_id = text("threadId");
            state.turn_id = text("turnId");
            state.sequence = kept.get("sequence").and_then(Value::as_u64).unwrap_or(0);
            if let Some(Value::Object(rpc)) = kept.get("rpc") {
                state.rpc = rpc.iter().filter_map(|(key, method)| Some((key.clone(), method.as_str()?.to_string()))).collect();
            }
            // Never started again: the CLI had its `initialize`.
            state.started = true;
            state.initialized = flag("initialized");
            state.ready = flag("ready");
            state.awaiting_turn = flag("awaitingTurn");
            state.turn_completed = flag("turnCompleted");
            state.awaiting_answer = flag("awaitingAnswer");
            state.closed = flag("closed");
            if let Some(usage) = kept.get("usage").filter(|u| u.is_object()) {
                state.usage = usage.clone();
            }
            if let Some(Value::Object(files)) = kept.get("files") {
                for (item, value) in files.iter().take(128) {
                    state.files.insert(item.clone(), value.clone());
                }
            }
            if let Some(Value::Object(calls)) = kept.get("calls") {
                state.calls = calls.iter().take(128).map(|(item, value)| (item.clone(), value.clone())).collect();
            }
            for frame in kept.get("requests").and_then(Value::as_array).into_iter().flatten() {
                let Some(root) = frame.as_str().and_then(|f| serde_json::from_str::<Value>(f).ok()) else { continue };
                if state.closed {
                    break;
                }
                if root.get("method").and_then(Value::as_str) == Some("item/completed") {
                    // Reopen the card without replaying an old transcript entry.
                    let params = &root["params"];
                    if state.thread_id.is_some()
                        && state.turn_id.is_some()
                        && meta::text(params, "threadId") == state.thread_id.as_deref()
                        && meta::text(params, "turnId") == state.turn_id.as_deref()
                        && let Some(id) = meta::text(&params["item"], "id")
                        && state.seen.insert(format!("message:{id}"))
                    {
                        self.ask(&mut state, &mut effects, &Value::Null, "item/completed", params);
                    }
                } else {
                    self.receive_frame(&mut state, &mut effects, &root);
                }
            }
        }
        self.run(effects);
    }

    fn ask(&self, state: &mut State, effects: &mut Vec<Effect>, rpc_id: &Value, method: &str, parameters: &Value) -> bool {
        if state.pending.len() >= MAXIMUM_PENDING {
            return false;
        }
        let Some((question, display)) = Question::read(method, parameters, &self.request.session_id) else { return false };
        let mut frame = json!({"method":method,"params":parameters});
        if !rpc_id.is_null() {
            frame["id"] = rpc_id.clone();
        } else {
            // A restored asynchronous card must not replay the assistant's prose.
            frame["params"]["item"]["text"] = json!("");
        }
        state
            .pending
            .insert(display.id.clone(), Pending { rpc_id: rpc_id.clone(), display: display.clone(), frame, question: Some(question) });
        effects.push(Effect::Emit(display));
        true
    }

    fn decline(&self, id: &Value, method: &str) {
        match method {
            questions::FORM => self.reply(id, json!({"action":"decline","content":null,"_meta":null})),
            questions::INPUT => self.reply(id, json!({"answers":{}})),
            "item/completed" => (),
            _ => self.reply(id, json!({"decision":"decline"})),
        }
    }

    pub fn answer_questions(&self, id: &str, answers: &IndexMap<String, UserQuestionAnswer>) -> Result<()> {
        let mut state = lock(&self.state);
        let gone = || RunError::State(copy::already_settled());
        let ask = state.pending.get(id).filter(|_| !state.closed).ok_or_else(gone)?;
        let question = ask.question.as_ref().ok_or_else(gone)?;
        let result = question.result(&ask.display, answers)?;
        let ask = state.pending.shift_remove(id).ok_or_else(gone)?;
        if state.awaiting_answer && ask.rpc_id.is_null() {
            state.awaiting_answer = false;
            state.turn_id = None;
            state.usage = json!({});
            self.start_with_input(&mut state, &self.request.settings(), vec![json!({"type":"text","text":result,"text_elements":[]})]);
        } else if ask.rpc_id.is_null() {
            let params = json!({"threadId":state.thread_id,"expectedTurnId":state.turn_id,"input":[{"type":"text","text":result,"text_elements":[]}]});
            self.call(&mut state, "turn/steer", params);
        } else {
            self.reply(&ask.rpc_id, result);
        }
        drop(state);
        self.run(vec![Effect::Emit(ToolPermissionRequest { state: "answered".into(), ..ask.display })]);
        Ok(())
    }

    /// `Respond`: 이번만 허용 / 거부 for the displayed action only.
    pub fn respond(&self, id: &str, allow: bool) -> Result<()> {
        let mut effects = Vec::new();
        {
            let mut state = lock(&self.state);
            if state.closed || !state.pending.contains_key(id) {
                return Err(RunError::State(copy::already_settled()));
            }
            if allow && !state.pending[id].display.can_allow {
                return Err(RunError::State(copy::cannot_allow()));
            }
            let Some(ask) = state.pending.shift_remove(id) else { return Err(RunError::State(copy::already_settled())) };
            if ask.question.is_some() || !allow {
                self.decline(&ask.rpc_id, ask.frame["method"].as_str().unwrap_or(""));
            } else if ask.computer_confirmation() {
                // Omitting persist is deliberate. No session-wide or permanent grant.
                self.reply(&ask.rpc_id, json!({"action":"accept","content":{}}));
            } else {
                self.reply(&ask.rpc_id, json!({"decision":"accept"}));
            }
            let value = ToolPermissionRequest { state: if allow { "allowed" } else { "denied" }.into(), ..ask.display };
            effects.push(Effect::Activity(value.clone(), if allow { "running" } else { "error" }.into()));
            effects.push(Effect::Emit(value));
            if state.awaiting_answer {
                Self::complete(&mut state, &mut effects);
            }
        }
        self.run(effects);
        Ok(())
    }

    fn complete(state: &mut State, effects: &mut Vec<Effect>) {
        Self::legacy(effects, &json!({"type":"turn.completed","usage":state.usage.clone()}));
        state.awaiting_answer = false;
        state.turn_completed = true;
        Self::cancel_all_locked(state, effects);
        effects.push(Effect::Completed);
    }

    fn cancel_pending(state: &mut State, effects: &mut Vec<Effect>, id: &str) {
        if let Some(ask) = state.pending.shift_remove(id) {
            let value = ToolPermissionRequest { state: "cancelled".into(), ..ask.display };
            effects.push(Effect::Activity(value.clone(), "stopped".into()));
            effects.push(Effect::Emit(value));
        }
    }

    fn cancel_all_locked(state: &mut State, effects: &mut Vec<Effect>) {
        if state.closed {
            return;
        }
        state.closed = true;
        state.files.clear();
        state.calls.clear();
        state.rpc.clear();
        let ids: Vec<String> = state.pending.keys().cloned().collect();
        for id in ids {
            Self::cancel_pending(state, effects, &id);
        }
    }

    /// `CancelAll`: the channel closes and every waiting request settles as cancelled.
    pub fn cancel_all(&self) {
        let mut effects = Vec::new();
        Self::cancel_all_locked(&mut lock(&self.state), &mut effects);
        self.run(effects);
    }

    fn fail_closed(&self, state: &mut State, effects: &mut Vec<Effect>, message: &str) {
        if state.closed {
            return;
        }
        state.failed = true;
        Self::cancel_all_locked(state, effects);
        effects.push(Effect::Fail(message.into()));
    }

    fn call(&self, state: &mut State, method: &str, parameters: Value) {
        state.sequence += 1;
        let id = format!("mighty-{}", state.sequence);
        state.rpc.insert(format!("s:{id}"), method.into());
        self.send(&json!({"id": id, "method": method, "params": parameters}));
    }

    fn reply(&self, id: &Value, result: Value) {
        self.send(&json!({"id": id, "result": result}));
    }

    fn rpc_error(&self, id: &Value, message: &str) {
        self.send(&json!({"id": id, "error": {"code": -32601, "message": message}}));
    }

    fn send(&self, value: &Value) {
        (self.hooks.write)(&format!("{}\n", text_json::wire(value)));
    }

    fn legacy(effects: &mut Vec<Effect>, value: &Value) {
        effects.push(Effect::Consume(text_json::wire(value)));
    }
}

fn codex_error_detail(error: Option<&Value>) -> Option<String> {
    let error = error?;
    let message = meta::text(error, "message").map(|m| clean(Some(m), 1024, false)).unwrap_or_default();
    let info = meta::text(error, "codexErrorInfo").map(|m| clean(Some(m), 128, false)).unwrap_or_default();
    match (message.is_empty(), info.is_empty()) {
        (true, true) => None,
        (false, true) => Some(message),
        (true, false) => Some(info),
        (false, false) => Some(format!("{message} ({info})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_display_is_indented_with_the_default_encoder() {
        let nl = os::new_line();
        assert_eq!(
            indented(&json!({"a": [1, "é"], "b": {}})),
            format!("{{{nl}  \"a\": [{nl}    1,{nl}    \"\\u00E9\"{nl}  ],{nl}  \"b\": {{}}{nl}}}")
        );
        assert_eq!(indented(&json!({"x": "\u{202E}<"})), format!("{{{nl}  \"x\": \"\\u202E\\u003C\"{nl}}}"));
    }

    /// MC-326: the app-server's `agentMessage.phase` (snake_case, as in `exec --json`, or null) reaches the parser as it is.
    #[test]
    fn an_agent_message_keeps_its_phase() {
        use mighty_core::model::MessagePhase;
        type Heard = Arc<Mutex<Vec<(String, Option<MessagePhase>)>>>;
        let heard: Heard = Arc::default();
        let sink = heard.clone();
        let hooks = crate::parser::ParserHooks {
            assistant: Some(Arc::new(move |text, phase| sink.lock().unwrap().push((text.to_string(), phase)))),
            ..crate::parser::ParserHooks::default()
        };
        let parser = crate::parser::OutputParser::new("codex", "run", hooks);
        for (id, phase) in [("a", json!("commentary")), ("b", json!("final_answer")), ("c", Value::Null)] {
            let raw = json!({"id": id, "type": "agentMessage", "text": format!("text {id}"), "phase": phase});
            let item = legacy_item(&raw).unwrap();
            assert_eq!((item["type"].as_str(), &item["phase"]), (Some("agent_message"), &phase));
            parser.parse(&json!({"type": "item.completed", "item": item}).to_string());
        }
        assert_eq!(
            *heard.lock().unwrap(),
            [
                ("text a".to_string(), Some(MessagePhase::Commentary)),
                ("text b".to_string(), Some(MessagePhase::FinalAnswer)),
                ("text c".to_string(), None),
            ]
        );
    }
}
