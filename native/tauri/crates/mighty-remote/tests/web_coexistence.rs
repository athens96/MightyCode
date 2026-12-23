//! Live sockets, independent grants. No public relay and no app or user profile.
mod support;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::{SinkExt, StreamExt};
use mighty_core::model::MobileRemoteSettings;
use mighty_platform::{Os, fake};
use mighty_remote::{
    identity::Identity,
    relay::{
        cipher::{RelayCipher, public_key},
        client::{ClientTimings, Credential, PairingLink, RelayClient, new_client_id},
        host::{RelayHost, RelayOptions, dial},
    },
    remote::paired::{DesktopRouter, DirectProxy},
    web::{Access, Scope, Service},
};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use support::{
    desk::{World, pane},
    fake_host::{MakeHost, make_host, until},
    fake_relay::{FileStore, allow_all},
    pairing_relay::PairingRelay,
    web_link::Host,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};
const WAIT: Duration = Duration::from_secs(5);

struct Peer {
    socket: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
    cipher: RelayCipher,
}
impl Peer {
    async fn open(relay: &PairingRelay, identity: &Identity, web: bool, auth: Value) -> Self {
        let (mut peer, _, _) = Self::dial(relay, identity, web).await;
        peer.send(auth).await;
        assert_eq!(peer.receive().await["type"], "auth_ok");
        peer
    }
    /// The handshake alone, with the host's nonce and this side's key: what a browser's proof covers.
    async fn dial(relay: &PairingRelay, identity: &Identity, web: bool) -> (Self, String, String) {
        let url = format!("{}/ws?role=client&v=1&serverId={}&connectionId={}", relay.url, identity.server_id(), uuid::Uuid::new_v4());
        let mut socket = dial(&url, &DirectProxy).await.unwrap();
        let (mut key, mut nonce) = ([0; 32], [0; 16]);
        getrandom::fill(&mut key).unwrap();
        getrandom::fill(&mut nonce).unwrap();
        let public = public_key(&key);
        let mut hello = json!({"type":"hello","v":1,"fs":1,"clientKey":B64.encode(public),"nonce":B64.encode(nonce)});
        if web {
            hello["web"] = json!(1)
        }
        socket.send(Message::text(hello.to_string())).await.unwrap();
        let frame = socket.next().await.unwrap().unwrap();
        let ready: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        assert_eq!(ready["serverKey"], identity.public_key());
        let raw = |name: &str| B64.decode(ready[name].as_str().unwrap()).unwrap();
        let cipher = RelayCipher::new_fs_client(&key, &public, &raw("serverKey"), &raw("ephemeralKey"), &nonce, &raw("nonce")).unwrap();
        (Self { socket, cipher }, ready["nonce"].as_str().unwrap().to_owned(), B64.encode(public))
    }
    async fn send(&mut self, data: Value) {
        let frame = self.cipher.seal(data.to_string().as_bytes()).unwrap();
        self.socket.send(Message::binary(frame)).await.unwrap();
    }
    /// The next frame whatever it is.
    async fn frame(&mut self) -> Value {
        loop {
            if let Message::Binary(frame) = self.socket.next().await.unwrap().unwrap() {
                return serde_json::from_slice(&self.cipher.open(&frame).unwrap()).unwrap();
            }
        }
    }
    async fn receive(&mut self) -> Value {
        loop {
            let next = self.socket.next().await.unwrap().unwrap();
            if let Message::Binary(frame) = next {
                let answer: Value = serde_json::from_slice(&self.cipher.open(&frame).unwrap()).unwrap();
                if !matches!(answer["type"].as_str(), Some("auth_pending" | "notify" | "ping")) {
                    return answer;
                }
            }
        }
    }
    async fn get(&mut self, path: &str) -> Value {
        self.send(json!({"id":"read","method":"GET","path":path})).await;
        self.receive().await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn web_off_closes_just_the_browser_and_keeps_both_original_sockets() {
    tokio::time::timeout(Duration::from_secs(30), async {
        let desk = World::new("web-switch");
        desk.desk.set_sessions(vec![pane("local", "w")]);
        let relay = PairingRelay::start().await;
        let dir = desk.temp.path();
        let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(dir.into())), true).unwrap());
        let shared = make_host(MakeHost::default()).await;
        shared.host.set_relay(true);
        shared.host.start(&[shared.shared.id().into()], 0).await.unwrap();
        let sharing = shared.host.clone();
        let router = DesktopRouter::new(Arc::new(desk.router.clone()), Arc::new(move || Some(sharing.clone())));
        let options = RelayOptions { watches_network: false, approver: Some(allow_all(Arc::default())), ..RelayOptions::default() };
        let host = RelayHost::with_options(
            identity.clone(),
            MobileRemoteSettings::default(),
            Arc::new(router),
            fake::platform(dir, Os::Windows),
            options,
        );
        let access = Arc::new(Access::open(dir.join("web.json"), &identity.server_id()).unwrap());
        host.install_web(Service { access: access.clone(), router: desk.router.clone(), approve: Arc::new(|_| Box::pin(async { true })) });
        host.apply(MobileRemoteSettings { enabled: true, relay_url: Some(relay.url.clone()), ..Default::default() }).await.unwrap();
        host.set_desktops(true).await.unwrap();
        until(|| relay.host_attached(), 5000, "local relay").await;
        let link = PairingLink::parse(&host.desktop_pairing_url()).unwrap();
        let computer = RelayClient::start(
            link.endpoint,
            Credential::PairingKey { client_id: new_client_id(), key: link.pairing_key },
            "laptop",
            Arc::new(DirectProxy),
            ClientTimings::default(),
            None,
        );
        computer.ready(WAIT).await.unwrap();
        let key = url::Url::parse(&host.pairing_url()).unwrap().query_pairs().find(|(k, _)| k == "key").unwrap().1.into_owned();
        let mut phone =
            Peer::open(&relay, &identity, false, json!({"type":"auth","pairingKey":key,"clientId":new_client_id(),"clientName":"Phone"}))
                .await;
        assert_eq!(phone.get("/m1/state").await["status"], 200);
        assert_eq!(computer.request("GET", "/v2/info", None, WAIT).await.unwrap().status, 200);
        let initial = host.connection_ids();
        assert_eq!(initial.len(), 2);
        host.set_web(true).await.unwrap();
        access.set_scope(None, Scope { workspaces: vec!["w".into()], ..Scope::read_only() }).unwrap();
        let code = access.issue().unwrap();
        let mut browser = Peer::open(
            &relay,
            &identity,
            true,
            json!({"type":"auth","role":"web","credentials":{"kind":"pair","name":"test","code":code.as_str()}}),
        )
        .await;
        assert_eq!(browser.get("/m1/state").await["body"]["sessions"][0]["id"], "local");
        assert_eq!(browser.get("/v2/info").await["status"], 404);
        assert_eq!(host.devices().len(), 2);
        assert_eq!(host.connection_ids().len(), 3);
        host.set_web(false).await.unwrap();
        assert_eq!(browser.receive().await["type"], "revoked");
        until(|| host.connection_ids().len() == 2, 5000, "web disconnected").await;
        assert!(initial.iter().all(|id| host.connection_ids().contains(id)));
        assert!(access.browsers().is_empty());
        assert_eq!(phone.get("/m1/state").await["body"]["sessions"][0]["id"], "local");
        assert_eq!(computer.request("GET", "/v2/info", None, WAIT).await.unwrap().status, 200);
        assert_eq!(relay.host_links(), 1);
        computer.close();
        host.dispose().await;
        shared.host.stop().await;
    })
    .await
    .unwrap();
}

/// MC-393 on live sockets: a new browser waits, the phone is told (the computer and the connected browser are not), and only the phone
/// can let it in.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_phone_on_the_line_can_let_a_new_browser_in() {
    tokio::time::timeout(Duration::from_secs(30), async {
        let account = Host::new();
        account.link().await;
        let access = account.access.clone();
        let grants = access.clone();
        let desk = World::with("web-phone-live", |o| o.web_access = Some(Arc::new(move || Some(grants.clone()))));
        let relay = PairingRelay::start().await;
        let shared = make_host(MakeHost::default()).await;
        shared.host.set_relay(true);
        shared.host.start(&[shared.shared.id().into()], 0).await.unwrap();
        let sharing = shared.host.clone();
        let router = DesktopRouter::new(Arc::new(desk.router.clone()), Arc::new(move || Some(sharing.clone())));
        let identity = account.id.clone();
        let host = Arc::new(RelayHost::with_options(
            identity.clone(),
            MobileRemoteSettings::default(),
            Arc::new(router),
            fake::platform(account.temp.path(), Os::Macos),
            RelayOptions { watches_network: false, approver: Some(allow_all(Arc::default())), ..RelayOptions::default() },
        ));
        // The computer allows the one-time browser at once and leaves the one with a key to the phone.
        host.install_web(Service {
            access: access.clone(),
            router: desk.router.clone(),
            approve: Arc::new(|asked| Box::pin(async move { asked.device.is_none() || std::future::pending().await })),
        });
        host.apply(MobileRemoteSettings { enabled: true, relay_url: Some(relay.url.clone()), ..Default::default() }).await.unwrap();
        host.set_desktops(true).await.unwrap();
        until(|| relay.host_attached(), 5000, "local relay").await;
        let everything = Scope { workspaces: vec!["w".into()], read: true, execute: true, respond: true, settings: true, bots: vec![] };
        access.set_scope(None, everything).unwrap();

        // With no phone paired the page is not told of one.
        let ask = async |key: u8| {
            let (mut peer, nonce, client) = Peer::dial(&relay, &identity, true).await;
            let (mut input, device) = account.browser_for(key, 7, "new", &nonce, &client);
            input["kind"] = json!("certificate");
            peer.send(json!({"type":"auth","role":"web","credentials":input})).await;
            let waiting = peer.frame().await;
            assert_eq!(waiting["type"], "auth_pending");
            (peer, device, waiting)
        };
        let (alone, _, waiting) = ask(4).await;
        assert!(waiting.get("phone").is_none(), "{waiting}");
        drop(alone);
        until(|| access.asking().is_none(), 5000, "the browser left").await;

        let link = PairingLink::parse(&host.desktop_pairing_url()).unwrap();
        let computer = RelayClient::start(
            link.endpoint,
            Credential::PairingKey { client_id: new_client_id(), key: link.pairing_key },
            "laptop",
            Arc::new(DirectProxy),
            ClientTimings::default(),
            None,
        );
        computer.ready(WAIT).await.unwrap();
        let key = url::Url::parse(&host.pairing_url()).unwrap().query_pairs().find(|(k, _)| k == "key").unwrap().1.into_owned();
        let phone_auth = json!({"type":"auth","pairingKey":key,"clientId":new_client_id(),"clientName":"Phone"});
        let mut phone = Peer::open(&relay, &identity, false, phone_auth).await;
        let code = access.issue().unwrap();
        let old = json!({"type":"auth","role":"web","credentials":{"kind":"pair","name":"old","code":code.as_str()}});
        let mut browser = Peer::open(&relay, &identity, true, old).await;

        let (mut new, device, waiting) = ask(3).await;
        assert_eq!(waiting["phone"], true);
        until(|| access.asking().is_some(), 5000, "asked").await;
        let id = access.asking().unwrap().id;
        desk.router.changed();
        desk.router.observe();
        let told: Vec<_> = desk.router.take_notifications().into_iter().filter(|(scope, _)| scope == "webApprovals").collect();
        assert_eq!(told.len(), 1);
        host.notify(&told[0].0, told[0].1).await;
        assert_eq!(phone.frame().await["scope"], "webApprovals");
        // Whatever the browser hears next, it is not that somebody waits.
        for verb in ["allow", "deny"] {
            let path = format!("/m1/web-approvals/{id}/{verb}");
            browser.send(json!({"id":"b","method":"POST","path":path,"body":{"actionId":uuid::Uuid::new_v4(),"input":{}}})).await;
            loop {
                let frame = browser.frame().await;
                assert_ne!(frame["scope"], "webApprovals");
                if frame["id"] == "b" {
                    assert!(matches!(frame["status"].as_u64(), Some(400..=404)), "{frame}");
                    break;
                }
            }
            let refused = computer.request("POST", &path, Some(b"{}"), WAIT).await.unwrap();
            // The sharing host's own refusal: its routes know no such path.
            assert!(matches!(refused.status, 400 | 404), "{}", refused.status);
        }
        assert_eq!(browser.get("/m1/web-approvals").await["status"], 404);
        let refused = computer.request("GET", "/m1/web-approvals", None, WAIT).await.unwrap();
        assert!(matches!(refused.status, 400 | 404), "{}", refused.status);
        assert_eq!(access.asking().unwrap().id, id, "still waiting");

        assert_eq!(phone.get("/m1/web-approvals").await["body"]["approvals"][0]["id"], id);
        phone.send(json!({"id":"yes","method":"POST","path":format!("/m1/web-approvals/{id}/allow"),"body":{}})).await;
        assert_eq!(phone.receive().await["status"], 200);
        let auth = new.receive().await;
        assert_eq!((auth["type"].as_str(), auth["id"].as_str()), (Some("auth_ok"), Some(device.as_str())));
        assert_eq!(new.get("/m1/state").await["status"], 200);
        computer.close();
        host.dispose().await;
        shared.host.stop().await;
    })
    .await
    .unwrap();
}
