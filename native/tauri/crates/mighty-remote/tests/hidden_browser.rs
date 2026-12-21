//! MC-514: a browser whose tab is hidden is looked at only every 15 s, and at once again when it is shown.
mod support;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use futures_util::{SinkExt, StreamExt};
use mighty_core::model::{LogEntry, MobileRemoteSettings};
use mighty_platform::{Os, fake};
use mighty_remote::identity::Identity;
use mighty_remote::relay::cipher::{RelayCipher, public_key};
use mighty_remote::relay::host::{RelayHost, RelayOptions};
use mighty_remote::web::{Access, Service};
use mighty_remote::{phone::router::WebRouter, web::Scope};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;
use support::desk::{World, pane};
use support::fake_host::until;
use support::fake_relay::FileStore;
use support::pairing_relay::PairingRelay;
use tokio::net::TcpStream;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[test]
fn a_hidden_tab_is_not_looked_at_until_it_is_shown() {
    let world = World::new("web-hidden");
    world.desk.set_sessions(vec![pane("p", "w")]);
    let passes = Arc::new(AtomicUsize::new(0));
    let counter = passes.clone();
    world.desk.calls().digest = Some(Arc::new(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        None
    }));
    let router = WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], ..Scope::read_only() });
    let first = router.observe().expect("the first pass");
    router.set_hidden(true);
    world.desk.update(|s| {
        let pane = Arc::make_mut(&mut s.sessions_mut()[0]);
        pane.logs = Some(vec![LogEntry::new("e".into(), "assistant", "done".into(), mighty_core::time::now_o(), None)]);
    });
    world.router.changed();
    let read = passes.load(Ordering::SeqCst);
    for _ in 0..5 {
        assert_eq!(router.observe(), None, "a hidden tab hears of nothing");
    }
    assert_eq!(passes.load(Ordering::SeqCst), read, "and costs no pass, not even the host's own");
    router.set_hidden(false);
    let next = router.observe().expect("shown, the moved state at once");
    assert!(next > first);
    assert!(passes.load(Ordering::SeqCst) > read);
}

#[test]
fn a_tab_shown_again_is_looked_at_every_second_as_before() {
    let world = World::new("web-shown");
    world.desk.set_sessions(vec![pane("p", "w")]);
    let router = WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], ..Scope::read_only() });
    let first = router.observe().expect("the first pass");
    router.set_hidden(true);
    router.set_hidden(false);
    world.desk.update(|s| {
        let pane = Arc::make_mut(&mut s.sessions_mut()[0]);
        pane.logs = Some(vec![LogEntry::new("e".into(), "assistant", "done".into(), mighty_core::time::now_o(), None)]);
    });
    world.router.changed();
    assert!(router.observe().expect("a moved state") > first);
}

async fn connect(relay: &PairingRelay, identity: &Identity) -> (Socket, RelayCipher) {
    let url = format!("{}/ws?serverId={}&role=client&connectionId={}&v=1", relay.url, identity.server_id(), uuid::Uuid::new_v4());
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let (mut secret, mut nonce) = ([0u8; 32], [0u8; 16]);
    getrandom::fill(&mut secret).unwrap();
    getrandom::fill(&mut nonce).unwrap();
    let public = public_key(&secret);
    let hello = json!({"type":"hello","v":1,"web":1,"fs":1,"clientKey":BASE64.encode(public),"nonce":BASE64.encode(nonce)});
    socket.send(Message::text(hello.to_string())).await.unwrap();
    let ready: Value = serde_json::from_str(&socket.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    let bytes = |name: &str| BASE64.decode(ready[name].as_str().unwrap()).unwrap();
    let cipher =
        RelayCipher::new_fs_client(&secret, &public, &bytes("serverKey"), &bytes("ephemeralKey"), &nonce, &bytes("nonce")).unwrap();
    (socket, cipher)
}
async fn send(socket: &mut Socket, cipher: &RelayCipher, body: Value) {
    socket.send(Message::binary(cipher.seal(body.to_string().as_bytes()).unwrap())).await.unwrap();
}
/// The next frame but pings, or `None` after `wait`.
async fn next(socket: &mut Socket, cipher: &RelayCipher, wait: Duration) -> Option<Value> {
    tokio::time::timeout(wait, async {
        loop {
            if let Message::Binary(bytes) = socket.next().await.expect("connected").unwrap() {
                let body: Value = serde_json::from_slice(&cipher.open(&bytes).unwrap()).unwrap();
                if body["type"] != "ping" {
                    return body;
                }
            }
        }
    })
    .await
    .ok()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_browser_frame_hides_its_tab_and_shows_it_again() {
    tokio::time::timeout(Duration::from_secs(30), async {
        let relay = PairingRelay::start().await;
        let world = World::new("web-hidden-wire");
        world.desk.set_sessions(vec![pane("one", "w")]);
        let dir = world.temp.path();
        let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(dir.to_owned())), true).unwrap());
        let access = Arc::new(Access::open(dir.join("web.json"), &identity.server_id()).unwrap());
        access.set_enabled(true).unwrap();
        access.set_scope(None, Scope { workspaces: vec!["w".into()], ..Scope::read_only() }).unwrap();
        let host = RelayHost::with_options(
            identity.clone(),
            MobileRemoteSettings::default(),
            Arc::new(world.router.clone()),
            fake::platform(dir, Os::Macos),
            RelayOptions { watches_network: false, ..RelayOptions::default() },
        );
        host.install_web(Service { router: world.router.clone(), access: access.clone(), approve: Arc::new(|_| Box::pin(async { true })) });
        host.apply(MobileRemoteSettings { enabled: false, relay_url: Some(relay.url.clone()), ..Default::default() }).await.unwrap();
        until(|| relay.host_attached(), 5000, "attached web host").await;
        let code = access.issue().unwrap();
        let (mut socket, cipher) = connect(&relay, &identity).await;
        let wait = Duration::from_secs(5);
        send(&mut socket, &cipher, json!({"type":"auth","role":"web","credentials":{"kind":"pair","code":code.as_str(),"name":"Web"}}))
            .await;
        assert_eq!(next(&mut socket, &cipher, wait).await.unwrap()["type"], "auth_pending");
        assert_eq!(next(&mut socket, &cipher, wait).await.unwrap()["type"], "auth_ok");
        // The first look tells the state's revision.
        assert_eq!(next(&mut socket, &cipher, wait).await.unwrap()["type"], "notify");
        send(&mut socket, &cipher, json!({"type":"visibility","hidden":true})).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        world.desk.update(|s| {
            let pane = Arc::make_mut(&mut s.sessions_mut()[0]);
            pane.logs = Some(vec![LogEntry::new("e".into(), "assistant", "done".into(), mighty_core::time::now_o(), None)]);
        });
        world.router.changed();
        assert_eq!(next(&mut socket, &cipher, Duration::from_secs(4)).await, None, "a hidden tab is not told within seconds");
        send(&mut socket, &cipher, json!({"type":"visibility","hidden":false})).await;
        assert_eq!(next(&mut socket, &cipher, wait).await.unwrap()["type"], "notify", "shown, it is told at once");
        // The connection still answers requests.
        send(&mut socket, &cipher, json!({"id":"1","method":"GET","path":"/m1/state"})).await;
        assert_eq!(next(&mut socket, &cipher, wait).await.unwrap()["body"]["sessions"][0]["id"], "one");
        host.dispose().await;
    })
    .await
    .unwrap();
}
