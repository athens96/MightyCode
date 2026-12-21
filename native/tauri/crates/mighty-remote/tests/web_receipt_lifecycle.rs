//! MC-499: a receipt belongs to the browser, ends even when its dispatch does not, and does not outlive its use.
mod support;
use mighty_remote::{
    identity::hash,
    phone::{desk::ActionAnswer, router::WebRouter},
    relay::connection::MobileReply,
    web::{Access, Admission, Approve, Credentials, Lease, Scope},
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime},
};
use support::desk::{World, pane};
use uuid::Uuid;

const SEND: &str = "/m1/sessions/pane/submit";
const DAY: i64 = 86400;

fn data(reply: &MobileReply) -> Value {
    serde_json::from_str(&reply.body).unwrap()
}
fn command(id: &str, input: Value) -> Option<Value> {
    Some(json!({"actionId":id,"input":input}))
}
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

async fn grant(store: &Access) -> (Lease, String) {
    let code = store.issue().unwrap();
    let Admission::Pending(request) = store.admit(Credentials::Pair { code: code.to_string(), name: "tab".into() }).unwrap() else {
        panic!()
    };
    let approve: Approve = Arc::new(|_| Box::pin(async { true }));
    let (lease, token) = store.approve(request, &approve).await.unwrap();
    (lease, token.unwrap().to_string())
}

fn scope() -> Scope {
    Scope { execute: true, workspaces: vec!["w".into()], ..Scope::read_only() }
}

struct Subject {
    world: World,
    router: WebRouter,
    store: Arc<Access>,
    lease: Lease,
    token: String,
}

impl Subject {
    async fn new() -> Self {
        let world = World::new("receipt-life");
        world.desk.set_sessions(vec![pane("pane", "w")]);
        world.desk.calls().action = Some(Arc::new(|_| Ok(ActionAnswer::Value(json!("queued")))));
        let router = WebRouter::new(&world.router, scope());
        let store = Arc::new(Access::open(world.temp.path().join("web.json"), "server").unwrap());
        store.set_enabled(true).unwrap();
        store.set_scope(None, scope()).unwrap();
        let (lease, token) = grant(&store).await;
        Self { world, router, store, lease, token }
    }
    async fn post(&self, path: &str, body: Option<Value>) -> MobileReply {
        self.store.request(&self.lease, &self.router, "POST", path, body).await
    }
    async fn lookup(&self, id: &str) -> MobileReply {
        self.store.request(&self.lease, &self.router, "GET", &format!("/m1/requests/{id}"), None).await
    }
    fn folder(&self) -> PathBuf {
        self.world.temp.path().join("web.requests")
    }
    fn files(&self) -> Vec<PathBuf> {
        match std::fs::read_dir(self.folder()) {
            Ok(list) => list.map(|f| f.unwrap().path()).collect(),
            Err(_) => vec![],
        }
    }
    fn key(&self, action: &str) -> PathBuf {
        self.folder().join(format!("{}.json", hash(&format!("server\n{}\n{action}", self.lease.id))))
    }
    fn restart(&mut self) {
        self.store = Arc::new(Access::open(self.world.temp.path().join("web.json"), "server").unwrap());
    }
    fn age(&self, action: &str, days: i64) {
        let path = self.key(action);
        let mut saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        saved["created"] = json!(now() - days * DAY);
        std::fs::write(path, saved.to_string()).unwrap();
    }
}

#[tokio::test]
async fn a_scope_change_keeps_the_browsers_receipts_and_the_target_is_checked_again() {
    let mut desk = Subject::new().await;
    let id = Uuid::new_v4().to_string();
    assert_eq!(desk.post(SEND, command(&id, json!({"text":"hi"}))).await.status, 202);
    // Widening the grant ends the connection; the receipt still answers the same browser.
    let wider = Scope { respond: true, ..scope() };
    desk.store.set_scope(Some(&desk.lease.id), wider.clone()).unwrap();
    let Admission::Ready(lease) = desk.store.admit(Credentials::Token { id: desk.lease.id.clone(), token: desk.token.clone() }).unwrap()
    else {
        panic!()
    };
    desk.lease = lease;
    desk.router = WebRouter::new(&desk.world.router, wider);
    let found = desk.lookup(&id).await;
    assert_eq!(found.status, 200, "{}", found.body);
    assert_eq!(data(&found)["state"], "accepted");
    // The same action again is answered from its receipt.
    assert_eq!(data(&desk.post(SEND, command(&id, json!({"text":"hi"}))).await)["state"], "accepted");
    assert_eq!(desk.world.desk.actions().len(), 1);
    // A narrower grant reads nothing of the old target.
    let reader = Scope::read_only();
    desk.store.set_scope(Some(&desk.lease.id), reader.clone()).unwrap();
    let Admission::Ready(lease) = desk.store.admit(Credentials::Token { id: desk.lease.id.clone(), token: desk.token.clone() }).unwrap()
    else {
        panic!()
    };
    desk.lease = lease;
    desk.router = WebRouter::new(&desk.world.router, reader);
    assert_eq!(desk.lookup(&id).await.status, 404);
    desk.restart();
    assert_eq!(desk.lookup(&id).await.status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dispatch_that_panics_is_unknown_and_not_pending_forever() {
    let desk = Subject::new().await;
    {
        let mut calls = desk.world.desk.calls();
        calls.extra_capabilities = vec!["bots".into()];
        calls.web_bots = Some(json!({"bots":[{"handle":"reviewer","id":"pane"}],"reports":[],"approvals":[]}));
        calls.web_bot_answer = Some(Arc::new(|_| panic!("the desk failed")));
    }
    let id = Uuid::new_v4().to_string();
    let body = Some(json!({"actionId":id,"input":{},"bot":{"paneId":"pane"}}));
    let reply = desk.post("/m1/bots/reviewer/sleep", body.clone()).await;
    assert!(reply.status >= 500);
    let found = desk.lookup(&id).await;
    assert_eq!(found.status, 200);
    assert_eq!(data(&found)["state"], "unknown");
    // Never run again.
    desk.post("/m1/bots/reviewer/sleep", body).await;
    assert_eq!(desk.world.desk.calls().web_bot_requests.len(), 1);
}

#[tokio::test]
async fn an_unwritten_receipt_is_unknown_and_is_swept() {
    let mut desk = Subject::new().await;
    let id = Uuid::new_v4().to_string();
    std::fs::create_dir_all(desk.folder()).unwrap();
    let path = desk.key(&id);
    // The process ended between the exclusive create and the first write.
    std::fs::write(&path, b"").unwrap();
    desk.restart();
    let found = desk.lookup(&id).await;
    assert_eq!(found.status, 200, "{}", found.body);
    assert_eq!(data(&found)["state"], "unknown");
    assert_eq!(desk.post(SEND, command(&id, json!({"text":"hi"}))).await.status, 503);
    assert!(desk.world.desk.actions().is_empty());
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(2 * 3600)).unwrap();
    drop(file);
    desk.restart();
    desk.store.sweep_requests();
    assert!(!path.exists());
}

#[tokio::test]
async fn receipts_last_thirty_days_and_refusals_only_briefly() {
    let mut desk = Subject::new().await;
    let (old, recent, refused) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
    for id in [&old, &recent] {
        assert_eq!(desk.post(SEND, command(id, json!({"text":"hi"}))).await.status, 202);
    }
    desk.world.desk.calls().action = Some(Arc::new(|_| Err(mighty_remote::phone::desk::MobileError::Changed)));
    assert_eq!(desk.post(SEND, command(&refused, json!({"text":"busy"}))).await.status, 409);
    assert_eq!(data(&desk.lookup(&refused).await)["state"], "rejected");
    desk.age(&old, 31);
    desk.age(&recent, 29);
    desk.restart();
    desk.store.sweep_requests();
    assert_eq!(desk.lookup(&old).await.status, 404);
    assert!(!desk.key(&old).exists());
    assert_eq!(data(&desk.lookup(&recent).await)["state"], "accepted");
    assert_eq!(data(&desk.lookup(&refused).await)["state"], "rejected");
    desk.age(&refused, 1);
    desk.restart();
    desk.store.sweep_requests();
    assert!(!desk.key(&refused).exists());
    assert!(desk.key(&recent).exists());
}

/// MC-511 S8 / MC-513: a browser at its 4096 receipts drops its oldest finished ones to make room, so it is never locked out for
/// 30 days, restarts included. Receipts still pending or of unknown outcome are kept: only when every slot is one of those is it
/// refused, and then other browsers still have room.
#[tokio::test]
async fn a_full_browser_makes_room_with_its_oldest_finished_receipts() {
    let mut desk = Subject::new().await;
    std::fs::create_dir_all(desk.folder()).unwrap();
    let device = hash(&format!("server\n{}", desk.lease.id));
    let write = |name: &str, created: i64, decision: Value, completed: Value| {
        let saved = json!({"created":created,"grant":device,"digest":"d","intent":{"target":{"Pane":"pane"},"decision":decision},
            "completed":completed});
        let path = desk.folder().join(format!("{}.json", hash(name)));
        std::fs::write(&path, saved.to_string()).unwrap();
        path
    };
    let done = json!({"status":202,"fields":{}});
    // 4092 of unknown outcome (a crash before completion), the newest; then a 5xx outcome and three finished ones, older.
    for n in 0..4092 {
        write(&format!("unknown{n}"), now() - 60, Value::Null, Value::Null);
    }
    let crashed = write("crashed", now() - 25 * DAY, Value::Null, json!({"status":500,"fields":{}}));
    let decided = write("decided", now() - 20 * DAY, json!("decision"), done.clone());
    let oldest = write("oldest", now() - 10 * DAY, Value::Null, done.clone());
    let newer = write("newer", now() - DAY, Value::Null, done);
    assert_eq!(desk.files().len(), 4096, "the browser is at its limit");
    desk.restart();
    let send = || command(&Uuid::new_v4().to_string(), json!({"text":"hi"}));
    assert_eq!(desk.post(SEND, send()).await.status, 202);
    assert!(!decided.exists() && oldest.exists() && newer.exists(), "the oldest finished one went first");
    assert_eq!(desk.post(SEND, send()).await.status, 202);
    assert!(!oldest.exists() && newer.exists());
    // After a restart the browser's own finished receipts keep making room.
    desk.restart();
    assert_eq!(desk.post(SEND, send()).await.status, 202);
    assert!(!newer.exists());
    assert!(crashed.exists(), "a 5xx outcome reads as unknown and stays");
    assert_eq!(desk.files().len(), 4096);
    // Now every slot but the three new ones is unknown, and those three are finished: they make room for each other.
    for _ in 0..4 {
        assert_eq!(desk.post(SEND, send()).await.status, 202);
    }
    assert_eq!(desk.files().len(), 4096);
    // Every slot pending or unknown: refused, and another browser still has room.
    let before = desk.files();
    for path in &before {
        let mut saved: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        saved["completed"] = Value::Null;
        std::fs::write(path, saved.to_string()).unwrap();
    }
    desk.restart();
    assert_eq!(desk.post(SEND, send()).await.status, 429);
    assert_eq!(desk.files().len(), 4096);
    let (other, _) = grant(&desk.store).await;
    assert_eq!(desk.store.request(&other, &desk.router, "POST", SEND, send()).await.status, 202);
}

#[tokio::test]
async fn turning_web_off_or_resetting_deletes_the_receipts() {
    let desk = Subject::new().await;
    assert_eq!(desk.post(SEND, command(&Uuid::new_v4().to_string(), json!({"text":"hi"}))).await.status, 202);
    assert_eq!(desk.files().len(), 1);
    desk.store.set_enabled(false).unwrap();
    assert!(!desk.folder().exists());
    desk.store.set_enabled(true).unwrap();
    let (lease, _) = grant(&desk.store).await;
    let id = Uuid::new_v4().to_string();
    assert_eq!(desk.store.request(&lease, &desk.router, "POST", SEND, command(&id, json!({"text":"again"}))).await.status, 202);
    assert_eq!(desk.files().len(), 1);
    desk.store.reset().unwrap();
    assert!(!desk.folder().exists());
}
