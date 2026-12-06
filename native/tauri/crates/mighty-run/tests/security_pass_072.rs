use std::sync::Arc;

use mighty_platform::BoxFuture;
use mighty_run::sandbox::hosts::{AllowList, Target};
use mighty_run::sandbox::proxy::{Policy, Proxy};
use mighty_run::sandbox::vault::{Binding, RelayRefusal, VaultEntry, VaultSet};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct AllowListed(AllowList);

impl Policy for AllowListed {
    fn decide(&self, target: Target) -> BoxFuture<'static, bool> {
        let ok = self.0.allows(&target);
        Box::pin(async move { ok })
    }
}

async fn send_raw_head(port: u16, bytes: &[u8]) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(bytes).await.unwrap();
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf).await;
    String::from_utf8_lossy(&buf).into_owned()
}

#[tokio::test]
async fn proxy_refuses_bare_cr_or_lf_in_headers_on_forward_and_connect() {
    let policy = Arc::new(AllowListed(AllowList::new("", &["example.com".into()])));
    let proxy = Proxy::start(policy).await.unwrap();

    for payload in [
        b"GET http://example.com/a HTTP/1.1\r\nX-A: 1\nHost: evil.example\r\n\r\n".as_slice(),
        b"GET http://example.com/a HTTP/1.1\r\nX-A: 1\rHost: evil.example\r\n\r\n".as_slice(),
        b"CONNECT example.com:443 HTTP/1.1\r\nX-A: 1\nX-B: 2\r\n\r\n".as_slice(),
        b"CONNECT example.com:443 HTTP/1.1\r\nX-A: 1\rX-B: 2\r\n\r\n".as_slice(),
    ] {
        let reply = send_raw_head(proxy.port, payload).await;
        assert!(reply.starts_with("HTTP/1.1 400"), "expected 400 refusal, got: {reply:?}");
    }
}

#[test]
fn vault_relay_rejects_control_characters_in_path() {
    let entry = VaultEntry {
        name: "gh".into(),
        hosts: vec!["api.github.com".into()],
        header: Some("Authorization: Bearer {secret}".into()),
        created_at: None,
    };
    let binding = Binding::new(&entry, "secret-token-value-1").unwrap();
    let set = VaultSet::new(vec![binding]);
    let env = set.environment(4100);
    let url = env.iter().find(|(k, _)| k == "MIGHTY_VAULT_GH_URL").unwrap().1.clone();
    let key = url.split("/vault/").nth(1).unwrap().split('/').next().unwrap();

    let with_tab = format!("GET /vault/{key}/gh/user\tx HTTP/1.1\r\n\r\n");
    assert_eq!(set.relay(with_tab.as_bytes()), Err(RelayRefusal::Bad));

    let with_nul = format!("GET /vault/{key}/gh/user\x00x HTTP/1.1\r\n\r\n");
    assert_eq!(set.relay(with_nul.as_bytes()), Err(RelayRefusal::Bad));
}
