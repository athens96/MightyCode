//! MC-393: a paired phone lets a new browser in by the pictures of its key, or refuses it, over the real router and the real grants.
mod support;
use mighty_core::model::MobileRemoteSettings;
use mighty_remote::phone::router::WebRouter;
use mighty_remote::relay::connection::MobileDevice;
use mighty_remote::web::{AnswerError, Approval, Approve, Credentials, Lease, Pending, Refusal, Scope, link_pictures};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Duration;
use support::desk::{World, pane, workspace};
use support::web_link::Host;

const LIST: &str = "/m1/web-approvals";

struct Room {
    host: Host,
    world: World,
}
impl Room {
    async fn new() -> Room {
        let host = Host::new();
        host.link().await;
        host.access.set_scope(None, Scope { workspaces: vec!["w".into()], execute: true, ..Scope::read_only() }).unwrap();
        let access = host.access.clone();
        let world = World::with("web-phone", |o| o.web_access = Some(Arc::new(move || Some(access.clone()))));
        Room { host, world }
    }
    /// A browser starts asking; the computer answers as `ask` says.
    fn asks(&self, pending: Pending, ask: Approve) -> tokio::task::JoinHandle<Result<Lease, Refusal>> {
        let access = self.host.access.clone();
        tokio::spawn(async move { access.approve(pending, &ask).await.map(|(lease, _)| lease) })
    }
    async fn listed(&self) -> Vec<Value> {
        let (status, body) = self.world.route("GET", LIST, None).await;
        assert_eq!(status, 200, "{body}");
        body["approvals"].as_array().unwrap().clone()
    }
    async fn shown(&self) -> String {
        for _ in 0..50 {
            if let Some(ask) = self.listed().await.first() {
                return ask["id"].as_str().unwrap().to_owned();
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("the phone was never shown the browser");
    }
    async fn answer(&self, id: &str, verb: &str) -> u16 {
        self.world.route("POST", &format!("{LIST}/{id}/{verb}"), Some(json!({}))).await.0
    }
    async fn revision(&self) -> i64 {
        self.world.router.changed();
        self.world.route("GET", "/m1/state", None).await.1["webApprovalsRevision"].as_i64().unwrap()
    }
}

/// The computer's dialog, open until it is answered or dropped; the count is how many are open.
fn dialog(open: &Arc<AtomicUsize>, after: Option<(Duration, bool)>) -> Approve {
    struct Open(Arc<AtomicUsize>);
    impl Drop for Open {
        fn drop(&mut self) {
            self.0.fetch_sub(1, SeqCst);
        }
    }
    let open = open.clone();
    Arc::new(move |_: Approval| {
        open.fetch_add(1, SeqCst);
        let shown = Open(open.clone());
        Box::pin(async move {
            let _shown = shown;
            let Some((wait, answer)) = after else { return std::future::pending().await };
            tokio::time::sleep(wait).await;
            answer
        })
    })
}

#[tokio::test(start_paused = true)]
async fn a_phone_lets_the_browser_in_and_the_computers_dialog_closes() {
    let room = Room::new().await;
    let open = Arc::new(AtomicUsize::new(0));
    let before = room.revision().await;
    assert!(room.listed().await.is_empty());
    let (input, device) = room.host.browser(2, 7, "Web · copied");
    let asked = room.asks(room.host.pending(&input), dialog(&open, None));
    let id = room.shown().await;
    assert_eq!(open.load(SeqCst), 1);
    assert_eq!(room.revision().await, before + 1, "a phone's state poll wakes and reads the list");

    let (_, body) = room.world.route("GET", LIST, None).await;
    assert_eq!(body["computer"], "Fixture");
    let ask = &body["approvals"][0];
    assert_eq!(ask["name"], "Web · copied");
    assert_eq!(ask["pictures"], json!(link_pictures(&device).unwrap()));
    assert_eq!(ask["access"], json!({"read":true, "execute":true, "respond":false, "settings":false}));
    assert_eq!(ask["workspaces"][0]["path"], json!(room.world.folder().to_string_lossy()));
    assert!((58..=60).contains(&ask["secondsLeft"].as_i64().unwrap()));
    assert_ne!(id, device);
    assert!(!body.to_string().contains(&device), "the device id stays on the computer");

    assert_eq!(room.answer(&id, "allow").await, 200);
    let lease = asked.await.unwrap().unwrap();
    assert_eq!(lease.id, device);
    assert_eq!(lease.scope, room.host.access.initial());
    assert!(room.host.access.valid(&lease));
    assert_eq!(open.load(SeqCst), 0, "the dialog closed by itself");
    assert!(room.listed().await.is_empty());
    assert_eq!(room.revision().await, before + 2);
    // Late and repeated answers change nothing, whichever way they go.
    assert_eq!(room.answer(&id, "deny").await, 404);
    assert_eq!(room.answer(&id, "allow").await, 404);
    assert!(room.host.access.valid(&lease));
}

#[tokio::test(start_paused = true)]
async fn a_phone_refuses_the_browser() {
    let room = Room::new().await;
    let open = Arc::new(AtomicUsize::new(0));
    let asked = room.asks(room.host.pending(&room.host.browser(2, 7, "x").0), dialog(&open, None));
    let id = room.shown().await;
    assert_eq!(room.answer(&id, "deny").await, 200);
    assert_eq!(asked.await.unwrap().err(), Some(Refusal::Denied));
    assert_eq!(open.load(SeqCst), 0);
    assert!(room.host.access.browsers().is_empty());
    assert_eq!(room.answer(&id, "allow").await, 404, "a refusal is final");
}

/// The computer answers first: the phone's card goes, and its answer finds nothing.
#[tokio::test(start_paused = true)]
async fn the_computers_answer_takes_the_phones_card_away() {
    for allow in [true, false] {
        let room = Room::new().await;
        let open = Arc::new(AtomicUsize::new(0));
        let asked = room.asks(room.host.pending(&room.host.browser(2, 7, "x").0), dialog(&open, Some((Duration::from_secs(5), allow))));
        let id = room.shown().await;
        let result = asked.await.unwrap();
        assert_eq!(result.is_ok(), allow);
        assert!(room.listed().await.is_empty());
        assert_eq!(room.answer(&id, if allow { "deny" } else { "allow" }).await, 404);
        assert_eq!(room.host.access.browsers().len(), usize::from(allow));
    }
}

/// Both sides, and two phones, answer in the same instant: one answer counts, and only it is told that it did.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_answers_at_the_same_moment_exactly_one_counts() {
    for _ in 0..40 {
        let room = Room::new().await;
        let (go, _) = tokio::sync::broadcast::channel::<()>(4);
        let mut start = go.subscribe();
        let dialog = Arc::new(std::sync::Mutex::new(Some(async move {
            let _ = start.recv().await;
            true
        })));
        // The computer allows; both phones refuse.
        let ask: Approve = Arc::new(move |_| Box::pin(dialog.lock().unwrap().take().expect("asked once")));
        let asked = room.asks(room.host.pending(&room.host.browser(2, 7, "x").0), ask);
        let id = room.shown().await;
        let phones = [0, 1].map(|_| {
            let (access, id, mut start) = (room.host.access.clone(), id.clone(), go.subscribe());
            tokio::spawn(async move {
                let _ = start.recv().await;
                access.answer(&id, false).await
            })
        });
        go.send(()).unwrap();
        let lease = asked.await.unwrap();
        let mut taken = 0;
        for phone in phones {
            match phone.await.unwrap() {
                Ok(()) => taken += 1,
                Err(error) => assert_eq!(error, AnswerError::Gone),
            }
        }
        assert_eq!(taken, usize::from(lease.is_err()), "a phone hears that it decided only when it did");
        assert_eq!(room.host.access.browsers().len(), usize::from(lease.is_ok()));
    }
}

#[tokio::test(start_paused = true)]
async fn an_ask_ends_with_its_time_and_with_its_browser() {
    let room = Room::new().await;
    let open = Arc::new(AtomicUsize::new(0));
    let asked = room.asks(room.host.pending(&room.host.browser(2, 7, "x").0), dialog(&open, None));
    let id = room.shown().await;
    assert_eq!(asked.await.unwrap().err(), Some(Refusal::Timeout));
    assert!(room.listed().await.is_empty());
    assert_eq!(room.answer(&id, "allow").await, 404, "too late");
    // The browser asks again, under a new id, and leaves.
    let asked = room.asks(room.host.pending(&room.host.browser(2, 7, "x").0), dialog(&open, None));
    let next = room.shown().await;
    assert_ne!(next, id);
    assert_eq!(room.answer(&id, "allow").await, 404, "an old id never reaches the next ask");
    asked.abort();
    let _ = asked.await;
    assert!(room.listed().await.is_empty());
    assert_eq!(room.answer(&next, "allow").await, 404);
    assert_eq!(open.load(SeqCst), 0);
    assert!(room.host.access.browsers().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_web_switched_off_or_a_changed_grant_ends_the_phones_card() {
    for off in [true, false] {
        let room = Room::new().await;
        let open = Arc::new(AtomicUsize::new(0));
        let asked = room.asks(room.host.pending(&room.host.browser(2, 7, "x").0), dialog(&open, Some((Duration::from_secs(9), true))));
        let id = room.shown().await;
        if off {
            room.host.access.set_enabled(false).unwrap();
            room.host.access.set_enabled(true).unwrap();
        } else {
            room.host.access.set_scope(None, Scope::read_only()).unwrap();
        }
        assert!(room.listed().await.is_empty());
        assert_eq!(room.answer(&id, "allow").await, 404);
        // The computer's own answer is thrown away as before.
        assert_eq!(asked.await.unwrap().err(), Some(Refusal::Revoked));
        assert!(room.host.access.browsers().is_empty());
    }
}

/// Browsers in line come to the phone one after the other, each with its own pictures and id.
#[tokio::test(start_paused = true)]
async fn the_next_browser_in_line_is_a_new_ask() {
    let room = Room::new().await;
    let open = Arc::new(AtomicUsize::new(0));
    let first = room.asks(room.host.pending(&room.host.browser(2, 7, "same").0), dialog(&open, None));
    let id = room.shown().await;
    let (input, device) = room.host.browser(3, 9, "same");
    let second = room.asks(room.host.pending(&input), dialog(&open, None));
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(room.listed().await.len(), 1);
    assert_eq!(room.answer(&id, "deny").await, 200);
    assert_eq!(first.await.unwrap().err(), Some(Refusal::Denied));
    let next = room.shown().await;
    assert_ne!(next, id);
    let ask = room.listed().await.remove(0);
    assert_eq!(ask["pictures"], json!(link_pictures(&device).unwrap()));
    assert!(ask["secondsLeft"].as_i64().unwrap() <= 57, "the wait in line counts");
    assert_eq!(room.answer(&next, "allow").await, 200);
    assert_eq!(second.await.unwrap().unwrap().id, device);
}

/// A one-time code has no key, so there is nothing to compare: only the computer is asked.
#[tokio::test(start_paused = true)]
async fn a_one_time_code_is_left_to_the_computer() {
    let room = Room::new().await;
    let code = room.host.access.issue().unwrap();
    let credentials = Credentials::Pair { code: code.to_string(), name: "Web".into() };
    let mighty_remote::web::Admission::Pending(pending) = room.host.access.admit(credentials).unwrap() else { panic!() };
    let open = Arc::new(AtomicUsize::new(0));
    let asked = room.asks(pending, dialog(&open, Some((Duration::from_secs(5), true))));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(open.load(SeqCst), 1);
    assert!(room.listed().await.is_empty());
    assert!(asked.await.unwrap().is_ok());
}

/// The phone says yes or no and nothing else.
#[tokio::test(start_paused = true)]
async fn a_phone_cannot_change_the_grant_or_guess_a_route() {
    let room = Room::new().await;
    let open = Arc::new(AtomicUsize::new(0));
    let (input, device) = room.host.browser(2, 7, "x");
    let asked = room.asks(room.host.pending(&input), dialog(&open, None));
    let id = room.shown().await;
    let allow = format!("{LIST}/{id}/allow");
    assert_eq!(room.world.route("POST", &allow, Some(json!({"scope":{"respond":true}}))).await.0, 400);
    for (method, path) in [
        ("GET", allow.clone()),
        ("POST", LIST.into()),
        ("POST", format!("{LIST}/{id}")),
        ("POST", format!("{LIST}/{id}/approve")),
        ("POST", format!("{LIST}/{id}/allow/")),
        ("POST", format!("{LIST}/{device}/allow")),
        ("POST", format!("{LIST}/x/allow")),
        ("POST", format!("{LIST}/0/allow")),
        ("POST", format!("{LIST}//allow")),
        ("GET", "/m1/web-approvalsx".into()),
    ] {
        assert_eq!(room.world.route(method, &path, None).await.0, 404, "{method} {path}");
    }
    assert_eq!(room.world.route("GET", &format!("{LIST}?a=1"), None).await.0, 400);
    assert_eq!(room.world.from("legacy", "POST", &allow, None).await.status, 403, "a phone with no token of its own");
    assert_eq!(room.world.from("legacy", "GET", LIST, None).await.status, 403);
    assert!(!asked.is_finished(), "none of them answered");
    assert_eq!(room.answer(&id, "allow").await, 200);
    assert_eq!(asked.await.unwrap().unwrap().scope, room.host.access.initial());
}

/// A browser must not let a browser in, whatever it was granted, and neither may a paired computer.
#[tokio::test(start_paused = true)]
async fn browsers_and_computers_neither_see_nor_answer_it() {
    let room = Room::new().await;
    let open = Arc::new(AtomicUsize::new(0));
    let asked = room.asks(room.host.pending(&room.host.browser(2, 7, "x").0), dialog(&open, None));
    let id = room.shown().await;
    let everything = Scope { workspaces: vec!["w".into()], bots: vec![], read: true, execute: true, respond: true, settings: true };
    let browser = WebRouter::new(&room.world.router, everything);
    let paths = [LIST.to_owned(), format!("{LIST}/{id}/allow"), format!("{LIST}/{id}/deny"), format!("/m1/./web-approvals/{id}/allow")];
    for path in &paths {
        for method in ["GET", "POST"] {
            assert_eq!(browser.request("b", method, path, Default::default()).await.status, 404, "browser {method} {path}");
            let computer = MobileDevice { client_id: "c".into(), name: "Mac".into(), direct: false, desktop: true };
            let reply = room.world.router.route(computer, method.into(), path.clone(), None).await;
            assert_eq!(reply.status, 404, "computer {method} {path}");
        }
    }
    let state: Value = serde_json::from_str(&browser.request("b", "GET", "/m1/state", Default::default()).await.body).unwrap();
    assert!(state.get("webApprovalsRevision").is_none(), "{state}");
    let info: Value = serde_json::from_str(&browser.request("b", "GET", "/m1/info", Default::default()).await.body).unwrap();
    assert!(!info["capabilities"].to_string().contains("webApproval"));
    assert!(!asked.is_finished());
    assert_eq!(room.answer(&id, "deny").await, 200, "still the phone's to answer");
    let _ = asked.await;
}

/// A phone held to the shared workspaces is not told of, and cannot open, a grant with another one.
#[tokio::test(start_paused = true)]
async fn a_phone_held_to_shared_workspaces_answers_only_for_those() {
    let room = Room::new().await;
    let other = room.world.temp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    room.world.desk.update(|s| {
        s.workspaces.as_mut().unwrap().push(workspace("other", &other));
        s.mobile_remote = Some(MobileRemoteSettings { enabled: true, phone_shared_only: true, ..Default::default() });
    });
    room.world.desk.set_sessions(vec![pane("one", "other")]);
    room.world.desk.calls().shared = vec!["w".into()];
    let open = Arc::new(AtomicUsize::new(0));
    let ask = || room.asks(room.host.pending(&room.host.browser(2, 7, "x").0), dialog(&open, None));
    let first = ask();
    let id = room.shown().await;
    assert_eq!(room.answer(&id, "deny").await, 200);
    let _ = first.await;
    let wider = Scope { workspaces: vec!["w".into(), "other".into()], ..Scope::read_only() };
    room.host.access.set_scope(None, wider.clone()).unwrap();
    assert!(!room.world.router.offers_web_approval(&wider));
    let second = ask();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(room.listed().await.is_empty());
    let hidden = room.host.access.asking().unwrap().id;
    assert_eq!(room.answer(&hidden, "allow").await, 404);
    assert!(!second.is_finished());
    second.abort();
}

/// A desk without the web: an older phone's list is unchanged and the routes are unknown.
#[tokio::test]
async fn a_host_without_the_web_has_no_such_routes() {
    let world = World::new("web-phone-none");
    assert!(world.route("GET", "/m1/state", None).await.1.get("webApprovalsRevision").is_none());
    assert_eq!(world.route("GET", LIST, None).await.0, 404);
}
