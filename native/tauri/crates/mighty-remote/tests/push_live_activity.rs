//! MC-287: the iPhone's Live Activity while the app is closed. The host's board of its own tasks, built from the live progress
//! updates and the alerts it sends, sealed under the phone's push key with the Live Activity AAD, and sent to the relay's
//! `/push/v1/live` route at most every few seconds; the relay and FCM see the envelope only.

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU16;
use std::sync::{Arc, Mutex};

use mighty_platform::BoxFuture;
use mighty_remote::identity::{AuthRequest, Identity, PushRegistrationResult, hash};
use mighty_remote::push::hub::{PushHub, PushSeams};
use mighty_remote::push::live_activity::{
    LIVE_ACTIVITY, LIVE_ACTIVITY_INTERVAL_MS, LIVE_ACTIVITY_RESULT_MS, LiveActivityBoard, PRIORITY_HIGH, PRIORITY_LOW,
};
use mighty_remote::push::message::{self, PushAsk, PushChoices, PushMessage, PushPermission};
use mighty_remote::push::progress::{
    LiveProgress, LiveProgressMessage, LiveProgressSnapshot, PHASE_STOPPED, PHASE_VERIFYING, PHASE_WAITING, PHASE_WORKING, PROGRESS,
    PROGRESS_CARD_TIMEOUT_MS, StepLabels,
};
use mighty_remote::push::seal::{self, MAXIMUM_LIVE_PLAINTEXT};
use mighty_remote::push::transport::{self, LiveActivitySendRequest, PushOutcome, PushSendRequest, PushStatus, PushTransport};
use serde_json::{Value, json};
use support::fake_relay::FileStore;

const NOW: i64 = 1_760_000_000_000;

fn progress(
    session: &str,
    phase: &str,
    step: Option<(u32, u32)>,
    steps: Option<&str>,
    labels: Option<(u32, &[&str])>,
) -> LiveProgressMessage {
    LiveProgressMessage {
        v: 1,
        id: format!("progress:{session}"),
        kind: PROGRESS.into(),
        host_id: "host".into(),
        host_name: "MacBook Pro".into(),
        workspace: "demo".into(),
        title: "Release 0.7.7".into(),
        summary: String::new(),
        session_id: session.into(),
        progress: LiveProgress {
            percent: 40,
            phase: phase.into(),
            step: step.map(|s| s.0),
            total: step.map(|s| s.1),
            label: None,
            started_at_ms: Some(NOW - 60_000),
            indeterminate: false,
            steps: steps.map(str::to_string),
            labels: labels.map(|(from, texts)| StepLabels { from, texts: texts.iter().map(|t| t.to_string()).collect() }),
        },
        seq: NOW,
        at: "2025-10-09T08:53:20Z".into(),
    }
}

fn alert(kind: &str, session: &str, summary: &str, permission: Option<PushPermission>) -> PushMessage {
    PushMessage {
        v: 1,
        id: format!("{kind}:{session}"),
        kind: kind.into(),
        host_id: "host".into(),
        host_name: "MacBook Pro".into(),
        workspace: "demo".into(),
        title: "Release 0.7.7".into(),
        summary: summary.into(),
        session_id: session.into(),
        permission,
        ask: None,
        changes: None,
        at: "2025-10-09T08:53:20Z".into(),
    }
}

fn board_of(update: &[u8]) -> Value {
    serde_json::from_slice(update).expect("the board is JSON")
}

#[test]
fn a_running_task_goes_out_with_its_steps_and_the_next_update_waits_its_interval() {
    let mut board = LiveActivityBoard::new();
    board
        .progress(&progress("pane-1", PHASE_WORKING, Some((3, 6)), Some("awW334"), Some((1, &["2. 조사", "구현", "테스트", "커밋"]))), NOW);
    let update = board.take(NOW).expect("a new run goes out");
    assert_eq!(update.priority, PRIORITY_HIGH, "a run the phone has not seen is high priority");
    assert_eq!(update.stale_date, Some((NOW + PROGRESS_CARD_TIMEOUT_MS) / 1000));
    assert_eq!(update.timestamp, NOW / 1000);
    let doc = board_of(&update.plaintext);
    assert_eq!(doc["v"], 1);
    assert_eq!(doc["more"], 0);
    let task = &doc["tasks"][0];
    assert_eq!(task["s"], "pane-1");
    assert_eq!(task["title"], "Release 0.7.7");
    assert_eq!(task["host"], "MacBook Pro · demo");
    assert_eq!(task["phase"], "working");
    assert_eq!((task["i"].as_u64(), task["n"].as_u64()), (Some(3), Some(6)));
    assert_eq!(task["seg"], "ddcppp");
    assert_eq!(task["step"], "구현", "the focus step's name");
    assert_eq!(task["next"], "테스트");
    assert_eq!(
        task["rows"],
        json!([{"label":"조사","state":"d"},{"label":"구현","state":"c"},{"label":"테스트","state":"p"},{"label":"커밋","state":"p"}]),
        "the step before, the focus and the next two, without the panel's numbers"
    );
    assert_eq!(task["more"], 1, "one step after the list");
    assert_eq!(task["start"], NOW - 60_000);
    assert!(task.get("result").is_none() && task.get("req").is_none());

    let mut later = progress("pane-1", PHASE_WORKING, Some((3, 6)), Some("awW334"), Some((1, &["조사", "구현", "테스트", "커밋"])));
    later.progress.percent = 55;
    board.progress(&later, NOW + 1_000);
    assert!(board.pending());
    assert!(board.take(NOW + 1_000).is_none(), "a steady change waits for the interval");
    let update = board.take(NOW + LIVE_ACTIVITY_INTERVAL_MS).expect("then goes");
    assert_eq!(update.priority, PRIORITY_LOW, "steady progress is low priority");
    assert!(board.take(NOW + 3 * LIVE_ACTIVITY_INTERVAL_MS).is_none(), "nothing changed, nothing goes");
}

#[test]
fn waiting_first_then_running_then_results_and_a_result_leaves_after_a_while() {
    let mut board = LiveActivityBoard::new();
    board.progress(&progress("a", PHASE_WORKING, None, None, None), NOW);
    board.progress(&progress("b", PHASE_WORKING, None, None, None), NOW);
    board.progress(&progress("c", PHASE_WORKING, None, None, None), NOW);
    board.take(NOW).unwrap();
    let permission = PushPermission { request_id: "req-1".into(), run_id: "run-1".into(), buttons: message::BUTTONS_CLAUDE.into() };
    board.alert(&alert(message::PERMISSION, "b", "rm -rf build 허용?", Some(permission)), NOW + 2_000);
    board.alert(&alert(message::COMPLETED, "a", "끝났어요", None), NOW + 2_000);
    // A question about a run the board does not show adds nothing.
    board.alert(&alert(message::QUESTION, "zzz", "?", None), NOW + 2_000);
    let update = board.take(NOW + 2_000).expect("waiting and results go out sooner");
    assert_eq!(update.priority, PRIORITY_HIGH);
    let doc = board_of(&update.plaintext);
    let order: Vec<&str> = doc["tasks"].as_array().unwrap().iter().map(|t| t["s"].as_str().unwrap()).collect();
    assert_eq!(order, ["b", "c", "a"], "waiting, running, result");
    assert_eq!(doc["tasks"][0]["line"], "rm -rf build 허용?");
    assert_eq!(doc["tasks"][0]["req"], json!({"requestId":"req-1","runId":"run-1","buttons":"claude"}));
    assert_eq!(doc["tasks"][2]["result"], "끝났어요");
    assert_eq!(doc["tasks"][2]["pct"], 100);

    board.progress(&progress("c", PHASE_STOPPED, None, None, None), NOW + 10_000);
    board.alert(&alert(message::FAILED, "b", "", None), NOW + 10_000);
    let update = board.take(NOW + 10_000).unwrap();
    assert_eq!(update.stale_date, None, "only results: nothing more is coming");
    let doc = board_of(&update.plaintext);
    assert_eq!(doc["tasks"].as_array().unwrap().len(), 2, "a stopped run leaves");

    assert!(board.take(NOW + 2_000 + LIVE_ACTIVITY_RESULT_MS).is_some(), "the first result left after five minutes");
    assert!(
        board.take(NOW + 10_000 + LIVE_ACTIVITY_RESULT_MS).is_none(),
        "with nothing left nothing goes: the last results stay and other computers' tasks are not wiped"
    );
    assert!(board.is_empty());
}

#[test]
fn more_than_three_tasks_count_as_more_and_a_big_board_fits_the_limit() {
    let mut board = LiveActivityBoard::new();
    let long = "가나다라마바사아자차카타파하".repeat(20);
    let labels: Vec<String> = (0..5).map(|i| format!("{i} {long}")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    for index in 0..6 {
        let mut message = progress(&format!("pane-{index}"), PHASE_WORKING, Some((2, 8)), None, Some((0, &labels)));
        message.title = long.clone();
        message.summary = long.clone();
        message.host_name = long.clone();
        board.progress(&message, NOW);
    }
    let update = board.take(NOW).unwrap();
    assert!(update.plaintext.len() <= MAXIMUM_LIVE_PLAINTEXT, "{} bytes", update.plaintext.len());
    let doc = board_of(&update.plaintext);
    let shown = doc["tasks"].as_array().unwrap().len();
    assert!((1..=3).contains(&shown));
    assert_eq!(doc["more"].as_u64().unwrap() as usize + shown, 6, "every task is counted");
    assert!(seal::seal_live(&update.plaintext, &[7u8; 32], &"h".repeat(43), None).unwrap().len() <= 3300, "the envelope fits APNs' 4 KB");
}

#[test]
fn the_live_seal_opens_only_as_a_live_activity_state() {
    let key = [9u8; 32];
    let handle = "h".repeat(43);
    let envelope = seal::seal_live(b"{\"v\":1}", &key, &handle, Some([1u8; 12])).unwrap();
    assert_eq!(seal::open_live(&envelope, &key, &handle).as_deref(), Some(&b"{\"v\":1}"[..]));
    assert!(seal::open(&envelope, &key, &handle).is_none(), "a state is never read as a push message");
    let push = seal::seal(b"{\"v\":1}", &key, &handle, Some([1u8; 12])).unwrap();
    assert!(seal::open_live(&push, &key, &handle).is_none(), "nor a push message as a state");
    assert!(seal::open_live(&envelope, &key, &"g".repeat(43)).is_none(), "another handle's");
    assert!(seal::seal_live(&vec![b'x'; MAXIMUM_LIVE_PLAINTEXT + 1], &key, &handle, None).is_err());
}

#[test]
fn the_live_request_names_the_route_and_carries_no_task() {
    assert_eq!(transport::live_uri("wss://relay.example.com/ws").as_deref(), Some("https://relay.example.com/push/v1/live"));
    let request = LiveActivitySendRequest {
        server_id: "server".into(),
        handle: "h".repeat(43),
        payload: "AQID".into(),
        timestamp: 1_760_000_000,
        stale_date: Some(1_760_000_600),
        priority: 5,
    };
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(
        body,
        json!({"serverId":"server","handle":"h".repeat(43),"payload":"AQID","event":"update","timestamp":1_760_000_000i64,"staleDate":1_760_000_600i64,"priority":5})
    );
    assert!(!format!("{request:?}").contains("AQID"));
}

fn temp(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("mighty-push-live-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn paired(directory: &Path) -> (Arc<Identity>, String, String) {
    let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(directory.to_path_buf())), true).unwrap());
    let client = "AAECAwQFBgcICQoLDA0ODw".to_string();
    let key = identity.pairing_code(mighty_remote::identity::PairingKind::Phone);
    let request = AuthRequest::from_json(&json!({"type":"auth","pairingKey":*key,"clientId":client,"clientName":"Phone"}));
    let mighty_remote::identity::AuthDecision::Pending(pending) =
        identity.authorize(&request, mighty_remote::identity::AuthPolicy::default()).unwrap()
    else {
        panic!("expected pending registration");
    };
    let token = identity.register(&pending).unwrap().device_token().expect("no token").to_string();
    (identity, client, token)
}

#[derive(Default)]
struct Recording {
    pushes: Mutex<Vec<PushSendRequest>>,
    live: Mutex<Vec<(LiveActivitySendRequest, String)>>,
    /// The status the relay answers a Live Activity update with.
    live_status: AtomicU16,
}

impl PushTransport for Recording {
    fn send(&self, request: PushSendRequest, _url: String, _host_token: String) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.pushes.lock().unwrap().push(request);
        Box::pin(async { Ok(PushOutcome::new(PushStatus::Sent)) })
    }

    fn send_live(
        &self,
        request: LiveActivitySendRequest,
        url: String,
        _host_token: String,
    ) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.live.lock().unwrap().push((request, url));
        let code = match self.live_status.load(std::sync::atomic::Ordering::SeqCst) {
            0 => 202,
            code => code,
        };
        Box::pin(async move { Ok(PushOutcome::from_status(code, None)) })
    }
}

fn snapshot(session: &str, status: &str, percent: u8) -> LiveProgressSnapshot {
    snapshot_in(session, status, percent, PHASE_WORKING)
}

fn snapshot_in(session: &str, status: &str, percent: u8, phase: &str) -> LiveProgressSnapshot {
    LiveProgressSnapshot {
        session_id: session.into(),
        workspace: "demo".into(),
        title: "Claude 1".into(),
        status: status.into(),
        summary: String::new(),
        asking: false,
        progress: (status == "running").then(|| LiveProgress {
            percent,
            phase: phase.into(),
            step: None,
            total: None,
            label: None,
            started_at_ms: Some(NOW),
            indeterminate: false,
            steps: None,
            labels: None,
        }),
    }
}

#[tokio::test]
async fn the_hub_sends_the_sealed_board_to_a_live_activity_phone_and_stops_when_the_relay_has_no_token() {
    let directory = temp("hub");
    let (identity, client, token) = paired(&directory);
    let transport = Arc::new(Recording::default());
    let clock = Arc::new(Mutex::new(NOW));
    let clock_ref = clock.clone();
    let seams = PushSeams {
        transport: transport.clone(),
        retry_delays: vec![],
        wait: Arc::new(|_| Box::pin(async {})),
        clock: Arc::new(move || *clock_ref.lock().unwrap()),
        relay: Arc::new(|| "wss://relay.example.invalid".to_string()),
        remote_on: Arc::new(|| true),
    };
    let hub = PushHub::new(identity.clone(), "Test Mac", seams);
    let handle = "h".repeat(43);
    let kinds = vec![PROGRESS.to_string(), LIVE_ACTIVITY.to_string()];
    assert_eq!(hub.register(&client, &handle, &kinds), PushRegistrationResult::Saved);

    async fn observe(hub: &Arc<PushHub>, snapshots: &[LiveProgressSnapshot]) {
        for handle in hub.observe_progress(snapshots) {
            handle.await.unwrap();
        }
    }
    observe(&hub, &[snapshot("pane-1", "idle", 0)]).await;
    *clock.lock().unwrap() += 6_000;
    observe(&hub, &[snapshot("pane-1", "running", 30)]).await;
    {
        let live = transport.live.lock().unwrap();
        assert_eq!(live.len(), 1, "the new run goes to the Live Activity");
        let (request, url) = &live[0];
        assert_eq!(url, "https://relay.example.invalid/push/v1/live");
        assert_eq!(request.priority, PRIORITY_HIGH);
        let key = seal::key(&hash(&token), &client).unwrap();
        assert!(!request.payload.contains("Claude"), "the relay sees no title");
        let board = board_of(&seal::open_live(&request.payload, &key, &handle).expect("the widget opens it"));
        assert_eq!(board["tasks"][0]["s"], "pane-1");
        assert_eq!(board["tasks"][0]["title"], "Claude 1");
        assert_eq!(board["tasks"][0]["host"], "Test Mac · demo");
    }
    assert_eq!(transport.pushes.lock().unwrap().len(), 1, "and the progress push still goes");

    // The relay holds no token for the phone: it is left out until it registers again.
    transport.live_status.store(409, std::sync::atomic::Ordering::SeqCst);
    *clock.lock().unwrap() += 13_000;
    observe(&hub, &[snapshot("pane-1", "running", 60)]).await;
    assert_eq!(transport.live.lock().unwrap().len(), 2);
    *clock.lock().unwrap() += 13_000;
    observe(&hub, &[snapshot("pane-1", "running", 90)]).await;
    assert_eq!(transport.live.lock().unwrap().len(), 2, "turned off for that phone");
    assert!(!identity.push_devices().is_empty(), "the phone's push handle stays");

    transport.live_status.store(0, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(hub.register(&client, &handle, &kinds), PushRegistrationResult::Saved);
    *clock.lock().unwrap() += 13_000;
    observe(&hub, &[snapshot_in("pane-1", "running", 92, PHASE_VERIFYING)]).await;
    assert_eq!(transport.live.lock().unwrap().len(), 3, "registering again turns it on");

    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}

#[tokio::test]
async fn a_phone_without_the_live_activity_kind_gets_no_live_activity_update() {
    let directory = temp("kindless");
    let (identity, client, _) = paired(&directory);
    let transport = Arc::new(Recording::default());
    let clock = Arc::new(Mutex::new(NOW));
    let clock_ref = clock.clone();
    let seams = PushSeams {
        transport: transport.clone(),
        retry_delays: vec![],
        wait: Arc::new(|_| Box::pin(async {})),
        clock: Arc::new(move || *clock_ref.lock().unwrap()),
        relay: Arc::new(|| "wss://relay.example.invalid".to_string()),
        remote_on: Arc::new(|| true),
    };
    let hub = PushHub::new(identity.clone(), "Test Mac", seams);
    assert_eq!(hub.register(&client, &"h".repeat(43), &[PROGRESS.to_string()]), PushRegistrationResult::Saved);
    for handle in hub.observe_progress(&[snapshot("pane-1", "idle", 0)]) {
        handle.await.unwrap();
    }
    *clock.lock().unwrap() += 6_000;
    for handle in hub.observe_progress(&[snapshot("pane-1", "running", 30)]) {
        handle.await.unwrap();
    }
    assert_eq!(transport.pushes.lock().unwrap().len(), 1);
    assert!(transport.live.lock().unwrap().is_empty());
    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}

/// MC-433 (0.8.7 review): the `stopped` live update that closes a run's card reads the widget summary afresh; one read
/// up to 30 s earlier, while the run was going, would tell a phone with the app closed that the task still runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_stopped_update_carries_a_fresh_widget_summary() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let directory = temp("stopped-widget");
    let (identity, client, token) = paired(&directory);
    let transport = Arc::new(Recording::default());
    let clock = Arc::new(Mutex::new(NOW));
    let clock_ref = clock.clone();
    let seams = PushSeams {
        transport: transport.clone(),
        retry_delays: vec![],
        wait: Arc::new(|_| Box::pin(async {})),
        clock: Arc::new(move || *clock_ref.lock().unwrap()),
        relay: Arc::new(|| "wss://relay.example.invalid".to_string()),
        remote_on: Arc::new(|| true),
    };
    let hub = PushHub::new(identity.clone(), "Test Mac", seams);
    let handle = "h".repeat(43);
    assert_eq!(hub.register(&client, &handle, &[PROGRESS.to_string()]), PushRegistrationResult::Saved);
    let running = Arc::new(AtomicU32::new(0));
    let reads = running.clone();
    hub.set_widget_summary(Some(Arc::new(move || {
        let n = reads.load(Ordering::SeqCst);
        vec![format!("{{\"version\":1,\"tasks\":{n},\"waiting\":0}}")]
    })));
    async fn observe(hub: &Arc<PushHub>, snapshots: &[LiveProgressSnapshot]) {
        for handle in hub.observe_progress(snapshots) {
            handle.await.unwrap();
        }
    }
    observe(&hub, &[snapshot("pane-1", "idle", 0)]).await;
    *clock.lock().unwrap() += 6_000;
    running.store(1, Ordering::SeqCst);
    observe(&hub, &[snapshot("pane-1", "running", 30)]).await;
    // The run ends 20 s later; the app's summary now counts nothing running.
    *clock.lock().unwrap() += 20_000;
    running.store(0, Ordering::SeqCst);
    observe(&hub, &[snapshot("pane-1", "idle", 0)]).await;
    let key = seal::key(&hash(&token), &client).unwrap();
    let sent: Vec<Value> = transport
        .pushes
        .lock()
        .unwrap()
        .iter()
        .map(|r| serde_json::from_slice(&seal::open(&r.payload, &key, &r.handle).unwrap()).unwrap())
        .collect();
    let last = sent.last().expect("a stopped update");
    assert_eq!(last["progress"]["phase"], PHASE_STOPPED);
    assert_eq!(last["widget"]["tasks"], 0, "the stopped update should say nothing runs any more");
    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}

/// MC-571: the widget lists every task's steps, so a live update that tells of a new step reads the summary afresh; one that only
/// moves the percent reuses the last read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_update_of_a_new_step_carries_a_fresh_widget_summary() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let directory = temp("step-widget");
    let (identity, client, token) = paired(&directory);
    let transport = Arc::new(Recording::default());
    let clock = Arc::new(Mutex::new(NOW));
    let clock_ref = clock.clone();
    let seams = PushSeams {
        transport: transport.clone(),
        retry_delays: vec![],
        wait: Arc::new(|_| Box::pin(async {})),
        clock: Arc::new(move || *clock_ref.lock().unwrap()),
        relay: Arc::new(|| "wss://relay.example.invalid".to_string()),
        remote_on: Arc::new(|| true),
    };
    let hub = PushHub::new(identity.clone(), "Test Mac", seams);
    assert_eq!(hub.register(&client, &"h".repeat(43), &[PROGRESS.to_string()]), PushRegistrationResult::Saved);
    let (step, reads) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let (now_at, count) = (step.clone(), reads.clone());
    hub.set_widget_summary(Some(Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
        vec![format!("{{\"version\":1,\"step\":{}}}", now_at.load(Ordering::SeqCst))]
    })));
    let at = |n: u32, percent: u8| {
        let mut live = snapshot("pane-1", "running", percent);
        let progress = live.progress.as_mut().unwrap();
        (progress.step, progress.total) = (Some(n), Some(4));
        live
    };
    let key = seal::key(&hash(&token), &client).unwrap();
    let sent = || -> Vec<(u64, u64)> {
        let pushes = transport.pushes.lock().unwrap();
        pushes
            .iter()
            .map(|r| serde_json::from_slice::<Value>(&seal::open(&r.payload, &key, &r.handle).unwrap()).unwrap())
            .map(|m| (m["progress"]["step"].as_u64().unwrap(), m["widget"]["step"].as_u64().unwrap()))
            .collect()
    };
    for handle in hub.observe_progress(&[snapshot("pane-1", "idle", 0)]) {
        handle.await.unwrap();
    }
    // Each look within 30 s of the read before it.
    for (n, percent) in [(1, 10), (2, 30), (3, 55), (3, 72)] {
        *clock.lock().unwrap() += 12_000;
        step.store(n, Ordering::SeqCst);
        for handle in hub.observe_progress(&[at(n, percent)]) {
            handle.await.unwrap();
        }
    }
    let sent = sent();
    assert!(sent.iter().any(|(n, _)| *n == 3) && sent.iter().all(|(n, widget)| n == widget), "(card, widget) steps: {sent:?}");
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert_eq!(reads.load(Ordering::SeqCst), 3, "the same step reuses the read");
    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}

/// MC-569: a question's choices ride on the iPhone's board as buttons, and stay through the wait's own progress updates.
#[test]
fn a_question_offers_its_first_two_choices_on_the_board() {
    let mut board = LiveActivityBoard::new();
    board.progress(&progress("a", PHASE_WORKING, None, None, None), NOW);
    board.take(NOW).unwrap();
    let ask = PushAsk {
        request_id: "req-1".into(),
        run_id: "run-1".into(),
        choices: PushChoices { options: vec!["기존 색 유지".into(), "새 색 만들기".into(), "셋째".into()], count: 3 },
    };
    board.alert(&PushMessage { ask: Some(ask), ..alert(message::QUESTION, "a", "버튼 색을 어떻게 할까요?", None) }, NOW + 2_000);
    board.progress(&progress("a", PHASE_WAITING, None, None, None), NOW + 2_500);
    let doc = board_of(&board.take(NOW + 4_000).unwrap().plaintext);
    assert_eq!(doc["tasks"][0]["req"], json!({"requestId":"req-1","runId":"run-1","buttons":"choices"}));
    assert_eq!(doc["tasks"][0]["opts"], json!(["기존 색 유지", "새 색 만들기"]));
    board.progress(&progress("a", PHASE_WORKING, None, None, None), NOW + 20_000);
    let doc = board_of(&board.take(NOW + 20_000).unwrap().plaintext);
    assert!(doc["tasks"][0].get("req").is_none() && doc["tasks"][0].get("opts").is_none(), "answered");

    // Two buttons that read the same once cut are no buttons.
    let same = "가".repeat(30);
    let ask = PushAsk {
        request_id: "req-2".into(),
        run_id: "run-1".into(),
        choices: PushChoices { options: vec![format!("{same}1"), format!("{same}2")], count: 2 },
    };
    board.alert(&PushMessage { ask: Some(ask), ..alert(message::QUESTION, "a", "어느 쪽?", None) }, NOW + 30_000);
    let doc = board_of(&board.take(NOW + 40_000).unwrap().plaintext);
    assert_eq!((doc["tasks"][0]["phase"].as_str(), doc["tasks"][0]["line"].as_str()), (Some("waiting"), Some("어느 쪽?")));
    assert!(doc["tasks"][0].get("req").is_none() && doc["tasks"][0].get("opts").is_none(), "{doc}");
}
