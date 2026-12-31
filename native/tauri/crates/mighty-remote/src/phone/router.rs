//! The m1 router (C# `MobileDesktopRouter`, R\MobileDesktopRouter.cs:97-553; plan §1.5): `/m1/` paths only (no `#` or `\`), a
//! repeated query key or a POST with a query 400, unknown routes 404 `"Mobile route not found."`, errors `{protocol:1, error, code?}`,
//! C#'s exception mapping ([`crate::phone::desk::MobileError`]), a reply over `MAXIMUM_REPLY_BYTES` 413,
//! every route of the table with its statuses and codes, the long polls (`/m1/state`, `/m1/sessions/{id}`: 100 ms re-checks, 10 s at
//! most) on their own tasks, two submit slots, two file reads, the push routes, the screen-share routes 503 while F's switch is off.
//! It implements [`crate::relay::connection::RequestHandler`] for the relay and direct connections. Owner: W8-B.
//!
//! Every body is written with `mighty_core::json::JsonOut` (C#'s `Wire.Json`: non-ASCII as `\uXXXX`, nulls left out), in C#'s property
//! order. The router learns of changes only through [`Router::changed`] (the host's change hook) and reads the waiting permissions from
//! the desk; the panes are read again at the next [`Router::observe`] (the 250 ms tick and every long poll).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use mighty_composer::pending::SubmitReceipt;
use mighty_composer::slash::{self, SlashArgument, SlashCommandAction};
use mighty_core::attachment::RunAttachment;
use mighty_core::control::events::WaitingOn;
use mighty_core::json::JsonOut;
use mighty_core::locale::Locale;
use mighty_core::model::{AppSnapshot, LogEntry, RequestSource, RequestSourceKind, RunSession, Workspace};
use mighty_core::permission::ToolPermissionRequest;
use mighty_core::shell::{Attention, DelegationChildRow};
use mighty_core::time::DateTimeOffset;
use mighty_core::wire;
use mighty_delegation::request::DelegationName;
use mighty_delegation::sidebar;
use mighty_graph::view::mobile::folder_mark;
use mighty_platform::BoxFuture;
use mighty_run::model::ModelCatalog;
use mighty_run::plan_mode::{self, PlanDecision};
use mighty_terminal::prompt::TerminalPromptAnswer;
use mighty_workmap::WorkMapStart;
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};
use tokio::sync::Semaphore;

use crate::phone::app_update::{self, MobileAppUpdate};
use crate::phone::desk::{ActionAnswer, MobileBotRequest, MobileDesktopAction, MobileError, MobilePaneDigest, MobilePaneExtras, PhoneDesk};
use crate::phone::files::{self, MobileFilePreview, PreviewSlot};
use crate::phone::mighty::{self, MobileOut, MobilePermission};
use crate::phone::revisions::{MobileRevisions, Reading};
use crate::phone::uploads::{CHUNK_SIZE, MobileUploads};
use crate::push::hub::PushHub;
use crate::push::recipients;
use crate::relay::connection::{MobileDevice, MobileReply, RequestHandler};

/// `MobileDesktopRouter.Capabilities` (`:37`), without `structure` (the 파이프라인, retired in MC-113: an older phone reads its absence as a
/// host without it).
pub const CAPABILITIES: [&str; 20] = [
    "submit-mode",
    "queue",
    "pane",
    "history",
    "settings",
    "commands",
    "mighty",
    "status",
    "attachments",
    "style",
    "files",
    "direct",
    "push",
    "fileChanges",
    "workMap",
    "appUpdate",
    "pi",
    "opencode",
    "hermes",
    "roles",
];

/// `MobileWire.MaximumReplyBytes`: 1 MiB − 32 KiB.
pub const MAXIMUM_REPLY_BYTES: usize = mighty::MAXIMUM_REPLY_BYTES;
/// `ScreenShareAvailability.Capability`.
pub const SCREEN_SHARE: &str = "screenShare";
/// How often a long poll looks again.
pub const POLL_STEP: Duration = Duration::from_millis(100);
/// A request body's cap, and an upload chunk's.
pub const MAXIMUM_BODY: usize = 65_536;
pub const MAXIMUM_CHUNK_BODY: usize = 300 * 1_024;

/// `work` on a blocking thread, its panic the host's 500.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, MobileError> + Send + 'static) -> Result<T, MobileError> {
    tokio::task::spawn_blocking(work).await.map_err(|_| MobileError::Failed("the desk's reading stopped".into()))?
}

/// `ScreenShareAvailability.Extra`: the extra capabilities a host advertises, `screenShare` left out while screen share is off.
pub fn extra_capabilities(extra: Option<Vec<String>>, available: bool) -> Vec<String> {
    match extra {
        None => vec![],
        Some(values) if available => values,
        Some(values) => values.into_iter().filter(|v| v != SCREEN_SHARE).collect(),
    }
}

/// Where the push routes reach the push hub (W8-A's, made after the router: src-tauri `phone.rs` looks it up at each request).
pub type PushLookup = Arc<dyn Fn() -> Option<Arc<PushHub>> + Send + Sync>;

/// Where the browser grants are (made with the relay host, after the router): looked up at each request.
pub type WebAccessLookup = Arc<dyn Fn() -> Option<Arc<crate::web::Access>> + Send + Sync>;

/// How a router is made (C#'s constructor arguments and init-only properties that are not the desk's).
pub struct RouterOptions {
    /// `<directory>/uploads` (C#: `Path.Combine(directory, "uploads")`).
    pub uploads: PathBuf,
    /// `/m1/info`'s `platform` (`PlatformProfile::m1_platform`).
    pub platform: &'static str,
    /// `ScreenShareAvailable` (`screen::ENABLED` by default).
    pub screen_share: bool,
    /// `Push`: None answers `/m1/push/*` as unknown routes.
    pub push: Option<PushLookup>,
    /// MC-393: the browser grants, whose waiting browser a phone may answer; None answers `/m1/web-approvals` as an unknown route.
    pub web_access: Option<WebAccessLookup>,
}

impl RouterOptions {
    pub fn new(uploads: PathBuf, platform: &'static str) -> RouterOptions {
        RouterOptions { uploads, platform, screen_share: crate::screen::ENABLED, push: None, web_access: None }
    }
}

#[derive(Default)]
struct Notes {
    revisions: MobileRevisions,
    notifications: Vec<(String, i64)>,
    /// MC-107: the bots' digest last read and its revision (`/m1/state`'s `botsRevision`); None while the desk has no bots.
    bots: Option<(String, i64)>,
    /// MC-158: the loops' digest last read and its revision (`/m1/state`'s `loopsRevision`); None while the desk has no loops.
    loops: Option<(String, i64)>,
    /// Only the sharing scope changes this counter. No usage reads on ordinary state polls.
    glance: Option<(String, i64)>,
    /// MC-393: the ask for a new browser last seen and its revision (`/m1/state`'s `webApprovalsRevision`).
    web_approvals: Option<(String, i64)>,
}

/// MC-107: the first segment of the bot routes (`/m1/bots`, `/m1/bot-reports/{id}/{verb}`, `/m1/bot-approvals/{id}/{verb}`).
const BOT_ROUTES: [&str; 3] = ["bots", "bot-reports", "bot-approvals"];

mod web;
mod web_approvals;
pub use web::WebRouter;
pub use web::flow::{FLOW_LIMIT, flow_model};
pub use web_approvals::{CAPABILITY as WEB_APPROVAL, SCOPE as WEB_APPROVALS_SCOPE};

/// One reading for both a pane's totals and its actionable cards.
struct Decisions {
    pending: Vec<ToolPermissionRequest>,
    antigravity: Option<mighty_run::antigravity::permissions::PermissionRequest>,
}

impl Decisions {
    /// A decision may be replaced between two polls without the count changing. Include the ordered identities in
    /// the comparison only. The public list never carries request IDs, tool input or the contents of a question.
    fn revision_key(&self, mut summary: String) -> String {
        if !self.pending.is_empty() || self.antigravity.is_some() {
            let ids: Vec<_> = self.pending.iter().map(|p| (&p.run_id, &p.id)).collect();
            let card = self.antigravity.as_ref().map(|c| (&c.run_id, &c.id));
            summary.push_str(&json!([ids, card]).to_string());
        }
        summary
    }
}

struct Inner {
    web: Option<crate::web::Scope>,
    desk: Arc<dyn PhoneDesk>,
    options: RouterOptions,
    uploads: Arc<MobileUploads>,
    observing: Mutex<()>,
    sync: Mutex<Notes>,
    moved: AtomicBool,
    /// Counts the passes that found something moved. A browser's router reads the host router's count to skip its own pass
    /// (`changed()` alone cannot tell: the phone's tick calls it every 250 ms).
    moves: AtomicU64,
    /// The last pass saw only some workspaces (a phone held to the shared ones): a browser given another workspace cannot use
    /// `moves` to skip its pass, since a change there never moves this router.
    partial: AtomicBool,
    notify: tokio::sync::Notify,
    submit_slots: Arc<Semaphore>,
    file_slots: Arc<Semaphore>,
    previews: PreviewSlot,
    /// MC-53: the entry windows sent lately, which a detail asked with `bodySince` is built from.
    bodies: crate::body_delta::BodyHistory,
}

/// The m1 router over a desk.
#[derive(Clone)]
pub struct Router {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Router {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Router").field("state", &self.state_revision()).finish()
    }
}

type Routed = Result<MobileReply, MobileError>;

fn locale() -> Locale {
    mighty_run::strings::locale()
}

fn request(status: u16, message: impl Into<String>) -> MobileError {
    MobileError::request(status, message, None)
}

fn not_found() -> MobileError {
    request(404, "Mobile route not found.")
}

/// `Error(status, text, code)` as the reply C#'s catch blocks make.
fn error_reply(error: MobileError) -> MobileReply {
    match error {
        MobileError::Request { status, message, code } => MobileReply::error(status, &message, code.as_deref()),
        MobileError::Invalid => MobileReply::error(400, "Invalid mobile request.", None),
        MobileError::Changed => MobileReply::error(409, "The pane changed; refresh and try again.", None),
        MobileError::Unavailable => MobileReply::error(403, "The requested file is unavailable.", None),
        MobileError::Failed(_) => MobileReply::error(500, "Desktop request failed.", None),
    }
}

/// `Reply(body, status)`: a body over the limit is refused whole.
fn reply(status: u16, body: String) -> MobileReply {
    if body.len() <= MAXIMUM_REPLY_BYTES {
        MobileReply::new(status, body)
    } else {
        MobileReply::error(413, "Response exceeds the mobile display limit.", None)
    }
}

fn object(write: impl FnOnce(&mut JsonOut)) -> String {
    let mut out = JsonOut::new();
    out.begin_object();
    out.prop_int("protocol", 1);
    write(&mut out);
    out.end_object();
    out.finish()
}

/// `fileChanges`' arguments (`changes=1`): the pane and run whose originals count, each optional, and with both a result link's folder
/// mark (MC-429).
#[derive(Clone)]
struct FileScope {
    session: Option<String>,
    run: Option<String>,
    folder: Option<String>,
}

/// `OK()`.
fn ok() -> MobileReply {
    reply(200, object(|o| o.prop_bool("ok", true)))
}

/// A value written as `Wire.Json` writes an `object?` member: a null left out.
fn prop_value(out: &mut JsonOut, name: &str, value: Option<&Value>) {
    if let Some(value) = value.filter(|v| !v.is_null()) {
        out.name(name);
        out.value(value);
    }
}

/// MC-428: recover the previous payload size if history links would cost the phone its whole reply.
/// Every run loses its `resultEntryId`, the newest request's and its notices' too, so no answer in the log is tied to its files;
/// the newest request and its notices carry `result` and keep their file lists (and the folder mark the lists go with) under it.
fn omit_result_history(mighty: &mut Value) -> bool {
    let Some(runs) = mighty.get_mut("runs").and_then(Value::as_array_mut) else { return false };
    let mut changed = false;
    for run in runs.iter_mut().filter_map(Value::as_object_mut) {
        changed |= run.remove("resultEntryId").is_some();
        if !run.contains_key("result") {
            changed |= run.remove("resultFiles").is_some();
            run.remove("resultFolder");
        }
    }
    changed
}

/// `SubmitReply(result)`: a receipt answers with its outcome word in `accepted` and `outcome` and its ids; any other answer as before.
pub fn submit_reply(result: &ActionAnswer) -> String {
    match result {
        ActionAnswer::Receipt(receipt) => mobile_submit_reply(receipt),
        ActionAnswer::Value(value) => object(|o| prop_value(o, "accepted", Some(value))),
    }
}

/// `SubmitReceipt.MobileReply()` (`MobileSubmitReply(Protocol, Accepted, Outcome, EntryId, RunId)`).
pub fn mobile_submit_reply(receipt: &SubmitReceipt) -> String {
    object(|o| {
        o.prop_str("accepted", Some(&receipt.outcome));
        o.prop_str("outcome", Some(&receipt.outcome));
        o.prop_str("entryId", receipt.entry_id.as_deref());
        o.prop_str("runId", receipt.run_id.as_deref());
        // MC-444: the phone's own send id, and whether this answered a send that already arrived (nothing ran again).
        o.prop_str("sendId", receipt.send_id.as_deref());
        if receipt.repeat {
            o.prop_bool("repeat", true);
        }
    })
}

fn answer_value(answer: &ActionAnswer) -> Value {
    match answer {
        ActionAnswer::Value(value) => value.clone(),
        ActionAnswer::Receipt(receipt) => Value::String(receipt.outcome.clone()),
    }
}

/// `Uri.UnescapeDataString`: `%XX` sequences that form UTF-8 decoded, anything else kept as it is.
fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(Some(h)), Some(Some(l))) = (bytes.get(at + 1).map(|b| hex(*b)), bytes.get(at + 2).map(|b| hex(*b))) {
                out.push((h * 16 + l) as u8);
                at += 3;
                continue;
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    match String::from_utf8(out) {
        Ok(decoded) => decoded,
        Err(_) => text.to_string(),
    }
}

/// `long.TryParse` (`NumberStyles.Integer`: white space around, a leading sign).
fn parse_long(text: &str) -> Option<i64> {
    let trimmed = text.trim_matches([' ', '\t', '\n', '\u{0B}', '\u{0C}', '\r']);
    let digits = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if digits.starts_with('+') || digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok()
}

type Query = Vec<(String, String)>;

fn query_get<'a>(query: &'a Query, key: &str) -> Option<&'a str> {
    query.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// `Number(query, key, minimum, maximum, fallback)`.
fn number(query: &Query, key: &str, minimum: i64, maximum: i64, fallback: i64) -> Result<i64, MobileError> {
    match query_get(query, key) {
        None => Ok(fallback),
        Some(text) => parse_long(text).filter(|n| (minimum..=maximum).contains(n)).ok_or_else(|| request(400, format!("Invalid {key}."))),
    }
}

/// `Object(body, maximum)`: the request's body, an object of at most `maximum` UTF-8 bytes as the phone sent it.
fn body_object(body: Option<&RawValue>, maximum: usize) -> Result<Map<String, Value>, MobileError> {
    let invalid = || request(400, "Invalid request body.");
    let raw = body.ok_or_else(invalid)?;
    if raw.get().len() > maximum {
        return Err(invalid());
    }
    match serde_json::from_str::<Value>(raw.get()) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(invalid()),
    }
}

fn text<'a>(body: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

/// `Required(body, key)`.
fn required<'a>(body: &'a Map<String, Value>, key: &str) -> Result<&'a str, MobileError> {
    text(body, key).ok_or_else(|| request(400, format!("Missing {key}.")))
}

/// `RequestText(body, allowEmpty)`.
fn request_text(body: &Map<String, Value>, allow_empty: bool) -> Result<String, MobileError> {
    let text = required(body, "text")?;
    if (!allow_empty && text.chars().all(char::is_whitespace)) || text.len() > 32_768 || text.contains('\0') {
        return Err(request(400, "Invalid request text."));
    }
    Ok(text.to_string())
}

/// `RemoteWorkspacePhone.Workspaces`: this PC's workspaces only, and of them only `allowed` when the phone is held to some
/// ([`crate::phone::desk::phone_workspace_ids`], 휴대폰에서 볼 워크스페이스).
fn local_workspaces<'a>(snapshot: &'a AppSnapshot, allowed: Option<&[String]>) -> Vec<&'a Workspace> {
    snapshot.workspaces().iter().filter(|w| w.remote.is_none() && allowed.is_none_or(|ids| ids.iter().any(|id| id == w.id()))).collect()
}

/// `RemoteWorkspacePhone.Sessions` without the files and work map panes: the panes of those workspaces the phone is told of.
fn phone_panes(snapshot: &AppSnapshot, allowed: Option<&[String]>) -> Vec<Arc<RunSession>> {
    let local: std::collections::HashSet<&str> = local_workspaces(snapshot, allowed).iter().map(|w| w.id()).collect();
    snapshot.sessions().iter().filter(|s| local.contains(s.workspace_id()) && !matches!(s.kind(), "files" | "workmap")).cloned().collect()
}

/// `ModelLabel.Resolution(model, catalog, hint)`.
fn resolution(model: &str, catalog: &ModelCatalog, hint: Option<&str>) -> Option<String> {
    if let Some(resolved) = catalog.models.iter().find(|m| m.value == model).and_then(|m| m.resolved_model.clone()) {
        return Some(resolved);
    }
    let mut alias = model.trim().to_lowercase();
    if alias.ends_with("[1m]") {
        alias.truncate(alias.len() - 4);
    }
    if ["opus", "sonnet", "haiku", "fable"].contains(&alias.as_str()) { hint.map(str::to_string) } else { None }
}

/// The user's home folder (the slash catalogue's `~/.claude`).
fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default()
}

/// MC-526: the points between loops belong to the computer the loop runs on: a connected computer is told of none.
fn without_points(record: &mut Value) {
    if let Some(record) = record.as_object_mut() {
        record.remove("nextLoopPoint");
        record.remove("usedPoints");
    }
}

impl Router {
    pub fn mirror_glance(&self, workspaces: &[String]) -> Option<Value> {
        self.inner.desk.glance(workspaces, true)
    }

    /// MC-293: the loops of `workspaces` as the remote mirror hands them to a connected computer (the phone's `GET /m1/loops`, held to
    /// the shared workspaces instead of a phone's). None: this desk has no loops.
    pub fn mirror_loops(&self, workspaces: &[String]) -> Option<Value> {
        let mut value = self.inner.desk.loops(Some(workspaces))?;
        value.get_mut("loops").and_then(Value::as_array_mut).into_iter().flatten().for_each(without_points);
        Some(value)
    }

    /// MC-293: the digest of [`Router::mirror_loops`].
    pub fn mirror_loops_digest(&self, workspaces: &[String]) -> Option<String> {
        self.inner.desk.loops_digest(Some(workspaces))
    }

    /// MC-293: one loop's rounds for the remote mirror (the phone's `GET /m1/loops/{id}/rounds`).
    pub fn mirror_loop_rounds(&self, id: &str, workspaces: &[String]) -> Option<Result<Value, MobileError>> {
        self.inner.desk.loop_rounds(id, Some(workspaces))
    }

    /// MC-293: a loop action of the remote mirror, by the phone's handler and rules (the device is the mirror's, never a phone's).
    pub async fn mirror_loop_action(
        &self,
        device: &str,
        id: &str,
        verb: &str,
        body: Map<String, Value>,
        workspaces: Vec<String>,
    ) -> Result<Value, MobileError> {
        let request = crate::phone::desk::MobileLoopRequest {
            id: id.to_string(),
            verb: verb.to_string(),
            body,
            device: device.to_string(),
            allowed: Some(workspaces),
        };
        let answer = self.inner.desk.loop_action(request).await;
        if verb != "draft" {
            self.inner.changed();
        }
        answer.map(|mut record| {
            without_points(&mut record);
            record
        })
    }

    /// MC-293: a connected computer's `ask_bot` to a bot of `workspaces` (the bot route `bots/{handle}/ask`, which only the mirror's
    /// device may take).
    pub async fn mirror_bot_action(
        &self,
        device: &str,
        route: Vec<String>,
        body: Map<String, Value>,
        workspaces: Vec<String>,
    ) -> Result<Value, MobileError> {
        let request = MobileBotRequest { route, body, device: device.to_string(), allowed: Some(workspaces) };
        let answer = self.inner.desk.bot_action(request).await;
        self.inner.changed();
        answer
    }

    /// The pane's body read if the load left it on disk (the mirror's detail asks before it reads the pane).
    pub fn ensure_body(&self, id: &str) {
        self.inner.desk.ensure_body(id);
    }

    pub fn new(desk: Arc<dyn PhoneDesk>, options: RouterOptions) -> Router {
        Self::build(desk, options, None)
    }

    fn build(desk: Arc<dyn PhoneDesk>, options: RouterOptions, web: Option<crate::web::Scope>) -> Router {
        let uploads = Arc::new(MobileUploads::new(&options.uploads));
        Router {
            inner: Arc::new(Inner {
                web,
                desk,
                options,
                uploads,
                sync: Mutex::new(Notes::default()),
                moved: AtomicBool::new(true),
                moves: AtomicU64::new(0),
                partial: AtomicBool::new(false),
                notify: tokio::sync::Notify::new(),
                observing: Mutex::new(()),
                submit_slots: Arc::new(Semaphore::new(2)),
                file_slots: Arc::new(Semaphore::new(2)),
                previews: PreviewSlot::new(),
                bodies: crate::body_delta::BodyHistory::default(),
            }),
        }
    }

    /// `RouteAsync(method, path, body, device)`: the reply of one request (never an error: a failure is its reply).
    pub fn route(
        &self,
        device: MobileDevice,
        method: String,
        path: String,
        body: Option<Box<RawValue>>,
    ) -> BoxFuture<'static, MobileReply> {
        let inner = self.inner.clone();
        // Here and not in `Inner::route`: a browser's router calls that one, and must have no way to these.
        if web_approvals::is_path(&path) {
            return Box::pin(Unwinding(Box::pin(async move {
                inner.web_approval_route(&device, &method, &path, body.as_deref()).await.unwrap_or_else(error_reply)
            })));
        }
        // A route that panics answers the host's 500 ("Desktop request failed."), as an exception C# does not map does.
        Box::pin(Unwinding(Box::pin(async move {
            let from = RequestSource::named(RequestSourceKind::Phone, &device.name);
            match inner.route(&device.client_id, &from, &method, &path, body.as_deref()).await {
                Ok(reply) => reply,
                Err(error) => error_reply(error),
            }
        })))
    }

    /// `Changed`: something a phone may show moved (a run event, a permission, delegation, an Antigravity card); the panes are read again
    /// at the next [`Router::observe`]. Cheap: the host calls it from its change hook.
    pub fn changed(&self) {
        self.inner.changed();
    }

    /// `Observe`: the panes read again when something moved, the revisions of what changed moved. A pass that fails (a desk that
    /// panicked) is made again at the next call.
    pub fn observe(&self) {
        let _ = self.inner.observe();
    }

    /// `TakeNotifications`: the scopes whose revision moved since the last call, `state` before the sessions, each with its newest
    /// revision.
    pub fn take_notifications(&self) -> Vec<(String, i64)> {
        std::mem::take(&mut self.inner.notes().notifications)
    }

    /// `StateRevision`.
    pub fn state_revision(&self) -> i64 {
        self.inner.notes().revisions.state()
    }

    /// `SessionRevision(id)`.
    pub fn session_revision(&self, id: &str) -> i64 {
        self.inner.notes().revisions.session(id)
    }

    /// `OpenUploadCount`: files the phone is uploading or has uploaded and not yet sent.
    pub fn open_upload_count(&self) -> usize {
        self.inner.uploads.count()
    }

    /// `ResetUploads`.
    pub fn reset_uploads(&self) {
        self.inner.uploads.clear();
    }

    /// `PendingRequests(id)` (W9-J): the pane's tool, question and plan requests waiting for an answer, as the phone sees them, oldest
    /// first (the remote mirror reads them too, `remote::mirror::desktop_host`).
    pub fn pending_requests(&self, id: &str) -> Vec<ToolPermissionRequest> {
        let mut pending = self.inner.pending(id);
        pending.sort_by(|a, b| a.received_at.as_deref().unwrap_or("").cmp(b.received_at.as_deref().unwrap_or("")));
        pending
    }

    /// `SubmitInlineAsync(sessionId, text, attachments)` (W9-J): a send into one of this PC's agent panes with its files already here
    /// (the remote mirror's `submit`): the phone's submit after its uploads, through the same desktop action and slots. The desktop's
    /// answer (a receipt). A pane the phone does not see is 404, a pane that is no agent's 409, as the phone's.
    pub async fn submit_inline(
        &self,
        session_id: &str,
        text: &str,
        attachments: Vec<RunAttachment>,
        source: RequestSource,
    ) -> Result<ActionAnswer, MobileError> {
        let pane = self.inner.session(session_id)?;
        if pane.kind() != "claude" {
            return Err(request(409, "Use the desktop for this pane."));
        }
        let mut body = Map::new();
        body.insert("text".into(), Value::String(text.to_string()));
        let permit = self.inner.submit_slots.clone().acquire_owned().await.map_err(|_| MobileError::Failed("closed".into()))?;
        let inner = self.inner.clone();
        let id = pane.id().to_string();
        // On a task of its own, as the phone's submit: a caller that goes away neither frees the slot nor stops the action midway.
        tokio::spawn(async move {
            let _slot = permit;
            let result = inner
                .desk
                .action(MobileDesktopAction {
                    session_id: id,
                    action: "submit".into(),
                    body: Value::Object(body),
                    attachments: (!attachments.is_empty()).then_some(attachments),
                    source: Some(source),
                })
                .await;
            inner.changed();
            result
        })
        .await
        .map_err(|_| MobileError::Failed("the submit stopped".into()))?
    }
}

/// A future whose panic becomes [`MobileError::Failed`]'s reply.
struct Unwinding(BoxFuture<'static, MobileReply>);

impl std::future::Future for Unwinding {
    type Output = MobileReply;

    fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<MobileReply> {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.0.as_mut().poll(cx))) {
            Ok(poll) => poll,
            Err(_) => std::task::Poll::Ready(error_reply(MobileError::Failed("the route panicked".into()))),
        }
    }
}

impl RequestHandler for Router {
    fn handle(&self, device: MobileDevice, method: String, path: String, body: Option<Box<RawValue>>) -> BoxFuture<'static, MobileReply> {
        self.route(device, method, path, body)
    }
}

impl Inner {
    fn notes(&self) -> std::sync::MutexGuard<'_, Notes> {
        self.sync.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn changed(&self) {
        self.moved.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    /// `Observe`: Err when the pass failed (it is made again at the next call).
    fn observe(&self) -> Result<(), MobileError> {
        // One pass at a time: a pass asked for while another runs leaves `moved` set for the next call (the running pass may have read
        // the panes before what moved).
        let Ok(_pass) = self.observing.try_lock() else {
            return Ok(());
        };
        if !self.moved.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        let pass = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let snapshot = self.desk.snapshot();
            let allowed = self.allowed(&snapshot);
            self.partial.store(allowed.is_some(), Ordering::SeqCst);
            let panes = self.panes(&snapshot, allowed.as_deref());
            let children = self.desk.child_rows();
            let summaries: Vec<(MobilePaneDigest, String, String)> = panes
                .iter()
                .map(|pane| {
                    let digest = self.desk.digest(pane).unwrap_or_else(|| unread(pane));
                    let held = self.desk.held_items(pane.id()).iter().map(|i| i.id.clone()).collect::<Vec<_>>().join("\n");
                    // MC-49: a queued request edited or moved moves the session's revision too.
                    let held = format!("{held}\u{1}{}", self.desk.queue_digest(pane.id()));
                    let decisions = self.decisions(pane.id());
                    let summary = self.summary(pane, 0, &snapshot, &children, None, &decisions);
                    (digest, decisions.revision_key(summary), held)
                })
                .collect();
            let readings: Vec<Reading> = panes
                .iter()
                .zip(summaries)
                .map(|(pane, (digest, summary, held))| Reading {
                    pane,
                    editable: digest.editable,
                    options: digest.options,
                    mighty: digest.mighty,
                    summary,
                    held,
                })
                .collect();
            let mut update = self.app_update_phone(&snapshot).map(|u| u.to_json()).unwrap_or_else(|| "null".into());
            // MC-107: the bots moved the list's revision too, so a phone's state poll wakes and reads the new `botsRevision`.
            let bots = match &self.web {
                Some(scope) => self.desk.web_bots(scope).map(|v| crate::identity::hash(&v.to_string())),
                None => self.desk.bots_digest(allowed.as_deref()),
            };
            if let Some(bots) = &bots {
                update.push('\u{1}');
                update.push_str(bots);
            }
            // MC-158: loops move the list's revision too, so a phone's state poll wakes and reads the new `loopsRevision`.
            let loops = match &self.web {
                Some(scope) => web::loop_list(self.desk.as_ref(), scope, &snapshot, self.options.platform)
                    .map(|v| crate::identity::hash(&v.to_string())),
                None => self.desk.loops_digest(allowed.as_deref()),
            };
            if let Some(loops) = &loops {
                update.push('\u{2}');
                update.push_str(loops);
            }
            let glance = (self.web.is_none() && self.desk.extra_capabilities().iter().any(|c| c == "glance")).then(|| {
                let settings = snapshot.mobile_remote.as_ref();
                let mut ids: Vec<_> = local_workspaces(&snapshot, allowed.as_deref()).iter().map(|w| w.id()).collect();
                ids.sort_unstable();
                let digest = json!([settings.is_some_and(|s| s.phone_share_limits), allowed.is_some(), ids]).to_string();
                update.push('\u{3}');
                update.push_str(&digest);
                digest
            });
            let web_approvals = self.web_approvals_digest(&snapshot, allowed.as_deref());
            if let Some(digest) = &web_approvals {
                update.push('\u{4}');
                update.push_str(digest);
            }
            // MC-582: a question that starts or stops waiting moves the list's revision, so an open phone reads `waits` again.
            if let Some(keys) = self.waiting_alerts() {
                update.push('\u{5}');
                update.push_str(&keys.join("\n"));
            }
            let mut notes = self.notes();
            let asked = match (web_approvals, notes.web_approvals.take()) {
                (None, _) => None,
                (Some(digest), Some((seen, revision))) if digest == seen => Some((seen, revision)),
                // Told apart from `state`, so a phone on a screen without the list's poll reads it only when it moved.
                (Some(digest), before) => {
                    let revision = before.map_or(1, |(_, revision)| revision + 1);
                    notes.notifications.retain(|(scope, _)| scope != web_approvals::SCOPE);
                    notes.notifications.push((web_approvals::SCOPE.into(), revision));
                    Some((digest, revision))
                }
            };
            notes.web_approvals = asked;
            notes.glance = match (glance, notes.glance.take()) {
                (None, _) => None,
                (Some(digest), Some((seen, revision))) if digest == seen => Some((seen, revision)),
                (Some(digest), before) => Some((digest, before.map_or(1, |(_, revision)| revision + 1))),
            };
            notes.bots = match (bots, notes.bots.take()) {
                (None, _) => None,
                (Some(digest), Some((seen, revision))) if digest == seen => Some((seen, revision)),
                (Some(digest), before) => Some((digest, before.map_or(1, |(_, revision)| revision + 1))),
            };
            notes.loops = match (loops, notes.loops.take()) {
                (None, _) => None,
                (Some(digest), Some((seen, revision))) if digest == seen => Some((seen, revision)),
                (Some(digest), before) => Some((digest, before.map_or(1, |(_, revision)| revision + 1))),
            };
            let moved = notes.revisions.observe(local_workspaces(&snapshot, allowed.as_deref()), &readings, &update);
            let any_moved = !moved.is_empty();
            for note in moved {
                notes.notifications.retain(|(scope, _)| *scope != note.0);
                notes.notifications.push(note);
            }
            drop(notes);
            if any_moved {
                self.moves.fetch_add(1, Ordering::SeqCst);
                self.notify.notify_waiters();
            }
        }));
        if pass.is_err() {
            self.changed();
            return Err(MobileError::Changed);
        }
        Ok(())
    }

    /// The app update as the phone sees it, with the requests running now; None when there is none.
    fn app_update_phone(&self, snapshot: &AppSnapshot) -> Option<MobileAppUpdate> {
        if self.web.is_some() {
            return None;
        }
        let state = self.desk.app_update_read()?;
        // Every running request of this PC counts, also one in a workspace the phone does not see: an update would end it.
        let running =
            phone_panes(snapshot, None).iter().filter(|s| s.status() == "running" || self.desk.is_session_running(s.id())).count() as i32;
        app_update::map(state.as_ref(), &self.desk.app_version(), running)
    }

    /// The workspaces a paired phone is held to (None: every local one), by the saved choice and what is shared now.
    fn allowed(&self, snapshot: &AppSnapshot) -> Option<Vec<String>> {
        if let Some(scope) = &self.web {
            return Some(scope.workspace_ids(snapshot));
        }
        crate::phone::desk::phone_workspace_ids(snapshot.mobile_remote.as_ref(), || self.desk.shared_workspace_ids())
    }

    fn panes(&self, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> Vec<Arc<RunSession>> {
        match &self.web {
            None => phone_panes(snapshot, allowed),
            Some(scope) => snapshot
                .sessions()
                .iter()
                .filter(|pane| scope.allows_pane(snapshot, pane, self.options.platform) && !self.desk.is_remote_session(pane.id()))
                .cloned()
                .collect(),
        }
    }

    /// `Pending(id)`: the pane's waiting tool permissions (never a remote pane's).
    fn pending(&self, id: &str) -> Vec<ToolPermissionRequest> {
        if self.desk.is_remote_session(id) {
            return vec![];
        }
        self.desk.pending_permissions(id).into_iter().filter(|p| p.state == "pending" && p.run_id == id).collect()
    }

    /// `Session(id)`: the pane whole (its body read first if the load left it on disk).
    fn session(&self, id: &str) -> Result<Arc<RunSession>, MobileError> {
        self.desk.ensure_body(id);
        let snapshot = self.desk.snapshot();
        self.panes(&snapshot, self.allowed(&snapshot).as_deref())
            .into_iter()
            .find(|p| p.id() == id)
            .ok_or_else(|| request(404, "Session not found."))
    }

    fn revision(&self, id: &str) -> i64 {
        self.notes().revisions.session(id)
    }

    fn decisions(&self, id: &str) -> Decisions {
        Decisions { pending: self.pending(id), antigravity: self.desk.antigravity_card(id) }
    }

    /// `Summary(pane, revision)`: one pane as the phone's list shows it. `children` is the sidebar's child list
    /// ([`PhoneDesk::child_rows`]), read once for every pane of a pass. `now` is for a browser's row; the pass that looks for changes
    /// gives none, so a clock alone moves no revision.
    fn summary(
        &self,
        pane: &RunSession,
        revision: i64,
        snapshot: &AppSnapshot,
        children: &[DelegationChildRow],
        now: Option<DateTimeOffset>,
        decisions: &Decisions,
    ) -> String {
        let l = locale();
        let pending = &decisions.pending;
        let tail = pane.logs().iter().rev().find(|e| matches!(e.kind(), "assistant" | "user" | "error" | "output"));
        let agent = pane.kind() == "claude";
        let style = if agent { self.desk.active_style(pane) } else { None };
        let card = decisions.antigravity.as_ref();
        let antigravity = card.is_some() as i64;
        let queued = match self.desk.queue_count(pane.id()) {
            Some(count) => count as i64 + self.desk.held_items(pane.id()).len() as i64,
            None => self.desk.extras(pane).queued.len() as i64,
        };
        let catalog = self.desk.catalog(pane).unwrap_or_else(|| mighty_run::providers::fallback(pane.provider()));
        let resolved =
            (pane.kind() != "shell").then(|| resolution(pane.model(), &catalog, mighty_core::model_label::reported_model(pane))).flatten();
        let _ = l;
        let mut out = JsonOut::new();
        out.begin_object();
        out.prop_str("id", Some(pane.id()));
        out.prop_str("workspaceId", Some(pane.workspace_id()));
        out.prop_str("title", Some(pane.title()));
        out.prop_str("kind", Some(pane.kind()));
        out.prop_str("provider", Some(pane.provider()));
        out.prop_str("model", Some(pane.model()));
        out.prop_str("status", Some(pane.status()));
        out.prop_int("revision", revision);
        let updated = pane.logs().last().and_then(|e| e.timestamp.clone()).or_else(|| pane.created_at.clone());
        out.prop_str("updatedAt", Some(updated.as_deref().unwrap_or("")));
        if let Some(tail) = tail {
            out.name("preview");
            out.begin_object();
            out.prop_str("kind", Some(tail.kind()));
            out.prop_str("text", Some(&wire::clean(tail.text(), 200)));
            out.end_object();
        }
        out.prop_int("pendingPermissions", pending.iter().filter(|p| !p.can_answer_questions).count() as i64 + antigravity);
        out.prop_int("pendingQuestions", pending.iter().filter(|p| p.can_answer_questions).count() as i64);
        // The agent still runs for older phones and for stop/queue. Only a human request warrants an attention badge.
        if pending.is_empty()
            && antigravity == 0
            && let Some(on) = WaitingOn::of(pane)
        {
            out.name("waiting");
            out.value(&on.to_json());
        }
        out.prop_int("queued", queued);
        if let Some(scope) = &self.web {
            out.prop_bool("hostOnly", self.desk.web_host_only(pane.id()));
            // A terminal prompt (hostOnly) is additional. These cards are already in pendingPermissions.
            let computer = pending.iter().filter(|p| web::computer_only(p)).count() + usize::from(card.is_some_and(|c| !c.can_allow()));
            if computer > 0 {
                out.prop_int("computerPermissions", computer as i64);
            }
            let questions = pending.iter().filter(|p| p.can_answer_questions).count();
            let attention = Attention { questions, permissions: pending.len() - questions + antigravity as usize };
            let shown = |id: &str| {
                snapshot.session(id).is_some_and(|p| scope.allows_pane(snapshot, p, self.options.platform))
                    && !self.desk.is_remote_session(id)
            };
            out.name("row");
            out.value(&web::row::row(&l, pane, attention, children, &shown, now));
            out.end_object();
            return out.finish();
        }
        out.prop_str("resumeId", pane.resume_id.as_deref());
        out.prop_bool("terminal", !agent);
        if agent {
            out.prop_str("agentViewMode", Some(mighty::view_mode(pane.agent_view_mode.as_deref())));
            out.prop_str("mightyStyle", Some(mighty::style(style.as_deref())));
            out.prop_str("styleId", Some(style.as_deref().unwrap_or(mighty::CLI_STYLE)));
        }
        out.prop_str("titleMode", Some(pane.title_mode.as_deref().unwrap_or("auto")));
        out.prop_str("resolvedModel", resolved.as_deref());
        out.prop_bool("canSteer", false);
        // MC-28: the pane this one was forked from (`forkedFrom { paneId, requestId }`).
        if let Some(link) = &pane.forked_from {
            out.name("forkedFrom");
            out.begin_object();
            out.prop_str("paneId", Some(&link.pane_id));
            out.prop_str("requestId", link.request_id.as_deref());
            out.prop_str("title", link.title.as_deref());
            out.end_object();
        }
        // MC-225: reciprocal continuation links (handoff summary is never exposed to mobile summaries).
        if let Some(link) = &pane.continued_from {
            out.name("continuedFrom");
            out.begin_object();
            out.prop_str("paneId", Some(&link.pane_id));
            out.prop_str("title", link.title.as_deref());
            out.prop_str("provider", link.provider.as_deref());
            out.end_object();
        }
        if let Some(links) = pane.continued_to.as_ref().filter(|l| !l.is_empty()) {
            out.name("continuedTo");
            out.begin_array();
            for link in links {
                out.begin_object();
                out.prop_str("paneId", Some(&link.pane_id));
                out.prop_str("title", link.title.as_deref());
                out.prop_str("provider", link.provider.as_deref());
                out.end_object();
            }
            out.end_array();
        }
        // MC-29: the compare runs this pane started (`compareRuns [{ id, request, baseCommit, test, children [{ id, provider, model,
        // failure, costUsd, testState }] }]`), and a child's group (`compareId`). The phone draws none of it yet.
        if let Some(runs) = pane.compare_runs.as_ref().filter(|runs| !runs.is_empty()) {
            out.name("compareRuns");
            out.begin_array();
            for run in runs {
                out.begin_object();
                out.prop_str("id", Some(&run.id));
                out.prop_str("request", Some(&run.request.chars().take(400).collect::<String>()));
                out.prop_str("baseCommit", Some(&run.base_commit));
                out.prop_str("test", run.test_name.as_deref());
                out.prop_str("createdAt", run.created_at.as_deref());
                out.name("children");
                out.begin_array();
                for child in &run.children {
                    out.begin_object();
                    out.prop_str("id", Some(&child.id));
                    out.prop_str("provider", Some(&child.provider));
                    out.prop_str("model", child.model.as_deref());
                    out.prop_str("failure", child.failure.as_deref());
                    out.prop_opt_float("costUsd", child.cost_usd);
                    out.prop_str("testState", child.test_state.as_deref());
                    out.end_object();
                }
                out.end_array();
                out.end_object();
            }
            out.end_array();
        }
        if let Some(member) = &pane.compare_member {
            out.prop_str("compareId", Some(&member.group));
        }
        // MC-26: the desktop's mark on a pane waiting for the user (a terminal's notification or bell, a card, a failed setup).
        if let Some((kind, text, at)) = self.desk.attention(pane.id()) {
            out.name("attention");
            out.begin_object();
            out.prop_str("kind", Some(&kind));
            out.prop_str("text", Some(&text));
            out.prop_str("at", Some(&at));
            out.end_object();
        }
        // A pane in its own worktree: the bar the phone draws over it (branch, PORT and port block, counts, run actions; MC-25).
        if let Some(bar) = self.desk.pane_worktree(pane, snapshot, children) {
            write_worktree(&mut out, &bar);
        }
        // MC-34: the pane's agent runs in the OS sandbox (the phone's 샌드박스 badge).
        if self.desk.sandboxed(pane, snapshot) {
            out.prop_bool("sandboxed", true);
        }
        // MC-428: a pane that runs outside its workspace's root without a worktree bar (a usage-limit continuation in the
        // original worktree, an independent bot's own folder). Its result files come from that folder, so the phone must not
        // cut a link to the workspace's copy down to a name that matches the run's copy.
        let workspace = snapshot.workspace(pane.workspace_id());
        if pane
            .working_folder
            .as_deref()
            .is_some_and(|f| workspace.is_some_and(|w| std::path::Path::new(f) != std::path::Path::new(w.path())))
        {
            out.prop_bool("ownFolder", true);
        }
        // A Mighty Orchestration child: its sidebar row's parent and state, waiting while it asks for a human's answer
        // (`DelegationSidebar.shownState`, the sidebar's own test). A pane the delegation file does not list carries neither.
        if let Some(row) = children.iter().find(|row| row.id == pane.id()) {
            let asks_human = !pending.is_empty() || antigravity > 0;
            out.prop_str("parentSessionId", Some(&row.parent_session_id));
            out.prop_str("childState", Some(sidebar::shown_state(row.state, asks_human).name()));
        }
        out.end_object();
        out.finish()
    }

    /// MC-582: the keys of `waits`, in one order. Never a browser's: only a phone is told of these alerts.
    fn waiting_alerts(&self) -> Option<Vec<String>> {
        if self.web.is_some() {
            return None;
        }
        let mut keys: Vec<String> = self.desk.waiting_alerts()?.iter().map(|key| crate::push::hub::wait_key(key)).collect();
        keys.sort_unstable();
        keys.dedup();
        Some(keys)
    }

    /// `State()`: the phone's list.
    fn state(&self) -> String {
        let snapshot = self.desk.snapshot();
        let revision = self.notes().revisions.state();
        let host_name = self.desk.host_name();
        let allowed = self.allowed(&snapshot);
        let mut out = JsonOut::new();
        out.begin_object();
        out.prop_int("protocol", 1);
        out.prop_int("revision", revision);
        out.prop_str("hostName", Some(&host_name));
        out.name("workspaces");
        out.begin_array();
        for w in local_workspaces(&snapshot, allowed.as_deref()) {
            out.begin_object();
            out.prop_str("id", Some(w.id()));
            out.prop_str("name", Some(w.name()));
            if self.web.is_none() {
                out.prop_str("path", Some(w.path()));
            }
            out.end_object();
        }
        out.end_array();
        out.name("sessions");
        out.begin_array();
        let children = self.desk.child_rows();
        let now = DateTimeOffset::now();
        for pane in self.panes(&snapshot, allowed.as_deref()) {
            let summary = self.summary(&pane, self.revision(pane.id()), &snapshot, &children, Some(now), &self.decisions(pane.id()));
            out.raw(&summary);
        }
        out.end_array();
        if let Some(update) = self.app_update_phone(&snapshot) {
            out.name("appUpdate");
            update.write(&mut out);
        }
        // MC-107: moves whenever the bots, their reports or the approvals waiting change (absent on a desk without bots).
        if let Some((_, bots)) = self.notes().bots.as_ref() {
            out.prop_int("botsRevision", *bots);
        }
        // MC-158: moves whenever the loops change (absent on a desk without loops).
        if let Some((_, loops)) = self.notes().loops.as_ref() {
            out.prop_int("loopsRevision", *loops);
        }
        if let Some((_, revision)) = self.notes().glance.as_ref() {
            out.prop_int("glanceRevision", *revision);
        }
        // MC-393: moves whenever a browser starts or stops waiting for an answer (absent on a desk without the web).
        if let Some((_, revision)) = self.notes().web_approvals.as_ref() {
            out.prop_int("webApprovalsRevision", *revision);
        }
        // MC-582: what still waits for an answer, so a phone that missed a `resolved` push takes the other alerts down. The time is
        // read before the keys: what is asked meanwhile is newer than the list, and the phone leaves it alone.
        let at = DateTimeOffset::now().to_chrono().timestamp_millis();
        if let Some(keys) = self.waiting_alerts() {
            out.name("waits");
            out.begin_object();
            out.prop_int("at", at);
            out.name("keys");
            out.strings(&keys);
            out.end_object();
        }
        out.end_object();
        out.finish()
    }

    /// `SessionReply(pane, roles, body)`: the pane's detail. `body` (MC-53): the phone takes deltas and holds the window of this revision
    /// (None inside: none yet); without it the entries are the window whole and no mark is sent, byte for byte the answer C# gives.
    fn session_reply(&self, pane: &RunSession, roles: bool, body: Option<Option<&str>>) -> MobileReply {
        let detail = if roles { self.desk.role_extras(pane).unwrap_or_else(|| self.desk.extras(pane)) } else { self.desk.extras(pane) };
        let logs = pane.logs();
        let window = mighty::phone_entries(&logs[logs.len().saturating_sub(mighty::MAXIMUM_ENTRIES)..]);
        let answer = body.map(|since| self.bodies.answer(pane.id(), &window, since));
        reply(200, self.detail(pane, detail, (&window, answer.as_ref())))
    }

    /// `Detail(pane, detail)`, with the entries to send (`entries`: the window, and MC-53's answer when the phone asked
    /// for one: only the changed entries for a delta, and the mark after `hasOlder`).
    fn detail(
        &self,
        pane: &RunSession,
        mut detail: MobilePaneExtras,
        (window, body): (&Vec<LogEntry>, Option<&crate::body_delta::BodyAnswer>),
    ) -> String {
        let l = locale();
        let snapshot = self.desk.snapshot();
        let revision = self.revision(pane.id());
        let usage = pane.session_usage.as_ref();
        let logs = pane.logs();
        let mut out = JsonOut::new();
        out.begin_object();
        out.prop_int("protocol", 1);
        out.prop_int("revision", revision);
        out.name("session");
        let decisions = self.decisions(pane.id());
        out.raw(&self.summary(pane, revision, &snapshot, &self.desk.child_rows(), Some(DateTimeOffset::now()), &decisions));
        out.name("entries");
        out.list(body.and_then(|b| b.entries.as_ref()).unwrap_or(window));
        out.prop_bool("hasOlder", logs.len() > mighty::MAXIMUM_ENTRIES);
        if let Some(body) = body {
            out.name("body");
            body.mark.write(&mut out);
        }
        let mut permissions: Vec<MobilePermission> = decisions.pending.iter().map(|p| MobilePermission::from(p, &l)).collect();
        if let Some(card) = &decisions.antigravity {
            permissions.push(MobilePermission::from_antigravity(card, &l));
        }
        out.name("permissions");
        permissions.write(&mut out);
        out.name("queued");
        write_queued(&mut out, &detail.queued);
        if self.web.is_some() {
            out.prop_bool("hostOnly", detail.terminal_prompt.is_some());
            out.name("changes");
            let paths: Vec<_> = self
                .desk
                .web_changes(pane)
                .into_iter()
                .filter(|path| {
                    !path.is_empty()
                        && path.len() <= 1024
                        && !path.contains([':', '\\'])
                        && !path.chars().any(char::is_control)
                        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
                })
                .take(100)
                .collect();
            out.strings(&paths);
            prop_value(&mut out, "composer", self.desk.web_pills(pane).as_ref().map(web::row::pills).as_ref());
            // MC-506: the pane's settings for a browser the desktop lets change them (the web router trims them).
            if self.web.as_ref().is_some_and(crate::web::Scope::changes_settings) {
                prop_value(&mut out, "settings", detail.settings.as_ref());
            }
            out.end_object();
            return out.finish();
        }
        if let Some(usage) = usage {
            out.name("usage");
            out.begin_object();
            out.prop_str("model", usage.model.as_deref());
            out.prop_opt_int("contextUsedTokens", usage.context_used_tokens);
            out.prop_opt_int("contextWindowTokens", usage.context_window_tokens);
            let percent = match (usage.context_used_tokens, usage.context_window_tokens) {
                (Some(used), Some(window)) if used >= 0 && window > 0 => Some((used as f64 / window as f64 * 100.0).clamp(0.0, 100.0)),
                _ => None,
            };
            out.prop_opt_float("contextPercent", percent);
            out.prop_opt_int("totalTokens", usage.total_tokens);
            out.prop_opt_float("costUSD", usage.cost_usd);
            out.end_object();
        }
        out.prop_opt_float("elapsedSeconds", pane.run_timing.as_ref().map(|t| mighty_run::timing::elapsed(t, None)));
        prop_value(&mut out, "settings", detail.settings.as_ref());
        let mighty_part = detail.mighty.as_mut().filter(|v| !v.is_null()).map(|value| {
            out.name("mighty");
            let start = out.as_str().len();
            out.value(value);
            (value, start..out.as_str().len())
        });
        prop_value(&mut out, "statusLine", detail.status_line.as_ref());
        if let Some(limits) = mighty::rate_limits(usage.and_then(|u| u.rate_limits.as_deref()), &l) {
            out.name("rateLimits");
            limits.write(&mut out);
        }
        if let Some(targets) = detail.ask_targets.as_ref().filter(|t| !t.is_empty()) {
            out.name("askTargets");
            out.begin_array();
            for t in targets {
                out.begin_object();
                out.prop_str("id", Some(&t.id));
                out.prop_str("label", Some(&t.label));
                out.end_object();
            }
            out.end_array();
            out.prop_str("askTarget", detail.ask_target.as_deref());
        }
        if let Some(work) = detail.background_work.as_ref().filter(|w| !w.is_empty()) {
            out.name("backgroundWork");
            out.begin_array();
            for w in work {
                out.begin_object();
                out.prop_str("id", Some(&w.id));
                out.prop_str("kind", Some(&w.kind));
                out.prop_str("title", Some(&w.title));
                out.prop_str("status", Some(&w.status));
                out.prop_str("startedAt", Some(&w.started_at));
                out.prop_str("command", w.command.as_deref());
                out.prop_strings("outputTail", w.output_tail.as_ref());
                out.end_object();
            }
            out.end_array();
        }
        out.prop_opt_int("backgroundDone", detail.background_done.map(i64::from));
        if let Some(prompt) = &detail.terminal_prompt {
            out.name("terminalPrompt");
            out.begin_object();
            out.prop_str("id", Some(&prompt.id));
            out.prop_str("handle", Some(&prompt.handle));
            out.prop_str("text", Some(&prompt.text));
            out.name("options");
            out.strings(&prompt.options);
            out.prop_str("kind", Some(prompt.kind));
            out.prop_opt_bool("defaultYes", prompt.default_yes);
            out.end_object();
        }
        if let Some(blocked) = detail.sandbox_blocked.as_ref().filter(|b| !b.is_empty()) {
            out.name("sandboxBlocked");
            out.begin_array();
            for block in blocked {
                out.begin_object();
                out.prop_str("kind", Some(&block.kind));
                out.prop_str("what", Some(&block.what));
                out.prop_str("reason", Some(&block.reason));
                out.prop_str("at", Some(&block.at));
                out.end_object();
            }
            out.end_array();
        }
        if let Some(verify) = &detail.verify {
            out.name("verify");
            out.value(verify);
        }
        out.end_object();
        let mut reply = out.finish();
        // Re-encode only this value, without reading the desk, permissions or body delta a second time.
        if reply.len() > MAXIMUM_REPLY_BYTES
            && let Some((mighty, range)) = mighty_part
            && omit_result_history(mighty)
        {
            let mut compact = JsonOut::new();
            compact.value(mighty);
            reply.replace_range(range, compact.as_str());
        }
        reply
    }

    async fn route(self: &Arc<Self>, device: &str, from: &RequestSource, method: &str, path: &str, body: Option<&RawValue>) -> Routed {
        let l = locale();
        if !path.starts_with("/m1/") || path.contains('#') || path.contains('\\') {
            return Err(not_found());
        }
        let Ok(url) = url::Url::parse(&format!("http://mobile.invalid{path}")) else { return Err(not_found()) };
        if url.host_str() != Some("mobile.invalid") {
            return Err(not_found());
        }
        let route: Vec<String> = url.path().split('/').filter(|s| !s.is_empty()).map(unescape).collect();
        let route: Vec<&str> = route.iter().map(String::as_str).collect();
        let mut query: Query = vec![];
        for item in url.query().unwrap_or("").split('&').filter(|s| !s.is_empty()) {
            let (key, value) = item.split_once('=').unwrap_or((item, ""));
            let (key, value) = (unescape(key), unescape(value));
            if query.iter().any(|(k, _)| *k == key) {
                return Err(request(400, "Repeated query argument."));
            }
            query.push((key, value));
        }
        if method == "POST" && !query.is_empty() {
            return Err(request(400, "Unexpected query argument."));
        }
        // Always the authenticated device, never a body field (M/MobileRemoteService.swift push routes).
        if method == "POST"
            && route.len() == 3
            && route[1] == "push"
            && let Some(push) = self.options.push.as_ref().and_then(|lookup| lookup())
            && let Some(answer) = self.push_route(&push, route[2], device, body, &l)?
        {
            return Ok(answer);
        }
        if method == "GET" && route == ["m1", "info"] {
            return Ok(self.info());
        }
        if method == "GET" && (route == ["m1", "state"] || route.len() == 3 && route[1] == "sessions") {
            return self.poll(&route, &query).await;
        }
        if method == "POST" && route == ["m1", "app-update"] && query.is_empty() {
            return self.app_update(device, body, &l).await;
        }
        if method == "GET" && route == ["m1", "glance"] && query.is_empty() {
            if device == mighty_platform::pairing::identity_file::LEGACY {
                return Err(MobileError::request(403, l.get("phone.screenShare.refusal.legacyClient"), Some("legacyClient")));
            }
            let inner = self.clone();
            return blocking(move || {
                // A cold ledger can require disk I/O. Check both workspace visibility and account
                // sharing again after the read so an in-flight response cannot restore a revoked view.
                let scope = || {
                    let snapshot = inner.desk.snapshot();
                    let allowed = inner.allowed(&snapshot);
                    let limits = snapshot.mobile_remote.as_ref().is_some_and(|s| s.phone_share_limits);
                    let ids: Vec<_> = local_workspaces(&snapshot, allowed.as_deref()).into_iter().map(|w| w.id().to_string()).collect();
                    (ids, limits)
                };
                let initial = scope();
                let data = inner.desk.glance(&initial.0, false).ok_or_else(not_found)?;
                if scope() != initial {
                    return Err(not_found());
                }
                Ok(value_reply(200, &data))
            })
            .await;
        }
        if route == ["m1", "disk-cleanup"] && query.is_empty() {
            return self.disk_cleanup(method, device, body, &l).await;
        }
        if route.len() == 3 && route[1] == "screen-share" {
            return Err(request(503, "Screen sharing is not available on this host."));
        }
        if matches!(route.len(), 4 | 5)
            && route[1] == "workspaces"
            && route[3] == "workmap"
            && let Some(answer) = self.work_map(method, &route, &query, body, &l).await?
        {
            return Ok(answer);
        }
        if route.len() == 4
            && route[1] == "workspaces"
            && let Some(answer) = self.workspace(method, &route, &query, body, device, &l).await?
        {
            return Ok(answer);
        }
        if route.len() >= 4
            && route[1] == "uploads"
            && method == "POST"
            && let Some(answer) = self.upload(&route, body, device).await?
        {
            return Ok(answer);
        }
        if route.len() >= 4 && route[1] == "sessions" {
            return self.pane_route(method, &route, &query, body, (device, from), &l).await;
        }
        if route.len() >= 2 && BOT_ROUTES.contains(&route[1]) {
            return self.bot_route(method, &route, &query, body, device).await;
        }
        if route.len() >= 2 && route[1] == "loops" {
            return self.loop_route(method, &route, &query, body, device).await;
        }
        Err(not_found())
    }

    /// MC-158 / loopControl: `GET /m1/loops`, `GET /m1/loops/{id}/rounds`, `POST /m1/loops/draft|start`, and
    /// `POST /m1/loops/{id}/{pause|resume|stop|note|forget|merge|proposal|point}`, all held to the workspaces the phone sees.
    /// A desk without loops answers them as unknown routes.
    async fn loop_route(self: &Arc<Self>, method: &str, route: &[&str], query: &Query, body: Option<&RawValue>, device: &str) -> Routed {
        if method == "GET" && route == ["m1", "loops"] {
            if !query.is_empty() {
                return Err(request(400, "Unexpected query argument."));
            }
            let inner = self.clone();
            return blocking(move || {
                let snapshot = inner.desk.snapshot();
                let allowed = inner.allowed(&snapshot);
                inner.desk.loops(allowed.as_deref()).map(|value| value_reply(200, &value)).ok_or_else(not_found)
            })
            .await;
        }
        if method == "GET" && route.len() == 4 && route[3] == "rounds" {
            if !query.is_empty() {
                return Err(request(400, "Unexpected query argument."));
            }
            let id = route[2].to_string();
            let inner = self.clone();
            return blocking(move || {
                let snapshot = inner.desk.snapshot();
                let allowed = inner.allowed(&snapshot);
                match inner.desk.loop_rounds(&id, allowed.as_deref()) {
                    Some(Ok(value)) => Ok(value_reply(200, &value)),
                    Some(Err(err)) => Err(err),
                    None => Err(not_found()),
                }
            })
            .await;
        }
        if method == "POST" && route.len() == 3 && matches!(route[2], "draft" | "start") {
            if !query.is_empty() {
                return Err(request(400, "Unexpected query argument."));
            }
            let body = match body {
                None => Map::new(),
                Some(raw) if raw.get().trim() == "null" => Map::new(),
                Some(_) => body_object(body, MAXIMUM_BODY)?,
            };
            let allowed = self.allowed(&self.desk.snapshot());
            let request = crate::phone::desk::MobileLoopRequest {
                id: String::new(),
                verb: route[2].to_string(),
                body,
                device: device.to_string(),
                allowed,
            };
            let answer = self.desk.loop_action(request).await?;
            if route[2] != "draft" {
                self.changed();
            }
            return Ok(value_reply(200, &answer));
        }
        if method != "POST" || route.len() != 4 {
            return Err(not_found());
        }
        let body = match body {
            None => Map::new(),
            Some(raw) if raw.get().trim() == "null" => Map::new(),
            Some(_) => body_object(body, MAXIMUM_BODY)?,
        };
        let allowed = self.allowed(&self.desk.snapshot());
        let request = crate::phone::desk::MobileLoopRequest {
            id: route[2].to_string(),
            verb: route[3].to_string(),
            body,
            device: device.to_string(),
            allowed,
        };
        let answer = self.desk.loop_action(request).await?;
        self.changed();
        Ok(value_reply(200, &answer))
    }

    /// MC-107: `GET /m1/bots` (the 봇 tab: bots, reports, approvals) and the bot actions `POST /m1/bots/{handle}/{verb}`,
    /// `/m1/bot-reports/{id}/{verb}` and `/m1/bot-approvals/{id}/{verb}`, all held to the workspaces the phone sees; the desk checks
    /// and runs each action by the desktop's own rules. A desk without bots answers them as unknown routes.
    async fn bot_route(self: &Arc<Self>, method: &str, route: &[&str], query: &Query, body: Option<&RawValue>, device: &str) -> Routed {
        if method == "GET" && route == ["m1", "bots"] {
            if !query.is_empty() {
                return Err(request(400, "Unexpected query argument."));
            }
            let inner = self.clone();
            return blocking(move || {
                let snapshot = inner.desk.snapshot();
                let allowed = inner.allowed(&snapshot);
                inner.desk.bots(allowed.as_deref()).map(|value| value_reply(200, &value)).ok_or_else(not_found)
            })
            .await;
        }
        if method != "POST" || route.len() != 4 {
            return Err(not_found());
        }
        // No body is an empty one (every verb but `run` with a job takes nothing).
        let body = match body {
            None => Map::new(),
            Some(raw) if raw.get().trim() == "null" => Map::new(),
            Some(_) => body_object(body, MAXIMUM_BODY)?,
        };
        let allowed = self.allowed(&self.desk.snapshot());
        let request =
            MobileBotRequest { route: route[1..].iter().map(|s| s.to_string()).collect(), body, device: device.to_string(), allowed };
        let answer = self.desk.bot_action(request).await?;
        self.changed();
        Ok(value_reply(200, &answer))
    }

    fn push_route(
        &self,
        push: &PushHub,
        kind: &str,
        device: &str,
        body: Option<&RawValue>,
        l: &Locale,
    ) -> Result<Option<MobileReply>, MobileError> {
        use crate::identity::PushRegistrationResult;
        match kind {
            "register" => {
                let value = body_object(body, MAXIMUM_BODY)?;
                let handle = required(&value, "handle")?;
                if !recipients::valid_handle(handle) {
                    return Err(request(400, l.get("remote.error.badPushHandle")));
                }
                let Some(Value::Array(list)) = value.get("kinds") else { return Err(request(400, l.get("remote.error.badBody"))) };
                let names: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
                let kinds = recipients::kinds(&names);
                match push.register(device, handle, &kinds) {
                    PushRegistrationResult::Saved => Ok(Some(ok())),
                    PushRegistrationResult::NeedsToken => Err(request(409, l.get("remote.error.pushNeedsToken"))),
                    PushRegistrationResult::Unsaved => Err(request(503, l.get("mobileRemote.device.saveFailed"))),
                }
            }
            "unregister" => {
                if !push.unregister(device) {
                    return Err(request(503, l.get("mobileRemote.device.saveFailed")));
                }
                Ok(Some(ok()))
            }
            "viewing" => {
                // No body, no sessionId and sessionId: null all clear the view.
                let empty = body.is_none_or(|raw| raw.get().trim() == "null");
                if empty {
                    push.viewing(device, None);
                } else {
                    let value = body_object(body, MAXIMUM_BODY)?;
                    match value.get("sessionId") {
                        None | Some(Value::Null) => push.viewing(device, None),
                        Some(Value::String(shown)) if wire::identifier(shown) => push.viewing(device, Some(shown.clone())),
                        _ => return Err(request(404, l.get("remote.error.paneNotFound"))),
                    }
                }
                Ok(Some(ok()))
            }
            _ => Ok(None),
        }
    }

    fn info(&self) -> MobileReply {
        let mut capabilities: Vec<String> = CAPABILITIES.iter().map(|c| c.to_string()).collect();
        for extra in extra_capabilities(Some(self.desk.extra_capabilities()), self.options.screen_share) {
            if !capabilities.contains(&extra) {
                capabilities.push(extra);
            }
        }
        let direct = self.desk.direct_endpoints();
        reply(
            200,
            object(|o| {
                o.prop_str("hostId", Some(&self.desk.host_id()));
                o.prop_str("hostName", Some(&self.desk.host_name()));
                o.prop_str("appVersion", Some(&self.desk.app_version()));
                o.prop_str("platform", Some(self.options.platform));
                o.name("capabilities");
                o.strings(&capabilities);
                o.name("direct");
                o.strings(&direct);
            }),
        )
    }

    /// `GET /m1/state` and `GET /m1/sessions/{id}`: each scope waits on its own revision, 100 ms at a time, at most `wait` seconds.
    async fn poll(self: &Arc<Self>, route: &[&str], query: &Query) -> Routed {
        let detail = route[1] == "sessions";
        if query.iter().any(|(k, _)| {
            !matches!(k.as_str(), "since" | "wait") && !(detail && matches!(k.as_str(), "structure" | "roles" | crate::body_delta::QUERY))
        }) {
            return Err(request(400, "Unexpected poll argument."));
        }
        // An older phone's `structure=<tag>` (the 파이프라인 it asked for, retired in MC-113) is taken and left unread.
        // MC-53 (`bodyDelta`): the revision of the entry window the phone holds (empty: none yet, but it takes deltas).
        let body: Option<Option<String>> = match query_get(query, crate::body_delta::QUERY) {
            None => None,
            Some(value) => Some(
                crate::body_delta::since_value(value)
                    .ok_or_else(|| request(400, format!("Invalid {}.", crate::body_delta::QUERY)))?
                    .map(str::to_string),
            ),
        };
        let since = number(query, "since", 0, i64::MAX, 0)?;
        let wait = number(query, "wait", 0, 10, 0)?;
        let roles = query_get(query, "roles").is_some() && number(query, "roles", 0, 999_999_999_999, 0)? > 0;
        let id = detail.then(|| route[2].to_string());
        if let Some(id) = &id {
            self.session(id)?;
        }
        // Each reading of the desk is off the caller's thread (the desk may take the app's locks and read the disk).
        let current = |inner: Arc<Inner>, id: Option<String>| async move {
            blocking(move || {
                inner.observe()?;
                let notes = inner.notes();
                Ok(match &id {
                    None => notes.revisions.state(),
                    Some(id) => notes.revisions.session(id),
                })
            })
            .await
        };
        if current(self.clone(), id.clone()).await? <= since && wait > 0 {
            let until = tokio::time::Instant::now() + Duration::from_secs(wait as u64);
            loop {
                // Register interest before checking the revision so no `changed()` notification between check and await is lost.
                let notified = self.notify.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if current(self.clone(), id.clone()).await? > since || tokio::time::Instant::now() >= until {
                    break;
                }
                if tokio::time::timeout_at(until, notified).await.is_err() {
                    break;
                }
            }
        }
        let inner = self.clone();
        blocking(move || match id {
            None => Ok(reply(200, inner.state())),
            Some(id) => {
                let pane = inner.session(&id)?;
                Ok(inner.session_reply(&pane, roles, body.as_ref().map(Option::as_deref)))
            }
        })
        .await
    }

    /// GitHub #101: the disk cleanup window on the phone. It reaches every worktree under the root, so only a phone that sees every
    /// workspace (no share list) and is no legacy client may use it.
    async fn disk_cleanup(&self, method: &str, device: &str, body: Option<&RawValue>, l: &Locale) -> Routed {
        if device == mighty_platform::pairing::identity_file::LEGACY {
            return Err(MobileError::request(403, l.get("phone.screenShare.refusal.legacyClient"), Some("legacyClient")));
        }
        if self.allowed(&self.desk.snapshot()).is_some() {
            return Err(request(403, l.get("diskCleanup.phone.shared")));
        }
        match method {
            "GET" => {
                let Some(scan) = self.desk.disk_cleanup_scan() else { return Err(not_found()) };
                Ok(value_reply(200, &scan.await))
            }
            "POST" => {
                let value = body_object(body, MAXIMUM_BODY)?;
                if !matches!(text(&value, "action"), Some("apply" | "pin" | "retry")) {
                    return Err(request(400, "Unknown disk cleanup action."));
                }
                let answer = self.desk.disk_cleanup_act(value).await?;
                Ok(value_reply(200, &answer))
            }
            _ => Err(not_found()),
        }
    }

    async fn app_update(&self, device: &str, body: Option<&RawValue>, l: &Locale) -> Routed {
        if device == mighty_platform::pairing::identity_file::LEGACY {
            return Err(MobileError::request(403, l.get("phone.screenShare.refusal.legacyClient"), Some("legacyClient")));
        }
        let value = body_object(body, MAXIMUM_BODY)?;
        let install = text(&value, "action") == Some("install");
        if !install && text(&value, "action") != Some("check") {
            return Err(request(400, l.get("appUpdate.mobile.badAction")));
        }
        let snapshot = self.desk.snapshot();
        let Some(state) = self.app_update_phone(&snapshot) else { return Err(request(409, l.get("appUpdate.mobile.unavailable"))) };
        if install && state.running > 0 && value.get("confirm") != Some(&Value::Bool(true)) {
            return Err(request(409, l.get_with("appUpdate.mobile.runningRequests", &[("count", &state.running.to_string())])));
        }
        self.desk.app_update_act(install).await?;
        let after = self.app_update_phone(&self.desk.snapshot()).unwrap_or(state);
        Ok(reply(200, after.to_json()))
    }

    async fn work_map(
        &self,
        method: &str,
        route: &[&str],
        query: &Query,
        body: Option<&RawValue>,
        l: &Locale,
    ) -> Result<Option<MobileReply>, MobileError> {
        // Only this PC's workspaces: a remote one's history is on its host.
        let snapshot = self.desk.snapshot();
        let Some(mapped) =
            local_workspaces(&snapshot, self.allowed(&snapshot).as_deref()).into_iter().find(|w| w.id() == route[2]).cloned()
        else {
            return Err(request(404, "Workspace not found."));
        };
        if method == "GET" && route.len() == 4 && query.is_empty() {
            let Some(read) = self.desk.work_map_read(&mapped) else { return Err(request(404, "Workspace not found.")) };
            let model = read.await?;
            return Ok(Some(reply(200, phone_work_map(&model))));
        }
        if method == "POST" && route.len() == 5 && route[4] == "summarize" {
            let value = body_object(body, MAXIMUM_BODY)?;
            let key = required(&value, "key")?.to_string();
            let Some(start) = self.desk.work_map_summarize(&mapped, &key) else { return Err(request(404, "Workspace not found.")) };
            return match start.await? {
                WorkMapStart::Started => Ok(Some(reply(202, object(|o| o.prop_bool("ok", true))))),
                WorkMapStart::Busy => Err(request(409, l.get("workMap.error.busy"))),
                WorkMapStart::UnknownKey => Err(request(400, "Unknown version.")),
                WorkMapStart::Unavailable => Err(request(404, "Workspace not found.")),
            };
        }
        if self.desk.work_map_read(&mapped).is_none() {
            return Err(request(404, "Workspace not found."));
        }
        Ok(None)
    }

    async fn workspace(
        self: &Arc<Self>,
        method: &str,
        route: &[&str],
        query: &Query,
        body: Option<&RawValue>,
        device: &str,
        l: &Locale,
    ) -> Result<Option<MobileReply>, MobileError> {
        let listing = method == "GET" && route[3] == "files";
        let files = method == "GET" && matches!(route[3], "files" | "file");
        let snapshot = self.desk.snapshot();
        let Some(workspace) =
            local_workspaces(&snapshot, self.allowed(&snapshot).as_deref()).into_iter().find(|w| w.id() == route[2]).cloned()
        else {
            return Err(if files { files::workspace_not_found(l) } else { request(404, "Workspace not found.") });
        };
        if method == "POST" && route[3] == "sessions" {
            let value = body_object(body, MAXIMUM_BODY)?;
            if required(&value, "kind")? != "claude" {
                return Err(request(409, "Create terminal panes on the desktop."));
            }
            let provider = text(&value, "provider").unwrap_or("claude");
            if !wire::PROVIDERS.contains(&provider) {
                return Err(request(400, "Unknown provider."));
            }
            let created = self
                .desk
                .action(MobileDesktopAction {
                    session_id: workspace.id().into(),
                    action: if self.web.is_some() { "web-create".into() } else { "create".into() },
                    body: Value::Object(value.clone()),
                    attachments: None,
                    source: None,
                })
                .await?;
            self.changed();
            let created = answer_value(&created);
            return Ok(Some(reply(201, object(|o| prop_value(o, "sessionId", Some(&created))))));
        }
        if !files {
            return Ok(None);
        }
        // "fileChanges": the preview's changes=1, with the pane and run whose originals count, each optional.
        let unexpected = || request(400, "Unexpected file argument.");
        let changes = match (route[3] == "file", query_get(query, "changes")) {
            (true, Some("1")) => true,
            (true, Some(_)) => return Err(unexpected()),
            _ => false,
        };
        if query.iter().any(|(k, _)| k != "path" && !(changes && matches!(k.as_str(), "changes" | "session" | "run" | "folder"))) {
            return Err(unexpected());
        }
        let session = query_get(query, "session");
        let run = query_get(query, "run");
        // MC-429: the result list's folder mark, only with the pane and run of a result link.
        let folder = query_get(query, "folder");
        if session.is_some_and(|s| !wire::identifier(s))
            || run.is_some_and(|r| !wire::identifier(r))
            || folder.is_some_and(|f| session.is_none() || run.is_none() || f.len() != 16 || !f.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(unexpected());
        }
        let relative = files::validated_path(query_get(query, "path"), listing, l)?;
        let changes = changes.then(|| FileScope {
            session: session.map(str::to_string),
            run: run.map(str::to_string),
            folder: folder.map(str::to_string),
        });
        self.files(&workspace, relative, listing, device, changes, l).await.map(Some)
    }

    /// The read-only file routes: the folder and the file are read off the caller's thread two at a time; only an image's decode waits
    /// for the preview slot, one at a time, a newer preview from the same phone taking an older one's place. The work runs on a task of
    /// its own holding its slots until it ends: a phone that drops the request frees no slot while its reads or its decode still run.
    async fn files(
        self: &Arc<Self>,
        workspace: &Workspace,
        relative: String,
        listing: bool,
        device: &str,
        changes: Option<FileScope>,
        l: &Locale,
    ) -> Routed {
        let permit = self.file_slots.clone().acquire_owned().await.map_err(|_| MobileError::Failed("closed".into()))?;
        let (inner, workspace, device, locale) = (self.clone(), workspace.clone(), device.to_string(), *l);
        tokio::spawn(async move { inner.file_work(permit, workspace, relative, listing, device, changes, locale).await })
            .await
            .map_err(|_| MobileError::Failed("the file route stopped".into()))?
    }

    #[allow(clippy::too_many_arguments)]
    async fn file_work(
        self: Arc<Self>,
        permit: tokio::sync::OwnedSemaphorePermit,
        workspace: Workspace,
        relative: String,
        listing: bool,
        device: String,
        changes: Option<FileScope>,
        locale: Locale,
    ) -> Routed {
        let root = PathBuf::from(workspace.path());
        let id = workspace.id().to_string();
        if listing {
            let found = blocking(move || {
                let _slot = permit;
                files::listing(&id, &relative, &root, &locale)
            })
            .await?;
            return Ok(reply(200, files::fitted_listing(found).to_json()));
        }
        // A pane of another workspace never lends this one its originals; a delegated child's file and its originals are read in its
        // worktree folder, where they were captured.
        let desk = self.desk.clone();
        let (stage_id, stage_relative, scope) = (id.clone(), relative.clone(), changes.clone());
        let (mut stage, pane, folder) = blocking(move || {
            let snapshot = desk.snapshot();
            let pane = scope
                .as_ref()
                .and_then(|scope| scope.session.as_deref())
                .and_then(|session| snapshot.session(session))
                .filter(|p| p.workspace_id() == stage_id);
            let folder = pane.and_then(|p| desk.run_folder(p.id())).map(PathBuf::from).unwrap_or(root);
            // A result link names both a pane and a run. Losing its pane or worktree must not open a same-named
            // file in another checkout. A plain file-browser request has no such scope.
            if let Some(scope) = scope.as_ref().filter(|s| s.session.is_some() && s.run.is_some()) {
                pane.ok_or_else(|| files::not_found(&locale))?;
                snapshot
                    .workspace(&stage_id)
                    .filter(|w| w.is_local() && w.path() == workspace.path())
                    .ok_or_else(|| files::not_found(&locale))?;
                // MC-429: the list was checked in the folder its mark names. The pane has moved since (a worktree merged away,
                // a continuation in another checkout): the same name there is another file. A phone from before the mark sends none.
                if scope.folder.as_deref().is_some_and(|mark| mark != folder_mark(&folder.to_string_lossy())) {
                    return Err(files::not_found(&locale));
                }
            }
            let stage = files::prepare(&stage_id, &stage_relative, &folder, mighty_composer::files::file_handles().as_ref(), &locale)?;
            Ok((stage, pane.map(|p| p.id().to_string()), folder))
        })
        .await?;
        // Only text has changes, worked out in the same two slots.
        if let Some(FileScope { run, .. }) = &changes
            && stage.image.is_none()
            && matches!(stage.preview.kind.as_str(), "source" | "markdown")
        {
            let originals = pane.as_ref().and_then(|p| self.desk.originals_run(p, run.as_deref()));
            stage.preview.changes =
                self.desk.file_changes(folder.to_string_lossy().into_owned(), relative.clone(), pane.clone(), originals).await?;
        }
        drop(permit);
        let preview = stage.preview;
        let Some(mut file) = stage.image else { return Ok(reply(200, files::fitted_preview(preview).to_json())) };
        if !self.previews.acquire(&device).await {
            return Err(files::superseded(&locale));
        }
        let held = Held(self.previews.clone());
        let bytes = blocking(move || files::image_bytes(&mut file, &locale)).await?;
        let answer = self.image(preview, bytes).await;
        drop(held);
        Ok(answer)
    }

    async fn image(&self, preview: MobileFilePreview, bytes: Option<Vec<u8>>) -> MobileReply {
        let Some(bytes) = bytes else { return reply(200, MobileFilePreview { reason: Some("tooLarge".into()), ..preview }.to_json()) };
        // An svg that would load something besides itself is never drawn.
        if mighty_files::classify::file_extension(&preview.name) == "svg" && mighty_composer::svg::svg_loads_external_content(&bytes) {
            return reply(200, MobileFilePreview { reason: Some("undecodable".into()), ..preview }.to_json());
        }
        let drawn = self.desk.image_preview(preview.name.clone(), bytes).await;
        match drawn.image {
            // A picture sent as it is (no sizes: C#'s router without a decoder) or its thumbnail with both sizes.
            Some(image) => {
                let sized = image.width > 0 || image.height > 0;
                reply(
                    200,
                    MobileFilePreview {
                        kind: "image".into(),
                        mime: Some(image.mime),
                        width: sized.then_some(image.width),
                        height: sized.then_some(image.height),
                        thumbnail_width: sized.then_some(image.thumbnail_width),
                        thumbnail_height: sized.then_some(image.thumbnail_height),
                        data: Some(image.data),
                        ..preview
                    }
                    .to_json(),
                )
            }
            None => {
                reply(200, MobileFilePreview { reason: Some(drawn.reason.unwrap_or_else(|| "undecodable".into())), ..preview }.to_json())
            }
        }
    }

    async fn upload(&self, route: &[&str], body: Option<&RawValue>, device: &str) -> Result<Option<MobileReply>, MobileError> {
        if route.len() == 5
            && route[3] == "chunks"
            && let Some(index) = parse_long(route[4]).filter(|i| i32::try_from(*i).is_ok())
        {
            let value = body_object(body, MAXIMUM_CHUNK_BODY)?;
            let encoded: String = required(&value, "dataBase64")?.chars().filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n')).collect();
            let data = base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_| MobileError::Invalid)?;
            if data.len() > CHUNK_SIZE {
                return Err(request(413, "Chunk exceeds limit."));
            }
            let (uploads, upload, owner) = (self.uploads.clone(), route[2].to_string(), device.to_string());
            let received = blocking(move || uploads.append(&upload, &owner, index, &data)).await?;
            return Ok(Some(reply(
                200,
                object(|o| {
                    o.prop_bool("ok", true);
                    o.prop_int("received", received as i64);
                }),
            )));
        }
        if route.len() == 4 && route[3] == "complete" {
            let attachment = self.uploads.complete(route[2], device)?;
            return Ok(Some(reply(
                200,
                object(|o| {
                    o.name("attachment");
                    attachment.write(o);
                }),
            )));
        }
        if route.len() == 4 && route[3] == "cancel" {
            self.uploads.cancel(route[2], device)?;
            return Ok(Some(ok()));
        }
        Ok(None)
    }

    async fn act(&self, session: &str, action: &str, body: Value) -> Result<ActionAnswer, MobileError> {
        self.desk
            .action(MobileDesktopAction { session_id: session.into(), action: action.into(), body, attachments: None, source: None })
            .await
    }

    async fn pane_route(
        self: &Arc<Self>,
        method: &str,
        route: &[&str],
        query: &Query,
        body: Option<&RawValue>,
        (device, from): (&str, &RequestSource),
        l: &Locale,
    ) -> Routed {
        let pane = self.session(route[2])?;
        let id = pane.id().to_string();
        if method == "GET" && route.len() == 4 && route[3] == "entries" {
            if query.iter().any(|(k, _)| !matches!(k.as_str(), "before" | "limit")) {
                return Err(request(400, "Unexpected history argument."));
            }
            let limit = number(query, "limit", 1, mighty::MAXIMUM_PAGE_LIMIT, mighty::DEFAULT_PAGE_LIMIT)? as usize;
            let entries = pane.logs();
            let (page, more) = match query_get(query, "before") {
                Some(before) => mighty::page(entries, before, limit),
                None => (entries[entries.len().saturating_sub(limit)..].to_vec(), entries.len() > limit),
            };
            return Ok(reply(
                200,
                object(|o| {
                    o.name("entries");
                    o.list(&mighty::phone_entries(&page));
                    o.prop_bool("hasMore", more);
                }),
            ));
        }
        if pane.kind() != "claude" {
            return Err(request(409, "Use the desktop for this pane."));
        }
        if method == "GET" && route.len() == 4 && route[3] == "commands" && query.is_empty() {
            let (inner, locale) = (self.clone(), *l);
            return blocking(move || inner.commands(&pane, &locale)).await;
        }
        if method == "GET" && route.len() == 4 && route[3] == "prompts" && query.is_empty() {
            let prompts = self.desk.saved_prompts(pane.workspace_id());
            let mut out = JsonOut::new();
            out.begin_object();
            out.prop_int("protocol", 1);
            out.name("prompts");
            out.begin_array();
            for p in &prompts {
                out.begin_object();
                out.prop_str("id", Some(&p.id));
                out.prop_str("name", Some(&p.name));
                out.prop_str("text", Some(&p.text));
                out.prop_str("scope", Some(if p.workspace_id.is_some() { "workspace" } else { "all" }));
                out.end_object();
            }
            out.end_array();
            out.end_object();
            return Ok(reply(200, out.finish()));
        }
        // The worktree bar's actions (the Swift Mac host's route, now the Rust host's too): `{ protocol, done, message?, confirm? }`.
        // A merge that something still warns about answers `confirm { title, message, warnings }` until the phone asks again with
        // `confirmed: true` (MC-27: asked once more, never blocked).
        if method == "POST" && route.len() == 4 && route[3] == "worktree" {
            let value = body_object(body, MAXIMUM_BODY)?;
            let action = required(&value, "action")?;
            if !matches!(action, "refresh" | "merge" | "commitMerge" | "undo" | "resolveConflict" | "discard") {
                return Err(request(400, "Unknown worktree action."));
            }
            let confirmed = matches!(value.get("confirmed"), Some(Value::Bool(true)));
            let answer = self.act(&id, "worktree", json!({"action": action, "confirmed": confirmed})).await?;
            self.changed();
            return Ok(value_reply(200, &answer_value(&answer)));
        }
        // MC-27: the pre-merge checks of the pane's worktree (`mergeChecks`), read now.
        if method == "GET" && route.len() == 4 && route[3] == "checks" {
            if !query.is_empty() {
                return Err(request(400, "Unexpected query argument."));
            }
            let answer = self.act(&id, "checks", json!({})).await?;
            return Ok(value_reply(200, &answer_value(&answer)));
        }
        // MC-29: one compare run of the pane (`compare`): its children read now, and the compare view's actions on them.
        if route.len() == 5 && route[3] == "compare" {
            let group = route[4];
            if !wire::identifier(group) {
                return Err(request(404, "Compare run not found."));
            }
            if method == "GET" {
                if !query.is_empty() {
                    return Err(request(400, "Unexpected query argument."));
                }
                let answer = self.act(&id, "compare-view", json!({"compareId": group})).await?;
                return Ok(value_reply(200, &answer_value(&answer)));
            }
            if method == "POST" {
                let value = body_object(body, MAXIMUM_BODY)?;
                let action = required(&value, "action")?;
                if !matches!(action, "merge" | "discard" | "discardRest") {
                    return Err(request(400, "Unknown compare action."));
                }
                let child = text(&value, "childId");
                if child.is_some_and(|c| !wire::identifier(c)) || (action != "discardRest" && child.is_none()) {
                    return Err(request(400, "Invalid childId."));
                }
                let ids: Vec<&str> = match value.get("ids") {
                    None | Some(Value::Null) => vec![],
                    Some(Value::Array(list)) if list.len() <= 16 => list
                        .iter()
                        .map(|v| v.as_str().filter(|s| wire::identifier(s)))
                        .collect::<Option<_>>()
                        .ok_or_else(|| request(400, "Invalid ids."))?,
                    Some(_) => return Err(request(400, "Invalid ids.")),
                };
                if action == "discardRest" && ids.is_empty() {
                    return Err(request(400, "Invalid ids."));
                }
                let confirmed = matches!(value.get("confirmed"), Some(Value::Bool(true)));
                let forwarded = json!({"compareId": group, "action": action, "childId": child, "ids": ids, "confirmed": confirmed});
                let answer = self.act(&id, "compare-action", forwarded).await?;
                self.changed();
                return Ok(value_reply(200, &answer_value(&answer)));
            }
        }
        if method == "POST" && route.len() == 4 {
            let operation = route[3];
            if operation == "permission" {
                // An Antigravity card is answered here too: allow alone is once, with always always; always never comes without allow.
                let value = body_object(body, MAXIMUM_BODY)?;
                let request_id = required(&value, "requestId")?.to_string();
                let run_id = required(&value, "runId")?.to_string();
                if !wire::identifier(&request_id) || !wire::identifier(&run_id) {
                    return Err(request(400, l.get("remote.error.badPermissionId")));
                }
                let Some(Value::Bool(allow)) = value.get("allow").cloned() else { return Err(request(400, "Missing permission choice.")) };
                let always = match value.get("always") {
                    None | Some(Value::Bool(false)) | Some(Value::Null) => false,
                    Some(Value::Bool(true)) => true,
                    _ => return Err(request(400, "Invalid permission choice.")),
                };
                if always && !allow {
                    return Err(request(400, l.get("remote.error.alwaysNeedsAllow")));
                }
                if self.desk.pending_antigravity_card(&id, &request_id, &run_id).is_some() {
                    let decision = match mighty_run::antigravity::permissions::decision(allow, always) {
                        mighty_run::antigravity::permissions::PermissionDecision::Once => "once",
                        mighty_run::antigravity::permissions::PermissionDecision::Always => "always",
                        mighty_run::antigravity::permissions::PermissionDecision::Deny => "deny",
                    };
                    let answer = json!({"requestId": request_id, "runId": run_id, "decision": decision});
                    if let ActionAnswer::Value(Value::String(failure)) = self.act(&id, "antigravityPermission", answer).await? {
                        return Err(request(409, failure));
                    }
                    self.changed();
                    return Ok(ok());
                }
                if always {
                    return Err(request(409, l.get("remote.error.notAntigravityPermission")));
                }
            }
            if matches!(operation, "permission" | "answers") {
                let value = body_object(body, MAXIMUM_BODY)?;
                let request_id = required(&value, "requestId")?;
                let run_id = required(&value, "runId")?;
                let pending = self.pending(&id).into_iter().find(|p| p.id == request_id && p.run_id == run_id);
                if pending.is_none() || !self.desk.is_session_running(&id) {
                    return Err(request(409, "Request is no longer pending."));
                }
                if operation == "permission" {
                    let Some(Value::Bool(allow)) = value.get("allow") else { return Err(request(400, "Missing permission choice.")) };
                    self.desk.respond_to_tool_permission(&id, request_id, *allow).await?;
                } else {
                    let invalid = || request(400, "Invalid answers.");
                    let Some(Value::Object(answers)) = value.get("answers") else { return Err(invalid()) };
                    if answers.len() > 16 {
                        return Err(invalid());
                    }
                    let parsed = mighty::answers(answers).ok_or_else(invalid)?;
                    self.desk.answer_questionnaire(&id, request_id, parsed).await?;
                }
                self.changed();
                return Ok(ok());
            }
            if operation == "plan" {
                // One of the plan card's four answers (macOS MobilePlanAnswer).
                let value = body_object(body, MAXIMUM_BODY)?;
                let request_id = required(&value, "requestId")?;
                let run_id = required(&value, "runId")?;
                if !wire::identifier(request_id) || !wire::identifier(run_id) {
                    return Err(request(400, l.get("plan.error.invalidRequest")));
                }
                let feedback = text(&value, "feedback");
                let decision = match text(&value, "decision") {
                    Some("approveAutoEdit") => PlanDecision::approve_auto_edit(),
                    Some("approveConfirmEach") => PlanDecision::approve_confirm_each(),
                    Some("revise") => PlanDecision::revise(feedback.unwrap_or("")),
                    Some("cancel") => PlanDecision::cancel(),
                    _ => return Err(request(400, l.get("plan.error.invalidDecision"))),
                };
                if decision.kind == "revise" {
                    plan_mode::validated_feedback(feedback).map_err(|e| request(400, e.message()))?;
                }
                let pending = self.pending(&id).into_iter().find(|p| p.id == request_id && p.run_id == run_id);
                let Some(pending) = pending.filter(|_| self.desk.is_session_running(&id)) else {
                    return Err(request(409, "Request is no longer pending."));
                };
                if !pending.can_answer_plan {
                    return Err(request(409, l.get("plan.error.notPlan")));
                }
                self.desk.answer_plan(&id, request_id, decision).await?;
                self.changed();
                return Ok(ok());
            }
            if operation == "terminal-prompt" {
                // The answer to the card of a command waiting for input; the text of a secret is passed on and never kept.
                let value = body_object(body, MAXIMUM_BODY)?;
                let typed = TerminalPromptAnswer::from_phone(text(&value, "promptId"), text(&value, "answer"), text(&value, "text"))
                    .ok_or_else(|| request(400, l.get("terminalPrompt.error.badAnswer")))?;
                let forwarded = json!({"promptId": text(&value, "promptId"), "answer": typed.name, "text": typed.line});
                if !matches!(self.act(&id, operation, forwarded).await?, ActionAnswer::Value(Value::Bool(true))) {
                    return Err(request(409, l.get("terminalPrompt.error.gone")));
                }
                self.changed();
                return Ok(ok());
            }
            if operation == "uploads" {
                let value = body_object(body, MAXIMUM_BODY)?;
                // C#'s `TryGetInt32`: no size, or a number that is no 32-bit integer, is 400; a size that is no number throws
                // (`InvalidOperationException`: 409, the pane changed).
                let size = match value.get("size") {
                    None => return Err(request(400, "Invalid size.")),
                    Some(Value::Number(n)) => {
                        n.as_i64().filter(|s| i32::try_from(*s).is_ok()).ok_or_else(|| request(400, "Invalid size."))?
                    }
                    Some(_) => return Err(MobileError::Changed),
                };
                let name = required(&value, "name")?.to_string();
                let (uploads, session, device) = (self.uploads.clone(), id.clone(), device.to_string());
                let ticket = blocking(move || uploads.begin(&session, &device, &name, size)).await?;
                return Ok(reply(201, ticket.to_json()));
            }
            if operation == "submit" {
                let value = body_object(body, MAXIMUM_BODY)?;
                let ids: Vec<String> = match value.get("attachments") {
                    None | Some(Value::Null) => vec![],
                    Some(Value::Array(list)) => {
                        list.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<_>>().ok_or(MobileError::Invalid)?
                    }
                    Some(_) => return Err(MobileError::Invalid),
                };
                request_text(&value, !ids.is_empty())?;
                if let Some(mode) = text(&value, "mode")
                    && !matches!(mode, "queue" | "steer")
                {
                    return Err(request(400, "Unknown submit mode."));
                }
                // The slot, the claim and the action on a task of their own: a phone that drops the request neither frees the slot
                // nor leaves the claim's uploads claimable while the action still runs; the claim is spent only once it was accepted.
                let permit = self.submit_slots.clone().acquire_owned().await.map_err(|_| MobileError::Failed("closed".into()))?;
                let (inner, device, source) = (self.clone(), device.to_string(), from.clone());
                let result = tokio::spawn(async move {
                    let _slot = permit;
                    let (uploads, session, owner) = (inner.uploads.clone(), id.clone(), device);
                    let claim = blocking(move || uploads.claim(&ids, &session, &owner)).await?;
                    let result = inner
                        .desk
                        .action(MobileDesktopAction {
                            session_id: id,
                            action: if inner.web.is_some() { "web-submit".into() } else { "submit".into() },
                            body: Value::Object(value),
                            attachments: Some(claim.attachments.clone()),
                            source: Some(source),
                        })
                        .await;
                    inner.uploads.finish(&claim, result.is_ok());
                    if result.is_ok() {
                        inner.changed();
                    }
                    result
                })
                .await
                .map_err(|_| MobileError::Failed("the submit stopped".into()))??;
                return Ok(reply(202, submit_reply(&result)));
            }
            if operation == "prompt-send" {
                let value = body_object(body, MAXIMUM_BODY)?;
                let prompt_id = required(&value, "promptId")?.to_string();
                if !wire::identifier(&prompt_id) {
                    return Err(request(400, "Invalid saved prompt id."));
                }
                if let Some(mode) = text(&value, "mode")
                    && !matches!(mode, "queue" | "steer")
                {
                    return Err(request(400, "Unknown submit mode."));
                }
                let permit = self.submit_slots.clone().acquire_owned().await.map_err(|_| MobileError::Failed("closed".into()))?;
                let (inner, source) = (self.clone(), from.clone());
                let answer = tokio::spawn(async move {
                    let _slot = permit;
                    let result = inner
                        .desk
                        .action(MobileDesktopAction {
                            session_id: id,
                            action: "prompt-send".into(),
                            body: Value::Object(value),
                            attachments: None,
                            source: Some(source),
                        })
                        .await;
                    if result.is_ok() {
                        inner.changed();
                    }
                    result
                })
                .await
                .map_err(|_| MobileError::Failed("the prompt send stopped".into()))??;
                let payload = answer_value(&answer);
                return Ok(reply(
                    202,
                    object(|o| {
                        let outcome = payload.get("outcome").and_then(Value::as_str).unwrap_or("started");
                        o.prop_str("accepted", Some(outcome));
                        o.prop_str("outcome", Some(outcome));
                        o.prop_str("text", payload.get("text").and_then(Value::as_str).or(Some("")));
                        o.prop_str("entryId", payload.get("entryId").and_then(Value::as_str));
                        o.prop_str("runId", payload.get("runId").and_then(Value::as_str));
                        // MC-444: the phone's own send id, and whether this answered a send that already arrived.
                        o.prop_str("sendId", payload.get("sendId").and_then(Value::as_str));
                        if payload.get("repeat").and_then(Value::as_bool) == Some(true) {
                            o.prop_bool("repeat", true);
                        }
                    }),
                ));
            }
            if operation == "setAskTarget" {
                // The pane's "send to" choice: a target id it offers, or null for Claude. Which ids it offers is the desktop's.
                let value = body_object(body, MAXIMUM_BODY)?;
                if value.get("target").is_some_and(|t| !(t.is_string() || t.is_null())) {
                    return Err(request(400, l.get("remote.error.badBody")));
                }
                self.act(&id, operation, Value::Object(value)).await?;
                self.changed();
                return Ok(ok());
            }
            if matches!(operation, "stop" | "rename" | "close" | "settings" | "command" | "guided") {
                let value = if matches!(operation, "stop" | "close") { Map::new() } else { body_object(body, MAXIMUM_BODY)? };
                if operation == "rename" && text(&value, "titleMode") != Some("auto") {
                    let title = text(&value, "title").map(|t| t.trim());
                    let ok = title.is_some_and(|t| (1..=80).contains(&t.encode_utf16().count()) && !t.chars().any(char::is_control));
                    if !ok {
                        return Err(request(400, "Invalid pane title."));
                    }
                }
                if operation == "command" && !matches!(text(&value, "action"), Some("clear" | "usage" | "help")) {
                    return Err(request(400, "Unknown command."));
                }
                if operation == "guided" {
                    mighty::guided_request(&value, l)?;
                }
                let result = self
                    .desk
                    .action(MobileDesktopAction {
                        session_id: id.clone(),
                        action: operation.into(),
                        body: Value::Object(value),
                        attachments: None,
                        source: (operation == "guided").then(|| from.clone()),
                    })
                    .await?;
                self.changed();
                if operation == "close" {
                    self.uploads.discard_session(&id);
                }
                let value = answer_value(&result);
                return Ok(match operation {
                    "stop" => reply(200, object(|o| prop_value(o, "stopped", Some(&value)))),
                    "guided" => reply(202, submit_reply(&result)),
                    "command" => reply(
                        200,
                        object(|o| {
                            o.prop_bool("ok", true);
                            prop_value(o, "message", Some(&value));
                        }),
                    ),
                    _ => ok(),
                });
            }
        }
        if method == "POST" && route.len() == 5 && route[3] == "queue" && route[4] == "run-next" {
            self.act(&id, "queue-next", json!({})).await?;
            self.changed();
            return Ok(ok());
        }
        // 바로 실행 on one row: "worktree" or "here" in ran; 404 for a row no longer queued, 409 for one that cannot run now.
        if method == "POST" && route.len() == 6 && route[3] == "queue" && route[5] == "run-now" {
            if !wire::identifier(route[4]) {
                return Err(request(404, l.get("remote.error.queueItemNotFound")));
            }
            let ran = self.act(&id, "queue-run-now", json!({"id": route[4]})).await?;
            self.changed();
            let ran = answer_value(&ran);
            return Ok(reply(
                200,
                object(|o| {
                    o.prop_bool("ok", true);
                    prop_value(o, "ran", Some(&ran));
                }),
            ));
        }
        if method == "POST" && route.len() == 6 && route[3] == "queue" && route[5] == "remove" {
            // A row held for the pane is refused, and nothing changes.
            if let Some(refusal) = mighty_delegation::delivery::remove_refusal(route[4], &self.desk.held_items(&id)) {
                return Err(MobileError::request(409, l.get("queue.heldNotRemovable"), Some(refusal.name())));
            }
            self.act(&id, "queue-remove", json!({"id": route[4]})).await?;
            self.changed();
            return Ok(ok());
        }
        // MC-49 (`queueEdit`): a queued request's words (`{text}`), or its place (`{to}`, 0 the head, or `{before}`, another queued
        // request's id). A row held for the pane is neither edited nor moved; the desktop's own rules refuse the rest (409).
        if method == "POST" && route.len() == 6 && route[3] == "queue" && matches!(route[5], "edit" | "move") {
            if !wire::identifier(route[4]) {
                return Err(request(404, l.get("remote.error.queueItemNotFound")));
            }
            if self.desk.held_items(&id).iter().any(|h| h.id == route[4]) {
                return Err(request(409, l.get("queue.editRefused")));
            }
            let value = body_object(body, MAXIMUM_BODY)?;
            let bad = || request(400, l.get("remote.error.badBody"));
            let action = if route[5] == "edit" {
                let words = value.get("text").and_then(Value::as_str).ok_or_else(bad)?;
                if words.contains('\0') {
                    return Err(bad());
                }
                json!({"id": route[4], "text": words})
            } else {
                match (value.get("to"), value.get("before")) {
                    (Some(to), None) if to.as_u64().is_some_and(|to| to <= 1_000) => json!({"id": route[4], "to": to}),
                    (None, Some(Value::String(before))) if wire::identifier(before) => json!({"id": route[4], "before": before}),
                    _ => return Err(bad()),
                }
            };
            self.act(&id, if route[5] == "edit" { "queue-edit" } else { "queue-move" }, action).await?;
            self.changed();
            return Ok(ok());
        }
        // MC-44 (`runActions`): start or stop one of the worktree's run actions, `{name, action: "start" | "stop"}` and nothing else. The
        // desktop starts only a name of its approved `.mighty.yaml` (403 while it is not approved, 404 for a name it does not have, 409
        // when it cannot now) and answers `{ protocol, done, message? }`.
        if method == "POST" && route.len() == 4 && route[3] == "run-actions" {
            let value = body_object(body, MAXIMUM_BODY)?;
            let bad = || request(400, l.get("remote.error.badBody"));
            if value.len() != 2 {
                return Err(bad());
            }
            let name = value.get("name").and_then(Value::as_str).filter(|name| run_action_name(name)).ok_or_else(bad)?;
            let action = value.get("action").and_then(Value::as_str).filter(|a| matches!(*a, "start" | "stop")).ok_or_else(bad)?;
            let answer = self.act(&id, "run-action", json!({"name": name, "action": action})).await?;
            self.changed();
            return Ok(value_reply(200, &answer_value(&answer)));
        }
        Err(not_found())
    }

    /// `GET /m1/sessions/{id}/commands`: the pane's slash commands but the ones the phone cannot use.
    fn commands(&self, pane: &RunSession, l: &Locale) -> Routed {
        let snapshot = self.desk.snapshot();
        let workspace = snapshot.workspace(pane.workspace_id()).cloned().ok_or(MobileError::Changed)?;
        let found = slash::commands(pane.provider(), Some(std::path::Path::new(workspace.path())), &home(), &slash::DiskFiles, l);
        let mut out = JsonOut::new();
        out.begin_object();
        out.prop_int("protocol", 1);
        out.name("commands");
        out.begin_array();
        for c in found.iter().filter(|c| {
            !matches!(
                c.action,
                Some(
                    SlashCommandAction::OpenPlugins
                        | SlashCommandAction::OpenSettings
                        | SlashCommandAction::SetModel
                        | SlashCommandAction::SetPermission
                        | SlashCommandAction::ManagePrompts
                        | SlashCommandAction::InsertPrompt
                        | SlashCommandAction::OpenIssues
                )
            )
        }) {
            out.begin_object();
            out.prop_str("name", Some(&c.invocation));
            out.prop_str("description", Some(&c.description));
            out.prop_str("source", Some(&c.origin.name().to_lowercase()));
            out.prop_str("argumentHint", mighty::argument_hint(c.argument, l).as_deref());
            let action = match c.action {
                Some(SlashCommandAction::NewConversation) => Some("clear"),
                Some(SlashCommandAction::ShowUsage) => Some("usage"),
                Some(SlashCommandAction::Help) => Some("help"),
                Some(SlashCommandAction::Rename) => Some("rename"),
                _ => c.argument.map(|a| match a {
                    SlashArgument::Model => "model",
                    SlashArgument::Permission => "permission",
                }),
            };
            out.prop_str("action", action);
            out.end_object();
        }
        out.end_array();
        out.end_object();
        Ok(reply(200, out.finish()))
    }
}

/// The preview slot, released however the decode ended.
struct Held(PreviewSlot);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// `Unread(pane)`: a pane's digest from its record alone.
fn unread(pane: &RunSession) -> MobilePaneDigest {
    MobilePaneDigest {
        editable: pane.status() != "running",
        options: 0,
        mighty: if pane.kind() == "claude" { mighty::digest(pane) } else { 0 },
    }
}

/// The phone's `queued` rows (`MobileQueuedItem`: `runNow` and `runNowReason` only when the row has a button; `held` and `locked`
/// only when true, MC-49).
fn write_queued(out: &mut JsonOut, rows: &[crate::phone::desk::MobileQueuedItem]) {
    out.begin_array();
    for row in rows {
        out.begin_object();
        out.prop_str("id", Some(&row.id));
        out.prop_str("text", Some(&row.text));
        out.prop_str("runNow", row.run_now.as_deref());
        out.prop_str("runNowReason", row.run_now_reason.as_deref());
        if row.held {
            out.prop_bool("held", true);
        }
        if row.locked {
            out.prop_bool("locked", true);
        }
        out.end_object();
    }
    out.end_array();
}

/// A pane summary's `worktree` (`MobilePaneWorktree`, as the Swift Mac host writes it, with the Rust host's additions): branch and base
/// at most 200 characters, the counts only once read (0…99,999), the flags only when true, the port block and the running run actions
/// only when there are any (`portBase`, `portCount`, `actions [{ name, url? }]`, MC-25).
fn write_worktree(out: &mut JsonOut, bar: &crate::phone::desk::MobilePaneWorktree) {
    let short = |text: &str| text.chars().take(200).collect::<String>();
    let count = |value: Option<i64>| value.map(|v| v.clamp(0, 99_999));
    out.name("worktree");
    out.begin_object();
    out.prop_str("branch", Some(&short(&bar.branch)));
    out.prop_str("base", Some(&short(&bar.base)));
    out.prop_int("port", i64::from(bar.port));
    out.prop_opt_int("ahead", count(bar.ahead));
    out.prop_opt_int("behind", count(bar.behind));
    out.prop_opt_int("changed", count(bar.changed));
    out.prop_str("setup", bar.setup.as_deref());
    if bar.can_undo {
        out.prop_bool("canUndo", true);
    }
    if bar.conflict {
        out.prop_bool("conflict", true);
    }
    if bar.busy {
        out.prop_bool("busy", true);
    }
    out.prop_int("children", bar.children.max(0));
    if let (Some(base), Some(count)) = (bar.port_base, bar.port_count)
        && base > 0
        && count > 0
    {
        out.prop_int("portBase", i64::from(base));
        out.prop_int("portCount", i64::from(count));
    }
    if !bar.actions.is_empty() {
        out.name("actions");
        out.begin_array();
        for action in bar.actions.iter().take(20) {
            out.begin_object();
            out.prop_str("name", Some(&action.name.chars().take(80).collect::<String>()));
            out.prop_str("url", action.url.as_deref().filter(|u| u.starts_with("http://") || u.starts_with("https://")));
            // MC-44: the same server at this computer's private (Tailscale) address, never any other.
            out.prop_str("privateUrl", action.private_url.as_deref().filter(|u| private_web_address(u)));
            out.end_object();
        }
        out.end_array();
    }
    // MC-44 (`runActions`): the approved `.mighty.yaml` run actions the phone may start here (at most 20 names of 80 characters).
    if !bar.run_actions.is_empty() {
        out.name("runActions");
        out.begin_array();
        for name in bar.run_actions.iter().filter(|name| run_action_name(name)).take(20) {
            out.str(name);
        }
        out.end_array();
    }
    out.end_object();
}

/// MC-44: a run action's name as the phone may send it back: 1 to 80 characters, no control character.
pub fn run_action_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control)
}

/// MC-44: an `http://` address whose host is one of Tailscale's private addresses (100.64.0.0/10 or `fd7a:115c:a1e0::/48`), with a
/// port — what a run action's `privateUrl` must be, so the phone is never handed a public address.
pub fn private_web_address(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => match v6.split_once("]:") {
            Some((host, port)) => (host, port),
            None => return false,
        },
        None => match authority.rsplit_once(':') {
            Some((host, port)) => (host, port),
            None => return false,
        },
    };
    port.parse::<u16>().is_ok_and(|p| p > 0) && crate::tailscale::contains(host)
}

/// A desk's answer written as a reply object: `protocol` first, then its own members (an answer that is no object is `ok: true`).
fn value_reply(status: u16, value: &Value) -> MobileReply {
    reply(status, value_body(value))
}

/// [`value_reply`]'s body, as long as it goes on the wire (non-ASCII as `\uXXXX`): what a reply that must fit one frame is measured by.
fn value_body(value: &Value) -> String {
    object(|o| match value {
        Value::Object(map) => {
            for (key, member) in map {
                if key != "protocol" {
                    prop_value(o, key, Some(member));
                }
            }
        }
        _ => o.prop_bool("ok", true),
    })
}

/// `PhoneWorkMap`: the model without each commit's file list (its count stays), with `protocol`.
pub fn phone_work_map(model: &mighty_workmap::WorkMapModel) -> String {
    let mut node = model.to_value();
    if let Some(versions) = node.get_mut("versions").and_then(Value::as_array_mut) {
        for version in versions {
            if let Some(commits) = version.get_mut("commits").and_then(Value::as_array_mut) {
                for commit in commits {
                    if let Some(commit) = commit.as_object_mut() {
                        commit.shift_remove("files");
                    }
                }
            }
        }
    }
    if let Some(map) = node.as_object_mut() {
        map.insert("protocol".into(), json!(1));
    }
    let mut out = JsonOut::new();
    out.value(&node);
    out.finish()
}

/// The phone's queued rows from delegation's (`DelegationQueueRows.MobileItems`).
impl From<mighty_delegation::delivery::MobileQueuedRow> for crate::phone::desk::MobileQueuedItem {
    fn from(row: mighty_delegation::delivery::MobileQueuedRow) -> Self {
        crate::phone::desk::MobileQueuedItem {
            id: row.id,
            text: row.text,
            run_now: row.run_now.map(str::to_string),
            run_now_reason: row.run_now_reason.map(str::to_string),
            held: false,
            locked: false,
        }
    }
}

/// The phone's background row from the strip's (`PlanCardSupport.MobileBackgroundWork`).
impl From<mighty_graph::view::mobile::MobileBackgroundRow> for crate::phone::desk::MobileBackgroundWork {
    fn from(row: mighty_graph::view::mobile::MobileBackgroundRow) -> Self {
        crate::phone::desk::MobileBackgroundWork {
            id: row.id,
            kind: if row.run { "run" } else { "agent" }.into(),
            title: row.title,
            status: "running".into(),
            started_at: row.started_at,
            command: row.command,
            output_tail: row.output_tail,
        }
    }
}

#[cfg(test)]
mod mc444_reply_tests {
    use super::*;

    /// MC-444: a repeat's answer carries the first send's ids and says it was a repeat; an ordinary answer is as before.
    #[test]
    fn a_resent_submit_says_it_was_a_repeat() {
        let first = SubmitReceipt::with_ids("started", Some("e1"), Some("r1"));
        let plain = mobile_submit_reply(&first);
        assert!(!plain.contains("repeat") && !plain.contains("sendId"), "{plain}");
        let again = SubmitReceipt { send_id: Some("s-1".into()), repeat: true, ..first };
        let reply: serde_json::Value = serde_json::from_str(&mobile_submit_reply(&again)).unwrap();
        assert_eq!((reply["entryId"].as_str(), reply["runId"].as_str()), (Some("e1"), Some("r1")));
        assert_eq!((reply["sendId"].as_str(), reply["repeat"].as_bool()), (Some("s-1"), Some(true)));
    }
}
