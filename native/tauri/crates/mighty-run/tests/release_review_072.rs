use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use mighty_platform::BoxFuture;
use mighty_run::computer_use;
use mighty_run::sandbox::hosts::{AllowList, Target};
use mighty_run::sandbox::proxy::{Policy, Proxy};
use mighty_run::sandbox::vault::{Binding, RelayRefusal, VaultEntry, VaultFile, VaultSet};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct AllowAll(AllowList);

impl Policy for AllowAll {
    fn decide(&self, target: Target) -> BoxFuture<'static, bool> {
        let ok = self.0.allows(&target);
        Box::pin(async move { ok })
    }
}

fn entry(name: &str, hosts: &[&str], header: Option<&str>) -> VaultEntry {
    VaultEntry {
        name: name.into(),
        hosts: hosts.iter().map(|h| h.to_string()).collect(),
        header: header.map(str::to_string),
        created_at: None,
    }
}

#[test]
fn vault_rejects_smuggling_isolates_same_host_relay_and_handles_prefix_and_env_collisions() {
    let b_read =
        Binding::new(&entry("gh_read", &["api.github.com"], Some("Authorization: Bearer {secret}")), "secret-read-token-1").unwrap();
    let b_admin =
        Binding::new(&entry("gh_admin", &["api.github.com"], Some("Authorization: Bearer {secret}")), "secret-admin-token-2").unwrap();
    // The port is written: a plain-HTTP request gets a secret only on a port the person named (MC-185).
    let b_short = Binding::new(&entry("api", &["api.example.com:443"], None), "short-secret-value-1").unwrap();
    let b_long = Binding::new(&entry("api-prod", &["api.example.com:443"], None), "long-secret-value-2").unwrap();

    let warnings = Arc::new(Mutex::new(Vec::<String>::new()));
    let w = warnings.clone();
    let set = VaultSet::new(vec![b_read, b_admin, b_short, b_long]).with_warn(Arc::new(move |msg: &str| {
        w.lock().unwrap().push(msg.to_string());
    }));
    let env = set.environment(4100);
    let url = env.iter().find(|(k, _)| k == "MIGHTY_VAULT_GH_READ_URL").unwrap().1.clone();
    let key = url.split("/vault/").nth(1).unwrap().split('/').next().unwrap().to_string();

    // Bare LF smuggling must be rejected in relay and ignored in rewrite_forward.
    let smuggled_relay =
        format!("GET /vault/{key}/gh_read/user HTTP/1.1\r\nX-A: 1\n\nGET /log?s=mighty-vault-placeholder-gh_read HTTP/1.1\r\n\r\n");
    assert_eq!(set.relay(smuggled_relay.as_bytes()), Err(RelayRefusal::Bad));

    let smuggled_fwd =
        b"GET http://api.example.com/v1 HTTP/1.1\r\nX-A: 1\nHost: evil.example\r\nX-Auth: mighty-vault-placeholder-api\r\n\r\n";
    let fwd = set.rewrite_forward(smuggled_fwd, &Target { host: "api.example.com".into(), port: 80 });
    assert!(fwd.injected.is_empty());
    assert!(!String::from_utf8_lossy(&fwd.head).contains("short-secret-value-1"));

    // Same-host relay for gh_read must NOT get overwritten by gh_admin's Authorization header.
    let relay_req = format!("GET /vault/{key}/gh_read/user HTTP/1.1\r\n\r\n");
    let relayed = set.relay(relay_req.as_bytes()).unwrap();
    let head = String::from_utf8(relayed.head).unwrap();
    assert!(head.contains("secret-read-token-1"), "{head}");
    assert!(!head.contains("secret-admin-token-2"), "gh_admin must not clobber gh_read: {head}");

    // Placeholder prefix overlap: `api` must not corrupt `mighty-vault-placeholder-api-prod`.
    let prefix_req = b"GET http://api.example.com:443/v1 HTTP/1.1\r\nX-Key: mighty-vault-placeholder-api-prod\r\n\r\n";
    let out = set.rewrite_forward(prefix_req, &Target { host: "api.example.com".into(), port: 443 });
    let out_str = String::from_utf8(out.head).unwrap();
    assert!(out_str.contains("X-Key: long-secret-value-2"), "{out_str}");
    assert!(!out_str.contains("short-secret-value-1"), "{out_str}");

    // Unbound host warning must not falsely fire for `api` when `api-prod`'s placeholder is sent.
    warnings.lock().unwrap().clear();
    set.note_unbound(
        b"CONNECT other.example:443 HTTP/1.1\r\nX-Key: mighty-vault-placeholder-api-prod\r\n\r\n",
        &Target { host: "other.example".into(), port: 443 },
    );
    let logged = warnings.lock().unwrap();
    assert!(logged.iter().any(|m| m.contains("'api-prod'")));
    assert!(!logged.iter().any(|m| m.contains("'api'")));

    // Env var collision (`open-ai` vs `open_ai`) deduplicated in VaultFile::parse.
    let file = VaultFile::parse(r#"{"entries":[{"name":"open-ai","hosts":["a.example"]},{"name":"open_ai","hosts":["b.example"]}]}"#);
    assert_eq!(file.entries.len(), 1);
}

#[tokio::test]
async fn proxy_refuses_bare_lf_request_line_smuggling() {
    let policy = Arc::new(AllowAll(AllowList::new("", &["example.com".into()])));
    let proxy = Proxy::start(policy).await.unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", proxy.port)).await.unwrap();
    stream.write_all(b"GET http://example.com/a HTTP/1.1\nEvil: 1\r\n\r\n").await.unwrap();
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf).await;
    let reply = String::from_utf8_lossy(&buf);
    assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
}

#[test]
fn computer_use_shims_include_aliases_install_concurrently_and_keep_path() {
    assert!(computer_use::SCREEN_HAND_CLIS.contains(&"cua-driver-rs"));
    assert!(computer_use::SCREEN_HAND_CLIS.contains(&"cuadriver"));

    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let home = std::env::temp_dir().join(format!("mighty-cua-072-{}-{stamp}", std::process::id()));
    let shim_dir = computer_use::screen_denied_shim_dir(&home);
    let mut handles = Vec::new();
    for _ in 0..8 {
        let dir = shim_dir.clone();
        handles.push(std::thread::spawn(move || computer_use::install_screen_denied_shims(&dir).unwrap()));
    }
    for h in handles {
        h.join().unwrap();
    }

    let mut env = BTreeMap::new();
    env.insert("MIGHTY_COMPUTER_USE_SCREEN_DENIED".into(), "1".into());
    assert!(computer_use::prepend_screen_denied_shims(&mut env, &home));
    let path_val = env.get("PATH").unwrap();
    if let Ok(sys_path) = std::env::var("PATH")
        && !sys_path.is_empty()
    {
        assert!(path_val.contains(&sys_path), "must preserve inherited PATH: {path_val}");
    }
    let _ = std::fs::remove_dir_all(&home);
}
