//! MC-48 / MC-241: a small Chrome DevTools Protocol client over the pipe pair of a browser started with `--remote-debugging-pipe`
//! (no port is ever opened: only this app holds the two ends). Each message is a JSON text ended by a NUL byte. Calls are answered
//! by id, events kept in order until read, every wait bounded. [`check_page`] visits one address in a new tab and reads what the
//! browser saw there (console errors, exceptions, failed requests, the accessibility tree and a screenshot) into mighty-delegation's
//! [`PageFindings`]. MC-7's live preview keeps one open for a while ([`Cdp::send`] for a call whose answer is not waited for,
//! [`Cdp::closed`] once the browser went).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use mighty_delegation::verify::PageFindings;
use mighty_platform::process::{ChildReader, ChildWriter};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::time::Instant;

/// An event: its tab's session (None for the browser's own), its method and its parameters.
pub type Event = (Option<String>, String, Value);

/// MC-164: whether the top frame of a tab may go to an address (the preview's rule: [`crate::preview::session::navigation_allowed`]).
pub type Allows = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// MC-164: the top-frame navigations of some tabs, paused (DevTools `Fetch`) and let through only where [`Allows`] says.
struct Guard {
    allows: Allows,
    /// The main frames of the tabs this client watches.
    frames: HashSet<String>,
    /// The addresses that were refused.
    blocked: Vec<String>,
}

pub struct Cdp {
    guard: Option<Guard>,
    reader: BufReader<ChildReader>,
    writer: ChildWriter,
    /// The bytes of the message being read (a read that ran out of time keeps what it had).
    partial: Vec<u8>,
    next_id: u64,
    events: VecDeque<Event>,
    closed: bool,
}

/// The most events kept unread (a page that logs without end must not grow the memory).
const MAXIMUM_EVENTS: usize = 5_000;
/// The longest message read (a full-page screenshot in base64 is the largest).
const MAXIMUM_MESSAGE: usize = 64 * 1_048_576;

impl Cdp {
    /// A client over the browser's pipe pair: what it writes (`reader`) and what it reads (`writer`).
    pub fn over_pipe(reader: ChildReader, writer: ChildWriter) -> Cdp {
        Cdp { guard: None, reader: BufReader::new(reader), writer, partial: Vec::new(), next_id: 1, events: VecDeque::new(), closed: false }
    }

    async fn write(&mut self, message: &Value) -> std::io::Result<()> {
        let mut bytes = message.to_string().into_bytes();
        bytes.push(0);
        self.writer.write_all(&bytes).await?;
        self.writer.flush().await
    }

    /// Sends `method` (to the tab `session`, or the browser) and waits for its answer until `deadline`; events read meanwhile are
    /// kept. Err with the protocol's error message.
    pub async fn call(&mut self, session: Option<&str>, method: &str, params: Value, deadline: Instant) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = Value::String(session.to_string());
        }
        match tokio::time::timeout_at(deadline, self.write(&message)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                self.closed = true;
                return Err(error.to_string());
            }
            Err(_) => {
                self.closed = true;
                return Err(format!("{method}: no answer in time"));
            }
        }
        loop {
            let value = self.read(deadline).await.ok_or_else(|| format!("{method}: no answer in time"))??;
            if value["id"].as_u64() == Some(id) {
                if let Some(error) = value.get("error") {
                    return Err(format!("{method}: {}", error["message"].as_str().unwrap_or("failed")));
                }
                return Ok(value["result"].clone());
            }
            self.absorb(value).await;
        }
    }

    /// MC-7: sends `method` without waiting for its answer (dropped when it comes): a navigation whose requests this client pauses
    /// would otherwise wait on itself.
    pub async fn send(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<(), String> {
        let id = self.next_id;
        self.next_id += 1;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = Value::String(session.to_string());
        }
        match tokio::time::timeout(Duration::from_secs(5), self.write(&message)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => {
                self.closed = true;
                Err(error.to_string())
            }
            Err(_) => {
                self.closed = true;
                Err(format!("{method}: no answer in time"))
            }
        }
    }

    /// Whether the browser closed the connection (or it broke).
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// The next event (kept or new) until `deadline`; None past it or when the connection closed.
    pub async fn next_event(&mut self, deadline: Instant) -> Option<Event> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Some(event);
            }
            match self.read(deadline).await {
                Some(Ok(value)) => self.absorb(value).await,
                _ => return None,
            }
        }
    }

    /// MC-164: from now on a watched tab's top-frame navigation is let through only where `allows` says (MC-7's preview does the same
    /// in its own loop). Frames are named with [`Cdp::watch_frame`].
    pub fn guard(&mut self, allows: Allows) {
        self.guard = Some(Guard { allows, frames: HashSet::new(), blocked: Vec::new() });
    }

    pub fn watch_frame(&mut self, frame: &str) {
        if let Some(guard) = self.guard.as_mut() {
            guard.frames.insert(frame.to_string());
        }
    }

    /// The addresses a guard refused since the last call.
    pub fn take_blocked(&mut self) -> Vec<String> {
        self.guard.as_mut().map(|g| std::mem::take(&mut g.blocked)).unwrap_or_default()
    }

    /// An event read while waiting: a paused request is answered here (never left waiting), any other is kept.
    async fn absorb(&mut self, value: Value) {
        if value["method"] == "Fetch.requestPaused"
            && let Some(guard) = self.guard.as_mut()
        {
            let url = value["params"]["request"]["url"].as_str().unwrap_or_default().to_string();
            let top = value["params"]["frameId"].as_str().is_some_and(|f| guard.frames.contains(f));
            let allowed = !top || (guard.allows)(&url);
            if !allowed {
                guard.blocked.push(url);
            }
            let session = value["sessionId"].as_str().map(str::to_string);
            let mut params = json!({ "requestId": value["params"]["requestId"] });
            let method = if allowed {
                "Fetch.continueRequest"
            } else {
                params["errorReason"] = json!("BlockedByClient");
                "Fetch.failRequest"
            };
            let _ = self.send(session.as_deref(), method, params).await;
            return;
        }
        self.keep(value);
    }

    fn keep(&mut self, value: Value) {
        let Some(method) = value["method"].as_str() else { return };
        if self.events.len() >= MAXIMUM_EVENTS {
            self.events.pop_front();
        }
        let session = value["sessionId"].as_str().map(str::to_string);
        self.events.push_back((session, method.to_string(), value["params"].clone()));
    }

    /// One JSON message until `deadline`: None past it, Err when the connection broke.
    async fn read(&mut self, deadline: Instant) -> Option<Result<Value, String>> {
        loop {
            if self.closed {
                return Some(Err("the browser closed the connection".into()));
            }
            let avail = tokio::time::timeout_at(deadline, self.reader.fill_buf()).await.ok()?;
            match avail {
                Ok([]) | Err(_) => {
                    self.closed = true;
                    return Some(Err("the browser closed the connection".into()));
                }
                Ok(chunk) => {
                    if let Some(nul) = chunk.iter().position(|&b| b == 0) {
                        if self.partial.len() + nul > MAXIMUM_MESSAGE {
                            self.reader.consume(nul + 1);
                            self.closed = true;
                            return Some(Err("the browser sent a message that is too long".into()));
                        }
                        self.partial.extend_from_slice(&chunk[..nul]);
                        self.reader.consume(nul + 1);
                        let parsed = serde_json::from_slice::<Value>(&self.partial);
                        self.partial.clear();
                        if let Ok(value) = parsed {
                            return Some(Ok(value));
                        }
                    } else {
                        let len = chunk.len();
                        if self.partial.len() + len > MAXIMUM_MESSAGE {
                            self.reader.consume(len);
                            self.closed = true;
                            return Some(Err("the browser sent a message that is too long".into()));
                        }
                        self.partial.extend_from_slice(chunk);
                        self.reader.consume(len);
                    }
                }
            }
        }
    }

    /// Lets go of the pipe: the browser reads its end and stops reading.
    pub async fn close(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(1), self.writer.shutdown()).await;
    }
}

/// How long one page may take: loading, then a moment for late errors.
#[derive(Debug, Clone, Copy)]
pub struct PageLimits {
    pub load: Duration,
    pub settle: Duration,
}

/// MC-164: how a page is shown: the screen's size and the colour theme, and the size above which a PNG is sent as a JPEG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub phone: bool,
    pub dark: bool,
    pub png_limit: usize,
}

impl Look {
    /// A desktop window in the light theme.
    pub const DEFAULT: Look = Look { phone: false, dark: false, png_limit: PNG_LIMIT };

    /// `viewport` ("desktop" or "phone") and `theme` ("light" or "dark") as the tool's arguments give them.
    pub fn named(viewport: Option<&str>, theme: Option<&str>) -> Look {
        Look { phone: viewport == Some("phone"), dark: theme == Some("dark"), ..Look::DEFAULT }
    }
}

/// The most a PNG screenshot may weigh before the answer carries a JPEG of the page instead (a few hundred KB of base64 is what an
/// agent's context takes in one picture).
pub const PNG_LIMIT: usize = 600 * 1024;

/// A page's screenshot: the PNG (kept on disk for the card) and, when it is above [`Look::png_limit`], a smaller JPEG for the agent.
pub struct Shot {
    pub png: Vec<u8>,
    pub jpeg: Option<Vec<u8>>,
}

/// Visits `url` in a new tab of the browser behind `cdp` and reads what it saw. The tab is closed afterwards. A page that cannot be
/// visited says why in its `error`; the screenshot comes back beside the findings. When `allows` is given the tab's top frame may
/// go only where it says (a redirect or a script that sends it elsewhere is refused and is the page's error).
pub async fn check_page(cdp: &mut Cdp, url: &str, limits: PageLimits, look: Look, allows: Option<Allows>) -> (PageFindings, Option<Shot>) {
    let mut page = PageFindings { url: url.to_string(), ..PageFindings::default() };
    let deadline = Instant::now() + limits.load + limits.settle + Duration::from_secs(5);
    let short = || Instant::now() + Duration::from_secs(5);
    let target = match cdp.call(None, "Target.createTarget", json!({ "url": "about:blank" }), short()).await {
        Ok(created) => created["targetId"].as_str().unwrap_or_default().to_string(),
        Err(error) => {
            page.error = Some(error);
            return (page, None);
        }
    };
    let session = match cdp.call(None, "Target.attachToTarget", json!({ "targetId": target, "flatten": true }), short()).await {
        Ok(attached) => attached["sessionId"].as_str().unwrap_or_default().to_string(),
        Err(error) => {
            page.error = Some(error);
            let _ = cdp.call(None, "Target.closeTarget", json!({ "targetId": target }), short()).await;
            return (page, None);
        }
    };
    if let Some(allows) = allows {
        cdp.guard(allows);
    }
    let screenshot = visit(cdp, &session, &mut page, url, limits, look, deadline).await;
    for blocked in cdp.take_blocked() {
        let reason = format!("the page went to {blocked}, which is outside this worktree's addresses: refused");
        page.error = Some(match page.error.take() {
            Some(first) => format!("{first}; {reason}"),
            None => reason,
        });
    }
    cdp.guard = None;
    let _ = cdp.call(None, "Target.closeTarget", json!({ "targetId": target }), short()).await;
    (page, screenshot)
}

async fn visit(
    cdp: &mut Cdp,
    session: &str,
    page: &mut PageFindings,
    url: &str,
    limits: PageLimits,
    look: Look,
    deadline: Instant,
) -> Option<Shot> {
    let s = Some(session);
    for method in ["Runtime.enable", "Log.enable", "Network.enable", "Page.enable"] {
        if let Err(error) = cdp.call(s, method, json!({}), deadline).await {
            page.error = Some(error);
            return None;
        }
    }
    // MC-164: the screen's size and theme.
    let (width, height) = if look.phone { (390, 844) } else { (1280, 800) };
    let metrics = json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": look.phone });
    let media = json!({ "features": [{ "name": "prefers-color-scheme", "value": if look.dark { "dark" } else { "light" } }] });
    for (method, params) in [("Emulation.setDeviceMetricsOverride", metrics), ("Emulation.setEmulatedMedia", media)] {
        if let Err(error) = cdp.call(s, method, params, deadline).await {
            page.error = Some(error);
            return None;
        }
    }
    if cdp.guard.is_some() {
        let tree = cdp.call(s, "Page.getFrameTree", json!({}), deadline).await;
        match tree.ok().and_then(|t| t["frameTree"]["frame"]["id"].as_str().map(str::to_string)) {
            Some(frame) => cdp.watch_frame(&frame),
            None => {
                page.error = Some("the page's frame is unknown, so its navigations cannot be checked".into());
                return None;
            }
        }
        let patterns = json!({ "patterns": [{ "urlPattern": "*", "resourceType": "Document", "requestStage": "Request" }] });
        if let Err(error) = cdp.call(s, "Fetch.enable", patterns, deadline).await {
            page.error = Some(error);
            return None;
        }
    }
    let mut requests: HashMap<String, (String, String)> = HashMap::new();
    match cdp.call(s, "Page.navigate", json!({ "url": url }), deadline).await {
        Ok(answer) => {
            if let Some(error) = answer["errorText"].as_str().filter(|e| !e.is_empty()) {
                page.error = Some(format!("{error} ({url})"));
            }
        }
        Err(error) => {
            page.error = Some(error);
            return None;
        }
    }
    // The load, then a moment for what the page does after it.
    let load_by = (Instant::now() + limits.load).min(deadline);
    let mut settle_by: Option<Instant> = None;
    loop {
        let until = settle_by.unwrap_or(load_by);
        let Some((from, method, params)) = cdp.next_event(until).await else {
            if settle_by.is_none() && !page.loaded && page.error.is_none() {
                page.error = Some(format!("the page did not finish loading within {} s", limits.load.as_secs()));
            }
            break;
        };
        if from.as_deref() != Some(session) {
            continue;
        }
        if method == "Page.loadEventFired" {
            page.loaded = true;
            settle_by = Some((Instant::now() + limits.settle).min(deadline));
            continue;
        }
        page.observe(&method, &params, &mut requests);
    }
    if let Ok(tree) = cdp.call(s, "Accessibility.getFullAXTree", json!({}), deadline).await {
        page.read_accessibility(tree["nodes"].as_array().map(Vec::as_slice).unwrap_or_default());
    }
    use base64::Engine as _;
    let decode = |shot: &Value| base64::engine::general_purpose::STANDARD.decode(shot["data"].as_str()?).ok();
    let png =
        decode(&cdp.call(s, "Page.captureScreenshot", json!({ "format": "png", "captureBeyondViewport": false }), deadline).await.ok()?)?;
    // A picture above the limit is sent as a JPEG of the same page; the PNG stays for the card.
    let jpeg = if png.len() > look.png_limit {
        let params = json!({ "format": "jpeg", "quality": 70, "captureBeyondViewport": false });
        cdp.call(s, "Page.captureScreenshot", params, deadline).await.ok().as_ref().and_then(decode)
    } else {
        None
    };
    Some(Shot { png, jpeg })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::DuplexStream;

    /// A message as the fake browser reads it: JSON ended by NUL.
    async fn receive(reader: &mut BufReader<tokio::io::ReadHalf<DuplexStream>>) -> Option<Value> {
        let mut bytes = Vec::new();
        reader.read_until(0, &mut bytes).await.ok().filter(|n| *n > 0)?;
        bytes.pop();
        serde_json::from_slice(&bytes).ok()
    }

    async fn transmit(writer: &mut tokio::io::WriteHalf<DuplexStream>, value: Value) -> bool {
        let mut bytes = value.to_string().into_bytes();
        bytes.push(0);
        writer.write_all(&bytes).await.is_ok()
    }

    /// A fake browser: answers each call it knows, and on `Page.navigate` sends the page's events before the load.
    async fn fake_browser(
        stream: DuplexStream,
        hang_on_navigate: bool,
        redirect: bool,
        big_png: bool,
        log: Arc<std::sync::Mutex<Vec<Value>>>,
    ) {
        let (read, mut write) = tokio::io::split(stream);
        let mut read = BufReader::new(read);
        while let Some(call) = receive(&mut read).await {
            let id = call["id"].clone();
            let session = call["sessionId"].clone();
            let method = call["method"].as_str().unwrap_or_default().to_string();
            log.lock().unwrap().push(call.clone());
            let event = |method: &str, params: Value| json!({ "method": method, "params": params, "sessionId": "S1" });
            let result = match method.as_str() {
                "Target.createTarget" => json!({ "targetId": "T1" }),
                "Target.attachToTarget" => json!({ "sessionId": "S1" }),
                "Page.navigate" => {
                    assert_eq!(session, "S1");
                    let url = call["params"]["url"].as_str().unwrap().to_string();
                    if redirect {
                        // The page's request, then a redirect off the worktree's ports and a sub-frame's request, all paused.
                        for (request, frame) in
                            [(&url, "F"), (&"http://evil.example/".to_string(), "F"), (&"http://127.0.0.1:1/ad".to_string(), "G")]
                        {
                            let paused = json!({"method": "Fetch.requestPaused", "sessionId": "S1", "params": {"requestId": format!("r-{request}"), "frameId": frame, "request": {"url": request}}});
                            transmit(&mut write, paused).await;
                        }
                    }
                    transmit(&mut write, json!({"id": id, "result": {"frameId": "F"}})).await;
                    if hang_on_navigate {
                        continue;
                    }
                    // Another tab's event is not this page's.
                    let other = json!({"method": "Runtime.exceptionThrown", "params": {"exceptionDetails": {"text": "elsewhere"}}, "sessionId": "S2"});
                    transmit(&mut write, other).await;
                    for (m, p) in [
                        ("Network.requestWillBeSent", json!({"requestId": "1", "request": {"method": "GET", "url": url}})),
                        (
                            "Network.responseReceived",
                            json!({"requestId": "1", "type": "Document", "response": {"status": 200, "url": url}}),
                        ),
                        ("Runtime.consoleAPICalled", json!({"type": "error", "args": [{"type": "string", "value": "boom"}]})),
                        (
                            "Network.requestWillBeSent",
                            json!({"requestId": "2", "request": {"method": "GET", "url": "http://127.0.0.1:1/api"}}),
                        ),
                        (
                            "Network.responseReceived",
                            json!({"requestId": "2", "type": "Fetch", "response": {"status": 404, "url": "http://127.0.0.1:1/api"}}),
                        ),
                        ("Page.loadEventFired", json!({"timestamp": 1})),
                        (
                            "Runtime.exceptionThrown",
                            json!({"exceptionDetails": {"text": "Uncaught", "exception": {"description": "Error: late"}}}),
                        ),
                    ] {
                        transmit(&mut write, event(m, p)).await;
                    }
                    continue;
                }
                "Accessibility.getFullAXTree" => json!({ "nodes": [
                    {"nodeId": "1", "role": {"value": "RootWebArea"}, "name": {"value": "Fake"}},
                    {"nodeId": "2", "parentId": "1", "role": {"value": "button"}, "name": {"value": ""}},
                ]}),
                "Page.getFrameTree" => json!({ "frameTree": { "frame": { "id": "F" } } }),
                "Page.captureScreenshot" if call["params"]["format"] == "jpeg" => json!({ "data": "/9j/4AAQ" }),
                "Page.captureScreenshot" if big_png => json!({ "data": "iVBORw0KGgoAAAAAAAAAAAAA" }),
                "Page.captureScreenshot" => json!({ "data": "iVBORw0KGgo=" }),
                "Unknown.method" => {
                    transmit(&mut write, json!({"id": id, "error": {"code": -32601, "message": "'Unknown.method' wasn't found"}})).await;
                    continue;
                }
                _ => json!({}),
            };
            if !transmit(&mut write, json!({"id": id, "result": result})).await {
                return;
            }
        }
    }

    fn start(hang: bool) -> Cdp {
        start_with(hang, false, false).0
    }

    /// A client of a fake browser and the calls the browser received.
    fn start_with(hang: bool, redirect: bool, big_png: bool) -> (Cdp, Arc<std::sync::Mutex<Vec<Value>>>) {
        let (app, browser) = tokio::io::duplex(1 << 20);
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        tokio::spawn(fake_browser(browser, hang, redirect, big_png, log.clone()));
        let (read, write) = tokio::io::split(app);
        (Cdp::over_pipe(Box::new(read), Box::new(write)), log)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_page_is_visited_and_its_findings_and_screenshot_read() {
        let mut cdp = start(false);
        let limits = PageLimits { load: Duration::from_secs(5), settle: Duration::from_millis(300) };
        let (page, shot) = check_page(&mut cdp, "http://127.0.0.1:4100/", limits, Look::DEFAULT, None).await;
        assert!(page.loaded && page.error.is_none(), "{page:?}");
        assert_eq!(page.status, Some(200));
        assert_eq!(page.console_errors, ["boom"]);
        assert_eq!(page.exceptions, ["Error: late"], "an error just after the load is caught, another tab's is not");
        assert_eq!(page.failed_requests, ["404 GET http://127.0.0.1:1/api"]);
        assert_eq!(page.accessibility, ["RootWebArea \"Fake\"", "  [e1] button"]);
        assert_eq!(page.unnamed_controls, ["button"]);
        let shot = shot.unwrap();
        assert_eq!(shot.png, [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert!(shot.jpeg.is_none(), "a small PNG is sent as it is");

        let error = cdp.call(None, "Unknown.method", json!({}), Instant::now() + Duration::from_secs(2)).await.unwrap_err();
        assert!(error.contains("wasn't found"), "{error}");
        cdp.close().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_page_that_never_loads_ends_at_its_limit() {
        let mut cdp = start(true);
        let began = std::time::Instant::now();
        let limits = PageLimits { load: Duration::from_millis(400), settle: Duration::from_millis(100) };
        let (page, _) = check_page(&mut cdp, "http://127.0.0.1:4100/", limits, Look::DEFAULT, None).await;
        assert!(!page.loaded);
        assert!(page.error.as_deref().is_some_and(|e| e.contains("did not finish loading")), "{page:?}");
        assert!(page.problems() > 0, "a page that does not load fails the check");
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    /// MC-7: a call sent without waiting leaves its answer unread as no event, and a browser that goes is noticed.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_sent_call_is_not_waited_for_and_a_closed_browser_is_noticed() {
        let (app, browser) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(browser);
            let mut read = BufReader::new(read);
            if let Some(call) = receive(&mut read).await {
                transmit(&mut write, json!({ "id": call["id"], "result": {} })).await;
                transmit(&mut write, json!({ "method": "Page.loadEventFired", "params": {}, "sessionId": "S1" })).await;
            }
            // Dropping both halves is the browser going.
        });
        let (read, write) = tokio::io::split(app);
        let mut cdp = Cdp::over_pipe(Box::new(read), Box::new(write));
        cdp.send(Some("S1"), "Page.navigate", json!({ "url": "http://localhost:41000/" })).await.unwrap();
        let (session, method, _) = cdp.next_event(Instant::now() + Duration::from_secs(5)).await.unwrap();
        assert_eq!((session.as_deref(), method.as_str()), (Some("S1"), "Page.loadEventFired"), "the answer is no event");
        assert!(!cdp.closed());
        assert!(cdp.next_event(Instant::now() + Duration::from_secs(5)).await.is_none());
        assert!(cdp.closed(), "the browser went");
    }

    /// A message cut by the end of a wait is not lost: the rest completes it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_split_across_reads_is_read_whole() {
        let (app, browser) = tokio::io::duplex(1 << 16);
        let (read, write) = tokio::io::split(app);
        let mut cdp = Cdp::over_pipe(Box::new(read), Box::new(write));
        let (_browser_read, mut browser_write) = tokio::io::split(browser);
        browser_write.write_all(br#"{"method":"Page.loadEv"#).await.unwrap();
        assert!(cdp.next_event(Instant::now() + Duration::from_millis(100)).await.is_none(), "half a message is no event");
        assert!(!cdp.closed());
        browser_write.write_all(b"entFired\",\"params\":{},\"sessionId\":\"S1\"}\0").await.unwrap();
        let (_, method, _) = cdp.next_event(Instant::now() + Duration::from_secs(2)).await.unwrap();
        assert_eq!(method, "Page.loadEventFired");
    }

    fn local_only() -> Allows {
        Arc::new(|url: &str| url.starts_with("http://127.0.0.1:4100/"))
    }

    /// MC-164: a redirect or script that sends the tab's top frame off the worktree is refused and fails the page; a sub-frame's
    /// request and the page's own go on.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_top_frame_that_goes_elsewhere_is_refused_and_the_page_fails() {
        let (mut cdp, log) = start_with(false, true, false);
        let limits = PageLimits { load: Duration::from_secs(5), settle: Duration::from_millis(300) };
        let (page, _) = check_page(&mut cdp, "http://127.0.0.1:4100/", limits, Look::DEFAULT, Some(local_only())).await;
        let calls = log.lock().unwrap().clone();
        let answered: Vec<(String, String)> = calls
            .iter()
            .filter(|c| c["method"].as_str().is_some_and(|m| m.starts_with("Fetch.") && m != "Fetch.enable"))
            .map(|c| (c["method"].as_str().unwrap().to_string(), c["params"]["requestId"].as_str().unwrap().to_string()))
            .collect();
        assert_eq!(
            answered,
            [
                ("Fetch.continueRequest".to_string(), "r-http://127.0.0.1:4100/".to_string()),
                ("Fetch.failRequest".to_string(), "r-http://evil.example/".to_string()),
                ("Fetch.continueRequest".to_string(), "r-http://127.0.0.1:1/ad".to_string()),
            ]
        );
        assert!(page.error.as_deref().is_some_and(|e| e.contains("http://evil.example/") && e.contains("refused")), "{page:?}");
        assert!(page.problems() > 0, "a page that leaves the worktree fails the check");
        assert!(calls.iter().any(|c| c["method"] == "Fetch.enable"), "Document requests are paused");
    }

    /// MC-164: without a guard no request is paused and nothing is asked of the browser about navigations.
    #[tokio::test(flavor = "multi_thread")]
    async fn without_a_guard_no_request_is_paused() {
        let (mut cdp, log) = start_with(false, false, false);
        let limits = PageLimits { load: Duration::from_secs(5), settle: Duration::from_millis(100) };
        let _ = check_page(&mut cdp, "http://127.0.0.1:4100/", limits, Look::DEFAULT, None).await;
        assert!(!log.lock().unwrap().iter().any(|c| c["method"] == "Fetch.enable"));
    }

    /// MC-164: the screen's size and theme are asked of the browser; a PNG above the limit also comes as a JPEG.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_screen_size_and_theme_are_set_and_a_large_png_comes_as_a_jpeg_too() {
        let (mut cdp, log) = start_with(false, false, true);
        let limits = PageLimits { load: Duration::from_secs(5), settle: Duration::from_millis(100) };
        let look = Look { png_limit: 10, ..Look::named(Some("phone"), Some("dark")) };
        let (_, shot) = check_page(&mut cdp, "http://127.0.0.1:4100/", limits, look, None).await;
        let shot = shot.unwrap();
        assert_eq!(shot.png.len(), 18);
        assert_eq!(shot.jpeg.as_deref(), Some(&[0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10][..]));
        let calls = log.lock().unwrap().clone();
        let metrics = calls.iter().find(|c| c["method"] == "Emulation.setDeviceMetricsOverride").unwrap();
        assert_eq!((metrics["params"]["width"].as_i64(), metrics["params"]["mobile"].as_bool()), (Some(390), Some(true)));
        let media = calls.iter().find(|c| c["method"] == "Emulation.setEmulatedMedia").unwrap();
        assert_eq!(media["params"]["features"][0]["value"], "dark");
        assert_eq!(Look::named(None, None), Look::DEFAULT, "desktop and light by default");
    }
}
