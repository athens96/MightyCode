//! MC-222: a new link on a relay from before `host-auth` (closes 4401 without `hostToken` in the query) is answered once the host is back
//! on it, though its handshakes take 250 ms, as over a network.
mod support;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use mighty_core::model::MobileRemoteSettings;
use mighty_platform::{BoxFuture, Os, fake};
use mighty_remote::identity::Identity;
use mighty_remote::relay::connection::{MobileDevice, MobileReply, RequestHandler};
use mighty_remote::relay::host::{RelayHost, RelayOptions};
use serde_json::value::RawValue;
use support::fake_host::{temp, until};
use support::fake_relay::FileStore;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

struct Nothing;
impl RequestHandler for Nothing {
    fn handle(&self, _: MobileDevice, _: String, _: String, _: Option<Box<RawValue>>) -> BoxFuture<'static, MobileReply> {
        Box::pin(async { MobileReply::new(404, "{}".into()) })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_key_on_a_relay_from_before_host_auth_answers_once_the_host_is_back() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    // The query of each host socket the relay took.
    let attached: Arc<Mutex<Vec<String>>> = Arc::default();
    let taken = attached.clone();
    let relay = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let taken = taken.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let mut query = String::new();
                #[allow(clippy::result_large_err, reason = "tungstenite callback signature")]
                let callback = |req: &Request, res: Response| {
                    query = req.uri().query().unwrap_or("").to_string();
                    Ok(res)
                };
                let Ok(mut socket) = tokio_tungstenite::accept_hdr_async(stream, callback).await else { return };
                if !query.contains("hostToken=") {
                    let _ = socket.close(Some(CloseFrame { code: CloseCode::from(4401), reason: "missing hostToken".into() })).await;
                } else {
                    taken.lock().unwrap().push(query);
                }
                while let Some(Ok(_)) = socket.next().await {}
            });
        }
    });
    let folder = temp("rotate-legacy");
    let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(folder.clone())), true).unwrap());
    let options = RelayOptions { watches_network: false, ..RelayOptions::default() };
    let platform = fake::platform(&folder, Os::Windows);
    let host = RelayHost::with_options(identity.clone(), MobileRemoteSettings::default(), Arc::new(Nothing), platform, options);
    let settings = MobileRemoteSettings { enabled: true, relay_url: Some(url), direct_enabled: false, ..MobileRemoteSettings::default() };
    host.apply(settings).await.unwrap();
    until(|| !attached.lock().unwrap().is_empty(), 5000, "the host's first link").await;

    let began = Instant::now();
    assert!(host.rotate(None).await.unwrap());
    let name = format!("serverId={}", identity.server_id());
    let there = || attached.lock().unwrap().iter().any(|q| q.contains(&name));
    let (answered, back) = (began.elapsed(), there());
    until(there, 5000, "the host under its new name").await;
    host.dispose().await;
    relay.abort();
    let _ = std::fs::remove_dir_all(folder);
    assert!(back, "rotate answered after {answered:?}, before the host was back on the relay");
}
