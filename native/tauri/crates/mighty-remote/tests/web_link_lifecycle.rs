//! Race the account's response with the local off switch. Only temporary test keys cross this port.
mod support;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use mighty_platform::{
    BoxFuture, Result as PlatformResult,
    http::{HttpsRequest, HttpsResponse, HttpsSend},
};
use mighty_remote::{
    identity::Identity,
    web::{Access, AccountClient, Refusal},
};
use p256::ecdsa::SigningKey;
use serde_json::json;
use std::sync::Arc;
use support::{desk::Temp, fake_relay::FileStore};

struct Replies {
    access: Arc<Access>,
    race: bool,
}
fn issuer(n: u8) -> String {
    let key = SigningKey::from_bytes((&[n; 32]).into()).unwrap();
    B64.encode(key.verifying_key().to_sec1_point(false).as_bytes())
}
impl HttpsSend for Replies {
    fn get(&self, _: HttpsRequest, _: usize) -> BoxFuture<'_, PlatformResult<HttpsResponse>> {
        unreachable!()
    }
    fn post_json(&self, req: HttpsRequest, _: Vec<u8>, _: usize) -> BoxFuture<'_, PlatformResult<(HttpsResponse, Option<String>)>> {
        Box::pin(async move {
            let reply = if req.url.ends_with("/challenge") {
                json!({"nonce":"1800000120.AAAAAAAAAAAAAAAAAAAAAA.BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB","key":B64.encode([9;32])})
            } else if req.url.ends_with("/begin") {
                json!({"issuer":issuer(1),"attempt":B64.encode([7;32]),"code":"123456ABCDEF"})
            } else {
                assert!(req.url.ends_with("/poll"));
                if self.race {
                    self.access.set_enabled(false).unwrap();
                    self.access.set_enabled(true).unwrap();
                }
                json!({"issuer":issuer(if self.race{1}else{2}),"account":B64.encode([4;32])})
            };
            Ok((HttpsResponse { status: 200, body: reply.to_string(), ..Default::default() }, None))
        })
    }
}
#[tokio::test]
async fn turning_web_off_or_a_changed_issuer_cancels_the_outstanding_link() {
    for race in [true, false] {
        let profile = Temp::new("web-code");
        let identity = Arc::new(Identity::load_or_create(Arc::new(FileStore(profile.path().to_owned())), true).unwrap());
        let access = Arc::new(Access::open(profile.path().join("web.json"), &identity.server_id()).unwrap());
        access.set_enabled(true).unwrap();
        let client = AccountClient::new(identity, access.clone(), Arc::new(Replies { access: access.clone(), race }));
        client.begin("https://studio.example.test", "Computer", "win32").await.unwrap();
        assert!(client.code().is_some());
        assert_eq!(client.poll().await, Err(if race { Refusal::Revoked } else { Refusal::KeyChanged }));
        assert_eq!(client.link_error(), (!race).then_some(Refusal::KeyChanged));
        assert!(client.code().is_none());
        assert!(!client.awaiting_answer());
        assert_eq!(client.poll().await, Err(Refusal::Revoked));
        assert!(client.linked().is_none());
        client.begin("https://studio.example.test", "Computer", "win32").await.unwrap();
        assert!(client.link_error().is_none());
        access.set_enabled(false).unwrap();
        access.set_enabled(true).unwrap();
        assert!(!client.awaiting_answer());
    }
}
