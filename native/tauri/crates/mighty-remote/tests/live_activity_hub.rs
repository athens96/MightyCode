//! The Live Activity board through the push hub (MC-287, 0.7.7 review): a run that ends just after an update still shows its result,
//! and a run that waits keeps its question and buttons through the progress updates that follow.

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mighty_platform::BoxFuture;
use mighty_remote::identity::{AuthRequest, Identity, PushRegistrationResult, hash};
use mighty_remote::push::hub::{PushHub, PushSeams};
use mighty_remote::push::live_activity::LIVE_ACTIVITY;
use mighty_remote::push::message::{self, PushRequest};
use mighty_remote::push::planner::PushPane;
use mighty_remote::push::progress::{LiveProgress, LiveProgressSnapshot, PHASE_VERIFYING, PHASE_WAITING, PHASE_WORKING, PROGRESS};
use mighty_remote::push::seal;
use mighty_remote::push::transport::{LiveActivitySendRequest, PushOutcome, PushSendRequest, PushStatus, PushTransport};
use serde_json::{Value, json};
use support::fake_relay::FileStore;

const NOW: i64 = 1_760_000_000_000;

fn temp(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("mc-review-live-{name}-{}-{nanos}", std::process::id()));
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
    live: Mutex<Vec<LiveActivitySendRequest>>,
}

impl PushTransport for Recording {
    fn send(&self, request: PushSendRequest, _url: String, _host_token: String) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.pushes.lock().unwrap().push(request);
        Box::pin(async { Ok(PushOutcome::new(PushStatus::Sent)) })
    }

    fn send_live(
        &self,
        request: LiveActivitySendRequest,
        _url: String,
        _host_token: String,
    ) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.live.lock().unwrap().push(request);
        Box::pin(async move { Ok(PushOutcome::from_status(202, None)) })
    }
}

fn snapshot(session: &str, status: &str, percent: u8, phase: &str) -> LiveProgressSnapshot {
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

struct Rig {
    hub: Arc<PushHub>,
    transport: Arc<Recording>,
    clock: Arc<Mutex<i64>>,
    key: zeroize::Zeroizing<[u8; 32]>,
    handle: String,
    directory: PathBuf,
}

fn rig(name: &str) -> Rig {
    let directory = temp(name);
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
    let kinds: Vec<String> =
        [message::COMPLETED, message::FAILED, message::PERMISSION, PROGRESS, LIVE_ACTIVITY].iter().map(|k| k.to_string()).collect();
    assert_eq!(hub.register(&client, &handle, &kinds), PushRegistrationResult::Saved);
    let key = seal::key(&hash(&token), &client).unwrap();
    Rig { hub, transport, clock, key, handle, directory }
}

impl Rig {
    /// What the app does on every change of its panes (src-tauri/src/mobile.rs): the alerts, then the live progress.
    async fn pass(&self, pane: PushPane, snapshot: LiveProgressSnapshot) {
        for handle in self.hub.push(&[pane]) {
            handle.await.unwrap();
        }
        for handle in self.hub.observe_progress(&[snapshot]) {
            handle.await.unwrap();
        }
    }

    /// The app's later looks while an update is due (`progress_due`).
    async fn later(&self, ms: i64, snapshot: LiveProgressSnapshot) {
        *self.clock.lock().unwrap() += ms;
        if self.hub.progress_due() {
            for handle in self.hub.observe_progress(&[snapshot]) {
                handle.await.unwrap();
            }
        }
    }

    fn boards(&self) -> Vec<Value> {
        self.transport
            .live
            .lock()
            .unwrap()
            .iter()
            .map(|r| serde_json::from_slice(&seal::open_live(&r.payload, &self.key, &self.handle).expect("opens")).unwrap())
            .collect()
    }

    fn shown(&self) -> String {
        self.boards()
            .iter()
            .map(|b| {
                let t = &b["tasks"][0];
                format!("phase={} pct={} req={} line={:?}", t["phase"], t["pct"], t.get("req").is_some(), t["line"].as_str().unwrap_or(""))
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

fn pane(status: &str, requests: Vec<PushRequest>) -> PushPane {
    PushPane::new("pane-1", "demo", "Claude 1", status, Some("All 42 tests pass."), requests)
}

/// A run that ends within a second of its last Live Activity update: the result is held back by the one-second interval, and the
/// live progress `stopped` of the same pass must not take the result off the board before an update says the run ended.
#[tokio::test]
async fn a_run_that_ends_just_after_an_update_still_shows_its_result_on_the_live_activity() {
    let rig = rig("completed");
    rig.pass(pane("idle", vec![]), snapshot("pane-1", "idle", 0, PHASE_WORKING)).await;
    *rig.clock.lock().unwrap() += 6_000;
    rig.pass(pane("running", vec![]), snapshot("pane-1", "running", 30, PHASE_WORKING)).await;
    *rig.clock.lock().unwrap() += 6_000;
    rig.pass(pane("running", vec![]), snapshot("pane-1", "running", 60, PHASE_VERIFYING)).await;
    println!("while it runs:      {}", rig.shown());
    assert_eq!(rig.boards().len(), 2);

    // 500 ms later the run completes.
    *rig.clock.lock().unwrap() += 500;
    rig.pass(pane("completed", vec![]), snapshot("pane-1", "completed", 0, PHASE_WORKING)).await;
    for _ in 0..6 {
        rig.later(5_000, snapshot("pane-1", "completed", 0, PHASE_WORKING)).await;
    }
    println!("30 s after the end: {}", rig.shown());
    println!("alert pushes sent:  {}", rig.transport.pushes.lock().unwrap().len());
    let last = rig.boards().last().cloned().unwrap();
    rig.hub.dispose();
    let _ = std::fs::remove_dir_all(&rig.directory);
    assert_eq!(last["tasks"][0]["phase"], "completed", "the Live Activity's last update must say the run ended");
}

/// A run that asks for permission: the alert puts the request (the Allow/Deny buttons) on the board, and the live progress updates
/// of the same wait (phase `waiting`) must keep it.
#[tokio::test]
async fn a_waiting_runs_request_stays_through_the_progress_updates_that_follow_it() {
    let rig = rig("waiting");
    rig.pass(pane("idle", vec![]), snapshot("pane-1", "idle", 0, PHASE_WORKING)).await;
    *rig.clock.lock().unwrap() += 6_000;
    rig.pass(pane("running", vec![]), snapshot("pane-1", "running", 30, PHASE_WORKING)).await;
    *rig.clock.lock().unwrap() += 20_000;
    let asking = vec![PushRequest::new("req-1", "run-1", message::PERMISSION, "git push", message::BUTTONS_CLAUDE)];
    rig.pass(pane("running", asking.clone()), snapshot("pane-1", "running", 30, PHASE_WAITING)).await;
    println!("when it asks:    {}", rig.shown());
    for _ in 0..3 {
        rig.later(5_000, snapshot("pane-1", "running", 30, PHASE_WAITING)).await;
    }
    println!("15 s later:      {}", rig.shown());
    let boards = rig.boards();
    let last = boards.last().cloned().unwrap();
    rig.hub.dispose();
    let _ = std::fs::remove_dir_all(&rig.directory);
    assert!(boards.iter().any(|b| b["tasks"][0].get("req").is_some()), "the request reaches the phone at all");
    assert!(last["tasks"][0].get("req").is_some(), "while the run still waits, the board's last update must still carry the request");
}

/// Two questions of one pane (parallel tool calls): the one answered elsewhere leaves the board, whose buttons then answer the one
/// that still waits; with none left the board has no buttons.
#[tokio::test]
async fn an_answered_request_leaves_the_board_to_the_one_still_waiting() {
    let rig = rig("answered");
    rig.pass(pane("idle", vec![]), snapshot("pane-1", "idle", 0, PHASE_WORKING)).await;
    *rig.clock.lock().unwrap() += 6_000;
    rig.pass(pane("running", vec![]), snapshot("pane-1", "running", 30, PHASE_WORKING)).await;
    let ask = |id: &str| PushRequest::new(id, "run-1", message::PERMISSION, &format!("git {id}"), message::BUTTONS_CLAUDE);
    let mut shown = vec![];
    for waiting in [vec![ask("a"), ask("b")], vec![ask("a")], vec![]] {
        *rig.clock.lock().unwrap() += 20_000;
        rig.pass(pane("running", waiting), snapshot("pane-1", "running", 30, PHASE_WAITING)).await;
        for _ in 0..2 {
            rig.later(5_000, snapshot("pane-1", "running", 30, PHASE_WAITING)).await;
        }
        let task = rig.boards().last().unwrap()["tasks"][0].clone();
        shown.push((task["req"]["requestId"].as_str().map(str::to_string), task["line"].as_str().unwrap().to_string()));
    }
    rig.hub.dispose();
    let _ = std::fs::remove_dir_all(&rig.directory);
    assert_eq!(shown, [(Some("b".into()), "git b".into()), (Some("a".into()), "git a".into()), (None, String::new())]);
}
