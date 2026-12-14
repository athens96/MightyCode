//! MC-167. A visible, separate profile with a single approved HTTPS origin per launch.
//! Connection destinations are pinned before launch. The local proxy has no general forwarding route.
mod response;
#[cfg(test)]
mod tests;

use super::*;
use crate::automation::web::{IpPolicy, resolve_and_validate};
use crate::verify::{browser, cdp::Cdp};
use mighty_core::automation::web_watch::validate_url;
use mighty_native::surface::DialogResult;
use response::{Pause, paused, protect};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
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
    // We also use this origin as a CSP source. Only DNS labels (already IDNA-encoded by Url) belong in that list.
    let domain = url.domain()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && domain.split('.').all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')))
    .then_some(url)
}

/// Stable across restarts. A saved login must never migrate to a different workspace or a linked user profile.
struct SiteStorage {
    profile: PathBuf,
    downloads: PathBuf,
    allowed: PathBuf,
}

impl SiteStorage {
    fn open(data_dir: &Path, workspace: &str) -> std::io::Result<Self> {
        let sites = private_dir(data_dir.join("agent-sites"))?;
        let root = private_dir(sites.join(format!("{:x}", Sha256::digest(workspace.as_bytes()))))?;
        Ok(Self {
            profile: private_dir(root.join("profile"))?,
            downloads: private_dir(root.join("downloads"))?,
            allowed: private_dir(root.join("allowed"))?,
        })
    }

    fn grant(&self, domain: &str) -> PathBuf {
        self.allowed.join(format!("{:x}", Sha256::digest(domain.as_bytes())))
    }

    fn approved(&self, domain: &str) -> bool {
        crate::control::endpoint::read_small(&self.grant(domain)).as_deref() == Some(domain)
    }
}

/// Create one level at a time. Inspect existing entries without following symlinks, including parent directories.
fn private_dir(path: PathBuf) -> std::io::Result<PathBuf> {
    #[cfg(unix)]
    let created = {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new().mode(0o700).create(&path)
    };
    #[cfg(not(unix))]
    let created = std::fs::create_dir(&path);
    if let Err(err) = created
        && (err.kind() != std::io::ErrorKind::AlreadyExists || !path.symlink_metadata()?.is_dir())
    {
        return Err(err);
    }
    Ok(path)
}

fn permits(url: &Url, request: &str) -> bool {
    site(request).is_some_and(|u| u.origin() == url.origin())
}

fn close_target(owner: &str, info: &Value) -> bool {
    info["type"] == "page" && (info["targetId"] != owner || info["url"].as_str().is_some_and(|u| u.starts_with("file:")))
}

/// MC-354: a connection that streams data after one handshake (WebSocket and its successors) never reaches the confirm step a
/// paused request does (DevTools `Fetch` does not see it), so the preview takes the constructors away in every page, frame and worker.
/// A script waiting on a popup that's paused on creation can also stall its opener. Return the browser's usual blocked result.
const NO_SOCKETS: &str = r#"(()=>{
  if (typeof window !== 'undefined') {
    try { Object.defineProperty(window, 'open', {value:()=>null,writable:false,configurable:false}); } catch (_) {}
  }
  const refuse=function(){throw new DOMException('Blocked by Mighty Code','SecurityError')};
  for (const name of ['WebSocket','WebSocketStream','WebTransport']) {
    try { if (name in self) Object.defineProperty(self,name,{value:refuse,writable:false,configurable:false}); } catch (_) {}
  }
})()"#;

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

fn browser_args(profile: &Path, addr: std::net::SocketAddr) -> Vec<String> {
    let mut args = browser::private_args(profile);
    args.extend([
        format!("--proxy-server=http://{addr}"),
        "--proxy-bypass-list=<-loopback>".into(),
        "--disable-quic".into(),
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
        "--disable-session-crashed-bubble".into(),
        "about:blank".into(),
    ]);
    args
}

pub(super) async fn open(host: &Arc<Host>, pane: &str) -> Result<(), String> {
    let l = host.locale;
    let fail = || l.get("site.failed");
    let ws = workspace(host, pane).ok_or_else(fail)?;
    let (_, program) = browser::installed().ok_or_else(|| super::no_browser(l))?;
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
    if workspace(host, pane).as_ref() != Some(&ws) {
        return Err(fail());
    }
    let storage = SiteStorage::open(&host.data_dir, &ws).map_err(|_| fail())?;
    if !storage.approved(&domain) {
        let Some(_sheet) = crate::bot_guard::Sheet::open() else { return Err(l.get("bot.approve.busy")) };
        let choice = crate::bot_guard::show(
            host,
            l.get("site.title"),
            url.origin().ascii_serialization(),
            vec![l.get("site.detail")],
            l.get("site.once"),
            Some(l.get("site.always")),
        )
        .await;
        if workspace(host, pane).as_ref() != Some(&ws) {
            return Err(fail());
        }
        match choice {
            DialogResult::None => return Ok(()),
            DialogResult::Secondary => {
                crate::control::endpoint::write_private(&storage.grant(&domain), domain.as_bytes()).map_err(|_| fail())?
            }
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
    let SiteStorage { profile, downloads, .. } = storage;
    let args = browser_args(&profile, addr);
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
        let active = || !host.closing() && workspace(&host, &pane).as_ref() == Some(&ws);
        let confirm = |method| confirm_send(&host, &url, method);
        let result = drive(&mut cdp, &url, &downloads, active, confirm).await;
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

async fn confirm_send(host: &Arc<Host>, url: &Url, method: String) -> bool {
    let l = host.locale;
    let Some(_sheet) = crate::bot_guard::Sheet::open() else { return false };
    crate::bot_guard::show(host, l.get("site.send"), url.origin().ascii_serialization(), vec![method], l.get("site.once"), None).await
        == DialogResult::Primary
}

async fn drive<F: std::future::Future<Output = bool>>(
    cdp: &mut Cdp,
    url: &Url,
    downloads: &Path,
    active: impl Fn() -> bool,
    confirm: impl Fn(String) -> F,
) -> Result<(), String> {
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
    cdp.call(session, "Network.setCacheDisabled", json!({"cacheDisabled":true}), deadline).await?;
    cdp.call(session, "Network.setBypassServiceWorker", json!({"bypass":true}), deadline).await?;
    cdp.call(session, "Network.setBlockedURLs", json!({"urls":["file:*"]}), deadline).await?;
    // Without Page.enable Chrome keeps the script but never runs it in the tab or its frames.
    cdp.call(session, "Page.enable", json!({}), deadline).await?;
    cdp.call(session, "Page.addScriptToEvaluateOnNewDocument", json!({"source":NO_SOCKETS}), deadline).await?;
    // MC-354: requests are paused for the whole browser, not only the tab, so a shared or service worker's sends get the same
    // origin check and confirm. New workers (and the tab's own dedicated workers) wait until they have lost their sockets.
    cdp.call(
        None,
        "Fetch.enable",
        json!({"patterns":[
            {"urlPattern":"*","requestStage":"Request"},
            {"urlPattern":"*","requestStage":"Response","resourceType":"Document"}
        ]}),
        deadline,
    )
    .await?;
    let attach = json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true});
    cdp.call(None, "Target.setAutoAttach", attach.clone(), deadline).await?;
    cdp.call(session, "Target.setAutoAttach", attach.clone(), deadline).await?;
    if !active() {
        return Ok(());
    }
    cdp.send(session, "Page.navigate", json!({"url":url.as_str()})).await?;
    while !cdp.closed() {
        let next = cdp.next_event(Instant::now() + Duration::from_secs(1)).await;
        if !active() {
            break;
        }
        let Some((from, event, data)) = next else { continue };
        match event.as_str() {
            "Target.attachedToTarget" => {
                let child = data["sessionId"].as_str();
                if close_target(target, &data["targetInfo"]) {
                    cdp.send(None, "Target.closeTarget", json!({"targetId":data["targetInfo"]["targetId"]})).await?;
                    continue;
                }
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
                let from = from.as_deref();
                let allowed = match paused(url, &data) {
                    Pause::Block => false,
                    Pause::Continue => true,
                    Pause::Protect(params) => {
                        // A failed read, timeout or unsupported browser must never fall back to unprotected delivery.
                        if protect(cdp, from, params, &active).await.is_ok() {
                            continue;
                        }
                        false
                    }
                    Pause::Confirm(method) => confirm(method).await && active(),
                };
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
