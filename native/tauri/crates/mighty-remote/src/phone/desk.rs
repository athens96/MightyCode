//! What the m1 router uses of the desktop (plan §0.5, §1.5): C#'s `MobileDesktopRouter` takes the concrete `DesktopService` and about
//! eighteen callbacks (R\MobileDesktopRouter.cs:1-96); here that surface is one trait, [`PhoneDesk`]. The app implements it over its
//! `RunService`, `DelegationApp`, the composer, the work map and the files pane (src-tauri `phone.rs`, W8-B), the checks headless over
//! a real `RunService` (`tests/support/desk.rs`, W8-B), A's round trip with a stub. Written whole in W8 Step 0, with the records it
//! carries (the top of MobileDesktopRouter.cs, `MobileBackgroundWork` of MobileMighty.cs:115-126). Owner: W8-B.
//!
//! The change signal (C#'s `RunEventReceived`, `ToolPermissionChanged`, `DelegationChanged`, `AntigravityCardChanged` subscriptions) is
//! not on the trait: the host calls `Router::changed` from its own change hook (src-tauri host.rs → `phone::changed`), and the router
//! reads the waiting permissions from [`PhoneDesk::pending_permissions`] instead of keeping C#'s copy of them.
//!
//! Every reply body the router writes goes through `mighty_core::json::JsonOut` (C#'s `Wire.Json`: non-ASCII as `\uXXXX`, which decides
//! the 413 threshold), never serde (plan §5 R2); the `Value`s here are written that way.

use indexmap::IndexMap;
use mighty_composer::pending::SubmitReceipt;
use mighty_core::app_update_view;
use mighty_core::attachment::RunAttachment;
use mighty_core::model::{AppSnapshot, MobileRemoteSettings, PlanRecord, RequestSource, RunSession, Workspace};
use mighty_core::permission::ToolPermissionRequest;
use mighty_core::shell::DelegationChildRow;
use mighty_delegation::delivery::DelegationDeliveryItem;
use mighty_files::changes::ChangeSet;
use mighty_platform::BoxFuture;
use mighty_run::antigravity::permissions::PermissionRequest;
use mighty_run::model::ModelCatalog;
use mighty_run::plan_mode::PlanDecision;
use mighty_run::questionnaire::UserQuestionAnswer;
use mighty_terminal::prompt::TerminalPrompt;
use mighty_workmap::WorkMapModel;
use mighty_workmap::service::WorkMapStart;
use serde_json::{Map, Value};

/// C# `MobileImagePreview(Mime, Data, Width, Height, ThumbnailWidth, ThumbnailHeight)`: a thumbnail as base64 `data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileImagePreview {
    pub mime: String,
    pub data: String,
    pub width: u32,
    pub height: u32,
    pub thumbnail_width: u32,
    pub thumbnail_height: u32,
}

/// C# `MobileImageResult(Image, Reason)`: a decoded thumbnail, or why there is none (`tooLarge`, `undecodable`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileImageResult {
    pub image: Option<MobileImagePreview>,
    pub reason: Option<String>,
}

/// C# `MobilePaneDigest(Editable, Options, Mighty)`: what a pane's revision is read from beside its record (`MobileRevisions.Reading`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MobilePaneDigest {
    pub editable: bool,
    pub options: i32,
    pub mighty: i32,
}

/// C# `MobileQueuedItem(Id, Text, RunNow?, RunNowReason?)`: one row of the phone's `queued` array; `run_now` and `run_now_reason`
/// (`QueueRunNow.Wire`) left out when the row has no button (a held row after the first). MC-49 (`queueEdit`): `held` (a row
/// delegation holds for the pane: never edited, moved or removed) and `locked` (an allowed card's follow-up: never edited), each sent
/// only when true.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MobileQueuedItem {
    pub id: String,
    pub text: String,
    pub run_now: Option<String>,
    pub run_now_reason: Option<String>,
    pub held: bool,
    pub locked: bool,
}

/// C# `MobileAskTarget(Id, Label)`: one choice of the phone's "send to" switch, in the desktop menu's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileAskTarget {
    pub id: String,
    pub label: String,
}

/// C# `MobileBackgroundWork(Id, Kind, Title, Status, StartedAt, Command?, OutputTail?)` (R\MobileMighty.cs:115-126): one background
/// task still running in a pane, a row of the background strip; its output file's path never travels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileBackgroundWork {
    pub id: String,
    /// "agent" (a background sub-agent) or "run" (a background command).
    pub kind: String,
    pub title: String,
    /// Always "running".
    pub status: String,
    /// ISO 8601, as the CLI reported the start.
    pub started_at: String,
    pub command: Option<String>,
    /// A run's last output lines (at most 6).
    pub output_tail: Option<Vec<String>>,
}

impl MobileBackgroundWork {
    pub const MAXIMUM_TITLE: usize = 1_000;
    pub const MAXIMUM_COMMAND: usize = 2_000;
}

/// C# `MobilePaneExtras`: what a pane's detail carries beside its record. `settings`, `mighty` and `status_line` are C#'s `object?`
/// members (written through `JsonOut::value`); `ask_targets` only on a pane that offers any; `background_work` absent when none runs;
/// `background_done` sent with the strip, 0 included; `terminal_prompt` absent when none waits.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MobilePaneExtras {
    pub queued: Vec<MobileQueuedItem>,
    pub settings: Option<Value>,
    pub mighty: Option<Value>,
    pub status_line: Option<Value>,
    pub ask_targets: Option<Vec<MobileAskTarget>>,
    pub ask_target: Option<String>,
    pub background_work: Option<Vec<MobileBackgroundWork>>,
    pub background_done: Option<i32>,
    pub terminal_prompt: Option<TerminalPrompt>,
    /// MC-34: what the pane's sandbox refused lately (`sandboxBlocked`), oldest first; absent when nothing was.
    pub sandbox_blocked: Option<Vec<MobileSandboxBlock>>,
    /// MC-48: the pane's newest verification receipt (`verify`: status, rounds, each command's pass and time, the browser's counts);
    /// absent when none ran.
    pub verify: Option<Value>,
}

/// MC-34: one thing a pane's sandbox refused: `network` (a host off the allow list) or `tool` (a request its reviewer denied), what
/// it was (`example.com:443`), why, and when.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MobileSandboxBlock {
    pub kind: String,
    pub what: String,
    pub reason: String,
    pub at: String,
}

/// A worktree pane's bar as the phone draws it (the pane summary's `worktree`, the Swift Mac host's `MobilePaneWorktree` and more):
/// its branch, the branch it merges into, its PORT, its port block (MC-25), how far it is from its base as the desktop last read it
/// (absent until read), its setup, whether the last merge can be undone or conflicted, whether an action runs now, the open children
/// on its branch, and the run actions running in it with the dev-server address each printed (MC-25). No path, no commit id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MobilePaneWorktree {
    pub branch: String,
    pub base: String,
    pub port: i32,
    pub port_base: Option<i32>,
    pub port_count: Option<i32>,
    pub ahead: Option<i64>,
    pub behind: Option<i64>,
    pub changed: Option<i64>,
    /// `running`, `done` or `failed`; None without a setup command.
    pub setup: Option<String>,
    pub can_undo: bool,
    pub conflict: bool,
    pub busy: bool,
    pub children: i64,
    pub actions: Vec<MobileRunAction>,
    /// MC-44 (`runActions`): the run actions the phone may start in this worktree — the names in its `.mighty.yaml` while that config
    /// is approved on this computer; empty when it is not, when there is none, or where run actions do not run (SSH, remote).
    pub run_actions: Vec<String>,
}

/// MC-25: one run action running in a worktree (its `.mighty.yaml` name) and the address its output named, when one did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MobileRunAction {
    pub name: String,
    pub url: Option<String>,
    /// MC-44: the same server at this computer's Tailscale address (`http://100.x.y.z:<port>/…`), only when the server answers there
    /// — never a public address; the phone opens it when it is on the same tailnet.
    pub private_url: Option<String>,
}

/// C# `MobileDesktopAction(SessionId, Action, Body, Attachments?)`: a mutating route handed to the window (WinUI `MobileAction`,
/// MainWindow.MobileRemote.cs:503-545): `create`, `submit`, `stop`, `queue-remove`, `queue-next`, `queue-run-now`, `rename`, `close`,
/// `settings`, `setAskTarget`, `guided`, `terminal-prompt`, `antigravityPermission`, `command`.
#[derive(Debug, Clone, PartialEq)]
pub struct MobileDesktopAction {
    pub session_id: String,
    pub action: String,
    pub body: Value,
    pub attachments: Option<Vec<RunAttachment>>,
    /// MC-523: who asked, for an action that sends a request: the authenticated device, never a field of its body.
    pub source: Option<RequestSource>,
}

/// What an action answered (C#'s `object?`): a submit's or guided action's receipt (`SubmitReply`: the outcome word in `accepted` and
/// `outcome`, the ids when it started at once), or any other value, written as `{protocol:1, accepted:<value>}`.
#[derive(Debug, Clone, PartialEq)]
pub enum ActionAnswer {
    Receipt(SubmitReceipt),
    Value(Value),
}

/// Why a route failed, as the router maps C#'s exceptions (plan §1.5): each is written `{protocol:1, error, code?}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MobileError {
    /// `MobileRequestException`: its own status, message and code.
    Request { status: u16, message: String, code: Option<String> },
    /// `ArgumentException`, `JsonException`, `FormatException`: 400 "Invalid mobile request.".
    Invalid,
    /// `InvalidOperationException`: 409 "The pane changed; refresh and try again.".
    Changed,
    /// `IOException`, `UnauthorizedAccessException`: 403 "The requested file is unavailable.".
    Unavailable,
    /// Anything else: the host's 500 (WinUI `MobileRoute`'s "Desktop request failed."). The text is for the log only and never
    /// carries a path's contents, a token or a key.
    Failed(String),
}

impl MobileError {
    /// `new MobileRequestException(status, message, code)`.
    pub fn request(status: u16, message: impl Into<String>, code: Option<&str>) -> MobileError {
        MobileError::Request { status, message: message.into(), code: code.map(str::to_string) }
    }
}

/// 휴대폰에서 볼 워크스페이스 (Settings › 원격 연결 › 휴대폰) from the saved choice: None lets a paired phone see every workspace of this
/// computer (the default); held to the shared ones, Some of what `shared` says is shared now (nothing while sharing is off). Every phone
/// route that lists or reads a workspace, its panes, files, work map or runs is held to it, and so are the pushes.
pub fn phone_workspace_ids(settings: Option<&MobileRemoteSettings>, shared: impl FnOnce() -> Vec<String>) -> Option<Vec<String>> {
    settings.is_some_and(|s| s.phone_shared_only).then(shared)
}

/// The desktop as the m1 router sees it (C#'s `DesktopService` members and the router's constructor callbacks).
///
/// Contract: every method may be called from any task, concurrently with the host's own calls; none blocks on the page or the host's
/// one-at-a-time call path (the long polls run on their own tasks and read [`PhoneDesk::snapshot`]). A method whose C# callback is
/// optional and unset answers its "not there" value as documented (C#: the router's behaviour without that `Func`).
pub trait PhoneDesk: Send + Sync {
    // ── the state ──

    /// `service.Snapshot`: the state as it is now (the run service's own copy).
    fn snapshot(&self) -> AppSnapshot;

    /// The web client is offered only agents the host can start now.
    fn web_agents(&self) -> Vec<String> {
        vec![]
    }

    /// Only the existence of a computer-only prompt, never its contents or possible answers.
    fn web_host_only(&self, _id: &str) -> bool {
        false
    }
    /// MC-524: what the desktop's composer shows of the pane's model, permission mode, effort, Fast and context. Read only: the
    /// router sends the browser only the fields it names.
    fn web_pills(&self, _pane: &RunSession) -> Option<mighty_composer::composer::Pills> {
        None
    }
    /// Recent edits in this pane, relative to its own local checkout. No file content.
    fn web_changes(&self, _pane: &RunSession) -> Vec<String> {
        Vec::new()
    }

    /// Only a host that enforces its own draft and command policy can start a browser loop.
    fn web_loop_action(&self, _request: MobileLoopRequest) -> BoxFuture<'_, Result<Value, MobileError>> {
        Box::pin(async { Err(MobileError::Unavailable) })
    }

    /// A bot home may hold many independent bots. A workspace grant alone cannot authorize it.
    fn web_bots(&self, _scope: &crate::web::Scope) -> Option<Value> {
        None
    }

    fn web_bot_action(&self, _scope: crate::web::Scope, _request: MobileBotRequest) -> BoxFuture<'_, Result<Value, MobileError>> {
        Box::pin(async { Err(MobileError::Unavailable) })
    }

    /// MC-503: this host draws a pane's Mighty diagram for the browser ([`PhoneDesk::web_mighty`]; the web `/m1/info`'s `flow` and
    /// `flowTimeline`).
    fn web_flow(&self) -> bool {
        false
    }

    /// MC-503: an agent pane's diagram as the desktop page would draw it, `{session, mighty, trimmed}`
    /// ([`crate::phone::router::flow_model`]), with `skip` more of its oldest runs left out than the page's window does (`trimmed`:
    /// how many were). `view` (`timeline`, `diagram`) is the presentation the browser shows; without one, the pane's own (MC-538: the
    /// timeline's groups are made only for the presentation that draws them). Projected from a copy of the desktop's view state, never moving it. Called off the async threads; the router
    /// checks the browser may see the pane. None: no such agent pane, or a host that cannot project it.
    fn web_mighty(&self, _id: &str, _skip: usize, _view: Option<&str>) -> Option<Value> {
        None
    }
    /// The pane's body read from its file if the load left it on disk, before a route reads the pane (its detail, its entries, a
    /// send): the split state reads a pane outside the active workspace only when something asks for it.
    fn ensure_body(&self, id: &str) {
        let _ = id;
    }
    /// `HostId`: the pairing identity's host id (the phone's `/m1/info`).
    fn host_id(&self) -> String;
    /// `HostName`: this computer's name as the phone shows it.
    fn host_name(&self) -> String;
    /// `AppVersion`.
    fn app_version(&self) -> String;
    /// What 이 컴퓨터 공유 shares now (the workspace ids; empty while sharing is off): all a paired phone sees when 휴대폰에서 볼
    /// 워크스페이스 says only the shared ones ([`phone_workspace_ids`]).
    fn shared_workspace_ids(&self) -> Vec<String>;
    /// Today's read-only usage, for an explicit allow-list. Account-wide limits are a separate opt-in per recipient.
    fn glance(&self, _workspaces: &[String], _computers: bool) -> Option<Value> {
        None
    }
    /// `service.IsRemoteSession`: a remote workspace's pane (never the phone's).
    fn is_remote_session(&self, session_id: &str) -> bool;
    /// `service.IsSessionRunning`.
    fn is_session_running(&self, session_id: &str) -> bool;
    /// The pane's waiting tool-permission requests (C#'s `permissions` map, kept from `ToolPermissionChanged`; a remote pane's never).
    fn pending_permissions(&self, session_id: &str) -> Vec<ToolPermissionRequest>;
    /// `service.HeldItems`: what delegation holds for the pane, oldest first.
    fn held_items(&self, session_id: &str) -> Vec<DelegationDeliveryItem>;
    /// `service.DelegationChildren`: the delegated children as the sidebar lists them (`DelegationSidebar.rows`), for a child pane's
    /// `parentSessionId` and `childState`; empty without delegation.
    fn child_rows(&self) -> Vec<DelegationChildRow>;
    /// `service.AntigravityCard`: the pane's Antigravity card, if one waits.
    fn antigravity_card(&self, session_id: &str) -> Option<PermissionRequest>;
    /// `service.PendingAntigravityCard`: that card if it is still the one with these ids.
    fn pending_antigravity_card(&self, session_id: &str, request_id: &str, run_id: &str) -> Option<PermissionRequest>;

    // ── answers ──

    /// `service.RespondToToolPermission`.
    fn respond_to_tool_permission(&self, session_id: &str, request_id: &str, allow: bool) -> BoxFuture<'_, Result<(), MobileError>>;
    /// `service.AnswerQuestionnaire`.
    fn answer_questionnaire(
        &self,
        session_id: &str,
        request_id: &str,
        answers: IndexMap<String, UserQuestionAnswer>,
    ) -> BoxFuture<'_, Result<(), MobileError>>;
    /// `service.AnswerPlan`: the plan's record (None for a remote pane).
    fn answer_plan(
        &self,
        session_id: &str,
        request_id: &str,
        decision: PlanDecision,
    ) -> BoxFuture<'_, Result<Option<PlanRecord>, MobileError>>;

    // ── files ──

    /// `service.RunFolder`: the pane's folder on this computer ([`local_run_folder`]), None for another computer's.
    fn run_folder(&self, session_id: &str) -> Option<String>;
    /// `service.OriginalsRun`: the run whose kept originals a change is read against.
    fn originals_run(&self, session_id: &str, run_id: Option<&str>) -> Option<String>;
    /// `service.FileChangesAsync(root, relative, session, run)`: the file's changes, None when there are none to show.
    fn file_changes(
        &self,
        root: String,
        relative: String,
        session_id: Option<String>,
        run_id: Option<String>,
    ) -> BoxFuture<'_, Result<Option<ChangeSet>, MobileError>>;
    /// `ImagePreview`: an image file's thumbnail from its name and bytes (the thumbnail ladder, 2048 down to 256 px).
    fn image_preview(&self, name: String, bytes: Vec<u8>) -> BoxFuture<'_, MobileImageResult>;

    // ── the window ──

    /// `action`: a mutating route through the window's own composer (WinUI `MobileAction`).
    fn action(&self, action: MobileDesktopAction) -> BoxFuture<'_, Result<ActionAnswer, MobileError>>;
    /// `extra`: the pane's extras (queued rows from `DelegationQueueRows.MobileItems`, settings, Mighty, status line, ask targets,
    /// background work, terminal prompt).
    fn extras(&self, pane: &RunSession) -> MobilePaneExtras;
    /// `RoleExtras`: the extras with the role view in the Mighty payload (`?roles=1`); None: the plain extras.
    fn role_extras(&self, pane: &RunSession) -> Option<MobilePaneExtras>;
    /// `Digest`: a pane's settings and Mighty identity for its revision; None reads it from its record alone (`Unread`).
    fn digest(&self, pane: &RunSession) -> Option<MobilePaneDigest>;
    /// `ActiveStyle`: the style a pane really runs, None for none (always None until W9's styles).
    fn active_style(&self, pane: &RunSession) -> Option<String>;
    /// `AppUpdateRead`: the outer None is C#'s unset function (no update state; `POST /m1/app-update` answers 409), the inner None a
    /// build that cannot update itself.
    fn app_update_read(&self) -> Option<Option<app_update_view::State>>;
    /// `AppUpdateAct`: `true` installs (checking and downloading first as needed), `false` only checks.
    fn app_update_act(&self, install: bool) -> BoxFuture<'_, Result<(), MobileError>>;
    /// `QueueCount`: the pane's queued requests; None: C#'s unset function.
    fn queue_count(&self, session_id: &str) -> Option<i32>;
    /// MC-49: the pane's queued requests' ids and words in order, so a session's revision moves when one is edited or moved (not only
    /// added or removed); empty where the desktop does not say.
    fn queue_digest(&self, session_id: &str) -> String {
        let _ = session_id;
        String::new()
    }
    /// `Catalog`: the model list this PC's CLI gave for the pane's provider (the summary's `resolvedModel`); None reads the fallback.
    fn catalog(&self, pane: &RunSession) -> Option<ModelCatalog>;
    /// `WorkMapRead`: the work map of one of this PC's workspaces; None: C#'s unset function (the work map routes answer 404).
    fn work_map_read(&self, workspace: &Workspace) -> Option<BoxFuture<'_, Result<WorkMapModel, MobileError>>>;
    /// `WorkMapSummarize`: starts the topic summary of one version; None: C#'s unset function.
    fn work_map_summarize(&self, workspace: &Workspace, version: &str) -> Option<BoxFuture<'_, Result<WorkMapStart, MobileError>>>;
    /// `DirectEndpoints`: the direct path's endpoints for `/m1/info` (empty without a listener).
    fn direct_endpoints(&self) -> Vec<String>;
    /// `ExtraCapabilities`: capabilities beside `Capabilities`.
    fn extra_capabilities(&self) -> Vec<String>;
    /// MC-26: why the pane waits for the user, as the desktop marks it — its kind (`notify`, `bell`, `approval`, `question`,
    /// `setupFailed`), words and time (RFC 3339) — for the pane summary's `attention`; None when it does not wait.
    fn attention(&self, session_id: &str) -> Option<(String, String, String)> {
        let _ = session_id;
        None
    }
    /// The bar of a pane that works in its own worktree (the summary's `worktree`); None for any other pane. `children` is the
    /// sidebar's child list read once for the pass. Cheap: no git (the counts are the desktop's last reading).
    fn pane_worktree(&self, pane: &RunSession, snapshot: &AppSnapshot, children: &[DelegationChildRow]) -> Option<MobilePaneWorktree> {
        let _ = (pane, snapshot, children);
        None
    }
    /// MC-34: the pane's agent runs in the OS sandbox (its workspace has it on, on a computer that has one): the summary's
    /// `sandboxed`.
    fn sandboxed(&self, pane: &RunSession, snapshot: &AppSnapshot) -> bool {
        let _ = (pane, snapshot);
        false
    }
    /// Saved prompts offered in `workspace_id` (`GET /m1/sessions/{id}/prompts`); empty by default.
    fn saved_prompts(&self, workspace_id: &str) -> Vec<mighty_core::saved_prompts::SavedPrompt> {
        let _ = workspace_id;
        vec![]
    }

    // ── GitHub #101: the disk cleanup ──

    /// `GET /m1/disk-cleanup`: the disk cleanup window's rows (`{ available, free, minimum, rows, refused }`). None: this desktop has
    /// no cleanup (the route answers 404).
    fn disk_cleanup_scan(&self) -> Option<BoxFuture<'_, Value>> {
        None
    }
    /// `POST /m1/disk-cleanup` `{ action: "apply", ids }`, `{ action: "pin", id, pinned }` or `{ action: "retry" }`: its answer.
    fn disk_cleanup_act(&self, body: Map<String, Value>) -> BoxFuture<'_, Result<Value, MobileError>> {
        let _ = body;
        Box::pin(async { Err(MobileError::request(404, "Mobile route not found.", None)) })
    }

    // ── MC-107: the bots ──

    /// The phone's 봇 tab (`GET /m1/bots`): the bots of the workspaces the phone sees (`allowed`, None: every one), their reports
    /// and the approvals waiting, as one object. None: this desktop has no bots (the bot routes answer 404, `/m1/state` carries no
    /// `botsRevision`).
    fn bots(&self, allowed: Option<&[String]>) -> Option<Value> {
        let _ = allowed;
        None
    }
    /// What [`PhoneDesk::bots`] is read from, cheaply (no reports' words, no files): when it changes, `/m1/state`'s `botsRevision`
    /// moves and the phone reads the bots again. None as for [`PhoneDesk::bots`].
    fn bots_digest(&self, allowed: Option<&[String]>) -> Option<String> {
        let _ = allowed;
        None
    }
    /// A phone's bot action (`POST /m1/bots/{handle}/{verb}`, `/m1/bot-reports/{id}/{verb}`, `/m1/bot-approvals/{id}/{verb}`),
    /// checked by the desktop's own rules; its answer.
    fn bot_action(&self, request: MobileBotRequest) -> BoxFuture<'_, Result<Value, MobileError>> {
        let _ = request;
        Box::pin(async { Err(MobileError::request(404, "Mobile route not found.", None)) })
    }

    /// MC-582: the keys of the alerts that wait for an answer now and are no pane's request (`PushHub::ask_custom`'s): a bot's
    /// question, a loop's, an approval, a new browser. Every one, whatever workspaces the phone sees, as every phone is told of
    /// them; keys only. None: not known here, so `/m1/state` carries no `waits` and a phone takes nothing down.
    fn waiting_alerts(&self) -> Option<Vec<String>> {
        None
    }

    // ── MC-158: the loops ──

    /// The phone's 루프 tab (`GET /m1/loops`): `{ enabled, loops }` held to the workspaces the phone sees (`allowed`, None: every
    /// one). None: this desktop has no loop routes (the routes answer 404, `/m1/state` carries no `loopsRevision`).
    fn loops(&self, allowed: Option<&[String]>) -> Option<Value> {
        let _ = allowed;
        None
    }
    /// What [`PhoneDesk::loops`] is read from, cheaply: when it changes, `/m1/state`'s `loopsRevision` moves and the phone reads the
    /// loops again. None as for [`PhoneDesk::loops`].
    fn loops_digest(&self, allowed: Option<&[String]>) -> Option<String> {
        let _ = allowed;
        None
    }
    /// Per-turn records of one loop (`GET /m1/loops/{id}/rounds`), held to `allowed`. None when this desktop has no loop routes.
    fn loop_rounds(&self, id: &str, allowed: Option<&[String]>) -> Option<Result<Value, MobileError>> {
        let _ = (id, allowed);
        None
    }
    /// A phone's loop action (`POST /m1/loops/{id}/pause|resume|stop`), checked by the desktop's own rules; its answer.
    fn loop_action(&self, request: MobileLoopRequest) -> BoxFuture<'_, Result<Value, MobileError>> {
        let _ = request;
        Box::pin(async { Err(MobileError::request(404, "Mobile route not found.", None)) })
    }
}

/// MC-107: one bot action from a phone: the route after `/m1/` (`["bots", handle, verb]` and the like, each segment unescaped), the
/// body (an empty object when none came), the authenticated device (never a body field) and the workspaces it sees.
#[derive(Debug, Clone, PartialEq)]
pub struct MobileBotRequest {
    pub route: Vec<String>,
    pub body: serde_json::Map<String, Value>,
    pub device: String,
    pub allowed: Option<Vec<String>>,
}

/// MC-158: one loop action from a phone (`POST /m1/loops/{id}/{verb}`), with the authenticated device and allowed workspaces.
#[derive(Debug, Clone, PartialEq)]
pub struct MobileLoopRequest {
    pub id: String,
    pub verb: String,
    pub body: serde_json::Map<String, Value>,
    pub device: String,
    pub allowed: Option<Vec<String>>,
}

/// The folder a pane's runs work in on this computer: its own working folder (a worktree, a continuation's checkout, a bot's
/// folder), else its workspace's. A run's result list and the preview of its files both resolve relative paths here, so the
/// list's folder mark ([`mighty_graph::view::mobile::folder_mark`]) and the open agree. None for another computer's workspace.
pub fn local_run_folder<'a>(pane: &'a mighty_core::model::RunSession, workspace: &'a mighty_core::model::Workspace) -> Option<&'a str> {
    workspace.is_local().then(|| pane.working_folder.as_deref().unwrap_or_else(|| workspace.path()))
}
