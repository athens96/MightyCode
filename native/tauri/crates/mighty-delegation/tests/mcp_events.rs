//! MC-452: the delegation server's MCP events (SEP-3415, revision 2026-07-28) through its stdio loop: negotiation only with a
//! client of the new revision that declares the extension, `events/list`, an `events/stream` subscription delivering `child.done`
//! with the app's facts only, cancellation, refusals, and an older client's traffic unchanged.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mighty_delegation::mcp::delegation::DelegationServer;
use mighty_delegation::mcp::events::{self, CHILD_DONE, EXTENSION, REVISION};
use mighty_delegation::mcp::serve::{self, Output};
use mighty_delegation::model::ChildState;
use mighty_delegation::request::{DelegationChildSummary, DelegationReasonCode, DelegationResponse};
use serde_json::{Value, json};
use tokio::sync::mpsc;

fn new_meta(events: bool) -> Value {
    let capabilities = if events { json!({"extensions": {EXTENSION: {}}}) } else { json!({}) };
    json!({"io.modelcontextprotocol/protocolVersion": REVISION, "io.modelcontextprotocol/clientCapabilities": capabilities})
}

/// The server's loop over a channel, its output in a buffer.
struct Loop {
    input: Option<mpsc::Sender<std::io::Result<Vec<u8>>>>,
    buffer: Arc<Mutex<Vec<u8>>>,
    done: tokio::task::JoinHandle<()>,
}

impl Loop {
    fn start(server: impl FnOnce(Output) -> DelegationServer) -> Loop {
        let (input, receiver) = mpsc::channel(64);
        let buffer = Arc::new(Mutex::new(Vec::<u8>::new()));
        let output: Output = buffer.clone();
        let handler = server(output.clone()).handler();
        let done = tokio::spawn(async move {
            let _ = serve::serve(receiver, output, handler).await;
        });
        Loop { input: Some(input), buffer, done }
    }

    async fn send(&self, message: Value) {
        self.input.as_ref().unwrap().send(Ok(format!("{message}\n").into_bytes())).await.unwrap();
    }

    fn lines(&self) -> Vec<Value> {
        let text = String::from_utf8(self.buffer.lock().unwrap().clone()).unwrap();
        text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// The first line `matches` picks, within `seconds`.
    async fn wait(&self, seconds: u64, matches: impl Fn(&Value) -> bool) -> Value {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
        loop {
            if let Some(found) = self.lines().into_iter().find(|l| matches(l)) {
                return found;
            }
            assert!(tokio::time::Instant::now() < deadline, "no such line in time: {:?}", self.lines());
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn answer(&self, id: i64) -> Value {
        self.wait(10, |l| l["id"] == id).await
    }

    async fn close(mut self) {
        drop(self.input.take());
        tokio::time::timeout(Duration::from_secs(10), self.done).await.expect("the loop ends with its input").unwrap();
    }
}

fn child(id: &str, state: ChildState, revision: i32) -> DelegationChildSummary {
    DelegationChildSummary { id: id.into(), state, revision, agent: "codex".into() }
}

/// A pane whose child `c1` runs for the first `running_reads` reads of its children, then has reported.
fn pane(running_reads: usize) -> (DelegationServer, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    let server = DelegationServer::new(Some(Arc::new(move |request| {
        assert_eq!(request.tool, "list_children", "a stream only ever lists the pane's children");
        let n = counted.fetch_add(1, Ordering::SeqCst);
        let state = if n < running_reads { ChildState::Running } else { ChildState::Reported };
        Box::pin(async move {
            DelegationResponse {
                children: Some(vec![child("c1", state, i32::from(state == ChildState::Reported)), child("c0", ChildState::Merged, 2)]),
                ..DelegationResponse::default()
            }
        })
    })));
    (server, reads)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_client_sees_no_new_revision_and_no_events() {
    let (server, reads) = pane(0);
    let session = Loop::start(|output| server.with_events(output));
    session.send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).await;
    assert_eq!(session.answer(1).await["result"]["protocolVersion"], "2025-06-18");
    session.send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    let list = session.answer(2).await;
    assert!(list["result"].get("resultType").is_none(), "an older revision's result is as before: {list}");
    for (id, method) in [(3, "server/discover"), (4, "events/list"), (5, "events/stream")] {
        session.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {"name": CHILD_DONE}})).await;
        assert_eq!(session.answer(id).await["error"]["code"], -32601, "{method} without revision 2026-07-28");
    }
    // A client of the new revision that does not declare events is left on the old handshake.
    session.send(json!({"jsonrpc": "2.0", "id": 6, "method": "server/discover", "params": {"_meta": new_meta(false)}})).await;
    assert_eq!(session.answer(6).await["error"]["code"], -32601);
    session.close().await;
    assert_eq!(reads.load(Ordering::SeqCst), 0, "nothing was read from the app");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subscriber_hears_its_child_finish_once_with_app_facts_only() {
    let (server, reads) = pane(2);
    let session = Loop::start(|output| server.with_events(output));
    session.send(json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": {"_meta": new_meta(true)}})).await;
    let discovered = session.answer(1).await["result"].clone();
    assert!(discovered["supportedVersions"].as_array().unwrap().contains(&json!(REVISION)), "{discovered}");
    assert_eq!(discovered["capabilities"]["extensions"][EXTENSION], json!({}));
    assert_eq!(discovered["resultType"], "complete");

    session.send(json!({"jsonrpc": "2.0", "id": 2, "method": "events/list", "params": {"_meta": new_meta(true)}})).await;
    let listed = session.answer(2).await["result"].clone();
    let names: Vec<&str> = listed["events"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["child.done", "child.failed"]);
    assert!(listed["events"].as_array().unwrap().iter().all(|e| e["delivery"] == json!(["push"])));

    session.send(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": {"_meta": new_meta(true)}})).await;
    assert_eq!(session.answer(3).await["result"]["resultType"], "complete", "the new revision's results say so");

    session
        .send(json!({"jsonrpc": "2.0", "id": "sub-1", "method": "events/stream",
            "params": {"_meta": new_meta(true), "name": CHILD_DONE, "arguments": {}, "cursor": null, "heartbeatMs": 15000}}))
        .await;
    let active = session.wait(10, |l| l["method"] == "notifications/events/active").await;
    assert_eq!(active["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"], "sub-1");
    assert_eq!(active["params"]["heartbeatMs"], 15000);
    assert_eq!(active["params"]["truncated"], false);
    let event = session.wait(15, |l| l["method"] == "notifications/events/event").await;
    let params = &event["params"];
    assert_eq!(params["name"], CHILD_DONE);
    assert_eq!(params["data"], json!({"child": "c1", "state": "reported", "agent": "codex", "revision": 1}));
    assert_eq!(params["_meta"]["io.modelcontextprotocol/subscriptionId"], "sub-1");
    assert!(params["timestamp"].as_str().is_some_and(|t| !t.is_empty()) && params["cursor"].is_null());
    // The merged child that was already so at the start is no news; the finish is said once.
    tokio::time::sleep(events::CHECK_EVERY * 2).await;
    let said: Vec<Value> = session.lines().into_iter().filter(|l| l["method"] == "notifications/events/event").collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(session.lines().iter().all(|l| l["id"] != "sub-1"), "an open stream is never answered");

    // Cancelled: the stream stops reading the app, and is never answered.
    session.send(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": "sub-1", "reason": "done"}})).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let after = reads.load(Ordering::SeqCst);
    tokio::time::sleep(events::CHECK_EVERY * 2).await;
    assert_eq!(reads.load(Ordering::SeqCst), after, "a cancelled stream reads nothing more");
    assert!(session.lines().iter().all(|l| l["id"] != "sub-1"));
    session.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn subscriptions_that_cannot_be_kept_are_refused_at_once() {
    let refused =
        DelegationServer::new(Some(Arc::new(|_| Box::pin(async { DelegationResponse::refusal(DelegationReasonCode::ClaudeOnly) }))));
    let session = Loop::start(|output| refused.with_events(output));
    let stream = |id: i64, name: &str| json!({"jsonrpc": "2.0", "id": id, "method": "events/stream", "params": {"_meta": new_meta(true), "name": name}});
    session.send(stream(1, "child.done")).await;
    assert_eq!(session.answer(1).await["error"]["code"], events::FORBIDDEN, "a pane that may not delegate hears nothing");
    session.send(stream(2, "build.finished")).await;
    assert_eq!(session.answer(2).await["error"]["code"], events::NOT_FOUND);
    session.close().await;

    // At most MAX_STREAMS at once; the stream ends with the input.
    let (server, _) = pane(usize::MAX);
    let session = Loop::start(|output| server.with_events(output));
    for id in 0..events::MAX_STREAMS as i64 {
        session.send(stream(10 + id, CHILD_DONE)).await;
    }
    session
        .wait(10, |l| l["method"] == "notifications/events/active" && l["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"] == 13)
        .await;
    session.send(stream(20, CHILD_DONE)).await;
    assert_eq!(session.answer(20).await["error"]["code"], events::RESOURCE_EXHAUSTED);
    session.close().await;
}
