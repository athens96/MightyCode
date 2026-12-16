//! Scope changes, device substitution and host restarts may not expose someone else's receipts or repeat a decision.
mod support;
use mighty_core::permission::ToolPermissionRequest;
use mighty_remote::{
    phone::router::WebRouter,
    web::{Access, Admission, Approve, Credentials, Lease, Scope},
};
use serde_json::{Value, json};
use std::sync::Arc;
use support::desk::{World, pane};
use uuid::Uuid;

async fn register(access: &Access) -> (Lease, String) {
    let code = access.issue().unwrap();
    let Admission::Pending(asked) = access.admit(Credentials::Pair { code: code.to_string(), name: "Tab".into() }).unwrap() else {
        panic!()
    };
    let approve: Approve = Arc::new(|_| Box::pin(async { true }));
    let (lease, token) = access.approve(asked, &approve).await.unwrap();
    (lease, token.unwrap().to_string())
}
#[tokio::test]
async fn changing_scope_locks_the_previous_router_and_does_not_enable_replay_after_restart() {
    let world = World::new("web-boundary");
    world.desk.set_sessions(vec![pane("p", "w")]);
    {
        let mut calls = world.desk.calls();
        calls.running.insert("p".into());
        calls.permissions.push(ToolPermissionRequest::new("request", "p", "tool", "Bash", "{}", "words"));
    }
    let scope = Scope { workspaces: vec!["w".into()], respond: true, ..Scope::read_only() };
    let db = world.temp.path().join("web.json");
    let open = || Arc::new(Access::open(db.clone(), "server").unwrap());
    let access = open();
    access.set_enabled(true).unwrap();
    access.set_scope(None, scope.clone()).unwrap();
    let (first, token) = register(&access).await;
    let (second, _) = register(&access).await;
    let old = WebRouter::new(&world.router, scope);
    let action = Uuid::new_v4().to_string();
    let path = "/m1/sessions/p/permission";
    let body = |id: &str, choice: bool| Some(json!({"actionId":id,"input":{"requestId":"request","runId":"p","allow":choice}}));
    let receipt = format!("/m1/requests/{action}");
    assert_eq!(access.request(&first, &old, "POST", path, body(&action, true)).await.status, 200);
    assert_eq!(access.request(&first, &old, "GET", &receipt, None).await.status, 200);
    assert_eq!(access.request(&second, &old, "GET", &receipt, None).await.status, 404);
    access.set_scope(Some(&first.id), Scope::read_only()).unwrap();
    assert_eq!(access.request(&first, &old, "GET", "/m1/state", None).await.status, 403);
    let Admission::Ready(reduced) = access.admit(Credentials::Token { id: first.id, token }).unwrap() else { panic!() };
    assert_eq!(access.request(&reduced, &old, "GET", "/m1/state", None).await.status, 403);
    let restricted = WebRouter::new(&world.router, reduced.scope.clone());
    assert_eq!(access.request(&reduced, &restricted, "GET", &receipt, None).await.status, 404);
    assert_eq!(access.request(&reduced, &restricted, "GET", "/m1/sessions/p", None).await.status, 404);
    let state = access.request(&reduced, &restricted, "GET", "/m1/state", None).await;
    assert_eq!(serde_json::from_str::<Value>(&state.body).unwrap()["sessions"], json!([]));
    drop(access);
    let restored = open();
    assert!(restored.valid(&second));
    assert_eq!(restored.request(&second, &old, "POST", path, body(&Uuid::new_v4().to_string(), false)).await.status, 409);
    assert_eq!(world.desk.calls().answered.len(), 1);
    restored.set_enabled(false).unwrap();
    assert_eq!(restored.request(&second, &old, "GET", "/m1/state", None).await.status, 403);
    assert_eq!(world.route("GET", "/m1/sessions/p", None).await.0, 200);
}
