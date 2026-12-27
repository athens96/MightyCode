//! MC-544: a browser over the app's own web router and panes: a pane in full access keeps it.

use mighty_remote::phone::router::WebRouter;
use mighty_remote::web::Scope;
use serde_json::{Value, json};

use super::*;
use crate::test_host::{World, host_test};

fn mode(world: &World, id: &str) -> String {
    world.session(id).and_then(|pane| pane.settings).expect("the pane's settings").permission_mode
}

/// The browser's request as its relay connection makes it (`relay/connection/web.rs`).
async fn change(world: &World, router: &WebRouter, id: &str, input: Value) -> (u16, Value) {
    let Value::Object(input) = input else { panic!("an object") };
    let reply = router.request("browser", "POST", &format!("/m1/sessions/{id}/settings"), input).await;
    assert!(world.session(id).is_some());
    (reply.status, serde_json::from_str(&reply.body).unwrap_or(Value::Null))
}

host_test!(a_browser_never_takes_a_pane_out_of_full_access_nor_into_it, |world| {
    let workspace = world.workspace(&world.repository("repo").await);
    // MC-553: ordinary top-level panes have bot names (MC-59), including a pane the desktop set to full access.
    for (id, permission_mode) in [("full", "fullAccess"), ("asks", "manual")] {
        let settings = Some(RunSettings { permission_mode: permission_mode.into(), ..RunSettings::default() });
        world.add_pane(RunSession { settings, ..world.pane(&workspace, id) });
        assert!(world.session(id).unwrap().bot.is_some());
    }
    // Everything the desktop can grant a browser.
    let all = Scope { workspaces: vec![workspace.id().into()], bots: vec![], read: true, execute: true, respond: true, settings: true };
    let router = WebRouter::new(&router(&world.host), all.clone());

    for input in [json!({ "permissionMode": "manual" }), json!({ "permissionMode": "acceptEdits" }), json!({ "model": "opus" })] {
        let before = world.session("full");
        let (status, body) = change(&world, &router, "full", input.clone()).await;
        assert_eq!((status, &body["error"]), (403, &json!("Full access is changed on the computer.")), "{input}");
        assert_eq!(world.session("full"), before);
    }
    // A browser cannot choose full access either.
    assert_eq!(change(&world, &router, "asks", json!({ "permissionMode": "fullAccess" })).await.0, 403);
    assert_eq!(mode(&world, "asks"), "manual");
    // Both pickers work on the named pane, and the next detail reflects the desktop's saved choices.
    assert_eq!(change(&world, &router, "asks", json!({ "model": "opus" })).await.0, 200);
    assert_eq!(change(&world, &router, "asks", json!({ "permissionMode": "acceptEdits" })).await.0, 200);
    assert_eq!(world.session("asks").unwrap().model(), "opus");
    assert_eq!(mode(&world, "asks"), "acceptEdits");
    let reply = router.request("browser", "GET", "/m1/sessions/asks", Default::default()).await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    let detail: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(detail["settings"]["model"], "opus");
    assert_eq!(detail["settings"]["permissionMode"], "acceptEdits");
    assert_eq!(detail["settings"]["editable"], true);

    let ungranted = WebRouter::new(&super::router(&world.host), Scope { settings: false, ..all });
    assert_eq!(change(&world, &ungranted, "asks", json!({ "permissionMode": "manual" })).await.0, 403);
    assert_eq!(mode(&world, "asks"), "acceptEdits");

    // The person's own phone is the person: it may.
    let picked = json!({ "model": world.session("full").unwrap().model(), "permissionMode": "manual", "effort": "default", "agentViewMode": "mighty" });
    let reply = route(&world.host, "POST", "/m1/sessions/full/settings", Some(picked)).await;
    assert_eq!((reply.status, mode(&world, "full").as_str()), (200, "manual"), "{}", reply.body);
});

/// Counts and first-card identity on the actual desktop shell, even after a notification is read.
fn desktop(world: &World) -> mighty_core::shell::PaneInfo {
    world.host.shell_model(&mut world.host.view()).panes.into_iter().find(|p| p.id == "checkout").unwrap()
}

async fn summary(world: &World, browser: &WebRouter, questions: usize, permissions: usize) {
    let phone = route(&world.host, "GET", "/m1/state", None).await;
    let web = browser.request("browser", "GET", "/m1/state", Default::default()).await;
    for reply in [phone, web] {
        assert_eq!(reply.status, 200, "{}", reply.body);
        let data: Value = serde_json::from_str(&reply.body).unwrap();
        let row = data["sessions"].as_array().unwrap().iter().find(|p| p["id"] == "checkout").expect("shared pane");
        assert_eq!(row["pendingQuestions"], questions);
        assert_eq!(row["pendingPermissions"], permissions);
    }
    let pane = desktop(world);
    assert_eq!((pane.pending_questions, pane.pending_permissions, pane.waiting), (questions, permissions, questions + permissions));
}

host_test!(reading_a_pane_does_not_resolve_its_questions_or_its_permissions, |world| {
    let workspace = world.workspace(&world.repository("repo").await);
    world.add_pane(world.pane(&workspace, "checkout"));
    let scope = Scope { workspaces: vec![workspace.id().into()], respond: true, ..Scope::read_only() };
    let browser = WebRouter::new(&router(&world.host), scope);
    let service = &world.host.runs().unwrap().service;
    let question = |id: &str| {
        let mut request = ToolPermissionRequest::new(
            id,
            "checkout",
            id,
            "AskUserQuestion",
            r#"{"questions":[{"header":"Position","question":"Which?","multiSelect":false,"options":[]}]}"#,
            "Choose",
        );
        request.can_answer_questions = true;
        request.can_allow = false;
        request
    };
    service.mirror_permission(question("first"));
    service.mirror_permission(question("second"));
    service.mirror_permission(ToolPermissionRequest::new("allow", "checkout", "allow", "Bash", "{}", "run"));
    world.page.call("hideDashboard", json!({})).await.unwrap();
    world.page.call("selectSession", json!({"id":"checkout"})).await.unwrap();
    let pane = desktop(&world);
    assert!(pane.attention.is_none(), "viewing the pane clears the dot");
    assert_eq!(pane.pending_request_id.as_deref(), Some("first"));
    assert_eq!(pane.wait.as_deref(), Some("Questions 2 · Permissions 1"));
    assert_eq!(pane.dash_wait, pane.wait);
    summary(&world, &browser, 2, 1).await;
    service.mirror_permission(ToolPermissionRequest { state: "answered".into(), ..question("first") });
    summary(&world, &browser, 1, 1).await;
    assert_eq!(desktop(&world).pending_request_id.as_deref(), Some("second"));
    service.mirror_permission(ToolPermissionRequest { state: "answered".into(), ..question("second") });
    service.mirror_permission(ToolPermissionRequest {
        state: "denied".into(),
        ..ToolPermissionRequest::new("allow", "checkout", "allow", "Bash", "{}", "run")
    });
    summary(&world, &browser, 0, 0).await;
    assert!(desktop(&world).pending_request_id.is_none());
    // An Antigravity refusal lives on a separate board. It is one decision on all three surfaces.
    let action = mighty_run::antigravity::permissions::DeniedAction::new("command", "command", "RunCommand", Some("example"), None);
    let card = PermissionRequest::make("run", vec![action]);
    service.restore_antigravity_card("checkout", card.clone());
    summary(&world, &browser, 0, 1).await;
    let web = browser.request("browser", "GET", "/m1/state", Default::default()).await;
    assert_eq!(serde_json::from_str::<Value>(&web.body).unwrap()["sessions"][0]["computerPermissions"], 1);
    assert_eq!(desktop(&world).pending_request_id, Some(card.id));
    service.take_antigravity_card("checkout");
    summary(&world, &browser, 0, 0).await;
});

host_test!(the_phone_and_browser_cannot_answer_the_same_question_twice, |world| {
    use crate::test_host::until;
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    world.add_pane(world.pane(&workspace, "checkout"));
    world.script(
        &repo,
        json!([[
            {"permission": "AskUserQuestion", "input": {"questions": [{
                "header":"Position", "question":"Which?", "multiSelect":false,
                "options":[{"label":"Top","description":"First"},{"label":"Bottom","description":"Last"}]
            }]}},
            {"permission": "WebFetch", "input": {"url":"https://example.invalid"}},
            {"say": "Finished"}
        ]]),
    );
    let phone = router(&world.host);
    let scope = Scope { workspaces: vec![workspace.id().into()], respond: true, ..Scope::read_only() };
    let browser = WebRouter::new(&phone, scope);
    let reply = route(&world.host, "POST", "/m1/sessions/checkout/submit", Some(json!({"text":"Change position"}))).await;
    assert_eq!(reply.status, 202, "{}", reply.body);
    let current = || phone.pending_requests("checkout").into_iter().next();
    until("the first question", || current().is_some_and(|p| p.can_answer_questions)).await;
    let first = current().unwrap();
    summary(&world, &browser, 1, 0).await;
    let path = "/m1/sessions/checkout/answers";
    let choice = |label: &str| json!({"requestId":first.id,"runId":first.run_id,"answers":{"Which?":{"selectedOptions":[label]}}});
    let (a, b) = tokio::join!(
        route(&world.host, "POST", path, Some(choice("Top"))),
        browser.request("browser", "POST", path, choice("Bottom").as_object().unwrap().clone())
    );
    assert!(matches!((a.status, b.status), (200, 409) | (409, 200)), "{} {}", a.body, b.body);
    until("the permission after the question", || current().is_some_and(|p| p.id != first.id)).await;
    let second = current().unwrap();
    assert_eq!(route(&world.host, "POST", path, Some(choice("Top"))).await.status, 409);
    let stale = world.page.call("permissionAnswer", json!({"paneId":"checkout","requestId":first.id,"allow":true})).await;
    assert!(stale.is_err());
    summary(&world, &browser, 0, 1).await;
    assert_eq!(desktop(&world).pending_request_id.as_deref(), Some(second.id.as_str()));
    world.page.call("permissionAnswer", json!({"paneId":"checkout","requestId":second.id,"allow":false})).await.unwrap();
    until("both decisions settled", || current().is_none() && world.said("checkout").contains("Finished")).await;
    summary(&world, &browser, 0, 0).await;
});
