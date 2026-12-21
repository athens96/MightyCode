//! A command is claimed before dispatch, even if its socket goes away during the call.
//! A crash between claim and completion leaves an unknown outcome, never permission to replay.
use super::*;
use crate::phone::router::WebRouter;
use crate::relay::connection::MobileReply;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use tokio::sync::Semaphore;

const RETENTION: i64 = 30 * 86400;
/// A refused action changed nothing. Its receipt only answers a lost response for a while.
const REFUSED_RETENTION: i64 = 3600;
const SWEEP_SECONDS: i64 = 3600;
const LIMIT: usize = 32_768;
/// One browser cannot use up the receipts of every other browser. At its limit its oldest finished receipts make room
/// (MC-513): they only answer a reply lost minutes ago. Only receipts still pending or of unknown outcome fill it up.
const DEVICE_LIMIT: usize = 4096;

#[derive(Serialize, Deserialize)]
pub(crate) enum Target {
    Workspace(String),
    Pane(String),
    Loop(String),
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Intent {
    pub target: Target,
    // A hash of the original request, independent of the browser and action ID.
    pub decision: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command {
    action_id: String,
    input: Map<String, Value>,
    bot: Option<BotTarget>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BotTarget {
    pane_id: String,
    job_key: Option<String>,
}

impl Command {
    // Keep the target in the action digest. Changing a selected bot or schedule
    // must conflict even when the user-visible names and operation are identical.
    fn bind(mut self, path: &str) -> Option<(String, Map<String, Value>)> {
        if self.input.contains_key("paneId") || self.input.contains_key("jobKey") {
            return None;
        }
        let for_bot = path.starts_with("/m1/bots/") || path.starts_with("/m1/bot-approvals/");
        if for_bot != self.bot.is_some() {
            return None;
        }
        if let Some(target) = self.bot {
            if target.pane_id.is_empty() || target.pane_id.len() > 128 {
                return None;
            }
            self.input.insert("paneId".into(), Value::String(target.pane_id));
            if let Some(id) = target.job_key {
                if id.is_empty() || id.len() > 1024 {
                    return None;
                }
                self.input.insert("jobKey".into(), Value::String(id));
            }
        }
        Some((self.action_id, self.input))
    }
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    created: i64,
    grant: String,
    digest: String,
    intent: Intent,
    completed: Option<Outcome>,
}

#[derive(Serialize, Deserialize)]
struct Outcome {
    status: u16,
    fields: Map<String, Value>,
}

impl Outcome {
    fn from_reply(reply: &MobileReply) -> Self {
        let mut fields = Map::new();
        // No command, answer text, question, prompt, report, credentials, path or error body on disk.
        if (200..300).contains(&reply.status)
            && let Ok(Value::Object(data)) = serde_json::from_str(&reply.body)
        {
            for key in ["sessionId", "runId", "entryId", "id", "accepted", "outcome", "ok", "stopped"] {
                if let Some(value) = data.get(key)
                    && (value.is_boolean() || value.as_str().is_some_and(|s| s.len() <= 128))
                {
                    fields.insert(key.into(), value.clone());
                }
            }
        }
        Self { status: reply.status, fields }
    }
}

fn error(status: u16) -> MobileReply {
    MobileReply::error(status, "Browser request unavailable.", None)
}

fn id(text: &str) -> bool {
    uuid::Uuid::parse_str(text)
        .is_ok_and(|u| u.get_version_num() == 4 && u.get_variant() == uuid::Variant::RFC4122 && u.to_string() == text)
}

struct Entry {
    device: Option<String>,
    expires: i64,
    created: i64,
    /// Accepted or refused: the outcome is known, so the receipt may make room for a newer one of its browser. Its decision
    /// hash stays in [`Index::decisions`] until the process ends.
    finished: bool,
}

impl Entry {
    fn new(device: Option<String>, expires: i64) -> Self {
        Self { device, expires, created: 0, finished: false }
    }

    fn of(receipt: &Receipt, expires: i64) -> Self {
        Self { device: Some(receipt.grant.clone()), expires, created: receipt.created, finished: known(receipt) }
    }
}

/// Accepted or refused. A 5xx outcome reads as `unknown` and stays.
fn known(receipt: &Receipt) -> bool {
    receipt.completed.as_ref().is_some_and(|o| o.status < 500)
}

#[derive(Default)]
struct Index {
    loaded: bool,
    scanned: i64,
    entries: HashMap<String, Entry>,
    devices: HashMap<String, usize>,
    running: BTreeSet<String>,
    decisions: BTreeMap<String, i64>,
}

impl Index {
    fn add(&mut self, key: String, entry: Entry) {
        if let Some(device) = &entry.device {
            *self.devices.entry(device.clone()).or_default() += 1;
        }
        let old = self.entries.insert(key, entry);
        self.forget(old);
    }

    fn remove(&mut self, key: &str) {
        let old = self.entries.remove(key);
        self.forget(old);
    }

    fn forget(&mut self, entry: Option<Entry>) {
        if let Some(device) = entry.and_then(|e| e.device)
            && let Some(count) = self.devices.get_mut(&device)
        {
            *count -= 1;
            if *count == 0 {
                self.devices.remove(&device);
            }
        }
    }
}

pub(super) struct Journal {
    directory: PathBuf,
    index: Mutex<Index>,
    slots: Semaphore,
}

struct Operation {
    key: String,
    grant: String,
    digest: Option<String>,
}

enum Claim {
    New(Receipt),
    Existing(Receipt, bool),
    /// Claimed, but the process ended before the receipt was written. Nothing was dispatched, yet only the app knows.
    Unknown,
    Missing,
    Conflict,
    Busy,
}

fn persist(path: &Path, receipt: &Receipt) -> io::Result<()> {
    atomic_write(path, &serde_json::to_vec(receipt)?, None, portable_replace)
}

fn refused(receipt: &Receipt) -> bool {
    receipt.intent.decision.is_none() && receipt.completed.as_ref().is_some_and(|o| (400..500).contains(&o.status))
}

fn modified(file: &fs::DirEntry) -> Option<i64> {
    let time = file.metadata().ok()?.modified().ok()?;
    Some(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}

impl Journal {
    pub(super) fn new(directory: PathBuf) -> Self {
        Self { directory, index: Mutex::new(Index::default()), slots: Semaphore::new(32) }
    }

    fn lock(&self) -> MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn path(&self, key: &str) -> PathBuf {
        self.directory.join(format!("{key}.json"))
    }

    // The only full read of the folder, once per process.
    fn load(&self, index: &mut Index, time: i64) -> io::Result<()> {
        let list = match fs::read_dir(&self.directory) {
            Ok(list) => list,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                index.loaded = true;
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        for file in list {
            let file = file?;
            let name = file.file_name();
            let Some(key) = name.to_str().and_then(|s| s.strip_suffix(".json")) else { continue };
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            match serde_json::from_slice::<Receipt>(&fs::read(file.path())?) {
                Ok(saved) => {
                    let keep = if refused(&saved) { REFUSED_RETENTION } else { RETENTION };
                    // Browser tabs have independent action ids. Restore a decision taken before a restart, too.
                    if let Some(decision) = &saved.intent.decision
                        && saved.completed.as_ref().is_none_or(|outcome| !(400..500).contains(&outcome.status))
                    {
                        index.decisions.insert(decision.clone(), saved.created);
                    }
                    index.add(key.to_owned(), Entry::of(&saved, saved.created.saturating_add(keep)));
                }
                Err(_) => index.add(key.to_owned(), Entry::new(None, modified(&file).unwrap_or(time).saturating_add(REFUSED_RETENTION))),
            }
        }
        index.loaded = true;
        Ok(())
    }

    fn sweep(&self, index: &mut Index) -> io::Result<()> {
        let time = now();
        if !index.loaded {
            self.load(index, time)?;
        }
        if index.scanned > time - SWEEP_SECONDS {
            return Ok(());
        }
        let expired: Vec<String> = index
            .entries
            .iter()
            .filter(|(key, entry)| entry.expires <= time && !index.running.contains(*key))
            .map(|(key, _)| key.clone())
            .collect();
        for key in expired {
            match fs::remove_file(self.path(&key)) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            index.remove(&key);
        }
        index.scanned = time;
        index.decisions.retain(|_, at| *at > time - RETENTION);
        Ok(())
    }

    /// Expired receipts go even while no browser sends anything. Cheap after the first call of a process.
    pub(super) fn tidy(&self) -> io::Result<()> {
        self.sweep(&mut self.lock())
    }

    /// Web turned off or reset: no receipt is any use any more. A dispatch still running writes nothing.
    pub(super) fn clear(&self) -> io::Result<()> {
        let mut index = self.lock();
        let running = std::mem::take(&mut index.running);
        *index = Index { loaded: true, running, ..Index::default() };
        match fs::remove_dir_all(&self.directory) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Below its limit, or brought below it by deleting the browser's oldest finished receipts. False when every one of its
    /// receipts is still pending or of unknown outcome.
    fn make_room(&self, index: &mut Index, grant: &str) -> io::Result<bool> {
        while index.devices.get(grant).is_some_and(|n| *n >= DEVICE_LIMIT) {
            let oldest = index
                .entries
                .iter()
                .filter(|(key, e)| e.finished && e.device.as_deref() == Some(grant) && !index.running.contains(*key))
                .min_by_key(|(_, e)| e.created)
                .map(|(key, _)| key.clone());
            let Some(key) = oldest else { return Ok(false) };
            match fs::remove_file(self.path(&key)) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
                _ => index.remove(&key),
            }
        }
        Ok(true)
    }

    fn claim(&self, op: &Operation, intent: Option<Intent>) -> io::Result<Claim> {
        let mut index = self.lock();
        self.sweep(&mut index)?;
        let path = self.path(&op.key);
        match fs::read(&path) {
            Ok(bytes) => {
                let Ok(saved) = serde_json::from_slice::<Receipt>(&bytes) else {
                    if !index.entries.contains_key(&op.key) {
                        index.add(op.key.clone(), Entry::new(None, now().saturating_add(REFUSED_RETENTION)));
                    }
                    return Ok(Claim::Unknown);
                };
                if saved.grant != op.grant {
                    return Ok(Claim::Missing);
                }
                if op.digest.as_ref().is_some_and(|d| *d != saved.digest) {
                    return Ok(Claim::Conflict);
                }
                return Ok(Claim::Existing(saved, index.running.contains(&op.key)));
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let (Some(intent), Some(digest)) = (intent, op.digest.clone()) else { return Ok(Claim::Missing) };
        if !self.make_room(&mut index, &op.grant)? || index.entries.len() >= LIMIT {
            return Ok(Claim::Busy);
        }
        if intent.decision.as_ref().is_some_and(|id| index.decisions.contains_key(id)) {
            return Ok(Claim::Conflict);
        }
        let receipt = Receipt { created: now(), grant: op.grant.clone(), digest, intent, completed: None };
        fs::create_dir_all(&self.directory)?;
        // Exclusive creation makes a second process fail closed, too.
        drop(fs::File::create_new(&path)?);
        index.add(op.key.clone(), Entry::of(&receipt, receipt.created.saturating_add(RETENTION)));
        if let Err(e) = persist(&path, &receipt) {
            index.add(op.key.clone(), Entry::new(Some(op.grant.clone()), now().saturating_add(REFUSED_RETENTION)));
            return Err(e);
        }
        index.running.insert(op.key.clone());
        if let Some(decision) = &receipt.intent.decision {
            index.decisions.insert(decision.clone(), receipt.created);
        }
        Ok(Claim::New(receipt))
    }

    fn finish(&self, key: &str, mut receipt: Receipt, outcome: Outcome) -> io::Result<()> {
        let mut index = self.lock();
        index.running.remove(key);
        if (400..500).contains(&outcome.status)
            && let Some(decision) = &receipt.intent.decision
        {
            index.decisions.remove(decision);
        }
        receipt.completed = Some(outcome);
        let Some(entry) = index.entries.get_mut(key) else { return Ok(()) };
        entry.finished = known(&receipt);
        if refused(&receipt) {
            entry.expires = entry.expires.min(now().saturating_add(REFUSED_RETENTION));
        }
        persist(&self.path(key), &receipt)
    }
}

/// Records an unknown outcome when the dispatch panics or its task is dropped, so the receipt never stays pending.
struct Dispatch {
    access: Arc<Access>,
    key: String,
    receipt: Option<Receipt>,
}

impl Drop for Dispatch {
    fn drop(&mut self) {
        if let Some(receipt) = self.receipt.take() {
            let _ = self.access.journal.finish(&self.key, receipt, Outcome { status: 500, fields: Map::new() });
        }
    }
}

impl Access {
    /// Entry point for the encrypted web role only. GET never causes an execution.
    pub async fn request(
        self: &Arc<Self>,
        lease: &Lease,
        router: &WebRouter,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> MobileReply {
        if !self.valid(lease) || !router.has_scope(&lease.scope) {
            return error(403);
        }
        let (action, input) = match (method, body) {
            ("GET", None) => {
                if let Some(action) = path.strip_prefix("/m1/requests/") {
                    (action.to_owned(), None)
                } else {
                    return router.request(&lease.id, method, path, Map::new()).await;
                }
            }
            ("POST", Some(body)) => {
                let Ok(command) = serde_json::from_value::<Command>(body) else { return error(400) };
                let Some((id, input)) = command.bind(path) else { return error(400) };
                (id, Some(input))
            }
            _ => return error(400),
        };
        if !id(&action) {
            return error(400);
        }
        let server = self.lock().saved.server.clone();
        let op = Operation {
            key: hash(&format!("{server}\n{}\n{action}", lease.id)),
            // The browser's key, not its current grant: a scope change keeps its receipts, and visible() checks them again.
            grant: hash(&format!("{server}\n{}", lease.id)),
            digest: input.as_ref().map(|v| hash(&json!([path, v]).to_string())),
        };
        let (access, lease, router, path) = (self.clone(), lease.clone(), router.clone(), path.to_string());
        // Keep accepted work and the completion write alive when Connection drops its response task.
        tokio::spawn(async move {
            let Ok(_permit) = access.journal.slots.try_acquire() else { return error(429) };
            let this = access.clone();
            let target = router.clone();
            let check = lease.clone();
            let claimed = tokio::task::spawn_blocking(move || {
                if !this.valid(&check) {
                    return Err(403);
                }
                let first = this.journal.claim(&op, None).map_err(|_| 503u16)?;
                let result = if matches!(first, Claim::Missing)
                    && let Some(data) = &input
                {
                    let intent = target.intent(&path, data)?;
                    this.journal.claim(&op, Some(intent)).map_err(|_| 503u16)?
                } else {
                    first
                };
                if let Claim::Existing(saved, _) = &result
                    && !target.visible(&saved.intent)
                {
                    return Err(404);
                }
                Ok((op.key, result, path, input))
            })
            .await;
            let (key, result, path, input) = match claimed {
                Ok(Ok(v)) => v,
                Ok(Err(status)) => return error(status),
                Err(_) => return error(503),
            };
            if !access.valid(&lease) {
                if let Claim::New(receipt) = result {
                    let denied = Outcome { status: 403, fields: Map::new() };
                    let writer = access.clone();
                    let _ = tokio::task::spawn_blocking(move || writer.journal.finish(&key, receipt, denied)).await;
                }
                return error(403);
            }
            match result {
                Claim::Unknown if input.is_none() => MobileReply::new(200, json!({"state":"unknown"}).to_string()),
                Claim::Unknown => error(503),
                Claim::Missing => error(404),
                Claim::Conflict => error(409),
                Claim::Busy => error(429),
                Claim::Existing(saved, running) => {
                    let mut data = Map::new();
                    let state = if let Some(outcome) = saved.completed {
                        data = outcome.fields;
                        data.insert("status".into(), json!(outcome.status));
                        match outcome.status {
                            200..=299 => "accepted",
                            400..=499 => "rejected",
                            _ => "unknown",
                        }
                    } else if running {
                        "pending"
                    } else {
                        "unknown"
                    };
                    if state == "accepted"
                        && let Target::Pane(id) = saved.intent.target
                    {
                        data.insert("sessionId".into(), Value::String(id));
                    }
                    if input.is_some() && state != "accepted" {
                        return if state == "rejected" { error(data["status"].as_u64().unwrap_or(409) as u16) } else { error(503) };
                    }
                    data.insert("state".into(), json!(state));
                    MobileReply::new(200, Value::Object(data).to_string())
                }
                Claim::New(receipt) => {
                    let mut dispatch = Dispatch { access: access.clone(), key, receipt: Some(receipt) };
                    let Some(input) = input else { return error(400) };
                    let reply = router.request(&lease.id, "POST", &path, input).await;
                    let result = Outcome::from_reply(&reply);
                    let (writer, key, receipt) = (access.clone(), std::mem::take(&mut dispatch.key), dispatch.receipt.take());
                    let Some(receipt) = receipt else { return error(503) };
                    if !matches!(tokio::task::spawn_blocking(move || writer.journal.finish(&key, receipt, result)).await, Ok(Ok(()))) {
                        return error(503);
                    }
                    if !access.valid(&lease) {
                        return error(403);
                    }
                    reply
                }
            }
        })
        .await
        .unwrap_or_else(|_| error(503))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_targets_are_bound_to_a_receipt_and_cannot_be_supplied_in_the_action() {
        let run = "/m1/bots/reviewer/run";
        let bind = |path: &str, input: Value, bot: Value| {
            let command: Command =
                serde_json::from_value(json!({"actionId":uuid::Uuid::new_v4().to_string(),"input":input,"bot":bot})).unwrap();
            command.bind(path).map(|(_, v)| v)
        };
        let first = json!({"paneId":"pane1","jobKey":"one"});
        let next = json!({"paneId":"pane2","jobKey":"two"});
        let input = json!({"job":"Review"});
        let target = bind(run, input.clone(), first.clone()).unwrap();
        assert_eq!(target["paneId"], "pane1");
        assert_eq!(target["jobKey"], "one");
        assert_ne!(target, bind(run, input.clone(), next.clone()).unwrap());
        assert!(bind(run, input.clone(), Value::Null).is_none());
        assert!(bind(run, json!({"paneId":"other"}), first.clone()).is_none());
        assert!(bind(run, json!({"jobKey":"other"}), first).is_none());
        assert!(bind("/m1/sessions/s/submit", input, next).is_none());
    }
}
