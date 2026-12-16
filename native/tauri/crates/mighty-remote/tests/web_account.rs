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
    web::{Access, AccountClient, Admission, Approve, Refusal},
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
    B64.encode(signing(n).verifying_key().to_encoded_point(false).as_bytes())
}
fn sign(n: u8, text: &str) -> String {
    let sig: Signature = signing(n).sign(text.as_bytes());
    B64.encode(sig.to_bytes())
}
const ORIGIN: &str = "https://web.example.org";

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
        let (req, body) = &h.server.0.posts()[0];
        assert_eq!(req.url, format!("{ORIGIN}/api/host/begin"));
        let data: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(data, json!({"serverId":h.id.server_id(),"name":"Computer","platform":platform,"publicKey":h.id.public_key()}));
        let bearer = req.headers.iter().find(|(k, _)| k == "Authorization").unwrap().1.strip_prefix("Bearer ").unwrap();
        assert_ne!(mighty_remote::identity::hash(bearer), h.id.server_id());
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
