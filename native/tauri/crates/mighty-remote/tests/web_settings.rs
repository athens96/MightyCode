//! MC-506: a browser changes a pane's model and permission mode only when the desktop allowed it, never to full access.
mod support;
use mighty_core::model::PaneBot;
use mighty_remote::{
    phone::{
        desk::{ActionAnswer, MobilePaneExtras},
        router::WebRouter,
    },
    web::Scope,
};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use support::desk::{World, pane};

fn world() -> World {
    let world = World::new("web-settings");
    world.desk.set_sessions(vec![pane("p", "w")]);
    let mut calls = world.desk.calls();
    calls.extras = Some(Arc::new(|_| MobilePaneExtras {
        settings: Some(json!({
            "editable": true, "model": "default", "permissionMode": "manual", "effort": "high", "agentViewMode": "mighty",
            "mightyStyle": "auto", "styleId": "cli",
            "options": {
                "models": [{"id":"default","label":"Default"}, {"id":"opus","label":"Opus"}],
                "permissionModes": [{"id":"manual","label":"Ask"}, {"id":"fullAccess","label":"Full access"}],
                "efforts": [{"id":"high","label":"High"}], "mightyStyles": [], "styles": []
            }
        })),
        ..Default::default()
    }));
    calls.action = Some(Arc::new(|_| Ok(ActionAnswer::Value(json!({"ok":true})))));
    drop(calls);
    world
}

fn router(world: &World, settings: bool) -> WebRouter {
    WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], execute: true, settings, ..Scope::read_only() })
}

fn body(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

async fn get(router: &WebRouter, path: &str) -> Value {
    let reply = router.request("browser", "GET", path, Default::default()).await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    serde_json::from_str(&reply.body).unwrap()
}

#[tokio::test]
async fn without_the_grant_the_browser_neither_sees_nor_changes_a_panes_settings() {
    let world = world();
    let web = router(&world, false);
    assert_eq!(get(&web, "/m1/info").await["access"]["settings"], false);
    assert!(get(&web, "/m1/sessions/p").await.get("settings").is_none());
    let reply = web.request("browser", "POST", "/m1/sessions/p/settings", body(json!({"model":"opus"}))).await;
    assert_eq!(reply.status, 403);
    assert!(world.desk.actions().is_empty());
}

#[tokio::test]
async fn with_the_grant_the_browser_changes_model_and_mode_but_never_to_full_access() {
    let world = world();
    let web = router(&world, true);
    assert_eq!(get(&web, "/m1/info").await["access"]["settings"], true);
    let settings = get(&web, "/m1/sessions/p").await["settings"].clone();
    assert_eq!(
        settings,
        json!({
            "editable": true, "model": "default", "permissionMode": "manual",
            "options": {
                "models": [{"id":"default","label":"Default"}, {"id":"opus","label":"Opus"}],
                "permissionModes": [{"id":"manual","label":"Ask"}]
            }
        }),
        "only the model and the mode, and no full access"
    );

    let post = |value: Value| web.request("browser", "POST", "/m1/sessions/p/settings", body(value));
    assert_eq!(post(json!({"permissionMode":"fullAccess"})).await.status, 403);
    assert_eq!(post(json!({"model":"opus","permissionMode":"fullAccess"})).await.status, 403);
    assert_eq!(post(json!({"effort":"high"})).await.status, 400, "the effort is not the browser's");
    assert_eq!(post(json!({"agentViewMode":"plain"})).await.status, 400);
    assert_eq!(post(json!({})).await.status, 400);
    assert_eq!(post(json!({"model":3})).await.status, 400);
    assert!(world.desk.actions().is_empty());

    assert_eq!(post(json!({"model":"opus","permissionMode":"manual"})).await.status, 200);
    let actions = world.desk.actions();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].action, "settings");
    assert_eq!(actions[0].body, json!({"model":"opus","permissionMode":"manual","agentViewMode":"keep"}), "the pane keeps its view");
}

#[tokio::test]
async fn a_pane_in_full_access_is_shown_to_the_browser_as_locked() {
    let world = World::new("web-settings-full");
    world.desk.set_sessions(vec![pane("p", "w")]);
    {
        let mut calls = world.desk.calls();
        calls.extras = Some(Arc::new(|_| MobilePaneExtras {
            settings: Some(json!({
                "editable": true, "model": "default", "permissionMode": "fullAccess",
                "options": {
                    "models": [{"id":"default","label":"Default"}],
                    "permissionModes": [{"id":"manual","label":"Ask"}, {"id":"fullAccess","label":"Full access"}]
                }
            })),
            ..Default::default()
        }));
    }
    let web = router(&world, true);
    let settings = get(&web, "/m1/sessions/p").await["settings"].clone();
    assert_eq!(settings["editable"], false, "the computer changes full access, not the browser");
    assert_eq!(settings["permissionMode"], "fullAccess");
    assert_eq!(settings["options"]["permissionModes"], json!([{"id":"manual","label":"Ask"}]));
}

#[tokio::test]
async fn the_grant_needs_execute_too() {
    let world = world();
    let web = WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], settings: true, ..Scope::read_only() });
    assert_eq!(get(&web, "/m1/info").await["access"]["settings"], false, "a browser that cannot run work is not offered the pickers");
    assert!(get(&web, "/m1/sessions/p").await.get("settings").is_none(), "nor shown the pane's settings");
    assert_eq!(web.request("browser", "POST", "/m1/sessions/p/settings", body(json!({"model":"opus"}))).await.status, 403);
    assert!(world.desk.actions().is_empty());
}

#[tokio::test]
async fn a_bots_permission_stays_the_desktops() {
    let world = world();
    world.desk.update(|s| {
        let mut home = support::desk::workspace("home", world.temp.path());
        home.bot_home = Some(true);
        s.workspaces_mut().push(home);
    });
    let mut bot = pane("b", "home");
    bot.bot = Some(PaneBot { handle: "b".into(), ..Default::default() });
    world.desk.set_sessions(vec![pane("p", "w"), bot]);
    let web = WebRouter::new(
        &world.router,
        Scope { workspaces: vec!["w".into()], bots: vec!["b".into()], execute: true, settings: true, ..Scope::read_only() },
    );
    assert!(get(&web, "/m1/sessions/b").await.get("settings").is_none());
    let reply = web.request("browser", "POST", "/m1/sessions/b/settings", body(json!({"permissionMode":"manual"}))).await;
    assert_eq!(reply.status, 403);
    assert!(world.desk.actions().is_empty());
    assert!(get(&web, "/m1/sessions/p").await.get("settings").is_some(), "an agent pane still has its pickers");
}
