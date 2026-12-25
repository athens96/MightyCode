//! A browser on the existing relay. The simulation uses loopback and the real host, wire and ciphers.
mod support;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use futures_util::{SinkExt, StreamExt};
use mighty_core::model::MobileRemoteSettings;
use mighty_platform::{Os, fake};
use mighty_remote::direct::admit::MAXIMUM_FAILURES;
use mighty_remote::direct::listener::{DirectPath, DirectPathOptions, DirectSettings};
use mighty_remote::direct::wire::{GENERIC_REFUSAL, is_direct};
use mighty_remote::identity::Identity;
use mighty_remote::relay::cipher::{RelayCipher, public_key};
use mighty_remote::relay::host::{RelayHost, RelayOptions};
use mighty_remote::web::{Access, Scope, Service};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use support::desk::{World, pane};
use support::fake_host::until;
use support::fake_relay::FileStore;
use support::pairing_relay::PairingRelay;
use tokio::net::TcpStream;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn connect(relay: &PairingRelay, identity: &Identity) -> (Socket, RelayCipher) {
    let (socket, cipher, ready) = shake(socket(relay, identity).await, true).await;
    assert_eq!(ready["web"], 1);
    assert_eq!(ready["serverKey"], identity.public_key());
    (socket, cipher)
}
async fn socket(relay: &PairingRelay, identity: &Identity) -> Socket {
    let url = format!("{}/ws?serverId={}&role=client&connectionId={}&v=1", relay.url, identity.server_id(), uuid::Uuid::new_v4());
    tokio_tungstenite::connect_async(&url).await.unwrap().0
}
/// A browser's hello and the host's answer to it, with a fresh key of the host's (`fs`) or on its lasting key alone.
async fn shake(mut socket: Socket, fs: bool) -> (Socket, RelayCipher, Value) {
    let (mut secret, mut nonce) = ([0u8; 32], [0u8; 16]);
    getrandom::fill(&mut secret).unwrap();
    getrandom::fill(&mut nonce).unwrap();
    let public = public_key(&secret);
    let hello = json!({"type":"hello","v":1,"web":1,"fs":u8::from(fs),"clientKey":BASE64.encode(public),"nonce":BASE64.encode(nonce)});
    socket.send(Message::text(hello.to_string())).await.unwrap();
    let ready = socket.next().await.unwrap().unwrap().into_text().unwrap();
    let ready: Value = serde_json::from_str(&ready).unwrap();
    let bytes = |name: &str| BASE64.decode(ready[name].as_str().unwrap()).unwrap();
    let cipher = if fs {
        RelayCipher::new_fs_client(&secret, &public, &bytes("serverKey"), &bytes("ephemeralKey"), &nonce, &bytes("nonce"))
    } else {
        RelayCipher::new(&secret, &bytes("serverKey"), &nonce, &bytes("nonce"), false)
    };
    (socket, cipher.unwrap(), ready)
}
async fn send(socket: &mut Socket, cipher: &RelayCipher, body: Value) {
    let frame = cipher.seal(body.to_string().as_bytes()).unwrap();
    socket.send(Message::binary(frame)).await.unwrap();
}
async fn receive(socket: &mut Socket, cipher: &RelayCipher) -> Value {
    loop {
        let message = socket.next().await.expect("connected").unwrap();
        if let Message::Binary(bytes) = message {
            let body: Value = serde_json::from_slice(&cipher.open(&bytes).unwrap()).unwrap();
            if body["type"] != "notify" {
                return body;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn web_role_uses_the_encrypted_relay_with_phone_access_off() {
    tokio::time::timeout(Duration::from_secs(20), async {
        for os in [Os::Macos, Os::Windows] {
            let relay = PairingRelay::start().await;
            let world = World::new("web-wire");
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
                fake::platform(dir, os),
                RelayOptions { watches_network: false, ..RelayOptions::default() },
            );
            host.install_web(Service {
                router: world.router.clone(),
                access: access.clone(),
                approve: Arc::new(|_| Box::pin(async { true })),
            });
            host.apply(MobileRemoteSettings { enabled: false, relay_url: Some(relay.url.clone()), ..Default::default() }).await.unwrap();
            until(|| relay.host_attached(), 5000, "attached web host").await;
            assert!(!host.enabled());
            let code = access.issue().unwrap();
            let (mut socket, cipher) = connect(&relay, &identity).await;
            send(&mut socket, &cipher, json!({"type":"auth","role":"web","credentials":{"kind":"pair","code":code.as_str(),"name":"Web"}}))
                .await;
            assert_eq!(receive(&mut socket, &cipher).await["type"], "auth_pending");
            let auth = receive(&mut socket, &cipher).await;
            assert_eq!(auth["role"], "web");
            assert!(host.devices().is_empty());
            send(&mut socket, &cipher, json!({"id":"1","method":"GET","path":"/m1/info"})).await;
            let info = receive(&mut socket, &cipher).await;
            assert_eq!(info["body"]["web"], 1);
            assert_eq!(info["body"]["access"]["execute"], false);
            send(&mut socket, &cipher, json!({"id":"2","method":"GET","path":"/m1/state"})).await;
            assert_eq!(receive(&mut socket, &cipher).await["body"]["sessions"][0]["id"], "one");
            let (mut other, key) = connect(&relay, &identity).await;
            let again = json!({"type":"auth","role":"web","credentials":{"kind":"token","token":auth["token"],"id":auth["id"]}});
            send(&mut other, &key, again.clone()).await;
            assert_eq!(receive(&mut other, &key).await["type"], "auth_ok");
            access.revoke(auth["id"].as_str().unwrap()).unwrap();
            host.close_revoked_browsers();
            until(|| host.connection_ids().is_empty(), 5000, "both tabs disconnected").await;
            let (mut third, key) = connect(&relay, &identity).await;
            send(&mut third, &key, again).await;
            assert_eq!(receive(&mut third, &key).await["reason"], "revoked");
            // MC-521: let in without asking, so the browser never hears `auth_pending`.
            access.set_auto_allow(true).unwrap();
            let code = access.issue().unwrap();
            let (mut fourth, key) = connect(&relay, &identity).await;
            let auth = json!({"type":"auth","role":"web","credentials":{"kind":"pair","code":code.as_str(),"name":"Web"}});
            send(&mut fourth, &key, auth).await;
            assert_eq!(receive(&mut fourth, &key).await["type"], "auth_ok");
            host.dispose().await;
        }
    })
    .await
    .unwrap();
}

/// A browser is served over the relay with a fresh key each time, and nowhere else: not on the direct path a phone may take, nor on the
/// host's lasting key alone, though the code is good and the person would allow it. The code is not spent by either.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_browser_is_refused_on_the_direct_path_and_without_a_fresh_key() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let relay = PairingRelay::start().await;
        let world = World::new("web-only-relay");
        let dir = world.temp.path();
        let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(dir.to_owned())), true).unwrap());
        let access = Arc::new(Access::open(dir.join("web.json"), &identity.server_id()).unwrap());
        access.set_enabled(true).unwrap();
        let host = RelayHost::with_options(
            identity.clone(),
            MobileRemoteSettings::default(),
            Arc::new(world.router.clone()),
            fake::platform(dir, Os::Macos),
            RelayOptions { watches_network: false, any_direct_peer: true, ..RelayOptions::default() },
        );
        host.install_web(Service {
            router: world.router.clone(),
            access: access.clone(),
            approve: Arc::new(|_| Box::pin(async { true })),
        });
        host.apply(MobileRemoteSettings { enabled: true, relay_url: Some(relay.url.clone()), ..Default::default() }).await.unwrap();
        until(|| relay.host_attached(), 5000, "attached web host").await;
        let direct = DirectPath::new(
            Arc::new(fake::FakeNetwork::default()),
            tokio::runtime::Handle::current(),
            DirectPathOptions::default(),
            Arc::new(|_| {}),
        );
        direct.set_sink(Some(host.direct_sink()));
        direct.set_address_source(Some(Arc::new(|| Ok(vec!["127.0.0.1".to_string()]))), 0).await;
        direct.apply(DirectSettings { enabled: true, direct_enabled: true, port: 0 }).await;

        let code = access.issue().unwrap();
        let auth = json!({"type":"auth","role":"web","credentials":{"kind":"pair","code":code.as_str(),"name":"Web"}});
        let url = format!("ws://{}/ws?v=1", direct.endpoints().pop().expect("an endpoint"));
        let (mut near, cipher, ready) = shake(tokio_tungstenite::connect_async(&url).await.unwrap().0, true).await;
        assert!(ready.get("web").is_none(), "the web is not offered there");
        send(&mut near, &cipher, auth.clone()).await;
        let refused = receive(&mut near, &cipher).await;
        assert_eq!((refused["type"].as_str(), refused["reason"].as_str()), (Some("auth_error"), Some(GENERIC_REFUSAL)));

        let (mut lasting, cipher, ready) = shake(socket(&relay, &identity).await, false).await;
        assert!(ready.get("web").is_none());
        send(&mut lasting, &cipher, auth.clone()).await;
        assert_eq!(receive(&mut lasting, &cipher).await["reason"], "invalid");

        // A hello longer than any real one is not answered.
        let mut long = socket(&relay, &identity).await;
        let hello = json!({"type":"hello","v":1,"web":1,"fs":1,"clientKey":BASE64.encode([9; 32]),"nonce":BASE64.encode([9; 16]),"pad":"x".repeat(4096)});
        long.send(Message::text(hello.to_string())).await.unwrap();
        assert!(!matches!(long.next().await, Some(Ok(Message::Text(_)))), "no ready");

        assert!(access.browsers().is_empty());
        let (mut good, cipher) = connect(&relay, &identity).await;
        send(&mut good, &cipher, auth).await;
        assert_eq!(receive(&mut good, &cipher).await["type"], "auth_pending");
        assert_eq!(receive(&mut good, &cipher).await["type"], "auth_ok");

        // Each refusal counts against the address, as a phone's wrong key does: it is shut out in the end.
        drop(near);
        for _ in 1..MAXIMUM_FAILURES {
            until(|| !host.connection_ids().iter().any(|id| is_direct(id)), 5000, "the refused browser gone").await;
            let (mut again, cipher, _) = shake(tokio_tungstenite::connect_async(&url).await.expect("not shut out yet").0, true).await;
            send(&mut again, &cipher, json!({"type":"auth","role":"web","credentials":{"kind":"pair","code":"wrong","name":"Web"}})).await;
            assert_eq!(receive(&mut again, &cipher).await["reason"], GENERIC_REFUSAL);
        }
        until(|| !host.connection_ids().iter().any(|id| is_direct(id)), 5000, "the last refused browser gone").await;
        assert!(tokio_tungstenite::connect_async(&url).await.is_err(), "an address that keeps failing is shut out");
        direct.dispose();
        host.dispose().await;
    })
    .await
    .unwrap();
}
