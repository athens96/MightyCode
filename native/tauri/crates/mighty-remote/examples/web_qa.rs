//! Private pipe peer for web/qa/loopback.mjs. Both simulated computers use temporary profiles and local relays only.
#[path = "web_qa/fixture.rs"]
mod fixture;
#[path = "../tests/support/mod.rs"]
mod support;

use mighty_composer::pending::SubmitReceipt;
use mighty_core::{
    model::{LogEntry, MobileRemoteSettings},
    permission::ToolPermissionRequest,
};
use mighty_platform::{
    BoxFuture, Os, Result as PlatformResult, fake,
    http::{HttpsRequest, HttpsResponse, HttpsSend},
};
use mighty_remote::{
    identity::Identity,
    phone::desk::ActionAnswer,
    relay::host::{DEFAULT_RELAY, RelayHost, RelayOptions},
    web::{Access, AccountClient, Scope, Service},
};
use serde_json::{Value, json};
use std::{
    io::{IsTerminal, Write},
    sync::Arc,
};
use support::{
    desk::{World, pane},
    fake_host::until,
    fake_relay::FileStore,
    pairing_relay::PairingRelay,
};

const ORIGIN: &str = "https://studio.example.test";

fn send(data: Value) {
    println!("{data}");
    std::io::stdout().flush().unwrap()
}
fn input() -> String {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    line.trim_end().to_owned()
}

// Only this adapter is substituted. The desktop builds the link, authorization and
// revocation requests. The test driver sends them to its own in-memory server.
struct Pipe;
impl HttpsSend for Pipe {
    fn get(&self, _: HttpsRequest, _: usize) -> BoxFuture<'_, PlatformResult<HttpsResponse>> {
        unreachable!("No GET to the account service")
    }
    fn post_json(&self, req: HttpsRequest, body: Vec<u8>, limit: usize) -> BoxFuture<'_, PlatformResult<(HttpsResponse, Option<String>)>> {
        Box::pin(async move {
            let route = req.url.strip_prefix(ORIGIN).unwrap();
            assert!(route.starts_with("/api/host/"));
            send(json!({"route":route,"headers":req.headers,"body":String::from_utf8(body).unwrap()}));
            let line = input();
            assert!(line.len() <= limit);
            let reply: (u16, String) = serde_json::from_str(&line).unwrap();
            Ok((HttpsResponse { status: reply.0, body: reply.1, ..Default::default() }, None))
        })
    }
}

struct Computer {
    account: AccountClient,
    access: Arc<Access>,
    fixture: fixture::Fixture,
    platform: &'static str,
    world: World,
    host: RelayHost,
    _relay: PairingRelay,
}
impl Computer {
    async fn start(os: Os, platform: &'static str) -> (Self, Value) {
        let relay = PairingRelay::start().await;
        let world = World::with("browser-qa", |options| options.platform = platform);
        let mut session = pane("same", "w");
        session.logs = Some(vec![LogEntry::new("opening".into(), "assistant", platform.into(), mighty_core::time::now_o(), None)]);
        world.desk.set_sessions(vec![session]);
        let folder = world.folder();
        let weak = Arc::downgrade(&world.desk);
        {
            let mut callbacks = world.desk.calls();
            callbacks.running.insert("same".into());
            callbacks.permissions.push(ToolPermissionRequest::new("decision", "same", "t", "Read", "{}", "Read test marker"));
            callbacks.action = Some(Arc::new(move |request| {
                assert_eq!(request.action, "web-submit");
                let text = request.body["text"].as_str().unwrap();
                std::fs::write(folder.join("marker"), text).unwrap();
                weak.upgrade().unwrap().update(|snapshot| {
                    let pane = Arc::make_mut(&mut snapshot.sessions_mut()[0]);
                    pane.status = Some("completed".into());
                    pane.logs.as_mut().unwrap().push(LogEntry::new(
                        "reply".into(),
                        "assistant",
                        text.into(),
                        mighty_core::time::now_o(),
                        None,
                    ));
                });
                Ok(ActionAnswer::Receipt(SubmitReceipt::with_ids("started", Some("entry"), Some("run"))))
            }));
        }
        let path = world.temp.path();
        let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(path.into())), true).unwrap());
        let access = Arc::new(Access::open(path.join("browser.json"), &identity.server_id()).unwrap());
        access.set_enabled(true).unwrap();
        access.set_scope(None, Scope { workspaces: vec!["w".into()], execute: true, respond: true, ..Scope::read_only() }).unwrap();
        let host = RelayHost::with_options(
            identity.clone(),
            MobileRemoteSettings::default(),
            Arc::new(world.router.clone()),
            fake::platform(path, os),
            RelayOptions { watches_network: false, ..RelayOptions::default() },
        );
        host.install_web(Service { router: world.router.clone(), access: access.clone(), approve: Arc::new(|_| Box::pin(async { true })) });
        host.apply(MobileRemoteSettings { enabled: false, relay_url: Some(relay.url.clone()), ..Default::default() }).await.unwrap();
        until(|| relay.host_attached(), 5000, "loopback").await;
        let code = access.issue().unwrap();
        let setup = json!({"url":relay.url,"invitation":{"web":1,"name":"Studio","serverId":identity.server_id(),
            "platform":platform,"relay":DEFAULT_RELAY,"publicKey":identity.public_key(),"code":code.as_str()}});
        let account = AccountClient::new(identity, access.clone(), Arc::new(Pipe));
        (Self { world, access, fixture: fixture::Fixture::default(), host, account, platform, _relay: relay }, setup)
    }

    fn counts(&self) -> Value {
        let calls = self.world.desk.calls();
        json!({"actions":calls.actions.len(),"answers":calls.answered.len(),"marker":self.world.folder().join("marker").exists()})
    }
}

#[tokio::main(worker_threads = 4)]
async fn main() {
    let stdin = std::io::stdin();
    assert!(!stdin.is_terminal() && !std::io::stdout().is_terminal(), "Use the loopback test driver");
    if input() != "loopback-qa" {
        return;
    }
    let (mac, a) = Computer::start(Os::Macos, "darwin").await;
    let (pc, b) = Computer::start(Os::Windows, "win32").await;
    send(json!([a, b]));
    loop {
        let command = input();
        // `fixture {…}`: what the named computer has from now on; answered with what the browser asked of it since the last one.
        if let Some(data) = command.strip_prefix("fixture ") {
            let data: Value = serde_json::from_str(data).unwrap();
            let computer = if data["computer"] == "win32" { &pc } else { &mac };
            send(computer.fixture.apply(&computer.world, &computer.access, &data));
            computer.host.close_revoked_browsers();
            continue;
        }
        let computer = if command.ends_with("-pc") { &pc } else { &mac };
        let account = &computer.account;
        match command.as_str() {
            "begin" | "begin-pc" => {
                account.begin(ORIGIN, "Studio", computer.platform).await.unwrap();
                send(json!({"code":account.code().unwrap().1, "fingerprint":account.fingerprint()}))
            }
            "poll" | "poll-pc" => send(json!({"linked":account.poll().await.unwrap()})),
            "sync" | "sync-pc" => {
                account.sync().await.unwrap();
                computer.host.close_revoked_browsers();
                send(json!({"synced":true}))
            }
            "unlink" | "unlink-pc" => {
                account.unlink().await.unwrap();
                send(json!({"unlinked":account.linked().is_none()}))
            }
            "counts" => send(json!([mac.counts(), pc.counts()])),
            "off" => {
                pc.host.set_web(false).await.unwrap();
                send(json!({"off":true}))
            }
            _ => break,
        }
    }
    pc.host.dispose().await;
    mac.host.dispose().await;
}
