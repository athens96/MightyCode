//! MC-185: security regression checks of the credential vault at the sandbox proxy. Every value here is a dummy, never a real token.
//!
//! - A host the entry is not bound to never gets the secret: not by plain HTTP, not through a tunnel; the placeholder reaches it as
//!   it is and a warning without the secret is logged.
//! - A bound host gets the secret in place of the placeholder and in the entry's header; what it echoes back is masked.
//! - The relay sends the request on to the entry's host with the header set; an unknown entry is refused.
//! - The run's environment carries only the placeholder and the relay's address.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mighty_platform::BoxFuture;
use mighty_run::sandbox::hosts::{AllowList, Target};
use mighty_run::sandbox::proxy::{Connector, Duplex, Policy, Proxy};
use mighty_run::sandbox::vault::{Binding, VaultEntry, VaultSet, placeholder};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// A dummy secret.
const DUMMY: &str = "dummy-vault-value-7f3a9c";

struct ListPolicy(AllowList);

impl Policy for ListPolicy {
    fn decide(&self, target: Target) -> BoxFuture<'static, bool> {
        let allowed = self.0.allows(&target);
        Box::pin(async move { allowed })
    }
}

/// A server that keeps every request head it is sent and answers with it as the body (so an echoed secret would come back).
async fn echo_server() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let heads = Arc::new(Mutex::new(Vec::new()));
    let kept = heads.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let kept = kept.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 2048];
                while !buffer.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buffer.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buffer).into_owned();
                kept.lock().unwrap().push(head.clone());
                let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{head}", head.len());
                let _ = stream.write_all(reply.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (port, heads)
}

async fn ask(port: u16, text: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut out)).await;
    String::from_utf8_lossy(&out).into_owned()
}

/// The relay's connector in a check: plain TCP to the first address (a real run uses TLS).
fn plain_connector() -> Connector {
    Arc::new(|_target: Target, places: Vec<SocketAddr>| {
        Box::pin(async move {
            let mut last = std::io::Error::other("no address");
            for place in places {
                match TcpStream::connect(place).await {
                    Ok(stream) => return Ok(Box::new(stream) as Box<dyn Duplex>),
                    Err(error) => last = error,
                }
            }
            Err(last)
        })
    })
}

fn entry(name: &str, hosts: Vec<String>, header: Option<&str>) -> VaultEntry {
    VaultEntry { name: name.into(), hosts, header: header.map(str::to_string), created_at: None }
}

struct Setup {
    proxy: Proxy,
    vault: VaultSet,
    warnings: Arc<Mutex<Vec<String>>>,
}

async fn proxy(allowed: Vec<String>, bindings: Vec<Binding>) -> Setup {
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let kept = warnings.clone();
    let vault = VaultSet::new(bindings).with_warn(Arc::new(move |line: &str| kept.lock().unwrap().push(line.to_string())));
    let policy = Arc::new(ListPolicy(AllowList::new("", &allowed)));
    let proxy = Proxy::start_with(policy, vault.clone(), plain_connector()).await.unwrap();
    Setup { proxy, vault, warnings }
}

/// The path part of a relay address (`/vault/<key>/<name>`).
fn relay_path(setup: &Setup, name: &str) -> String {
    let url = setup.vault.relay_url(setup.proxy.port, name);
    url[url.find("/vault/").unwrap()..].to_string()
}

#[tokio::test]
async fn a_host_the_entry_is_not_bound_to_never_gets_the_secret() {
    let (bound, bound_heads) = echo_server().await;
    let (other, other_heads) = echo_server().await;
    let binding = Binding::new(&entry("gh", vec![format!("localhost:{bound}")], Some("Authorization: Bearer {secret}")), DUMMY).unwrap();
    let setup = proxy(vec![format!("localhost:{bound}"), format!("localhost:{other}")], vec![binding]).await;
    let token = placeholder("gh");

    // Plain HTTP to a host on the allow list but not bound to the entry: the placeholder goes as it is, no header is added.
    let reply = ask(
        setup.proxy.port,
        &format!("GET http://localhost:{other}/leak?k={token} HTTP/1.1\r\nHost: localhost\r\nX-Token: {token}\r\n\r\n"),
    )
    .await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    let head = other_heads.lock().unwrap().join("\n");
    assert!(head.contains(&token), "the placeholder reached it unchanged: {head}");
    assert!(!head.contains(DUMMY), "the secret never goes to a host it is not bound to");
    assert!(!head.to_ascii_lowercase().contains("authorization"), "nor does its header");
    assert!(!reply.contains(DUMMY));

    // Through a tunnel: the proxy never opens it, so the placeholder goes as it is (and the secret is never in it).
    let reply =
        ask(setup.proxy.port, &format!("CONNECT localhost:{other} HTTP/1.1\r\n\r\nGET /x HTTP/1.1\r\nX-Token: {token}\r\n\r\n")).await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    let heads = other_heads.lock().unwrap().join("\n");
    assert!(!heads.contains(DUMMY));

    let warnings = setup.warnings.lock().unwrap().clone();
    assert!(warnings.iter().any(|w| w.contains("'gh'") && w.contains(&format!("localhost:{other}"))), "{warnings:?}");
    assert!(warnings.iter().all(|w| !w.contains(DUMMY)), "a warning never carries the secret");
    assert!(bound_heads.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_bound_host_gets_the_secret_and_its_echo_comes_back_masked() {
    let (bound, heads) = echo_server().await;
    let binding = Binding::new(&entry("gh", vec![format!("localhost:{bound}")], Some("Authorization: Bearer {secret}")), DUMMY).unwrap();
    let setup = proxy(vec![format!("localhost:{bound}")], vec![binding]).await;
    let token = placeholder("gh");
    let reply = ask(
        setup.proxy.port,
        &format!(
            "GET http://localhost:{bound}/api?k={token} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Basic other\r\nAccept-Encoding: gzip\r\nX-Token: {token}\r\n\r\n"
        ),
    )
    .await;
    let head = heads.lock().unwrap().join("\n");
    assert!(head.contains(&format!("Authorization: Bearer {DUMMY}")), "the header is set: {head}");
    assert!(head.contains(&format!("X-Token: {DUMMY}")), "the placeholder in a header is replaced: {head}");
    let line = head.lines().next().unwrap();
    assert!(line.contains(&format!("k={token}")) && !line.contains(DUMMY), "never in the request line, which servers log: {line}");
    assert!(!head.contains("Basic other"), "the entry's header replaces the run's own");
    assert!(head.contains(&format!("Host: localhost:{bound}")), "Host is the bound host's: {head}");
    assert!(head.contains("Accept-Encoding: identity") && !head.contains("gzip"), "an answer the mask can read");
    assert!(head.contains("Connection: close"));
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(!reply.contains(DUMMY), "the echo is masked: {reply}");
    assert!(reply.contains(&"*".repeat(DUMMY.len())));
    let warnings = setup.warnings.lock().unwrap().clone();
    assert!(warnings.iter().any(|w| w.contains("request line")), "{warnings:?}");
    assert!(warnings.iter().all(|w| !w.contains(DUMMY)));
}

/// A run that names another site on the bound host's server (`Host: evil.example`) still sends the secret only to the bound host.
#[tokio::test]
async fn another_host_header_never_takes_the_secret_elsewhere() {
    let (bound, heads) = echo_server().await;
    let binding = Binding::new(&entry("gh", vec![format!("localhost:{bound}")], Some("Authorization: Bearer {secret}")), DUMMY).unwrap();
    let setup = proxy(vec![format!("localhost:{bound}")], vec![binding]).await;
    let _ = ask(setup.proxy.port, &format!("GET http://localhost:{bound}/ HTTP/1.1\r\nHost: evil.example\r\n\r\n")).await;
    let head = heads.lock().unwrap().join("\n");
    assert!(!head.contains("evil.example"), "{head}");
    assert!(head.contains(&format!("Host: localhost:{bound}")));
}

#[tokio::test]
async fn the_relay_sends_on_to_the_entrys_host_with_the_header_set() {
    let (bound, heads) = echo_server().await;
    let binding = Binding::new(&entry("api", vec![format!("localhost:{bound}")], Some("X-Api-Key: {secret}")), DUMMY).unwrap();
    // The relay does not need the host on the run's allow list: the person bound it to the entry.
    let setup = proxy(vec![], vec![binding]).await;
    let port = setup.proxy.port;
    let base = relay_path(&setup, "api");
    let reply = ask(port, &format!("POST {base}/v1/items?x=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{{}}")).await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    let head = heads.lock().unwrap().join("\n");
    assert!(head.starts_with("POST /v1/items?x=1 HTTP/1.1\r\n"), "{head}");
    assert!(head.contains(&format!("Host: localhost:{bound}")) && !head.contains("Host: 127.0.0.1"), "{head}");
    assert!(head.contains(&format!("X-Api-Key: {DUMMY}")), "{head}");
    assert!(!reply.contains(DUMMY), "the echo is masked");

    // The same path on the proxy's own absolute address (a client that ignores NO_PROXY) is the relay too.
    let reply = ask(port, &format!("GET http://127.0.0.1:{port}{base}/ping HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")).await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(heads.lock().unwrap().last().unwrap().starts_with("GET /ping HTTP/1.1"));

    // Without the run's key (another program on this computer), or for an entry it does not have: refused.
    let reply = ask(port, "GET /vault/api/v1/items HTTP/1.1\r\n\r\n").await;
    assert!(reply.starts_with("HTTP/1.1 404"), "{reply}");
    let reply = ask(port, "GET /vault/0123456789abcdef0123456789abcdef/api/x HTTP/1.1\r\n\r\n").await;
    assert!(reply.starts_with("HTTP/1.1 404"), "{reply}");
    let reply = ask(port, &format!("GET {} HTTP/1.1\r\n\r\n", relay_path(&setup, "nope"))).await;
    assert!(reply.starts_with("HTTP/1.1 404"), "{reply}");
    let reply = ask(port, &format!("GET {base}//evil.example/x HTTP/1.1\r\n\r\n")).await;
    assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
    assert_eq!(heads.lock().unwrap().len(), 2, "nothing refused reached the host");
}

#[tokio::test]
async fn without_a_vault_the_relay_path_is_no_request() {
    let setup = proxy(vec![], vec![]).await;
    let reply = ask(setup.proxy.port, "GET /vault/gh/x HTTP/1.1\r\n\r\n").await;
    assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
}

#[test]
fn the_runs_environment_has_the_placeholder_never_the_secret() {
    let binding = Binding::new(&entry("gh", vec!["api.github.com".into()], Some("Authorization: Bearer {secret}")), DUMMY).unwrap();
    let vault = VaultSet::new(vec![binding]);
    let env = vault.environment(4321);
    assert!(env.iter().any(|(k, v)| k == "MIGHTY_VAULT_GH" && v == &placeholder("gh")));
    let url = env.iter().find(|(k, _)| k == "MIGHTY_VAULT_GH_URL").map(|(_, v)| v.clone()).unwrap();
    assert!(url.starts_with("http://127.0.0.1:4321/vault/") && url.ends_with("/gh"), "{url}");
    assert_ne!(url, VaultSet::new(vec![]).relay_url(4321, "gh"), "the relay's key is the run's own");
    assert!(env.iter().all(|(k, v)| !k.contains(DUMMY) && !v.contains(DUMMY)));
    assert!(!format!("{vault:?}").contains(DUMMY));
}
