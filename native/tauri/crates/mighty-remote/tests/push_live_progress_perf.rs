//! Performance regression tests for Rust live-progress push telemetry:
//! 1. `LiveProgressPlanner` bounds `run_counters` memory to `COUNT_MEMORY` across heavy session churn.
//! 2. `PushHub::observe_progress` avoids spawning async tasks when zero push devices are registered.
//! 3. `extract_progress_snapshots` + `LiveProgressPlanner::observe` handle large 1,000-item todo lists
//!    and sustained high-frequency cooldown ticks without redundant emissions or state corruption.

mod support;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use mighty_core::model::{AgentActivity, RunSession, TodoItem, TodoProgress, Workspace};
use mighty_platform::BoxFuture;
use mighty_remote::identity::{AuthRequest, Identity, PushRegistrationResult};
use mighty_remote::push::hub::{PushHub, PushSeams};
use mighty_remote::push::planner::COUNT_MEMORY;
use mighty_remote::push::progress::{
    self, LiveProgress, LiveProgressPlanner, LiveProgressSnapshot, PHASE_VERIFYING, PHASE_WORKING, PROGRESS_COOLDOWN_MS,
};
use mighty_remote::push::transport::{PushOutcome, PushSendRequest, PushStatus, PushTransport};
use serde_json::json;
use support::fake_relay::FileStore;

fn temp(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("mighty-push-progress-perf-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn pair_phone(identity: &Identity, client_id: &str) -> String {
    let key = identity.pairing_code(mighty_remote::identity::PairingKind::Phone);
    let request = AuthRequest::from_json(&json!({"type":"auth","pairingKey":*key,"clientId":client_id,"clientName":"Phone"}));
    let mighty_remote::identity::AuthDecision::Pending(pending) =
        identity.authorize(&request, mighty_remote::identity::AuthPolicy::default()).unwrap()
    else {
        panic!("expected pending registration");
    };
    identity.register(&pending).unwrap().device_token().expect("no token").to_string()
}

#[derive(Default)]
struct RecordingTransport {
    sent: Mutex<Vec<PushSendRequest>>,
}

impl PushTransport for RecordingTransport {
    fn send(&self, request: PushSendRequest, _url: String, _host_token: String) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.sent.lock().unwrap().push(request);
        Box::pin(async { Ok(PushOutcome::new(PushStatus::Sent)) })
    }

    fn send_with_collapse(
        &self,
        request: PushSendRequest,
        _collapse_key: Option<String>,
        _url: String,
        _host_token: String,
    ) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.sent.lock().unwrap().push(request);
        Box::pin(async { Ok(PushOutcome::new(PushStatus::Sent)) })
    }
}

fn snap(session_id: &str, status: &str, phase: Option<&str>, percent: u8, summary: &str) -> LiveProgressSnapshot {
    LiveProgressSnapshot {
        session_id: session_id.into(),
        workspace: "demo".into(),
        title: "Claude".into(),
        status: status.into(),
        summary: summary.into(),
        asking: false,
        progress: phase.map(|p| LiveProgress {
            percent,
            phase: p.into(),
            step: None,
            total: None,
            label: None,
            started_at_ms: Some(1_760_000_000_000),
            indeterminate: false,
            steps: None,
            labels: None,
        }),
    }
}

#[test]
fn live_progress_planner_bounds_run_counters_memory_across_session_churn() {
    let mut planner = LiveProgressPlanner::with_epoch(0);
    let mut now = 1_000i64;
    // Baseline
    assert!(planner.observe(&[], "h", "Mac", now, "2026-12-02T00:00:01Z").is_empty());

    // Start and complete `old-pane` (run_seq = 1) and `recent-pane` (run_seq = 1).
    now += 1_000;
    let init = planner.observe(
        &[snap("old-pane", "running", Some(PHASE_WORKING), 40, "Work"), snap("recent-pane", "running", Some(PHASE_WORKING), 40, "Work")],
        "h",
        "Mac",
        now,
        "2026-12-02T00:00:02Z",
    );
    assert_eq!(init.len(), 2);
    assert!(init.iter().any(|m| m.id == "progress:old-pane:0.1:1"));
    assert!(init.iter().any(|m| m.id == "progress:recent-pane:0.1:1"));

    now += 1_000;
    planner.observe(
        &[snap("old-pane", "completed", None, 100, ""), snap("recent-pane", "completed", None, 100, "")],
        "h",
        "Mac",
        now,
        "2026-12-02T00:00:03Z",
    );

    // Churn COUNT_MEMORY + 80 transient sessions while keeping `recent-pane` present (idle) so `old-pane` is evicted.
    for i in 0..(COUNT_MEMORY + 80) {
        now += 1_000;
        let transient_id = format!("transient-{i}");
        planner.observe(
            &[snap("recent-pane", "idle", None, 0, ""), snap(&transient_id, "running", Some(PHASE_WORKING), 50, "Churn")],
            "h",
            "Mac",
            now,
            "2026-12-02T00:01:00Z",
        );
        now += 1_000;
        planner.observe(
            &[snap("recent-pane", "idle", None, 0, ""), snap(&transient_id, "completed", None, 100, "")],
            "h",
            "Mac",
            now,
            "2026-12-02T00:01:01Z",
        );
    }

    // Re-running both: `recent-pane` kept its counter (run_seq = 2), while evicted `old-pane` reset to run_seq = 1.
    now += 1_000;
    let restarted = planner.observe(
        &[snap("recent-pane", "running", Some(PHASE_WORKING), 40, "Again"), snap("old-pane", "running", Some(PHASE_WORKING), 40, "Again")],
        "h",
        "Mac",
        now,
        "2026-12-02T00:05:00Z",
    );
    assert!(restarted.iter().any(|m| m.id == "progress:recent-pane:0.2:1"));
    assert!(restarted.iter().any(|m| m.id == "progress:old-pane:0.1:1"));
}

#[tokio::test]
async fn push_hub_observe_progress_skips_spawning_tasks_when_no_push_devices_registered() {
    let directory = temp("no-devices");
    let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(directory.clone())), true).unwrap());
    let client = "AAECAwQFBgcICQoLDA0ODw";
    let _token = pair_phone(&identity, client);

    let transport = Arc::new(RecordingTransport::default());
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

    // Baseline idle
    assert!(hub.observe_progress(&[snap("pane-1", "idle", None, 0, "")]).is_empty());

    // Transition while ZERO push handles are registered -> must NOT spawn any async delivery task.
    *clock.lock().unwrap() += 6_000;
    let handles = hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_WORKING), 50, "Working")]);
    assert!(handles.is_empty(), "must not spawn delivery tasks when no push devices are registered");
    assert!(transport.sent.lock().unwrap().is_empty());

    // Once a device registers its push handle, the next transition spawns and delivers normally.
    let push_handle = "h".repeat(43);
    assert_eq!(hub.register(client, &push_handle, &["progress".into()]), PushRegistrationResult::Saved);
    // The planner started over when nobody listened: this look is its baseline, the next one announces the live run.
    *clock.lock().unwrap() += 6_000;
    assert!(hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_VERIFYING), 82, "Testing")]).is_empty());
    assert!(
        hub.progress_due() || {
            *clock.lock().unwrap() += 6_000;
            hub.progress_due()
        }
    );
    let handles = hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_VERIFYING), 82, "Testing")]);
    assert_eq!(handles.len(), 1);
    for h in handles {
        h.await.unwrap();
    }
    assert_eq!(transport.sent.lock().unwrap().len(), 1);

    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn large_todo_lists_and_high_frequency_cooldown_ticks_stay_accurate() {
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("mightycode".into()), ..Workspace::default() }];
    let mut items = Vec::with_capacity(1000);
    for i in 0..998 {
        items.push(TodoItem {
            content: Some(format!("Completed step {i} with OPENAI_API_KEY=sk-ant-api03-ignored{i:020}")),
            status: Some("completed".into()),
            active_form: None,
            id: None,
        });
    }
    items.push(TodoItem {
        content: Some("Active step".into()),
        status: Some("in_progress".into()),
        active_form: Some("Checking Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig12345".into()),
        id: None,
    });
    items.push(TodoItem { content: Some("Final step".into()), status: Some("pending".into()), active_form: None, id: None });

    let session = RunSession {
        id: Some("pane-1k".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Big Checklist".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        current_activity: Some(AgentActivity {
            id: "a1".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            state: "running".into(),
            summary: "cargo test".into(),
            tool_name: Some("Bash".into()),
            output: None,
            duration_ms: None,
        }),
        todo_progress: Some(TodoProgress { run_id: Some("run-1k".into()), items: Some(items) }),
        ..RunSession::default()
    };

    let extracted = progress::extract_progress_snapshots(&[&session], &workspaces, &|_| false);
    assert_eq!(extracted.len(), 1);
    let p = extracted[0].progress.as_ref().expect("progress");
    assert_eq!(p.step, Some(999));
    assert_eq!(p.total, Some(1000));
    let label = p.label.as_deref().expect("active label");
    assert!(!label.contains("eyJhbGciOiJIUzI1NiJ9"), "active todo secret must still be redacted: {label}");
    assert!(label.contains("[REDACTED_SECRET]"));

    // 50 rapid cooldown ticks within 12s emit zero updates, then the cooled-down tick emits cleanly with redaction.
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[snap("pane-1k", "idle", None, 0, "")], "h", "Mac", 1_000, "2026-12-02T00:00:01Z").is_empty());
    let first =
        planner.observe(&[snap("pane-1k", "running", Some(PHASE_WORKING), 40, "Initial work")], "h", "Mac", 2_000, "2026-12-02T00:00:02Z");
    assert_eq!(first.len(), 1);

    for tick in 1..=50 {
        let suppressed = planner.observe(
            &[snap(
                "pane-1k",
                "running",
                Some(PHASE_WORKING),
                45,
                &format!("Streaming chunk {tick} Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig{tick}"),
            )],
            "h",
            "Mac",
            2_000 + tick * 200,
            "2026-12-02T00:00:05Z",
        );
        assert!(suppressed.is_empty());
    }

    let after_cooldown = planner.observe(
        &[snap(
            "pane-1k",
            "running",
            Some(PHASE_WORKING),
            60,
            "Post-cooldown curl Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.finaltoken",
        )],
        "h",
        "Mac",
        2_000 + PROGRESS_COOLDOWN_MS,
        "2026-12-02T00:00:14Z",
    );
    assert_eq!(after_cooldown.len(), 1);
    assert!(!after_cooldown[0].summary.contains("finaltoken"));
    assert!(after_cooldown[0].summary.contains("[REDACTED_SECRET]"));
}
