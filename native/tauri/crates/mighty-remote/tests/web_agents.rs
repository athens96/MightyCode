//! MC-507: a web grant shows every agent the desktop runs, on both desktop platforms, in any permission mode.
mod support;
use mighty_core::model::RunSettings;
use mighty_remote::{phone::router::WebRouter, web::Scope};
use serde_json::{Value, json};
use support::desk::{World, pane};

#[tokio::test]
async fn every_agent_and_full_access_pane_is_shown_and_driven_as_the_grants_allow() {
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
            for mode in ["manual", "fullAccess"] {
                let mut agent = pane("agent", "w");
                agent.provider = Some(provider.into());
                agent.settings = Some(RunSettings { permission_mode: mode.into(), ..RunSettings::default() });
                assert!(Scope::allows_agent(provider, platform));
                world.desk.set_sessions(vec![agent]);
                let list = router.request("test", "GET", "/m1/state", Default::default()).await;
                let state: Value = serde_json::from_str(&list.body).unwrap();
                assert_eq!(state["sessions"].as_array().unwrap().len(), 1, "{platform} {provider} {mode}");
                let detail = router.request("test", "GET", "/m1/sessions/agent", Default::default()).await;
                assert_eq!(detail.status, 200, "{platform} {provider} {mode}");
                let body = json!({"text":"go"});
                let reply = router.request("test", "POST", "/m1/sessions/agent/submit", body.as_object().unwrap().clone()).await;
                assert_ne!(reply.status, 404, "{platform} {provider} {mode}");
            }
        }
    }
    let linux = World::with("web-provider-linux", |o| o.platform = "linux");
    linux.desk.set_sessions(vec![pane("agent", "w")]);
    let router = WebRouter::new(&linux.router, Scope { workspaces: vec!["w".into()], ..Scope::read_only() });
    assert_eq!(router.request("test", "GET", "/m1/sessions/agent", Default::default()).await.status, 404, "only the desktop platforms");
}
