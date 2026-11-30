mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mighty_core::model::PhaseModelsSnapshot;
use mighty_platform::BoxFuture;
use mighty_remote::identity::{AuthDecision, AuthPolicy, AuthRequest, Identity, PairingKind, PushRegistrationResult, hash};
use mighty_remote::push::hub::{PushHub, PushSeams};
use mighty_remote::push::message::{BUTTONS_NONE, PERMISSION};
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
