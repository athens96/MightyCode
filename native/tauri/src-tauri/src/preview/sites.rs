//! MC-167. A visible, separate profile with a single approved HTTPS origin per launch.
//! Connection destinations are pinned before launch. The local proxy has no general forwarding route.
use super::*;
use crate::automation::web::{IpPolicy, resolve_and_validate};
use crate::verify::{browser, cdp::Cdp};
use mighty_core::automation::web_watch::validate_url;
use mighty_native::surface::DialogResult;
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Instant, timeout};
use url::Url;

pub(super) fn workspace(host: &Host, pane: &str) -> Option<String> {
    if !cfg!(target_os = "macos") || !host.writes() {
        return None;
    }
    let view = host.view();
    let ws = view.snapshot.workspace(view.snapshot.session(pane)?.workspace_id())?;
    ws.sandbox_on()?;
    Some(ws.id().to_string())
}

fn site(raw: &str) -> Option<Url> {
    let url = validate_url(raw).ok()?;
    (url.scheme() == "https" && url.port().is_none() && url.domain().is_some()).then_some(url)
}

fn permits(url: &Url, request: &str) -> bool {
    site(request).is_some_and(|u| u.origin() == url.origin())
}

fn close_target(owner: &str, info: &Value) -> bool {
    info["type"] == "page" && (info["targetId"] != owner || info["url"].as_str().is_some_and(|u| u.starts_with("file:")))
}

/// MC-354: a connection that streams data after one handshake (WebSocket and its successors) never reaches the confirm step a
/// paused request does (DevTools `Fetch` does not see it), so the preview takes the constructors away in every page, frame and worker.
const NO_SOCKETS: &str = "(()=>{const refuse=function(){throw new DOMException('Blocked by Mighty Code','SecurityError')};\
for(const name of ['WebSocket','WebSocketStream','WebTransport']){try{if(name in self)Object.defineProperty(self,name,\
{value:refuse,writable:false,configurable:false})}catch(_){}}})()";

/// MC-354: the workers that run code of their own (a dedicated worker opens sockets in its own scope; shared and service workers
/// also live outside the tab).
fn worker(info: &Value) -> bool {
    matches!(info["type"].as_str(), Some("worker" | "shared_worker" | "service_worker"))
}

/// A frame Chrome runs in its own process (a sandboxed or cross-site iframe) is a target of its own, so the tab's new-document
/// script does not reach it.
fn frame(info: &Value) -> bool {
    info["type"] == "iframe"
}

fn tunnel_request(header: &[u8], domain: &str) -> bool {
    header.starts_with(format!("CONNECT {domain}:443 HTTP/1.1\r\n").as_bytes())
}

async fn proxy(listener: TcpListener, domain: String, addresses: Vec<std::net::SocketAddr>) {
    let mut tasks = tokio::task::JoinSet::new();
    while let Ok((mut client, _)) = listener.accept().await {
        while tasks.try_join_next().is_some() {}
        if tasks.len() >= 64 {
            continue;
        }
        let domain = domain.clone();
        let addresses = addresses.clone();
        tasks.spawn(async move {
            let handshake = async {
                let mut header = Vec::new();
                while !header.ends_with(b"\r\n\r\n") {
                    if header.len() >= 8192 {
                        return None;
                    }
                    header.push(client.read_u8().await.ok()?);
                }
                if !tunnel_request(&header, &domain) {
                    return None;
                }
                let server = TcpStream::connect(&addresses[..]).await.ok()?;
                client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await.ok()?;
                Some(server)
            };
            if let Ok(Some(mut server)) = timeout(Duration::from_secs(10), handshake).await {
                let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
            }
        });
    }
}

pub(super) async fn open(host: &Arc<Host>, pane: &str) -> Result<(), String> {
    let l = host.locale;
    let fail = || l.get("site.failed");
    let ws = workspace(host, pane).ok_or_else(fail)?;
    let (_, program) = browser::installed().ok_or_else(|| l.get("preview.error.noBrowser"))?;
    let input = crate::pane_worktree::ask(
        host,
        json!({
            "type":"paneWorktreeText","title":l.get("site.title"),"message":l.get("site.detail"),
            "current":"","placeholder":"https://example.com","save":l.get("site.open"),"cancel":l.get("resume.cancel")
        }),
    )
    .await;
    let Some(raw) = input.as_str() else { return Ok(()) };
    let url = site(raw).ok_or_else(fail)?;
    let domain = url.domain().ok_or_else(fail)?.to_owned();
    let root = host.data_dir.join("agent-sites").join(format!("{:x}", Sha256::digest(ws.as_bytes())));
    let grant = root.join("allowed").join(format!("{:x}", Sha256::digest(domain.as_bytes())));
    if crate::control::endpoint::read_small(&grant).as_ref() != Some(&domain) {
        let Some(_sheet) = crate::bot_guard::Sheet::open() else { return Err(l.get("bot.approve.busy")) };
        match crate::bot_guard::show(
            host,
            l.get("site.title"),
            url.origin().ascii_serialization(),
            vec![l.get("site.detail")],
            l.get("site.once"),
            Some(l.get("site.always")),
        )
        .await
        {
            DialogResult::None => return Ok(()),
            DialogResult::Secondary => crate::control::endpoint::write_private(&grant, domain.as_bytes()).map_err(|_| fail())?,
            DialogResult::Primary => {}
        }
    }
    let addresses =
        timeout(Duration::from_secs(8), resolve_and_validate(&url, IpPolicy::PublicOnly)).await.map_err(|_| fail())?.map_err(|_| fail())?;
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|_| fail())?;
    let addr = listener.local_addr().map_err(|_| fail())?;
    if workspace(host, pane).as_ref() != Some(&ws) {
        return Err(fail());
    }
    let profile = root.join("profile");
    let downloads = root.join("downloads");
    for dir in [&profile, &downloads] {
        std::fs::create_dir_all(dir).map_err(|_| fail())?;
    }
    let mut args = browser::private_args(&profile);
    args.extend([
        format!("--proxy-server=http://{addr}"),
        "--proxy-bypass-list=<-loopback>".into(),
        "--disable-quic".into(),
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
        "--disable-session-crashed-bubble".into(),
        "about:blank".into(),
    ]);
    let mut request = mighty_platform::SpawnRequest::new(&program, args, &profile);
    request.devtools_pipe = true;
    let mut child = host.processes.spawn(request).await.map_err(|_| fail())?;
    browser::drop_output(&mut child);
    let control = child.control();
    let mut cdp = match browser::attach_devtools(&mut child) {
        Ok(cdp) => cdp,
        Err(_) => {
            control.kill();
            return Err(fail());
        }
    };
    let relay = tokio::spawn(proxy(listener, domain, addresses));
    let host = host.clone();
    let pane = pane.to_string();
    tauri::async_runtime::spawn(async move {
        let result = drive(&host, &pane, &ws, &mut cdp, &url, &downloads).await;
        relay.abort();
        if !cdp.closed() {
            let _ = cdp.send(None, "Browser.close", json!({})).await;
            cdp.close().await;
            tokio::time::sleep(Duration::from_secs(1)).await;
            control.kill();
        }
        let _ = control.close().await;
        if result.is_err() {
            note(&host, &pane, Some(l.get("site.failed")));
        }
    });
    Ok(())
}

async fn drive(host: &Arc<Host>, pane: &str, ws: &str, cdp: &mut Cdp, url: &Url, downloads: &Path) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(15);
    cdp.call(None, "Browser.setDownloadBehavior", json!({"behavior":"allowAndName","downloadPath":downloads}), deadline).await?;
    cdp.call(None, "Target.setDiscoverTargets", json!({"discover":true}), deadline).await?;
    let targets = cdp.call(None, "Target.getTargets", json!({}), deadline).await?;
    let target = targets["targetInfos"]
        .as_array()
        .and_then(|ts| ts.iter().find(|t| t["type"] == "page" && t["url"] == "about:blank"))
        .and_then(|t| t["targetId"].as_str())
        .ok_or("no tab")?;
    let attached = cdp.call(None, "Target.attachToTarget", json!({"targetId":target,"flatten":true}), deadline).await?;
    let session = Some(attached["sessionId"].as_str().ok_or("no session")?);
    cdp.call(session, "Network.enable", json!({}), deadline).await?;
    cdp.call(session, "Network.setBypassServiceWorker", json!({"bypass":true}), deadline).await?;
    cdp.call(session, "Network.setBlockedURLs", json!({"urls":["file:*"]}), deadline).await?;
    // Without Page.enable Chrome keeps the script but never runs it in the tab or its frames.
    cdp.call(session, "Page.enable", json!({}), deadline).await?;
    cdp.call(session, "Page.addScriptToEvaluateOnNewDocument", json!({"source":NO_SOCKETS}), deadline).await?;
    // MC-354: requests are paused for the whole browser, not only the tab, so a shared or service worker's sends get the same
    // origin check and confirm. New workers (and the tab's own dedicated workers) wait until they have lost their sockets.
    cdp.call(None, "Fetch.enable", json!({"patterns":[{"urlPattern":"*"}]}), deadline).await?;
    let attach = json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true});
    cdp.call(None, "Target.setAutoAttach", attach.clone(), deadline).await?;
    cdp.call(session, "Target.setAutoAttach", attach.clone(), deadline).await?;
    cdp.send(session, "Page.navigate", json!({"url":url.as_str()})).await?;
    while !cdp.closed() && !host.closing() && workspace(host, pane).as_deref() == Some(ws) {
        let Some((from, event, data)) = cdp.next_event(Instant::now() + Duration::from_secs(1)).await else { continue };
        match event.as_str() {
            "Target.attachedToTarget" => {
                let child = data["sessionId"].as_str();
                if worker(&data["targetInfo"]) {
                    cdp.send(child, "Runtime.evaluate", json!({"expression":NO_SOCKETS})).await?;
                    // A worker can start workers of its own; they wait here too and lose their sockets the same way.
                    cdp.send(child, "Target.setAutoAttach", attach.clone()).await?;
                } else if frame(&data["targetInfo"]) {
                    cdp.send(child, "Page.enable", json!({})).await?;
                    cdp.send(child, "Page.addScriptToEvaluateOnNewDocument", json!({"source":NO_SOCKETS})).await?;
                    cdp.send(child, "Runtime.evaluate", json!({"expression":NO_SOCKETS})).await?;
                    cdp.send(child, "Target.setAutoAttach", attach.clone()).await?;
                }
                if data["waitingForDebugger"] == true {
                    cdp.send(child, "Runtime.runIfWaitingForDebugger", json!({})).await?;
                }
            }
            "Target.targetCreated" | "Target.targetInfoChanged" => {
                let info = &data["targetInfo"];
                if close_target(target, info) {
                    cdp.send(None, "Target.closeTarget", json!({"targetId":info["targetId"]})).await?;
                }
            }
            "Target.targetDestroyed" if data["targetId"] == target => break,
            "Fetch.requestPaused" => {
                let r = &data["request"];
                let mut allowed = permits(url, r["url"].as_str().unwrap_or_default());
                if allowed && !matches!(r["method"].as_str(), Some("GET" | "HEAD" | "OPTIONS")) {
                    let l = host.locale;
                    allowed = if let Some(_sheet) = crate::bot_guard::Sheet::open() {
                        crate::bot_guard::show(
                            host,
                            l.get("site.send"),
                            url.origin().ascii_serialization(),
                            vec![r["method"].as_str().unwrap_or_default().to_string()],
                            l.get("site.once"),
                            None,
                        )
                        .await
                            == DialogResult::Primary
                    } else {
                        false
                    };
                }
                // The pause came to whichever session enabled it (the browser's, since MC-354).
                let from = from.as_deref();
                if allowed {
                    cdp.send(from, "Fetch.continueRequest", json!({"requestId":data["requestId"]})).await?;
                } else {
                    cdp.send(from, "Fetch.failRequest", json!({"requestId":data["requestId"],"errorReason":"BlockedByClient"})).await?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn popups_and_file_tabs_are_closed_and_redirects_are_rechecked() {
        let owner = "tab";
        let tab = |id: &str, url: &str| json!({"targetId":id,"type":"page","url":url});
        let home = site("https://example.org").unwrap();
        assert!(!close_target(owner, &tab(owner, "https://example.org")));
        assert!(close_target(owner, &tab("popup", "about:blank")));
        assert!(close_target(owner, &tab("popup", "https://elsewhere.org")));
        assert!(close_target(owner, &tab(owner, "file:///tmp/page")));
        assert!(permits(&home, "https://example.org/redirect"));
        assert!(!permits(&home, "https://elsewhere.org/landing"));
    }
    #[test]
    fn workers_lose_their_sockets_and_pages_get_the_same_script() {
        for kind in ["worker", "shared_worker", "service_worker"] {
            assert!(worker(&json!({"type":kind})));
        }
        for kind in ["page", "iframe", "browser", "other"] {
            assert!(!worker(&json!({"type":kind})));
        }
        assert!(frame(&json!({"type":"iframe"})));
        assert!(!frame(&json!({"type":"page"})) && !frame(&json!({"type":"worker"})));
        for name in ["'WebSocket'", "'WebSocketStream'", "'WebTransport'", "configurable:false", "SecurityError"] {
            assert!(NO_SOCKETS.contains(name), "{name}");
        }
    }
    #[test]
    fn only_the_chosen_https_origin_is_reachable() {
        let home = site("https://example.org").unwrap();
        assert!(permits(&home, "https://example.org/assets/logo"));
        for other in [
            "https://example.org.evil.test",
            "https://example.org:8080",
            "file:///tmp/report",
            "http://example.org",
            "https://127.0.0.1",
            "https://[::1]",
            "https://10.0.0.1",
            "https://example.org@elsewhere.org",
        ] {
            assert!(!permits(&home, other));
        }
        assert!(tunnel_request(b"CONNECT example.org:443 HTTP/1.1\r\n", "example.org"));
        assert!(!tunnel_request(b"CONNECT example.org.evil.test:443 HTTP/1.1\r\n", "example.org"));
    }
}
