//! Identical workspace and session IDs on two independent local desks.
mod support;
use mighty_core::model::LogEntry;
use mighty_remote::{
    phone::{desk::ActionAnswer, router::WebRouter},
    web::Scope,
};
use serde_json::{Value, json};
use std::{fs, sync::Arc};
use support::desk::{World, pane};

fn setup(world: &World, label: &str) -> WebRouter {
    let mut p = pane("shared", "w");
    p.resume_id = Some("private-resume".into());
    p.draft = Some("private-draft".into());
    p.logs = Some(
        (1..=3)
            .map(|n| LogEntry {
                id: Some(format!("entry-{n}")),
                kind: Some("assistant".into()),
                text: Some(format!("{label} {n}")),
                timestamp: Some(mighty_core::time::now_o()),
                ..Default::default()
            })
            .collect(),
    );
    world.desk.set_sessions(vec![p]);
    let root = world.temp.path().join("workspace");
    world.desk.calls().action = Some(Arc::new(move |action| {
        assert_eq!(action.session_id, "shared");
        assert_eq!(action.action, "web-submit");
        fs::write(root.join("check.txt"), action.body["text"].as_str().unwrap()).unwrap();
        Ok(ActionAnswer::Value(json!("started")))
    }));
    WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], execute: true, ..Scope::read_only() })
}
async fn get(router: &WebRouter, path: &str) -> Value {
    let reply = router.request("browser", "GET", path, Default::default()).await;
    assert_eq!(reply.status, 200);
    serde_json::from_str(&reply.body).unwrap()
}
#[tokio::test]
async fn lookup_history_and_execution_use_only_the_selected_desks_local_pane() {
    let (mac, pc) = (World::new("web-mac"), World::new("web-pc"));
    let (a, b) = (setup(&mac, "Mac"), setup(&pc, "PC"));
    assert_eq!(get(&a, "/m1/state").await["workspaces"], get(&b, "/m1/state").await["workspaces"]);
    let pane = get(&a, "/m1/sessions/shared").await;
    assert_eq!(pane["entries"][2]["text"], "Mac 3");
    assert!(!pane.to_string().contains("private-"));
    let page = get(&b, "/m1/sessions/shared/entries?before=entry-3&limit=1").await;
    assert_eq!(page["entries"][0]["text"], "PC 2");
    assert_eq!(page["hasMore"], true);
    let send = |body: Value| b.request("browser", "POST", "/m1/sessions/shared/submit", body.as_object().unwrap().clone());
    assert_eq!(send(json!({"text":"only here","path":"other"})).await.status, 400);
    assert_eq!(send(json!({"text":"only here"})).await.status, 202);
    assert!(mac.desk.actions().is_empty());
    assert_eq!(pc.desk.actions().len(), 1);
    assert_eq!(fs::read_to_string(pc.temp.path().join("workspace/check.txt")).unwrap(), "only here");
    assert!(!mac.temp.path().join("workspace/check.txt").exists());
    assert_eq!(
        b.request(
            "browser",
            "POST",
            "/m1/workspaces/w/sessions",
            json!({"kind":"claude","provider":"not-installed"}).as_object().unwrap().clone()
        )
        .await
        .status,
        400
    );
    assert_eq!(pc.desk.actions().len(), 1);
}
