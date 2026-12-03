//! MC-220: a new key (`RelayHost::rotate`) answers once the host is back on the relay under its new name, so a computer that pairs
//! with the new link at once finds the host (it was "offline" on a busy machine while the link still dialled); a relay that cannot be
//! reached delays the answer only a bounded while.

mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mighty_core::model::MobileRemoteSettings;
use mighty_platform::{BoxFuture, Os, fake};
use mighty_remote::identity::Identity;
use mighty_remote::relay::client::{ClientTimings, Credential, PairingLink, RelayClient, new_client_id};
use mighty_remote::relay::connection::{MobileDevice, MobileReply, RequestHandler};
use mighty_remote::relay::host::{RelayHost, RelayOptions};
use mighty_remote::remote::paired::DirectProxy;
use serde_json::value::RawValue;
use support::fake_host::{temp, until};
use support::fake_relay::FileStore;
use support::pairing_relay::PairingRelay;

struct Nothing;

impl RequestHandler for Nothing {
    fn handle(
        &self,
        _device: MobileDevice,
        _method: String,
        _path: String,
        _body: Option<Box<RawValue>>,
    ) -> BoxFuture<'static, MobileReply> {
        Box::pin(async { MobileReply::new(404, "{}".into()) })
    }
}

fn host_in(folder: &Path) -> (Arc<Identity>, RelayHost) {
    let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(folder.to_path_buf())), true).unwrap());
    let options = RelayOptions {
        approver: Some(support::fake_relay::allow_all(Arc::default())),
        host_name: "studio-pc".into(),
        watches_network: false,
        ..RelayOptions::default()
    };
    let host = RelayHost::with_options(
        identity.clone(),
        MobileRemoteSettings::default(),
        Arc::new(Nothing),
        fake::platform(folder, Os::Windows),
        options,
    );
    (identity, host)
}

fn settings(relay: &str) -> MobileRemoteSettings {
    MobileRemoteSettings { enabled: true, relay_url: Some(relay.into()), direct_enabled: false, ..MobileRemoteSettings::default() }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_key_answers_once_the_host_is_back_under_its_new_name() {
    let relay = PairingRelay::start().await;
    let folder = temp("rotate-settles");
    let (identity, host) = host_in(&folder);
    host.apply(settings(&relay.url)).await.unwrap();
    host.set_desktops(true).await.unwrap();
    until(|| relay.host_attached() && host.status().connected, 5000, "the host's link").await;

    let old = identity.server_id();
    assert!(host.rotate(None).await.unwrap());
    assert_ne!(identity.server_id(), old);
    assert!(host.status().connected, "back on the relay as rotate answers: {:?}", host.status());

    // A computer pairs with the new link at once.
    let fresh = PairingLink::parse(&host.desktop_pairing_url()).unwrap();
    assert_eq!(fresh.endpoint.server_id, identity.server_id());
    let timings =
        ClientTimings { backoff_min: Duration::from_millis(100), backoff_max: Duration::from_millis(400), ..ClientTimings::default() };
    let client = RelayClient::start(
        fresh.endpoint.clone(),
        Credential::PairingKey { client_id: new_client_id(), key: fresh.pairing_key.clone() },
        "laptop",
        Arc::new(DirectProxy),
        timings,
        None,
    );
    client.ready(Duration::from_secs(10)).await.expect("the host answers under its new name");
    client.close();
    host.dispose().await;
    let _ = std::fs::remove_dir_all(folder);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_out_of_reach_delays_a_new_key_only_a_bounded_while() {
    // A port nobody listens on: the link keeps dialling.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}", closed.local_addr().unwrap());
    drop(closed);
    let folder = temp("rotate-unreachable");
    let (identity, host) = host_in(&folder);
    host.apply(settings(&url)).await.unwrap();
    let old = identity.server_id();
    let started = Instant::now();
    assert!(host.rotate(None).await.unwrap());
    let took = started.elapsed();
    assert!(took < Duration::from_secs(8), "{took:?}");
    assert_ne!(identity.server_id(), old, "the new key is made all the same");
    assert!(!host.status().connected);
    host.dispose().await;
    let _ = std::fs::remove_dir_all(folder);
}
