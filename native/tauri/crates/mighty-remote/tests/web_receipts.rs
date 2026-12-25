//! The same command, a lost response and simultaneous human replies across browser tabs.
mod support;
use mighty_composer::pending::SubmitReceipt;
use mighty_core::permission::ToolPermissionRequest;
use mighty_remote::{
    phone::{desk::ActionAnswer, router::WebRouter},
    relay::connection::MobileReply,
    web::{Access, Admission, Approve, Credentials, Lease, Scope},
};
use serde_json::{Value, json};
use std::sync::Arc;
use support::desk::{World, pane};
use uuid::Uuid;

const SEND: &str = "/m1/sessions/pane/submit";
const ANSWER: &str = "/m1/sessions/pane/permission";
fn data(reply: &MobileReply) -> Value {
    serde_json::from_str(&reply.body).unwrap()
}
fn command(id: &str, input: Value) -> Option<Value> {
    Some(json!({"actionId":id,"input":input}))
}
async fn grant(store: &Access) -> Lease {
    let code = store.issue().unwrap();
    let Admission::Pending(request) = store.admit(Credentials::Pair { code: code.to_string(), name: "tab".into() }).unwrap() else {
        panic!()
    };
    let approve: Approve = Arc::new(|_| Box::pin(async { true }));
    store.approve(request, &approve).await.unwrap().0
}

struct Subject {
    world: World,
    router: WebRouter,
    store: Arc<Access>,
    lease: Lease,
}
impl Subject {
    async fn new() -> Self {
        let world = World::new("requests");
        world.desk.set_sessions(vec![pane("pane", "w")]);
        let scope = Scope { execute: true, respond: true, workspaces: vec!["w".into()], ..Scope::read_only() };
        let router = WebRouter::new(&world.router, scope.clone());
        let store = Arc::new(Access::open(world.temp.path().join("web.json"), "server").unwrap());
        store.set_enabled(true).unwrap();
        store.set_scope(None, scope).unwrap();
        let lease = grant(&store).await;
        Self { world, router, store, lease }
    }
    async fn post(&self, path: &str, body: Option<Value>) -> MobileReply {
        self.store.request(&self.lease, &self.router, "POST", path, body).await
    }
    async fn lookup(&self, id: &str) -> MobileReply {
        self.store.request(&self.lease, &self.router, "GET", &format!("/m1/requests/{id}"), None).await
    }
    fn restart(&mut self) {
        self.store = Arc::new(Access::open(self.world.temp.path().join("web.json"), "server").unwrap());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn concurrent_requests_are_recorded_once_with_only_receipt_metadata() {
    let mut desk = Subject::new().await;
    desk.world.desk.calls().action = Some(Arc::new(|action| {
        assert_eq!(action.action, "web-submit");
        Ok(ActionAnswer::Receipt(SubmitReceipt::with_ids("started", Some("entry"), Some("run"))))
    }));
    let id = Uuid::new_v4().to_string();
    let body = command(&id, json!({"text":"sensitive prompt"}));
    let (a, b) = tokio::join!(desk.post(SEND, body.clone()), desk.post(SEND, body.clone()));
    assert!(a.status == 202 || b.status == 202);
    assert_eq!(desk.world.desk.actions().len(), 1);
    let result = data(&desk.lookup(&id).await);
    assert_eq!(result["state"], "accepted");
    assert_eq!(result["status"], 202);
    assert_eq!(result["runId"], "run");
    assert_eq!(result["sessionId"], "pane");
    assert_eq!(result["entryId"], "entry");
    assert_eq!(desk.post(SEND, command(&id, json!({"text":"different"}))).await.status, 409);
    assert_eq!(desk.post("/m1/sessions/pane/stop", body.clone()).await.status, 409);
    assert_eq!(desk.post(SEND, Some(json!({"text":"no id"}))).await.status, 400);
    assert_eq!(desk.post(SEND, command("bad-id", json!({}))).await.status, 400);
    assert_eq!(desk.post(SEND, command(&Uuid::new_v4().to_string(), json!({"text":"x","cwd":"/"}))).await.status, 400);
    for file in std::fs::read_dir(desk.world.temp.path().join("web.requests")).unwrap() {
        let payload = std::fs::read_to_string(file.unwrap().path()).unwrap();
        assert!(!payload.contains("sensitive prompt"));
        assert!(!payload.contains(&desk.lease.id));
    }
    desk.restart();
    assert_eq!(data(&desk.lookup(&id).await), result);
    assert_eq!(data(&desk.post(SEND, body).await)["runId"], "run");
    assert_eq!(desk.world.desk.actions().len(), 1);
    let other = grant(&desk.store).await;
    assert_eq!(desk.store.request(&other, &desk.router, "GET", &format!("/m1/requests/{id}"), None).await.status, 404);
    desk.world.desk.set_sessions(vec![]);
    assert_eq!(desk.lookup(&id).await.status, 404);
    desk.store.revoke(&desk.lease.id).unwrap();
    assert_eq!(desk.lookup(&id).await.status, 403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn disconnect_does_not_cancel_an_accepted_command_and_a_crash_never_replays_it() {
    let mut desk = Subject::new().await;
    let id = Uuid::new_v4().to_string();
    let body = command(&id, json!({"text":"once"}));
    let started = Arc::new(tokio::sync::Notify::new());
    let (resume, wait) = std::sync::mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    let signal = started.clone();
    desk.world.desk.calls().action = Some(Arc::new(move |_| {
        signal.notify_one();
        wait.lock().unwrap().recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        Ok(ActionAnswer::Value(json!("queued")))
    }));
    let (store, router, lease, request) = (desk.store.clone(), desk.router.clone(), desk.lease.clone(), body.clone());
    let socket = tokio::spawn(async move { store.request(&lease, &router, "POST", SEND, request).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), started.notified()).await.unwrap();
    socket.abort();
    assert_eq!(data(&desk.lookup(&id).await)["state"], "pending");
    let folder = desk.world.temp.path().join("web.requests");
    let file = std::fs::read_dir(folder).unwrap().next().unwrap().unwrap().path();
    let interrupted = std::fs::read(&file).unwrap();
    resume.send(()).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while data(&desk.lookup(&id).await)["state"] != "accepted" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    std::fs::write(file, interrupted).unwrap();
    desk.restart();
    assert_eq!(data(&desk.lookup(&id).await)["state"], "unknown");
    desk.post(SEND, body).await;
    assert_eq!(desk.world.desk.actions().len(), 1);
}

#[tokio::test]
async fn the_first_valid_answer_wins_even_with_different_browser_and_action_ids() {
    let desk = Subject::new().await;
    {
        let mut calls = desk.world.desk.calls();
        calls.running.insert("pane".into());
        let mut question = ToolPermissionRequest::new("p", "pane", "tool", "Bash", "{}", "summary");
        question.can_allow = true;
        calls.permissions.push(question);
    }
    let other = grant(&desk.store).await;
    let answer = |choice: Value| command(&Uuid::new_v4().to_string(), json!({"requestId":"p","runId":"pane","allow":choice}));
    assert_eq!(desk.post(ANSWER, answer(json!("bad"))).await.status, 400);
    let (a, b) = tokio::join!(
        desk.post(ANSWER, answer(json!(false))),
        desk.store.request(&other, &desk.router, "POST", ANSWER, answer(json!(true)))
    );
    let mut status = [a.status, b.status];
    status.sort();
    assert_eq!(status, [200, 409]);
    assert_eq!(desk.world.desk.calls().answered.len(), 1);
    desk.world.desk.calls().permissions.clear();
    assert_eq!(desk.post(ANSWER, answer(json!(true))).await.status, 409);
}

/// The request ran, but the browser was disconnected meanwhile: it hears nothing of the answer, and what looks like an id but is too
/// long for one is not kept on disk.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_browser_disconnected_while_its_request_ran_gets_no_answer() {
    let desk = Subject::new().await;
    let (store, browser) = (desk.store.clone(), desk.lease.id.clone());
    let long = "answer text ".repeat(20);
    let entry = long.clone();
    desk.world.desk.calls().action = Some(Arc::new(move |_| {
        store.revoke(&browser).unwrap();
        Ok(ActionAnswer::Receipt(SubmitReceipt::with_ids("started", Some(&entry), Some("run"))))
    }));
    let reply = desk.post(SEND, command(&Uuid::new_v4().to_string(), json!({"text":"once"}))).await;
    assert_eq!(desk.world.desk.actions().len(), 1);
    assert_eq!(reply.status, 403);
    assert!(!reply.body.contains(&long));
    let files: Vec<_> = std::fs::read_dir(desk.world.temp.path().join("web.requests")).unwrap().collect();
    assert_eq!(files.len(), 1);
    let kept = std::fs::read_to_string(files[0].as_ref().unwrap().path()).unwrap();
    assert!(kept.contains("\"runId\":\"run\"") && !kept.contains("answer text"), "{kept}");
}
