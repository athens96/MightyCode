use super::{AUTH, BROWSER, CLOSED, LOAD, Resource, Result, Source, address, text};
use crate::automation::web::research::{DENIED, TOO_LARGE};
use crate::verify::cdp::Cdp;
use base64::Engine as _;
use hyper::header;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{Instant, timeout};
use url::Url;

const MAX_REQUESTS: usize = 32;
const MAX_RESOURCE: usize = 3 * 1024 * 1024;
const TOTAL_BYTES: usize = 10 * 1024 * 1024;
const POLICY: &str = "sandbox allow-scripts allow-same-origin; default-src 'none'; base-uri 'self'; \
    script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; connect-src 'self'; \
    form-action 'none'; worker-src 'none'; frame-src 'none'; object-src 'none'";

struct Page<'a> {
    frame: &'a str,
    url: Url,
    redirects: usize,
    requests: usize,
    remaining: usize,
    received: bool,
    blocked: usize,
}

fn without_hash(mut url: Url) -> Url {
    url.set_fragment(None);
    url
}

impl<'a> Page<'a> {
    fn new(frame: &'a str, url: &Url) -> Self {
        Self { frame, url: without_hash(url.clone()), requests: 0, remaining: TOTAL_BYTES, received: false, redirects: 0, blocked: 0 }
    }

    fn accepts(&self, paused: &Value) -> Option<Url> {
        let req = &paused["request"];
        let url = without_hash(address(req["url"].as_str()?).ok()?);
        if req["method"] != "GET" || req["hasPostData"] == true || paused["frameId"] != self.frame || url.origin() != self.url.origin() {
            return None;
        }
        let permitted = match paused["resourceType"].as_str()? {
            "Document" => !self.received && url == self.url,
            "Stylesheet" | "Script" | "XHR" | "Fetch" => self.received,
            _ => false,
        };
        permitted.then_some(url)
    }

    async fn answer(&mut self, site: &impl Source, paused: &Value) -> Result<Value> {
        let url = self.accepts(paused).ok_or(DENIED)?;
        self.requests += 1;
        if self.requests > MAX_REQUESTS || self.remaining == 0 {
            return Err(TOO_LARGE);
        }
        let Resource { status, headers, data } =
            timeout(Duration::from_secs(6), site.fetch(&url, self.remaining.min(MAX_RESOURCE))).await.map_err(|_| LOAD)??;
        self.remaining = self.remaining.checked_sub(data.len()).ok_or(TOO_LARGE)?;
        let main = paused["resourceType"] == "Document";
        let mut response_headers = vec![json!({"name":"Cache-Control","value":"no-store"})];
        if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            self.redirects += 1;
            if self.redirects > 5 {
                return Err(DENIED);
            }
            let location = headers.get(header::LOCATION).and_then(|v| v.to_str().ok()).ok_or(DENIED)?;
            let next = without_hash(address(url.join(location).map_err(|_| DENIED)?.as_str())?);
            if next.origin() != url.origin() {
                return Err(DENIED);
            }
            response_headers.push(json!({"name":"Location","value":next.as_str()}));
            if main {
                self.url = next;
            }
        } else {
            if matches!(status.as_u16(), 401 | 403 | 407) {
                return Err(AUTH);
            }
            if !status.is_success() {
                return Err(LOAD);
            }
            let mime = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).ok_or(LOAD)?;
            let kind = mime.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
            if main {
                if !matches!(kind.as_str(), "text/html" | "text/plain" | "application/xhtml+xml") {
                    return Err(LOAD);
                }
                self.received = true;
                response_headers.push(json!({"name":"Content-Security-Policy","value":POLICY}));
            }
            // Keep the origin's own security restrictions. Never forward Set-Cookie, auth or navigation headers.
            for key in [header::CONTENT_TYPE, header::CONTENT_SECURITY_POLICY, header::X_CONTENT_TYPE_OPTIONS] {
                for value in headers.get_all(&key) {
                    response_headers.push(json!({"name":key.as_str(),"value":value.to_str().map_err(|_|LOAD)?}));
                }
            }
        }
        Ok(json!({"requestId":paused["requestId"],"responseCode":status.as_u16(),"responseHeaders":response_headers,
            "body":base64::engine::general_purpose::STANDARD.encode(&data)}))
    }
}

pub(super) async fn load(
    cdp: &mut Cdp,
    site: &impl Source,
    url: &Url,
    query: Option<&str>,
    live: &(impl Fn() -> bool + Sync),
) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(20);
    cdp.call(None, "Browser.setDownloadBehavior", json!({"behavior":"deny"}), deadline).await.map_err(|_| BROWSER)?;
    let targets = cdp.call(None, "Target.getTargets", json!({}), deadline).await.map_err(|_| BROWSER)?;
    let tab = targets["targetInfos"]
        .as_array()
        .and_then(|ts| ts.iter().find(|t| t["type"] == "page" && t["url"] == "about:blank"))
        .ok_or(BROWSER)?;
    let attached =
        cdp.call(None, "Target.attachToTarget", json!({"targetId":tab["targetId"],"flatten":true}), deadline).await.map_err(|_| BROWSER)?;
    let session = Some(attached["sessionId"].as_str().ok_or(BROWSER)?);
    cdp.call(session, "Page.enable", json!({}), deadline).await.map_err(|_| BROWSER)?;
    let initial = cdp.call(session, "Page.getFrameTree", json!({}), deadline).await.map_err(|_| BROWSER)?;
    let frame = initial["frameTree"]["frame"]["id"].as_str().ok_or(BROWSER)?;
    let mut page = Page::new(frame, url);
    cdp.call(None, "Fetch.enable", json!({"patterns":[{"urlPattern":"*"}]}), deadline).await.map_err(|_| BROWSER)?;
    if !live() {
        return Err(CLOSED);
    }
    cdp.send(session, "Page.navigate", json!({"url":url.as_str()})).await.map_err(|_| BROWSER)?;
    let mut committed = false;
    let mut settle = None;
    let mut latest = deadline;
    loop {
        if Instant::now() >= deadline || cdp.closed() {
            return Err(LOAD);
        }
        if settle.is_some_and(|t| Instant::now() >= t) {
            break;
        }
        let next = settle.unwrap_or(deadline).min(deadline);
        let Some((origin, event, data)) = cdp.next_event(next).await else { continue };
        let from = origin.as_deref();
        match event.as_str() {
            "Fetch.requestPaused" => {
                if !live() {
                    return Err(CLOSED);
                }
                let reply = page.answer(site, &data).await;
                if !live() {
                    return Err(CLOSED);
                }
                match reply {
                    Ok(params) => {
                        cdp.send(from, "Fetch.fulfillRequest", params).await.map_err(|_| LOAD)?;
                        // Give a late fetch time to update the DOM, even if the request outlasted the initial wait.
                        if let Some(at) = settle {
                            settle = Some(at.max(Instant::now() + Duration::from_millis(350)).min(latest));
                        }
                    }
                    Err(e) => {
                        cdp.send(from, "Fetch.failRequest", json!({"requestId":data["requestId"],"errorReason":"BlockedByClient"}))
                            .await
                            .map_err(|_| LOAD)?;
                        if data["frameId"] == frame && data["resourceType"] == "Document" {
                            return Err(e);
                        }
                        page.blocked += 1;
                    }
                }
            }
            "Page.frameNavigated" if from == session && data["frame"]["id"] == frame => {
                let raw = data["frame"]["url"].as_str().ok_or(LOAD)?;
                if raw == "about:blank" && !page.received {
                    continue;
                }
                if committed || !page.received || without_hash(address(raw)?) != page.url {
                    return Err(DENIED);
                }
                committed = true;
            }
            "Page.domContentEventFired" if from == session && committed => {
                let now = Instant::now();
                settle = Some(now + Duration::from_millis(1300));
                latest = (now + Duration::from_secs(4)).min(deadline);
            }
            "Page.javascriptDialogOpening" if from == session => return Err(AUTH),
            _ => {}
        }
    }
    let context = cdp
        .call(session, "Page.createIsolatedWorld", json!({"frameId":frame,"worldName":"mighty-research"}), deadline)
        .await
        .map_err(|_| LOAD)?;
    let info = cdp
        .call(
            session,
            "Runtime.evaluate",
            json!({"expression":include_str!("read.js"),"returnByValue":true,
        "contextId":context["executionContextId"].as_i64().ok_or(LOAD)?,"timeout":1500}),
            deadline,
        )
        .await
        .map_err(|_| LOAD)?;
    if !live() {
        return Err(CLOSED);
    }
    text::answer(&info["result"]["value"], &page.url, query, page.blocked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::Fixture;

    fn request(kind: &str, path: &str) -> Value {
        json!({"frameId":"owner","requestId":"1","resourceType":kind,"request":{"method":"GET","url":format!("https://news.example{path}")}})
    }

    #[tokio::test]
    async fn admits_only_exact_document_path_and_resources_from_that_origin() {
        let fixture = Fixture::default();
        let url = address("https://news.example/start").unwrap();
        let mut page = Page::new("owner", &url);
        assert!(page.accepts(&request("Script", "/app.js")).is_none());
        assert!(page.accepts(&request("Document", "/other")).is_none());
        let redirect = page.answer(&fixture, &request("Document", "/start")).await.unwrap();
        assert_eq!(redirect["responseCode"], 302);
        assert_eq!(page.url.as_str(), "https://news.example/article");
        let doc = page.answer(&fixture, &request("Document", "/article")).await.unwrap();
        assert_eq!(doc["responseCode"], 200);
        assert!(doc["responseHeaders"].as_array().unwrap().iter().any(|h| h["value"] == POLICY));
        assert!(!doc.to_string().to_lowercase().contains("set-cookie"));
        assert!(page.accepts(&request("Document", "/article")).is_none());
        assert!(page.accepts(&request("Script", "/app.js")).is_some());
        let mut event = request("XHR", "/write");
        for method in ["POST", "OPTIONS", "PUT", "DELETE", "PATCH", "HEAD"] {
            event["request"]["method"] = json!(method);
            assert!(page.accepts(&event).is_none());
        }
        event["request"]["method"] = json!("GET");
        event["request"]["url"] = json!("https://news.example.unapproved.site/private");
        assert!(page.accepts(&event).is_none());
        event = request("Fetch", "/report");
        event["frameId"] = json!("other");
        assert!(page.accepts(&event).is_none());
    }

    #[tokio::test]
    async fn limits_the_total_cost_and_refuses_external_redirects() {
        let fixture = Fixture::default();
        let url = address("https://news.example/escape").unwrap();
        let mut page = Page::new("owner", &url);
        assert_eq!(page.answer(&fixture, &request("Document", "/escape")).await, Err(DENIED));
        page.received = true;
        page.remaining = 3;
        assert_eq!(page.answer(&fixture, &request("Fetch", "/report")).await, Err(TOO_LARGE));
        page.requests = MAX_REQUESTS;
        assert_eq!(page.answer(&fixture, &request("Fetch", "/report")).await, Err(TOO_LARGE));
    }
}
