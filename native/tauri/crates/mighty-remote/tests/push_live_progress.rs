//! Tests for live work-in-progress Android push telemetry, monotonic throttling, opaque collapse keys,
//! and PushHub end-to-end sealed delivery.

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use mighty_core::model::{AgentActivity, AgentRunTiming, LogEntry, RunSession, TodoItem, TodoProgress, Workspace};
use mighty_core::time::DateTimeOffset;
use mighty_platform::BoxFuture;
use mighty_remote::identity::{AuthRequest, Identity, PushRegistrationResult, hash};
use mighty_remote::push::hub::{PushHub, PushSeams};
use mighty_remote::push::message;
use mighty_remote::push::progress::{
    self, LiveProgress, LiveProgressMessage, LiveProgressPlanner, LiveProgressSnapshot, PHASE_ANALYZING, PHASE_STARTING, PHASE_STOPPED,
    PHASE_VERIFYING, PHASE_WAITING, PHASE_WORKING, PROGRESS, PROGRESS_COOLDOWN_MS,
};
use mighty_remote::push::seal;
use mighty_remote::push::transport::{PushOutcome, PushSendRequest, PushStatus, PushTransport};
use serde_json::{Value, json};
use support::fake_relay::FileStore;

fn temp(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("mighty-push-progress-{name}-{}-{nanos}", std::process::id()));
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
struct CollapseRecordingTransport {
    sent: Mutex<Vec<(PushSendRequest, Option<String>)>>,
}

impl PushTransport for CollapseRecordingTransport {
    fn send(&self, request: PushSendRequest, _url: String, _host_token: String) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.sent.lock().unwrap().push((request, None));
        Box::pin(async { Ok(PushOutcome::new(PushStatus::Sent)) })
    }

    fn send_with_collapse(
        &self,
        request: PushSendRequest,
        collapse_key: Option<String>,
        _url: String,
        _host_token: String,
    ) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.sent.lock().unwrap().push((request, collapse_key));
        Box::pin(async { Ok(PushOutcome::new(PushStatus::Sent)) })
    }
}

fn snap(session_id: &str, status: &str, phase: Option<&str>, percent: u8, summary: &str) -> LiveProgressSnapshot {
    LiveProgressSnapshot {
        session_id: session_id.into(),
        workspace: "demo".into(),
        title: "Claude 1".into(),
        status: status.into(),
        summary: summary.into(),
        progress: phase.map(|p| LiveProgress {
            percent,
            phase: p.into(),
            step: None,
            total: None,
            label: None,
            started_at_ms: Some(1_760_000_000_000),
            indeterminate: false,
        }),
    }
}

#[test]
fn extract_progress_snapshots_reads_todos_activities_and_waiting_state() {
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("mightycode".into()), ..Workspace::default() }];
    let started = DateTimeOffset::from_utc_ticks(621_355_968_000_000_000 + 1_760_000_000_000 * 10_000);
    let with_todos = RunSession {
        id: Some("pane-1".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 1".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        run_timing: Some(AgentRunTiming {
            started_at: started,
            last_observed_at: started,
            finished_at: None,
            is_approximate: false,
        }),
        current_activity: Some(AgentActivity {
            id: "a1".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            state: "running".into(),
            summary: "cargo test -p mighty-remote".into(),
            tool_name: Some("Bash".into()),
            output: None,
            duration_ms: None,
        }),
        todo_progress: Some(TodoProgress {
            run_id: Some("run-1".into()),
            items: Some(vec![
                TodoItem { content: Some("Design".into()), status: Some("completed".into()), active_form: None, id: None },
                TodoItem {
                    content: Some("Run tests".into()),
                    status: Some("in_progress".into()),
                    active_form: Some("Running verification tests".into()),
                    id: None,
                },
                TodoItem { content: Some("Commit".into()), status: Some("pending".into()), active_form: None, id: None },
            ]),
        }),
        ..RunSession::default()
    };

    let analyzing = RunSession {
        id: Some("pane-2".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 2".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        current_activity: Some(AgentActivity {
            id: "a2".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            state: "running".into(),
            summary: "Reading notification.ts".into(),
            tool_name: Some("Read".into()),
            output: None,
            duration_ms: None,
        }),
        logs: Some(vec![LogEntry::new("l1".into(), "user", "check push".into(), "t".into(), None)]),
        ..RunSession::default()
    };

    let snapshots = progress::extract_progress_snapshots(&[&with_todos, &analyzing], &workspaces, &|id| id == "pane-2");
    assert_eq!(snapshots.len(), 2);

    let p1 = snapshots[0].progress.as_ref().expect("todos progress");
    assert_eq!(p1.phase, PHASE_VERIFYING);
    assert_eq!(p1.step, Some(2));
    assert_eq!(p1.total, Some(3));
    assert_eq!(p1.percent, 50);
    assert_eq!(p1.label.as_deref(), Some("Running verification tests"));
    assert_eq!(p1.started_at_ms, Some(1_760_000_000_000));
    assert!(!p1.indeterminate);

    let p2 = snapshots[1].progress.as_ref().expect("waiting progress");
    assert_eq!(p2.phase, PHASE_WAITING);
}

#[test]
fn live_progress_planner_throttles_enforces_monotonic_percent_and_emits_stopped_cleanup() {
    let mut planner = LiveProgressPlanner::new();
    // Baseline: idle session emits nothing
    assert!(planner.observe(&[snap("pane-1", "idle", None, 0, "")], "h", "Mac", 1_000, "2026-12-02T00:00:01Z").is_empty());

    // Run starts -> emits immediately
    let started = planner.observe(
        &[snap("pane-1", "running", Some(PHASE_STARTING), 12, "Starting task")],
        "h",
        "Mac",
        2_000,
        "2026-12-02T00:00:02Z",
    );
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].kind, PROGRESS);
    assert_eq!(started[0].progress.phase, PHASE_STARTING);
    assert_eq!(started[0].progress.percent, 12);

    // Same phase + small delta within cooldown -> suppressed
    assert!(planner
        .observe(
            &[snap("pane-1", "running", Some(PHASE_STARTING), 18, "Still starting")],
            "h",
            "Mac",
            5_000,
            "2026-12-02T00:00:05Z",
        )
        .is_empty());

    // Phase changes to working -> emits immediately
    let working = planner.observe(
        &[snap("pane-1", "running", Some(PHASE_WORKING), 55, "Editing runtime.ts")],
        "h",
        "Mac",
        6_000,
        "2026-12-02T00:00:06Z",
    );
    assert_eq!(working.len(), 1);
    assert_eq!(working[0].progress.phase, PHASE_WORKING);
    assert_eq!(working[0].progress.percent, 55);

    // Even if a noisy phase reports a lower percent, monotonic progress holds at >= 55%
    let analyzing = planner.observe(
        &[snap("pane-1", "running", Some(PHASE_ANALYZING), 30, "Inspecting tests")],
        "h",
        "Mac",
        7_000,
        "2026-12-02T00:00:07Z",
    );
    assert_eq!(analyzing.len(), 1);
    assert_eq!(analyzing[0].progress.percent, 55);

    // After cooldown elapsed, summary/progress jump emits again
    let jumped = planner.observe(
        &[snap("pane-1", "running", Some(PHASE_ANALYZING), 75, "Checking remaining cases")],
        "h",
        "Mac",
        7_000 + PROGRESS_COOLDOWN_MS,
        "2026-12-02T00:00:19Z",
    );
    assert_eq!(jumped.len(), 1);
    assert_eq!(jumped[0].progress.percent, 75);

    // Stopped run emits cleanup push so Android clears ongoing bar
    let stopped = planner.observe(
        &[snap("pane-1", "stopped", None, 0, "")],
        "h",
        "Mac",
        7_000 + PROGRESS_COOLDOWN_MS + 1_000,
        "2026-12-02T00:00:20Z",
    );
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].progress.phase, PHASE_STOPPED);
}

#[test]
fn live_progress_message_encodes_safely_redacts_debug_and_builds_opaque_collapse_key() {
    let msg = LiveProgressMessage {
        v: 1,
        id: "progress:pane-secret:1:1".into(),
        kind: PROGRESS.into(),
        host_id: "host-secret".into(),
        host_name: "Private Mac".into(),
        workspace: "secret-repo".into(),
        title: "Secret Title".into(),
        summary: "Sensitive summary".into(),
        session_id: "pane-secret".into(),
        progress: LiveProgress {
            percent: 62,
            phase: PHASE_VERIFYING.into(),
            step: Some(3),
            total: Some(5),
            label: Some("Secret step".into()),
            started_at_ms: Some(1_760_000_000_000),
            indeterminate: false,
        },
        at: "2026-12-02T03:00:00Z".into(),
    };
    let debug = format!("{msg:?}");
    assert!(!debug.contains("Private Mac") && !debug.contains("Sensitive summary") && !debug.contains("Secret Title"));

    let encoded = msg.encoded_for_push().expect("fits");
    let parsed: Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(parsed["v"], 1);
    assert_eq!(parsed["kind"], "progress");
    assert_eq!(parsed["progress"]["percent"], 62);
    assert_eq!(parsed["progress"]["phase"], "verifying");
    assert_eq!(parsed["progress"]["step"], 3);
    assert_eq!(parsed["progress"]["total"], 5);
    assert_eq!(parsed["progress"]["label"], "Secret step");

    let key = progress::collapse_key("host-secret", "pane-secret");
    assert!(key.starts_with("lp_"));
    assert_eq!(key.len(), 19);
    assert!(!key.contains("pane-secret") && !key.contains("host-secret"));
    assert_eq!(key, progress::collapse_key("host-secret", "pane-secret"));
    assert_ne!(key, progress::collapse_key("host-secret", "pane-other"));

    let req = PushSendRequest { server_id: "s".into(), handle: "h".into(), payload: "p".into() };
    let wire: Value = serde_json::from_slice(&req.body_with_collapse(Some(&key))).unwrap();
    assert_eq!(wire["collapseKey"], key);
    let plain_wire: Value = serde_json::from_slice(&req.body()).unwrap();
    assert!(plain_wire.get("collapseKey").is_none());
}

#[tokio::test]
async fn push_hub_observe_progress_seals_with_collapse_key_and_respects_viewing() {
    let directory = temp("hub");
    let (identity, client, token) = paired(&directory);
    let transport = Arc::new(CollapseRecordingTransport::default());
    let clock = Arc::new(Mutex::new(1_760_000_000_000i64));
    let clock_ref = clock.clone();
    let on = Arc::new(AtomicBool::new(true));
    let seams = PushSeams {
        transport: transport.clone(),
        retry_delays: vec![],
        wait: Arc::new(|_| Box::pin(async {})),
        clock: Arc::new(move || *clock_ref.lock().unwrap()),
        relay: Arc::new(|| "wss://relay.example.invalid".to_string()),
        remote_on: Arc::new(move || on.load(std::sync::atomic::Ordering::SeqCst)),
    };
    let hub = PushHub::new(identity.clone(), "Test Mac", seams);
    let handle = "h".repeat(43);
    assert_eq!(hub.register(&client, &handle, &[message::COMPLETED.into()]), PushRegistrationResult::Saved);

    // Baseline idle
    for h in hub.observe_progress(&[snap("pane-1", "idle", None, 0, "")]) {
        h.await.unwrap();
    }
    assert!(transport.sent.lock().unwrap().is_empty());

    // Starts running -> sealed push delivered with opaque collapseKey
    *clock.lock().unwrap() += 2_000;
    for h in hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_WORKING), 48, "Updating Android push")]) {
        h.await.unwrap();
    }
    assert_eq!(transport.sent.lock().unwrap().len(), 1);
    let (req, collapse) = transport.sent.lock().unwrap()[0].clone();
    assert!(collapse.as_deref().is_some_and(|k| k.starts_with("lp_") && k.len() == 19));
    let key = seal::key(&hash(&token), &client).unwrap();
    let opened = seal::open(&req.payload, &key, &handle).expect("phone opens live progress");
    let parsed: Value = serde_json::from_slice(&opened).unwrap();
    assert_eq!(parsed["kind"], "progress");
    assert_eq!(parsed["progress"]["phase"], "working");
    assert_eq!(parsed["progress"]["percent"], 48);

    // While phone is viewing pane-1, phase transition is suppressed
    hub.viewing(&client, Some("pane-1".into()));
    *clock.lock().unwrap() += 2_000;
    for h in hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_VERIFYING), 82, "Running cargo test")]) {
        h.await.unwrap();
    }
    assert_eq!(transport.sent.lock().unwrap().len(), 1);

    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}
