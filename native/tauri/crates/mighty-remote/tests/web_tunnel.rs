//! A browser on the existing relay. The simulation uses loopback and the real host, wire and ciphers.
mod support;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use futures_util::{SinkExt, StreamExt};
use mighty_core::model::MobileRemoteSettings;
use mighty_platform::{Os, fake};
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
    let url = format!("{}/ws?serverId={}&role=client&connectionId={}&v=1", relay.url, identity.server_id(), uuid::Uuid::new_v4());
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let (mut secret, mut nonce) = ([0u8; 32], [0u8; 16]);
    getrandom::fill(&mut secret).unwrap();
    getrandom::fill(&mut nonce).unwrap();
    let public = public_key(&secret);
    let hello = json!({"type":"hello","v":1,"web":1,"fs":1,"clientKey":BASE64.encode(public),"nonce":BASE64.encode(nonce)});
    socket.send(Message::text(hello.to_string())).await.unwrap();
    let ready = socket.next().await.unwrap().unwrap().into_text().unwrap();
    let ready: Value = serde_json::from_str(&ready).unwrap();
    assert_eq!(ready["web"], 1);
    assert_eq!(ready["serverKey"], identity.public_key());
    let bytes = |name: &str| BASE64.decode(ready[name].as_str().unwrap()).unwrap();
    let cipher =
        RelayCipher::new_fs_client(&secret, &public, &bytes("serverKey"), &bytes("ephemeralKey"), &nonce, &bytes("nonce")).unwrap();
    (socket, cipher)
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
