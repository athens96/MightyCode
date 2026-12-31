//! MC-580: what a paired phone is told of a bot's question, through the app's own hub: the question, and that it waits no more.

use mighty_core::model::{BackgroundTask, BackgroundWork, RequestSource, RequestSourceKind};
use mighty_platform::BoxFuture;
use mighty_platform::pairing::identity_file;
use mighty_platform::{PairingIdentity, PairingStore};
use mighty_remote::identity::{AuthDecision, AuthPolicy, AuthRequest, PairingKind, hash};
use mighty_remote::push::seal;
use mighty_remote::push::transport::{PushOutcome, PushSendRequest, PushStatus, PushTransport};
use serde_json::{Value, json};

use super::*;
use crate::test_host::{World, host_test, until};

/// The pairing in a file of the test's folder.
struct Paired(std::path::PathBuf);

impl PairingStore for Paired {
    fn load(&self) -> mighty_platform::Result<Option<PairingIdentity>> {
        std::fs::read_to_string(&self.0).map_or(Ok(None), |text| identity_file::decode(&text).map(Some))
    }

    fn save(&self, identity: &PairingIdentity) -> mighty_platform::Result<()> {
        Ok(std::fs::write(&self.0, identity_file::encode(identity)?)?)
    }
}

/// The relay's side: every push is delivered.
struct Relay(Arc<Mutex<Vec<PushSendRequest>>>);

impl PushTransport for Relay {
    fn send(&self, request: PushSendRequest, _: String, _: String) -> BoxFuture<'_, mighty_platform::Result<PushOutcome>> {
        lock(&self.0).push(request);
        Box::pin(async { Ok(PushOutcome::new(PushStatus::Sent)) })
    }
}

/// A phone paired with the app, and whether remote access is on.
struct Phone {
    pushes: Arc<Mutex<Vec<PushSendRequest>>>,
    open: Box<dyn Fn(&PushSendRequest) -> Value>,
    remote: Arc<AtomicBool>,
}

const QUESTION: &str = "Should I merge PR 12?";

impl Phone {
    fn new(world: &World) -> Phone {
        let identity = Arc::new(Identity::load_or_create(Arc::new(Paired(world.root.join("pairing.json"))), true).unwrap());
        let client = "AAECAwQFBgcICQoLDA0ODw".to_string();
        let code = identity.pairing_code(PairingKind::Phone);
        let asked = AuthRequest::from_json(&json!({ "type": "auth", "pairingKey": *code, "clientId": client, "clientName": "Phone" }));
        let AuthDecision::Pending(pending) = identity.authorize(&asked, AuthPolicy::default()).unwrap() else { panic!("a new phone") };
        let token = identity.register(&pending).unwrap().device_token().unwrap().to_string();
        let handle = "h".repeat(43);
        identity.set_push(&client, &handle, &["question", "permission", "plan", "resolved"].map(String::from));
        let (pushes, remote) = (Arc::new(Mutex::new(vec![])), Arc::new(AtomicBool::new(true)));
        let remote_on = remote.clone();
        let seams = PushSeams {
            transport: Arc::new(Relay(pushes.clone())),
            retry_delays: vec![],
            wait: Arc::new(|_| Box::pin(async {})),
            clock: Arc::new(|| chrono::Utc::now().timestamp_millis()),
            relay: Arc::new(|| "wss://relay.example.invalid".into()),
            remote_on: Arc::new(move || remote_on.load(Ordering::SeqCst)),
        };
        *lock(&state(&world.host).push) = Some(PushHub::new(identity, "Mac", seams));
        let key = seal::key(&hash(&token), &client).unwrap();
        let open = Box::new(move |push: &PushSendRequest| {
            serde_json::from_slice(&seal::open(&push.payload, &key, &handle).expect("sealed for this phone")).expect("JSON")
        });
        Phone { pushes, open, remote }
    }

    /// The ids of what it got, oldest first.
    fn ids(&self) -> Vec<String> {
        lock(&self.pushes).iter().map(|push| (self.open)(push)["id"].as_str().expect("an id").to_string()).collect()
    }

    /// The n-th push's id, once it came.
    async fn nth(&self, n: usize) -> String {
        until("the push", || lock(&self.pushes).len() > n).await;
        self.ids().remove(n)
    }

    /// The bot of `pane` asks [`QUESTION`]: the id of what the phone gets first.
    async fn asked(&self, world: &World, pane: &str) -> String {
        crate::bot_report::needs_on_pane(&world.host, pane, QUESTION.into());
        let id = self.nth(0).await;
        assert!((self.open)(&lock(&self.pushes)[0]).to_string().contains(QUESTION));
        assert!(id.starts_with("host:wait:report:"), "{id}");
        id
    }
}

fn request(source: RequestSourceKind) -> mighty_run::StartRunRequest {
    let mut request = mighty_run::StartRunRequest::new("bot", "w", "claude", "go on");
    request.source = Some(source.into());
    request
}

/// A schedule's run of the bot ends on the account switch; the phone is asked about that too.
async fn stopped(world: &World, phone: &Phone) -> String {
    let request = request(RequestSourceKind::Automation);
    let retry = mighty_accounts::login::CliLoginRetry { request, generation: 1, resent: false, sent_at: None };
    crate::account_switch::stopped(&world.host, retry);
    phone.nth(1).await
}

fn bot(world: &World, folder: &std::path::Path) -> Phone {
    let workspace = world.workspace(folder);
    world.add_pane(world.pane(&workspace, "bot"));
    Phone::new(world)
}

host_test!(only_a_persons_request_answers_what_a_bot_asked, |world| {
    let phone = bot(&world, &world.repository("repo").await);
    let question = phone.asked(&world, "bot").await;
    let stop = stopped(&world, &phone).await;

    // The schedule's next run is past its own stop, and answers nothing the bot asked.
    crate::accounts::on_request_starting(&world.host, &request(RequestSourceKind::Automation));
    assert_eq!(phone.nth(2).await, format!("resolved:{stop}"));
    crate::accounts::on_request_starting(&world.host, &request(RequestSourceKind::Bot));
    crate::accounts::on_request_starting(&world.host, &request(RequestSourceKind::Phone));
    assert_eq!(phone.nth(3).await, format!("resolved:{question}"));
    assert_eq!(phone.ids(), [question.clone(), stop.clone(), format!("resolved:{stop}"), format!("resolved:{question}")]);
});

host_test!(closing_the_account_card_leaves_the_bots_question, |world| {
    let phone = bot(&world, &world.repository("repo").await);
    let question = phone.asked(&world, "bot").await;
    let stop = stopped(&world, &phone).await;
    world.page.call("accountSwitchAction", json!({ "paneId": "bot", "action": "dismiss" })).await.unwrap();
    assert_eq!(phone.nth(2).await, format!("resolved:{stop}"));
    crate::bot_report::mark_read(&world.host, None);
    assert_eq!(phone.nth(3).await, format!("resolved:{question}"), "read in the box, it waits no more");
    assert_eq!(phone.ids().len(), 4, "each once");
});

host_test!(a_question_answered_while_remote_access_is_off_is_taken_down_later, |world| {
    let phone = bot(&world, &world.repository("repo").await);
    let question = phone.asked(&world, "bot").await;
    phone.remote.store(false, Ordering::SeqCst);
    crate::accounts::on_request_starting(&world.host, &request(RequestSourceKind::Computer));
    assert_eq!(phone.ids().len(), 1);
    phone.remote.store(true, Ordering::SeqCst);
    crate::bot_report::mark_read(&world.host, None);
    assert_eq!(phone.nth(1).await, format!("resolved:{question}"));
});

/// A queued answer sent into the run that only waits on its background work, by `run_next`.
async fn steered<F: Future<Output = ()>>(world: Arc<World>, run_next: impl FnOnce(Arc<World>, String) -> F) {
    // Outside a repository: in one, a queued row goes to a worktree of its own.
    let folder = world.root.join("plain");
    std::fs::create_dir_all(&folder).unwrap();
    let phone = bot(&world, &folder);
    world.script(&folder, json!([[{ "say": "Working" }, { "sleep": 600 }]]));
    let service = &world.host.runs().unwrap().service;
    let workspace = world.session("bot").unwrap().workspace_id().to_string();
    let mut first = mighty_run::StartRunRequest::new("bot", &workspace, "claude", "Look at the PRs");
    first.source = Some(RequestSourceKind::Automation.into());
    service.start(first).await.unwrap();
    until("the run", || world.said("bot").contains("Working")).await;
    let question = phone.asked(&world, "bot").await;

    let item = {
        let task = BackgroundTask {
            id: Some("b1".into()),
            kind: None,
            description: None,
            started_at: Some("2026-12-31T00:00:00.000Z".into()),
            status: Some("running".into()),
            tool_use_id: None,
            summary: None,
            ended_at: None,
        };
        let work = BackgroundWork { tasks: Some(vec![task]), turn_ended: true };
        // As the run says it: the turn is over, and a task it started goes on.
        service.receive_for_perf(mighty_run::RunEvent { background: Some(work), ..mighty_run::RunEvent::new("bot", "background") });
        until("the background work", || world.session("bot").unwrap().background_work.is_some()).await;
        let mut view = world.host.view();
        crate::panes::ensure(&mut view, Some("bot")).unwrap();
        let ui = crate::panes::ui(&mut view, "bot").unwrap();
        let item = ui.queue.add("Yes, merge it", vec![], None, false, false, &world.host.locale).unwrap().id;
        ui.queue.sent_from(&item, Some(RequestSource::named(RequestSourceKind::Phone, "Galaxy")));
        item
    };
    run_next(world.clone(), item).await;
    // Recorded before `run_next` answers; the page's copy, which `said` reads, takes it with the event after.
    let state = service.snapshot();
    assert!(state.session("bot").unwrap().logs().iter().any(|entry| entry.text().contains("Yes, merge it")), "{}", world.said("bot"));
    until("the answer in the page's copy", || world.said("bot").contains("Yes, merge it")).await;
    assert_eq!(phone.nth(1).await, format!("resolved:{question}"));
    service.stop("bot").await.unwrap();
}

host_test!(an_answer_the_desktop_steers_into_the_run_is_one, |world| {
    steered(world, |world, item| async move {
        world.page.call("queueRunNow", json!({ "paneId": "bot", "itemId": item })).await.unwrap();
    })
    .await;
});

host_test!(an_answer_the_phone_steers_into_the_run_is_one, |world| {
    steered(world, |world, _| async move {
        let reply = crate::phone::route(&world.host, "POST", "/m1/sessions/bot/queue/run-next", Some(json!({}))).await;
        assert_eq!(reply.status, 200, "{}", reply.body);
    })
    .await;
});
