//! `mighty-terminal`'s server (C# Core/AgentIO/AgentIOMcp.cs; AgentIOBinding.cs:120-139 `AgentIOTools`): `run_in_terminal`,
//! `read_latest_output`, `stop`, `open_url`, their verbatim descriptions and `Guidance`. Owner: W7-C.
//!
//! Its answers are `Wire.Json` (`JavaScriptEncoder.Default`: non-ASCII and `"&'+<>` and the backtick written `\uXXXX`); an error keeps
//! `"id":null`. Its words differ from the delegation server's on purpose (C#'s): "Parse error.", "Invalid request.", "Invalid request
//! identifier.", "Method not found.", "Unknown tool.", "Message exceeds 1 MiB.".

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

use mighty_core::json::JsonOut;
use mighty_platform::BoxFuture;
use serde_json::Value;

use super::serve::{self, Handle};
use crate::agent_io::client::CallFailed;
use crate::agent_io::tools::{self, ALL, GUIDANCE};
use crate::agent_io::wire::{Lenient, MAXIMUM_BYTES, Unreadable, raw_member};

/// `AgentIOMcp`'s transport: one tool call (the tool and its validated arguments) forwarded to the app on the pane's token; the app's
/// answer packet as its JSON text, or Err when the call could not be made or answered.
pub type TerminalTransport = Arc<dyn Fn(String, Value) -> BoxFuture<'static, Result<String, CallFailed>> + Send + Sync>;

/// The answer when the call threw (the transport failed, the app's answer was not what it should be).
pub const REFUSED_TEXT: &str = "The tool request was refused or its pane is unavailable.";

/// `AgentIOMcp`.
#[derive(Clone)]
pub struct TerminalServer {
    transport: TerminalTransport,
}

/// An answer that never reaches stdout: C# throws (a string it cannot decode, read outside a `try`), and the line is not answered.
struct Thrown;

impl From<Unreadable> for Thrown {
    fn from(_: Unreadable) -> Self {
        Thrown
    }
}

impl TerminalServer {
    pub fn new(transport: TerminalTransport) -> TerminalServer {
        TerminalServer { transport }
    }

    /// The loop's handler (`Serve(input, output, Handle, …)`).
    pub fn handler(&self) -> Handle {
        let server = self.clone();
        // Only the handler owns the senders. Dropping it at EOF or removing an id on
        // cancellation drops the corresponding IPC future and its private connection.
        let pending = Mutex::new(HashMap::<Value, oneshot::Sender<()>>::new());
        Arc::new(move |line: String| {
            let server = server.clone();
            if line.len() <= MAXIMUM_BYTES
                && let Some(document) = Lenient::parse(&line)
            {
                let msg = &document.value;
                if msg["jsonrpc"] == "2.0" && msg["method"] == "notifications/cancelled" && msg.get("id").is_none() {
                    pending.lock().unwrap_or_else(|p| p.into_inner()).remove(&msg["params"]["requestId"]);
                    return Box::pin(async { None });
                }
                if msg["jsonrpc"] == "2.0"
                    && msg["method"] == "tools/call"
                    && msg["params"]["name"].as_str().is_some_and(tools::interactive)
                    && (msg["id"].is_string() || msg["id"].is_number())
                {
                    let (tx, rx) = oneshot::channel::<()>();
                    let mut calls = pending.lock().unwrap_or_else(|p| p.into_inner());
                    calls.retain(|_, tx| !tx.is_closed());
                    if calls.insert(msg["id"].clone(), tx).is_some() {
                        // Duplicate in-flight ids cannot be safely distinguished. Stop both.
                        calls.remove(&msg["id"]);
                        return Box::pin(async { None });
                    }
                    return Box::pin(async move {
                        tokio::select! {
                            biased;
                            _ = rx => None,
                            result = server.handle(&line) => result,
                        }
                    });
                }
            }
            Box::pin(async move { server.handle(&line).await })
        })
    }

    /// `Handle(line)`: the answer line, or None (a notification, a blank line, a line C# throws on).
    pub async fn handle(&self, line: &str) -> Option<String> {
        if line.chars().all(char::is_whitespace) {
            return None;
        }
        self.answer(line).await.unwrap_or_default()
    }

    async fn answer(&self, line: &str) -> Result<Option<String>, Thrown> {
        if line.len() > MAXIMUM_BYTES {
            return Ok(Some(error("null", -32700, "Message exceeds 1 MiB.")));
        }
        let Some(document) = Lenient::parse(line) else { return Ok(Some(error("null", -32700, "Parse error."))) };
        let request = &document.value;
        let Value::Object(map) = request else { return Ok(Some(error("null", -32600, "Invalid request."))) };
        // Read in C#'s order: the method only once the version is right.
        if document.text(map.get("jsonrpc"))? != Some("2.0") {
            return Ok(Some(error("null", -32600, "Invalid request.")));
        }
        let Some(method) = document.text(map.get("method"))? else { return Ok(Some(error("null", -32600, "Invalid request."))) };
        let Some(request_id) = map.get("id") else { return Ok(None) };
        let id = match request_id {
            Value::String(text) => {
                let mut out = JsonOut::new();
                out.str(document.read(text)?);
                out.finish()
            }
            Value::Number(number) => raw_member(line, "id").unwrap_or_else(|| number.to_string()),
            _ => return Ok(Some(error("null", -32600, "Invalid request identifier."))),
        };
        let empty = Value::Object(Default::default());
        let args = match map.get("params") {
            Some(parameters @ Value::Object(_)) => parameters,
            _ => &empty,
        };
        Ok(Some(match method {
            "initialize" => {
                let version = serve::protocol_version(document.text(args.get("protocolVersion"))?);
                result(&id, |out| {
                    out.begin_object();
                    out.prop_str("protocolVersion", Some(version));
                    out.name("capabilities");
                    out.begin_object();
                    out.name("tools");
                    out.begin_object();
                    out.prop_bool("listChanged", false);
                    out.end_object();
                    out.end_object();
                    out.name("serverInfo");
                    out.begin_object();
                    out.prop_str("name", Some(crate::agent_io::binding::SERVER_NAME));
                    out.prop_str("title", Some("Mighty Code terminal and web"));
                    out.prop_str("version", Some("1.0.0"));
                    out.end_object();
                    out.prop_str("instructions", Some(GUIDANCE));
                    out.end_object();
                })
            }
            "ping" => result(&id, |out| {
                out.begin_object();
                out.end_object();
            }),
            "tools/list" => result(&id, |out| {
                out.begin_object();
                out.name("tools");
                out.begin_array();
                for tool in ALL {
                    out.begin_object();
                    out.prop_str("name", Some(tool.name));
                    out.prop_str("description", Some(tool.description));
                    out.name("inputSchema");
                    out.begin_object();
                    out.prop_str("type", Some("object"));
                    out.name("properties");
                    out.begin_object();
                    if tool.name == tools::BROWSER_CHECK {
                        // MC-48: both optional.
                        out.name("url");
                        out.begin_object();
                        out.prop_str("type", Some("string"));
                        out.end_object();
                        out.name("paths");
                        out.begin_object();
                        out.prop_str("type", Some("array"));
                        out.name("items");
                        out.begin_object();
                        out.prop_str("type", Some("string"));
                        out.end_object();
                        out.end_object();
                        // MC-164: the screen size and the theme the page is shown in.
                        for (field, words) in [("viewport", ["desktop", "phone"]), ("theme", ["light", "dark"])] {
                            out.name(field);
                            out.begin_object();
                            out.prop_str("type", Some("string"));
                            out.name("enum");
                            out.strings(&words.map(str::to_string));
                            out.end_object();
                        }
                        out.end_object();
                    } else if tool.name == tools::SHARED_TAB {
                        use mighty_run::computer_use::shared_tab::MAX_QUERY;
                        out.name("spec");
                        out.value(&serde_json::json!({
                            "type":"object", "additionalProperties":false,
                            "properties":{
                                "tab":{"type":"string","maxLength":64},
                                "query":{"type":"string","minLength":1,"maxLength":MAX_QUERY}
                            }
                        }));
                        out.end_object();
                        out.name("required");
                        out.strings(&["spec".to_string()]);
                    } else if tool.name == tools::WEB_TEST {
                        use mighty_run::computer_use::web_test::{MAX_STEPS, MAX_TEXT, ROLES};
                        out.name("spec");
                        out.value(&serde_json::json!({
                            "type":"object", "required":["url","steps"], "additionalProperties":false,
                            "properties":{
                                "url":{"type":"string","maxLength":2048},
                                "steps":{"type":"array","minItems":1,"maxItems":MAX_STEPS,"items":{
                                    "type":"object","required":["action"],"additionalProperties":false,
                                    "properties":{
                                        "action":{"type":"string","enum":["inspect","fill","click","expectText"]},
                                        "label":{"type":"string","minLength":1,"maxLength":MAX_TEXT},
                                        "value":{"type":"string","minLength":1,"maxLength":MAX_TEXT},
                                        "role":{"type":"string","enum":ROLES},
                                        "name":{"type":"string","minLength":1,"maxLength":MAX_TEXT},
                                        "text":{"type":"string","minLength":1,"maxLength":MAX_TEXT}
                                    }
                                }}
                            }
                        }));
                        out.end_object();
                        out.name("required");
                        out.strings(&["spec".to_string()]);
                    } else if matches!(tool.name, tools::COMPUTER | tools::RESEARCH) {
                        out.name("spec");
                        out.begin_object();
                        out.prop_str("type", Some("object"));
                        out.name("properties");
                        out.begin_object();
                        let fields: &[&str] = if tool.name == tools::COMPUTER {
                            &["action", "app", "window", "query", "element", "text", "room", "limit", "receipt"]
                        } else {
                            &["url", "query"]
                        };
                        for field in fields {
                            out.name(field);
                            out.begin_object();
                            out.prop_str("type", Some(if *field == "limit" { "integer" } else { "string" }));
                            if *field == "action" {
                                out.name("enum");
                                out.strings(&["apps", "open", "read", "click", "type", "chat_read", "chat_send"].map(str::to_string));
                            }
                            out.end_object();
                        }
                        out.end_object();
                        out.name("required");
                        out.strings(&[fields[0].to_string()]);
                        out.prop_bool("additionalProperties", false);
                        out.end_object();
                        out.end_object();
                        out.name("required");
                        out.strings(&["spec".to_string()]);
                    } else if matches!(tool.name, tools::CREATE_BOT | tools::UPDATE_BOT | tools::ASK_USER) {
                        // MC-65: the bot's spec, an object.
                        out.name("spec");
                        out.begin_object();
                        out.prop_str("type", Some("object"));
                        out.end_object();
                        out.end_object();
                        out.name("required");
                        out.strings(&["spec".to_string()]);
                    } else if tool.name == tools::BOT_REPORT {
                        // MC-73: the report's status, its summary and up to three {text, url} items.
                        out.name("status");
                        out.begin_object();
                        out.prop_str("type", Some("string"));
                        out.name("enum");
                        out.strings(&tools::BOT_REPORT_STATUSES.map(str::to_string));
                        out.end_object();
                        out.name("summary");
                        out.begin_object();
                        out.prop_str("type", Some("string"));
                        out.end_object();
                        out.name("items");
                        out.begin_object();
                        out.prop_str("type", Some("array"));
                        out.name("items");
                        out.begin_object();
                        out.prop_str("type", Some("object"));
                        out.name("properties");
                        out.begin_object();
                        for field in ["text", "url"] {
                            out.name(field);
                            out.begin_object();
                            out.prop_str("type", Some("string"));
                            out.end_object();
                        }
                        out.end_object();
                        out.end_object();
                        out.end_object();
                        // MC-140: the notes it keeps for its later conversations, and the ones it drops.
                        for field in ["remember", "forget"] {
                            out.name(field);
                            out.begin_object();
                            out.prop_str("type", Some("array"));
                            out.name("items");
                            out.begin_object();
                            out.prop_str("type", Some("string"));
                            out.end_object();
                            out.end_object();
                        }
                        out.end_object();
                        out.name("required");
                        out.strings(&["status".to_string(), "summary".to_string()]);
                    } else if tool.name == tools::LIST_BOTS {
                        // MC-58: no arguments.
                        out.end_object();
                    } else if tool.name == tools::ASK_BOT || tool.name == tools::BOT_ANSWER {
                        // MC-58: the bot's @handle and its request, or whether to wait for its answer.
                        // MC-444: bot_answer may name the request ask_bot returned.
                        let rest: &[(&str, &str)] = if tool.name == tools::ASK_BOT {
                            &[("prompt", "string")]
                        } else {
                            &[("wait", "boolean"), ("request", "string")]
                        };
                        for &(name, kind) in std::iter::once(&("bot", "string")).chain(rest) {
                            out.name(name);
                            out.begin_object();
                            out.prop_str("type", Some(kind));
                            out.end_object();
                        }
                        out.end_object();
                        out.name("required");
                        let required: &[String] =
                            if tool.name == tools::ASK_BOT { &["bot".to_string(), "prompt".to_string()] } else { &["bot".to_string()] };
                        out.strings(required);
                    } else {
                        out.name(tool.argument);
                        out.begin_object();
                        out.prop_str("type", Some("string"));
                        out.end_object();
                        out.end_object();
                        out.name("required");
                        out.strings(&[tool.argument.to_string()]);
                    }
                    out.prop_bool("additionalProperties", false);
                    out.end_object();
                    out.end_object();
                }
                out.end_array();
                out.end_object();
            }),
            "tools/call" => {
                let name = document.text(args.get("name"))?.unwrap_or("");
                if tools::named(name).is_none() {
                    return Ok(Some(error(&id, -32602, "Unknown tool.")));
                }
                self.call(&document, name, args, &id).await
            }
            _ => error(&id, -32601, "Method not found."),
        }))
    }

    /// The `tools/call` of a known tool: validated, forwarded, answered; anything that throws is the one refusal text.
    async fn call(&self, document: &Lenient, name: &str, args: &Value, id: &str) -> String {
        let refused = || {
            result(id, |out| {
                out.begin_object();
                out.name("content");
                out.begin_array();
                out.begin_object();
                out.prop_str("type", Some("text"));
                out.prop_str("text", Some(REFUSED_TEXT));
                out.end_object();
                out.end_array();
                out.prop_bool("isError", true);
                out.end_object();
            })
        };
        let empty = Value::Object(serde_json::Map::new());
        let input = match args.get("arguments") {
            Some(Value::Null) | None => &empty,
            Some(value) => value,
        };
        if tools::validate_in(document, name, input).is_err() {
            return refused();
        }
        let Ok(reply) = (self.transport)(name.to_string(), input.clone()).await else { return refused() };
        let Some(answer) = Lenient::parse(&reply) else { return refused() };
        let Value::Object(reply_map) = &answer.value else { return refused() };
        let success = reply_map.get("ok") == Some(&Value::Bool(true));
        // The result as the app wrote it (`GetRawText`), and as Wire.Json writes it again (`structuredContent`).
        // MC-164: a result may carry `images` ([{mimeType, data}], base64): they go out as image content, not as text.
        let mut images: Vec<(String, String)> = Vec::new();
        let (raw, value) = if success {
            let Some(value) = reply_map.get("result") else { return refused() };
            if answer.writable(value).is_err() {
                return refused();
            }
            let mut value = value.clone();
            let mut stripped = false;
            if let Some(Value::Array(list)) = value.as_object_mut().and_then(|map| map.remove("images")) {
                stripped = true;
                for image in list.iter().take(MAXIMUM_IMAGES) {
                    if let (Some(mime), Some(data)) = (image["mimeType"].as_str(), image["data"].as_str())
                        && matches!(mime, "image/png" | "image/jpeg")
                    {
                        images.push((mime.to_string(), data.to_string()));
                    }
                }
            }
            let raw = if stripped { wire(&value) } else { raw_member(&reply, "result").unwrap_or_else(|| wire(&value)) };
            (raw, value)
        } else {
            let Ok(text) = answer.text(reply_map.get("error")) else { return refused() };
            let mut object = serde_json::Map::new();
            object.insert("error".into(), Value::String(text.unwrap_or("Request failed.").to_string()));
            let value = Value::Object(object);
            (wire(&value), value)
        };
        result(id, |out| {
            out.begin_object();
            out.name("content");
            out.begin_array();
            out.begin_object();
            out.prop_str("type", Some("text"));
            out.prop_str("text", Some(&raw));
            out.end_object();
            for (mime, data) in &images {
                out.begin_object();
                out.prop_str("type", Some("image"));
                out.prop_str("data", Some(data));
                out.prop_str("mimeType", Some(mime));
                out.end_object();
            }
            out.end_array();
            out.name("structuredContent");
            out.value(&value);
            out.prop_bool("isError", !success);
            out.end_object();
        })
    }
}

/// MC-164: the most images one answer carries.
const MAXIMUM_IMAGES: usize = 3;

fn wire(value: &Value) -> String {
    let mut out = JsonOut::new();
    out.value(value);
    out.finish()
}

/// `{"jsonrpc":"2.0","id":…,"result":…}`.
fn result(id: &str, write: impl FnOnce(&mut JsonOut)) -> String {
    let mut out = JsonOut::new();
    out.begin_object();
    out.prop_str("jsonrpc", Some("2.0"));
    out.name("id");
    out.raw(id);
    out.name("result");
    write(&mut out);
    out.end_object();
    out.finish()
}

/// `{"jsonrpc":"2.0","id":…,"error":{"code":…,"message":…}}`, the id written even when null.
fn error(id: &str, code: i64, message: &str) -> String {
    let mut out = JsonOut::new();
    out.begin_object();
    out.prop_str("jsonrpc", Some("2.0"));
    out.name("id");
    out.raw(id);
    out.name("error");
    out.begin_object();
    out.prop_int("code", code);
    out.prop_str("message", Some(message));
    out.end_object();
    out.end_object();
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MC-164: a result's `images` go out as MCP image content (not as text), beside the findings as text and structured content.
    #[tokio::test]
    async fn a_browser_checks_screenshots_are_image_content_and_not_text() {
        let transport: TerminalTransport = Arc::new(|_tool, _arguments| {
            Box::pin(async {
                Ok(serde_json::json!({
                    "ok": true,
                    "result": {
                        "available": true,
                        "pages": [{"url": "http://localhost:4100/", "screenshot": "tool-1-1.png"}],
                        "images": [{"mimeType": "image/png", "data": "iVBORw0KGgo="}, {"mimeType": "text/html", "data": "x"}]
                    }
                })
                .to_string())
            })
        });
        let server = TerminalServer::new(transport);
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"mighty_browser_check","arguments":{"viewport":"phone","theme":"dark"}}}"#;
        let answer: Value = serde_json::from_str(&server.handle(line).await.unwrap()).unwrap();
        let content = answer["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2, "the text and the one image of a kind that is allowed: {answer}");
        assert_eq!(content[0]["type"], "text");
        assert!(!content[0]["text"].as_str().unwrap().contains("iVBOR"), "the picture is not text too");
        assert!(content[0]["text"].as_str().unwrap().contains("tool-1-1.png"));
        assert_eq!((content[1]["type"].as_str(), content[1]["mimeType"].as_str()), (Some("image"), Some("image/png")));
        assert_eq!(content[1]["data"], "iVBORw0KGgo=");
        assert!(answer["result"]["structuredContent"].get("images").is_none());
    }
}
