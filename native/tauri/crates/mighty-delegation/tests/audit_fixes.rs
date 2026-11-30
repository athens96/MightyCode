use std::sync::Arc;

use mighty_delegation::mcp::terminal::TerminalServer;
use serde_json::{Value, json};

#[tokio::test]
async fn terminal_mcp_accepts_omitted_and_null_arguments_for_zero_arg_tools() {
    let server = TerminalServer::new(Arc::new(|tool, args| {
        Box::pin(async move {
            assert_eq!(tool, "list_bots");
            assert_eq!(args, json!({}));
            Ok(json!({ "ok": true, "result": { "bots": [] } }).to_string())
        })
    }));

    for req in [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_bots" } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "list_bots", "arguments": null } }),
    ] {
        let reply = server.handle(&req.to_string()).await.expect("expected reply");
        let parsed: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(parsed["result"]["isError"], Value::Bool(false), "reply was: {reply}");
    }
}
