//! Reproducing security regression checks for 0.7.2 security pass.

use mighty_core::automation::spec::TriggerSource;

use crate::bot_draft::{self, Context};

#[test]
fn bot_draft_make_safe_strips_mcp_allow_write() {
    let raw = r#"{
        "name": "McpBot",
        "triggers": [{
            "name": "poll",
            "on": {
                "type": "mcp",
                "server": "github",
                "tool": "merge_pull_request",
                "everyMinutes": 5,
                "allowWrite": true
            },
            "prompt": "Handle event"
        }]
    }"#;
    let parsed = bot_draft::read_spec(raw).unwrap();
    let ctx = Context { workspace: None, agents: vec![], mcp: vec![], bots: vec![] };
    let safe = bot_draft::make_safe(parsed, &ctx);
    assert_eq!(safe.triggers.len(), 1);
    match &safe.triggers[0].on {
        TriggerSource::Mcp { server, tool, allow_write, .. } => {
            assert_eq!(server, "github");
            assert_eq!(tool, "merge_pull_request");
            assert!(!allow_write, "drafted MCP trigger must never keep allowWrite: true");
        }
        other => panic!("expected MCP trigger, got {other:?}"),
    }
}
