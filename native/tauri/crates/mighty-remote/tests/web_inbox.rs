//! Browser response capability is independent of execution rights, and always names the original item.
mod support;
use mighty_core::permission::ToolPermissionRequest;
use mighty_remote::{phone::router::WebRouter, web::Scope};
use serde_json::{Value, json};
use support::desk::{World, pane};

async fn send(router: &WebRouter, path: &str, input: Value) -> u16 {
    router.request("browser", "POST", &format!("/m1/sessions/p/{path}"), input.as_object().unwrap().clone()).await.status
}
#[tokio::test]
async fn honor_the_desktop_decision_type_and_never_elevate_a_browser() {
    let world = World::new("web-inbox");
    world.desk.set_sessions(vec![pane("p", "w")]);
    let scope = Scope { workspaces: vec!["w".into()], respond: true, execute: false, ..Scope::read_only() };
    let router = WebRouter::new(&world.router, scope.clone());
    let reader = WebRouter::new(&world.router, Scope { respond: false, ..scope });
    {
        let mut calls = world.desk.calls();
        calls.running.insert("p".into());
        let mut question = ToolPermissionRequest::new(
            "q",
            "p",
            "t",
            "AskUserQuestion",
            r#"{"questions":[{"header":"target","question":"Which?","multiSelect":false,"options":[]}]}"#,
            "choose",
        );
        question.can_answer_questions = true;
        question.can_allow = false;
        let mut plan = ToolPermissionRequest::new("plan", "p", "plan", "ExitPlanMode", r#"{"plan":"plan text"}"#, "review");
        plan.can_answer_plan = true;
        let mut local = ToolPermissionRequest::new("local", "p", "t", "Bash", "{}", "Requires the app");
        local.can_allow = false;
        calls.permissions = vec![question, plan, local, ToolPermissionRequest::new("request", "p", "t", "Bash", "{}", "run")];
    }
    let action = |id: &str, allow: bool| json!({"runId":"p","requestId":id,"allow":allow});
    let plan = |decision: &str| json!({"requestId":"plan","runId":"p","decision":decision});
    assert_eq!(send(&reader, "permission", action("request", true)).await, 403);
    assert_eq!(send(&router, "submit", json!({"text":"work"})).await, 403);
    assert_eq!(send(&router, "permission", action("q", true)).await, 409);
    // Only the app can answer it (docs/web-client.md: 403 앱 전용), with either choice.
    assert_eq!(send(&router, "permission", action("local", true)).await, 403);
    assert_eq!(send(&router, "permission", action("local", false)).await, 403);
    assert_eq!(send(&router, "permission", action("plan", true)).await, 409);
    assert_eq!(send(&router, "plan", plan("approveAutoEdit")).await, 403);
    assert_eq!(send(&router, "plan", plan("revise")).await, 400);
    assert_eq!(send(&router, "terminal-prompt", json!({})).await, 403);
    assert_eq!(send(&router, "permission", json!({"runId":"p","requestId":"request","allow":true,"always":true})).await, 400);
    assert_eq!(send(&router, "permission", json!({"runId":"wrong","requestId":"request","allow":true})).await, 409);
    assert!(world.desk.calls().answered.is_empty());
    assert_eq!(send(&router, "permission", action("q", false)).await, 200);
    assert_eq!(send(&router, "plan", plan("approveConfirmEach")).await, 200);
    world.desk.calls().permissions.clear();
    assert_eq!(send(&router, "permission", action("request", true)).await, 409);
    assert_eq!(world.desk.calls().answered.len(), 2);
}
