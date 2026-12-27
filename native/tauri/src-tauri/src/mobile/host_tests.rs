//! MC-532: the web connection over the app's real host, started as main.rs starts it: the account's link, and what a new browser meets.
//! The relay is one on loopback and the account service answers here, so neither the public relay nor the service is reached; the
//! browser is a real client of the real wire.

use std::sync::atomic::AtomicUsize;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use futures_util::{SinkExt, StreamExt};
use mighty_core::model::MobileRemoteSettings;
use mighty_platform::http::{HttpsRequest, HttpsResponse, HttpsSend};
use mighty_platform::{BoxFuture, PlatformError};
use mighty_remote::relay::cipher::{RelayCipher, public_key};
use mighty_remote::web::Scope;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::*;
use crate::settings::SURFACE;
use crate::test_host::{World, host_test, until};

#[path = "../../../crates/mighty-remote/tests/support/pairing_relay.rs"]
#[allow(dead_code, reason = "mighty-remote's own checks read the rest")]
mod pairing_relay;
use pairing_relay::PairingRelay;

const ORIGIN: &str = "https://web.example.org";

/// The account service: it links a computer once its person says so on the web, and knows it until it is unlinked.
#[derive(Default)]
struct Account {
    /// The person pressed 추가 for the code shown.
    added: AtomicBool,
    linked: AtomicBool,
    unlinks: AtomicUsize,
    elsewhere: Mutex<Vec<String>>,
}

impl Account {
    /// A P-256 point (the curve's own base point): the key the service signs with.
    fn issuer() -> String {
        let hex = "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c2964fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex");
        URL_SAFE_NO_PAD.encode((0..hex.len()).step_by(2).map(byte).collect::<Vec<_>>())
    }

    fn answer(&self, route: &str) -> (u16, Value) {
        let known = json!({ "account": URL_SAFE_NO_PAD.encode([8; 32]), "issuer": Self::issuer(), "devices": [], "sessions": [] });
        match route {
            "challenge" => {
                let nonce = format!("1800000120.{}.{}", "A".repeat(22), "B".repeat(43));
                (200, json!({ "nonce": nonce, "key": URL_SAFE_NO_PAD.encode(public_key(&[5; 32])) }))
            }
            "begin" => (200, json!({ "issuer": Self::issuer(), "attempt": URL_SAFE_NO_PAD.encode([9; 32]), "code": "7K3QM9XZ" })),
            "poll" if self.added.swap(false, Ordering::SeqCst) => {
                self.linked.store(true, Ordering::SeqCst);
                (200, known)
            }
            "poll" => (200, json!({ "pending": true })),
            "sync" if self.linked.load(Ordering::SeqCst) => (200, known),
            "unlink" if self.linked.swap(false, Ordering::SeqCst) => {
                self.unlinks.fetch_add(1, Ordering::SeqCst);
                (200, json!({}))
            }
            _ => (404, json!({})),
        }
    }
}

impl HttpsSend for Account {
    fn get(&self, request: HttpsRequest, _: usize) -> BoxFuture<'_, mighty_platform::Result<HttpsResponse>> {
        lock(&self.elsewhere).push(request.url);
        Box::pin(async { Err(PlatformError::Refused("no network in a unit test".into())) })
    }

    fn post_json(
        &self,
        request: HttpsRequest,
        _: Vec<u8>,
        _: usize,
    ) -> BoxFuture<'_, mighty_platform::Result<(HttpsResponse, Option<String>)>> {
        let answer = request.url.strip_prefix(ORIGIN).and_then(|path| path.strip_prefix("/api/host/")).map(|route| self.answer(route));
        if answer.is_none() {
            lock(&self.elsewhere).push(request.url);
        }
        Box::pin(async move {
            let (status, body) = answer.ok_or_else(|| PlatformError::Refused("no network in a unit test".into()))?;
            Ok((HttpsResponse { status, body: body.to_string(), ..HttpsResponse::default() }, None))
        })
    }
}

/// The phone remote started over a relay on loopback and [`Account`], 설정 › 원격's 웹 page open.
struct Web {
    relay: PairingRelay,
    account: Arc<Account>,
    client: Arc<mighty_remote::web::AccountClient>,
    access: Arc<mighty_remote::web::Access>,
}

async fn web(world: &World) -> Web {
    let (relay, account) = (PairingRelay::start().await, Arc::new(Account::default()));
    let saved = MobileRemoteSettings { enabled: false, relay_url: Some(relay.url.clone()), ..MobileRemoteSettings::default() };
    world.host.view().update(|state| state.mobile_remote = Some(saved)).expect("the settings");
    let kept = world.host.view().snapshot.mobile_remote.clone().and_then(|settings| settings.relay_url);
    assert_eq!(kept.as_ref(), Some(&relay.url), "never the public relay");
    let platform = Platform { https: account.clone(), ..world.platform.clone() };
    start(&world.host, &platform);
    let client = ui(&world.host).web_account.get().expect("the account client").clone();
    let access = super::relay(&world.host).and_then(|relay| relay.web().map(|web| web.access.clone())).expect("the browsers' grants");
    crate::settings::remote::show_tab(crate::settings::remote::Tab::Web);
    world.host.view().update(|state| state.settings_pane = Some("remote".into())).expect("the settings' page");
    crate::settings::open(&world.host, Some("remote"));
    Web { relay, account, client, access }
}

impl Web {
    async fn switch_on(&self, world: &World) {
        world.page.press(SURFACE, "settings-web-toggle", "toggle", json!(true)).await;
        until("the relay's host", || self.access.enabled() && self.relay.host_attached()).await;
    }

    /// A browser with a one-time code copied here, its request sent.
    async fn browser(&self, world: &World) -> Browser {
        let identity = super::relay(&world.host).expect("the relay").identity().clone();
        let code = self.access.issue().expect("a code");
        let id = uuid::Uuid::new_v4();
        let url = format!("{}/ws?serverId={}&role=client&connectionId={id}&v=1", self.relay.url, identity.server_id());
        let (mut socket, _) = tokio_tungstenite::connect_async(&url).await.expect("the relay answers");
        let mut secret = [0; 32];
        secret[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        secret[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        let (public, nonce) = (public_key(&secret), *uuid::Uuid::new_v4().as_bytes());
        let hello =
            json!({ "type": "hello", "v": 1, "web": 1, "fs": 1, "clientKey": STANDARD.encode(public), "nonce": STANDARD.encode(nonce) });
        socket.send(Message::text(hello.to_string())).await.expect("sent");
        let ready = socket.next().await.expect("an answer").expect("a frame").into_text().expect("text");
        let ready: Value = serde_json::from_str(&ready).expect("json");
        assert_eq!(ready["web"], json!(1));
        let part = |name: &str| STANDARD.decode(ready[name].as_str().expect("a part")).expect("base64");
        let keys = RelayCipher::new_fs_client(&secret, &public, &part("serverKey"), &part("ephemeralKey"), &nonce, &part("nonce"));
        let mut browser = Browser { socket, cipher: keys.expect("a cipher") };
        browser
            .send(
                json!({ "type": "auth", "role": "web", "credentials": { "kind": "pair", "code": code.as_str(), "name": "Someone's Web" } }),
            )
            .await;
        browser
    }
}

struct Browser {
    socket: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    cipher: RelayCipher,
}

impl Browser {
    async fn send(&mut self, body: Value) {
        let frame = self.cipher.seal(body.to_string().as_bytes()).expect("sealed");
        self.socket.send(Message::binary(frame)).await.expect("sent");
    }

    /// The next answer (a change's notice aside).
    async fn next(&mut self) -> Value {
        loop {
            let message = self.socket.next().await.expect("still connected").expect("a frame");
            let Message::Binary(bytes) = message else { continue };
            let body: Value = serde_json::from_slice(&self.cipher.open(&bytes).expect("opened")).expect("json");
            if body["type"] != "notify" {
                return body;
            }
        }
    }
}

/// Whether Settings shows `words` now (a control's id, a name).
fn shows(world: &World, words: &str) -> bool {
    world.page.surface(SURFACE).is_some_and(|view| view.to_string().contains(words))
}

async fn notices(world: &World) -> Vec<Value> {
    world.page.call("notices", Value::Null).await.expect("the notices")["notices"].as_array().cloned().expect("a list")
}

/// The one question open now: its surface, and that it names the browser.
async fn question(world: &World) -> String {
    until("the question", || world.page.native_dialogs().len() == 1).await;
    let (id, view) = world.page.native_dialogs().remove(0);
    assert!(view.to_string().contains("Someone's Web"), "{view}");
    id
}

host_test!(a_computer_is_linked_unlinked_and_linked_again, |world| {
    let web = web(&world).await;
    assert_eq!(web.client.begin(ORIGIN, "Computer", "darwin").await, Err(mighty_remote::web::Refusal::Disabled), "the web is off");
    web.switch_on(&world).await;
    for round in 1..=2 {
        // As the 연결 button does; the button itself would open the person's browser.
        web.client.begin(ORIGIN, "Computer", "darwin").await.expect("a code");
        touch(&world.host);
        until("the code", || shows(&world, "settings-web-reopen")).await;
        assert_eq!(web.client.code(), Some((ORIGIN.into(), "7K3QM9XZ".into())));
        assert_eq!(web.client.linked(), None, "not before the person adds it on the web");
        web.account.added.store(true, Ordering::SeqCst);
        // The app's own watch asks the service; nothing here does.
        until("the link", || web.client.linked() == Some((ORIGIN.into(), false))).await;
        world.page.press(SURFACE, "settings-web-unlink", "invoke", Value::Null).await;
        until("the service told", || web.account.unlinks.load(Ordering::SeqCst) == round).await;
        assert_eq!(web.client.linked(), None);
    }
    until("the link button again", || shows(&world, "settings-web-link")).await;
    assert!(web.access.enabled() && world.banner().is_none(), "{:?}", world.banner());
    assert_eq!(*lock(&web.account.elsewhere), Vec::<String>::new(), "asked nobody else");
});

host_test!(a_new_browser_is_let_in_only_by_the_person_here, |world| {
    let workspace = world.workspace(&world.repository("repo").await);
    world.add_pane(world.pane(&workspace, "pane"));
    let web = web(&world).await;
    web.switch_on(&world).await;
    web.access.set_scope(None, Scope { workspaces: vec![workspace.id().into()], ..Scope::read_only() }).unwrap();

    // 거부, and the dialog closed without an answer.
    for refuse in [json!("close"), Value::Null] {
        let mut browser = web.browser(&world).await;
        assert_eq!(browser.next().await["type"], json!("auth_pending"));
        let id = question(&world).await;
        world.page.call("nativeButton", json!({ "view": id, "button": refuse })).await.unwrap();
        let answer = browser.next().await;
        assert_eq!((&answer["type"], answer.get("token")), (&json!("auth_error"), None), "{answer}");
        assert!(web.access.browsers().is_empty());
        until("the question gone", || world.page.native_dialogs().is_empty()).await;
    }

    // One that leaves while it is asked about takes its question with it, so a late 허용 lets nobody in.
    let mut gone = web.browser(&world).await;
    assert_eq!(gone.next().await["type"], json!("auth_pending"));
    question(&world).await;
    gone.socket.close(None).await.unwrap();
    until("the question gone", || world.page.native_dialogs().is_empty()).await;
    assert!(web.access.browsers().is_empty());

    let mut browser = web.browser(&world).await;
    assert_eq!(browser.next().await["type"], json!("auth_pending"));
    let id = question(&world).await;
    world.page.call("nativeButton", json!({ "view": id, "button": "primary" })).await.unwrap();
    let answer = browser.next().await;
    assert_eq!((&answer["type"], &answer["role"]), (&json!("auth_ok"), &json!("web")), "{answer}");
    assert_eq!(web.access.browsers().iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Someone's Web"]);
    // It sees the app's own panes, no more than granted.
    browser.send(json!({ "id": "1", "method": "GET", "path": "/m1/state" })).await;
    let state = browser.next().await;
    assert_eq!(state["body"]["sessions"].as_array().map(|s| s.iter().map(|s| s["id"].clone()).collect()), Some(vec![json!("pane")]));
    browser.send(json!({ "id": "2", "method": "POST", "path": "/m1/sessions/pane/submit", "body": { "actionId": uuid::Uuid::new_v4(), "input": { "text": "hi" } } })).await;
    assert_eq!(browser.next().await["status"], json!(403));
    assert!(world.said("pane").is_empty() && notices(&world).await.is_empty(), "nothing to tell: the person answered");
});

host_test!(a_browser_let_in_without_asking_is_told_of, |world| {
    let web = web(&world).await;
    web.switch_on(&world).await;
    assert!(!web.access.auto_allow(), "asking is the default");
    world.page.press(SURFACE, "settings-web-auto", "toggle", json!(true)).await;
    until("the switch", || web.access.auto_allow()).await;

    let mut browser = web.browser(&world).await;
    assert_eq!(browser.next().await["type"], json!("auth_ok"), "it is not asked about");
    assert!(world.page.native_dialogs().is_empty());
    let title = world.host.locale.get("settings.web.joined");
    until("the OS notification", || world.notified(&title)).await;
    let told = notices(&world).await;
    assert_eq!((told.len(), &told[0]["title"]), (1, &json!(title)));
    assert!(told[0]["summary"].as_str().is_some_and(|words| words.contains("Someone's Web")), "{told:?}");
    until("the browser in the settings", || shows(&world, "Someone's Web")).await;
});
