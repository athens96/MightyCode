//! MC-506: a browser changes a pane's model and permission mode only when the desktop allowed it, never to full access.
mod support;
use mighty_core::model::{PaneBot, RunSettings};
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
    world.desk.update(|s| {
        s.sessions_mut().push(Arc::new(pane("p", "w")));
        // MC-59: the desktop gives every top-level agent pane a bot name before normalizing the change.
        mighty_core::normalize::name_bots(s, |_| "en");
    });
    assert!(world.desk.service.snapshot().session("p").unwrap().bot.is_some());
    let mut calls = world.desk.calls();
    calls.extras = Some(Arc::new(|pane| MobilePaneExtras {
        settings: Some(json!({
            "editable": true, "model": pane.model(), "permissionMode": pane.settings.clone().unwrap_or_default().permission_mode,
            "effort": "high", "agentViewMode": "mighty",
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
async fn both_grants_let_the_browser_change_a_named_workspace_pane_but_never_to_full_access() {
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
    let world = world();
    world.desk.update(|s| {
        Arc::make_mut(&mut s.sessions_mut()[0]).settings = Some(RunSettings { permission_mode: "fullAccess".into(), ..Default::default() });
    });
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
async fn a_shared_workspace_child_keeps_its_settings_but_an_unshared_workspace_stays_hidden() {
    let world = world();
    world.desk.update(|s| {
        s.workspaces_mut().push(support::desk::workspace("private", world.temp.path()));
        let mut child = pane("child", "w");
        child.parent_session_id = Some("p".into());
        s.sessions_mut().extend([Arc::new(child), Arc::new(pane("secret", "private"))]);
        mighty_core::normalize::name_bots(s, |_| "en");
    });
    let web = router(&world, true);
    assert_eq!(web.request("browser", "GET", "/m1/sessions/secret", Map::new()).await.status, 404);
    let change = body(json!({"model":"opus"}));
    assert_eq!(web.request("browser", "POST", "/m1/sessions/secret/settings", change.clone()).await.status, 404);
    assert_eq!(get(&web, "/m1/sessions/child").await["settings"]["editable"], true);
    assert_eq!(web.request("browser", "POST", "/m1/sessions/child/settings", change).await.status, 200);
    let actions = world.desk.actions();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].session_id, "child");
}

#[tokio::test]
async fn an_independent_bots_settings_stay_on_the_desktop_even_if_its_home_is_listed() {
    let world = world();
    world.desk.update(|s| {
        let mut home = support::desk::workspace("home", world.temp.path());
        home.bot_home = Some(true);
        s.workspaces_mut().push(home);
        let mut bot = pane("b", "home");
        bot.bot = Some(PaneBot { handle: "b".into(), ..Default::default() });
        s.sessions_mut().extend([Arc::new(bot), Arc::new(pane("unnamed", "home"))]);
    });
    let web = WebRouter::new(
        &world.router,
        Scope {
            workspaces: vec!["w".into(), "home".into()],
            bots: vec!["b".into(), "unnamed".into()],
            execute: true,
            settings: true,
            ..Scope::read_only()
        },
    );
    assert!(get(&web, "/m1/sessions/b").await.get("settings").is_none());
    let reply = web.request("browser", "POST", "/m1/sessions/b/settings", body(json!({"permissionMode":"manual"}))).await;
    assert_eq!(reply.status, 403);
    assert_eq!(web.request("browser", "GET", "/m1/sessions/unnamed", Map::new()).await.status, 404);
    assert_eq!(web.request("browser", "POST", "/m1/sessions/unnamed/settings", body(json!({"model":"opus"}))).await.status, 404);
    assert!(world.desk.actions().is_empty());
    assert!(get(&web, "/m1/sessions/p").await.get("settings").is_some(), "an agent pane still has its pickers");
}
