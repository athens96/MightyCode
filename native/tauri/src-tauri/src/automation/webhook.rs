//! MC-32's generic webhook listener: off by default, on `127.0.0.1:<port>` only (never another address). A trigger's address is
//! `http://127.0.0.1:<port>/hooks/<id>` (`id`: 16 hex digits of the trigger's key). Each POST must be signed with the trigger's own
//! secret (kept in the OS keychain): `X-Mighty-Signature-256: sha256=<hex HMAC-SHA256 of the body>` (GitHub's
//! `X-Hub-Signature-256` is read too). The body is capped at [`MAX_BODY`]; a delivery id (`X-Mighty-Delivery`, `X-GitHub-Delivery`,
//! else the body's hash) seen before is answered and dropped. People who want the outside world to reach it put their own tunnel in
//! front; the app never opens one.
//!
//! MC-144: a sender may sign the time too: `X-Mighty-Timestamp: <unix seconds>` with the signature over `<seconds>.<body>`; one more
//! than [`MAX_SKEW`] away is refused, and so is every unsigned time where the app asks for one. What the signature covers is
//! remembered along with the delivery id (which it does not cover), so a request caught on its way is not taken again under another
//! id; the app keeps both across a restart ([`Router::first`]). A secret being replaced is taken beside the new one for a while
//! ([`Router::secrets`]). A trigger takes at most [`MAX_AN_HOUR`] deliveries an hour (429 past it), and what is refused is counted
//! for its row ([`Router::refused`]).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mighty_core::automation::watch::Seen;
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

/// The largest body taken, and the largest head (request line and headers).
pub const MAX_BODY: usize = 256 * 1024;
const MAX_HEAD: usize = 16 * 1024;
/// How long a connection may take to send its request.
const READ_TIMEOUT: Duration = Duration::from_secs(10);
/// The most connections served at once.
const AT_ONCE: usize = 8;
/// MC-144: how far from now a signed time may be.
pub const MAX_SKEW: i64 = 5 * 60;
/// MC-144: the most deliveries one trigger takes an hour.
pub const MAX_AN_HOUR: usize = 120;

const HOUR: Duration = Duration::from_secs(60 * 60);

/// HMAC-SHA256 (RFC 2104).
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner);
    outer.finalize().into()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `header` (`sha256=<hex>`) is the body's signature under `secret`; compared in constant time.
pub fn verify(secret: &str, body: &[u8], header: &str) -> bool {
    let Some(given) = header.trim().strip_prefix("sha256=") else { return false };
    let expected = hex(&hmac_sha256(secret.as_bytes(), body));
    let given = given.trim().to_ascii_lowercase();
    if given.len() != expected.len() {
        return false;
    }
    given.bytes().zip(expected.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// MC-144: whether `timestamp` (unix seconds) is close enough to `now`.
pub fn timely(timestamp: &str, now: i64) -> bool {
    let digits = !timestamp.is_empty() && timestamp.len() <= 12 && timestamp.bytes().all(|b| b.is_ascii_digit());
    digits && timestamp.parse::<i64>().is_ok_and(|at| (now - at).abs() <= MAX_SKEW)
}

/// MC-144: what a signature covers: the body, or `<timestamp>.<body>`.
fn signed_bytes(timestamp: Option<&str>, body: &[u8]) -> Vec<u8> {
    match timestamp {
        Some(at) => [at.as_bytes(), b".", body].concat(),
        None => body.to_vec(),
    }
}

/// MC-144: whether a body is what a signed time covers (`<seconds>.<body>`): sent without its time it would pass as a body of its
/// own, whenever and however often, so it is taken as none.
fn looks_timed(body: &[u8]) -> bool {
    let digits = body.iter().take_while(|b| b.is_ascii_digit()).count();
    (1..=12).contains(&digits) && body.get(digits) == Some(&b'.')
}

/// A trigger's path id: 16 hex digits of its key.
pub fn path_id(key: &str) -> String {
    hex(&Sha256::digest(key.as_bytes()))[..16].to_string()
}

/// A new secret: 64 hex digits.
pub fn new_secret() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// A delivery that passed its checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub id: String,
    pub delivery: String,
    /// `X-Mighty-Event` or `X-GitHub-Event`, if sent.
    pub event: Option<String>,
    pub body: Vec<u8>,
}

/// MC-144: why a call was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No signature, or not this trigger's.
    Signature,
    /// No signed time where one is asked for, or one too far from now.
    Time,
    /// Past [`MAX_AN_HOUR`].
    TooMany,
}

/// What the listener asks of the app.
pub trait Router: Send + Sync {
    /// The secret of the trigger at `id`, if one is listening there.
    fn secret(&self, id: &str) -> Option<String>;
    /// A checked, new delivery.
    fn deliver(&self, delivery: Delivery);
    /// MC-144: every secret taken now: its own, and the one it replaced a short while ago.
    fn secrets(&self, id: &str) -> Vec<String> {
        self.secret(id).into_iter().collect()
    }
    /// MC-144: whether the trigger at `id` takes only calls with a signed time.
    fn timestamp_required(&self, _id: &str) -> bool {
        false
    }
    /// MC-148: whether the calls at `id` are told apart by their bodies (GitHub's each have their own ids and times), whatever header
    /// brings the signature: the same one under the app's own header is the same call.
    fn told_by_body(&self, _id: &str) -> bool {
        false
    }
    /// MC-144: whether none of `keys` was seen before this run of the app; they are kept either way.
    fn first(&self, _id: &str, _keys: &[String]) -> bool {
        true
    }
    /// MC-144: a call to the trigger at `id` was refused.
    fn refused(&self, _id: &str, _why: Refusal) {}
}

/// The ids each trigger has seen, shared by the connections.
#[derive(Default)]
pub struct Deliveries {
    seen: Mutex<HashMap<String, Seen>>,
    /// MC-144: when each trigger's deliveries of the last hour came.
    taken: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Deliveries {
    fn first(&self, id: &str, delivery: &str) -> bool {
        self.seen.lock().unwrap_or_else(|p| p.into_inner()).entry(id.to_string()).or_default().first(delivery)
    }

    /// MC-144: whether none of `keys` was seen; all are kept.
    fn first_of(&self, id: &str, keys: &[String]) -> bool {
        // Every key is kept, the first one seen or not.
        keys.iter().filter(|key| self.first(id, key)).count() == keys.len()
    }

    /// MC-144: whether the trigger at `id` may take one more at `now`.
    fn room(&self, id: &str, now: Instant) -> bool {
        let mut taken = self.taken.lock().unwrap_or_else(|p| p.into_inner());
        let times = taken.entry(id.to_string()).or_default();
        while times.front().is_some_and(|at| now.duration_since(*at) >= HOUR) {
            times.pop_front();
        }
        times.len() < MAX_AN_HOUR
    }

    /// MC-144: one taken at `now`.
    fn take(&self, id: &str, now: Instant) {
        self.taken.lock().unwrap_or_else(|p| p.into_inner()).entry(id.to_string()).or_default().push_back(now);
    }
}

/// The request as read: method, path, headers (lower-case names) and body; or the status to answer.
struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn read_request(stream: &mut TcpStream) -> Result<Request, u16> {
    let mut buffer = Vec::with_capacity(2048);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if buffer.len() > MAX_HEAD {
            return Err(431);
        }
        let read = stream.read(&mut chunk).await.map_err(|_| 400u16)?;
        if read == 0 {
            return Err(400);
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    let head = std::str::from_utf8(&buffer[..head_end]).map_err(|_| 400u16)?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
    let mut headers = HashMap::new();
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(400u16)?;
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
    }
    if method != "POST" {
        return Err(405);
    }
    if headers.contains_key("transfer-encoding") {
        return Err(411);
    }
    let length: usize = headers.get("content-length").and_then(|l| l.parse().ok()).ok_or(411u16)?;
    if length > MAX_BODY {
        return Err(413);
    }
    let mut body = buffer[head_end + 4..].to_vec();
    if body.len() > length {
        return Err(400);
    }
    while body.len() < length {
        let read = stream.read(&mut chunk).await.map_err(|_| 400u16)?;
        if read == 0 {
            return Err(400);
        }
        body.extend_from_slice(&chunk[..read]);
        if body.len() > length {
            return Err(400);
        }
    }
    Ok(Request { method, path, headers, body })
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    }
}

async fn answer(stream: &mut TcpStream, status: u16, text: &str) {
    let response = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        reason(status),
        text.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
    // A lingering close: what the client still sends (a refused body) is read and dropped for a moment, so the answer is not lost
    // to a reset.
    let mut sink = vec![0u8; 8192];
    let _ = tokio::time::timeout(Duration::from_secs(1), async {
        let mut drained = 0usize;
        while drained < MAX_BODY {
            match stream.read(&mut sink).await {
                Ok(0) | Err(_) => break,
                Ok(read) => drained += read,
            }
        }
    })
    .await;
}

/// One connection: read, check, deliver.
async fn serve_one(mut stream: TcpStream, router: Arc<dyn Router>, deliveries: Arc<Deliveries>) {
    let request = match tokio::time::timeout(READ_TIMEOUT, read_request(&mut stream)).await {
        Ok(Ok(request)) => request,
        Ok(Err(status)) => return answer(&mut stream, status, reason(status)).await,
        Err(_) => return answer(&mut stream, 400, "timeout").await,
    };
    debug_assert_eq!(request.method, "POST");
    let Some(id) = request.path.strip_prefix("/hooks/").map(|p| p.split('?').next().unwrap_or("").to_string()) else {
        return answer(&mut stream, 404, "not found").await;
    };
    let secrets = router.secrets(&id);
    if secrets.is_empty() {
        return answer(&mut stream, 404, "not found").await;
    }
    let refuse = |why: Refusal, status: u16, words: &'static str| {
        router.refused(&id, why);
        (status, words)
    };
    let (own, hub) = (request.headers.get("x-mighty-signature-256"), request.headers.get("x-hub-signature-256"));
    // Only the app's own signature may carry a time: GitHub's is over the body alone.
    let timestamp = request.headers.get("x-mighty-timestamp").map(|t| t.trim()).filter(|_| own.is_some());
    let signed = signed_bytes(timestamp, &request.body);
    let signature = own.or(hub);
    if !signature.is_some_and(|s| secrets.iter().any(|secret| verify(secret, &signed, s))) {
        let (status, words) = refuse(Refusal::Signature, 401, "bad signature");
        return answer(&mut stream, status, words).await;
    }
    let timely = match timestamp {
        Some(at) => timely(at, chrono::Utc::now().timestamp()),
        None => !router.timestamp_required(&id) && !looks_timed(&request.body),
    };
    if !timely {
        let (status, words) = refuse(Refusal::Time, 401, "bad timestamp");
        return answer(&mut stream, status, words).await;
    }
    let delivery = ["x-mighty-delivery", "x-github-delivery"]
        .iter()
        .find_map(|h| request.headers.get(*h))
        .map(|d| d.chars().filter(|c| !c.is_control()).take(120).collect::<String>())
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| hex(&Sha256::digest(&request.body)));
    // The delivery id is the sender's word; a signed time and GitHub's bodies (each has its own ids and times) are told apart by
    // what was signed as well.
    let mut keys = vec![delivery.clone()];
    if timestamp.is_some() || own.is_none() || router.told_by_body(&id) {
        keys.push(format!("signed:{}", hex(&Sha256::digest(&signed))));
    }
    // Refused before it is remembered, so the sender may send it again later; a duplicate uses up nothing.
    let now = Instant::now();
    if !deliveries.room(&id, now) {
        let (status, words) = refuse(Refusal::TooMany, 429, "too many this hour");
        return answer(&mut stream, status, words).await;
    }
    if !deliveries.first_of(&id, &keys) || !router.first(&id, &keys) {
        return answer(&mut stream, 200, "duplicate").await;
    }
    deliveries.take(&id, now);
    let event = ["x-mighty-event", "x-github-event"]
        .iter()
        .find_map(|h| request.headers.get(*h))
        .map(|e| e.chars().filter(|c| !c.is_control()).take(80).collect());
    router.deliver(Delivery { id, delivery, event, body: request.body });
    answer(&mut stream, 202, "accepted").await;
}

/// Binds `127.0.0.1:port` (0: any free port); the listener and the port it got.
pub async fn bind(port: u16) -> std::io::Result<(TcpListener, u16)> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

/// Serves `listener` until the task is dropped, at most [`AT_ONCE`] connections at a time.
pub async fn serve(listener: TcpListener, router: Arc<dyn Router>, deliveries: Arc<Deliveries>) {
    let slots = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    loop {
        let Ok((stream, peer)) = listener.accept().await else { continue };
        if !peer.ip().is_loopback() {
            continue;
        }
        let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
        let (router, deliveries) = (router.clone(), deliveries.clone());
        tokio::spawn(async move {
            serve_one(stream, router, deliveries).await;
            drop(slot);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test case 2.
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // Test case 6: a key longer than the block.
        assert_eq!(
            hex(&hmac_sha256(&[0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First")),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
        let body = br#"{"ref":"main"}"#;
        let signature = format!("sha256={}", hex(&hmac_sha256(b"s3cret", body)));
        assert!(verify("s3cret", body, &signature));
        assert!(verify("s3cret", body, &signature.to_ascii_uppercase().replace("SHA256=", "sha256=")));
        assert!(!verify("other", body, &signature));
        assert!(!verify("s3cret", b"{}", &signature));
        assert!(!verify("s3cret", body, &signature[..signature.len() - 1]));
        assert!(!verify("s3cret", body, "md5=abc"));
        assert_eq!(path_id("w1:app:t:deploy").len(), 16);
        assert_ne!(new_secret(), new_secret());
    }

    struct Fixed {
        delivered: Mutex<Vec<Delivery>>,
    }

    impl Router for Fixed {
        fn secret(&self, id: &str) -> Option<String> {
            (id == "abc").then(|| "s3cret".to_string())
        }
        fn deliver(&self, delivery: Delivery) {
            self.delivered.lock().unwrap().push(delivery);
        }
    }

    async fn post(port: u16, path: &str, headers: &[(&str, String)], body: &[u8], length: Option<usize>) -> u16 {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut head = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n", length.unwrap_or(body.len()));
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).await.unwrap();
        let _ = stream.write_all(body).await;
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer).await;
        answer.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0)
    }

    #[tokio::test]
    async fn the_listener_takes_signed_new_deliveries_only() {
        let router = Arc::new(Fixed { delivered: Mutex::new(vec![]) });
        let (listener, port) = bind(0).await.unwrap();
        let task = tokio::spawn(serve(listener, router.clone(), Arc::new(Deliveries::default())));
        let body = br#"{"action":"deployed"}"#;
        let signed = format!("sha256={}", hex(&hmac_sha256(b"s3cret", body)));
        let headers =
            vec![("X-Mighty-Signature-256", signed.clone()), ("X-Mighty-Delivery", "d-1".into()), ("X-Mighty-Event", "deploy".into())];
        assert_eq!(post(port, "/hooks/abc", &headers, body, None).await, 202);
        assert_eq!(post(port, "/hooks/abc", &headers, body, None).await, 200, "the same delivery again");
        // A wrong signature, no signature, an unknown trigger.
        let wrong = vec![("X-Mighty-Signature-256", format!("sha256={}", hex(&hmac_sha256(b"guess", body))))];
        assert_eq!(post(port, "/hooks/abc", &wrong, body, None).await, 401);
        assert_eq!(post(port, "/hooks/abc", &[], body, None).await, 401);
        assert_eq!(post(port, "/hooks/nope", &headers, body, None).await, 404);
        // GitHub's own header names work too; without a delivery id the body's hash dedupes.
        let github = vec![("X-Hub-Signature-256", signed.clone())];
        assert_eq!(post(port, "/hooks/abc", &github, body, None).await, 202);
        assert_eq!(post(port, "/hooks/abc", &github, body, None).await, 200);
        // An oversized body is refused before it is read.
        let big = vec![b'x'; 1024];
        assert_eq!(post(port, "/hooks/abc", &headers, &big, Some(MAX_BODY + 1)).await, 413);
        // Not a POST.
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream.write_all(b"GET /hooks/abc HTTP/1.1\r\n\r\n").await.unwrap();
        let mut text = String::new();
        let _ = stream.read_to_string(&mut text).await;
        assert!(text.starts_with("HTTP/1.1 405"), "{text}");

        let delivered = router.delivered.lock().unwrap().clone();
        assert_eq!(delivered.len(), 2);
        assert_eq!((delivered[0].delivery.as_str(), delivered[0].event.as_deref()), ("d-1", Some("deploy")));
        assert_eq!(delivered[0].body, body);
        assert_eq!(delivered[1].delivery.len(), 64, "the body's hash");
        task.abort();
    }

    /// MC-148: GitHub's body and signature, caught and sent again under the app's own header and new ids, are the same call.
    #[tokio::test]
    async fn a_caught_github_call_is_not_taken_again_under_another_header() {
        struct Github(Mutex<usize>);
        impl Router for Github {
            fn secret(&self, _id: &str) -> Option<String> {
                Some("s3cret".into())
            }
            fn told_by_body(&self, _id: &str) -> bool {
                true
            }
            fn deliver(&self, _delivery: Delivery) {
                *self.0.lock().unwrap() += 1;
            }
        }
        let router = Arc::new(Github(Mutex::default()));
        let (listener, port) = bind(0).await.unwrap();
        let task = tokio::spawn(serve(listener, router.clone(), Arc::new(Deliveries::default())));
        let body = br#"{"action":"opened","pull_request":{"number":7}}"#;
        let caught = format!("sha256={}", hex(&hmac_sha256(b"s3cret", body)));
        let call = |header: &'static str, id_header: &'static str, id: &str| vec![(header, caught.clone()), (id_header, id.to_string())];
        assert_eq!(post(port, "/hooks/abc", &call("X-Hub-Signature-256", "X-GitHub-Delivery", "g-1"), body, None).await, 202);
        assert_eq!(post(port, "/hooks/abc", &call("X-Hub-Signature-256", "X-GitHub-Delivery", "g-2"), body, None).await, 200);
        assert_eq!(post(port, "/hooks/abc", &call("X-Mighty-Signature-256", "X-Mighty-Delivery", "r-1"), body, None).await, 200);
        assert_eq!(*router.0.lock().unwrap(), 1);
        task.abort();
    }

    /// MC-144: a trigger that asks for a signed time, with an old secret still taken.
    struct Strict {
        delivered: Mutex<Vec<Delivery>>,
        refused: Mutex<Vec<Refusal>>,
        kept: Mutex<Vec<String>>,
    }

    impl Router for Strict {
        fn secret(&self, _id: &str) -> Option<String> {
            Some("new".into())
        }
        fn secrets(&self, _id: &str) -> Vec<String> {
            vec!["new".into(), "old".into()]
        }
        fn timestamp_required(&self, _id: &str) -> bool {
            true
        }
        fn first(&self, _id: &str, keys: &[String]) -> bool {
            let mut kept = self.kept.lock().unwrap();
            let fresh = !keys.iter().any(|k| kept.contains(k));
            kept.extend(keys.iter().cloned());
            fresh
        }
        fn refused(&self, _id: &str, why: Refusal) {
            self.refused.lock().unwrap().push(why);
        }
        fn deliver(&self, delivery: Delivery) {
            self.delivered.lock().unwrap().push(delivery);
        }
    }

    fn at(secret: &str, time: i64, body: &[u8], delivery: &str) -> Vec<(&'static str, String)> {
        let signed = signed_bytes(Some(&time.to_string()), body);
        vec![
            ("X-Mighty-Timestamp", time.to_string()),
            ("X-Mighty-Signature-256", format!("sha256={}", hex(&hmac_sha256(secret.as_bytes(), &signed)))),
            ("X-Mighty-Delivery", delivery.to_string()),
        ]
    }

    #[tokio::test]
    async fn a_signed_time_is_checked_and_a_caught_call_is_not_taken_again() {
        let router = Arc::new(Strict { delivered: Mutex::default(), refused: Mutex::default(), kept: Mutex::default() });
        let (listener, port) = bind(0).await.unwrap();
        let task = tokio::spawn(serve(listener, router.clone(), Arc::new(Deliveries::default())));
        let body = br#"{"a":1}"#;
        let now = chrono::Utc::now().timestamp();
        let first = at("new", now, body, "d-1");
        assert_eq!(post(port, "/hooks/abc", &first, body, None).await, 202);
        // The same call under another delivery id, which the signature does not cover.
        let mut again = first.clone();
        again[2].1 = "d-2".into();
        assert_eq!(post(port, "/hooks/abc", &again, body, None).await, 200);
        // The secret it replaced still works; another time is another call.
        assert_eq!(post(port, "/hooks/abc", &at("old", now - 1, body, "d-3"), body, None).await, 202);
        // Too old, a moved time, no time at all, and the time left off.
        assert_eq!(post(port, "/hooks/abc", &at("new", now - MAX_SKEW - 60, body, "d-4"), body, None).await, 401);
        let mut moved = at("new", now, body, "d-5");
        moved[0].1 = (now + 1).to_string();
        assert_eq!(post(port, "/hooks/abc", &moved, body, None).await, 401);
        let plain = format!("sha256={}", hex(&hmac_sha256(b"new", body)));
        assert_eq!(post(port, "/hooks/abc", &[("X-Mighty-Signature-256", plain.clone())], body, None).await, 401);
        assert_eq!(post(port, "/hooks/abc", &[("X-Hub-Signature-256", plain)], body, None).await, 401);
        assert_eq!(post(port, "/hooks/abc", &first[1..], body, None).await, 401);
        assert_eq!(router.delivered.lock().unwrap().len(), 2);
        use Refusal::{Signature, Time};
        assert_eq!(*router.refused.lock().unwrap(), vec![Time, Signature, Time, Time, Signature]);
        task.abort();
        // What was taken stays taken after a restart (the app's own memory).
        let (listener, port) = bind(0).await.unwrap();
        let task = tokio::spawn(serve(listener, router.clone(), Arc::new(Deliveries::default())));
        assert_eq!(post(port, "/hooks/abc", &first, body, None).await, 200);
        task.abort();
    }

    /// MC-144: a caught call with a signed time is not taken again as an untimed one whose body is what was signed.
    #[tokio::test]
    async fn what_a_signed_time_covered_is_no_body_of_its_own() {
        let router = Arc::new(Fixed { delivered: Mutex::new(vec![]) });
        let body = br#"{"a":1}"#;
        // Long past its five minutes by the time it is sent again.
        let caught = at("s3cret", chrono::Utc::now().timestamp() - 86_400, body, "d-1");
        let (time, signature) = (caught[0].1.clone(), caught[1].1.clone());
        let smuggled = [time.as_bytes(), b".", body].concat();
        let (listener, port) = bind(0).await.unwrap();
        let task = tokio::spawn(serve(listener, router.clone(), Arc::new(Deliveries::default())));
        assert_eq!(post(port, "/hooks/abc", &caught, body, None).await, 401, "too old as it was");
        for header in ["X-Mighty-Signature-256", "X-Hub-Signature-256"] {
            let again = [(header, signature.clone()), ("X-Mighty-Delivery", format!("new-{header}"))];
            assert_eq!(post(port, "/hooks/abc", &again, &smuggled, None).await, 401, "{header}");
        }
        assert!(router.delivered.lock().unwrap().is_empty());
        // An untimed body of its own is still taken.
        let plain = format!("sha256={}", hex(&hmac_sha256(b"s3cret", body)));
        assert_eq!(post(port, "/hooks/abc", &[("X-Mighty-Signature-256", plain)], body, None).await, 202);
        task.abort();
    }

    #[test]
    fn a_trigger_takes_so_many_an_hour() {
        let deliveries = Deliveries::default();
        let start = Instant::now();
        for _ in 0..MAX_AN_HOUR {
            assert!(deliveries.room("a", start));
            deliveries.take("a", start);
        }
        assert!(!deliveries.room("a", start));
        assert!(deliveries.room("b", start), "each its own");
        assert!(deliveries.room("a", start + HOUR));
        assert!(timely("1000", 1000 + MAX_SKEW) && !timely("1000", 1001 + MAX_SKEW) && timely("1300", 1000));
        assert!(!timely("", 0) && !timely("-5", 0) && !timely("1e3", 1000));
    }

    /// MC-144: past its calls an hour the listener refuses, hands nothing on, and remembers nothing of the refused call.
    #[tokio::test]
    async fn the_listener_refuses_calls_past_the_hours_limit() {
        let router = Arc::new(Strict { delivered: Mutex::default(), refused: Mutex::default(), kept: Mutex::default() });
        let deliveries = Arc::new(Deliveries::default());
        for _ in 1..MAX_AN_HOUR {
            deliveries.take("abc", Instant::now());
        }
        let (listener, port) = bind(0).await.unwrap();
        let task = tokio::spawn(serve(listener, router.clone(), deliveries));
        let now = chrono::Utc::now().timestamp();
        let last = at("new", now, b"{}", "d-1");
        assert_eq!(post(port, "/hooks/abc", &last, b"{}", None).await, 202, "the last of the hour");
        let over = at("new", now, b"[]", "d-2");
        assert_eq!(post(port, "/hooks/abc", &over, b"[]", None).await, 429);
        assert_eq!(router.delivered.lock().unwrap().len(), 1);
        assert_eq!(*router.refused.lock().unwrap(), vec![Refusal::TooMany]);
        assert!(!router.kept.lock().unwrap().contains(&"d-2".to_string()), "the sender may send it again later");
        assert_eq!(post(port, "/hooks/other", &over, b"[]", None).await, 202, "another trigger has its own");
        task.abort();
    }

    #[tokio::test]
    async fn the_listener_binds_loopback_only() {
        let (listener, port) = bind(0).await.unwrap();
        let address = listener.local_addr().unwrap();
        assert!(address.ip().is_loopback() && port == address.port());
    }
}
