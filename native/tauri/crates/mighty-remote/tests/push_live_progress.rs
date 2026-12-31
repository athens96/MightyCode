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
use mighty_remote::push::progress::{
    self, LiveProgress, LiveProgressMessage, LiveProgressPlanner, LiveProgressSnapshot, PHASE_ANALYZING, PHASE_STARTING, PHASE_STOPPED,
    PHASE_VERIFYING, PHASE_WAITING, PHASE_WORKING, PROGRESS, PROGRESS_COOLDOWN_MS, PROGRESS_HEARTBEAT_MS, PROGRESS_MIN_INTERVAL_MS,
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
fn extract_progress_snapshots_reads_todos_activities_and_waiting_state() {
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("mightycode".into()), ..Workspace::default() }];
    let started = DateTimeOffset::from_utc_ticks(621_355_968_000_000_000 + 1_760_000_000_000 * 10_000);
    let with_todos = RunSession {
        id: Some("pane-1".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 1".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        run_timing: Some(AgentRunTiming { started_at: started, last_observed_at: started, finished_at: None, is_approximate: false }),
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
    // Design (analyze, done), Run tests (verify, current), Commit (finish, pending).
    assert_eq!(p1.steps.as_deref(), Some("aV4"));

    let p2 = snapshots[1].progress.as_ref().expect("waiting progress");
    assert_eq!(p2.phase, PHASE_WAITING);
    assert_eq!(p2.steps, None);
}

#[test]
fn live_progress_planner_throttles_enforces_monotonic_percent_and_emits_stopped_cleanup() {
    let mut planner = LiveProgressPlanner::new();
    // Baseline: idle session emits nothing
    assert!(planner.observe(&[snap("pane-1", "idle", None, 0, "")], "h", "Mac", 1_000, "2026-12-02T00:00:01Z").is_empty());

    // Run starts -> emits immediately
    let started =
        planner.observe(&[snap("pane-1", "running", Some(PHASE_STARTING), 12, "Starting task")], "h", "Mac", 2_000, "2026-12-02T00:00:02Z");
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].kind, PROGRESS);
    assert_eq!(started[0].progress.phase, PHASE_STARTING);
    assert_eq!(started[0].progress.percent, 12);

    // Same phase + small delta within cooldown -> suppressed
    assert!(planner.observe(&[snap("pane-1", "running", Some(PHASE_STARTING), 18, "Still starting")], "h", "Mac", 5_000, "t").is_empty());

    // A phase change inside the minimum interval waits for it.
    assert!(
        planner.observe(&[snap("pane-1", "running", Some(PHASE_WORKING), 55, "Editing runtime.ts")], "h", "Mac", 6_000, "t").is_empty()
    );

    // ...and goes out once the interval passed.
    let working = planner.observe(
        &[snap("pane-1", "running", Some(PHASE_WORKING), 55, "Editing runtime.ts")],
        "h",
        "Mac",
        2_000 + PROGRESS_MIN_INTERVAL_MS,
        "t",
    );
    assert_eq!(working.len(), 1);
    assert_eq!(working[0].progress.phase, PHASE_WORKING);
    assert_eq!(working[0].progress.percent, 55);

    // Even if a noisy phase reports a lower percent, monotonic progress holds at >= 55%
    let analyzing = planner.observe(
        &[snap("pane-1", "running", Some(PHASE_ANALYZING), 30, "Inspecting tests")],
        "h",
        "Mac",
        2_000 + 2 * PROGRESS_MIN_INTERVAL_MS,
        "t",
    );
    assert_eq!(analyzing.len(), 1);
    assert_eq!(analyzing[0].progress.percent, 55);
    assert!(analyzing[0].seq > working[0].seq);

    // After cooldown elapsed, a percent jump emits again
    let after = 2_000 + 2 * PROGRESS_MIN_INTERVAL_MS + PROGRESS_COOLDOWN_MS;
    let jumped =
        planner.observe(&[snap("pane-1", "running", Some(PHASE_ANALYZING), 75, "Checking remaining cases")], "h", "Mac", after, "t");
    assert_eq!(jumped.len(), 1);
    assert_eq!(jumped[0].progress.percent, 75);

    // Stopped run emits cleanup push so Android clears ongoing bar
    let stopped = planner.observe(&[snap("pane-1", "stopped", None, 0, "")], "h", "Mac", after + 1_000, "t");
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].progress.phase, PHASE_STOPPED);
    assert!(stopped[0].seq > jumped[0].seq);
}

#[test]
fn phase_flips_every_second_send_at_most_one_update_per_interval() {
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    let phases = [PHASE_ANALYZING, PHASE_WORKING, PHASE_VERIFYING];
    let mut sent = 0usize;
    // Ten minutes of Read/Edit/Bash flipping the phase every second.
    for second in 1..=600i64 {
        let phase = phases[(second as usize) % phases.len()];
        sent += planner.observe(&[snap("pane-1", "running", Some(phase), 50, "")], "h", "Mac", second * 1_000, "t").len();
    }
    let ceiling = (600_000 / PROGRESS_MIN_INTERVAL_MS) as usize + 1;
    assert!(sent <= ceiling, "{sent} updates in 10 minutes, more than one per {PROGRESS_MIN_INTERVAL_MS} ms");
    assert!(sent > 10, "the card still moves: {sent}");
}

#[test]
fn a_full_budget_holds_updates_back_and_sends_them_when_there_is_room() {
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    let two = [snap("pane-1", "running", Some(PHASE_WORKING), 40, ""), snap("pane-2", "running", Some(PHASE_WORKING), 40, "")];
    let first = planner.observe_within(&two, "h", "Mac", 1_000, "t", 1);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].session_id, "pane-1");
    assert!(planner.observe_within(&two, "h", "Mac", 2_000, "t", 0).is_empty());
    let later = planner.observe_within(&two, "h", "Mac", 3_000, "t", 5);
    assert_eq!(later.len(), 1, "the held-back run is announced, the other has nothing new");
    assert_eq!(later[0].session_id, "pane-2");

    // A run that ends before it was ever announced sends nothing; a `stopped` ignores the budget.
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    assert!(planner.observe_within(&two, "h", "Mac", 1_000, "t", 0).is_empty());
    let ended = [snap("pane-1", "completed", None, 0, ""), snap("pane-2", "completed", None, 0, "")];
    assert!(planner.observe_within(&ended, "h", "Mac", 2_000, "t", 0).is_empty());
    assert_eq!(planner.observe_within(&two, "h", "Mac", 3_000, "t", 1).len(), 1);
    let stop = planner.observe_within(&ended, "h", "Mac", 4_000, "t", 0);
    assert_eq!(stop.len(), 1);
    assert_eq!(stop[0].progress.phase, PHASE_STOPPED);
}

/// MC-580: the phone takes the question's card down once it is answered, so the run's card comes back at once.
#[test]
fn a_run_that_goes_on_after_an_answer_is_told_at_once() {
    let asking = LiveProgressSnapshot { asking: true, ..snap("pane-1", "running", Some(PHASE_WAITING), 40, "") };
    let working = [snap("pane-1", "running", Some(PHASE_WORKING), 40, "")];
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    assert_eq!(planner.observe(&working, "h", "Mac", 1_000, "t").len(), 1);
    // The question comes within the interval, so its own waiting update is held back (the question's push says it), and is
    // answered within it too: the phase is what the phone was last told, and still the update goes.
    assert!(planner.observe(std::slice::from_ref(&asking), "h", "Mac", 2_000, "t").is_empty());
    let resumed = planner.observe(&working, "h", "Mac", 3_000, "t");
    assert_eq!(resumed.len(), 1);
    assert_eq!(resumed[0].progress.phase, PHASE_WORKING);
    assert!(planner.observe(&working, "h", "Mac", 4_000, "t").is_empty(), "told once");

    // With no room in the budget it waits, and goes first when there is some.
    assert!(planner.observe(std::slice::from_ref(&asking), "h", "Mac", 5_000, "t").is_empty());
    assert!(planner.observe_within(&working, "h", "Mac", 6_000, "t", 0).is_empty());
    assert_eq!(planner.observe_within(&working, "h", "Mac", 7_000, "t", 1).len(), 1);

    // A wait nobody was asked about (a request its style answers) keeps to the interval.
    let quiet = [snap("pane-1", "running", Some(PHASE_WAITING), 40, "")];
    assert!(planner.observe(&quiet, "h", "Mac", 8_000, "t").is_empty());
    assert!(planner.observe(&working, "h", "Mac", 9_000, "t").is_empty());
}

#[test]
fn completed_and_failed_runs_close_the_card_and_a_quiet_run_beats_every_few_minutes() {
    for status in ["completed", "error"] {
        let mut planner = LiveProgressPlanner::new();
        assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
        assert_eq!(planner.observe(&[snap("pane-1", "running", Some(PHASE_WORKING), 40, "")], "h", "Mac", 1_000, "t").len(), 1);
        let closed = planner.observe(&[snap("pane-1", status, None, 0, "")], "h", "Mac", 2_000, "t");
        assert_eq!(closed.len(), 1, "{status}");
        assert_eq!(closed[0].progress.phase, PHASE_STOPPED);
        assert!(!planner.has_active());
    }

    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    let same = [snap("pane-1", "running", Some(PHASE_WORKING), 40, "")];
    assert_eq!(planner.observe(&same, "h", "Mac", 1_000, "t").len(), 1);
    assert!(planner.observe(&same, "h", "Mac", 1_000 + PROGRESS_HEARTBEAT_MS - 1, "t").is_empty());
    let beat = planner.observe(&same, "h", "Mac", 1_000 + PROGRESS_HEARTBEAT_MS, "t");
    assert_eq!(beat.len(), 1);
    let wire: Value = serde_json::from_slice(&beat[0].encode()).unwrap();
    assert_eq!(wire["progress"]["timeoutMs"], progress::PROGRESS_CARD_TIMEOUT_MS);
}

// Two missed heartbeats still leave the card up.
const _: () = assert!(PROGRESS_HEARTBEAT_MS * 2 < progress::PROGRESS_CARD_TIMEOUT_MS);

#[test]
fn ids_differ_across_host_restarts_and_seq_counts_up_across_runs() {
    let run = |epoch: i64| {
        let mut planner = LiveProgressPlanner::with_epoch(epoch);
        assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
        planner.observe(&[snap("pane-1", "running", Some(PHASE_WORKING), 40, "")], "h", "Mac", 1_000, "t").remove(0)
    };
    let before = run(1_760_000_000_000);
    let after = run(1_760_000_900_000);
    assert_ne!(before.id, after.id, "a restarted host must not repeat an id the phone already saw");

    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    let a = planner.observe(&[snap("pane-1", "running", Some(PHASE_WORKING), 40, "")], "h", "Mac", 5_000, "t").remove(0);
    let b = planner.observe(&[snap("pane-1", "stopped", None, 0, "")], "h", "Mac", 5_000, "t").remove(0);
    let c = planner.observe(&[snap("pane-1", "running", Some(PHASE_WORKING), 40, "")], "h", "Mac", 4_000, "t").remove(0);
    assert!(a.seq < b.seq && b.seq < c.seq, "seq counts up even when the clock stands still or steps back");
}

#[test]
fn terminal_panes_get_no_card_and_tool_text_never_leaves_the_host() {
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("mightycode".into()), ..Workspace::default() }];
    let pane = |id: &str, kind: &str| RunSession {
        id: Some(id.into()),
        workspace_id: Some("ws-1".into()),
        title: Some(id.into()),
        kind: Some(kind.into()),
        status: Some("running".into()),
        current_activity: Some(AgentActivity {
            id: "a".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            state: "running".into(),
            summary: "cat /Users/someone/secret-project/notes.md".into(),
            tool_name: Some("Bash".into()),
            output: None,
            duration_ms: None,
        }),
        ..RunSession::default()
    };
    let (claude, shell, io) = (pane("pane-1", "claude"), pane("pane-2", "shell"), pane("pane-3", "agent-terminal"));
    let snapshots = progress::extract_progress_snapshots(&[&claude, &shell, &io], &workspaces, &|_| false);
    assert_eq!(snapshots.len(), 1);
    let only = &snapshots[0];
    assert_eq!(only.session_id, "pane-1");
    assert!(only.summary.is_empty(), "tool activity leaked: {}", only.summary);
    assert!(only.progress.as_ref().unwrap().label.is_none());
}

#[test]
fn live_progress_message_encodes_safely_redacts_debug_and_carries_seq_and_collapse_key() {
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
            steps: None,
            labels: None,
        },
        seq: 1_760_000_000_123,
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
    assert_eq!(parsed["progress"]["seq"], 1_760_000_000_123i64);
    assert_eq!(parsed["progress"]["timeoutMs"], progress::PROGRESS_CARD_TIMEOUT_MS);

    let key = "lp_0123456789abcdef".to_string();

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
    assert_eq!(hub.register(&client, &handle, &["progress".into()]), PushRegistrationResult::Saved);

    // Baseline idle
    for h in hub.observe_progress(&[snap("pane-1", "idle", None, 0, "")]) {
        h.await.unwrap();
    }
    assert!(transport.sent.lock().unwrap().is_empty());

    // Starts running -> sealed push delivered with opaque collapseKey
    *clock.lock().unwrap() += 6_000;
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
    *clock.lock().unwrap() += 6_000;
    for h in hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_VERIFYING), 82, "Running cargo test")]) {
        h.await.unwrap();
    }
    assert_eq!(transport.sent.lock().unwrap().len(), 1);

    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}

fn hub_with_clock(identity: Arc<Identity>, transport: Arc<CollapseRecordingTransport>) -> (Arc<PushHub>, Arc<Mutex<i64>>) {
    let clock = Arc::new(Mutex::new(1_760_000_000_000i64));
    let clock_ref = clock.clone();
    let seams = PushSeams {
        transport,
        retry_delays: vec![],
        wait: Arc::new(|_| Box::pin(async {})),
        clock: Arc::new(move || *clock_ref.lock().unwrap()),
        relay: Arc::new(|| "wss://relay.example.invalid".to_string()),
        remote_on: Arc::new(|| true),
    };
    (PushHub::new(identity, "Test Mac", seams), clock)
}

#[tokio::test]
async fn a_phone_that_did_not_ask_for_progress_gets_none() {
    let directory = temp("no-progress-kind");
    let (identity, client, _token) = paired(&directory);
    let transport = Arc::new(CollapseRecordingTransport::default());
    let (hub, clock) = hub_with_clock(identity, transport.clone());
    // An iPhone or an older app registers the alert kinds only.
    assert_eq!(hub.register(&client, &"h".repeat(43), &["completed".into(), "failed".into()]), PushRegistrationResult::Saved);
    for step in 0..5 {
        *clock.lock().unwrap() += 6_000;
        let phase = if step % 2 == 0 { PHASE_WORKING } else { PHASE_VERIFYING };
        for h in hub.observe_progress(&[snap("pane-1", "running", Some(phase), 50, "")]) {
            h.await.unwrap();
        }
    }
    assert!(transport.sent.lock().unwrap().is_empty());
    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}

#[tokio::test]
async fn ten_minutes_of_busy_runs_stay_within_the_progress_budget() {
    let directory = temp("budget");
    let (identity, client, _token) = paired(&directory);
    let transport = Arc::new(CollapseRecordingTransport::default());
    let (hub, clock) = hub_with_clock(identity, transport.clone());
    assert_eq!(hub.register(&client, &"h".repeat(43), &["progress".into(), "completed".into()]), PushRegistrationResult::Saved);
    let phases = [PHASE_ANALYZING, PHASE_WORKING, PHASE_VERIFYING];
    // Four panes flipping phase every second for ten minutes.
    for second in 0..600usize {
        *clock.lock().unwrap() += 1_000;
        let snaps: Vec<LiveProgressSnapshot> =
            (0..4).map(|pane| snap(&format!("pane-{pane}"), "running", Some(phases[(second + pane) % 3]), 50, "")).collect();
        for h in hub.observe_progress(&snaps) {
            h.await.unwrap();
        }
    }
    let sent = transport.sent.lock().unwrap().len();
    assert!(sent <= mighty_remote::push::hub::PROGRESS_SEND_BUDGET, "{sent} progress sends in ten minutes");
    assert!(sent >= 20, "the cards still move: {sent}");
    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}
