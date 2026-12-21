//! The platform JSON transport, real P-256 signatures, device leases and an on-disk profile.
mod support;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use mighty_platform::{
    BoxFuture, Result as PlatformResult,
    fake::RecordingHttps,
    http::{HttpsRequest, HttpsResponse, HttpsSend},
};
use mighty_remote::{
    identity::Identity,
    web::{Access, AccountClient, Admission, Approval, Approve, Refusal, link_pictures},
};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use support::{desk::Temp, fake_relay::FileStore};

#[derive(Default)]
struct Http(RecordingHttps);
impl HttpsSend for Http {
    fn get(&self, req: HttpsRequest, limit: usize) -> BoxFuture<'_, PlatformResult<HttpsResponse>> {
        self.0.get(req, limit)
    }
    fn post_json(&self, req: HttpsRequest, body: Vec<u8>, limit: usize) -> BoxFuture<'_, PlatformResult<(HttpsResponse, Option<String>)>> {
        Box::pin(async move { self.0.post(req, body, limit).await.map(|response| (response, None)) })
    }
}
impl Http {
    fn respond(&self, status: u16, body: Value) {
        self.0.answer(HttpsResponse { status, body: body.to_string(), ..Default::default() });
    }
}
fn signing(n: u8) -> SigningKey {
    SigningKey::from_bytes((&[n; 32]).into()).unwrap()
}
fn point(n: u8) -> String {
    B64.encode(signing(n).verifying_key().to_sec1_point(false).as_bytes())
}
fn sign(n: u8, text: &str) -> String {
    let sig: Signature = signing(n).sign(text.as_bytes());
    B64.encode(sig.to_bytes())
}
const ORIGIN: &str = "https://web.example.org";
const NONCE: &str = "1800000120.AAAAAAAAAAAAAAAAAAAAAA.BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
/// The account server's challenge key in these checks.
fn exchange() -> x25519_dalek::StaticSecret {
    x25519_dalek::StaticSecret::from([5u8; 32])
}
/// What the account server checks in `host/begin` (auth/src/devices/proof.rs): the proof is made with the key the body lists,
/// for this service, this bearer and this nonce.
fn proven(body: &Value, bearer: &str) -> bool {
    let listed: [u8; 32] =
        base64::engine::general_purpose::STANDARD.decode(body["publicKey"].as_str().unwrap()).unwrap().try_into().unwrap();
    let shared = exchange().diffie_hellman(&x25519_dalek::PublicKey::from(listed));
    let secret_hash = B64.encode(Sha256::digest(bearer.as_bytes()));
    let info = [
        "mighty-account-host-proof-v1",
        ORIGIN,
        body["serverId"].as_str().unwrap(),
        body["publicKey"].as_str().unwrap(),
        &secret_hash,
        body["nonce"].as_str().unwrap(),
    ]
    .join("\n");
    let mut proof = [0u8; 32];
    hkdf::Hkdf::<Sha256>::new(None, shared.as_bytes()).expand(info.as_bytes(), &mut proof).unwrap();
    body["proof"] == B64.encode(proof)
}

struct Host {
    temp: Temp,
    id: Arc<Identity>,
    access: Arc<Access>,
    server: Arc<Http>,
    client: AccountClient,
}
impl Host {
    fn new() -> Self {
        let temp = Temp::new("web-account");
        let id = Arc::new(Identity::load_or_create(Arc::new(FileStore(temp.path().to_owned())), true).unwrap());
        let access = Arc::new(Access::open(temp.path().join("web.json"), &id.server_id()).unwrap());
        access.set_enabled(true).unwrap();
        let server = Arc::new(Http::default());
        let client = AccountClient::new(id.clone(), access.clone(), server.clone());
        Self { temp, id, access, server, client }
    }
    fn sync(&self) -> Value {
        json!({"account":B64.encode([8;32]),"issuer":point(1),"devices":[],"sessions":[]})
    }
    async fn begin(&self, platform: &str) {
        self.server.respond(200, json!({"nonce":NONCE,"key":B64.encode(x25519_dalek::PublicKey::from(&exchange()))}));
        self.server.respond(200, json!({"issuer":point(1),"attempt":B64.encode([9;32]),"code":"ABCDEF012345"}));
        self.client.begin(ORIGIN, "Computer", platform).await.unwrap();
        assert_eq!(self.client.code(), Some((ORIGIN.into(), "ABCDEF012345".into())));
    }
    async fn link(&self) {
        self.begin("darwin").await;
        self.server.respond(200, self.sync());
        assert!(self.client.poll().await.unwrap());
    }
    fn claims(&self) -> Value {
        let now = chrono::Utc::now().timestamp();
        let device = B64.encode(Sha256::digest(B64.decode(point(2)).unwrap()));
        json!({"v":1,"serverId":self.id.server_id(),"key":point(2),"account":B64.encode([8;32]),
            "device":device,"session":B64.encode([7;32]),"iat":now,"exp":now+43200})
    }
    fn credential(&self, claims: Value, issuer: u8, device: u8) -> Value {
        let payload = B64.encode(claims.to_string());
        let signature = sign(issuer, &format!("mighty-web-cert-v1.{payload}"));
        let cert = format!("{payload}.{signature}");
        let proof = sign(device, &format!("mighty-web-proof-v1\n{}\nnonce\nclient\n{cert}", self.id.server_id()));
        json!({"certificate":cert,"proof":proof,"name":"Browser"})
    }
    /// A browser with key `n` in session `session`, naming itself `name`: the device id is what the host derives from the key.
    fn browser(&self, n: u8, session: u8, name: &str) -> (Value, String) {
        let mut claims = self.claims();
        let device = B64.encode(Sha256::digest(B64.decode(point(n)).unwrap()));
        claims["key"] = json!(point(n));
        claims["device"] = json!(device);
        claims["session"] = json!(B64.encode([session; 32]));
        let mut input = self.credential(claims, 1, n);
        input["name"] = json!(name);
        (input, device)
    }
    fn pending(&self, input: &Value) -> mighty_remote::web::Pending {
        let Admission::Pending(pending) = self.access.certificate(input, "nonce", "client").unwrap() else { panic!("asked before") };
        pending
    }
}

/// The prompts the person here saw, in order, with the virtual time each opened and closed and how many were open at once.
#[derive(Default)]
struct Person {
    seen: std::sync::Mutex<Vec<(Approval, tokio::time::Instant)>>,
    closed: std::sync::Mutex<Vec<tokio::time::Instant>>,
    open: std::sync::atomic::AtomicUsize,
    most: std::sync::atomic::AtomicUsize,
}
impl Person {
    /// Answers each prompt after `think`, allowing only `allow` (by device id; `None` allows every one).
    fn asks(self: &Arc<Self>, think: std::time::Duration, allow: Option<String>) -> Approve {
        let person = self.clone();
        Arc::new(move |approval: Approval| {
            let (person, allow) = (person.clone(), allow.clone());
            Box::pin(async move {
                use std::sync::atomic::Ordering::SeqCst;
                let yes = allow.is_none_or(|device| approval.device.as_deref() == Some(device.as_str()));
                person.seen.lock().unwrap().push((approval, tokio::time::Instant::now()));
                let now_open = person.open.fetch_add(1, SeqCst) + 1;
                person.most.fetch_max(now_open, SeqCst);
                tokio::time::sleep(think).await;
                person.open.fetch_sub(1, SeqCst);
                person.closed.lock().unwrap().push(tokio::time::Instant::now());
                yes
            })
        })
    }
}

/// MC-511 S3 / MC-513: a second browser on the account copies the owner's name ("Web · " + the first 6 characters of its device id,
/// as the web names itself). The prompts open one after the other, and each carries the device id this computer derived from the
/// browser's own key, so the pictures differ; the owner's "Allow" is no longer thrown away when the other is let in.
#[tokio::test(start_paused = true)]
async fn two_browsers_with_one_name_are_asked_one_at_a_time_each_by_its_own_key() {
    let h = Host::new();
    h.link().await;
    let (_, owner_device) = h.browser(2, 7, "x");
    let shown = format!("Web · {}", &owner_device[..6]);
    let (owner_input, _) = h.browser(2, 7, &shown);
    let (other_input, other_device) = h.browser(3, 11, &shown);
    assert_ne!(owner_device, other_device);
    let (owner, other) = (h.pending(&owner_input), h.pending(&other_input));
    let person = Arc::new(Person::default());
    let ask = person.asks(std::time::Duration::from_secs(5), None);
    let (a, b) = tokio::join!(h.access.approve(owner, &ask), h.access.approve(other, &ask));
    assert_eq!(person.most.load(std::sync::atomic::Ordering::SeqCst), 1, "one prompt at a time");
    let seen = person.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].0.name, seen[1].0.name, "the names are the same");
    assert_eq!(seen[0].0.device.as_deref(), Some(owner_device.as_str()), "first come, first asked");
    assert_eq!(seen[1].0.device.as_deref(), Some(other_device.as_str()));
    assert_ne!(link_pictures(&owner_device).unwrap(), link_pictures(&other_device).unwrap(), "the pictures tell them apart");
    assert!(seen[1].1 >= person.closed.lock().unwrap()[0], "the second prompt opens once the first is answered");
    // Both were allowed, and neither answer was thrown away.
    let (a, b) = (a.unwrap().0, b.unwrap().0);
    assert_eq!((a.id.as_str(), b.id.as_str()), (owner_device.as_str(), other_device.as_str()));
    assert!(h.access.valid(&a) && h.access.valid(&b));
}

/// The person compares the pictures and refuses the browser that only copied the name.
#[tokio::test(start_paused = true)]
async fn the_person_refuses_the_browser_whose_pictures_differ() {
    let h = Host::new();
    h.link().await;
    let (owner_input, owner_device) = h.browser(2, 7, "Web · same");
    let (other_input, _) = h.browser(3, 11, "Web · same");
    let (owner, other) = (h.pending(&owner_input), h.pending(&other_input));
    let person = Arc::new(Person::default());
    let ask = person.asks(std::time::Duration::from_secs(2), Some(owner_device.clone()));
    let (a, b) = tokio::join!(h.access.approve(other, &ask), h.access.approve(owner, &ask));
    assert_eq!(a.err(), Some(Refusal::Denied));
    assert_eq!(b.unwrap().0.id, owner_device);
    assert_eq!(h.access.browsers().len(), 1);
}

/// Waiting in line counts toward the browser's 60 s (it gives up at 65 s after `auth_pending`). A browser whose turn comes with less
/// than 10 s left is told `timeout` without a prompt; one whose turn comes earlier is asked for the time it has left.
#[tokio::test(start_paused = true)]
async fn a_browser_waiting_in_line_is_asked_for_the_time_it_has_left() {
    let h = Host::new();
    h.link().await;
    let (first_input, _) = h.browser(2, 7, "first");
    let (late_input, _) = h.browser(3, 11, "late");
    let person = Arc::new(Person::default());
    let slow = person.asks(std::time::Duration::from_secs(55), None);
    let start = tokio::time::Instant::now();
    let (a, b) = tokio::join!(h.access.approve(h.pending(&first_input), &slow), h.access.approve(h.pending(&late_input), &slow));
    assert!(a.is_ok());
    assert_eq!(b.err(), Some(Refusal::Timeout));
    assert_eq!(person.seen.lock().unwrap().len(), 1, "no prompt that would close at once");
    assert!(start.elapsed() <= std::time::Duration::from_secs(60));
    // It tries again and is asked.
    let (late_again, _) = h.browser(3, 12, "late");
    let quick = person.asks(std::time::Duration::from_secs(1), None);
    let (c, d) = tokio::join!(h.access.approve(h.pending(&late_again), &quick), async {
        let (third, _) = h.browser(4, 13, "third");
        let pending = h.pending(&third);
        // Never answered: it waits one turn, then has 59 s at its prompt and runs out of time.
        let never: Approve = Arc::new(|_| Box::pin(std::future::pending()));
        let began = tokio::time::Instant::now();
        let result = h.access.approve(pending, &never).await;
        (result, began.elapsed())
    });
    assert!(c.is_ok());
    assert_eq!(d.0.err(), Some(Refusal::Timeout));
    assert_eq!(d.1, std::time::Duration::from_secs(60));
}

/// Two tabs of one browser share its key. Once the person allows the first, the second is let in without a second prompt.
#[tokio::test(start_paused = true)]
async fn a_second_tab_of_an_allowed_browser_is_not_asked_again() {
    let h = Host::new();
    h.link().await;
    let (one, device) = h.browser(2, 7, "tab");
    let (two, _) = h.browser(2, 8, "tab");
    let (first, second) = (h.pending(&one), h.pending(&two));
    let person = Arc::new(Person::default());
    let ask = person.asks(std::time::Duration::from_secs(3), None);
    let (a, b) = tokio::join!(h.access.approve(first, &ask), h.access.approve(second, &ask));
    assert_eq!(person.seen.lock().unwrap().len(), 1);
    let (a, b) = (a.unwrap().0, b.unwrap().0);
    assert_eq!((a.id.as_str(), b.id.as_str()), (device.as_str(), device.as_str()));
    assert!(h.access.valid(&a) && h.access.valid(&b));
}

#[tokio::test]
async fn link_requires_an_https_origin_and_the_pinned_issuer_even_after_a_lost_poll() {
    for platform in ["darwin", "win32"] {
        let h = Host::new();
        for invalid in ["http://bad.example", "https://user@web.example.org", "https://web.example.org/path", "https://web.example.org?"] {
            assert_eq!(h.client.begin(invalid, "computer", platform).await, Err(Refusal::Invalid));
        }
        assert!(h.server.0.posts().is_empty());
        h.begin(platform).await;
        let posts = h.server.0.posts();
        assert_eq!(posts[0].0.url, format!("{ORIGIN}/api/host/challenge"));
        assert_eq!(serde_json::from_slice::<Value>(&posts[0].1).unwrap(), json!({}));
        let (req, body) = &posts[1];
        assert_eq!(req.url, format!("{ORIGIN}/api/host/begin"));
        let mut data: Value = serde_json::from_slice(body).unwrap();
        let bearer = req.headers.iter().find(|(k, _)| k == "Authorization").unwrap().1.strip_prefix("Bearer ").unwrap();
        assert_eq!(posts[0].0.headers, req.headers);
        assert_ne!(mighty_remote::identity::hash(bearer), h.id.server_id());
        // MC-469: the begin proves this computer holds the key it lists; a copy of its serverId and key cannot.
        assert!(proven(&data, bearer));
        let mut copied = data.clone();
        copied["publicKey"] = json!(Host::new().id.public_key());
        assert!(!proven(&copied, bearer));
        assert!(!proven(&data, &format!("{bearer}x")));
        data.as_object_mut().unwrap().remove("proof");
        assert_eq!(
            data,
            json!({"serverId":h.id.server_id(),"name":"Computer","platform":platform,"publicKey":h.id.public_key(),"nonce":NONCE,"short":true})
        );
        h.server.respond(200, json!({"pending":true}));
        assert!(!h.client.poll().await.unwrap());
        h.server.respond(404, json!({}));
        h.server.respond(200, h.sync());
        assert!(h.client.poll().await.unwrap());
        assert_eq!(h.client.linked(), Some((ORIGIN.into(), false)));
        assert!(h.client.code().is_none());
        let mut changed = h.sync();
        changed["issuer"] = json!(point(3));
        h.server.respond(200, changed);
        assert_eq!(h.client.sync().await, Err(Refusal::KeyChanged));
        assert!(matches!(h.access.certificate(&h.credential(h.claims(), 1, 2), "nonce", "client"), Err(Refusal::KeyChanged)));
        h.server.respond(200, json!({"ok":true}));
        h.client.unlink().await.unwrap();
        assert!(h.client.linked().is_none());
        h.link().await;
    }
}

#[tokio::test]
async fn browser_must_prove_its_own_key_account_expiry_and_target_for_every_connection() {
    let h = Host::new();
    h.link().await;
    let check = |input: &Value| h.access.certificate(input, "nonce", "client");
    assert!(matches!(check(&h.credential(h.claims(), 3, 2)), Err(Refusal::Invalid)));
    assert!(matches!(check(&h.credential(h.claims(), 1, 3)), Err(Refusal::Invalid)));
    for (key, value) in [
        ("account", json!(B64.encode([2; 32]))),
        ("device", json!(B64.encode([2; 32]))),
        ("serverId", json!("other")),
        ("iat", json!(1)),
        ("exp", json!(1)),
        ("v", json!(2)),
    ] {
        let mut claims = h.claims();
        claims[key] = value;
        assert!(check(&h.credential(claims, 1, 2)).is_err(), "{key}");
    }
    let input = h.credential(h.claims(), 1, 2);
    assert!(h.access.certificate(&input, "other", "client").is_err());
    assert!(h.access.certificate(&input, "nonce", "other").is_err());
    let Admission::Pending(request) = check(&input).unwrap() else { panic!() };
    let yes: Approve = Arc::new(|_| Box::pin(async { true }));
    let (lease, token) = h.access.approve(request, &yes).await.unwrap();
    assert!(token.is_none());
    assert!(h.access.valid(&lease));
    assert!(matches!(check(&input), Ok(Admission::Ready(_))));
    let saved = Access::open(h.temp.path().join("web.json"), &h.id.server_id()).unwrap();
    assert!(matches!(saved.certificate(&input, "nonce", "client"), Ok(Admission::Ready(_))));
    assert_eq!(h.client.sync().await, Err(Refusal::Timeout));
    assert!(h.access.valid(&lease));
    let mut expired = lease.clone();
    expired.expires = 0;
    assert!(!h.access.valid(&expired));
    let mut update = h.sync();
    update["sessions"] = json!([h.claims()["session"]]);
    h.server.respond(200, update.clone());
    h.client.sync().await.unwrap();
    assert!(!h.access.valid(&lease));
    assert!(check(&input).is_err());
    let mut fresh = h.claims();
    fresh["session"] = json!(B64.encode([10; 32]));
    let login = h.credential(fresh, 1, 2);
    assert!(matches!(check(&login), Ok(Admission::Ready(_))));
    update["devices"] = json!([lease.id]);
    h.server.respond(200, update);
    h.client.sync().await.unwrap();
    assert!(h.access.browsers().is_empty());
    assert!(check(&login).is_err());
    h.server.respond(401, json!({}));
    assert_eq!(h.client.sync().await, Err(Refusal::Revoked));
    assert!(h.client.linked().is_none());
}
