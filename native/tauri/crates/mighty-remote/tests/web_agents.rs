//! Keep the platform-specific desktop boundaries even for an otherwise writable web grant.
mod support;
use mighty_remote::{phone::router::WebRouter, web::Scope};
use serde_json::{Value, json};
use support::desk::{World, pane};

#[tokio::test]
async fn agent_requiring_full_access_cannot_be_driven_through_an_existing_or_changed_pane() {
    for platform in ["darwin", "win32"] {
        let world = World::with("web-provider", |o| o.platform = platform);
        let scope = Scope { workspaces: vec!["w".into()], execute: true, respond: true, ..Scope::read_only() };
        let router = WebRouter::new(&world.router, scope);
        // The run service normalizes unknown identifiers to Claude. Check unknown inputs
        // at the boundary and exercise every actual wire identifier through the service.
        for invalid in ["antigravity", "unknown", ""] {
            assert!(!Scope::allows_agent(invalid, platform));
        }
        for provider in mighty_core::wire::PROVIDERS {
            let shared = provider == "claude" || (platform == "darwin" && provider == "codex");
            let mut agent = pane("agent", "w");
            agent.provider = Some(provider.into());
            assert_eq!(Scope::allows_agent(provider, platform), shared);
            world.desk.set_sessions(vec![agent]);
            let list = router.request("test", "GET", "/m1/state", Default::default()).await;
            let state: Value = serde_json::from_str(&list.body).unwrap();
            assert_eq!(!state["sessions"].as_array().unwrap().is_empty(), shared, "{platform} {provider}");
            let detail = router.request("test", "GET", "/m1/sessions/agent", Default::default()).await;
            assert_eq!(detail.status, if shared { 200 } else { 404 });
            if !shared {
                let body = json!({"text":"not allowed"});
                let reply = router.request("test", "POST", "/m1/sessions/agent/submit", body.as_object().unwrap().clone()).await;
                assert_eq!(reply.status, 404);
                assert!(world.desk.actions().is_empty());
            }
        }
    }
}
