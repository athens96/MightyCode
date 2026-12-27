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
