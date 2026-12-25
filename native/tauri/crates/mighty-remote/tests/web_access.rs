//! Public browser API boundaries with the real m1 router and temporary profile.
mod support;
use mighty_core::model::{PaneBot, RunSettings};
use mighty_remote::phone::router::WebRouter;
use mighty_remote::web::{Access, Admission, Approve, Credentials, Lease, Refusal, Scope};
use serde_json::{Value, json};
use std::sync::Arc;
use support::desk::{Temp, World, pane, workspace};

fn join(code: &str) -> Credentials {
    Credentials::Pair { code: code.into(), name: "Browser".into() }
}
fn reconnect(id: &str, token: &str) -> Credentials {
    Credentials::Token { id: id.into(), token: token.into() }
}
fn decision(ok: bool) -> Approve {
    Arc::new(move |_| Box::pin(async move { ok }))
}
async fn pair(store: &Access) -> (Lease, String) {
    let code = store.issue().unwrap();
    let Admission::Pending(question) = store.admit(join(&code)).unwrap() else { panic!() };
    assert!(store.admit(join(&code)).is_err(), "another tab cannot use a claimed invitation");
    let (lease, token) = store.approve(question, &decision(true)).await.unwrap();
    (lease, token.unwrap().to_string())
}

#[tokio::test(start_paused = true)]
async fn web_pairing_is_opt_in_one_use_and_outlives_an_approval_that_ran_out_of_time() {
    let temp = Temp::new("web-pair");
    let store = Access::open(temp.path().join("web.json"), "computer").unwrap();
    assert!(!store.enabled());
    assert!(store.issue().is_err());
    store.set_enabled(true).unwrap();
    assert_eq!(store.initial(), Scope::read_only());
    let old = store.issue().unwrap();
    let current = store.issue().unwrap();
    assert!(store.admit(join(&old)).is_err());
    let Admission::Pending(pending) = store.admit(join(&current)).unwrap() else { panic!() };
    assert!(matches!(store.approve(pending, &decision(false)).await, Err(Refusal::Denied)));
    assert!(store.admit(join(&current)).is_err());
    let slow = store.issue().unwrap();
    let Admission::Pending(pending) = store.admit(join(&slow)).unwrap() else { panic!() };
    assert!(store.admit(join(&slow)).is_err(), "claimed while it waits");
    let never: Approve = Arc::new(|_| Box::pin(std::future::pending()));
    assert!(matches!(store.approve(pending, &never).await, Err(Refusal::Timeout)));
    assert!(store.browsers().is_empty());
    // MC-511 S9 / MC-513: an approval that only ran out of time leaves the code usable (docs/web-client.md), and a grant spends it.
    let Admission::Pending(pending) = store.admit(join(&slow)).unwrap() else { panic!("the same info connects again") };
    assert!(store.approve(pending, &decision(true)).await.is_ok());
    assert!(store.admit(join(&slow)).is_err(), "spent once allowed");
    assert_eq!(store.browsers().len(), 1);
    let Admission::Pending(pending) = store.admit(join(&store.issue().unwrap())).unwrap() else { panic!() };
    store.set_enabled(false).unwrap();
    store.set_enabled(true).unwrap();
    assert!(matches!(store.approve(pending, &decision(true)).await, Err(Refusal::Revoked)));
}

/// A code goes back only to where it was: not after a newer code, not after the switch went off and on, and also when the browser
/// left while the person was being asked.
#[tokio::test(start_paused = true)]
async fn a_timed_out_code_comes_back_only_while_nothing_replaced_it() {
    let temp = Temp::new("web-pair-return");
    let store = Access::open(temp.path().join("web.json"), "computer").unwrap();
    store.set_enabled(true).unwrap();
    let never: Approve = Arc::new(|_| Box::pin(std::future::pending()));
    let old = store.issue().unwrap();
    let Admission::Pending(pending) = store.admit(join(&old)).unwrap() else { panic!() };
    let newer = store.issue().unwrap();
    assert!(store.approve(pending, &never).await.is_err());
    assert!(store.admit(join(&old)).is_err(), "a newer code replaced it");
    let Admission::Pending(pending) = store.admit(join(&newer)).unwrap() else { panic!() };
    store.set_enabled(false).unwrap();
    store.set_enabled(true).unwrap();
    assert!(store.approve(pending, &never).await.is_err());
    assert!(store.admit(join(&newer)).is_err(), "switching off ended it");
    let left = store.issue().unwrap();
    let Admission::Pending(pending) = store.admit(join(&left)).unwrap() else { panic!() };
    tokio::select! {
        _ = store.approve(pending, &never) => panic!("still asking"),
        () = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
    }
    assert!(matches!(store.admit(join(&left)), Ok(Admission::Pending(_))), "the browser left before an answer");
}

#[tokio::test]
async fn browser_tokens_survive_host_restart_but_not_revocation_or_key_rotation() {
    let temp = Temp::new("web-grants");
    let path = temp.path().join("web.json");
    let store = Access::open(path.clone(), "computer").unwrap();
    store.set_enabled(true).unwrap();
    let (one, token) = pair(&store).await;
    let (two, other) = pair(&store).await;
    assert!(!std::fs::read_to_string(&path).unwrap().contains(&token));
    assert!(store.admit(reconnect(&one.id, &other)).is_err());
    let restarted = Access::open(path.clone(), "computer").unwrap();
    assert!(matches!(restarted.admit(reconnect(&one.id, &token)), Ok(Admission::Ready(_))));
    assert!(!Access::open(path.clone(), "different").unwrap().enabled());
    restarted.set_scope(Some(&one.id), Scope { workspaces: vec!["w".into()], ..Scope::read_only() }).unwrap();
    assert!(!restarted.valid(&one));
    assert!(restarted.valid(&two));
    let Admission::Ready(new) = restarted.admit(reconnect(&one.id, &token)).unwrap() else { panic!() };
    assert_eq!(new.scope.workspaces, ["w"]);
    restarted.revoke(&one.id).unwrap();
    assert!(!restarted.valid(&new));
    assert!(restarted.admit(reconnect(&one.id, &token)).is_err());
    assert!(restarted.valid(&two));
    restarted.set_enabled(false).unwrap();
    restarted.set_enabled(true).unwrap();
    assert!(restarted.admit(reconnect(&two.id, &other)).is_err());
    assert!(restarted.browsers().is_empty());
}

/// The token of a browser let in with a code ends 12 hours later, also after a restart.
#[tokio::test]
async fn a_browser_token_past_its_end_is_refused() {
    let temp = Temp::new("web-token-end");
    let path = temp.path().join("web.json");
    let store = Access::open(path.clone(), "computer").unwrap();
    store.set_enabled(true).unwrap();
    let (lease, token) = pair(&store).await;
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let ends = saved["browsers"][&lease.id]["expires"].as_i64().unwrap();
    assert!((0..=mighty_remote::web::LEASE_SECONDS).contains(&(ends - chrono::Utc::now().timestamp())));
    saved["browsers"][&lease.id]["expires"] = json!(chrono::Utc::now().timestamp());
    std::fs::write(&path, saved.to_string()).unwrap();
    let restarted = Access::open(path, "computer").unwrap();
    assert!(matches!(restarted.admit(reconnect(&lease.id, &token)), Err(Refusal::Revoked)));
    assert!(restarted.browsers().is_empty());
}

/// The name stands in the question the person answers: it may not be empty, long, on two lines or turn the text around.
#[test]
fn a_browser_name_that_could_mislead_the_question_is_refused() {
    let temp = Temp::new("web-name");
    let store = Access::open(temp.path().join("web.json"), "computer").unwrap();
    store.set_enabled(true).unwrap();
    let long = "x".repeat(65);
    for (name, good) in
        [("Web · 사파리", true), (" ", false), (&long, false), ("a\nb", false), ("a\u{202e}b", false), ("a\u{2066}b", false)]
    {
        let code = store.issue().unwrap().to_string();
        let asked = store.admit(Credentials::Pair { code, name: name.into() });
        assert_eq!(matches!(asked, Ok(Admission::Pending(_))), good, "{name:?}");
    }
    // A refused name does not spend the code: the same one still lets a good name ask, and only once.
    let code = store.issue().unwrap().to_string();
    let ask = |name: &str| store.admit(Credentials::Pair { code: code.clone(), name: name.into() });
    assert!(ask("a\nb").is_err());
    assert!(matches!(ask("Web"), Ok(Admission::Pending(_))));
    assert!(ask("Web").is_err());
}

async fn request(router: &WebRouter, method: &str, path: &str, body: Value) -> (u16, Value) {
    let reply = router.request("browser", method, path, body.as_object().unwrap().clone()).await;
    (reply.status, serde_json::from_str(&reply.body).unwrap())
}

#[tokio::test]
async fn browser_lists_details_actions_and_notifications_share_the_same_scope() {
    let world = World::new("web-scope");
    world.desk.update(|s| {
        s.workspaces_mut().push(workspace("private", world.temp.path()));
        let mut bots = workspace("home", world.temp.path());
        bots.bot_home = Some(true);
        s.workspaces_mut().push(bots);
    });
    let mut shell = pane("terminal", "w");
    shell.kind = Some("shell".into());
    let mut full = pane("full", "w");
    full.settings = Some(RunSettings { permission_mode: "fullAccess".into(), ..RunSettings::default() });
    let bot = |name: &str| {
        let mut p = pane(name, "home");
        p.bot = Some(PaneBot { handle: name.into(), ..Default::default() });
        p
    };
    world.desk.set_sessions(vec![pane("visible", "w"), pane("secret", "private"), shell, full, bot("one"), bot("two")]);
    let scope = Scope { workspaces: vec!["w".into(), "home".into()], bots: vec!["one".into()], ..Scope::read_only() };
    let web = WebRouter::new(&world.router, scope.clone());
    let (status, data) = request(&web, "GET", "/m1/state", json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(data["workspaces"].as_array().unwrap().len(), 1);
    assert!(data["workspaces"][0].get("path").is_none());
    let ids: Vec<_> = data["sessions"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    // MC-507: a pane in full access shows like any other in a shared workspace.
    assert_eq!(ids, ["visible", "full", "one"]);
    assert_eq!(request(&web, "GET", "/m1/sessions/visible", json!({})).await.0, 200);
    assert_eq!(request(&web, "GET", "/m1/sessions/full", json!({})).await.0, 200);
    for id in ["secret", "terminal", "two"] {
        assert_eq!(request(&web, "GET", &format!("/m1/sessions/{id}"), json!({})).await.0, 404);
    }
    assert_eq!(request(&web, "POST", "/m1/sessions/visible/submit", json!({"text":"x"})).await.0, 403);
    let _ = web.observe();
    world.desk.update(|s| {
        let secret = Arc::make_mut(&mut s.sessions.as_mut().unwrap()[1]);
        secret.title = Some("different".into());
    });
    assert!(web.observe().is_none());
    let run = WebRouter::new(&world.router, Scope { execute: true, ..scope });
    for path in [
        "/m1/app-update",
        "/m1/sessions/secret/submit",
        "/m1/sessions/visible/worktree",
        "/m1/sessions/visible/permission",
        "/m1/sessions/visible/settings",
        "/m1/sessions/visible/terminal-prompt",
        "/m1/loops/a/merge",
        "/m1/loops/a/forget",
        "/m1/push/register",
        "/m1/sessions/visible/%2e%2e/submit",
        "/m1/sessions/visible%2fsubmit",
        "/m1/workspaces/home/sessions",
    ] {
        assert!(request(&run, "POST", path, json!({})).await.0 >= 400, "{path}");
    }
    assert!(request(&run, "POST", "/m1/sessions/visible/submit", json!({"text":"x","attachments":["no"]})).await.0 >= 400);
    assert!(request(&run, "GET", "/m1/workspaces/w/file?path=notes", json!({})).await.0 >= 400);
    assert!(world.desk.actions().is_empty());
    assert_eq!(world.route("GET", "/m1/sessions/secret", None).await.0, 200, "phone grants stay independent");
}
