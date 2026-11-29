//! MC-140: `bot_report`'s `remember` and `forget`: what reaches the app, and what the tool's schema tells the agent.

use std::sync::Arc;

use mighty_delegation::agent_io::tools::{BOT_REPORT, BOT_REPORT_NOTES, Invalid, validate};
use mighty_delegation::mcp::terminal::TerminalServer;
use serde_json::{Value, json};

#[test]
fn a_report_may_carry_the_notes_it_keeps_and_drops() {
    let read = |v: Value| validate(BOT_REPORT, &v).map(|text| serde_json::from_str::<Value>(&text).unwrap());
    let out =
        read(json!({ "status": "ok", "summary": "done", "remember": [" CI runs on main ", "", "PRs need a label"], "forget": "old" }));
    let out = out.unwrap();
    assert_eq!(out["remember"], json!(["CI runs on main", "PRs need a label"]));
    assert_eq!(out["forget"], json!(["old"]), "one note may come as a string");
    let plain = read(json!({ "summary": "done", "remember": [], "forget": null })).unwrap();
    assert_eq!(plain, json!({ "status": "report", "summary": "done", "items": [] }), "without notes the report is as before");
    let many: Vec<String> = (0..BOT_REPORT_NOTES + 5).map(|n| format!("note {n}")).collect();
    assert_eq!(read(json!({ "summary": "x", "remember": many })).unwrap()["remember"].as_array().unwrap().len(), BOT_REPORT_NOTES);
    assert_eq!(read(json!({ "summary": "x", "remember": 5 })), Err(Invalid::NotOneString));
    assert!(read(json!({ "summary": "x", "remember": ["a\u{0}b"] })).is_ok(), "a control character goes when the note is kept");
}

#[tokio::test]
async fn the_tools_schema_lists_them_as_optional_lists_of_text() {
    let server = TerminalServer::new(Arc::new(|_tool, _args| Box::pin(async { Ok("{}".to_string()) })));
    let line = server.handle(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await.unwrap();
    let tools: Value = serde_json::from_str(&line).unwrap();
    let report = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == BOT_REPORT).unwrap().clone();
    let schema = &report["inputSchema"];
    for field in ["remember", "forget"] {
        assert_eq!(schema["properties"][field], json!({ "type": "array", "items": { "type": "string" } }), "{field}");
    }
    assert_eq!(schema["required"], json!(["status", "summary"]));
    assert_eq!(schema["properties"]["items"]["items"]["properties"]["url"]["type"], "string", "the rest is as before");
}
