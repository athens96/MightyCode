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
    let state = router.request("browser", "GET", "/m1/state", Default::default()).await;
    let data: Value = serde_json::from_str(&state.body).unwrap();
    let row = &data["sessions"][0];
    assert_eq!(row["pendingQuestions"], 1);
    assert_eq!(row["pendingPermissions"], 3);
    assert_eq!(row["computerPermissions"], 1, "only the unanswerable permission, not the question or the plan");
    assert_eq!(row["hostOnly"], false, "there is no additional terminal prompt");
    let (_, phone) = world.route("GET", "/m1/state", None).await;
    assert_eq!(phone["sessions"][0]["pendingPermissions"], 3);
    assert!(phone["sessions"][0].get("computerPermissions").is_none());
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

#[tokio::test]
async fn replacing_a_request_at_the_same_count_refreshes_the_phone_and_only_the_affected_browser() {
    let world = World::new("web-inbox-replaced");
    world.desk.set_sessions(vec![pane("p", "w"), pane("other", "different")]);
    let browser = |id: &str| WebRouter::new(&world.router, Scope { workspaces: vec![id.into()], ..Scope::read_only() });
    let here = browser("w");
    let elsewhere = browser("different");
    let permission = |id: &str| ToolPermissionRequest::new(id, "p", "t", "Bash", "{}", "run");
    world.desk.calls().permissions = vec![permission("first-private-id"), permission("unchanged-private-id")];
    let revision = here.observe().unwrap();
    elsewhere.observe();
    let phone = world.router.session_revision("p");
    let state = world.router.state_revision();
    world.desk.calls().permissions[0] = permission("next-private-id");
    world.router.changed();
    assert_eq!(here.observe(), Some(revision + 1));
    assert_eq!(elsewhere.observe(), None, "outside this browser's scope");
    assert_eq!(world.router.session_revision("p"), phone + 1);
    assert_eq!(world.router.state_revision(), state + 1);
    world.router.changed();
    assert_eq!(here.observe(), None, "an unchanged reading must be quiet");
    let data = here.request("browser", "GET", "/m1/state", Default::default()).await;
    assert_eq!(data.status, 200);
    assert!(!data.body.contains("private-id"), "the public summary includes counts only");
    let (_, phone) = world.route("GET", "/m1/state", None).await;
    assert!(!phone.to_string().contains("private-id"));
    let (_, detail) = world.route("GET", "/m1/sessions/p", None).await;
    assert_eq!(detail["permissions"][0]["id"], "next-private-id");
    assert_eq!(detail["permissions"][1]["id"], "unchanged-private-id");
}
