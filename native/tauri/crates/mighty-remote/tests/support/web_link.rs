//! A computer linked to an account service that answers from a list, and the browsers of that account with real keys and certificates.
use super::{desk::Temp, fake_relay::FileStore};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use mighty_platform::{
    BoxFuture, Result as PlatformResult,
    fake::RecordingHttps,
    http::{HttpsRequest, HttpsResponse, HttpsSend},
};
use mighty_remote::{
    identity::Identity,
    web::{Access, AccountClient, Admission, Pending},
};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[derive(Default)]
pub struct Http(pub RecordingHttps);
impl HttpsSend for Http {
    fn get(&self, req: HttpsRequest, limit: usize) -> BoxFuture<'_, PlatformResult<HttpsResponse>> {
        self.0.get(req, limit)
    }
    fn post_json(&self, req: HttpsRequest, body: Vec<u8>, limit: usize) -> BoxFuture<'_, PlatformResult<(HttpsResponse, Option<String>)>> {
        Box::pin(async move { self.0.post(req, body, limit).await.map(|response| (response, None)) })
    }
}
impl Http {
    pub fn respond(&self, status: u16, body: Value) {
        self.0.answer(HttpsResponse { status, body: body.to_string(), ..Default::default() });
    }
}
pub fn signing(n: u8) -> SigningKey {
    SigningKey::from_bytes((&[n; 32]).into()).unwrap()
}
pub fn point(n: u8) -> String {
    B64.encode(signing(n).verifying_key().to_sec1_point(false).as_bytes())
}
pub fn sign(n: u8, text: &str) -> String {
    let sig: Signature = signing(n).sign(text.as_bytes());
    B64.encode(sig.to_bytes())
}
pub const ORIGIN: &str = "https://web.example.org";
pub const NONCE: &str = "1800000120.AAAAAAAAAAAAAAAAAAAAAA.BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
/// The account server's challenge key in these checks.
pub fn exchange() -> x25519_dalek::StaticSecret {
    x25519_dalek::StaticSecret::from([5u8; 32])
}
/// What the account server checks in `host/begin` (auth/src/devices/proof.rs): the proof is made with the key the body lists,
/// for this service, this bearer and this nonce.
pub fn proven(body: &Value, bearer: &str) -> bool {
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

pub struct Host {
    pub temp: Temp,
    pub id: Arc<Identity>,
    pub access: Arc<Access>,
    pub server: Arc<Http>,
    pub client: AccountClient,
}
impl Host {
    pub fn new() -> Self {
        let temp = Temp::new("web-account");
        let id = Arc::new(Identity::load_or_create(Arc::new(FileStore(temp.path().to_owned())), true).unwrap());
        let access = Arc::new(Access::open(temp.path().join("web.json"), &id.server_id()).unwrap());
        access.set_enabled(true).unwrap();
        let server = Arc::new(Http::default());
        let client = AccountClient::new(id.clone(), access.clone(), server.clone());
        Self { temp, id, access, server, client }
    }
    pub fn sync(&self) -> Value {
        json!({"account":B64.encode([8;32]),"issuer":point(1),"devices":[],"sessions":[]})
    }
    pub async fn begin(&self, platform: &str) {
        self.server.respond(200, json!({"nonce":NONCE,"key":B64.encode(x25519_dalek::PublicKey::from(&exchange()))}));
        self.server.respond(200, json!({"issuer":point(1),"attempt":B64.encode([9;32]),"code":"ABCDEF012345"}));
        self.client.begin(ORIGIN, "Computer", platform).await.unwrap();
        assert_eq!(self.client.code(), Some((ORIGIN.into(), "ABCDEF012345".into())));
    }
    pub async fn link(&self) {
        self.begin("darwin").await;
        self.server.respond(200, self.sync());
        assert!(self.client.poll().await.unwrap());
    }
    pub fn claims(&self) -> Value {
        let now = chrono::Utc::now().timestamp();
        let device = B64.encode(Sha256::digest(B64.decode(point(2)).unwrap()));
        json!({"v":1,"serverId":self.id.server_id(),"key":point(2),"account":B64.encode([8;32]),
            "device":device,"session":B64.encode([7;32]),"iat":now,"exp":now+43200})
    }
    pub fn credential(&self, claims: Value, issuer: u8, device: u8) -> Value {
        self.credential_for(claims, issuer, device, "nonce", "client")
    }
    /// The credential for one handshake: its proof covers the host's nonce and the browser's key of it.
    pub fn credential_for(&self, claims: Value, issuer: u8, device: u8, nonce: &str, client: &str) -> Value {
        let payload = B64.encode(claims.to_string());
        let signature = sign(issuer, &format!("mighty-web-cert-v1.{payload}"));
        let cert = format!("{payload}.{signature}");
        let proof = sign(device, &format!("mighty-web-proof-v1\n{}\n{nonce}\n{client}\n{cert}", self.id.server_id()));
        json!({"certificate":cert,"proof":proof,"name":"Browser"})
    }
    /// A browser with key `n` in session `session`, naming itself `name`: the device id is what the host derives from the key.
    pub fn browser(&self, n: u8, session: u8, name: &str) -> (Value, String) {
        self.browser_for(n, session, name, "nonce", "client")
    }
    pub fn browser_for(&self, n: u8, session: u8, name: &str, nonce: &str, client: &str) -> (Value, String) {
        let mut claims = self.claims();
        let device = B64.encode(Sha256::digest(B64.decode(point(n)).unwrap()));
        claims["key"] = json!(point(n));
        claims["device"] = json!(device);
        claims["session"] = json!(B64.encode([session; 32]));
        let mut input = self.credential_for(claims, 1, n, nonce, client);
        input["name"] = json!(name);
        (input, device)
    }
    pub fn pending(&self, input: &Value) -> Pending {
        let Admission::Pending(pending) = self.access.certificate(input, "nonce", "client").unwrap() else { panic!("asked before") };
        pending
    }
}
