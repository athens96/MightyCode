//! MC-376. Render one approved public page in a new browser with no network route of its own.
//! DevTools request interception supplies only bounded public GET responses, never a pass-through.
pub(crate) use crate::automation::web::research::address;
use crate::automation::web::research::{Resource, Site};
use crate::host::Host;
use crate::verify::browser;
use mighty_platform::{ChildControl, ProcessHost, SpawnRequest};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;
use url::Url;

mod render;
#[cfg(test)]
mod tests;
mod text;

type Result<T> = std::result::Result<T, &'static str>;
const CLOSED: &str = "The research request is no longer active.";
const BROWSER: &str = "The isolated browser was unavailable. Check the browser installation.";
const LOAD: &str = "The page did not finish loading. No content was returned.";
const AUTH: &str = "This page may require sign-in. Ask the person to review it in their own browser.";

pub async fn read(host: &Arc<Host>, url: &Url, query: Option<&str>, live: impl Fn() -> bool + Sync + Send) -> Result<Value> {
    if !live() {
        return Err(CLOSED);
    }
    let url = address(url.as_str())?;
    let (_, program) = browser::installed().ok_or(BROWSER)?;
    let site = timeout(Duration::from_secs(6), Site::new(&url)).await.map_err(|_| LOAD)??;
    visit(&*host.processes, &program, &site, &url, query, &live).await
}

trait Source: Sync {
    fn fetch(&self, url: &Url, limit: usize) -> impl Future<Output = Result<Resource>> + Send;
}

impl Source for Site {
    async fn fetch(&self, url: &Url, limit: usize) -> Result<Resource> {
        self.get(url, limit).await
    }
}

// Even if a tool is cancelled while waiting for a paused request, its browser must not live on.
struct Visit {
    profile: PathBuf,
    control: Option<Arc<dyn ChildControl>>,
}

impl Drop for Visit {
    fn drop(&mut self) {
        if self.profile.as_os_str().is_empty() {
            return;
        }
        let control = self.control.take();
        if let Some(child) = &control {
            child.kill()
        }
        let profile = std::mem::take(&mut self.profile);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if let Some(child) = control {
                    let _ = child.close().await;
                }
                browser::remove_profile(&profile).await;
            });
        } else {
            let _ = std::fs::remove_dir_all(&profile);
        }
    }
}

fn launch(program: &Path, profile: &Path, blocked: std::net::SocketAddr) -> SpawnRequest {
    let mut args = browser::private_args(profile);
    args.extend([
        "--headless=new".into(),
        "--mute-audio".into(),
        "--disable-quic".into(),
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
        "--disable-notifications".into(),
        "--disable-geolocation".into(),
        "--host-resolver-rules=MAP * ~NOTFOUND".into(),
        format!("--proxy-server=http://{blocked}"),
        "--proxy-bypass-list=<-loopback>".into(),
        "--window-size=1360,900".into(),
        "about:blank".into(),
    ]);
    let mut request = SpawnRequest::new(program, args, profile);
    request.devtools_pipe = true;
    request
}

async fn visit(
    processes: &dyn ProcessHost,
    program: &Path,
    site: &impl Source,
    url: &Url,
    query: Option<&str>,
    live: &(impl Fn() -> bool + Sync),
) -> Result<Value> {
    if !live() {
        return Err(CLOSED);
    }
    // Reserve a loopback proxy address for this process only. No thread ever accepts a connection.
    let blocked = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|_| BROWSER)?;
    let addr = blocked.local_addr().map_err(|_| BROWSER)?;
    let profile = std::env::temp_dir().join(format!("mighty-research-{}", mighty_core::wire::new_id()));
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&profile).map_err(|_| BROWSER)?;
    #[cfg(not(unix))]
    std::fs::create_dir(&profile).map_err(|_| BROWSER)?;
    let mut guard = Visit { profile, control: None };
    let result = async {
        let mut child = timeout(Duration::from_secs(6), processes.spawn(launch(program, &guard.profile, addr)))
            .await
            .map_err(|_| BROWSER)?
            .map_err(|_| BROWSER)?;
        guard.control = Some(child.control());
        browser::drop_output(&mut child);
        let mut cdp = browser::attach_devtools(&mut child).map_err(|_| BROWSER)?;
        tokio::select! {
            result = timeout(Duration::from_secs(22), render::load(&mut cdp, site, url, query, live)) => result.unwrap_or(Err(LOAD)),
            () = async { while live() { tokio::time::sleep(Duration::from_millis(200)).await; } } => Err(CLOSED),
        }
    }
    .await;
    if let Some(child) = &guard.control {
        child.close().await.map_err(|_| BROWSER)?;
    }
    browser::remove_profile(&guard.profile).await;
    if guard.profile.exists() {
        return Err(BROWSER);
    }
    guard.profile.clear();
    if !live() {
        return Err(CLOSED);
    }
    result
}
