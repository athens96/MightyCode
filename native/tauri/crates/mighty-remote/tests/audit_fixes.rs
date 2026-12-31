mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mighty_core::model::PhaseModelsSnapshot;
use mighty_platform::BoxFuture;
use mighty_remote::identity::{AuthDecision, AuthPolicy, AuthRequest, Identity, PairingKind, PushRegistrationResult, hash};
use mighty_remote::push::hub::{PushHub, PushSeams};
use mighty_remote::push::message::{BUTTONS_NONE, PERMISSION, QUESTION, RESOLVED};
use mighty_remote::push::seal;
use mighty_remote::push::transport::{PushOutcome, PushSendRequest, PushStatus, PushTransport};
use mighty_remote::remote::validation;
use serde_json::json;
use support::fake_relay::FileStore;

fn empty_phase_models() -> PhaseModelsSnapshot {
    PhaseModelsSnapshot {
        claude_main: None,
        claude_opus_alias: None,
        claude_sonnet_alias: None,
        claude_haiku_alias: None,
        claude_subagent_default: None,
        codex_review_model: None,
        codex_subagent_default: None,
        codex_plan_mode_reasoning_effort: None,
        claude_main_effort: None,
        codex_main_effort: None,
        codex_subagent_effort: None,
    }
}

struct RecordingTransport {
    sent: Arc<Mutex<Vec<PushSendRequest>>>,
}
impl PushTransport for RecordingTransport {
    fn send(&self, request: PushSendRequest, _url: String, _host_token: String) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        self.sent.lock().unwrap().push(request);
        Box::pin(async { Ok(PushOutcome::new(PushStatus::Sent)) })
    }
}

#[tokio::test]
async fn send_custom_permission_includes_permission_object_and_clips_long_fields() {
    let dir = std::env::temp_dir().join(format!("mighty-push-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(dir.clone())), true).unwrap());
    let client_id = "AAECAwQFBgcICQoLDA0ODw".to_string();
    let key = identity.pairing_code(PairingKind::Phone);
    let req = AuthRequest::from_json(&json!({"type":"auth","pairingKey":*key,"clientId":client_id,"clientName":"Phone"}));
    let AuthDecision::Pending(pending) = identity.authorize(&req, AuthPolicy::default()).unwrap() else {
        panic!("expected pending registration");
    };
    let token = identity.register(&pending).unwrap().device_token().expect("no token").to_string();
    let handle = "handle-audit-1234567890";
    let reg = identity.set_push(&client_id, handle, &[PERMISSION.to_string()]);
    assert_eq!(reg, PushRegistrationResult::Saved);

    let sent = Arc::new(Mutex::new(Vec::new()));
    let seams = PushSeams {
        transport: Arc::new(RecordingTransport { sent: sent.clone() }),
        retry_delays: vec![],
        wait: Arc::new(|_: Duration| Box::pin(async {})),
        clock: Arc::new(|| 1_700_000_000_000),
        relay: Arc::new(|| "wss://relay.example.invalid".into()),
        remote_on: Arc::new(|| true),
    };
    let long_host = "H".repeat(120);
    let hub = PushHub::new(identity, &long_host, seams);

    let long_title = "제목".repeat(60); // 120 Unicode scalars (> 80)
    let long_summary = "요약".repeat(150); // 300 Unicode scalars (> 200)
    hub.send_custom(PERMISSION, &long_title, &long_summary, "bot-approval").unwrap().await.unwrap();

    let captured = sent.lock().unwrap();
    assert_eq!(captured.len(), 1);
    let seal_key = seal::key(&hash(&token), &client_id).unwrap();
    let plaintext = seal::open(&captured[0].payload, &seal_key, handle).unwrap();
    let msg: serde_json::Value = serde_json::from_slice(&plaintext).unwrap();

    assert_eq!(msg["kind"], PERMISSION);
    assert_eq!(msg["permission"]["buttons"], BUTTONS_NONE);
    assert_eq!(msg["permission"]["requestId"], "");
    assert_eq!(msg["permission"]["runId"], "");
    assert!(msg["hostName"].as_str().unwrap().chars().count() <= 80);
    assert!(msg["title"].as_str().unwrap().chars().count() <= 80);
    assert!(msg["summary"].as_str().unwrap().chars().count() <= 200);

    let _ = std::fs::remove_dir_all(&dir);
}

/// MC-580: an alert that waits for an answer keeps one id, so its answer takes that alert (and no other) down.
#[tokio::test]
async fn an_alert_that_waits_is_taken_down_by_its_key() {
    let dir = std::env::temp_dir().join(format!("mighty-push-wait-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(dir.clone())), true).unwrap());
    let client_id = "AAECAwQFBgcICQoLDA0ODw".to_string();
    let key = identity.pairing_code(PairingKind::Phone);
    let req = AuthRequest::from_json(&json!({"type":"auth","pairingKey":*key,"clientId":client_id,"clientName":"Phone"}));
    let AuthDecision::Pending(pending) = identity.authorize(&req, AuthPolicy::default()).unwrap() else {
        panic!("expected pending registration");
    };
    let token = identity.register(&pending).unwrap().device_token().expect("no token").to_string();
    let handle = "handle-wait-1234567890";
    let sent = Arc::new(Mutex::new(Vec::new()));
    let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let remote_on = on.clone();
    let seams = PushSeams {
        transport: Arc::new(RecordingTransport { sent: sent.clone() }),
        retry_delays: vec![],
        wait: Arc::new(|_: Duration| Box::pin(async {})),
        clock: Arc::new(|| 1_700_000_000_000),
        relay: Arc::new(|| "wss://relay.example.invalid".into()),
        remote_on: Arc::new(move || remote_on.load(std::sync::atomic::Ordering::SeqCst)),
    };
    let hub = PushHub::new(identity.clone(), "Mac", seams);
    let taken = || -> Vec<serde_json::Value> {
        let seal_key = seal::key(&hash(&token), &client_id).unwrap();
        let open = |request: &PushSendRequest| serde_json::from_slice(&seal::open(&request.payload, &seal_key, handle).unwrap()).unwrap();
        sent.lock().unwrap().drain(..).map(|request| open(&request)).collect()
    };

    let kinds = [QUESTION.to_string(), RESOLVED.to_string()];
    assert_eq!(identity.set_push(&client_id, handle, &kinds), PushRegistrationResult::Saved);
    hub.ask_custom(QUESTION, "loop:l-1:proposal:1", "\u{b8e8}\u{d504}", "Pick one", "pane-1").unwrap().await.unwrap();
    hub.resolve_custom("loop:l-1:proposal:1", "pane-1").unwrap().await.unwrap();
    let messages = taken();
    let ids: Vec<_> = messages.iter().map(|m| (m["kind"].as_str().unwrap(), m["id"].as_str().unwrap())).collect();
    assert_eq!(ids, [("question", "host:wait:loop:l-1:proposal:1"), ("resolved", "resolved:host:wait:loop:l-1:proposal:1")]);
    assert_eq!((messages[0]["summary"].as_str(), messages[1]["summary"].as_str()), (Some("Pick one"), Some("")));
    assert!(messages.iter().all(|m| m["sessionId"] == "pane-1"));

    // A long key still fits the phone's limit, and the alert and its answer agree on it.
    let long = "k".repeat(400);
    hub.ask_custom(QUESTION, &long, "t", "s", "pane-1").unwrap().await.unwrap();
    hub.resolve_custom(&long, "pane-1").unwrap().await.unwrap();
    let messages = taken();
    let (ask, answer) = (messages[0]["id"].as_str().unwrap(), messages[1]["id"].as_str().unwrap());
    assert!(answer.len() <= 300 && answer == format!("resolved:{ask}"));

    // An older phone app asked for no `resolved`; with remote access off nothing goes out.
    assert_eq!(identity.set_push(&client_id, handle, &[QUESTION.to_string()]), PushRegistrationResult::Saved);
    hub.resolve_custom("loop:l-1:proposal:1", "pane-1").unwrap().await.unwrap();
    assert!(taken().is_empty());
    on.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(hub.resolve_custom("loop:l-1:proposal:1", "pane-1").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_phase_models_validation_accepts_codex_ultra_only() {
    let codex_ok = PhaseModelsSnapshot {
        codex_main_effort: Some("ultra".into()),
        codex_subagent_effort: Some("ultra".into()),
        codex_plan_mode_reasoning_effort: Some("ultra".into()),
        ..empty_phase_models()
    };
    assert!(validation::phase_models(&codex_ok));

    let claude_bad = PhaseModelsSnapshot { claude_main_effort: Some("ultra".into()), ..empty_phase_models() };
    assert!(!validation::phase_models(&claude_bad));
}
