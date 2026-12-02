//! Security regression tests for live-progress push notifications:
//! 1. Per-device, per-handle keyed FCM collapse keys (prevents cross-device correlation and offline session_id guessing).
//! 2. Secret redaction on live tool activity summaries and todo labels before notifications leave the host.

mod support;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use mighty_core::model::{AgentActivity, RunSession, TodoItem, TodoProgress, Workspace};
use mighty_platform::BoxFuture;
use mighty_remote::identity::{AuthRequest, Identity, PushRegistrationResult};
use mighty_remote::push::hub::{PushHub, PushSeams};
use mighty_remote::push::message;
use mighty_remote::push::progress::{
    self, LiveProgress, LiveProgressPlanner, LiveProgressSnapshot, PHASE_FINISHING, PHASE_VERIFYING, PHASE_WORKING,
    PROGRESS_COOLDOWN_MS,
};
use mighty_remote::push::transport::{PushOutcome, PushSendRequest, PushStatus, PushTransport};
use serde_json::json;
use support::fake_relay::FileStore;

fn temp(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("mighty-push-progress-sec-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn pair_phone(identity: &Identity, client_id: &str, name: &str) -> String {
    let key = identity.pairing_code(mighty_remote::identity::PairingKind::Phone);
    let request = AuthRequest::from_json(&json!({"type":"auth","pairingKey":*key,"clientId":client_id,"clientName":name}));
    let mighty_remote::identity::AuthDecision::Pending(pending) =
        identity.authorize(&request, mighty_remote::identity::AuthPolicy::default()).unwrap()
    else {
        panic!("expected pending registration");
    };
    identity.register(&pending).unwrap().device_token().expect("no token").to_string()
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

fn snap(session_id: &str, status: &str, phase: Option<&str>, percent: u8, summary: &str, label: Option<&str>) -> LiveProgressSnapshot {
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
            label: label.map(str::to_string),
            started_at_ms: Some(1_760_000_000_000),
            indeterminate: false,
        }),
    }
}

#[tokio::test]
async fn push_hub_collapse_keys_are_keyed_per_device_and_rotate_with_handle() {
    let directory = temp("collapse-keyed");
    let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(directory.clone())), true).unwrap());
    let client_a = "AAECAwQFBgcICQoLDA0ODw";
    let client_b = "EBESExQVFhcYGRobHB0eHw";
    let _token_a = pair_phone(&identity, client_a, "Phone A");
    let _token_b = pair_phone(&identity, client_b, "Phone B");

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
    let handle_a_1 = "a".repeat(43);
    let handle_b_1 = "b".repeat(43);
    assert_eq!(hub.register(client_a, &handle_a_1, &[message::COMPLETED.into()]), PushRegistrationResult::Saved);
    assert_eq!(hub.register(client_b, &handle_b_1, &[message::COMPLETED.into()]), PushRegistrationResult::Saved);

    // Baseline idle
    for h in hub.observe_progress(&[snap("pane-1", "idle", None, 0, "", None)]) {
        h.await.unwrap();
    }

    // Tick 1: both phones receive updates for the same session, with distinct unlinkable collapse keys.
    *clock.lock().unwrap() += 2_000;
    for h in hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_WORKING), 45, "Editing files", None)]) {
        h.await.unwrap();
    }
    let tick1: HashMap<String, String> = transport
        .sent
        .lock()
        .unwrap()
        .drain(..)
        .map(|(req, key)| (req.handle, key.expect("collapse key present")))
        .collect();
    assert_eq!(tick1.len(), 2);
    let key_a_1 = tick1.get(&handle_a_1).expect("phone A sent");
    let key_b_1 = tick1.get(&handle_b_1).expect("phone B sent");
    assert!(key_a_1.starts_with("lp_") && key_a_1.len() == 19);
    assert!(key_b_1.starts_with("lp_") && key_b_1.len() == 19);
    assert_ne!(key_a_1, key_b_1, "untrusted relay must not correlate two paired phones via shared collapseKey");

    let unkeyed = progress::collapse_key(&identity.host_id(), "pane-1");
    assert_ne!(key_a_1, &unkeyed, "collapseKey must be keyed by per-device secret, not unkeyed host_id/session_id");
    assert_ne!(key_b_1, &unkeyed, "collapseKey must be keyed by per-device secret, not unkeyed host_id/session_id");

    // Tick 2: same handle & session keeps the exact same collapse key so FCM collapses intermediate updates.
    *clock.lock().unwrap() += 2_000;
    for h in hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_VERIFYING), 80, "Running tests", None)]) {
        h.await.unwrap();
    }
    let tick2: HashMap<String, String> = transport
        .sent
        .lock()
        .unwrap()
        .drain(..)
        .map(|(req, key)| (req.handle, key.expect("collapse key present")))
        .collect();
    assert_eq!(tick2.get(&handle_a_1), Some(key_a_1));
    assert_eq!(tick2.get(&handle_b_1), Some(key_b_1));

    // Tick 3: rotating Phone A's handle yields a fresh unlinkable collapse key for Phone A.
    let handle_a_2 = "c".repeat(43);
    assert_eq!(hub.register(client_a, &handle_a_2, &[message::COMPLETED.into()]), PushRegistrationResult::Saved);
    *clock.lock().unwrap() += 2_000;
    for h in hub.observe_progress(&[snap("pane-1", "running", Some(PHASE_FINISHING), 92, "Finalizing", None)]) {
        h.await.unwrap();
    }
    let tick3: HashMap<String, String> = transport
        .sent
        .lock()
        .unwrap()
        .drain(..)
        .map(|(req, key)| (req.handle, key.expect("collapse key present")))
        .collect();
    let key_a_2 = tick3.get(&handle_a_2).expect("phone A rotated handle sent");
    assert!(key_a_2.starts_with("lp_") && key_a_2.len() == 19);
    assert_ne!(key_a_2, key_a_1, "collapseKey must rotate when handle changes to prevent cross-handle tracking");
    assert_eq!(tick3.get(&handle_b_1), Some(key_b_1));

    hub.dispose();
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn extract_and_planner_redact_secrets_from_activity_and_todo_previews() {
    let bearer_jwt = "eyJhbGciOiJIUzI1NiJ9.supersecretjwtpayload.sigvalue1234";
    let anthropic_key = "sk-ant-api03-1234567890abcdef1234567890abcdef";
    let github_token = "ghp_1234567890abcdefghijklmnopqrstuvwxyz";
    let db_pass = "supersecretpassword123";

    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("mightycode".into()), ..Workspace::default() }];
    let session = RunSession {
        id: Some("pane-sec".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Deploy helper".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        current_activity: Some(AgentActivity {
            id: "a1".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            state: "running".into(),
            summary: format!("curl -H \"Authorization: Bearer {bearer_jwt}\" https://api.example.com/test"),
            tool_name: Some("Bash".into()),
            output: None,
            duration_ms: None,
        }),
        todo_progress: Some(TodoProgress {
            run_id: Some("run-1".into()),
            items: Some(vec![TodoItem {
                content: Some("Run API test".into()),
                status: Some("in_progress".into()),
                active_form: Some(format!("Running OPENAI_API_KEY={anthropic_key} npm test")),
                id: None,
            }]),
        }),
        ..RunSession::default()
    };

    let extracted = progress::extract_progress_snapshots(&[&session], &workspaces, &|_| false);
    assert_eq!(extracted.len(), 1);
    let snap0 = &extracted[0];
    assert!(
        !snap0.summary.contains(bearer_jwt),
        "raw Bearer token leaked into live progress summary: {}",
        snap0.summary
    );
    assert!(snap0.summary.contains("[REDACTED_SECRET]"), "expected redaction marker in summary: {}", snap0.summary);
    let label0 = snap0.progress.as_ref().and_then(|p| p.label.as_deref()).unwrap_or("");
    assert!(
        !label0.contains(anthropic_key),
        "raw API key leaked into live progress todo label: {label0}"
    );
    assert!(label0.contains("[REDACTED_SECRET]"), "expected redaction marker in todo label: {label0}");
    assert_eq!(snap0.progress.as_ref().unwrap().phase, PHASE_VERIFYING);

    // Defense-in-depth: LiveProgressPlanner::observe also redacts direct snapshots on start and update.
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[snap("pane-sec", "idle", None, 0, "", None)], "h", "Mac", 1_000, "2026-12-02T00:00:01Z").is_empty());

    let started = planner.observe(
        &[snap(
            "pane-sec",
            "running",
            Some(PHASE_WORKING),
            40,
            &format!("export GH_TOKEN={github_token} && git status"),
            Some(&format!("DB_PASSWORD={db_pass} psql")),
        )],
        "h",
        "Mac",
        2_000,
        "2026-12-02T00:00:02Z",
    );
    assert_eq!(started.len(), 1);
    assert!(!started[0].summary.contains(github_token), "raw GitHub token leaked on start: {}", started[0].summary);
    assert!(started[0].summary.contains("[REDACTED_SECRET]"));
    let start_label = started[0].progress.label.as_deref().unwrap_or("");
    assert!(!start_label.contains(db_pass), "raw DB password leaked on start label: {start_label}");
    assert!(start_label.contains("[REDACTED_SECRET]"));

    let updated = planner.observe(
        &[snap(
            "pane-sec",
            "running",
            Some(PHASE_VERIFYING),
            78,
            &format!("curl -H \"Authorization: Bearer {bearer_jwt}\" https://api.example.com"),
            Some(&format!("Checking OPENAI_API_KEY={anthropic_key}")),
        )],
        "h",
        "Mac",
        2_000 + PROGRESS_COOLDOWN_MS,
        "2026-12-02T00:00:14Z",
    );
    assert_eq!(updated.len(), 1);
    assert!(!updated[0].summary.contains(bearer_jwt), "raw Bearer token leaked on update: {}", updated[0].summary);
    assert!(updated[0].summary.contains("[REDACTED_SECRET]"));
    let upd_label = updated[0].progress.label.as_deref().unwrap_or("");
    assert!(!upd_label.contains(anthropic_key), "raw API key leaked on update label: {upd_label}");
    assert!(upd_label.contains("[REDACTED_SECRET]"));
}
