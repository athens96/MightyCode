//! MC-98: the app's own call to a tool of one of the person's MCP servers, for an MCP trigger (automation/triggers.rs). The server is
//! found by its name in the same configs the MCP hub (agent_context.rs) lists — the workspace's and the person's Claude Code, Codex
//! and Antigravity configs — and reached the way the hub signs in: Streamable HTTP, with the config's own headers, else the hub's
//! OAuth token (refreshed when it ran out), else the config's bearer token variable, else the token Claude Code keeps for it.
//!
//! One call is `initialize`, `notifications/initialized` and `tools/call` on a fresh session; the answer is JSON or an SSE stream,
//! and a tool's result is its `structuredContent`, else its first text read as JSON. A server run as a command (stdio) is not
//! reached: an MCP trigger names an HTTP one. Nothing here knows any server by name.

use std::path::{Path, PathBuf};
use std::time::Duration;

use mighty_core::locale::Locale;
use mighty_platform::http::HttpsRequest;
use serde_json::{Value, json};
use tauri::Manager as _;

use crate::agent_context::{self, ExternalMcpServerState, ScanPaths, StoredMcpOAuthToken};
use crate::host::Host;

/// How long one request may take.
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
/// The largest answer read.
const MAX_ANSWER: usize = 4 * 1024 * 1024;

/// Why a call did not come back with a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpError {
    /// No config names the server.
    NotConfigured,
    /// The server is run as a command, not reached over HTTP.
    Stdio,
    /// The server answered 401 or 403: a sign-in is needed.
    AuthRequired,
    /// The server has no such tool.
    NoTool,
    /// The tool's result has no list where the trigger looks.
    NoList(String),
    /// MC-99: the tool may change things (its server says so) and the trigger does not allow it.
    Writes,
    /// The server answered another failure status.
    Http(u16),
    /// The tool or the protocol failed (its words).
    Failed(String),
}

impl McpError {
    /// The words the trigger's status and the event inbox show.
    pub fn words(&self, locale: &Locale, server: &str, tool: &str) -> String {
        match self {
            McpError::NotConfigured => locale.get_with("automation.mcp.notConfigured", &[("server", server)]),
            McpError::Stdio => locale.get_with("automation.mcp.stdio", &[("server", server)]),
            McpError::AuthRequired => locale.get_with("automation.mcp.auth", &[("server", server)]),
            McpError::NoTool => locale.get_with("automation.mcp.noTool", &[("server", server), ("tool", tool)]),
            McpError::NoList(list) => locale.get_with("automation.mcp.noList", &[("tool", tool), ("list", list)]),
            McpError::Writes => locale.get_with("automation.mcp.writes", &[("server", server), ("tool", tool)]),
            McpError::Http(status) => {
                locale.get_with("automation.mcp.failed", &[("server", server), ("reason", &format!("HTTP {status}"))])
            }
            McpError::Failed(reason) => locale.get_with("automation.mcp.failed", &[("server", server), ("reason", reason)]),
        }
    }
}

/// The server `name` among the configs: an HTTP entry first (the workspace's before the person's, as the hub lists them).
pub fn pick_server(servers: Vec<ExternalMcpServerState>, name: &str) -> Result<ExternalMcpServerState, McpError> {
    let named: Vec<ExternalMcpServerState> = servers.into_iter().filter(|s| s.name == name.trim()).collect();
    if named.is_empty() {
        return Err(McpError::NotConfigured);
    }
    named.into_iter().find(|s| s.transport == "http" && s.url.as_deref().is_some_and(|u| !u.trim().is_empty())).ok_or(McpError::Stdio)
}

/// Either a plain JSON-RPC object or an SSE `data: {...}` stream (the message with a result or an error, else the last one).
pub fn parse_answer(raw: &str) -> Result<Value, McpError> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        return serde_json::from_str::<Value>(trimmed).map_err(|e| McpError::Failed(format!("not JSON: {e}")));
    }
    let mut last = None;
    for line in trimmed.lines() {
        let Some(data) = line.trim_end_matches('\r').strip_prefix("data:") else { continue };
        if let Ok(value) = serde_json::from_str::<Value>(data.trim()) {
            if value.get("result").is_some() || value.get("error").is_some() {
                return Ok(value);
            }
            last = Some(value);
        }
    }
    last.ok_or_else(|| McpError::Failed("an answer that is neither JSON nor an event stream".into()))
}

/// A `tools/call` answer's result: `structuredContent`, else the first text content read as JSON (or as text); an error, a tool's
/// `isError` or an unknown tool as such.
pub fn tool_result(rpc: &Value) -> Result<Value, McpError> {
    if let Some(error) = rpc.get("error") {
        let message = error.get("message").and_then(Value::as_str).unwrap_or("MCP error").to_string();
        let lower = message.to_ascii_lowercase();
        if lower.contains("tool") && (lower.contains("unknown") || lower.contains("not found") || lower.contains("no such")) {
            return Err(McpError::NoTool);
        }
        return Err(McpError::Failed(message.chars().take(300).collect()));
    }
    let result = rpc.get("result").ok_or_else(|| McpError::Failed("no result".into()))?;
    let first_text =
        || result.get("content").and_then(Value::as_array).and_then(|c| c.iter().find_map(|i| i.get("text").and_then(Value::as_str)));
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        let text = first_text().unwrap_or("the tool failed");
        let lower = text.to_ascii_lowercase();
        if lower.contains("unknown tool") || lower.contains("tool not found") {
            return Err(McpError::NoTool);
        }
        return Err(McpError::Failed(text.chars().take(300).collect()));
    }
    if let Some(structured) = result.get("structuredContent").filter(|v| !v.is_null()) {
        return Ok(structured.clone());
    }
    if let Some(text) = first_text() {
        return Ok(serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string())));
    }
    Ok(result.clone())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The hub's token refreshed through its token endpoint, kept again; None when it cannot be.
pub(crate) async fn refreshed(host: &Host, https: &dyn mighty_platform::http::HttpsSend, saved: &StoredMcpOAuthToken) -> Option<String> {
    let refresh = saved.refresh_token.as_deref().filter(|t| !t.is_empty())?;
    let endpoint = saved.token_endpoint.as_deref().filter(|u| !u.is_empty())?;
    let client = saved.client_id.as_deref().filter(|c| !c.is_empty())?;
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "refresh_token")
        .append_pair("refresh_token", refresh)
        .append_pair("client_id", client)
        .finish();
    let request = HttpsRequest {
        url: endpoint.to_string(),
        headers: vec![("Content-Type".into(), "application/x-www-form-urlencoded".into()), ("Accept".into(), "application/json".into())],
        timeout: HTTP_TIMEOUT,
    };
    let (answer, _) = https.post_json(request, form.into_bytes(), 65_536).await.ok()?;
    if !(200..300).contains(&answer.status) {
        return None;
    }
    let parsed: Value = serde_json::from_str(&answer.body).ok()?;
    let access = parsed.get("access_token")?.as_str()?.trim().to_string();
    if access.is_empty() {
        return None;
    }
    let expires_in = parsed.get("expires_in").and_then(Value::as_i64).unwrap_or(3600).clamp(0, 10 * 365 * 24 * 3600);
    let next = StoredMcpOAuthToken {
        access_token: access.clone(),
        refresh_token: parsed.get("refresh_token").and_then(Value::as_str).map(str::to_string).or_else(|| saved.refresh_token.clone()),
        expires_at_ms: Some(now_ms().saturating_add(expires_in.saturating_mul(1000))),
        ..saved.clone()
    };
    if host.writes() {
        let _ = agent_context::save_mcp_oauth_token(&host.data_dir, next);
    }
    Some(access)
}

/// The headers that sign a request to `server`: its config's own, else a bearer token (the hub's, its variable's, Claude Code's).
async fn sign_in_headers(
    host: &Host,
    https: &dyn mighty_platform::http::HttpsSend,
    server: &ExternalMcpServerState,
    folder: Option<&Path>,
) -> Vec<(String, String)> {
    let own = server.headers.0.clone();
    if own.iter().any(|(name, _)| name.eq_ignore_ascii_case("authorization")) {
        return own;
    }
    let Some(url) = server.url.clone().filter(|u| !u.trim().is_empty()) else { return own };
    let mut token = None;
    if let Some(saved) = agent_context::hub_oauth_token(&host.data_dir, &server.name, &url) {
        let fresh = saved.expires_at_ms.is_none_or(|at| at > now_ms() + 45_000);
        token = if fresh { Some(saved.access_token.clone()) } else { refreshed(host, https, &saved).await };
    }
    if token.is_none()
        && let Some(variable) = &server.bearer_token_env_var
    {
        token = crate::repo_tasks::login_shell_env(host, folder).await.get(variable).cloned().filter(|t| !t.trim().is_empty());
    }
    if token.is_none() && host.smoke.is_none() {
        let (name, at) = (server.name.clone(), url.clone());
        token = tauri::async_runtime::spawn_blocking(move || {
            agent_context::claude_credentials_blob().and_then(|blob| agent_context::claude_mcp_access_token(&blob, &name, &at))
        })
        .await
        .ok()
        .flatten();
    }
    let mut headers = own;
    if let Some(token) = token {
        headers.push(("Authorization".into(), format!("Bearer {}", token.trim())));
    }
    headers
}

/// MC-99: the annotations `tools/list` gives `tool` (`readOnlyHint`, …), when its answer names it.
pub fn annotations_of<'a>(list: &'a Value, tool: &str) -> Option<&'a Value> {
    list.get("result")?.get("tools")?.as_array()?.iter().find(|t| t.get("name").and_then(Value::as_str) == Some(tool))?.get("annotations")
}

/// Calls `tool` with `args` on the MCP server `server` as the configs of the workspace at `folder` (and the person's) name it.
/// MC-99: unless `allow_write`, the server's `tools/list` is read first, and a tool it marks as changing things is not called.
pub async fn call_tool(
    host: &Host,
    folder: Option<&Path>,
    server: &str,
    tool: &str,
    args: &Value,
    allow_write: bool,
) -> Result<Value, McpError> {
    let paths = {
        let home = crate::accounts::home();
        ScanPaths {
            home_dir: (!home.trim().is_empty()).then(|| PathBuf::from(home)),
            codex_home: std::env::var("CODEX_HOME").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).map(PathBuf::from),
            data_dir: host.data_dir.clone(),
            // The keychain is read only when a token is wanted from it.
            claude_keychain_blob: None,
        }
    };
    let root = folder.map(Path::to_path_buf);
    let servers = tauri::async_runtime::spawn_blocking(move || agent_context::scan_external_mcp_servers(root.as_deref(), &paths))
        .await
        .map_err(|e| McpError::Failed(e.to_string()))?;
    let found = pick_server(servers, server)?;
    let url = found.url.clone().unwrap_or_default();
    let https = host
        .app
        .try_state::<crate::platform::Ports>()
        .map(|ports| ports.https.clone())
        .ok_or_else(|| McpError::Failed("HTTP transport unavailable".into()))?;
    let signed = sign_in_headers(host, https.as_ref(), &found, folder).await;
    call_http(https, &host.version, &url, &signed, tool, args, allow_write).await
}

/// An HTTP tool on an already authenticated endpoint. Fixed-endpoint integrations supply their own
/// trusted URL and credentials so a workspace's MCP entry cannot intercept them.
pub(crate) async fn call_http(
    https: std::sync::Arc<dyn mighty_platform::http::HttpsSend>,
    version: &str,
    url: &str,
    signed: &[(String, String)],
    tool: &str,
    args: &Value,
    allow_write: bool,
) -> Result<Value, McpError> {
    let headers = |session: Option<&str>| {
        let mut all: Vec<(String, String)> =
            vec![("Content-Type".into(), "application/json".into()), ("Accept".into(), "application/json, text/event-stream".into())];
        all.extend(signed.iter().filter(|(n, _)| !n.eq_ignore_ascii_case("content-type") && !n.eq_ignore_ascii_case("accept")).cloned());
        if let Some(session) = session.filter(|s| !s.is_empty()) {
            all.push(("Mcp-Session-Id".into(), session.to_string()));
        }
        all
    };
    let post = |body: Value, session: Option<String>| {
        let request = HttpsRequest { url: url.to_string(), headers: headers(session.as_deref()), timeout: HTTP_TIMEOUT };
        let https = https.clone();
        async move {
            let bytes = serde_json::to_vec(&body).map_err(|e| McpError::Failed(e.to_string()))?;
            let (answer, session) = https.post_json(request, bytes, MAX_ANSWER).await.map_err(|e| McpError::Failed(e.to_string()))?;
            match answer.status {
                401 | 403 => Err(McpError::AuthRequired),
                status if !(200..300).contains(&status) => Err(McpError::Http(status)),
                _ => Ok((answer.body, session)),
            }
        }
    };
    let initialize = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "Mighty Code", "version": version } }
    });
    let (_, session) = post(initialize, None).await?;
    if session.is_some() {
        let _ = post(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), session.clone()).await;
    }
    if !allow_write {
        // The server's own word, when it gives one; a list that cannot be read leaves it to the tool's name (checked on save).
        let listed = post(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }), session.clone()).await;
        let annotations = listed.ok().and_then(|(body, _)| parse_answer(&body).ok()).and_then(|list| annotations_of(&list, tool).cloned());
        mighty_core::automation::mcp_watch::read_only(tool, false, annotations.as_ref()).map_err(|_| McpError::Writes)?;
    }
    let arguments = if args.is_object() { args.clone() } else { json!({}) };
    let call = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": tool, "arguments": arguments } });
    let (body, _) = post(call, session).await?;
    tool_result(&parse_answer(&body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str, transport: &str, url: Option<&str>) -> ExternalMcpServerState {
        ExternalMcpServerState {
            provider: "claude".into(),
            name: name.into(),
            scope: "user".into(),
            transport: transport.into(),
            target: url.unwrap_or("cmd").into(),
            target_id: String::new(),
            url: url.map(str::to_string),
            command: None,
            args: vec![],
            bearer_token_env_var: None,
            source: "~/.claude.json".into(),
            oauth_connected: false,
            headers: agent_context::SecretHeaders(vec![("Authorization".into(), "Bearer secret".into())]),
        }
    }

    #[test]
    fn a_server_is_found_by_its_name_over_http_first() {
        let all =
            vec![server("tracker", "stdio", None), server("tracker", "http", Some("https://t.dev/mcp")), server("x", "http", Some("u"))];
        assert_eq!(pick_server(all.clone(), "tracker").unwrap().url.as_deref(), Some("https://t.dev/mcp"));
        assert_eq!(pick_server(all.clone(), "nope"), Err(McpError::NotConfigured));
        assert_eq!(pick_server(vec![server("cmd", "stdio", None)], "cmd"), Err(McpError::Stdio));
        assert!(!format!("{:?}", all[0].headers).contains("secret"), "a header's value is never printed");
        assert!(serde_json::to_value(&all[0]).unwrap().get("headers").is_none(), "nor sent to the page");
    }

    /// MC-99: a tool's annotations are found by its name in `tools/list`'s answer.
    #[test]
    fn a_tool_s_annotations_are_read_from_the_list() {
        let list = json!({"result": {"tools": [{"name": "list_tasks", "annotations": {"readOnlyHint": true}}, {"name": "update_task"}]}});
        assert_eq!(annotations_of(&list, "list_tasks"), Some(&json!({"readOnlyHint": true})));
        assert_eq!(annotations_of(&list, "update_task"), None);
        assert_eq!(annotations_of(&json!({"error": {}}), "list_tasks"), None);
    }

    #[test]
    fn answers_and_tool_results_are_read() {
        let plain = r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"{\"tasks\":[{\"key\":\"MC-1\"}]}"}]}}"#;
        assert_eq!(tool_result(&parse_answer(plain).unwrap()).unwrap()["tasks"][0]["key"], "MC-1");
        let sse = "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\r\n\r\nevent: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"structuredContent\":{\"tasks\":[]}}}\r\n\r\n";
        assert_eq!(tool_result(&parse_answer(sse).unwrap()).unwrap(), json!({"tasks": []}));
        let unknown = json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -32602, "message": "Unknown tool: list_tasks"}});
        assert_eq!(tool_result(&unknown), Err(McpError::NoTool));
        let failed = json!({"result": {"isError": true, "content": [{"type": "text", "text": "project not found"}]}});
        assert_eq!(tool_result(&failed), Err(McpError::Failed("project not found".into())));
        assert!(parse_answer("<html>").is_err());
        let text = json!({"result": {"content": [{"type": "text", "text": "plain words"}]}});
        assert_eq!(tool_result(&text).unwrap(), json!("plain words"));
    }

    #[test]
    fn claude_alias_preserves_host_case_compatibility_but_not_a_changed_path() {
        let blob = json!({"mcpOAuth": {
            "a": {"serverName":"primary", "serverUrl":"https://t.dev/mcp/", "accessToken":"synthetic"},
            "b": {"serverName":"root", "serverUrl":"https://root.invalid/", "accessToken":"synthetic"}
        }})
        .to_string();
        for alias in ["https://T.dev/mcp/", "https://root.invalid"] {
            assert!(agent_context::claude_mcp_access_token(&blob, "alias", alias).is_some());
        }
        for changed in ["https://T.dev/mcp", "https://t.dev/mcp/?team=A", "https://t.dev/Mcp/"] {
            assert!(agent_context::claude_mcp_access_token(&blob, "alias", changed).is_none());
        }
    }

    #[test]
    fn claude_token_requires_the_correct_path_even_with_a_matching_name() {
        let later = chrono::Utc::now().timestamp_millis() + 3_600_000;
        let blob = json!({"mcpOAuth": {"a|1": {"serverName": "tracker", "serverUrl": "https://t.dev/mcp/", "accessToken": "tok",
            "expiresAt": later}, "b|2": {"serverName": "old", "serverUrl": "https://t.dev/old", "accessToken": "gone", "expiresAt": 1}}})
        .to_string();
        assert_eq!(agent_context::claude_mcp_access_token(&blob, "tracker", "https://t.dev/mcp/").as_deref(), Some("tok"));
        for other in ["", "https://t.dev/mcp", "https://other.dev/mcp", "https://t.dev/MCP/", "https://t.dev/mcp/?scope=A"] {
            assert!(agent_context::claude_mcp_access_token(&blob, "tracker", other).is_none());
        }
        assert_eq!(agent_context::claude_mcp_access_token(&blob, "old", "https://t.dev/old"), None, "expired");
    }
}
