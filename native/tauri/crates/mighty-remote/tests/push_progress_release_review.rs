mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mighty_platform::BoxFuture;
use mighty_remote::identity::{AuthRequest, Identity, PushRegistrationResult};
use mighty_remote::push::hub::{PushHub, PushSeams};
use mighty_remote::push::progress::{LiveProgress, LiveProgressSnapshot, PHASE_ANALYZING, PHASE_VERIFYING, PHASE_WORKING};
use mighty_remote::push::transport::{PushOutcome, PushSendRequest, PushTransport};
use serde_json::json;
use support::fake_relay::FileStore;

fn temp(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("push-progress-review-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn paired(directory: &Path) -> (Arc<Identity>, String) {
    let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(directory.to_path_buf())), true).unwrap());
    let client = "AAECAwQFBgcICQoLDA0ODw".to_string();
    let key = identity.pairing_code(mighty_remote::identity::PairingKind::Phone);
    let request = AuthRequest::from_json(&json!({"type":"auth","pairingKey":*key,"clientId":client,"clientName":"Phone"}));
    let mighty_remote::identity::AuthDecision::Pending(pending) =
        identity.authorize(&request, mighty_remote::identity::AuthPolicy::default()).unwrap()
    else {
        panic!("expected pending registration");
    };
    identity.register(&pending).unwrap();
    (identity, client)
}

/// A relay whose FCM call fails: it answers 502 fcm-failed, after counting the send in its per-server window.
#[derive(Default)]
struct FlakyRelay {
    posts: Mutex<usize>,
}

impl PushTransport for FlakyRelay {
    fn send(&self, _r: PushSendRequest, _u: String, _t: String) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        *self.posts.lock().unwrap() += 1;
        Box::pin(async { Ok(PushOutcome::from_status(502, None)) })
    }
}

fn snap(id: &str, phase: &str) -> LiveProgressSnapshot {
    LiveProgressSnapshot {
        session_id: id.into(),
        workspace: "demo".into(),
        title: "Claude".into(),
        status: "running".into(),
        summary: String::new(),
        progress: Some(LiveProgress {
            percent: 50,
            phase: phase.into(),
            step: None,
            total: None,
            label: None,
            started_at_ms: None,
            indeterminate: false,
            steps: None,
            labels: None,
        }),
    }
}

#[tokio::test]
async fn a_failing_relay_gets_no_more_live_posts_than_the_budget_in_ten_minutes() {
    let directory = temp("retry");
    let (identity, client) = paired(&directory);
    let transport = Arc::new(FlakyRelay::default());
    let clock = Arc::new(Mutex::new(1_760_000_000_000i64));
    let c = clock.clone();
    let seams = PushSeams {
        transport: transport.clone(),
        retry_delays: mighty_remote::push::hub::RETRY_DELAYS.to_vec(),
        wait: Arc::new(|_| Box::pin(async {})),
        clock: Arc::new(move || *c.lock().unwrap()),
        relay: Arc::new(|| "wss://relay.example.invalid".to_string()),
        remote_on: Arc::new(|| true),
    };
    let hub = PushHub::new(identity, "Test Mac", seams);
    assert_eq!(hub.register(&client, &"h".repeat(43), &["progress".into()]), PushRegistrationResult::Saved);
    let phases = [PHASE_ANALYZING, PHASE_WORKING, PHASE_VERIFYING];
    for second in 0..600usize {
        *clock.lock().unwrap() += 1_000;
        let snaps: Vec<_> = (0..4).map(|p| snap(&format!("pane-{p}"), phases[(second + p) % 3])).collect();
        for h in hub.observe_progress(&snaps) {
            h.await.unwrap();
        }
    }
    let posts = *transport.posts.lock().unwrap();
    hub.dispose();
    assert!(posts <= mighty_remote::push::hub::PROGRESS_SEND_BUDGET, "{posts} relay POSTs");
}

#[test]
fn secret_shapes_leave_a_todo_label_and_summary_redacted() {
    use mighty_remote::push::progress::LiveProgressPlanner;
    let samples = [
        ("Deploy with sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcdefgh", "AbCdEfGhIjKlMnOpQrStUvWxYz"),
        ("Push using ghp_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789", "AbCdEfGhIjKlMnOpQrStUvWxYz"),
        ("Configure AKIAIOSFODNN7EXAMPLE and wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "wJalrXUtnFEMI"),
        ("Configure AKIAIOSFODNN7EXAMPLE and wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "AKIAIOSFODNN7EXAMPLE"),
        ("Clone https://alice:S3cretPassw0rd@git.example.com/repo.git", "S3cretPassw0rd"),
        ("Login with password: hunter2-very-secret", "hunter2"),
        ("Use JWT eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U", "eyJhbGci"),
        ("Set Authorization: Bearer abcdefghijklmnopqrstuvwxyz012345", "abcdefghijklmnop"),
        ("export DATABASE_URL=postgres://admin:pa55word@db.internal/app", "pa55word"),
    ];
    for (text, secret) in samples {
        let mut planner = LiveProgressPlanner::with_epoch(1);
        let mut one = snap("pane-1", PHASE_WORKING);
        one.summary = text.into();
        if let Some(progress) = one.progress.as_mut() {
            progress.label = Some(text.into());
        }
        planner.observe(&[], "h", "Mac", 1_000, "t");
        let out = planner.observe(&[one], "h", "Mac", 2_000, "t");
        let message = &out[0];
        assert!(!message.summary.contains(secret), "summary of {text:?}: {:?}", message.summary);
        let label = message.progress.label.clone().unwrap_or_default();
        assert!(!label.contains(secret), "label of {text:?}: {label:?}");
    }
}

#[test]
fn ordinary_words_stay_in_a_preview() {
    use mighty_remote::push::progress::redact_preview_extras;
    for text in [
        "Run cargo test -p mighty-remote and fix the failing case",
        "Read https://docs.example.com/guide/getting-started.html",
        "Rename handleNotificationEventForAndroidLiveCards",
    ] {
        assert_eq!(redact_preview_extras(text), text);
    }
}
